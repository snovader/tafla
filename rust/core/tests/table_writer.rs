//! A `TableSizer` counts each table as `TableBuilder` counts it, padding
//! included, and its `TableWriter` writes the same bytes from the tests'
//! calls as from the builder's, which writes its tables through a
//! `TableWriter` too, with nested tables written in place, or whole from
//! their bytes. They fail as the builder fails: for a table too long for its
//! offsets, a header too long and a version too large, and so do the bytes
//! of a table that its caller writes itself. A writer given other fields
//! than the sizer added fails rather than writing past the bytes, and no
//! calls make it panic.
//!
//! The bytes themselves are checked against the format's rules in
//! `format.rs`, against TypeScript's tables in `compatibility.rs` and the
//! conformance suite, and against hand-written bytes here, since the builder
//! that those tests build with writes through a `TableWriter`.

mod common;

use std::assert_matches;
use std::mem::discriminant;
use std::panic::{AssertUnwindSafe, catch_unwind};

use common::{
    description::{Field, Layout, Nested, ScalarType, Source, Table},
    strategy,
};
use proptest::{
    collection::vec,
    prelude::*,
    sample::{Index, select},
};
use tafla::{
    Alignment, BuildError, OffsetType, TableBuilder, TableLayout, TableSizer, TableWriter,
    VectorPosition, WriterParent,
};

proptest! {
    #![proptest_config(common::config())]

    /// The tables nested in it have any offset type, their parent's or
    /// another, narrower or wider, two tables deep. Those without a header
    /// are started in place with it, and the others are copied whole.
    #[test]
    fn test_sizes_any_table_as_table_builder_counts_it_and_writes_the_same_bytes(
        table in strategy::table(),
    ) {
        let built = table.to_bytes();
        prop_assume!(built.is_ok());

        prop_assert_eq!(table.write(), built);
    }

    /// `TableBuilder` reports the error of a nested table too long for its
    /// offsets, which the sizer counts as part of the root, so only the
    /// errors' variants are the same. The sizer checks the length once, so
    /// it names the root's last field.
    #[test]
    fn test_fails_as_table_builder_fails_for_any_table_too_long_for_its_offsets(
        table in strategy::tables(strategy::layouts(select(SHORT_OFFSET_TYPES.to_vec()))),
        length in 0..=300_usize,
    ) {
        let mut longer = table;
        longer.fields.push(Field::U8Array(vec![0; length]));

        match (longer.write(), longer.to_bytes()) {
            (Ok(written), Ok(built)) => prop_assert_eq!(written, built),
            (Err(written), Err(built)) => {
                prop_assert_eq!(discriminant(&written), discriminant(&built));
                if let BuildError::TooLong { index, .. } = written {
                    prop_assert_eq!(index, longer.fields.len() - 1);
                }
            }
            (written, built) => prop_assert!(false, "{:?} rather than {:?}", written, built),
        }
    }

    /// The fields' lengths don't depend on where they start after the
    /// bytes, so that the bytes can make the table exactly as long as its
    /// offsets address
    #[test]
    fn test_writes_a_table_as_long_as_its_offsets_address_and_fails_for_one_a_byte_longer(
        table in in_place_tables(short_layouts()),
        last in unpadded_field(),
    ) {
        let offset_type = table.layout.offset_type;
        let max = offset_type.max_value() as usize;
        let with_bytes = |length: usize| {
            let mut table = table.clone();
            table.fields.extend([Field::U8Array(vec![0; length]), last.clone()]);
            table.nested_in_place()
        };

        let shortest = with_bytes(0).to_bytes();
        prop_assume!(shortest.is_ok());
        let room = max - shortest.unwrap().len();

        let longest = with_bytes(room);
        let bytes = longest.write()?;
        prop_assert_eq!(bytes.len(), max);
        // Compared as a whole, since a failure would print 64 KiB
        prop_assert!(bytes == longest.to_bytes()?);

        let error = BuildError::TooLong {
            index: table.fields.len() + 1,
            length: max as u64 + 1,
            offset_type,
        };
        let too_long = with_bytes(room + 1);
        prop_assert_eq!(too_long.write(), Err(error));
        prop_assert_eq!(too_long.to_bytes(), Err(error));
    }

    /// Nested tables and vector items added as their bytes and copied whole
    /// make the bytes of the table that nests them in place
    #[test]
    fn test_writes_nested_tables_and_vector_items_whole_as_in_place(
        table in in_place_tables(strategy::layout()),
    ) {
        let built = table.to_bytes();
        prop_assume!(built.is_ok());

        prop_assert_eq!(write_whole(&table), built);
    }

    /// The inner vector starts unaligned. The fields after it check
    /// where the writer resumes in the nested table and in its parent.
    #[test]
    fn fixed_vectors_in_a_nested_table_match_the_builder(
        values in vec(any::<u32>(), 0..=100),
    ) {
        let table = |fields| Table {
            layout: Layout::headerless(OffsetType::Uint32),
            version: None,
            fields,
            missing: None,
        };
        let nested = |fields| Nested {
            from: Source::Builder,
            table: table(fields),
        };
        let items = values
            .into_iter()
            .map(|value| nested(vec![Field::U32(value)]))
            .collect();

        let root = table(vec![
            Field::Table {
                nested: nested(vec![Field::U8(1), Field::Vector(items, None), Field::U16(2)]),
                alignment: None,
            },
            Field::U32(3),
        ]);

        prop_assert_eq!(root.write()?, root.to_bytes()?);
    }

    /// The bytes of a table that its caller writes itself, of the length
    /// that the sizer counts, hold the header that `TableBuilder` writes, or
    /// fail as the sizer fails for its header
    #[test]
    fn test_table_bytes_hold_the_header_that_table_builder_writes(
        table in in_place_tables(strategy::layout()),
    ) {
        let length = match sized(&table) {
            Ok(sizer) => sizer.byte_length(),
            Err(error) => {
                prop_assert_eq!(table_bytes(&table, 0), Err(error));
                return Ok(());
            }
        };
        prop_assume!(length.is_ok());
        let length = length? as u64;

        let built = table.to_bytes()?;
        let header = &built[..table.layout.header_size()];
        prop_assert_eq!(table_bytes(&table, length)?, header);
    }

    /// A writer given a field of another length than the sizer added fails,
    /// and one given a field of the same length writes it as `TableBuilder`
    /// does, since the bytes come from the fields written
    #[test]
    fn test_a_writer_of_other_fields_than_those_sized_fails_or_writes_them_as_table_builder_does(
        table in strategy::table(),
        replacements in strategy::table(),
        at in any::<Index>(),
        with in any::<Index>(),
    ) {
        prop_assume!(!table.fields.is_empty() && !replacements.fields.is_empty());
        prop_assume!(table.to_bytes().is_ok());

        let mut written = table.clone();
        let replacement = with.get(&replacements.fields).clone();
        written.fields[at.index(table.fields.len())] = replacement;

        match table.write_as(&written) {
            Ok(bytes) => prop_assert_eq!(Ok(bytes), written.to_bytes()),
            Err(error) => prop_assert!(
                matches!(error, BuildError::NotAsSized { length, .. }
                    if Ok(length) == table.to_bytes().map(|bytes| bytes.len())),
                "{:?}",
                error
            ),
        }
    }

    /// `set_structs()` writes the bytes that `set_struct_array()` writes from
    /// all the structs' bytes, wherever the array starts, and fails as it
    /// fails for a table too long for its offsets
    #[test]
    fn test_writes_structs_from_their_conversion_as_from_all_their_bytes(
        offset_type in select(OFFSET_TYPES.to_vec()),
        before in 0..8_usize,
        alignment in select(ALIGNMENTS.to_vec()),
        triples in vec(any::<[u8; 3]>(), 0..24),
        octets in vec(any::<[u8; 8]>(), 0..40),
    ) {
        let (from_structs, from_bytes) = write_structs(offset_type, before, &triples, alignment);
        prop_assert_eq!(from_structs, from_bytes);

        let (from_structs, from_bytes) = write_structs(offset_type, before, &octets, alignment);
        prop_assert_eq!(from_structs, from_bytes);
    }

    /// Calls in any order, with any indices, counts and items, write a table
    /// or fail with an error, and never write past its length
    #[test]
    fn test_no_calls_make_a_writer_panic(
        table in strategy::table(),
        calls in vec(call(), 0..=24),
    ) {
        let Ok(sizer) = sized(&table) else {
            return Ok(());
        };
        let length = sizer.byte_length()?;
        let mut writer = sizer.writer()?;

        let mut parents = Vec::new();
        let mut vectors = Vec::new();
        for call in calls {
            call.apply(&mut writer, &mut parents, &mut vectors);
        }

        if let Ok(bytes) = writer.into_bytes() {
            prop_assert_eq!(bytes.len(), length);
        }
    }
}

