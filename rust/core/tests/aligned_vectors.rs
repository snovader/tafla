//! A vector of tables whose items are padded to an alignment from the start
//! of the table that holds them: `TableBuilder::set_vector_aligned()`, and
//! a `TableWriter`'s `set_vector_aligned()` and `set_item_end_aligned()`,
//! which a sizer pairs with `add_vector()` and an `add_table()` of the
//! alignment before each item. The padding of the first item lies before
//! the count, each later item's is part of the end of the item before it,
//! the last item has none after it, and all of it counts towards the
//! parent's length alone.
//!
//! The strategies of `common` draw an alignment, or none, for every vector
//! of tables, at any depth, so `round_trip.rs`, `table_writer.rs`,
//! `format.rs` and `failure_atomicity.rs` build, write, find and read back
//! aligned vectors among other fields, and `conformance.rs` the suite's
//! cases of them.

mod common;

use common::{
    description::{Field, Layout, Nested, Source, Table},
    read::read_table,
    strategy,
};
use proptest::{
    collection::vec,
    prelude::*,
    sample::{Index, select},
    strategy::ValueTree,
    test_runner::TestRunner,
};
use tafla::{
    Alignment, BuildError, InPlaceTable, OffsetType, TableBuilder, TableLayout, TableReader,
    TableSizer,
};

const ALIGNMENTS: [Alignment; 4] = [
    Alignment::One,
    Alignment::Two,
    Alignment::Four,
    Alignment::Eight,
];

const UINT8_OFFSETS: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);

proptest! {
    #![proptest_config(common::config())]

    /// From the start of the table that holds the vector: each item at a
    /// multiple of the alignment, zeros up to the next item, which the
    /// item's end includes, and the vector's end at its last item's. A
    /// vector without an alignment, or of 1, has no padding at all. The
    /// sizer and its writer write the same bytes, and they read back.
    #[test]
    fn test_starts_each_item_at_a_multiple_of_the_alignment_and_pads_none_after_the_last(
        (table, index) in tables_of_vectors(),
    ) {
        let built = table.to_bytes();
        prop_assume!(built.is_ok());
        let bytes = built.unwrap();

        let Field::Vector(items, alignment) = &table.fields[index] else {
            unreachable!("a vector field");
        };
        let alignment = alignment.map_or(1, Alignment::bytes);
        let ranges = item_ranges(&bytes, &table, index);
        prop_assert_eq!(ranges.len(), items.len());

        for (item, nested) in items.iter().enumerate() {
            let (start, padded_end) = ranges[item];
            let end = start + nested.table.to_bytes()?.len();
            let padding = &bytes[end..padded_end];
            let expected = if item + 1 == items.len() {
                0
            } else {
                end.next_multiple_of(alignment) - end
            };

            prop_assert_eq!(start % alignment, 0, "item {} at {}", item, start);
            prop_assert_eq!(padding.len(), expected, "after item {}", item);
            prop_assert!(padding.iter().all(|&byte| byte == 0), "{:?}", padding);
        }

        prop_assert_eq!(&table.write()?, &bytes);
        prop_assert_eq!(read_table(&bytes, &table), Ok(table));
    }
}

/// Tables of any layout with a vector of one to four tables at the index
/// returned, among other fields: of any alignment or none, and of items of
/// any layout, from their builders or their bytes
fn tables_of_vectors() -> impl Strategy<Value = (Table, usize)> {
    let sources = select(vec![Source::Builder, Source::Bytes]);
    let item = (sources, strategy::small_tables(strategy::layout()))
        .prop_map(|(from, table)| Nested { from, table });
    let alignments = prop_oneof![
        1 => Just(None),
        4 => select(ALIGNMENTS.to_vec()).prop_map(Some),
    ];
    let tables = strategy::small_tables(strategy::layout());

    (tables, vec(item, 1..=4), alignments, any::<Index>()).prop_map(
        |(mut table, items, alignment, at)| {
            let index = at.index(table.fields.len() + 1);
            table.fields.insert(index, Field::Vector(items, alignment));

            (table, index)
        },
    )
}

