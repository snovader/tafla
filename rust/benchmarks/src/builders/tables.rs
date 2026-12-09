//! Tables that later changes to `TableBuilder` must hold: tables of arrays
//! and strings at the sizes where a builder could switch between copying
//! and keeping a value, many short strings and scalars, vectors of many
//! small tables, and a vector too long for its table. Each table is nested
//! in a root.
//!
//! Most of them are a root of one field, a table that a [`TableContents`]
//! fills, or a vector of tables that an [`ItemContents`] fills: both fill a
//! builder and a table in place alike, through [`Fields`], so each way of a
//! shape sets the same fields with the same code.

use std::fmt::Debug;

use tafla::{BuildError, InPlaceTable, OffsetType, TableBuilder, TableLayout, TableReader};

use super::{
    BUILDERS, BY_REFERENCE, IN_PLACE, Shape, Variant, expect, expect_fields, nested_table,
};
use crate::codec::Error;
use crate::workloads::thousands;

/// The byte of each uint8 array of the tables of arrays and of the rejected
/// vector
const ARRAY_BYTE: u8 = 9;

/// The elements of each array of the tables of arrays of 1,000 elements
const ARRAY_ELEMENTS: u16 = 1_000;

/// The layout of the rejected vector, whose uint16 offsets limit a table to
/// 65,535 bytes
const UINT16_LAYOUT: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);

/// The setters that the shapes' tables use, which a builder and a table in
/// place both have, so that one function fills the tables of each way
pub trait Fields<'a> {
    /// Sets a uint8 field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_u8(&mut self, value: u8) -> Result<(), BuildError>;

    /// Sets a uint32 field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_u32(&mut self, value: u32) -> Result<(), BuildError>;

    /// Sets a string field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_str(&mut self, string: &'a str) -> Result<(), BuildError>;

    /// Sets a uint8 array field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_u8_array(&mut self, values: &'a [u8]) -> Result<(), BuildError>;

    /// Sets an int16 array field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_i16_array(&mut self, values: &'a [i16]) -> Result<(), BuildError>;

    /// Sets an int32 array field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_i32_array(&mut self, values: &'a [i32]) -> Result<(), BuildError>;

    /// Sets a float32 array field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_f32_array(&mut self, values: &'a [f32]) -> Result<(), BuildError>;

    /// Sets a float64 array field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_f64_array(&mut self, values: &'a [f64]) -> Result<(), BuildError>;
}

/// Implements [`Fields`] for `$type`, with its own setters of the same
/// names
macro_rules! fields_of {
    ($type:ident $(<$lifetime:lifetime>)?) => {
        impl<'a> Fields<'a> for $type<$($lifetime,)? 'a> {
            #[inline]
            fn set_u8(&mut self, value: u8) -> Result<(), BuildError> {
                $type::set_u8(self, value)
            }

            #[inline]
            fn set_u32(&mut self, value: u32) -> Result<(), BuildError> {
                $type::set_u32(self, value)
            }

            #[inline]
            fn set_str(&mut self, string: &'a str) -> Result<(), BuildError> {
                $type::set_str(self, string)
            }

            #[inline]
            fn set_u8_array(&mut self, values: &'a [u8]) -> Result<(), BuildError> {
                $type::set_u8_array(self, values)
            }

            #[inline]
            fn set_i16_array(&mut self, values: &'a [i16]) -> Result<(), BuildError> {
                $type::set_i16_array(self, values)
            }

            #[inline]
            fn set_i32_array(&mut self, values: &'a [i32]) -> Result<(), BuildError> {
                $type::set_i32_array(self, values)
            }

            #[inline]
            fn set_f32_array(&mut self, values: &'a [f32]) -> Result<(), BuildError> {
                $type::set_f32_array(self, values)
            }

            #[inline]
            fn set_f64_array(&mut self, values: &'a [f64]) -> Result<(), BuildError> {
                $type::set_f64_array(self, values)
            }
        }
    };
}

