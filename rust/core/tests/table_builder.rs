//! Builders write any table that fits in its offset type, and reject what
//! they can't write with a `BuildError` from the setter, leaving the
//! builder as it was. The examples document the errors.

mod common;

use common::{
    description::{Field, Layout, Nested, ScalarType, Source, Table},
    read::read_table,
    strategy,
};
use proptest::{
    prelude::*,
    sample::{Index, select},
};
use std::thread;

use tafla::{
    Alignment, BuildError, InPlaceTable, NestedTable, OffsetType, TableBuilder, TableLayout,
    TableReader, TableSizer,
};

proptest! {
    #![proptest_config(common::config())]

    /// After any fields, a field as long as fits is written and reads back,
    /// and a unit longer is rejected with the length that it would make
    /// the table
    #[test]
    fn test_the_longest_field_that_fits_is_written_and_a_unit_more_is_rejected(
        table in tables_of_short_offsets(),
        long in long_field(),
    ) {
        let offset_type = table.layout.offset_type;
        let max = offset_type.max_value() as usize;
        let unit = long.unit(offset_type.size());

        // The fields can leave no room for even the empty field
        let empty = with_field(&table, long.field(0));
        let empty_bytes = empty.to_bytes();
        prop_assume!(empty_bytes.is_ok());
        let empty_bytes = empty_bytes.unwrap();

        let units = (max - empty_bytes.len()) / unit;
        let longest = with_field(&table, long.field(units));
        let bytes = longest.to_bytes().unwrap();
        prop_assert!(max - unit < bytes.len() && bytes.len() <= max, "{} bytes", bytes.len());

        let read = read_table(&bytes, &longest);
        prop_assert_eq!(read.as_ref(), Ok(&longest));

        let too_long = long.field(units + 1);
        let mut builder = empty.builder().unwrap();
        for field in &table.fields {
            field.set(&mut builder).unwrap();
        }

        let length = empty_bytes.len() + (units + 1) * unit;
        let error = BuildError::TooLong {
            index: table.fields.len(),
            length: length as u64,
            offset_type,
        };
        prop_assert_eq!(too_long.set(&mut builder), Err(error));

        empty.fields.last().unwrap().set(&mut builder).unwrap();
        prop_assert_eq!(builder.to_bytes(), Ok(empty_bytes));
    }

    /// A field longer than the offsets address on its own, set after any of
    /// the fields, is rejected, and the builder writes the same table once
    /// the other fields are set
    #[test]
    fn test_a_field_too_long_for_the_offset_type_is_rejected_and_leaves_the_builder_as_it_was(
        table in tables_of_short_offsets(),
        long in long_field(),
        at in any::<Index>(),
    ) {
        prop_assume!(!table.fields.is_empty());

        let offset_type = table.layout.offset_type;
        let max = offset_type.max_value() as usize;
        let too_long = long.field(max / long.unit(offset_type.size()) + 1);
        let at = at.index(table.fields.len());

        let mut builder = table.builder().unwrap();
        for field in &table.fields[..at] {
            field.set(&mut builder).unwrap();
        }

        let error = too_long.set(&mut builder).unwrap_err();
        prop_assert!(
            matches!(
                error,
                BuildError::TooLong { index, length, offset_type: size }
                    if index == at && length > max as u64 && size == offset_type
            ),
            "{:?}",
            error
        );

        for field in &table.fields[at..] {
            field.set(&mut builder).unwrap();
        }

        prop_assert_eq!(builder.to_bytes(), table.to_bytes());
    }

    /// A table nested from its builder, borrowed or owned, writes the same
    /// parent as from its bytes: the builder is written in place when it
    /// has the parent's offset type and no header, and copied otherwise. The
    /// table starts at the alignment it's set with and holds its bytes, and
    /// the vector's items read back as its bytes.
    #[test]
    fn test_a_table_nested_from_its_builder_writes_the_same_parent_as_from_its_bytes(
        table in strategy::table(),
        before in 0..=7_usize,
    ) {
        let bytes = table.to_bytes();
        prop_assume!(bytes.is_ok());
        let bytes = bytes.unwrap();

        // Of the table's offset type when the parent fits in it, so that a
        // builder without a header is written in place whatever its offset
        // type, and otherwise of uint32 offsets
        let mut offset_type = table.layout.offset_type;
        if longest_parent(offset_type, before, bytes.len()) > offset_type.max_value() as usize {
            offset_type = OffsetType::Uint32;
        }
        let layout = TableLayout::DEFAULT.with_offset_type(offset_type);

        let borrowed = table.build()?;
        let from_borrowed = parent_of(|| (&borrowed).into(), before, layout)?;
        let from_owned = parent_of(|| table.build().unwrap().into(), before, layout)?;
        let from_bytes = parent_of(|| bytes.as_slice().into(), before, layout)?;
        prop_assert_eq!(&from_borrowed, &from_bytes);
        prop_assert_eq!(&from_owned, &from_bytes);

        let reader = TableReader::new(&from_bytes, layout);
        let nested = reader.root_offset(1)?;
        prop_assert_eq!(nested % 8, 0);
        prop_assert_eq!(&from_bytes[nested..nested + bytes.len()], bytes.as_slice());

        let vector = reader.get_vector(reader.root_offset(2)?)?;
        let items = vector.iter().collect::<Result<Vec<_>, _>>()?;
        prop_assert_eq!(items, [bytes.as_slice(); 2]);
    }

    /// Tables nested from builders and recorded in place, with
    /// `set_table_with()` and `set_vector_with()`, write the bytes that their
    /// builders write, and fail as they fail, for tables of any offset type
    /// and of short ones, whose limits the fields reach. A vector whose
    /// count and items' ends alone make its table too long fails before its
    /// items, where its builders fail for them or count them too. Nesting
    /// every table
    /// as one that's written in place records most of them in place, and
    /// the tables as they're generated mix them with tables from bytes and
    /// builders of other layouts.
    #[test]
    fn test_tables_recorded_in_place_write_what_their_builders_write(
        table in prop_oneof![strategy::table(), tables_of_short_offsets()],
        nested_in_place in any::<bool>(),
    ) {
        let table = if nested_in_place { table.nested_in_place() } else { table };

        let in_place = table.to_bytes_in_place();
        let from_builders = table.to_bytes();

        if !fails_before_its_items(&in_place, &from_builders) {
            prop_assert_eq!(in_place, from_builders);
        }
    }
}

