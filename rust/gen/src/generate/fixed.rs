//! The fields whose sizes the schema fixes: scalars, structs, and nested
//! tables of only such fields, which have no padding. An optional field has
//! no fixed size, since a writer may leave it out, so a table with one isn't
//! of fixed size, and neither is a field that holds it. Generated code that
//! lays them out itself, at positions that the generator works out, writes
//! them without the runtime's sizer and writer, as Go's, Rust's, C++'s, C#'s,
//! Swift's and TypeScript's do, and Java's for the items of a vector.
//!
//! It also finds the nested tables that end in numeric arrays whose padding
//! the schema fixes, [`ArrayTail`], which Go's, C#'s and Swift's writers
//! reserve whole.
//!
//! Every length and position is checked. One that a `usize` doesn't hold, as
//! it may not on a 32-bit host such as WebAssembly, is too long for any
//! target to lay out, so the generated code writes such a table with the
//! runtime's sizer and writer, as it does on every host, rather than at
//! positions that wrapped.

use std::ops::Range;

use crate::model::{Definition, FieldType, Kind, Scalar, Schema};

/// The byte length of each nested table whose fields' sizes the schema
/// fixes, which generated code may write whole: its offsets and its fields
pub struct FixedSizes {
    /// By each definition's index, and `None` for every other definition
    tables: Vec<Option<usize>>,
    /// Sizing a table that contains a variable-length child with its own
    /// offset type can fail before the root's length is known.
    checks_lengths: Vec<bool>,
}

impl FixedSizes {
    /// The sizes of the schema's tables of fixed fields, up to `max` bytes;
    /// longer ones are left out, as a target's positions may not hold them
    pub fn new(schema: &Schema, max: usize) -> Self {
        let mut tables = vec![None; schema.definitions.len()];
        let mut visited = vec![false; schema.definitions.len()];
        for index in 0..schema.definitions.len() {
            fixed_table_size(schema, index, max, &mut tables, &mut visited);
        }

        let checks_lengths =
            schema.containing(|index, _| schema.changes_offsets(index) && tables[index].is_none());
        Self {
            tables,
            checks_lengths,
        }
    }

    /// Whether this definition or a nested table needs a separate size
    /// check. A fixed-size child has already been checked when laid out.
    pub fn checks_lengths(&self, index: usize) -> bool {
        self.checks_lengths[index]
    }

    /// The byte length of the table at `index`, when its fields' sizes are
    /// all fixed
    pub fn table(&self, index: usize) -> Option<usize> {
        self.tables[index]
    }

    /// The byte length of a field whose size the schema fixes: a scalar, a
    /// struct, or a table of only such fields
    pub fn field(&self, schema: &Schema, field_type: FieldType) -> Option<usize> {
        fixed_field_size(schema, field_type, |index| self.tables[index])
    }

    /// The first fields of a message or a table whose sizes the schema
    /// fixes, at the positions where a writer puts them, or `None` for a
    /// struct, or when they lie beyond what a `usize` holds
    pub fn prefix(&self, schema: &Schema, definition: &Definition) -> Option<FixedPrefix> {
        let prefix = FixedPrefix::lay_out(definition, |field_type| self.field(schema, field_type))?;
        // A nested table of only fields of fixed size has an alignment of
        // 1, so that its parent's writer pads it with nothing
        for field in &definition.fields[..prefix.positions.len()] {
            if let FieldType::Table(index) = field.field_type {
                debug_assert_eq!(schema.table_alignment(index), 1);
            }
        }

        Some(prefix)
    }

    /// The fixed fields and arrays of a nested table that a writer can
    /// reserve in one call, as [`ArrayTail`] describes them. Even with empty
    /// arrays the table's length, including padding and counts, must fit
    /// both its own offset type and `max`. Otherwise the sizer rejects every
    /// value and the generated offsets may be too large for their type.
    pub fn array_tail(
        &self,
        schema: &Schema,
        definition: &Definition,
        max: usize,
    ) -> Option<ArrayTail> {
        if !definition.is_table() {
            return None;
        }

        ArrayTail::lay_out(definition, self.prefix(schema, definition)?)
            .filter(|tail| tail.length <= tail.prefix.limit.min(max))
    }