const SHORT_OFFSET_TYPES: [OffsetType; 2] = [OffsetType::Uint8, OffsetType::Uint16];

const OFFSET_TYPES: [OffsetType; 3] = [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32];

const ALIGNMENTS: [Alignment; 4] = [
    Alignment::One,
    Alignment::Two,
    Alignment::Four,
    Alignment::Eight,
];

/// Writes a table of an array of `before` bytes and an array of `structs`,
/// with `set_structs()` and with `set_struct_array()`
fn write_structs<const N: usize>(
    offset_type: OffsetType,
    before: usize,
    structs: &[[u8; N]],
    alignment: Alignment,
) -> (Result<Vec<u8>, BuildError>, Result<Vec<u8>, BuildError>) {
    let write = |set: &dyn Fn(&mut TableWriter)| {
        let mut sizer = TableSizer::new(2, TableLayout::DEFAULT.with_offset_type(offset_type))?;
        sizer.add_u8_array(before);
        sizer.add_struct_array(structs.len(), N, alignment);

        let mut writer = sizer.writer()?;
        writer.set_u8_array(0, &vec![7; before]);
        set(&mut writer);
        writer.into_bytes()
    };

    (
        write(&|writer| writer.set_structs(1, structs, |bytes| *bytes, alignment)),
        write(&|writer| writer.set_struct_array(1, structs.as_flattened(), N, alignment)),
    )
}

/// Tables of the layouts that `layouts` generates whose nested tables a
/// `TableWriter` writes in place
fn in_place_tables(
    layouts: impl Strategy<Value = Layout> + 'static,
) -> impl Strategy<Value = Table> {
    strategy::tables(layouts).prop_map(|table| table.nested_in_place())
}

/// Layouts of `uint8` and `uint16` offsets, whose limits a test can reach.
/// Under Miri, only of `uint8` offsets, since writing 64 KiB takes it minutes.
fn short_layouts() -> impl Strategy<Value = Layout> {
    let offset_types = if cfg!(miri) {
        vec![OffsetType::Uint8]
    } else {
        SHORT_OFFSET_TYPES.to_vec()
    };

    strategy::layouts(select(offset_types))
}