fields_of!(TableBuilder);
fields_of!(InPlaceTable<'_>);

/// The fields of a table nested in a root of one field
pub trait TableContents: 'static {
    /// The fields of the table
    fn fields(&self) -> usize;

    /// Sets the table's fields
    ///
    /// # Errors
    ///
    /// A setter's error.
    fn fill<'a, T: Fields<'a>>(&'a self, table: &mut T) -> Result<(), BuildError>;

    /// Checks the values of `table`, read from `root`, the bytes of the
    /// root table
    ///
    /// # Errors
    ///
    /// A decode error, or an error that names what differs.
    fn read(&self, table: &TableReader<'_>, root: &[u8]) -> Result<(), Error>;
}

/// A root of one field, a table that `contents` fills
pub struct NestedShape<C> {
    pub name: String,
    pub contents: C,
}

impl<C: TableContents> Shape for NestedShape<C> {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: nested_builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: nested_by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: nested_in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        false
    }

    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        let root = TableReader::new(bytes, TableLayout::DEFAULT);
        let table = nested_table(&root, root.root_offset(0)?)?;
        expect_fields(&table, self.contents.fields())?;

        self.contents.read(&table, bytes)
    }
}

/// The builder of a nested table, its fields set
#[inline]
fn table_builder<C: TableContents>(contents: &C) -> Result<TableBuilder<'_>, BuildError> {
    let mut table =
        TableBuilder::with_room(contents.fields(), contents.fields(), TableLayout::DEFAULT)?;
    contents.fill(&mut table)?;

    Ok(table)
}

/// The table from a builder of its own, which the root's takes with
/// `set_table()`
#[inline(never)]
fn nested_builders<C: TableContents>(input: &NestedShape<C>) -> Result<Vec<u8>, BuildError> {
    let table = table_builder(&input.contents)?;

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
    root.set_table(table)?;

    root.to_bytes()
}

/// The table from a builder of its own, which the root's borrows with
/// `set_table(&table)`
#[inline(never)]
fn nested_by_reference<C: TableContents>(input: &NestedShape<C>) -> Result<Vec<u8>, BuildError> {
    let table = table_builder(&input.contents)?;

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
    root.set_table(&table)?;

    root.to_bytes()
}

/// The table recorded in place with `set_table_with()`
#[inline(never)]
fn nested_in_place<C: TableContents>(input: &NestedShape<C>) -> Result<Vec<u8>, BuildError> {
    let contents = &input.contents;

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_table_with(contents.fields(), |table| contents.fill(table))?;

    root.to_bytes()
}

/// A table of `count` uint8 arrays, each `bytes`
pub struct Uint8Arrays {
    pub count: usize,
    pub bytes: Vec<u8>,
}

/// The tables of 1,000 uint8 arrays of 63 and of 255 bytes of 9
pub fn uint8_arrays() -> Vec<NestedShape<Uint8Arrays>> {
    let count = 1_000;

    [63, 255]
        .into_iter()
        .map(|length| NestedShape {
            name: format!("table of {} uint8 arrays of {length} B", thousands(count)),
            contents: Uint8Arrays {
                count,
                bytes: vec![ARRAY_BYTE; length],
            },
        })
        .collect()
}

impl TableContents for Uint8Arrays {
    fn fields(&self) -> usize {
        self.count
    }

    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, table: &mut T) -> Result<(), BuildError> {
        for _ in 0..self.count {
            table.set_u8_array(self.bytes.as_slice())?;
        }

        Ok(())
    }

    fn read(&self, table: &TableReader<'_>, _: &[u8]) -> Result<(), Error> {
        for index in 0..self.count {
            let array = table.get_u8_array(table.root_offset(index)?)?;
            expect(&format!("Array {index}"), array, self.bytes.as_slice())?;
        }

        Ok(())
    }
}

/// A table of `count` int16 arrays, each `elements`
pub struct Int16Arrays {
    pub count: usize,
    /// Each array's elements: 1,000, element j being j - 500
    pub elements: Vec<i16>,
}

