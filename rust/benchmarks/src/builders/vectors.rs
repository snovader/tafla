//! Vectors of many small tables

use tafla::{BuildError, TableBuilder, TableLayout, TableReader};

use super::{BUILDERS, BY_REFERENCE, IN_PLACE, Shape, Variant, expect};
use crate::codec::Error;
use crate::workloads::thousands;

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
    let mut item = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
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

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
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

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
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
    let mut item = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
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

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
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

    let mut root = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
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