/// Fields after which a table's length doesn't depend on where they start:
/// those that aren't padded, from tables of `uint8` offsets, which hold
/// few enough values to fit after others more often than not
fn unpadded_field() -> impl Strategy<Value = Field> {
    let unpadded = |field: &Field| {
        field.alignment() == Alignment::One && !matches!(field, Field::Table { .. })
    };

    strategy::tables(strategy::layouts(Just(OffsetType::Uint8)))
        .prop_filter_map("a table of padded fields", move |table| {
            table.fields.into_iter().find(unpadded)
        })
}

/// Sizes and writes the table as [`Table::write()`] does, but for its nested
/// tables and vector items, which it adds as their bytes and copies whole
fn write_whole(table: &Table) -> Result<Vec<u8>, BuildError> {
    let offset_type = table.layout.offset_type;
    let mut sizer = table.sizer()?;
    let mut nested = Vec::new();
    for (index, field) in table.fields.iter().enumerate() {
        match field {
            Field::Table { nested: item, .. } => {
                let bytes = item.table.write()?;
                sizer.add_table(field.alignment());
                sizer.add_table_bytes(1, bytes.len());
                nested.push(vec![bytes]);
            }
            Field::Vector(items, alignment) => {
                let items = items
                    .iter()
                    .map(|item| item.table.write())
                    .collect::<Result<Vec<_>, _>>()?;
                sizer.add_vector(items.len());
                for item in &items {
                    if let Some(alignment) = alignment {
                        sizer.add_table(*alignment);
                    }
                    sizer.add_table_bytes(1, item.len());
                }
                nested.push(items);
            }
            _ => field.add(&mut sizer, index, offset_type)?,
        }
    }

    let mut writer = sizer.writer()?;
    let mut nested = nested.iter();
    for (index, field) in table.fields.iter().enumerate() {
        match field {
            Field::Table { .. } | Field::Vector(..) => {
                let items = nested.next().expect("the bytes of each nested table");
                write_items_whole(&mut writer, index, field, items);
            }
            _ => field.write(&mut writer, index, offset_type)?,
        }
    }

    writer.into_bytes()
}

/// Writes nested table field `index`, or vector field `index`, from the
/// bytes of its table or items
fn write_items_whole(writer: &mut TableWriter, index: usize, field: &Field, items: &[Vec<u8>]) {
    if let Field::Table { .. } = field {
        writer.set_table(index, field.alignment());
        writer.copy_table(&items[0]);
        return;
    }

    let Field::Vector(_, Some(alignment)) = field else {
        let vector = writer.set_vector(index, items.len());
        for (item, bytes) in items.iter().enumerate() {
            writer.copy_table(bytes);
            writer.set_item_end(vector, item);
        }
        return;
    };

    let vector = writer.set_vector_aligned(index, items.len(), *alignment);
    for (item, bytes) in items.iter().enumerate() {
        writer.copy_table(bytes);
        writer.set_item_end_aligned(vector, item, *alignment);
    }
}

/// The bytes that [`TableWriter::table_bytes()`] returns for a table of
/// `length` bytes in the table's layout, with its version and number of
/// fields
fn table_bytes(table: &Table, length: u64) -> Result<Vec<u8>, BuildError> {
    let layout = table.layout.unversioned();
    let fields = table.fields.len();

    match table.version {
        Some(version) if table.layout.versioned => {
            TableWriter::table_bytes(fields, layout.with_version(version), length)
        }
        _ => TableWriter::table_bytes(fields, layout, length),
    }
}

/// A sizer of the table with every field added
fn sized(table: &Table) -> Result<TableSizer, BuildError> {
    let mut sizer = table.sizer()?;
    table.add_fields(&mut sizer)?;

    Ok(sizer)
}

/// A call of a writer, with any index, count or item
#[derive(Clone, Debug)]
enum Call {
    U8 {
        index: usize,
    },
    F64Array {
        index: usize,
        count: usize,
    },
    BoolArray {
        index: usize,
        count: usize,
    },
    Str {
        index: usize,
        length: usize,
    },
    StructArray {
        index: usize,
        length: usize,
        size: usize,
    },
    Structs {
        index: usize,
        count: usize,
    },
    Table {
        index: usize,
        alignment: Alignment,
    },
    StartTable {
        fields: usize,
    },
    EndTable,
    Vector {
        index: usize,
        count: usize,
    },
    FixedVector {
        index: usize,
        count: usize,
    },
    ItemEnd {
        item: usize,
    },
    AlignedVector {
        index: usize,
        count: usize,
        alignment: Alignment,
    },
    AlignedItemEnd {
        item: usize,
        alignment: Alignment,
    },
    CopyTable {
        length: usize,
    },
    StrVector {
        index: usize,
        count: usize,
    },
    Absent {
        index: usize,
    },
}

