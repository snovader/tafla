//! The room of a table: the most bytes that its fields can take, which the
//! code that C# and TypeScript generate reserves before it writes a table
//! forward, so that the table fits before any byte is written. Part of a
//! room is fixed, by the schema, and part varies with the lengths of the
//! fields' strings, arrays and vectors, which each target reads in its own
//! syntax, as it does the fields that a writer may leave out.
//!
//! Rooms are counted in a `u64` that saturates, rather than in a `usize`,
//! which a 32-bit generator such as the WebAssembly module wraps: the sizes
//! of nested tables and structs that a 32-bit `usize` holds may add up to
//! more than it does, and a room that saturates stays above the length of
//! every table that it can't hold.

use super::fixed::FixedSizes;
use crate::model::{Definition, Field, FieldType, Schema};

/// Bytes of a room, which a `u64` holds on every platform
pub fn room_bytes(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// The room of a table's `header` bytes and an offset of `width` bytes for
/// each of its `fields`
pub fn offsets_room(header: usize, fields: usize, width: usize) -> u64 {
    room_bytes(fields)
        .saturating_mul(room_bytes(width))
        .saturating_add(room_bytes(header))
}

/// Whether the room of a table's fields has items whose rooms vary, of
/// vectors of tables whose sizes aren't fixed, which a target adds in a loop
/// over each such vector
pub fn has_varying_items(fixed: &FixedSizes, definition: &Definition) -> bool {
    let mut fields = definition.fields.iter();
    fields.any(|field| varying_items(fixed, field.field_type).is_some())
}

/// The index of the table whose room each item of a vector of `field_type`
/// adds, when its size isn't fixed, and `None` for a vector of tables of a
/// fixed size, whose items' room is in their stride, and for every other
/// field
pub fn varying_items(fixed: &FixedSizes, field_type: FieldType) -> Option<usize> {
    match field_type {
        FieldType::Vector(index) if fixed.table(index).is_none() => Some(index),
        _ => None,
    }
}

/// The room of a field, of which `fixed` bytes are the same for every value,
/// and the rest varies as `varying` describes. An optional field's fixed
/// bytes are counted whether it's present or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldRoom {
    /// The bytes that the field takes whatever its value: a scalar's or a
    /// struct's, a nested table's of fixed size, or an array's or a vector's
    /// count, and the most padding before an array's elements or a nested
    /// table
    pub fixed: u64,
    /// The bytes that vary with the field's value
    pub varying: VaryingRoom,
}

/// The part of a field's room that varies with its value
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaryingRoom {
    /// None: a scalar, a struct, or a nested table of fixed size
    None,
    /// A string's UTF-8, after its count of `count` bytes, which a target
    /// counts with the string's room or as fixed bytes
    String { count: u64 },
    /// A vector of strings: its count, the end of each string and their
    /// UTF-8, which the runtime counts
    StringVector,
    /// An array's scalars, of `size` bytes each
    Elements { size: u64 },
    /// Items of `stride` bytes each: an array's structs, or a vector's ends
    /// and its tables of fixed size, which aren't padded. A vector of tables
    /// whose sizes aren't fixed includes each end and the most padding
    /// before each item. Each item's own room is the table's, which a
    /// target adds in a loop.
    Items { stride: u64 },
    /// A nested table whose size isn't fixed, by its definition's index,
    /// whose own room counts its fields
    Table(usize),
}