    /// What `whole` makes of each message's prefix, by each definition's
    /// index, and `None` for every other definition, and for a message
    /// that has no prefix or that `whole` gives nothing for: how a target's
    /// generated code writes each message whole
    pub fn whole_messages<'a, T>(
        &self,
        schema: &'a Schema,
        mut whole: impl FnMut(&'a Definition, FixedPrefix) -> Option<T>,
    ) -> Vec<Option<T>> {
        schema
            .definitions
            .iter()
            .map(|definition| match definition.kind {
                Kind::Message(_) => whole(definition, self.prefix(schema, definition)?),
                Kind::Table(_) | Kind::Struct(_) => None,
            })
            .collect()
    }
}

/// The first fields of a message or a table whose sizes the schema fixes, up
/// to the first that a writer may leave out or whose size isn't fixed, at the
/// positions where a writer puts them: after the header and every field's
/// offset, one after another, without padding.
///
/// A required field that a version or revision added lies there too, since a
/// writer writes every field of its own version. The prefix is all of a table
/// that the generated code writes whole when it holds every field, or every
/// field but a required string after them, whose count follows it.
pub struct FixedPrefix {
    /// The byte length of the header's slots, before the offsets
    header: usize,
    /// The offset size of the header's slots, the offsets and a string's count
    width: usize,
    /// The largest length of the table's offset type
    limit: usize,
    /// Where the offsets end and the first field starts
    start: usize,
    /// The position of each field of the prefix, from the table's start
    positions: Vec<usize>,
    /// Where the prefix ends
    end: usize,
    /// Whether the only field after the prefix is a required string
    string: bool,
    /// The table's length but for its string's bytes, when the prefix, and a
    /// required string after it, are all its fields, and a `usize` holds it
    length: Option<usize>,
}

impl FixedPrefix {
    /// Lays out the first fields of `definition` that `size` gives a fixed
    /// size, or nothing for a struct, or when a position overflows
    fn lay_out(
        definition: &Definition,
        mut size: impl FnMut(FieldType) -> Option<usize>,
    ) -> Option<Self> {
        let (header, width, limit) = match definition.kind {
            Kind::Message(layout) => (
                layout.header_size(),
                layout.offset_type.size(),
                layout.offset_type.max_value(),
            ),
            Kind::Table(offsets) => (0, offsets.size(), offsets.max_value()),
            Kind::Struct(_) => return None,
        };
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);

        let fields = &definition.fields;
        let start = fields.len().checked_mul(width)?.checked_add(header)?;
        let mut positions = Vec::with_capacity(fields.len());
        let mut end = start;
        for field in fields {
            // A field that a writer may leave out has no position of its
            // own, and neither has any field after it
            if field.optional {
                break;
            }
            let Some(size) = size(field.field_type) else {
                break;
            };
            positions.push(end);
            end = end.checked_add(size)?;
        }

        let (string, length) = match &fields[positions.len()..] {
            [] => (false, Some(end)),
            [last] if last.field_type == FieldType::String && !last.optional => {
                (true, end.checked_add(width))
            }
            _ => (false, None),
        };
        Some(Self {
            header,
            width,
            limit,
            start,
            positions,
            end,
            string,
            length,
        })
    }

    /// The byte length of the header's slots, which the offsets follow
    pub fn header(&self) -> usize {
        self.header
    }

    /// The offset size of the header's slots, the offsets and a string's
    /// count
    pub fn width(&self) -> usize {
        self.width
    }

    /// The position of field `index`'s offset, from the table's start
    pub fn slot(&self, index: usize) -> usize {
        // Within the offsets, whose end didn't overflow
        self.header + index * self.width
    }

    /// The position of each field of the prefix, from the table's start
    pub fn positions(&self) -> &[usize] {
        &self.positions
    }

    /// The bytes of each field of the prefix, from the table's start
    pub fn ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let ends = self.positions.iter().skip(1).chain([&self.end]);
        self.positions
            .iter()
            .zip(ends)
            .map(|(&start, &end)| start..end)
    }

    /// Where the prefix ends, from the table's start
    pub fn end(&self) -> usize {
        self.end
    }

    /// The byte length of the prefix's fields, after the offsets
    pub fn bytes(&self) -> usize {
        self.end - self.start
    }

    /// Whether the table's only field after the prefix is a required string
    pub fn has_string(&self) -> bool {
        self.string
    }

    /// Where the count of a required string after the prefix lies, when that
    /// string is the table's only other field
    pub fn string(&self) -> Option<usize> {
        self.string.then_some(self.end)
    }

    /// The position of each field of a table written whole: the prefix's,
    /// and then its string's, whose offset is that of its count
    pub fn whole_positions(&self) -> impl Iterator<Item = usize> + '_ {
        self.positions.iter().copied().chain(self.string())
    }

    /// Whether the prefix ends within the table's offset type and `max`
    pub fn fits(&self, max: usize) -> bool {
        self.end <= self.limit.min(max)
    }

    /// The length of a table that the prefix holds whole, but for the bytes
    /// of a string after it, when that's within its offset type and `max`.
    /// A string's count is counted, so a message of a string that ends where
    /// its offset type does isn't written whole, as no string would fit.
    pub fn whole(&self, max: usize) -> Option<usize> {
        self.length.filter(|&length| length <= self.limit.min(max))
    }

    /// The byte length of a table of only fields of fixed size
    fn table_length(&self, max: usize) -> Option<usize> {
        self.whole(max).filter(|_| !self.string)
    }
}