fn call() -> impl Strategy<Value = Call> {
    // Mostly small, so that they fit, and sometimes any
    let small = || prop_oneof![4 => 0..8_usize, 1 => any::<usize>()];
    let alignments = select(vec![
        Alignment::One,
        Alignment::Two,
        Alignment::Four,
        Alignment::Eight,
    ]);

    prop_oneof![
        small().prop_map(|index| Call::U8 { index }),
        (small(), 0..8_usize).prop_map(|(index, count)| Call::F64Array { index, count }),
        (small(), 0..8_usize).prop_map(|(index, count)| Call::BoolArray { index, count }),
        (small(), 0..8_usize).prop_map(|(index, length)| Call::Str { index, length }),
        (small(), 0..12_usize, 0..4_usize).prop_map(|(index, length, size)| Call::StructArray {
            index,
            length,
            size
        }),
        (small(), 0..8_usize).prop_map(|(index, count)| Call::Structs { index, count }),
        (small(), alignments.clone())
            .prop_map(|(index, alignment)| Call::Table { index, alignment }),
        small().prop_map(|fields| Call::StartTable { fields }),
        Just(Call::EndTable),
        (small(), small()).prop_map(|(index, count)| Call::Vector { index, count }),
        (small(), 0..8_usize).prop_map(|(index, count)| Call::FixedVector { index, count }),
        small().prop_map(|item| Call::ItemEnd { item }),
        (small(), small(), alignments.clone()).prop_map(|(index, count, alignment)| {
            Call::AlignedVector {
                index,
                count,
                alignment,
            }
        }),
        (small(), alignments)
            .prop_map(|(item, alignment)| Call::AlignedItemEnd { item, alignment }),
        (0..40_usize).prop_map(|length| Call::CopyTable { length }),
        (small(), 0..8_usize).prop_map(|(index, count)| Call::StrVector { index, count }),
        small().prop_map(|index| Call::Absent { index }),
    ]
}

impl Call {
    fn apply(
        self,
        writer: &mut TableWriter,
        parents: &mut Vec<WriterParent>,
        vectors: &mut Vec<VectorPosition>,
    ) {
        match self {
            Self::U8 { index } => writer.set_u8(index, 1),
            Self::F64Array { index, count } => writer.set_f64_array(index, &vec![-0.0; count]),
            Self::BoolArray { index, count } => writer.set_bool_array(index, &vec![true; count]),
            Self::Str { index, length } => writer.set_str(index, &"🦀".repeat(length)),
            Self::StructArray {
                index,
                length,
                size,
            } => writer.set_struct_array(index, &vec![1; length], size, Alignment::Two),
            Self::Structs { index, count } => {
                let to_bytes = |value: &i16| value.to_le_bytes();
                writer.set_structs(index, &vec![-1; count], to_bytes, Alignment::Two);
            }
            Self::Table { index, alignment } => writer.set_table(index, alignment),
            Self::StartTable { fields } => parents.push(writer.start_table(fields)),
            Self::EndTable => {
                if let Some(parent) = parents.pop() {
                    writer.end_table(parent);
                }
            }
            Self::Vector { index, count } => vectors.push(writer.set_vector(index, count)),
            Self::FixedVector { index, count } => {
                writer.set_fixed_vector(index, &vec![[0xa5; 7]; count], |row| *row);
            }
            Self::ItemEnd { item } => {
                if let Some(&vector) = vectors.last() {
                    writer.set_item_end(vector, item);
                }
            }
            Self::AlignedVector {
                index,
                count,
                alignment,
            } => vectors.push(writer.set_vector_aligned(index, count, alignment)),
            Self::AlignedItemEnd { item, alignment } => {
                if let Some(&vector) = vectors.last() {
                    writer.set_item_end_aligned(vector, item, alignment);
                }
            }
            Self::CopyTable { length } => writer.copy_table(&vec![0xa5; length]),
            Self::StrVector { index, count } => {
                let strings: Vec<String> = (0..count).map(|length| "é".repeat(length)).collect();
                writer.set_str_vector(index, &strings);
            }
            Self::Absent { index } => writer.set_absent(index),
        }
    }
}

#[test]
fn test_pads_a_struct_array_a_nested_table_and_a_vector_as_table_builder_counts_their_padding() {
    // A uint8 leaves the uint32[] 3 bytes short of its alignment, the array
    // leaves the structs 2 bytes short of theirs, and the structs leave the
    // nested table of float64s 6 bytes short
    let nested = |fields| Nested {
        from: Source::Builder,
        table: Table {
            layout: Layout::headerless(OffsetType::Uint16),
            version: None,
            fields,
            missing: None,
        },
    };
    let table = Table {
        layout: Layout {
            sized: true,
            versioned: true,
            offset_type: OffsetType::Uint16,
        },
        version: Some(7),
        fields: vec![
            Field::U8(1),
            Field::U32Array(vec![2, 3]),
            Field::StructArray {
                types: vec![ScalarType::U16, ScalarType::F64],
                items: vec![vec![Field::U16(4), Field::F64(5.0)]],
            },
            Field::Table {
                nested: nested(vec![Field::F64Array(vec![6.0])]),
                alignment: None,
            },
            Field::Vector(vec![nested(vec![Field::String("🦀".to_owned())])], None),
        ],
        missing: None,
    };

    #[rustfmt::skip]
    let expected = [
        // The length, the version and the offsets of the fields
        76, 0, 7, 0, 14, 0, 18, 0, 30, 0, 48, 0, 64, 0,
        // The uint8, the padding, the count and the uint32s
        1, 0, 0, 0, 2, 0, 2, 0, 0, 0, 3, 0, 0, 0,
        // The padding, the count and the struct of a uint16 and a float64
        0, 0, 1, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0x14, 0x40,
        // The padding, and the nested table: its offset, its padding, the
        // count and the float64
        0, 0, 0, 0, 0, 0,
        6, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0x18, 0x40,
        // The vector's count and end, and its item: its offset, and the
        // string's length and bytes
        1, 0, 12, 0, 2, 0, 4, 0, 0xf0, 0x9f, 0xa6, 0x80,
    ];

    let bytes = table.write().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(table.to_bytes().unwrap(), expected);
    assert_eq!(common::read::read_table(&bytes, &table), Ok(table));
}