/// Whether a table recorded in place failed for a vector whose count and
/// items' ends alone make its table too long, which fails before its items
/// are recorded: with that length, where its builders failed for the vector
/// with its items too, which is longer, or for an item of it first
fn fails_before_its_items(
    in_place: &Result<Vec<u8>, BuildError>,
    from_builders: &Result<Vec<u8>, BuildError>,
) -> bool {
    let (
        Err(BuildError::TooLong {
            index,
            length,
            offset_type,
        }),
        Err(BuildError::TooLong {
            index: builder_index,
            length: builder_length,
            offset_type: builder_offset_type,
        }),
    ) = (in_place, from_builders)
    else {
        return false;
    };

    let same_field = index == builder_index && offset_type == builder_offset_type;
    !same_field || length < builder_length
}

/// A parent of `before` bytes in a `uint8[]`, the table at alignment 8, and a
/// vector of the table twice
fn parent_of<'a>(
    table: impl Fn() -> NestedTable<'a>,
    before: usize,
    layout: TableLayout,
) -> Result<Vec<u8>, BuildError> {
    let mut parent = TableBuilder::new(3, layout)?;
    parent.set_u8_array(vec![0; before])?;
    parent.set_table_aligned(table(), Alignment::Eight)?;
    parent.set_vector([table(), table()])?;

    parent.to_bytes()
}

/// The most bytes that `parent_of()` writes for a table of `length` bytes,
/// with `offset_type` offsets
const fn longest_parent(offset_type: OffsetType, before: usize, length: usize) -> usize {
    let width = offset_type.size();
    let offsets = 3 * width;
    let array = width + before;
    let table = (8 - 1) + length;
    let vector = 3 * width + 2 * length;

    offsets + array + table + vector
}

/// Tables of `uint8` and `uint16` offsets, whose limits a test can reach.
/// Under Miri, only of `uint8` offsets: writing 64 KiB, and reading it back
/// on a big-endian target, takes it minutes, and the examples reach the limit
/// of `uint16` offsets.
fn tables_of_short_offsets() -> impl Strategy<Value = Table> {
    let offset_types = if cfg!(miri) {
        vec![OffsetType::Uint8]
    } else {
        vec![OffsetType::Uint8, OffsetType::Uint16]
    };

    strategy::tables(strategy::layouts(select(offset_types)))
}

fn with_field(table: &Table, field: Field) -> Table {
    let mut table = table.clone();
    table.fields.push(field);

    table
}

/// A field whose byte length grows by a unit with each of its units
#[derive(Clone, Copy, Debug)]
enum LongField {
    Bytes,
    Floats,
    String,
    /// An array of structs of a `u16` and a `u8`, of 3 bytes aligned to 2
    Structs,
    /// A vector of empty tables, each an end of its own
    EmptyItems,
    /// A vector of a table of bytes, from its builder
    Item,
    /// A table of bytes, nested from its bytes
    NestedBytes,
    /// A table of bytes, nested from its builder
    NestedBuilder,
    /// A vector of one string
    VectorString,
    /// A vector of empty strings, each an end of its own
    EmptyStrings,
}

fn long_field() -> impl Strategy<Value = LongField> {
    select(vec![
        LongField::Bytes,
        LongField::Floats,
        LongField::String,
        LongField::Structs,
        LongField::EmptyItems,
        LongField::Item,
        LongField::NestedBytes,
        LongField::NestedBuilder,
        LongField::VectorString,
        LongField::EmptyStrings,
    ])
}

impl LongField {
    fn field(self, units: usize) -> Field {
        let bytes = || vec![Field::U8Array(vec![0; units])];

        match self {
            Self::Bytes => Field::U8Array(vec![0; units]),
            Self::Floats => Field::F64Array(vec![0.0; units]),
            Self::String => Field::String("a".repeat(units)),
            Self::Structs => Field::StructArray {
                types: vec![ScalarType::U16, ScalarType::U8],
                items: vec![vec![Field::U16(1), Field::U8(2)]; units],
            },
            Self::EmptyItems => Field::Vector(
                vec![nested(Source::Bytes, Vec::new()); units],
                Alignment::One,
            ),
            Self::Item => Field::Vector(vec![nested(Source::Builder, bytes())], Alignment::One),
            Self::NestedBytes => Field::Table {
                nested: nested(Source::Bytes, bytes()),
                alignment: None,
            },
            Self::NestedBuilder => Field::Table {
                nested: nested(Source::Builder, bytes()),
                alignment: None,
            },
            Self::VectorString => Field::StringVector(vec!["a".repeat(units)]),
            Self::EmptyStrings => Field::StringVector(vec![String::new(); units]),
        }
    }