/// The fields of a nested table that are a prefix of fixed size, which may be
/// empty, and then only required arrays of numbers, at least one, whose
/// padding the schema fixes. Generated code reserves such a table in one
/// call: its length is the arrays' elements after a constant, and each array
/// starts a constant after the end of the one before.
///
/// Writers pad each array so that its elements, after its count, start at a
/// multiple of their size from the table's start. An array's elements then
/// end at a multiple of their size too, so the padding of the next array is
/// constant when its elements are no larger. After smaller elements, it
/// would depend on their number. An array of bools isn't one of numbers,
/// since targets convert its elements.
pub struct ArrayTail {
    prefix: FixedPrefix,
    arrays: Vec<TailArray>,
    /// The table's length while every array is empty
    length: usize,
}

/// An array of an [`ArrayTail`]
pub struct TailArray {
    field: usize,
    size: usize,
    padding: usize,
}

impl ArrayTail {
    /// Lays out the arrays after `prefix`, the first fields of `definition`,
    /// or nothing when another field follows it, or when a position overflows
    fn lay_out(definition: &Definition, prefix: FixedPrefix) -> Option<Self> {
        let first = prefix.positions.len();
        let mut arrays = Vec::with_capacity(definition.fields.len() - first);
        // Of every array empty, whose elements start and end there
        let mut length = prefix.end;
        let mut largest = usize::MAX;
        for (index, field) in definition.fields.iter().enumerate().skip(first) {
            let FieldType::Array(scalar) = field.field_type else {
                return None;
            };
            let size = usize::from(scalar.size());
            if field.optional || scalar == Scalar::Bool || size > largest {
                return None;
            }

            let count_end = length.checked_add(prefix.width)?;
            let elements = count_end.checked_next_multiple_of(size)?;
            arrays.push(TailArray {
                field: index,
                size,
                padding: elements - count_end,
            });
            length = elements;
            largest = size;
        }

        (!arrays.is_empty()).then_some(Self {
            prefix,
            arrays,
            length,
        })
    }

    /// The fields before the arrays, which may be none
    pub fn prefix(&self) -> &FixedPrefix {
        &self.prefix
    }

    /// The arrays, which are the table's fields after the prefix's, in order
    pub fn arrays(&self) -> &[TailArray] {
        &self.arrays
    }

    /// The table's length while every array is empty, which each array's
    /// elements add to: its offsets, its prefix, and each array's padding and
    /// count
    pub fn length(&self) -> usize {
        self.length
    }
}

impl TailArray {
    /// The index of the array's field in its table
    pub fn field(&self) -> usize {
        self.field
    }

    /// The byte length of an element, which is its alignment too
    pub fn size(&self) -> usize {
        self.size
    }

    /// The zero bytes before the array's count, from the end of the field
    /// before it
    pub fn padding(&self) -> usize {
        self.padding
    }
}

/// Finds the byte length of the table at `index` when its fields' sizes are
/// all fixed, and its nested tables' first, into `sizes` by its index, which
/// is `None` for any other definition, or one longer than `max`, and marks
/// it `visited`. Tables nest in place at most 64 deep, and each is sized once.
fn fixed_table_size(
    schema: &Schema,
    index: usize,
    max: usize,
    sizes: &mut [Option<usize>],
    visited: &mut [bool],
) -> Option<usize> {
    if visited[index] {
        return sizes[index];
    }

    let definition = schema.definition(index);
    let size = match definition.kind {
        Kind::Table(_) => FixedPrefix::lay_out(definition, |field_type| {
            fixed_field_size(schema, field_type, |nested| {
                fixed_table_size(schema, nested, max, sizes, visited)
            })
        })
        .and_then(|prefix| prefix.table_length(max)),
        Kind::Message(_) | Kind::Struct(_) => None,
    };

    sizes[index] = size;
    visited[index] = true;
    size
}