#[test]
fn test_names_the_last_root_field_and_the_whole_length_of_a_table_too_long() {
    // A vector of three items of 102 bytes, which is too long for `uint8`
    // offsets after its second item, and makes the table 314 bytes, and 315
    // with the field after it
    let item = Nested {
        from: Source::Builder,
        table: Table {
            layout: Layout::headerless(OffsetType::Uint8),
            version: None,
            fields: vec![Field::U8Array(vec![0; 100])],
            missing: None,
        },
    };
    let table = Table {
        layout: Layout::headerless(OffsetType::Uint8),
        version: None,
        fields: vec![
            Field::U8(1),
            Field::Vector(vec![item; 3], None),
            Field::U8(2),
        ],
        missing: None,
    };

    let sized = BuildError::TooLong {
        index: 2,
        length: 315,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(table.write(), Err(sized));
    // TableBuilder checks each field as it's set
    let built = BuildError::TooLong {
        index: 1,
        length: 314,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(table.to_bytes(), Err(built));
}

#[test]
fn test_rejects_a_table_of_uint32_offsets_past_4_gib_before_allocating_it() {
    // The table would hold its offset, its count and 2^30 uint32s
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_u32_array(1 << 30);

    let error = BuildError::TooLong {
        index: 0,
        length: 4_294_967_304,
        offset_type: OffsetType::Uint32,
    };
    assert_eq!(sizer.byte_length(), Err(error));
    assert_eq!(sizer.writer().unwrap_err(), error);
    assert_eq!(
        error.to_string(),
        "The table's length at field 1 is 4294967304 bytes, too long for uint32 offsets"
    );
}

#[test]
fn test_counts_lengths_past_any_usize_without_overflowing() {
    let mut sizer = TableSizer::new(4, TableLayout::DEFAULT).unwrap();
    sizer.add_u8();
    sizer.add_f64_array(usize::MAX);
    sizer.add_vector(usize::MAX);
    for _ in 0..3 {
        let parent = sizer.start_table(usize::MAX);
        sizer.add_struct_array(usize::MAX, usize::MAX, Alignment::Eight);
        sizer.add_table(Alignment::Eight);
        sizer.end_table(parent);
    }
    sizer.add_str("x");

    let error = BuildError::TooLong {
        index: 3,
        length: u64::MAX,
        offset_type: OffsetType::Uint32,
    };
    assert_eq!(sizer.byte_length(), Err(error));
    assert_eq!(sizer.writer().unwrap_err(), error);
}

#[test]
fn test_table_bytes_fail_past_what_their_offsets_address_naming_the_last_field() {
    for offset_type in [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32] {
        let max = u64::from(offset_type.max_value());
        let layout = TableLayout::DEFAULT.with_offset_type(offset_type);
        let error = BuildError::TooLong {
            index: 2,
            length: max + 1,
            offset_type,
        };

        assert_eq!(TableWriter::table_bytes(3, layout, max + 1), Err(error));
        let versioned = layout.sized().with_version(0);
        assert_eq!(
            TableWriter::table_bytes(3, versioned.with_version(1), max + 1),
            Err(error)
        );
        // Allocating 4 GiB would take long, and fail on 32-bit hosts
        if offset_type != OffsetType::Uint32 {
            let width = offset_type.size();
            let bytes = TableWriter::table_bytes(3, versioned.with_version(1), max).unwrap();
            assert_eq!(bytes.len(), 2 * width);
            assert!(bytes[..width].iter().all(|&byte| byte == 0xff));
        }
    }

    // A table of no fields fails naming field 0, as the sizer does
    let error = TableWriter::table_bytes(0, TableLayout::DEFAULT, u64::MAX).unwrap_err();
    assert_matches!(error, BuildError::TooLong { index: 0, .. });
}

#[test]
fn test_table_bytes_reject_a_header_or_a_version_as_the_sizer_does() {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
    assert_eq!(
        TableWriter::table_bytes(256, layout, 0).unwrap_err(),
        TableSizer::new(256, layout).unwrap_err()
    );

    let versioned = layout.with_version(0);
    assert_eq!(
        TableWriter::table_bytes(1, versioned.with_version(256), 0).unwrap_err(),
        TableSizer::new(1, versioned.with_version(256)).unwrap_err()
    );
    assert_eq!(
        TableWriter::table_bytes(255, versioned.with_version(1), 0).unwrap_err(),
        TableSizer::new(255, versioned.with_version(1)).unwrap_err()
    );
}

#[test]
fn test_rejects_a_header_too_long_for_its_offsets_as_table_builder_does() {
    for (offset_type, max) in [(OffsetType::Uint8, 0xff), (OffsetType::Uint16, 0xffff)] {
        let width = offset_type.size();

        for sized in [false, true] {
            let layout = TableLayout::DEFAULT.with_offset_type(offset_type);
            let layout = if sized { layout.sized() } else { layout };
            let fields = max / width - usize::from(sized);

            assert!(TableSizer::new(fields, layout).is_ok());
            assert_eq!(
                TableSizer::new(fields + 1, layout).unwrap_err(),
                TableBuilder::new(fields + 1, layout).unwrap_err()
            );

            let versioned = layout.with_version(0);
            assert!(TableSizer::new(fields - 1, versioned).is_ok());
            assert_eq!(
                TableSizer::new(fields, versioned).unwrap_err(),
                TableBuilder::new(fields, versioned).unwrap_err()
            );
        }
    }

    assert_eq!(
        TableSizer::new(usize::MAX, TableLayout::DEFAULT).unwrap_err(),
        TableBuilder::new(usize::MAX, TableLayout::DEFAULT).unwrap_err()
    );
}

#[test]
fn test_rejects_a_version_too_large_for_its_slot_as_table_builder_does() {
    for (offset_type, version) in [(OffsetType::Uint8, 0x100), (OffsetType::Uint16, 0x1_0000)] {
        let layout = TableLayout::DEFAULT
            .with_offset_type(offset_type)
            .with_version(0);

        let error = BuildError::VersionTooLarge {
            version,
            offset_type,
        };
        assert_eq!(
            TableSizer::new(1, layout.with_version(version)).unwrap_err(),
            error
        );
        assert_eq!(
            TableBuilder::new(1, layout.with_version(version)).unwrap_err(),
            error
        );
        assert!(TableSizer::new(1, layout.with_version(version - 1)).is_ok());
    }
}

#[test]
fn test_fails_for_a_string_longer_than_the_one_sized() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_str("a");
    let mut writer = sizer.writer().unwrap();
    writer.set_str(0, "ab");

    // The offset and length were written before the string didn't fit
    let error = BuildError::NotAsSized {
        written: 8,
        length: 9,
    };
    assert_eq!(writer.into_bytes(), Err(error));
}

#[test]
fn test_keeps_the_first_error_when_writing_more_strings() {
    let mut sizer = TableSizer::new(2, TableLayout::DEFAULT).unwrap();
    sizer.add_str("");
    sizer.add_str("");

    // The two offsets and the first length leave four bytes for five.
    let mut writer = sizer.writer().unwrap();
    writer.set_str(0, "abcde");
    writer.set_str(1, "x");
    writer.set_str(2, "");
    assert_eq!(
        writer.into_bytes(),
        Err(BuildError::NotAsSized {
            written: 12,
            length: 16,
        })
    );

    let mut writer = sizer.writer().unwrap();
    writer.set_str(2, "");
    writer.set_str(0, "abcde");
    assert_eq!(
        writer.into_bytes(),
        Err(BuildError::TooManyFields { fields: 2 })
    );
}

/// Strings, items of vectors of strings and structs of each length are
/// written as they are, up to the end of the table, and fail without writing
/// a byte past it when they're a byte longer than sized. Up to 16 bytes,
/// the items and the structs are copied by their ends, and past 16 whole.
#[test]
fn test_writes_strings_and_structs_of_every_length_up_to_the_tables_end() {
    let bytes: Vec<u8> = (b'a'..=b'z').chain(b'A'..=b'Z').collect();
    let slot = |value: usize| u32::try_from(value).unwrap().to_le_bytes();

    for length in 0..bytes.len() {
        let string = str::from_utf8(&bytes[..length]).unwrap();
        let longer = str::from_utf8(&bytes[..=length]).unwrap();

        let mut sizer = TableSizer::new(4, TableLayout::DEFAULT).unwrap();
        sizer.add_u8();
        sizer.add_str(string);
        sizer.add_str_vector(&[string]);
        sizer.add_struct(length);
        let mut writer = sizer.writer().unwrap();
        writer.set_u8(0, 0xff);
        writer.set_str(1, string);
        writer.set_str_vector(2, &[string]);
        writer.set_struct(3, &bytes[..length]);

        let mut table = [16, 17, 21 + length, 29 + 2 * length].map(slot).concat();
        table.push(0xff);
        table.extend_from_slice(&slot(length));
        table.extend_from_slice(string.as_bytes());
        table.extend_from_slice(&[slot(1), slot(8 + length)].concat());
        table.extend_from_slice(string.as_bytes());
        table.extend_from_slice(&bytes[..length]);
        assert_eq!(writer.into_bytes(), Ok(table), "{length} bytes");

        let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
        sizer.add_str(string);
        let mut writer = sizer.writer().unwrap();
        writer.set_str(0, longer);
        let error = BuildError::NotAsSized {
            written: 8,
            length: 8 + length,
        };
        assert_eq!(writer.into_bytes(), Err(error), "string of {length} bytes");

        let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
        sizer.add_str_vector(&[string]);
        let mut writer = sizer.writer().unwrap();
        writer.set_str_vector(0, &[longer]);
        let error = BuildError::NotAsSized {
            written: 12,
            length: 12 + length,
        };
        assert_eq!(writer.into_bytes(), Err(error), "item of {length} bytes");

        let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
        sizer.add_struct(length);
        let mut writer = sizer.writer().unwrap();
        writer.set_struct(0, &bytes[..=length]);
        let error = BuildError::NotAsSized {
            written: 4,
            length: 4 + length,
        };
        assert_eq!(writer.into_bytes(), Err(error), "struct of {length} bytes");
    }
}

#[test]
fn test_fails_for_fields_shorter_than_those_sized() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_str("ab");
    let mut writer = sizer.writer().unwrap();
    writer.set_str(0, "a");

    let error = writer.into_bytes().unwrap_err();
    assert_eq!(
        error,
        BuildError::NotAsSized {
            written: 9,
            length: 10
        }
    );
    assert_eq!(
        error.to_string(),
        "The fields wrote 9 of the table's 10 bytes"
    );
}