    /// The bytes that each unit adds in a table of `width`-byte offsets
    const fn unit(self, width: usize) -> usize {
        match self {
            Self::Floats => 8,
            Self::Structs => 3,
            Self::EmptyItems | Self::EmptyStrings => width,
            _ => 1,
        }
    }
}

/// A table of `fields` with no header and `uint32` offsets, which fits in any
/// parent
const fn nested(from: Source, fields: Vec<Field>) -> Nested {
    Nested {
        from,
        table: Table {
            layout: Layout::headerless(OffsetType::Uint32),
            version: None,
            fields,
            missing: None,
        },
    }
}

// The conformance suite's rejections give the kinds and numbers of the
// errors of tables that builders reject, which every runtime reports, and
// the neighbouring tables that they build. These examples are Rust's own:
// its messages, and counts as large as a usize.

#[test]
fn test_describe_build_errors() {
    let cases = [
        (
            BuildError::VersionTooLarge {
                version: 256,
                offset_type: OffsetType::Uint8,
            },
            "Version 256 doesn't fit in a uint8 slot",
        ),
        (
            BuildError::HeaderTooLong {
                fields: 256,
                offset_type: OffsetType::Uint8,
            },
            "A header of 256 fields doesn't fit in uint8 offsets",
        ),
        (
            BuildError::TooManyFields { fields: 1 },
            "Can't add field 2 to a table of 1",
        ),
        (
            BuildError::TooLong {
                index: 1,
                length: 256,
                offset_type: OffsetType::Uint8,
            },
            "The table's length at field 2 is 256 bytes, too long for uint8 offsets",
        ),
        (
            BuildError::Incomplete { set: 2, fields: 3 },
            "Only 2 of the table's 3 fields were set",
        ),
        (
            BuildError::TooDeep { index: 1 },
            "Field 2 records a table in place more than 256 tables deep",
        ),
        (
            BuildError::NotWholeStructs { length: 5, size: 2 },
            "5 bytes aren't a whole number of 2-byte structs",
        ),
        (
            BuildError::NotWholeStructs { length: 4, size: 0 },
            "A struct can't be 0 bytes",
        ),
    ];

    for (error, message) in cases {
        assert_eq!(error.to_string(), message);
    }
}

/// A field that a builder rejects leaves it as it was, whatever the error
#[test]
fn test_a_rejected_field_leaves_the_builder_as_it_was() {
    let mut full = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    full.set_u8(1).unwrap();
    let bytes = full.to_bytes().unwrap();
    assert_eq!(full.set_u8(2), Err(BuildError::TooManyFields { fields: 1 }));
    assert_eq!(full.to_bytes().unwrap(), bytes);

    let mut structs = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    assert_eq!(
        structs.set_struct_array(&[0; 5], 2, Alignment::One),
        Err(BuildError::NotWholeStructs { length: 5, size: 2 })
    );
    structs
        .set_struct_array(&[1, 2, 3, 4], 2, Alignment::Two)
        .unwrap();
    assert_eq!(
        structs.to_bytes().unwrap(),
        [4, 0, 0, 0, 2, 0, 0, 0, 1, 2, 3, 4]
    );

    let mut incomplete = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    incomplete.set_u8(1).unwrap();
    let mut nested = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    nested.set_u8(1).unwrap();
    nested.set_u8(2).unwrap();

    let mut parent = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    let error = BuildError::Incomplete { set: 1, fields: 2 };
    assert_eq!(parent.set_table(&incomplete), Err(error));
    let byte = [0];
    let items = [tafla::NestedTable::from(&byte), (&incomplete).into()];
    assert_eq!(parent.set_vector(items), Err(error));
    parent.set_table(&nested).unwrap();
    parent.set_vector([&nested]).unwrap();

    let table = parent.to_bytes().unwrap();
    let reader = TableReader::new(&table, TableLayout::DEFAULT);
    let position = reader.root_offset(0).unwrap();
    assert_eq!(position, 8);
    let field = reader.field_offset(position, 1).unwrap();
    assert_eq!(reader.get_u8(field).unwrap(), 2);

    let vector = reader.get_vector(reader.root_offset(1).unwrap()).unwrap();
    assert_eq!(
        vector.iter().collect::<Result<Vec<_>, _>>(),
        Ok(vec![&nested.to_bytes().unwrap()[..]])
    );
}

// Writing a table, and dropping a builder that owns those nested in it,
// takes a thread's stack for each table that it lies within. Builders nest
// in one another at any depth, written into their bytes when they would
// make more than `TableBuilder::MAX_IN_PLACE_DEPTH` tables one within
// another, and tables recorded in place nest at most that deep, which a debug build writes and drops on
// Rust's default stack for a spawned thread.

/// Rust's default stack for a spawned thread, in bytes
const THREAD_STACK: usize = 2 << 20;

