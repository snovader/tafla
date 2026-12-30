//! A nested table has an offset type of its own: `TableBuilder` and a
//! `TableWriter` write a headerless one in place in a parent of any offset
//! type, a child's length is limited by its own offset type and its
//! parent's by the parent's, and a vector item of another offset type than
//! its vector's table is read within its own bytes, whatever follows them.
//!
//! `table_writer.rs` and `round_trip.rs` build, write and read back tables
//! of any offset types nested in each other, and `conformance.rs` the
//! suite's cases of them.

mod common;

use common::{
    description::{Field, Layout, Nested, Source, Table},
    read::{ReadError, read_item_fields, read_table},
    strategy,
};
use proptest::{
    collection::vec,
    prelude::*,
    sample::{Index, select},
};
use tafla::{
    Alignment, BuildError, OffsetType, TableBuilder, TableLayout, TableReader, TableSizer,
};

const OFFSET_TYPES: [OffsetType; 3] = [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32];

proptest! {
    #![proptest_config(common::config())]

    /// An item of another offset type than its vector's table reads the
    /// same values, and fails with the same errors, whatever the bytes
    /// after its end hold: each of its fields, of every kind, and the
    /// tables nested in it, which lie within it, when bytes within it are
    /// overwritten with other values, offsets, counts and ends.
    #[test]
    fn test_an_item_of_another_offset_type_reads_nothing_after_its_end(
        (table, index) in tables_of_bounded_items(),
        item in any::<Index>(),
        overwrites in vec((any::<Index>(), any::<u8>()), 0..=4),
        after in vec(any::<u8>(), 1..=8),
    ) {
        let built = table.to_bytes();
        prop_assume!(built.is_ok());
        let mut bytes = built.unwrap();
        prop_assert_eq!(&table.write()?, &bytes);

        let Field::Vector(items, _) = &table.fields[index] else {
            unreachable!("a vector field");
        };
        let item = item.index(items.len());
        let described = &items[item].table;
        let (start, end) = item_range(&bytes, &table, index, item);
        prop_assume!(start < end);

        for (position, byte) in overwrites {
            bytes[start + position.index(end - start)] = byte;
        }
        let read = read_item_fields(&bytes, table.layout, index, item, described);

        // The bytes after the item, which are the items after it and the
        // rest of the table, each replaced by another byte
        let mut others = bytes.clone();
        for (byte, other) in others[end..].iter_mut().zip(after.iter().cycle()) {
            *byte ^= other | 1;
        }
        let read_before_others = read_item_fields(&others, table.layout, index, item, described);

        prop_assert_eq!(&read, &read_before_others);
        for field in read.iter().flatten() {
            prop_assert!(
                !matches!(field, Err(ReadError::Get { .. } | ReadError::Strings)),
                "{:?}",
                field
            );
        }
    }

    /// A headerless child that is as long as its offset type addresses is
    /// written in place and read back in a parent of any offset type that
    /// holds it, as a field and as vector items, and one a byte longer is
    /// rejected for its own offset type, whatever its parent's
    #[test]
    fn test_writes_a_child_as_long_as_its_offsets_address_and_rejects_one_a_byte_longer(
        child in short_offset_type(),
        parent in select(OFFSET_TYPES.to_vec()),
        as_items in any::<bool>(),
    ) {
        let max = child.max_value() as usize;
        prop_assume!(parent.max_value() as usize > 2 * max + 64);

        let longest = holding(parent, of_length(child, max), as_items);
        let bytes = longest.to_bytes()?;
        // Compared as a whole, since a failure would print 64 KiB
        prop_assert!(longest.write()? == bytes);
        prop_assert!(read_table(&bytes, &longest).as_ref() == Ok(&longest));

        let too_long = holding(parent, of_length(child, max + 1), as_items);
        let error = BuildError::TooLong {
            index: 0,
            length: max as u64 + 1,
            offset_type: child,
        };
        prop_assert_eq!(too_long.to_bytes(), Err(error));
        prop_assert_eq!(too_long.write(), Err(error));
    }

    /// A child of a wider offset type fits its own, but its parent's length
    /// is limited by the parent's: the parent is written at exactly the
    /// most that its offset type addresses, and rejected a byte longer,
    /// with the parent's error, as the root or nested in a wider table
    #[test]
    fn test_a_parent_is_limited_by_its_own_offset_type_whatever_its_childs(
        parent in short_offset_type(),
        nested in any::<bool>(),
    ) {
        let child = match parent {
            OffsetType::Uint8 => OffsetType::Uint16,
            _ => OffsetType::Uint32,
        };
        let max = parent.max_value() as usize;
        // The parent holds only the child, after its one offset
        let parent_of = |length: usize| {
            let child = of_length(child, length - parent.size());
            let table = holding_field(parent, child);

            if nested {
                holding_field(OffsetType::Uint32, table)
            } else {
                table
            }
        };

        let longest = parent_of(max);
        let bytes = longest.to_bytes()?;
        prop_assert_eq!(bytes.len(), if nested { max + 4 } else { max });
        prop_assert!(longest.write()? == bytes);
        prop_assert!(read_table(&bytes, &longest).as_ref() == Ok(&longest));

        let too_long = parent_of(max + 1);
        let error = BuildError::TooLong {
            index: 0,
            length: max as u64 + 1,
            offset_type: parent,
        };
        prop_assert_eq!(too_long.to_bytes(), Err(error));
        prop_assert_eq!(too_long.write(), Err(error));
    }
}