#[test]
fn test_fails_for_a_field_past_its_tables_fields() {
    let mut sizer = TableSizer::new(2, TableLayout::DEFAULT).unwrap();
    sizer.add_u8();
    sizer.add_table(Alignment::One);
    let parent = sizer.start_table(1);
    sizer.add_u8();
    sizer.end_table(parent);

    let mut writer = sizer.writer().unwrap();
    writer.set_u8(0, 1);
    writer.set_table(1, Alignment::One);
    let parent = writer.start_table(1);
    writer.set_u8(1, 2);
    writer.end_table(parent);

    assert_eq!(
        writer.into_bytes(),
        Err(BuildError::TooManyFields { fields: 1 })
    );
}

fn compare_fixed_vector<const N: usize>(offset: OffsetType, count: usize) {
    let layout = TableLayout::DEFAULT
        .with_offset_type(offset)
        .sized()
        .with_version(0);
    // The first scalar leaves the vector unaligned. The last checks
    // where the writer resumes after its final item.
    let mut sizer = TableSizer::new(3, layout).unwrap();
    sizer.add_u8();
    sizer.add_vector(count);
    sizer.add_table_bytes(count, N);
    sizer.add_u16();

    // Two header slots, three fields, the count, two scalars, and the items.
    let length = 6 * offset.size() + 3 + count * (offset.size() + N);
    if length > offset.max_value() as usize {
        assert_matches!(sizer.writer(), Err(BuildError::TooLong { .. }));
        return;
    }
    assert_eq!(sizer.byte_length().unwrap(), length);

    let rows = (0..count)
        .map(|i| std::array::from_fn::<u8, N, _>(|j| (i + j).to_le_bytes()[0]))
        .collect::<Vec<_>>();
    let mut normal = sizer.writer().unwrap();
    normal.set_u8(0, 0x80);
    let position = normal.set_vector(1, count);
    for (i, row) in rows.iter().enumerate() {
        normal.copy_table(row);
        normal.set_item_end(position, i);
    }
    normal.set_u16(2, 0xabcd);

    let mut fixed = sizer.writer().unwrap();
    fixed.set_u8(0, 0x80);
    fixed.set_fixed_vector(1, &rows, |row| *row);
    fixed.set_u16(2, 0xabcd);

    assert_eq!(fixed.into_bytes().unwrap(), normal.into_bytes().unwrap());
}