/// Where each item of the vector that is root field `index` starts and
/// ends in the table's bytes, as the vector's reader finds them from its
/// ends
fn item_ranges(bytes: &[u8], table: &Table, index: usize) -> Vec<(usize, usize)> {
    let layout = table.layout.unversioned();
    let vector = if table.layout.versioned {
        let reader = TableReader::new(bytes, layout.with_version(0));
        reader.get_vector(reader.root_offset(index).unwrap())
    } else {
        let reader = TableReader::new(bytes, layout);
        reader.get_vector(reader.root_offset(index).unwrap())
    };

    let range = |item: Result<&[u8], _>| {
        let item = item.unwrap();
        let start = item.as_ptr() as usize - bytes.as_ptr() as usize;

        (start, start + item.len())
    };

    vector.unwrap().iter().map(range).collect()
}

/// Otherwise the property above would hold of items that need no padding
/// alone
#[test]
#[cfg_attr(miri, ignore = "draws 400 tables, which takes Miri minutes")]
fn test_draws_vectors_whose_items_need_padding_for_each_alignment() {
    let mut runner = TestRunner::deterministic();
    let strategy = tables_of_vectors();

    let mut padded = [0; 4];
    let mut unaligned = 0;
    for _ in 0..400 {
        let (table, index) = strategy.new_tree(&mut runner).unwrap().current();
        let Ok(bytes) = table.to_bytes() else {
            continue;
        };
        let Field::Vector(items, alignment) = &table.fields[index] else {
            unreachable!("a vector field");
        };
        let Some(alignment) = alignment else {
            unaligned += 1;
            continue;
        };

        let ranges = item_ranges(&bytes, &table, index);
        let lengths = items
            .iter()
            .map(|item| item.table.to_bytes().unwrap().len());
        let is_padded = ranges
            .iter()
            .zip(lengths)
            .any(|(&(start, end), length)| end - start > length);
        padded[alignment.bytes().trailing_zeros() as usize] += usize::from(is_padded);
    }

    assert!(unaligned > 20, "{unaligned} vectors without an alignment");
    assert_eq!(padded[0], 0, "An alignment of 1 pads nothing");
    for (alignment, count) in ALIGNMENTS.iter().zip(padded).skip(1) {
        assert!(count > 10, "{count} padded vectors of {alignment:?}");
    }
}

/// `uint8` and `uint16`, whose limits a test can reach. Under Miri, only
/// `uint8`, since writing 64 KiB takes it minutes.
const fn short_offset_types() -> &'static [OffsetType] {
    if cfg!(miri) {
        &[OffsetType::Uint8]
    } else {
        &[OffsetType::Uint8, OffsetType::Uint16]
    }
}

/// A headerless table of `offset_type` offsets that is `length` bytes: an
/// array of bytes after its offset and its count
fn of_length(offset_type: OffsetType, length: usize) -> Nested {
    let bytes = length - 2 * offset_type.size();

    Nested {
        from: Source::Builder,
        table: Table {
            layout: Layout::headerless(offset_type),
            version: None,
            fields: vec![Field::U8Array(vec![1; bytes])],
            missing: None,
        },
    }
}

/// A headerless table of `offset_type` offsets whose one field is a vector
/// of `items`, of `alignment` or without one
fn holding(offset_type: OffsetType, items: Vec<Nested>, alignment: Option<Alignment>) -> Table {
    Table {
        layout: Layout::headerless(offset_type),
        version: None,
        fields: vec![Field::Vector(items, alignment)],
        missing: None,
    }
}

/// Items of an array of bytes each, of each of `lengths`, in tables of
/// `uint8` offsets
fn byte_items(lengths: &[usize]) -> Vec<TableBuilder<'static>> {
    let item = |&length: &usize| {
        let mut item = TableBuilder::new(1, UINT8_OFFSETS).unwrap();
        item.set_u8_array(vec![9; length]).unwrap();

        item
    };

    lengths.iter().map(item).collect()
}

