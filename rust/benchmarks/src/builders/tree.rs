//! Trees of tables, each node a vector of the nodes below it

use tafla::{BuildError, InPlaceTable, TableBuilder, TableLayout, TableReader};

use super::{BUILDERS, IN_PLACE, Shape, Variant, expect};
use crate::codec::Error;

/// A tree of nodes `depth` levels above its leaves.
///
/// A node of level `d > 0`
/// has 2 fields: `d` as a uint32, and a vector of `fanout` nodes of level
/// `d - 1`. A leaf has 3: 1 as a uint32, 2.0 as a float64, and a string.
/// The root is the node of level `depth`, above `fanout^depth` leaves.
pub struct Tree {
    pub name: String,
    pub depth: usize,
    pub fanout: usize,
    /// The string of every leaf: 20 bytes of ASCII
    pub value: String,
}

/// The deep tree, of depth 12 and fanout 2, and the wide tree, of depth 4
/// and fanout 10: 4,096 and 10,000 leaves
pub fn trees() -> Vec<Tree> {
    [("deep", 12, 2), ("wide", 4, 10)]
        .into_iter()
        .map(|(kind, depth, fanout)| Tree {
            name: format!("{kind} tree (depth {depth}, fanout {fanout})"),
            depth,
            fanout,
            value: "d".repeat(20),
        })
        .collect()
}

impl Shape for Tree {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: builders,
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
        let reader = TableReader::new(bytes, TableLayout::DEFAULT);
        let leaves = self.read_node(&reader, self.depth)?;

        let expected = (0..self.depth).fold(1, |leaves, _| leaves * self.fanout);
        expect("The tree's leaves", leaves, expected)
    }
}

impl Tree {
    /// Checks the node of level `level` that `node` reads, and returns the
    /// leaves below it
    fn read_node(&self, node: &TableReader<'_>, level: usize) -> Result<usize, Error> {
        if level == 0 {
            expect("A leaf's uint32", node.get_u32(node.root_offset(0)?)?, 1)?;
            let float = node.get_f64(node.root_offset(1)?)?;
            expect("A leaf's float64", float.to_bits(), 2.0_f64.to_bits())?;
            expect(
                "A leaf's string",
                node.get_str(node.root_offset(2)?)?,
                &self.value,
            )?;
            return Ok(1);
        }

        let stored = node.get_u32(node.root_offset(0)?)?;
        expect("A node's level", stored as usize, level)?;
        let items = node.get_vector(node.root_offset(1)?)?;
        expect("A node's items", items.len(), self.fanout)?;

        let mut leaves = 0;
        for item in items.iter_in_place() {
            let item = TableReader::new(item?, TableLayout::DEFAULT);
            leaves += self.read_node(&item, level - 1)?;
        }

        Ok(leaves)
    }
}

/// Each node from a builder of its own, whose parent takes the builders of
/// its items with `set_vector()`
#[inline(never)]
fn builders(input: &Tree) -> Result<Vec<u8>, BuildError> {
    node_builder(input, input.depth)?.to_bytes()
}

/// The builder of a node of level `level`, and of the nodes below it
#[allow(clippy::cast_possible_truncation)]
fn node_builder(input: &Tree, level: usize) -> Result<TableBuilder<'_>, BuildError> {
    if level == 0 {
        let mut leaf = TableBuilder::with_room(3, 3, TableLayout::DEFAULT)?;
        leaf.set_u32(1)?;
        leaf.set_f64(2.0)?;
        leaf.set_str(input.value.as_str())?;
        return Ok(leaf);
    }

    let mut items = Vec::with_capacity(input.fanout);
    for _ in 0..input.fanout {
        items.push(node_builder(input, level - 1)?);
    }

    let mut node = TableBuilder::with_room(2, 2, TableLayout::DEFAULT)?;
    node.set_u32(level as u32)?;
    node.set_vector(items)?;

    Ok(node)
}

/// Every node recorded in place in the root's builder, each vector of
/// nodes with its parent's `set_vector_with()`
#[allow(clippy::cast_possible_truncation)]
#[inline(never)]
fn in_place(input: &Tree) -> Result<Vec<u8>, BuildError> {
    let level = input.depth;

    let mut root = TableBuilder::new(2, TableLayout::DEFAULT)?;
    root.set_u32(level as u32)?;
    root.set_vector_with(input.fanout, node_fields(level - 1), |_, item| {
        node_in_place(item, level - 1, input)
    })?;

    root.to_bytes()
}

/// Sets the fields of a node of level `level`, and of the nodes below it
#[allow(clippy::cast_possible_truncation)]
fn node_in_place<'a>(
    node: &mut InPlaceTable<'_, 'a>,
    level: usize,
    input: &'a Tree,
) -> Result<(), BuildError> {
    if level == 0 {
        node.set_u32(1)?;
        node.set_f64(2.0)?;
        return node.set_str(input.value.as_str());
    }

    node.set_u32(level as u32)?;
    node.set_vector_with(input.fanout, node_fields(level - 1), |_, item| {
        node_in_place(item, level - 1, input)
    })
}

/// The fields of a node of level `level`
const fn node_fields(level: usize) -> usize {
    if level == 0 { 3 } else { 2 }
}