/// `uint8` and `uint16`, whose limits a test can reach. Under Miri, only
/// `uint8`, since writing 64 KiB takes it minutes.
fn short_offset_type() -> impl Strategy<Value = OffsetType> {
    let offset_types = if cfg!(miri) {
        vec![OffsetType::Uint8]
    } else {
        vec![OffsetType::Uint8, OffsetType::Uint16]
    };

    select(offset_types)
}

/// Tables with a vector, at the index returned, of one to three headerless
/// items of another offset type than the table's, narrower or wider, among
/// fields of any kind. The items hold fields of every kind, and tables of
/// any offset type nested in them.
fn tables_of_bounded_items() -> impl Strategy<Value = (Table, usize)> {
    let offset_types = (0..3_usize, 1..3_usize)
        .prop_map(|(table, other)| (OFFSET_TYPES[table], OFFSET_TYPES[(table + other) % 3]));

    offset_types.prop_flat_map(|(table, item)| {
        let items = vec(
            strategy::small_tables(Just(Layout::headerless(item))),
            1..=3,
        );
        let tables = strategy::small_tables(strategy::layouts(Just(table)));

        (tables, items, any::<Index>()).prop_map(|(mut table, items, at)| {
            let items = items.into_iter().map(|table| Nested {
                from: Source::Builder,
                table,
            });
            let index = at.index(table.fields.len() + 1);
            table
                .fields
                .insert(index, Field::Vector(items.collect(), None));

            (table, index)
        })
    })
}

/// Where item `item` of the vector that is root field `index` starts and
/// ends in the table's bytes
fn item_range(bytes: &[u8], table: &Table, index: usize, item: usize) -> (usize, usize) {
    let layout = table.layout.unversioned();
    let vector = if table.layout.versioned {
        let reader = TableReader::new(bytes, layout.with_version(0));
        reader.get_vector(reader.root_offset(index).unwrap())
    } else {
        let reader = TableReader::new(bytes, layout);
        reader.get_vector(reader.root_offset(index).unwrap())
    };
    let item = vector.unwrap().get(item).unwrap().unwrap();
    let start = item.as_ptr() as usize - bytes.as_ptr() as usize;

    (start, start + item.len())
}

/// A headerless table of `offset_type` offsets that is `length` bytes: an
/// array of bytes after its offset and its count
fn of_length(offset_type: OffsetType, length: usize) -> Table {
    let bytes = length - 2 * offset_type.size();

    Table {
        layout: Layout::headerless(offset_type),
        version: None,
        fields: vec![Field::U8Array(vec![7; bytes])],
        missing: None,
    }
}

/// A headerless table of `offset_type` offsets whose one field is `table`,
/// nested from its builder
fn holding_field(offset_type: OffsetType, table: Table) -> Table {
    let nested = Nested {
        from: Source::Builder,
        table,
    };

    Table {
        layout: Layout::headerless(offset_type),
        version: None,
        fields: vec![Field::Table {
            nested,
            alignment: None,
        }],
        missing: None,
    }
}

/// A table of `offset_type` offsets that holds `child` between two fields
/// of its own: as a field, or as both items of a vector
fn holding(offset_type: OffsetType, child: Table, as_items: bool) -> Table {
    let nested = Nested {
        from: Source::Builder,
        table: child,
    };
    let held = if as_items {
        Field::Vector(vec![nested.clone(), nested], None)
    } else {
        Field::Table {
            nested,
            alignment: None,
        }
    };

    Table {
        layout: Layout::headerless(offset_type),
        version: None,
        fields: vec![Field::U16(1), held, Field::String("after".to_owned())],
        missing: None,
    }
}

const UINT16_OFFSETS: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);

const UINT8_OFFSETS: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);

/// A table of `uint16` offsets with a string in a child of `uint8` offsets
/// and a field after it, written by hand, as the writer's
/// `start_table_with_offset_type()` documents: the child is sized by a
/// sizer of its own
fn write_child_of_uint8_offsets(string: &str) -> Result<Vec<u8>, BuildError> {
    let mut child = TableSizer::new(1, UINT8_OFFSETS)?;
    child.add_str(string);

    let mut sizer = TableSizer::new(2, UINT16_OFFSETS)?;
    sizer.add_table(Alignment::One);
    sizer.add_table_bytes(1, child.byte_length()?);
    sizer.add_u16();

    let mut writer = sizer.writer()?;
    writer.set_table(0, Alignment::One);
    let parent = writer.start_table_with_offset_type(1, OffsetType::Uint8);
    writer.set_str(0, string);
    writer.end_table(parent);
    writer.set_u16(1, 0x0201);

    writer.into_bytes()
}