#[test]
fn test_an_alignment_of_1_pads_nothing_as_set_vector_pads_nothing() {
    let items = || {
        [3, 0, 2].map(|length| {
            let mut item = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
            item.set_u8_array(vec![0; length]).unwrap();
            item.set_f64_array(vec![1.5]).unwrap();

            item
        })
    };

    let mut plain = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    plain.set_u8(7).unwrap();
    plain.set_vector(items()).unwrap();

    let mut one = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    one.set_u8(7).unwrap();
    one.set_vector_aligned(items(), Alignment::One).unwrap();

    assert_eq!(one.to_bytes(), plain.to_bytes());
}

/// In a table of `uint8` offsets, after a string that ends at 4: the count
/// at 5, after a byte of padding, so that the first item, after the count
/// and the two ends, starts at 8 for either alignment
fn build_after_a_string(alignment: Alignment) -> Vec<u8> {
    let mut builder = TableBuilder::new(2, UINT8_OFFSETS).unwrap();
    builder.set_str("a").unwrap();
    builder
        .set_vector_aligned(byte_items(&[3, 1]), alignment)
        .unwrap();

    builder.to_bytes().unwrap()
}

#[test]
fn test_pads_before_the_count_and_after_each_item_but_the_last_for_an_alignment_of_2() {
    #[rustfmt::skip]
    assert_eq!(build_after_a_string(Alignment::Two), [
        2, 5,
        1, b'a',
        0,
        // The count, and the ends from the vector's position: the second
        // item starts at 14, a byte after the first
        2, 9, 12,
        1, 3, 9, 9, 9,
        0,
        1, 1, 9,
    ]);
}

#[test]
fn test_pads_before_the_count_and_after_each_item_but_the_last_for_an_alignment_of_4() {
    #[rustfmt::skip]
    assert_eq!(build_after_a_string(Alignment::Four), [
        2, 5,
        1, b'a',
        0,
        // The second item starts at 16, three bytes after the first
        2, 11, 14,
        1, 3, 9, 9, 9,
        0, 0, 0,
        1, 1, 9,
    ]);
}

#[test]
fn test_an_empty_vector_takes_no_padding() {
    let mut builder = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    builder.set_u8(7).unwrap();
    builder
        .set_vector_aligned(Vec::<TableBuilder>::new(), Alignment::Eight)
        .unwrap();
    let bytes = builder.to_bytes().unwrap();

    #[rustfmt::skip]
    assert_eq!(bytes, [
        8, 0, 0, 0, 9, 0, 0, 0,
        7,
        0, 0, 0, 0,
    ]);

    let mut sizer = TableSizer::new(2, TableLayout::DEFAULT).unwrap();
    sizer.add_u8();
    sizer.add_vector(0);
    let mut writer = sizer.writer().unwrap();
    writer.set_u8(0, 7);
    writer.set_vector_aligned(1, 0, Alignment::Eight);

    assert_eq!(writer.into_bytes(), Ok(bytes));
}

/// A table needs the alignment of its vectors' items, as it needs its
/// arrays', so that the items are aligned from its parent's start too
#[test]
fn test_aligns_the_table_that_holds_an_aligned_vector_even_an_empty_one() {
    let mut nested = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    nested
        .set_vector_aligned(Vec::<TableBuilder>::new(), Alignment::Eight)
        .unwrap();

    let mut builder = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    builder.set_u8(7).unwrap();
    builder.set_table(nested).unwrap();
    let bytes = builder.to_bytes().unwrap();

    // Two offsets and the uint8 take 9 bytes, and the table starts at 16
    let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    assert_eq!(reader.root_offset(1), Ok(16));
}