/// The table of 100 int16 arrays of 1,000 elements
pub fn int16_arrays() -> NestedShape<Int16Arrays> {
    let count = 100;

    NestedShape {
        name: format!(
            "table of {count} int16 arrays of {}",
            thousands(ARRAY_ELEMENTS.into())
        ),
        contents: Int16Arrays {
            count,
            elements: (0..ARRAY_ELEMENTS).map(|j| j.cast_signed() - 500).collect(),
        },
    }
}

impl TableContents for Int16Arrays {
    fn fields(&self) -> usize {
        self.count
    }

    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, table: &mut T) -> Result<(), BuildError> {
        for _ in 0..self.count {
            table.set_i16_array(self.elements.as_slice())?;
        }

        Ok(())
    }

    fn read(&self, table: &TableReader<'_>, _: &[u8]) -> Result<(), Error> {
        for index in 0..self.count {
            let array = table.get_i16_array(table.root_offset(index)?)?;
            let expected = self.elements.iter().copied();
            expect_elements(&format!("array {index}"), array.iter(), expected)?;
        }

        Ok(())
    }
}

/// A table of a uint8, 1, and `count` float64 arrays, each `elements`, the
/// first of which is padded after the uint8
pub struct Float64Arrays {
    pub count: usize,
    /// Each array's elements: 1,000, element j being j + 0.5
    pub elements: Vec<f64>,
}

/// The table of 100 float64 arrays of 1,000 elements, after a uint8
pub fn float64_arrays() -> NestedShape<Float64Arrays> {
    let count = 100;

    NestedShape {
        name: format!(
            "table of {count} float64 arrays of {}",
            thousands(ARRAY_ELEMENTS.into())
        ),
        contents: Float64Arrays {
            count,
            elements: (0..ARRAY_ELEMENTS).map(|j| f64::from(j) + 0.5).collect(),
        },
    }
}

impl TableContents for Float64Arrays {
    fn fields(&self) -> usize {
        1 + self.count
    }

    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, table: &mut T) -> Result<(), BuildError> {
        table.set_u8(1)?;
        for _ in 0..self.count {
            table.set_f64_array(self.elements.as_slice())?;
        }

        Ok(())
    }

    fn read(&self, table: &TableReader<'_>, root: &[u8]) -> Result<(), Error> {
        expect("The uint8", table.get_u8(table.root_offset(0)?)?, 1)?;

        for index in 1..=self.count {
            let array = table.get_f64_array(table.root_offset(index)?)?;
            let position = position_in(root, array.as_bytes());
            expect(
                &format!("The position of array {index}'s elements modulo 8"),
                position % 8,
                0,
            )?;

            // By their bits, as the suites compare floats
            let bits = array.iter().map(f64::to_bits);
            let expected = self.elements.iter().map(|value| value.to_bits());
            expect_elements(&format!("array {index}'s bits"), bits, expected)?;
        }

        Ok(())
    }
}

/// A table of `count` strings, each `value`
pub struct StringFields {
    pub count: usize,
    pub value: String,
}

/// The tables of 2,000 strings of 63, 64, 255 and 256 bytes of ASCII
pub fn string_fields() -> Vec<NestedShape<StringFields>> {
    let count = 2_000;

    [63, 64, 255, 256]
        .into_iter()
        .map(|length| NestedShape {
            name: format!("table of {} strings of {length} B", thousands(count)),
            contents: StringFields {
                count,
                value: "s".repeat(length),
            },
        })
        .collect()
}

/// The tables of 16, 100 and 20,000 strings of 8 bytes of ASCII
pub fn short_string_fields() -> Vec<NestedShape<StringFields>> {
    [16, 100, 20_000]
        .into_iter()
        .map(|count| NestedShape {
            name: format!("table of {} strings of 8 B", thousands(count)),
            contents: StringFields {
                count,
                value: "h".repeat(8),
            },
        })
        .collect()
}

