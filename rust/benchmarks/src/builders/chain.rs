//! Chains of tables, each nesting the one before it

use tafla::{BuildError, InPlaceTable, TableBuilder, TableLayout, TableReader};

use super::{
    BUILDERS, BY_REFERENCE, IN_PLACE, Shape, Variant, expect, expect_fields, nested_table,
};
use crate::codec::Error;
use crate::workloads::thousands;

/// The chains' lengths
const DEPTHS: [usize; 3] = [10, 200, 400];

/// A chain of `depth` tables of 2 fields, a string and the table before
/// it, around an innermost table of the string alone: `depth + 1` tables,
/// of which the last written is the root
pub struct Chain {
    pub name: String,
    pub depth: usize,
    /// The string of every table: 100 bytes of ASCII
    pub value: String,
}

/// The chains of 10, 200 and 400 tables around the innermost
pub fn chains() -> Vec<Chain> {
    DEPTHS
        .iter()
        .map(|&depth| Chain {
            name: format!("chain of {}", thousands(depth)),
            depth,
            value: "c".repeat(100),
        })
        .collect()
}

impl Shape for Chain {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: builders,
        },
        Variant {
            name: BY_REFERENCE,
            write: by_reference,
        },
        Variant {
            name: IN_PLACE,
            write: in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        false
    }

    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        let mut table = TableReader::new(bytes, TableLayout::DEFAULT);
        for level in (1..=self.depth).rev() {
            expect_fields(&table, 2)?;
            let value = table.get_str(table.root_offset(0)?)?;
            expect(&format!("The string of level {level}"), value, &self.value)?;
            table = nested_table(&table, table.root_offset(1)?)?;
        }

        // Of the string alone, so that a longer chain fails
        expect_fields(&table, 1)?;
        let value = table.get_str(table.root_offset(0)?)?;
        expect("The innermost table's string", value, &self.value)
    }
}

/// Each table from a builder of its own, which the next table's builder
/// takes with `set_table()`
#[inline(never)]
fn builders(input: &Chain) -> Result<Vec<u8>, BuildError> {
    let value = input.value.as_str();

    let mut inner = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
    inner.set_str(value)?;
    for _ in 1..input.depth {
        let mut outer = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
        outer.set_str(value)?;
        outer.set_table(inner)?;
        inner = outer;
    }

    let mut root = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
    root.set_str(value)?;
    root.set_table(inner)?;

    root.to_bytes()
}

/// Each table from a builder of its own, which the next table's builder
/// borrows with `set_table(&inner)`, in a call of its own, so that every
/// builder lives until the root is written
#[inline(never)]
fn by_reference(input: &Chain) -> Result<Vec<u8>, BuildError> {
    let value = input.value.as_str();

    let mut inner = TableBuilder::with_room(1, 1, TableLayout::DEFAULT)?;
    inner.set_str(value)?;

    by_reference_level(input.depth - 1, &inner, value)
}

/// Nests `inner` in a builder of `value`, and that in `remaining` more,
/// the last of which is the root
fn by_reference_level<'a>(
    remaining: usize,
    inner: &TableBuilder<'a>,
    value: &'a str,
) -> Result<Vec<u8>, BuildError> {
    let mut outer = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
    outer.set_str(value)?;
    outer.set_table(inner)?;

    if remaining == 0 {
        return outer.to_bytes();
    }
    by_reference_level(remaining - 1, &outer, value)
}

/// Every table recorded in place in the root's builder, each in its
/// parent's `set_table_with()`
#[inline(never)]
fn in_place(input: &Chain) -> Result<Vec<u8>, BuildError> {
    let value = input.value.as_str();
    let below = input.depth - 1;

    let mut root = TableBuilder::new(2, TableLayout::DEFAULT)?;
    root.set_str(value)?;
    root.set_table_with(link_fields(below), |table| {
        link_in_place(table, below, value)
    })?;

    root.to_bytes()
}

/// Sets the fields of the table `levels` above the innermost: its string,
/// and unless it's the innermost, the table below it
fn link_in_place<'a>(
    table: &mut InPlaceTable<'_, 'a>,
    levels: usize,
    value: &'a str,
) -> Result<(), BuildError> {
    table.set_str(value)?;
    if levels == 0 {
        return Ok(());
    }

    let below = levels - 1;
    table.set_table_with(link_fields(below), |inner| {
        link_in_place(inner, below, value)
    })
}

/// The fields of the table `levels` above the innermost
const fn link_fields(levels: usize) -> usize {
    if levels == 0 { 1 } else { 2 }
}