#[test]
fn test_sets_an_aligned_vector_in_a_table_recorded_in_place_as_in_its_own_builder() {
    let items = || {
        [vec![1.5], vec![], vec![-2.0, 3.0]].map(|values| {
            let mut item = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
            let count = values.len();
            item.set_f64_array(values).unwrap();
            item.set_u8(u8::try_from(count).unwrap()).unwrap();

            item
        })
    };

    let mut nested = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    nested.set_u8(1).unwrap();
    nested
        .set_vector_aligned(items(), Alignment::Eight)
        .unwrap();
    let mut expected = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    expected.set_u8(7).unwrap();
    expected.set_table(nested).unwrap();

    let mut builder = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
    builder.set_u8(7).unwrap();
    builder
        .set_table_with(2, |table: &mut InPlaceTable| {
            table.set_u8(1)?;
            table.set_vector_aligned(items(), Alignment::Eight)
        })
        .unwrap();

    let bytes = builder.to_bytes().unwrap();
    assert_eq!(Ok(&bytes), expected.to_bytes().as_ref());

    // The table starts at 16, and its vector's count at 16 from there,
    // after 7 bytes of padding, so that the first item follows the count
    // and the three ends at 32. The items are 25 and 17 bytes long.
    let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    let table = reader.root_offset(1).unwrap();
    let vector = reader
        .get_vector(reader.field_offset(table, 1).unwrap())
        .unwrap();
    let starts: Vec<_> = vector
        .iter()
        .map(|item| item.unwrap().as_ptr() as usize - bytes.as_ptr() as usize)
        .collect();
    assert_eq!(starts, [48, 80, 104]);
}

/// The padding counts towards the parent's length: a table that its items
/// fill exactly is too long with the padding between them
#[test]
fn test_rejects_a_table_that_the_padding_alone_makes_too_long() {
    for &offset_type in short_offset_types() {
        let max = offset_type.max_value() as usize;
        let width = offset_type.size();
        // The vector's offset, its count and its two ends, and a first item
        // of an odd length, so that the second needs padding
        let first = 2 * width + 1;
        let second = max - 4 * width - first;
        let items = || {
            vec![
                of_length(offset_type, first),
                of_length(offset_type, second),
            ]
        };

        let unpadded = holding(offset_type, items(), None);
        let bytes = unpadded.to_bytes().unwrap();
        assert_eq!(bytes.len(), max);
        let written_alike = unpadded.write().unwrap() == bytes;
        assert!(written_alike, "{offset_type:?}");

        // Up to 8 for the first item, and then for the second
        let length = ((4 * width).next_multiple_of(8) + first).next_multiple_of(8) + second;
        assert!(length > max);
        let error = BuildError::TooLong {
            index: 0,
            length: length as u64,
            offset_type,
        };
        let padded = holding(offset_type, items(), Some(Alignment::Eight));
        assert_eq!(padded.to_bytes(), Err(error));
        assert_eq!(padded.write(), Err(error));
    }
}

/// An item as long as its offset type addresses, which is an odd length,
/// is followed by a byte of padding, which its parent's end of it holds
/// and its own length doesn't
#[test]
fn test_does_not_charge_an_item_of_its_longest_for_the_padding_after_it() {
    for &offset_type in short_offset_types() {
        let max = offset_type.max_value() as usize;
        let within = |length: usize| {
            let items = vec![of_length(offset_type, length), of_length(offset_type, 8)];
            holding(OffsetType::Uint32, items, Some(Alignment::Eight))
        };

        let longest = within(max);
        let bytes = longest.to_bytes().unwrap();
        let ranges = item_ranges(&bytes, &longest, 0);
        assert_eq!(ranges[0].1 - ranges[0].0, max + 1);
        assert_eq!(ranges[1].1 - ranges[1].0, 8);
        // Compared as a whole, since a failure would print 64 KiB
        let written_alike = longest.write().unwrap() == bytes;
        let read_back = read_table(&bytes, &longest).as_ref() == Ok(&longest);
        assert!(written_alike && read_back, "{offset_type:?}");

        let too_long = within(max + 1);
        let error = BuildError::TooLong {
            index: 0,
            length: max as u64 + 1,
            offset_type,
        };
        assert_eq!(too_long.to_bytes(), Err(error));
        assert_eq!(too_long.write(), Err(error));
    }
}