impl TableContents for StringFields {
    fn fields(&self) -> usize {
        self.count
    }

    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, table: &mut T) -> Result<(), BuildError> {
        for _ in 0..self.count {
            table.set_str(self.value.as_str())?;
        }

        Ok(())
    }

    fn read(&self, table: &TableReader<'_>, _: &[u8]) -> Result<(), Error> {
        for index in 0..self.count {
            let string = table.get_str(table.root_offset(index)?)?;
            expect(&format!("String {index}"), string, self.value.as_str())?;
        }

        Ok(())
    }
}

/// A table of `count` uint32s, each its index
pub struct Uint32Fields {
    pub count: usize,
}

/// The table of 20,000 uint32s
pub fn uint32_fields() -> NestedShape<Uint32Fields> {
    let count = 20_000;

    NestedShape {
        name: format!("table of {} uint32s", thousands(count)),
        contents: Uint32Fields { count },
    }
}

impl TableContents for Uint32Fields {
    fn fields(&self) -> usize {
        self.count
    }

    #[allow(clippy::cast_possible_truncation)]
    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, table: &mut T) -> Result<(), BuildError> {
        for index in 0..self.count {
            table.set_u32(index as u32)?;
        }

        Ok(())
    }

    fn read(&self, table: &TableReader<'_>, _: &[u8]) -> Result<(), Error> {
        for index in 0..self.count {
            let value = table.get_u32(table.root_offset(index)?)?;
            expect(&format!("Uint32 {index}"), value as usize, index)?;
        }

        Ok(())
    }
}

/// The fields of each item of a vector of tables in a root of one field
pub trait ItemContents: 'static {
    /// The fields of each item
    fn fields(&self) -> usize;

    /// Sets the fields of item `index`
    ///
    /// # Errors
    ///
    /// A setter's error.
    fn fill<'a, T: Fields<'a>>(&'a self, item: &mut T, index: usize) -> Result<(), BuildError>;

    /// Checks that `item` holds the values of item `index`
    ///
    /// # Errors
    ///
    /// A decode error, or an error that names what differs.
    fn read(&self, item: &TableReader<'_>, index: usize) -> Result<(), Error>;
}

/// A root of one field, a vector of `count` tables that `item` fills
pub struct VectorShape<C> {
    pub name: String,
    pub count: usize,
    pub item: C,
}

impl<C: ItemContents> Shape for VectorShape<C> {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: vector_builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: vector_by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: vector_in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        false
    }

    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        let reader = TableReader::new(bytes, TableLayout::DEFAULT);
        let items = reader.get_vector(reader.root_offset(0)?)?;
        expect("The vector's items", items.len(), self.count)?;

        for (index, item) in items.iter_in_place().enumerate() {
            let item = TableReader::new(item?, TableLayout::DEFAULT);
            expect_fields(&item, self.item.fields())?;
            self.item.read(&item, index)?;
        }

        Ok(())
    }
}

/// The builders of the vector's items, their fields set
#[inline]
fn item_builders<C: ItemContents>(
    input: &VectorShape<C>,
) -> Result<Vec<TableBuilder<'_>>, BuildError> {
    let mut items = Vec::with_capacity(input.count);
    for index in 0..input.count {
        let mut item = TableBuilder::with_room(
            input.item.fields(),
            input.item.fields(),
            TableLayout::DEFAULT,
        )?;
        input.item.fill(&mut item, index)?;
        items.push(item);
    }

    Ok(items)
}

/// Each item from a builder of its own, which `set_vector()` takes
#[inline(never)]
fn vector_builders<C: ItemContents>(input: &VectorShape<C>) -> Result<Vec<u8>, BuildError> {
    let items = item_builders(input)?;

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
    root.set_vector(items)?;

    root.to_bytes()
}

/// Each item from a builder of its own, which `set_vector()` borrows
#[inline(never)]
fn vector_by_reference<C: ItemContents>(input: &VectorShape<C>) -> Result<Vec<u8>, BuildError> {
    let items = item_builders(input)?;

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
    root.set_vector(items.iter())?;

    root.to_bytes()
}

