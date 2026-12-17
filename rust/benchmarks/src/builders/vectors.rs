//! Vectors of many small tables, and then the vectors that later changes
//! to `TableBuilder` must hold: vectors of small and of large tables, and a
//! vector too long for its table.
//!
//! The later vectors are each a root of one field, a vector of tables that
//! an [`ItemContents`] fills, except the rejected vector. An item fills a
//! builder and a table in place alike, through [`Fields`], so each way of a
//! shape sets the same fields with the same code.

use std::fmt::Debug;

use tafla::{BuildError, InPlaceTable, OffsetType, TableBuilder, TableLayout, TableReader};

use super::{BUILDERS, BY_REFERENCE, IN_PLACE, Shape, Variant, expect, expect_fields};
use crate::codec::Error;
use crate::workloads::thousands;

/// The byte of each uint8 array of the rejected vector
const ARRAY_BYTE: u8 = 9;

/// The layout of the rejected vector, whose uint16 offsets limit a table to
/// 65,535 bytes
const UINT16_LAYOUT: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);

/// A root table of a vector of `count` tables of 1 field each: the item's
/// index, as a uint32
pub struct Uint32Items {
    pub name: String,
    pub count: usize,
}

/// The vector of 100,000 tables of a uint32, which only a long run times
pub fn uint32_items() -> Uint32Items {
    let count = 100_000;
    Uint32Items {
        name: format!("vector of {} tables of a uint32", thousands(count)),
        count,
    }
}

impl Shape for Uint32Items {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: uint32_builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: uint32_by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: uint32_in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        true
    }

    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        let reader = TableReader::new(bytes, TableLayout::DEFAULT);
        let items = reader.get_vector(reader.root_offset(0)?)?;
        expect("The vector's items", items.len(), self.count)?;

        for (index, item) in items.iter_in_place().enumerate() {
            let item = TableReader::new(item?, TableLayout::DEFAULT);
            let value = item.get_u32(item.root_offset(0)?)?;
            expect(&format!("Item {index}'s uint32"), value as usize, index)?;
        }

        Ok(())
    }
}

/// The builder of item `index` of the vector of uint32s
#[allow(clippy::cast_possible_truncation)]
#[inline]
fn uint32_item(index: usize) -> Result<TableBuilder<'static>, BuildError> {
    let mut item = TableBuilder::new(1, TableLayout::DEFAULT)?;
    item.set_u32(index as u32)?;

    Ok(item)
}

/// Each item from a builder of its own, which `set_vector()` takes
#[inline(never)]
fn uint32_builders(input: &Uint32Items) -> Result<Vec<u8>, BuildError> {
    let mut items = Vec::with_capacity(input.count);
    for index in 0..input.count {
        items.push(uint32_item(index)?);
    }

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector(items)?;

    root.to_bytes()
}

/// Each item from a builder of its own, which `set_vector()` borrows
#[inline(never)]
fn uint32_by_reference(input: &Uint32Items) -> Result<Vec<u8>, BuildError> {
    let mut items = Vec::with_capacity(input.count);
    for index in 0..input.count {
        items.push(uint32_item(index)?);
    }

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector(items.iter())?;

    root.to_bytes()
}

/// Every item recorded in place with `set_vector_with()`
#[allow(clippy::cast_possible_truncation)]
#[inline(never)]
fn uint32_in_place(input: &Uint32Items) -> Result<Vec<u8>, BuildError> {
    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector_with(input.count, 1, |index, item| item.set_u32(index as u32))?;

    root.to_bytes()
}

/// A root table of a vector of `count` tables of 2 fields each: 1 as a
/// uint32, and a string
pub struct StringItems {
    pub name: String,
    pub count: usize,
    /// The string of every item: 300 bytes of ASCII
    pub value: String,
}

/// The vector of 5,000 tables of a uint32 and a string
pub fn string_items() -> StringItems {
    let count = 5_000;
    StringItems {
        name: format!("vector of {} tables of a string", thousands(count)),
        count,
        value: "e".repeat(300),
    }
}

impl Shape for StringItems {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: string_builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: string_by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: string_in_place,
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
            let value = item.get_u32(item.root_offset(0)?)?;
            expect(&format!("Item {index}'s uint32"), value, 1)?;
            let string = item.get_str(item.root_offset(1)?)?;
            expect(&format!("Item {index}'s string"), string, &self.value)?;
        }

        Ok(())
    }
}

/// The builder of an item of the vector of strings
#[inline]
fn string_item(input: &StringItems) -> Result<TableBuilder<'_>, BuildError> {
    let mut item = TableBuilder::new(2, TableLayout::DEFAULT)?;
    item.set_u32(1)?;
    item.set_str(input.value.as_str())?;

    Ok(item)
}

/// Each item from a builder of its own, which `set_vector()` takes
#[inline(never)]
fn string_builders(input: &StringItems) -> Result<Vec<u8>, BuildError> {
    let mut items = Vec::with_capacity(input.count);
    for _ in 0..input.count {
        items.push(string_item(input)?);
    }

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector(items)?;

    root.to_bytes()
}

/// Each item from a builder of its own, which `set_vector()` borrows
#[inline(never)]
fn string_by_reference(input: &StringItems) -> Result<Vec<u8>, BuildError> {
    let mut items = Vec::with_capacity(input.count);
    for _ in 0..input.count {
        items.push(string_item(input)?);
    }

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector(items.iter())?;

    root.to_bytes()
}

/// Every item recorded in place with `set_vector_with()`
#[inline(never)]
fn string_in_place(input: &StringItems) -> Result<Vec<u8>, BuildError> {
    let value = input.value.as_str();

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector_with(input.count, 2, |_, item| {
        item.set_u32(1)?;
        item.set_str(value)
    })?;

    root.to_bytes()
}

/// The setters that the shapes' tables use, which a builder and a table in
/// place both have, so that one function fills the tables of each way
pub trait Fields<'a> {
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

    /// Sets a float32 array field
    ///
    /// # Errors
    ///
    /// The setter's error.
    fn set_f32_array(&mut self, values: &'a [f32]) -> Result<(), BuildError>;
}

/// Implements [`Fields`] for `$type`, with its own setters of the same
/// names
macro_rules! fields_of {
    ($type:ident $(<$lifetime:lifetime>)?) => {
        impl<'a> Fields<'a> for $type<$($lifetime,)? 'a> {
            #[inline]
            fn set_u32(&mut self, value: u32) -> Result<(), BuildError> {
                $type::set_u32(self, value)
            }

            #[inline]
            fn set_str(&mut self, string: &'a str) -> Result<(), BuildError> {
                $type::set_str(self, string)
            }

            #[inline]
            fn set_f32_array(&mut self, values: &'a [f32]) -> Result<(), BuildError> {
                $type::set_f32_array(self, values)
            }
        }
    };
}

fields_of!(TableBuilder);
fields_of!(InPlaceTable<'_>);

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
        let mut item = TableBuilder::new(input.item.fields(), TableLayout::DEFAULT)?;
        input.item.fill(&mut item, index)?;
        items.push(item);
    }

    Ok(items)
}

/// Each item from a builder of its own, which `set_vector()` takes
#[inline(never)]
fn vector_builders<C: ItemContents>(input: &VectorShape<C>) -> Result<Vec<u8>, BuildError> {
    let items = item_builders(input)?;

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_vector(items)?;

    root.to_bytes()
}

/// Each item from a builder of its own, which `set_vector()` borrows
#[inline(never)]
fn vector_by_reference<C: ItemContents>(input: &VectorShape<C>) -> Result<Vec<u8>, BuildError> {
    let items = item_builders(input)?;

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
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