/// Deeper than a debug build wrote nested builders, at 940 levels, or
/// dropped them, at 5,500, on [`THREAD_STACK`] before they were written into
/// their bytes when set. Miri, which interprets each level hundreds of times
/// slower, nests them past twice `TableBuilder::MAX_IN_PLACE_DEPTH`, so that
/// they're still written into their bytes more than once.
const DEEP: usize = if cfg!(miri) { 1_200 } else { 10_000 };

/// Runs `run` on a thread of [`THREAD_STACK`] bytes of stack, where a stack
/// overflow aborts the tests
fn on_thread_stack(run: impl FnOnce() + Send) {
    thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(THREAD_STACK)
            .spawn_scoped(scope, run)
            .unwrap()
            .join()
            .unwrap();
    });
}

/// How a builder nests the next in a chain
type Nest = for<'a> fn(&mut TableBuilder<'a>, TableBuilder<'a>) -> Result<(), BuildError>;

/// A table of a byte, with `levels` tables of one field around it, each
/// nesting the one within it as `nest` does
fn builder_chain<'a>(levels: usize, layout: TableLayout, nest: Nest) -> TableBuilder<'a> {
    let mut builder = TableBuilder::new(1, layout).unwrap();
    builder.set_u8(7).unwrap();

    for _ in 0..levels {
        let mut parent = TableBuilder::new(1, layout).unwrap();
        nest(&mut parent, builder).unwrap();
        builder = parent;
    }

    builder
}

fn nest_table<'a>(
    parent: &mut TableBuilder<'a>,
    table: TableBuilder<'a>,
) -> Result<(), BuildError> {
    parent.set_table(table)
}

fn nest_item<'a>(parent: &mut TableBuilder<'a>, table: TableBuilder<'a>) -> Result<(), BuildError> {
    parent.set_vector([table])
}

/// Nests the table as its bytes, padded as its builder would be
fn nest_table_bytes<'a>(
    parent: &mut TableBuilder<'a>,
    table: TableBuilder<'a>,
) -> Result<(), BuildError> {
    parent.set_table_aligned(table.into_bytes()?, Alignment::One)
}

/// Nests the table as the bytes of a vector's only item
fn nest_item_bytes<'a>(
    parent: &mut TableBuilder<'a>,
    table: TableBuilder<'a>,
) -> Result<(), BuildError> {
    parent.set_vector([table.into_bytes()?])
}

/// Reads the byte of the innermost table of a chain of `levels` tables
/// around it, each nested as the only field of the one around it
fn innermost_of_chain(bytes: &[u8], levels: usize) -> u8 {
    let reader = TableReader::new(bytes, TableLayout::DEFAULT);
    let mut position = reader.root_offset(0).unwrap();
    for _ in 1..levels {
        position = reader.field_offset(position, 0).unwrap();
    }

    reader
        .get_u8(reader.field_offset(position, 0).unwrap())
        .unwrap()
}

/// The bytes of a chain of a table of a byte, with a table of one field
/// around it for each of `items`, outermost first, that nests the one within
/// it as a table, or when `true`, as a vector's only item. A `TableWriter`
/// writes them without recursing, apart from `TableBuilder`.
fn written_chain(items: &[bool]) -> Vec<u8> {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    let mut parents = Vec::with_capacity(items.len());
    for &item in items {
        if item {
            sizer.add_vector(1);
        } else {
            sizer.add_table(Alignment::One);
        }
        parents.push(sizer.start_table(1));
    }
    sizer.add_u8();
    for parent in parents.into_iter().rev() {
        sizer.end_table(parent);
    }

    let mut writer = sizer.writer().unwrap();
    let mut parents = Vec::with_capacity(items.len());
    for &item in items {
        let vector = if item {
            Some(writer.set_vector(0, 1))
        } else {
            writer.set_table(0, Alignment::One);
            None
        };
        parents.push((writer.start_table(1), vector));
    }
    writer.set_u8(0, 7);
    for (parent, vector) in parents.into_iter().rev() {
        writer.end_table(parent);
        if let Some(vector) = vector {
            writer.set_item_end(vector, 0);
        }
    }

    writer.into_bytes().unwrap()
}

/// What the innermost table of a chain recorded in place holds
#[derive(Clone, Copy)]
enum Innermost<'a> {
    /// A byte
    Byte,
    /// A builder, nested as a table
    Table(&'a TableBuilder<'a>),
    /// A builder, nested as a vector's only item
    Item(&'a TableBuilder<'a>),
    /// A byte, after a table and a vector of one recorded in place in it
    /// are refused as too deep
    Refused,
    /// An empty vector recorded in place, after a vector of one is refused
    /// as too deep
    EmptyInPlace,
    /// An empty vector of builders
    EmptyItems,
}