/// Every item recorded in place with `set_vector_with()`
#[inline(never)]
fn vector_in_place<C: ItemContents>(input: &VectorShape<C>) -> Result<Vec<u8>, BuildError> {
    let item = &input.item;

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector_with(input.count, item.fields(), |index, table| {
        item.fill(table, index)
    })?;

    root.to_bytes()
}

/// An item of 32 bytes: a uint32, its index, and `value`
pub struct SmallItem {
    /// 16 bytes of ASCII
    pub value: String,
}

/// The vector of 5,000 tables of 32 bytes
pub fn small_items() -> VectorShape<SmallItem> {
    let count = 5_000;

    VectorShape {
        name: format!("vector of {} tables of 32 B", thousands(count)),
        count,
        item: SmallItem {
            value: "r".repeat(16),
        },
    }
}

impl ItemContents for SmallItem {
    fn fields(&self) -> usize {
        2
    }

    #[allow(clippy::cast_possible_truncation)]
    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, item: &mut T, index: usize) -> Result<(), BuildError> {
        item.set_u32(index as u32)?;
        item.set_str(self.value.as_str())
    }

    fn read(&self, item: &TableReader<'_>, index: usize) -> Result<(), Error> {
        let value = item.get_u32(item.root_offset(0)?)?;
        expect(&format!("Item {index}'s uint32"), value as usize, index)?;
        let string = item.get_str(item.root_offset(1)?)?;
        expect(
            &format!("Item {index}'s string"),
            string,
            self.value.as_str(),
        )
    }
}

/// An item of 512 bytes: a uint32, its index, and `elements`
pub struct LargeItem {
    /// 124 float32s, element j being j + 0.25
    pub elements: Vec<f32>,
}

/// The vector of 1,000 tables of 512 bytes
pub fn large_items() -> VectorShape<LargeItem> {
    let count = 1_000;

    VectorShape {
        name: format!("vector of {} tables of 512 B", thousands(count)),
        count,
        item: LargeItem {
            elements: (0..124_u16).map(|j| f32::from(j) + 0.25).collect(),
        },
    }
}

impl ItemContents for LargeItem {
    fn fields(&self) -> usize {
        2
    }

    #[allow(clippy::cast_possible_truncation)]
    #[inline]
    fn fill<'a, T: Fields<'a>>(&'a self, item: &mut T, index: usize) -> Result<(), BuildError> {
        item.set_u32(index as u32)?;
        item.set_f32_array(self.elements.as_slice())
    }

    fn read(&self, item: &TableReader<'_>, index: usize) -> Result<(), Error> {
        let value = item.get_u32(item.root_offset(0)?)?;
        expect(&format!("Item {index}'s uint32"), value as usize, index)?;

        // By their bits, as the suites compare floats
        let array = item.get_f32_array(item.root_offset(1)?)?;
        let bits = array.iter().map(f32::to_bits);
        let expected = self.elements.iter().map(|value| value.to_bits());
        expect_elements(&format!("item {index}'s float32 bits"), bits, expected)
    }
}

/// A root of 2 fields: a uint8 array of one byte, 1, and a padded document.
///
/// The document has 3 fields: its count of rows, as a uint32, an int32
/// column, each row's index, and a float64 column, each row's index + 0.5.
/// The float64 column makes the document need 8-byte alignment, which the
/// array before it doesn't leave, so it's padded.
pub struct PaddedDocument {
    pub name: String,
    pub rows: u32,
    pub prefix: Vec<u8>,
    pub ints: Vec<i32>,
    pub floats: Vec<f64>,
}

/// The padded document of 1,000 rows
pub fn padded_document() -> PaddedDocument {
    let rows: u16 = 1_000;

    PaddedDocument {
        name: format!("padded document of {} rows", thousands(rows.into())),
        rows: rows.into(),
        prefix: vec![1],
        ints: (0..rows).map(i32::from).collect(),
        floats: (0..rows).map(|row| f64::from(row) + 0.5).collect(),
    }
}