#[test]
fn fixed_vectors_match_the_separate_writes_of_ends_and_bodies() {
    for offset in [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32] {
        for n in [0, 1, 2, 9] {
            compare_fixed_vector::<0>(offset, n);
            compare_fixed_vector::<7>(offset, n);
            compare_fixed_vector::<28>(offset, n);
            compare_fixed_vector::<128>(offset, n);
        }
    }

    // Exactly 255 bytes and one item too many, with and without bodies.
    for n in [123, 124] {
        compare_fixed_vector::<1>(OffsetType::Uint8, n);
    }
    for n in [246, 247] {
        compare_fixed_vector::<0>(OffsetType::Uint8, n);
    }

    // Exactly 65,535 bytes and one item too many. Writing 64 KiB takes
    // minutes under Miri.
    if !cfg!(miri) {
        for n in [2184, 2185] {
            compare_fixed_vector::<28>(OffsetType::Uint16, n);
        }
    }
}

#[test]
fn fixed_vector_ends_in_a_nested_table_are_relative_to_the_vector() {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
    let mut sizer = TableSizer::new(2, layout).unwrap();
    sizer.add_table(Alignment::One);
    let parent = sizer.start_table(2);
    sizer.add_vector(2);
    sizer.add_table_bytes(2, 2);
    sizer.add_u8();
    sizer.end_table(parent);
    sizer.add_u8();

    let mut writer = sizer.writer().unwrap();
    writer.set_table(0, Alignment::One);
    let parent = writer.start_table(2);
    writer.set_fixed_vector(0, &[7, 9], |&value| [1, value]);
    writer.set_u8(1, 0xab);
    writer.end_table(parent);
    writer.set_u8(1, 0xcd);

    // Root offsets 2 and 12, nested offsets 2 and 9, vector ends 5 and 7.
    assert_eq!(
        writer.into_bytes().unwrap(),
        [2, 12, 2, 9, 2, 5, 7, 1, 7, 1, 9, 0xab, 0xcd],
    );
}

#[test]
fn a_fixed_vector_converts_even_empty_tables_in_input_order() {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
    let mut sizer = TableSizer::new(1, layout).unwrap();
    sizer.add_vector(3);
    sizer.add_table_bytes(3, 0);

    let mut writer = sizer.writer().unwrap();
    let mut values = Vec::new();
    writer.set_fixed_vector(0, &[7, 4, 9], |&value| {
        values.push(value);
        []
    });

    // The count and three end slots occupy four bytes. All items end there.
    assert_eq!(writer.into_bytes().unwrap(), [1, 3, 4, 4, 4]);
    assert_eq!(values, [7, 4, 9]);
}

#[test]
fn fixed_vectors_reject_mismatched_sizes_and_bad_indices() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_vector(1);
    sizer.add_table_bytes(1, 4);
    for (index, n) in [(0, 0), (0, 2), (1, 1), (usize::MAX, 1)] {
        let mut writer = sizer.writer().unwrap();
        writer.set_fixed_vector(index, &[42_u32, 77][..n], |x| x.to_le_bytes());
        let result = writer.into_bytes();
        if index == 0 {
            assert_matches!(result, Err(BuildError::NotAsSized { .. }));
        } else {
            assert_eq!(result, Err(BuildError::TooManyFields { fields: 1 }));
        }
    }
}

#[test]
fn a_fixed_vector_rejects_an_end_region_that_would_wrap() {
    // A unit slice needs no storage, so its slot count can exceed usize::MAX / 4.
    let items = [(); usize::MAX / 4 + 1];
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_vector(0);
    let mut writer = sizer.writer().unwrap();
    writer.set_fixed_vector(0, &items, |()| []);
    assert_matches!(writer.into_bytes(), Err(BuildError::NotAsSized { .. }));
}