/// The byte length of a field whose size the schema fixes: a scalar's, a
/// struct's, or the length of a nested table that `table` gives, when its
/// fields' sizes are all fixed
fn fixed_field_size(
    schema: &Schema,
    field_type: FieldType,
    table: impl FnOnce(usize) -> Option<usize>,
) -> Option<usize> {
    match field_type {
        FieldType::Scalar(scalar) => Some(usize::from(scalar.size())),
        FieldType::Struct(index) => Some(schema.definition(index).struct_layout().size),
        FieldType::Table(index) => table(index),
        FieldType::Array(_)
        | FieldType::String
        | FieldType::StringVector
        | FieldType::StructArray(_)
        | FieldType::Vector(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    /// `T0` of a `uint64`, each table after it of two fields of the one
    /// before, up to `T{last}`, and a message `Top` of `fields` fields of
    /// `T{last}`
    fn tables_in_pairs(last: usize, fields: usize) -> Schema {
        let mut source = "table T0 { x: uint64; }\n".to_owned();
        for index in 1..=last {
            let child = index - 1;
            writeln!(source, "table T{index} {{ a: T{child}; b: T{child}; }}").unwrap();
        }
        let top: Vec<String> = (0..fields)
            .map(|field| format!("f{field}: T{last};"))
            .collect();
        writeln!(source, "message Top {{ {} }}", top.join(" ")).unwrap();

        crate::parse(&source).unwrap()
    }

    /// The byte length of `T{index}`: `s(0) = 12` and `s(i) = 2 × s(i - 1) + 8`
    fn length_in_pairs(index: usize) -> u128 {
        20 * (1 << index) - 8
    }

    fn index_of(schema: &Schema, name: &str) -> usize {
        let names = schema.definitions.iter().map(|definition| &definition.name);
        names.into_iter().position(|n| n == name).unwrap()
    }

    #[test]
    fn fixed_tables_must_fit_their_own_offsets_even_with_a_wider_parent() {
        let schema = crate::parse(
            "table Child (offset_type: uint8) { a: Block; b: Block; c: Block; d: Block; }
             table Parent { child: Child; }
             struct Block { a: uint64; b: uint64; c: uint64; d: uint64;
                            e: uint64; f: uint64; g: uint64; h: uint64; }",
        )
        .unwrap();
        let fixed = FixedSizes::new(&schema, usize::MAX);
        assert!(fixed.table(index_of(&schema, "Child")).is_none());
        assert!(fixed.table(index_of(&schema, "Parent")).is_none());
    }

    #[test]
    fn tables_longer_than_their_offsets_address_have_no_fixed_size() {
        // Tables nest at most 64 deep, `Top` among them, which is deep enough
        // to overflow both 32-bit offsets and a 64-bit `usize`.
        let schema = tables_in_pairs(62, 1);
        let fixed = FixedSizes::new(&schema, usize::MAX);

        for index in 0..=62 {
            let expected = u32::try_from(length_in_pairs(index))
                .ok()
                .map(|size| size as usize);
            let table = index_of(&schema, &format!("T{index}"));
            assert_eq!(fixed.table(table), expected, "T{index}");
        }
    }

    #[test]
    fn fields_that_end_beyond_a_usize_have_no_positions() {
        let schema = tables_in_pairs(0, 2);
        let top = schema.definition(index_of(&schema, "Top"));

        // Exercise the arithmetic independently of a child's offset limit.
        let prefix = FixedPrefix::lay_out(top, |_| Some(usize::MAX / 2));
        assert!(prefix.is_none());
    }

    #[test]
    fn a_prefix_ends_at_an_optional_field_and_counts_a_string_after_it() {
        let schema = crate::parse(
            "struct P { a: uint64; b: uint64; }
            message Whole (sized, version: 2, since: 1, offset_type: uint8) {
                a: P; b: uint16 (since: 2); s: string (since: 2);
            }
            message Partial (offset_type: uint16) { a: uint8; b: P; c: uint32?; d: uint8; }",
        )
        .unwrap();
        let fixed = FixedSizes::new(&schema, usize::MAX);

        // The length and the version, and then three offsets: the fields
        // start at 5, and the string's count at 5 + 16 + 2 = 23
        let whole = fixed.prefix(&schema, schema.definition(1)).unwrap();
        assert_eq!((whole.header(), whole.width()), (2, 1));
        assert_eq!(
            (0..3).map(|index| whole.slot(index)).collect::<Vec<_>>(),
            [2, 3, 4]
        );
        assert_eq!(whole.positions(), [5, 21]);
        assert_eq!(whole.whole_positions().collect::<Vec<_>>(), [5, 21, 23]);
        assert_eq!(whole.ranges().collect::<Vec<_>>(), [5..21, 21..23]);
        assert_eq!(whole.string(), Some(23));
        assert_eq!(whole.whole(usize::MAX), Some(24));
        assert_eq!(whole.whole(24), Some(24));
        assert_eq!(whole.whole(23), None);

        // Four offsets of 2 bytes, then the fields before the optional one
        let partial = fixed.prefix(&schema, schema.definition(2)).unwrap();
        assert_eq!(partial.positions(), [8, 9]);
        assert_eq!((partial.end(), partial.bytes()), (25, 17));
        assert_eq!(partial.string(), None);
        assert_eq!(partial.whole(usize::MAX), None);
        assert!(partial.fits(25));
        assert!(!partial.fits(24));
    }

    /// The length of the array tail of a table of `fields`, while its arrays
    /// are empty, and each array's element size and padding, when it has one
    fn tail_of(fields: &str) -> Option<(usize, Vec<(usize, usize)>)> {
        let schema = crate::parse(&format!(
            "table Data {{ {fields} }} message Top {{ data: Data; }}"
        ))
        .unwrap();
        let tail = FixedSizes::new(&schema, usize::MAX).array_tail(
            &schema,
            schema.definition(index_of(&schema, "Data")),
            usize::MAX,
        )?;
        let arrays = tail.arrays().iter();
        Some((
            tail.length(),
            arrays
                .map(|array| (array.size(), array.padding()))
                .collect(),
        ))
    }

    #[test]
    fn the_arrays_after_a_prefix_start_after_constant_padding() {
        // Four offsets, a byte, 3 of padding and a count: the samples start
        // at 24, and the next elements after 4 of padding and a count
        assert_eq!(
            tail_of("a: uint8; b: [float64]; c: [int64]; d: [uint16];"),
            Some((36, vec![(8, 3), (8, 4), (2, 0)]))
        );
        // Without a prefix: the elements of the first start at 8, after an
        // offset and a count, and at 16, after two offsets, 4 of padding and
        // a count, and the uint32s at 20
        assert_eq!(tail_of("a: [uint8];"), Some((8, vec![(1, 0)])));
        assert_eq!(
            tail_of("a: [int64]; b: [uint32];"),
            Some((20, vec![(8, 4), (4, 0)]))
        );

        // Each byte before the array takes 5 with its offset, so that the
        // prefix ends at every position modulo 8
        for (bytes, padding) in [0, 3, 6, 1, 4, 7, 2, 5].into_iter().enumerate() {
            let mut fields = "x: uint32; ".to_owned();
            for index in 0..bytes {
                write!(fields, "b{index}: uint8; ").unwrap();
            }
            fields.push_str("v: [float64];");

            let length = 12 + 5 * bytes + padding + 4;
            assert_eq!(length % 8, 0);
            assert_eq!(
                tail_of(&fields),
                Some((length, vec![(8, padding)])),
                "{fields}"
            );
        }
    }

    #[test]
    fn other_fields_and_larger_elements_after_smaller_ones_make_no_array_tail() {
        for fields in [
            "a: uint32; b: uint8;",
            "a: [uint8]; b: [uint16];",
            "a: [uint32]; b: [float64];",
            "a: uint8?; b: [int32];",
            "a: [uint32]?;",
            "a: [uint32]; b: [uint32]?;",
            "a: [bool];",
            "a: [uint8]; b: string;",
            "a: string; b: [uint8];",
            "a: [uint8]; b: uint8;",
            "a: [string];",
        ] {
            assert_eq!(tail_of(fields), None, "{fields}");
        }
    }

    #[test]
    fn an_array_tail_is_a_nested_tables_and_within_the_maximum() {
        let schema = crate::parse(
            "table Data { a: uint32; b: [uint32]; }
            message Top { a: uint32; b: [uint32]; data: Data; }
            message Arrays { a: uint32; b: [uint32]; }",
        )
        .unwrap();
        let fixed = FixedSizes::new(&schema, usize::MAX);
        let tail = |name: &str, max: usize| {
            let definition = schema.definition(index_of(&schema, name));
            fixed.array_tail(&schema, definition, max)
        };

        // Two offsets, the uint32 and the count
        assert_eq!(tail("Data", 16).map(|tail| tail.length()), Some(16));
        assert!(tail("Data", 15).is_none());
        assert!(tail("Arrays", usize::MAX).is_none());
    }
}