impl Shape for PaddedDocument {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: document_builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: document_by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: document_in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        false
    }

    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        let root = TableReader::new(bytes, TableLayout::DEFAULT);
        let prefix = root.get_u8_array(root.root_offset(0)?)?;
        expect("The prefix", prefix, self.prefix.as_slice())?;

        let position = root.root_offset(1)?;
        expect("The document's position modulo 8", position % 8, 0)?;
        let document = nested_table(&root, position)?;
        expect_fields(&document, 3)?;

        let rows = document.get_u32(document.root_offset(0)?)?;
        expect("The rows", rows, self.rows)?;
        let ints = document.get_i32_array(document.root_offset(1)?)?;
        let expected = self.ints.iter().copied();
        expect_elements("the int32 column", ints.iter(), expected)?;

        let floats = document.get_f64_array(document.root_offset(2)?)?;
        let position = position_in(bytes, floats.as_bytes());
        expect("The float64 column's position modulo 8", position % 8, 0)?;
        // By their bits, as the suites compare floats
        let bits = floats.iter().map(f64::to_bits);
        let expected = self.floats.iter().map(|value| value.to_bits());
        expect_elements("the float64 column's bits", bits, expected)
    }
}

/// Sets the document's fields
#[inline]
fn fill_document<'a, T: Fields<'a>>(
    document: &mut T,
    input: &'a PaddedDocument,
) -> Result<(), BuildError> {
    document.set_u32(input.rows)?;
    document.set_i32_array(input.ints.as_slice())?;
    document.set_f64_array(input.floats.as_slice())
}

/// The builder of the document, its fields set
#[inline]
fn document_builder(input: &PaddedDocument) -> Result<TableBuilder<'_>, BuildError> {
    let mut document = TableBuilder::with_room(3, 3, TableLayout::DEFAULT)?;
    fill_document(&mut document, input)?;

    Ok(document)
}

/// The document from a builder of its own, which the root's takes with
/// `set_table()`
#[inline(never)]
fn document_builders(input: &PaddedDocument) -> Result<Vec<u8>, BuildError> {
    let document = document_builder(input)?;

    let mut root = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
    root.set_u8_array(input.prefix.as_slice())?;
    root.set_table(document)?;

    root.to_bytes()
}

/// The document from a builder of its own, which the root's borrows with
/// `set_table(&document)`
#[inline(never)]
fn document_by_reference(input: &PaddedDocument) -> Result<Vec<u8>, BuildError> {
    let document = document_builder(input)?;

    let mut root = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
    root.set_u8_array(input.prefix.as_slice())?;
    root.set_table(&document)?;

    root.to_bytes()
}

/// The document recorded in place with `set_table_with()`
#[inline(never)]
fn document_in_place(input: &PaddedDocument) -> Result<Vec<u8>, BuildError> {
    let mut root = TableBuilder::new(2, TableLayout::DEFAULT)?;
    root.set_u8_array(input.prefix.as_slice())?;
    root.set_table_with(3, |document| fill_document(document, input))?;

    root.to_bytes()
}

/// A root of uint16 offsets, of a vector that the builder rejects.
///
/// The vector holds `count` tables of 1,000 bytes, each of a uint8 array,
/// `bytes`, and of uint16 offsets too. The items make the table far longer
/// than uint16 offsets reach. Each way checks that the builder rejects the
/// vector with its error for a table too long for uint16 offsets, which
/// names the root's one field and the length that the vector makes the
/// root, and returns no bytes, which the check compares as any way's.
pub struct RejectedVector {
    pub name: String,
    pub count: usize,
    /// Each item's array: 996 bytes of 9
    pub bytes: Vec<u8>,
}

/// The rejected vector of 2,000 tables of 1,000 bytes
pub fn rejected_vector() -> RejectedVector {
    let count = 2_000;

    RejectedVector {
        name: format!("rejected vector of {} tables of 1,000 B", thousands(count)),
        count,
        bytes: vec![ARRAY_BYTE; 996],
    }
}