/// Records, in place in `table`, a table that holds `innermost`, with
/// `levels` tables of one field around it, each recorded in place as the
/// field of the one around it
fn in_place_chain<'a>(
    table: &mut InPlaceTable<'_, 'a>,
    levels: usize,
    innermost: Innermost<'a>,
) -> Result<(), BuildError> {
    if levels > 0 {
        return table.set_table_with(1, |inner| in_place_chain(inner, levels - 1, innermost));
    }

    match innermost {
        Innermost::Byte => table.set_u8(7),
        Innermost::Table(builder) => table.set_table(builder),
        Innermost::Item(builder) => table.set_vector([builder]),
        Innermost::Refused => {
            let too_deep = Err(BuildError::TooDeep { index: 0 });
            assert_eq!(table.set_table_with(1, |inner| inner.set_u8(7)), too_deep);
            assert_eq!(
                table.set_vector_with(1, 1, |_, item| item.set_u8(7)),
                too_deep
            );
            table.set_u8(7)
        }
        Innermost::EmptyInPlace => {
            assert_eq!(
                table.set_vector_with(1, 1, |_, item| item.set_u8(7)),
                Err(BuildError::TooDeep { index: 0 })
            );
            table.set_vector_with(0, 1, |_, item| item.set_u8(7))
        }
        Innermost::EmptyItems => table.set_vector(std::iter::empty::<NestedTable<'_>>()),
    }
}

/// Records, in place in `table`, a table of a byte with `levels` tables of
/// one field around it, each the only item of a vector recorded in place as
/// the field of the one around it
fn in_place_item_chain(table: &mut InPlaceTable<'_, '_>, levels: usize) -> Result<(), BuildError> {
    if levels == 0 {
        table.set_u8(7)
    } else {
        table.set_vector_with(1, 1, |_, inner| in_place_item_chain(inner, levels - 1))
    }
}

/// Tables nested as deep as tables are recorded in place, in every way, are
/// written and dropped on a thread's default stack
#[test]
fn test_tables_nested_max_in_place_depth_deep_are_written_and_dropped_on_a_threads_stack() {
    // Levels around the innermost table, which make `MAX_IN_PLACE_DEPTH`
    // tables one within another
    const LEVELS: usize = TableBuilder::MAX_IN_PLACE_DEPTH - 1;
    let layout = TableLayout::DEFAULT;

    on_thread_stack(|| {
        let tables = builder_chain(LEVELS, layout, nest_table);
        let bytes = tables.to_bytes().unwrap();
        assert_eq!(bytes, written_chain(&[false; LEVELS]));

        let mut in_place = TableBuilder::new(1, layout).unwrap();
        in_place
            .set_table_with(1, |table| {
                in_place_chain(table, LEVELS - 1, Innermost::Byte)
            })
            .unwrap();
        assert_eq!(in_place.into_bytes().unwrap(), bytes);

        let below = builder_chain(LEVELS - 1, layout, nest_table);
        let mut borrowing = TableBuilder::new(1, layout).unwrap();
        borrowing.set_table(&below).unwrap();
        assert_eq!(borrowing.to_bytes().unwrap(), bytes);
        assert_eq!(tables.into_bytes().unwrap(), bytes);

        // Each written into bytes of its own and copied, which takes the
        // most stack for each level
        let sized = builder_chain(LEVELS, layout.sized(), nest_table);
        assert!(sized.to_bytes().is_ok());
        drop(sized);

        let items = builder_chain(LEVELS, layout, nest_item);
        let item_bytes = items.to_bytes().unwrap();
        assert_eq!(item_bytes, written_chain(&[true; LEVELS]));
        drop(items);
        let mut items_in_place = TableBuilder::new(1, layout).unwrap();
        items_in_place
            .set_vector_with(1, 1, |_, item| in_place_item_chain(item, LEVELS - 1))
            .unwrap();
        assert_eq!(items_in_place.into_bytes().unwrap(), item_bytes);
    });
}

/// Builders nested deeper than tables are recorded in place write the same
/// bytes as tables nested from their bytes, however they nest
#[test]
fn test_builders_nested_deeper_than_max_in_place_depth_write_what_their_bytes_write() {
    const DEPTH: usize = 2 * TableBuilder::MAX_IN_PLACE_DEPTH + 100;
    // Tables recorded in place below a builder's own, as many as allowed, and
    // the levels of a builder nested in the deepest of them
    const IN_PLACE: usize = TableBuilder::MAX_IN_PLACE_DEPTH - 1;
    const INNER: usize = 10;
    // Levels recorded in place around builders, half as many as allowed
    const AROUND: usize = TableBuilder::MAX_IN_PLACE_DEPTH / 2;
    let layout = TableLayout::DEFAULT;

    on_thread_stack(|| {
        let bytes = builder_chain(DEPTH, layout, nest_table_bytes)
            .into_bytes()
            .unwrap();
        assert_eq!(bytes, written_chain(&[false; DEPTH]));
        let tables = builder_chain(DEPTH, layout, nest_table);
        assert_eq!(tables.to_bytes().unwrap(), bytes);

        let mut borrowing = TableBuilder::new(1, layout).unwrap();
        let below = builder_chain(DEPTH - 1, layout, nest_table);
        borrowing.set_table(&below).unwrap();
        assert_eq!(borrowing.into_bytes().unwrap(), bytes);

        let item_bytes = builder_chain(DEPTH, layout, nest_item_bytes)
            .into_bytes()
            .unwrap();
        assert_eq!(item_bytes, written_chain(&[true; DEPTH]));
        let items = builder_chain(DEPTH, layout, nest_item);
        assert_eq!(items.into_bytes().unwrap(), item_bytes);

        // Levels recorded in place, around builders, and a vector of a
        // shallow item and a deep one
        let inner = builder_chain(DEPTH - AROUND - 2, layout, nest_table);
        let mut parent = TableBuilder::new(1, layout).unwrap();
        parent
            .set_table_with(1, |table| {
                in_place_chain(table, AROUND, Innermost::Table(&inner))
            })
            .unwrap();
        assert_eq!(parent.into_bytes().unwrap(), bytes);

        // Tables recorded in place to the deepest level, where a builder,
        // itself of tables recorded in place, is set as a table and as a
        // vector's item
        let mut inner = TableBuilder::new(1, layout).unwrap();
        inner
            .set_table_with(1, |table| in_place_chain(table, INNER - 1, Innermost::Byte))
            .unwrap();
        let mut links = [false; IN_PLACE + 1 + INNER];
        for innermost in [Innermost::Table(&inner), Innermost::Item(&inner)] {
            let mut parent = TableBuilder::new(1, layout).unwrap();
            parent
                .set_table_with(1, |table| in_place_chain(table, IN_PLACE - 1, innermost))
                .unwrap();
            links[IN_PLACE] = matches!(innermost, Innermost::Item(_));
            assert_eq!(parent.into_bytes().unwrap(), written_chain(&links));
        }

        let byte = [0];
        let mut parent = TableBuilder::new(1, layout).unwrap();
        let items = [NestedTable::from(&byte), (&below).into()];
        parent.set_vector(items).unwrap();
        let mut expected = TableBuilder::new(1, layout).unwrap();
        let items = [NestedTable::from(&byte), below.to_bytes().unwrap().into()];
        expected.set_vector(items).unwrap();
        assert_eq!(parent.into_bytes().unwrap(), expected.into_bytes().unwrap());
    });
}

/// A builder set at the deepest level of tables recorded in place, which is
/// written into its bytes there, while every level's `fill` is on the stack,
/// is written on a thread's default stack, however deep it nests
#[test]
fn test_builders_nested_max_in_place_depth_deep_are_written_at_the_deepest_level_in_place() {
    // Tables recorded in place below a builder's own, down to the deepest
    // level, and the levels of the builders set there, around their own
    // tables, which make `MAX_IN_PLACE_DEPTH` tables one within another
    const IN_PLACE: usize = TableBuilder::MAX_IN_PLACE_DEPTH - 1;
    const LEVELS: usize = TableBuilder::MAX_IN_PLACE_DEPTH - 1;
    let layout = TableLayout::DEFAULT;

    on_thread_stack(|| {
        // Each written into bytes of its own and copied, which takes the
        // most stack for each level
        let sized = builder_chain(LEVELS, layout.sized(), nest_table);
        let items = builder_chain(LEVELS, layout.sized(), nest_item);
        for innermost in [Innermost::Table(&sized), Innermost::Item(&items)] {
            let mut parent = TableBuilder::new(1, layout).unwrap();
            parent
                .set_table_with(1, |table| in_place_chain(table, IN_PLACE - 1, innermost))
                .unwrap();
            assert!(parent.into_bytes().is_ok());
        }
    });
}

/// Builders nested far deeper than a thread's stack would write or drop by
/// recursion are written, read back and dropped on it
#[test]
fn test_builders_nested_at_any_depth_are_written_and_dropped_on_a_threads_stack() {
    let layout = TableLayout::DEFAULT;

    on_thread_stack(|| {
        let tables = builder_chain(DEEP, layout, nest_table);
        let bytes = tables.to_bytes().unwrap();
        assert_eq!(innermost_of_chain(&bytes, DEEP), 7);
        assert_eq!(bytes, written_chain(&[false; DEEP]));
        drop(tables);

        let mut borrowing = TableBuilder::new(1, layout).unwrap();
        let below = builder_chain(DEEP - 1, layout, nest_table);
        borrowing.set_table(&below).unwrap();
        assert_eq!(borrowing.into_bytes().unwrap(), bytes);
        drop(below);

        let items = builder_chain(DEEP, layout, nest_item);
        assert_eq!(items.to_bytes().unwrap(), written_chain(&[true; DEEP]));
        drop(items);

        let sized = builder_chain(DEEP, layout.sized(), nest_table);
        assert!(sized.into_bytes().is_ok());
    });
}

/// A table recorded in place deeper than they nest is rejected before its
/// fields are recorded, and leaves the builder as it was
#[test]
fn test_a_table_recorded_in_place_deeper_than_max_in_place_depth_is_rejected() {
    // Levels around the innermost table, which make one table more than
    // `MAX_IN_PLACE_DEPTH` one within another, the builder's own included
    const LEVELS: usize = TableBuilder::MAX_IN_PLACE_DEPTH - 1;
    let layout = TableLayout::DEFAULT;
    let too_deep = Err(BuildError::TooDeep { index: 0 });

    on_thread_stack(|| {
        let mut parent = TableBuilder::new(1, layout).unwrap();
        assert_eq!(
            parent.set_table_with(1, |table| in_place_chain(table, LEVELS, Innermost::Byte)),
            too_deep
        );
        assert_eq!(
            parent.set_vector_with(1, 1, |_, item| in_place_item_chain(item, LEVELS)),
            too_deep
        );

        // Rejected before `fill` runs, so a fill that recurses stops there,
        // having recorded every table but the builder's own
        let mut calls = 0;
        let error = parent.set_table_with(1, |table| unbounded(table, &mut calls));
        assert_eq!((error, calls), (too_deep, LEVELS));

        parent.set_u8(7).unwrap();
        assert_eq!(parent.into_bytes().unwrap(), [4, 0, 0, 0, 7]);

        // Refused at the deepest level, a table that records its byte
        // instead writes as if it had recorded only that
        let mut recovered = TableBuilder::new(1, layout).unwrap();
        recovered
            .set_table_with(1, |table| {
                in_place_chain(table, LEVELS - 1, Innermost::Refused)
            })
            .unwrap();
        assert_eq!(
            recovered.into_bytes().unwrap(),
            written_chain(&[false; LEVELS])
        );
    });
}

/// An empty vector recorded in place nests no table, so it's recorded at the
/// deepest level, where a vector of one item is too deep, and writes what an
/// empty vector of builders writes
#[test]
fn test_an_empty_vector_is_recorded_in_place_at_max_in_place_depth() {
    // Levels around the innermost table, which make `MAX_IN_PLACE_DEPTH`
    // tables one within another
    const LEVELS: usize = TableBuilder::MAX_IN_PLACE_DEPTH - 1;
    let layout = TableLayout::DEFAULT;

    on_thread_stack(|| {
        let [in_place, items] = [Innermost::EmptyInPlace, Innermost::EmptyItems].map(|innermost| {
            let mut parent = TableBuilder::new(1, layout).unwrap();
            parent
                .set_table_with(1, |table| in_place_chain(table, LEVELS - 1, innermost))
                .unwrap();
            parent.into_bytes().unwrap()
        });
        assert_eq!(in_place, items);
    });
}

/// Records tables in place one within another until it's refused, counting
/// them in `calls`
fn unbounded(table: &mut InPlaceTable<'_, '_>, calls: &mut usize) -> Result<(), BuildError> {
    *calls += 1;
    table.set_table_with(1, |inner| unbounded(inner, calls))
}

#[test]
fn test_reject_header_of_usize_max_fields() {
    assert_eq!(
        TableBuilder::new(usize::MAX, TableLayout::DEFAULT).unwrap_err(),
        BuildError::HeaderTooLong {
            fields: usize::MAX,
            offset_type: OffsetType::Uint32
        }
    );
}

#[test]
fn test_write_the_layouts_version() {
    const FIRST: TableLayout<true> = TableLayout::DEFAULT.sized().with_version(1);
    const SECOND: TableLayout<true> = FIRST.with_version(2);

    assert_eq!(SECOND.version(), 2);
    assert!(SECOND.is_sized());
    assert!(SECOND.is_versioned());

    let bytes = TableBuilder::new(0, SECOND).unwrap().to_bytes().unwrap();

    // A reader reads a table of any version, whatever its layout's
    assert_eq!(TableReader::new(&bytes, FIRST).version(), Ok(2));
    assert_eq!(TableReader::new(&bytes, SECOND).version(), Ok(2));
}

/// The values of the items of the vector in the examples below
const VALUES: [f32; 3] = [1.0, 2.0, 3.0];

/// An error of the caller's, which a function that records items in place
/// returns as well as a `BuildError`
#[derive(Debug, PartialEq, Eq)]
enum CallerError {
    Build(BuildError),
    Caller,
}

impl From<BuildError> for CallerError {
    fn from(error: BuildError) -> Self {
        Self::Build(error)
    }
}

/// Writes a vector of the benchmarks' items, each a float32 and a pair of
/// float32s, recorded in place
fn items_in_place(values: &[f32], builder: &mut TableBuilder<'_>) -> Result<Vec<u8>, BuildError> {
    builder.set_vector_with(values.len(), 2, |index, item| {
        item.set_f32(values[index])?;
        item.set_table_with(2, |pair| {
            pair.set_f32(values[index] + 1.0)?;
            pair.set_f32(values[index] + 2.0)
        })
    })?;

    builder.to_bytes()
}

#[test]
fn reserving_fields_changes_neither_the_bytes_nor_the_number_of_fields_to_set() {
    for width in [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32] {
        let layout = TableLayout::DEFAULT
            .with_offset_type(width)
            .sized()
            .with_version(0);
        let mut reference = TableBuilder::new(1, layout).unwrap();
        let bytes = items_in_place(&VALUES, &mut reference).unwrap();

        for hint in [0, 1, 4, 13, 512, usize::MAX] {
            let mut builder = TableBuilder::with_field_capacity(1, layout, hint).unwrap();
            assert_eq!(
                builder.to_bytes(),
                Err(BuildError::Incomplete { fields: 1, set: 0 })
            );
            assert_eq!(items_in_place(&VALUES, &mut builder).unwrap(), bytes);
            assert_eq!(
                builder.set_u32(42),
                Err(BuildError::TooManyFields { fields: 1 })
            );
            assert_eq!(builder.into_bytes().unwrap(), bytes);
        }
    }
}

/// Writes the vector of [`items_in_place()`] from a builder per item
fn items_from_builders(values: &[f32]) -> Vec<u8> {
    let item = |value: f32| {
        let mut pair = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
        pair.set_f32(value + 1.0).unwrap();
        pair.set_f32(value + 2.0).unwrap();

        let mut item = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
        item.set_f32(value).unwrap();
        item.set_table(pair).unwrap();
        item
    };

    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    builder
        .set_vector(values.iter().copied().map(item))
        .unwrap();
    builder.to_bytes().unwrap()
}

/// An error that the caller returns while items are recorded leaves the
/// builder as it was, with none of their fields, so the vector can be set
/// again
#[test]
fn test_an_item_that_fails_leaves_the_builder_as_it_was() {
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    let error = builder.set_vector_with(3, 2, |index, item| {
        item.set_f32(1.0)?;
        if index == 2 {
            return Err(CallerError::Caller);
        }
        Ok(item.set_f32(2.0)?)
    });

    assert_eq!(error, Err(CallerError::Caller));
    assert_eq!(
        items_in_place(&VALUES, &mut builder),
        Ok(items_from_builders(&VALUES))
    );
}

/// An item, or a table nested in one, that's left with fields unset fails
/// once its function returns, and leaves the builder as it was
#[test]
fn test_reject_incomplete_item() {
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    let error = builder.set_vector_with(3, 2, |index, item| {
        item.set_f32(1.0)?;
        if index == 1 {
            return Ok(());
        }
        item.set_f32(2.0)
    });
    assert_eq!(error, Err(BuildError::Incomplete { set: 1, fields: 2 }));

    let error = builder.set_vector_with(3, 2, |_, item| {
        item.set_f32(1.0)?;
        item.set_table_with(2, |pair| pair.set_f32(2.0))
    });
    assert_eq!(error, Err(BuildError::Incomplete { set: 1, fields: 2 }));

    assert_eq!(
        items_in_place(&VALUES, &mut builder),
        Ok(items_from_builders(&VALUES))
    );
}

/// A panic while items are recorded leaves the builder as it was too, for a
/// caller that catches it
#[test]
fn test_a_panic_while_items_are_recorded_leaves_the_builder_as_it_was() {
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        builder.set_vector_with(3, 2, |index, item| {
            item.set_f32(1.0)?;
            assert!(index < 2, "The caller's panic, which the test expects");
            item.set_f32(2.0)
        })
    }));

    assert!(panicked.is_err());
    assert_eq!(
        items_in_place(&VALUES, &mut builder),
        Ok(items_from_builders(&VALUES))
    );
}