impl FieldRoom {
    /// The room of a field in a table whose counts, ends and offsets
    /// have `width` bytes
    pub fn of(schema: &Schema, fixed: &FixedSizes, field: &Field, width: usize) -> Self {
        let field_type = field.field_type;
        let width = room_bytes(width);
        // Scalars and structs have a size, and tables may
        let size = fixed.field(schema, field_type).map(room_bytes);

        match field_type {
            FieldType::Scalar(_) | FieldType::Struct(_) => {
                let size = size.expect("scalars and structs have a fixed size");
                Self::new(size, VaryingRoom::None)
            }
            FieldType::String => Self::new(0, VaryingRoom::String { count: width }),
            FieldType::StringVector => Self::new(0, VaryingRoom::StringVector),
            // A count, and the elements, padded to a multiple of their size,
            // or of the structs' alignment
            FieldType::Array(scalar) => {
                let size = u64::from(scalar.size());
                Self::new(width + (size - 1), VaryingRoom::Elements { size })
            }
            FieldType::StructArray(index) => {
                let layout = schema.definition(index).struct_layout();
                let padding = u64::from(layout.alignment) - 1;
                let stride = room_bytes(layout.size);
                Self::new(width + padding, VaryingRoom::Items { stride })
            }
            // Padded to the table's alignment, which is 1 for a table of
            // fixed size
            FieldType::Table(index) => {
                let padding = u64::from(schema.table_alignment(index)) - 1;
                match size {
                    Some(size) => Self::new(padding.saturating_add(size), VaryingRoom::None),
                    None => Self::new(padding, VaryingRoom::Table(index)),
                }
            }
            // A count and the end of each item, and items of a fixed size,
            // which aren't padded, or whose rooms a loop adds
            FieldType::Vector(index) => {
                let stride = match fixed.table(index) {
                    Some(size) => width.saturating_add(room_bytes(size)),
                    // The first item's padding precedes the count, the rest
                    // precede the items. An empty vector needs none.
                    None => width + u64::from(schema.item_alignment(field).unwrap_or(1) - 1),
                };
                Self::new(width, VaryingRoom::Items { stride })
            }
        }
    }