impl Shape for RejectedVector {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: rejected_builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: rejected_by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: rejected_in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        false
    }

    /// Checks that no way wrote the table, which each way returns as no
    /// bytes
    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.is_empty() {
            return Ok(());
        }

        Err(format!(
            "{}: the builder wrote {} bytes of a table too long for uint16 offsets",
            self.name,
            bytes.len()
        )
        .into())
    }
}

/// The builders of the rejected vector's items, of uint16 offsets
#[inline]
fn rejected_items(input: &RejectedVector) -> Result<Vec<TableBuilder<'_>>, BuildError> {
    let mut items = Vec::with_capacity(input.count);
    for _ in 0..input.count {
        let mut item = TableBuilder::new(1, UINT16_LAYOUT)?;
        item.set_u8_array(input.bytes.as_slice())?;
        items.push(item);
    }

    Ok(items)
}

/// Each item from a builder of its own, which `set_vector()` takes and
/// rejects
#[inline(never)]
fn rejected_builders(input: &RejectedVector) -> Result<Vec<u8>, BuildError> {
    let items = rejected_items(input)?;

    let mut root = TableBuilder::new(1, UINT16_LAYOUT)?;
    let set = root.set_vector(items);

    rejected(set, &root, input)
}

/// Each item from a builder of its own, which `set_vector()` borrows and
/// rejects
#[inline(never)]
fn rejected_by_reference(input: &RejectedVector) -> Result<Vec<u8>, BuildError> {
    let items = rejected_items(input)?;

    let mut root = TableBuilder::new(1, UINT16_LAYOUT)?;
    let set = root.set_vector(items.iter());

    rejected(set, &root, input)
}

/// Every item recorded in place with `set_vector_with()`, which rejects
/// the vector
#[inline(never)]
fn rejected_in_place(input: &RejectedVector) -> Result<Vec<u8>, BuildError> {
    let bytes = input.bytes.as_slice();

    let mut root = TableBuilder::new(1, UINT16_LAYOUT)?;
    let set = root.set_vector_with(input.count, 1, |_, item| item.set_u8_array(bytes));

    rejected(set, &root, input)
}

/// No bytes, once `set`, the rejected vector's setter, failed with the
/// builder's error for a table too long for uint16 offsets, for the root's
/// one field and the length that `input` makes the root. Any other error,
/// such as an item's own, is returned, and a vector that was set is
/// written, whose bytes the check rejects.
fn rejected(
    set: Result<(), BuildError>,
    root: &TableBuilder<'_>,
    input: &RejectedVector,
) -> Result<Vec<u8>, BuildError> {
    match set {
        Err(BuildError::TooLong {
            index: 0,
            length,
            offset_type: OffsetType::Uint16,
        }) if length == rejected_length(input) => Ok(Vec::new()),
        Err(error) => Err(error),
        Ok(()) => root.to_bytes(),
    }
}

/// The length that the rejected vector makes its root: the offset of its one
/// field, the vector's count and the end of each item, and the items, each
/// of an offset, its array's count and the array
const fn rejected_length(input: &RejectedVector) -> u64 {
    let offset = 2;
    let item = offset + 2 + input.bytes.len();

    (offset + 2 + (2 + item) * input.count) as u64
}

/// The position of `bytes`, read from `root`, from the start of `root`
fn position_in(root: &[u8], bytes: &[u8]) -> usize {
    bytes.as_ptr().addr() - root.as_ptr().addr()
}

/// Checks that `values` are `expected`, naming the first element that
/// differs, rather than every element of both
fn expect_elements<T>(
    what: &str,
    values: impl ExactSizeIterator<Item = T>,
    expected: impl ExactSizeIterator<Item = T>,
) -> Result<(), Error>
where
    T: PartialEq + Debug,
{
    expect(
        &format!("The length of {what}"),
        values.len(),
        expected.len(),
    )?;

    for (index, (value, expected)) in values.zip(expected).enumerate() {
        if value != expected {
            return Err(
                format!("Element {index} of {what} is {value:?} rather than {expected:?}").into(),
            );
        }
    }

    Ok(())
}