#[test]
fn test_reject_item_field_beyond_its_count() {
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    let error = builder.set_table_with(1, |table| {
        table.set_u8(1)?;
        table.set_u8(2)
    });
    assert_eq!(error, Err(BuildError::TooManyFields { fields: 1 }));

    builder.set_table_with(1, |table| table.set_u8(1)).unwrap();
    assert_eq!(builder.to_bytes(), Ok(vec![4, 0, 0, 0, 4, 0, 0, 0, 1]));
}

/// The vector's count and its items' ends are checked before any item is
/// recorded, so the error's length is theirs alone
#[test]
fn test_reject_vector_count_too_long_before_recording_items() {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
    let mut builder = TableBuilder::new(1, layout).unwrap();
    let error = builder.set_vector_with(300, 1, |_, item| item.set_u8(1));

    assert_eq!(
        error,
        Err(BuildError::TooLong {
            index: 0,
            length: 1 + 301,
            offset_type: OffsetType::Uint8
        })
    );
}

/// A vector recorded in place whose count and items' ends alone make its
/// table too long reports that length, since its items aren't recorded,
/// where a vector of their builders reports the length with its items
#[test]
fn test_vector_too_long_before_its_items_reports_its_length_without_them() {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
    let string = "a".repeat(249);
    let mut builder = TableBuilder::new(2, layout).unwrap();
    builder.set_str(string.as_str()).unwrap();
    let mut item = TableBuilder::new(1, layout).unwrap();
    item.set_u8(1).unwrap();

    // 2 offsets, a count and 249 bytes, and a vector of a count and 3 ends,
    // and of 3 items of an offset and a byte
    assert_eq!(
        builder.set_vector_with(3, 1, |_, item| item.set_u8(1)),
        Err(BuildError::TooLong {
            index: 1,
            length: 256,
            offset_type: OffsetType::Uint8
        })
    );
    assert_eq!(
        builder.set_vector([&item, &item, &item]),
        Err(BuildError::TooLong {
            index: 1,
            length: 262,
            offset_type: OffsetType::Uint8
        })
    );
}