/// A table of a uint8 and a vector of items of a uint16 array and a
/// uint8, written with a sizer and its writer as
/// `TableWriter::set_vector_aligned()` documents: the vector, and then an
/// `add_table()` of the alignment before each item
fn write_items(values: &[&[u16]], alignment: Alignment) -> Result<Vec<u8>, BuildError> {
    let mut sizer = TableSizer::new(2, TableLayout::DEFAULT)?;
    sizer.add_u8();
    sizer.add_vector(values.len());
    for value in values {
        sizer.add_table(alignment);
        let parent = sizer.start_table(2);
        sizer.add_u16_array(value.len());
        sizer.add_u8();
        sizer.end_table(parent);
    }

    let mut writer = sizer.writer()?;
    writer.set_u8(0, 7);
    let vector = writer.set_vector_aligned(1, values.len(), alignment);
    for (item, value) in values.iter().enumerate() {
        let parent = writer.start_table(2);
        writer.set_u16_array(0, value);
        writer.set_u8(1, 3);
        writer.end_table(parent);
        writer.set_item_end_aligned(vector, item, alignment);
    }

    writer.into_bytes()
}

/// The writer fails unless it wrote exactly the bytes that the sizer
/// counted, so the padding that the sizer counts after the count and the
/// ends is as long as the padding that the writer puts before them
#[test]
fn test_sizes_the_padding_after_the_count_where_the_writer_puts_it_before() {
    let values: [&[u16]; 3] = [&[1], &[], &[2, 3]];

    for alignment in ALIGNMENTS {
        let items = values.map(|value| {
            let mut item = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
            item.set_u16_array(value).unwrap();
            item.set_u8(3).unwrap();

            item
        });
        let mut builder = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
        builder.set_u8(7).unwrap();
        builder.set_vector_aligned(items, alignment).unwrap();

        assert_eq!(write_items(&values, alignment), builder.to_bytes());
    }
}

/// A vector that the sizer counted without the `add_table()` before each
/// item has no room for its padding
#[test]
fn test_fails_for_an_aligned_vector_sized_without_its_padding() {
    let mut sizer = TableSizer::new(2, TableLayout::DEFAULT).unwrap();
    sizer.add_u8();
    sizer.add_vector(2);
    sizer.add_table_bytes(2, 3);

    let mut writer = sizer.writer().unwrap();
    writer.set_u8(0, 7);
    let vector = writer.set_vector_aligned(1, 2, Alignment::Eight);
    for item in 0..2 {
        writer.copy_table(&[1, 2, 3]);
        writer.set_item_end_aligned(vector, item, Alignment::Eight);
    }

    assert!(matches!(
        writer.into_bytes(),
        Err(BuildError::NotAsSized { length: 27, .. })
    ));
}

/// With room for its padding but not for its count and ends, the vector
/// fails where it would start, as one without padding does, rather than
/// after the padding
#[test]
fn test_writes_no_padding_for_a_vector_whose_count_and_ends_do_not_fit() {
    let sized = || {
        let mut sizer = TableSizer::new(2, TableLayout::DEFAULT).unwrap();
        sizer.add_u8();
        sizer.add_vector(0);

        let mut writer = sizer.writer().unwrap();
        writer.set_u8(0, 7);

        writer
    };
    // After the two offsets and the uint8, with room for a count
    let error = BuildError::NotAsSized {
        written: 9,
        length: 13,
    };

    let mut unpadded = sized();
    unpadded.set_vector(1, 2);
    assert_eq!(unpadded.into_bytes(), Err(error));

    // Three bytes of padding would bring the first item from 21 to 24
    let mut padded = sized();
    let vector = padded.set_vector_aligned(1, 2, Alignment::Eight);
    padded.set_item_end_aligned(vector, 0, Alignment::Eight);
    assert_eq!(padded.into_bytes(), Err(error));
}

/// A count whose slots overflow fails like one that has no room, without
/// panicking
#[test]
fn test_fails_for_a_count_of_items_that_overflows() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_vector(0);

    let mut writer = sizer.writer().unwrap();
    writer.set_vector_aligned(0, usize::MAX, Alignment::Eight);

    let error = BuildError::NotAsSized {
        written: 4,
        length: 8,
    };
    assert_eq!(writer.into_bytes(), Err(error));
}