    const fn new(fixed: u64, varying: VaryingRoom) -> Self {
        Self { fixed, varying }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;
    use crate::model::{Kind, Layout, OffsetType};

    fn index_of(schema: &Schema, name: &str) -> usize {
        let names = schema.definitions.iter().map(|definition| &definition.name);
        names.into_iter().position(|n| n == name).unwrap()
    }

    /// The rooms of the fields of `name`, in a table whose counts have
    /// `width` bytes
    fn rooms(schema: &Schema, fixed: &FixedSizes, name: &str, width: usize) -> Vec<FieldRoom> {
        let definition = schema.definition(index_of(schema, name));
        let fields = definition.fields.iter();
        let rooms = fields.map(|field| FieldRoom::of(schema, fixed, field, width));
        rooms.collect()
    }

    fn layout(definition: &Definition) -> Layout {
        match definition.kind {
            Kind::Message(layout) => layout,
            Kind::Table(_) | Kind::Struct(_) => panic!("{} isn't a message", definition.name),
        }
    }

    const SCHEMA: &str = "
        struct P { a: uint64; b: uint8; }
        table Fixed { a: uint32; p: P; }
        table Aligned { xs: [float64]; n: uint8; }
        table Varying { s: string; v: [Fixed]; }
        message M8 (sized, offset_type: uint8) {
            a: uint16; s: string; xs: [int32]; ps: [P]; ss: [string]; p: P?;
        }
        message M16 (offset_type: uint16, version: 2, since: 1) {
            a: uint8?; s: string?; xs: [float16]? (since: 2);
        }
        message M32 {
            t: Fixed; u: Aligned; w: Varying; f: [Fixed]; v: [Varying]; o: Fixed?;
        }
    ";

    #[test]
    fn fields_have_the_rooms_of_their_offset_width() {
        let schema = crate::parse(SCHEMA).unwrap();
        let fixed = FixedSizes::new(&schema, usize::MAX);
        let room = |fixed, varying| FieldRoom { fixed, varying };

        assert_eq!(
            rooms(&schema, &fixed, "M8", 1),
            [
                room(2, VaryingRoom::None),
                room(0, VaryingRoom::String { count: 1 }),
                // A count and up to 3 bytes of padding
                room(1 + 3, VaryingRoom::Elements { size: 4 }),
                // The structs' alignment is that of their uint64
                room(1 + 7, VaryingRoom::Items { stride: 9 }),
                room(0, VaryingRoom::StringVector),
                // An optional struct's bytes count whether it's present
                room(9, VaryingRoom::None),
            ]
        );
        assert_eq!(
            rooms(&schema, &fixed, "M16", 2),
            [
                room(1, VaryingRoom::None),
                room(0, VaryingRoom::String { count: 2 }),
                room(2 + 1, VaryingRoom::Elements { size: 2 }),
            ]
        );

        // Fixed: 2 offsets, a uint32 and a P. Aligned is padded to its
        // float64s, and a vector's items of a fixed size have a stride of
        // their end and their bytes, where those of Varying vary.
        let varying = index_of(&schema, "Varying");
        assert_eq!(
            rooms(&schema, &fixed, "M32", 4),
            [
                room(8 + 4 + 9, VaryingRoom::None),
                room(7, VaryingRoom::Table(index_of(&schema, "Aligned"))),
                room(0, VaryingRoom::Table(varying)),
                room(4, VaryingRoom::Items { stride: 4 + 21 }),
                // Its ends, and each item's room in a loop
                room(4, VaryingRoom::Items { stride: 4 }),
                room(21, VaryingRoom::None),
            ]
        );
    }

    #[test]
    fn only_vectors_of_tables_whose_sizes_vary_have_varying_items() {
        let schema = crate::parse(SCHEMA).unwrap();
        let fixed = FixedSizes::new(&schema, usize::MAX);
        let varying = |name| {
            let definition = schema.definition(index_of(&schema, name));
            has_varying_items(&fixed, definition)
        };

        assert!(varying("M32"));
        for name in ["M8", "M16", "Fixed", "Aligned", "Varying"] {
            assert!(!varying(name), "{name}");
        }
        let fields = &schema.definition(index_of(&schema, "M32")).fields;
        let items: Vec<_> = fields
            .iter()
            .map(|field| varying_items(&fixed, field.field_type))
            .collect();
        assert_eq!(
            items,
            [
                None,
                None,
                None,
                None,
                Some(index_of(&schema, "Varying")),
                None
            ]
        );
    }

    #[test]
    fn a_table_too_long_for_its_maximum_has_a_varying_room() {
        let schema = crate::parse(SCHEMA).unwrap();
        // Fixed is 21 bytes long
        let fixed = FixedSizes::new(&schema, 20);
        let table = index_of(&schema, "Fixed");

        let rooms = rooms(&schema, &fixed, "M32", 4);
        assert_eq!(rooms[0].varying, VaryingRoom::Table(table));
        assert_eq!(rooms[0].fixed, 0);
        assert_eq!(rooms[3].varying, VaryingRoom::Items { stride: 4 });
        let vector = schema.definition(index_of(&schema, "M32")).fields[3].field_type;
        assert_eq!(varying_items(&fixed, vector), Some(table));
    }

    #[test]
    fn offsets_have_a_header_and_a_slot_for_each_field() {
        let schema = crate::parse(SCHEMA).unwrap();
        // M8's length, M16's version, and M32 has no header
        for (name, expected) in [("M8", 1 + 6), ("M16", 2 + 2 * 3), ("M32", 4 * 6)] {
            let definition = schema.definition(index_of(&schema, name));
            let layout = layout(definition);
            let room = offsets_room(
                layout.header_size(),
                definition.fields.len(),
                layout.offset_type.size(),
            );
            assert_eq!(room, expected, "{name}");
        }

        assert_eq!(offsets_room(0, 3, OffsetType::Uint32.size()), 12);
        // Widened before it's multiplied and added, so that a 32-bit
        // `usize` doesn't wrap, and saturated where a 64-bit one overflows
        #[cfg(target_pointer_width = "32")]
        assert_eq!(
            offsets_room(usize::MAX, usize::MAX, 4),
            5 * u64::from(u32::MAX)
        );
        #[cfg(target_pointer_width = "64")]
        assert_eq!(offsets_room(usize::MAX, usize::MAX, 4), u64::MAX);
    }

    #[test]
    fn rooms_of_tables_that_fit_32_bits_add_up_past_them() {
        // `T{i}` of two `T{i - 1}`, of 20 × 2^i − 8 bytes: T27 fits in 32
        // bits, as uint32 offsets address it and a 32-bit `usize` holds it,
        // and T28 doesn't
        let mut source = "table T0 { x: uint64; }\n".to_owned();
        for index in 1..=28 {
            let child = index - 1;
            writeln!(source, "table T{index} {{ a: T{child}; b: T{child}; }}").unwrap();
        }
        source.push_str("message Top { a: T27; b: T27; c: T28; v: [T27]; }\n");
        let schema = crate::parse(&source).unwrap();
        let fixed = FixedSizes::new(&schema, 0xffff_ffff);
        let length = 20 * (1u64 << 27) - 8;

        let rooms = rooms(&schema, &fixed, "Top", 4);
        let sum = rooms
            .iter()
            .fold(0, |sum: u64, room| sum.saturating_add(room.fixed));
        assert_eq!(sum, 2 * length + 4);
        assert!(sum > u64::from(u32::MAX));
        let t28 = index_of(&schema, "T28");
        assert_eq!(
            rooms[2],
            FieldRoom {
                fixed: 0,
                varying: VaryingRoom::Table(t28)
            }
        );
        assert_eq!(rooms[3].varying, VaryingRoom::Items { stride: 4 + length });
    }
}