/// A builder borrows its values only until its last use, as the borrow
/// checker allows of a type without a `Drop` of its own: what it borrows,
/// and the builders that it nests by reference, may be declared after it,
/// and so dropped before it. An explicit `Drop`, which a builder doesn't
/// have, so that `into_bytes()` frees its records instead, would make them
/// outlive it, and this test wouldn't compile.
#[test]
fn test_what_a_builder_borrows_may_be_declared_after_it() {
    let mut parent = TableBuilder::new(4, TableLayout::DEFAULT).unwrap();
    let string = String::from("borrowed");
    let values = vec![1_u32, 2];
    let table = [0_u8; 4];
    let mut nested = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    nested.set_str(string.as_str()).unwrap();

    parent.set_str(string.as_str()).unwrap();
    parent.set_u32_array(&values).unwrap();
    parent.set_table(&table).unwrap();
    parent.set_table(&nested).unwrap();
    let bytes = parent.to_bytes().unwrap();

    let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    let nested = reader.root_offset(3).unwrap();
    assert_eq!(
        reader.get_str(reader.root_offset(0).unwrap()),
        Ok("borrowed")
    );
    let read = reader
        .get_u32_array(reader.root_offset(1).unwrap())
        .unwrap();
    assert_eq!(read.to_cow().as_ref(), [1, 2]);
    assert_eq!(
        reader.get_str(reader.field_offset(nested, 0).unwrap()),
        Ok("borrowed")
    );
}