#[test]
fn a_panicking_conversion_cannot_publish_partial_fixed_vector_items() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_vector(3);
    sizer.add_table_bytes(3, 4);
    let mut writer = sizer.writer().unwrap();

    let conversion = catch_unwind(AssertUnwindSafe(|| {
        writer.set_fixed_vector(0, &[1_u32, 2, 3], |value| {
            assert_ne!(*value, 2, "interrupted conversion");
            value.to_le_bytes()
        });
    }));

    assert!(conversion.is_err());
    assert_matches!(writer.into_bytes(), Err(BuildError::NotAsSized { .. }));
}

#[test]
fn test_fails_for_an_item_past_its_vectors_items() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_vector(1);
    let parent = sizer.start_table(0);
    sizer.end_table(parent);

    let mut writer = sizer.writer().unwrap();
    let vector = writer.set_vector(0, 1);
    let parent = writer.start_table(0);
    writer.end_table(parent);
    writer.set_item_end(vector, 1);

    assert_eq!(
        writer.into_bytes(),
        Err(BuildError::NotAsSized {
            written: 12,
            length: 12
        })
    );
}

#[test]
fn test_rejects_an_array_of_0_byte_structs_from_the_sizer_as_table_builder_does() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_struct_array(2, 0, Alignment::One);

    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    let error = builder
        .set_struct_array(Vec::new(), 0, Alignment::One)
        .unwrap_err();
    assert_eq!(sizer.byte_length(), Err(error));
    assert_eq!(sizer.writer().unwrap_err(), error);
}

#[test]
fn test_sizes_and_writes_a_struct_of_0_bytes_at_the_next_fields_offset() {
    let mut sizer = TableSizer::new(2, TableLayout::DEFAULT).unwrap();
    sizer.add_struct(0);
    sizer.add_u8();
    let mut writer = sizer.writer().unwrap();
    writer.set_struct(0, &[]);
    writer.set_u8(1, 7);

    let mut builder = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    builder.set_struct(&[][..]).unwrap();
    builder.set_u8(7).unwrap();

    // Both fields' offsets are 8, after the two offsets
    let expected = vec![8, 0, 0, 0, 8, 0, 0, 0, 7];
    assert_eq!(writer.into_bytes(), Ok(expected.clone()));
    assert_eq!(builder.to_bytes(), Ok(expected));
}

#[test]
fn rejects_a_struct_array_whose_byte_length_would_wrap() {
    // All the input elements fit in zero bytes, but their output does not fit.
    let items = [(); usize::MAX / 4 + 1];
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_struct_array(0, 4, Alignment::Four);
    let mut writer = sizer.writer().unwrap();
    writer.set_structs(0, &items, |()| [0; 4], Alignment::Four);
    assert_matches!(writer.into_bytes(), Err(BuildError::NotAsSized { .. }));
}

#[test]
fn a_panicking_conversion_cannot_publish_partial_structs() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_struct_array(3, 4, Alignment::Four);
    let mut writer = sizer.writer().unwrap();

    let conversion = catch_unwind(AssertUnwindSafe(|| {
        writer.set_structs(
            0,
            &[1_u32, 2, 3],
            |value| {
                assert_ne!(*value, 2, "interrupted conversion");
                value.to_le_bytes()
            },
            Alignment::Four,
        );
    }));

    assert!(conversion.is_err());
    assert_matches!(writer.into_bytes(), Err(BuildError::NotAsSized { .. }));
}

#[test]
fn test_fails_for_structs_of_0_bytes_as_for_their_bytes() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_struct_array(2, 2, Alignment::One);
    let mut from_structs = sizer.writer().unwrap();
    from_structs.set_structs(0, &[(), ()], |&()| [], Alignment::One);
    let mut from_bytes = sizer.writer().unwrap();
    from_bytes.set_struct_array(0, &[], 0, Alignment::One);

    let error = BuildError::NotWholeStructs { length: 0, size: 0 };
    assert_eq!(from_structs.into_bytes(), Err(error));
    assert_eq!(from_bytes.into_bytes(), Err(error));
}

/// `set_structs()` takes each item by reference, so the items can be any
/// type, such as one that holds a string, that converts into the structs
#[test]
fn test_writes_structs_from_items_that_arent_copy() {
    let items = [(String::from("a"), 1_u16), (String::from("b"), 2)];
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_struct_array(items.len(), 2, Alignment::Two);
    let mut from_items = sizer.writer().unwrap();
    from_items.set_structs(0, &items, |(_, value)| value.to_le_bytes(), Alignment::Two);
    let mut from_bytes = sizer.writer().unwrap();
    from_bytes.set_struct_array(0, &[1, 0, 2, 0], 2, Alignment::Two);

    assert_eq!(from_items.into_bytes(), from_bytes.into_bytes());
}

#[test]
fn test_fails_for_bytes_that_arent_whole_structs_as_table_builder_does() {
    for (length, size) in [(5, 2), (4, 0), (0, 0)] {
        let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
        sizer.add_struct_array(2, 2, Alignment::One);
        let mut writer = sizer.writer().unwrap();
        writer.set_struct_array(0, &vec![0; length], size, Alignment::One);

        let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
        let error = builder
            .set_struct_array(vec![0; length], size, Alignment::One)
            .unwrap_err();
        assert_eq!(writer.into_bytes(), Err(error));
    }
}