#[test]
fn test_writes_a_child_of_narrower_offsets_and_returns_to_its_parents() {
    let bytes = write_child_of_uint8_offsets("né").unwrap();

    #[rustfmt::skip]
    assert_eq!(bytes, [
        // The parent's offsets, of two bytes each
        4, 0, 9, 0,
        // The child: its offset, and its string's length, of a byte each
        1, 3, b'n', 0xc3, 0xa9,
        1, 2,
    ]);
}

/// A string of 300 bytes in a child of `uint8` offsets once wrote a length
/// of 44, 300 in a byte, and returned the table
#[test]
fn test_rejects_a_hand_written_child_too_long_for_its_own_offsets() {
    let longest = "x".repeat(253);
    let bytes = write_child_of_uint8_offsets(&longest).unwrap();
    let reader = TableReader::new(&bytes, UINT16_OFFSETS);
    let child = TableReader::new(&bytes[reader.root_offset(0).unwrap()..], UINT8_OFFSETS);
    assert_eq!(child.get_str(child.root_offset(0).unwrap()), Ok(&*longest));

    let error = BuildError::TooLong {
        index: 0,
        length: 302,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(write_child_of_uint8_offsets(&"x".repeat(300)), Err(error));

    let mut builder = TableBuilder::new(1, UINT8_OFFSETS).unwrap();
    assert_eq!(builder.set_str("x".repeat(300)), Err(error));
}

/// A child that the sizer counted with its parent's offset type, rather
/// than its own, isn't written with its own: the writer reports that its
/// bytes aren't those sized
#[test]
fn test_fails_for_a_child_sized_with_its_parents_offset_type() {
    let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
    sizer.add_table(Alignment::One);
    let parent = sizer.start_table(1);
    sizer.add_str("child");
    sizer.end_table(parent);

    let mut writer = sizer.writer().unwrap();
    writer.set_table(0, Alignment::One);
    let parent = writer.start_table_with_offset_type(1, OffsetType::Uint8);
    writer.set_str(0, "child");
    writer.end_table(parent);

    let error = BuildError::NotAsSized {
        written: 11,
        length: 17,
    };
    assert_eq!(writer.into_bytes(), Err(error));
}

/// The bytes that a vector returns for an item by the item's offset type:
/// to the item's end for another than the vector's, and to the end of the
/// table for the vector's own
#[test]
fn test_returns_an_items_bytes_by_its_offset_type() {
    let item = |value: u8| Nested {
        from: Source::Builder,
        table: Table {
            layout: Layout::headerless(OffsetType::Uint8),
            version: None,
            fields: vec![Field::U8(value)],
            missing: None,
        },
    };
    let table = Table {
        layout: Layout::headerless(OffsetType::Uint16),
        version: None,
        fields: vec![Field::Vector(vec![item(5), item(6)], None), Field::U8(9)],
        missing: None,
    };
    let bytes = table.to_bytes().unwrap();
    #[rustfmt::skip]
    assert_eq!(bytes, [
        4, 0, 14, 0,
        // The count and the items' ends, from the vector's position
        2, 0, 8, 0, 10, 0,
        1, 5,
        1, 6,
        9,
    ]);

    let reader = TableReader::new(&bytes, UINT16_OFFSETS);
    let vector = reader.get_vector(reader.root_offset(0).unwrap()).unwrap();

    assert_eq!(
        vector.get_table(0, OffsetType::Uint8),
        Some(Ok(&[1, 5][..]))
    );
    assert_eq!(
        vector.get_table(1, OffsetType::Uint8),
        Some(Ok(&[1, 6][..]))
    );
    assert_eq!(vector.get_table(2, OffsetType::Uint8), None);
    let tables: Vec<_> = vector.tables(OffsetType::Uint8).collect();
    assert_eq!(tables, [Ok(&[1, 5][..]), Ok(&[1, 6][..])]);
    assert_eq!(vector.tables(OffsetType::Uint8).len(), 2);

    let in_place = Some(Ok(&[1, 5, 1, 6, 9][..]));
    assert_eq!(vector.get_table(0, OffsetType::Uint16), in_place);
    let tables: Vec<_> = vector.tables(OffsetType::Uint16).collect();
    assert_eq!(tables, [Ok(&[1, 5, 1, 6, 9][..]), Ok(&[1, 6, 9][..])]);
    assert_eq!(vector.get_table(0, OffsetType::Uint32), vector.get(0));
}
