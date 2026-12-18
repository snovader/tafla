//! The ways of nesting tables that the nested writes compare, as README.md
//! describes: tafla's writer in place, which the codec's `serialize()` is,
//! and the same tables from builders of their own, moved into their parents
//! or borrowed by them.
//!
//! Each way writes the same bytes of the document and of the vector of
//! nested tables, and reads them back with [`Tafla`]'s reader. A call
//! builds every table it writes, so a timed call times the builders, the
//! collection that attaches the items, and the write.

use tafla::{BuildError, NestedTable, TableBuilder, TableLayout};

use super::{DOCUMENT_LAYOUT, Tafla};
use crate::codec::{Codec, Error, Workload};
use crate::workloads::{Document, DocumentShape, Item, List, ListShape};

/// Every nested table in place, in its parent's builder: the codec's own
/// writer, to whose time the others' are compared
#[derive(Clone, Copy, Debug)]
pub struct InPlace;

/// Every nested table from a builder of its own, moved into its parent: the
/// columns into the document, each pair into its item, and the items, in a
/// `Vec`, into the vector
#[derive(Clone, Copy, Debug)]
pub struct SeparateBuilders;

/// Every nested table from a builder of its own, borrowed by its parent: the
/// columns by the document, each pair by its item, and the items by the
/// vector, through `iter()`
///
/// The pairs and the items are kept in `Vec`s until the root is written.
#[derive(Clone, Copy, Debug)]
pub struct BorrowedBuilders;

impl Codec for InPlace {
    const NAME: &'static str = "in place";
}

impl Codec for SeparateBuilders {
    const NAME: &'static str = "separate builders";
}

impl Codec for BorrowedBuilders {
    const NAME: &'static str = "borrowed builders";
}

impl Workload<DocumentShape> for InPlace {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &Document<'_>) -> Result<Vec<u8>, Error> {
        <Tafla as Workload<DocumentShape>>::serialize(Tafla, input)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Document<'_>, Error> {
        <Tafla as Workload<DocumentShape>>::deserialize(Tafla, bytes)
    }
}

impl Workload<ListShape> for InPlace {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &List) -> Result<Vec<u8>, Error> {
        <Tafla as Workload<ListShape>>::serialize(Tafla, input)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
        <Tafla as Workload<ListShape>>::deserialize(Tafla, bytes)
    }
}

impl Workload<DocumentShape> for SeparateBuilders {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &Document<'_>) -> Result<Vec<u8>, Error> {
        let mut document = document(input)?;
        document.set_table(columns(input)?)?;

        Ok(document.into_bytes()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Document<'_>, Error> {
        <Tafla as Workload<DocumentShape>>::deserialize(Tafla, bytes)
    }
}

impl Workload<ListShape> for SeparateBuilders {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &List) -> Result<Vec<u8>, Error> {
        let mut items = Vec::with_capacity(input.items.len());
        for item in &input.items {
            items.push(item_table(item, pair(item)?)?);
        }

        let mut list = TableBuilder::new(1, TableLayout::DEFAULT)?;
        list.set_vector(items)?;

        Ok(list.into_bytes()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
        <Tafla as Workload<ListShape>>::deserialize(Tafla, bytes)
    }
}

impl Workload<DocumentShape> for BorrowedBuilders {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &Document<'_>) -> Result<Vec<u8>, Error> {
        let columns = columns(input)?;

        let mut document = document(input)?;
        document.set_table(&columns)?;

        Ok(document.into_bytes()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Document<'_>, Error> {
        <Tafla as Workload<DocumentShape>>::deserialize(Tafla, bytes)
    }
}

impl Workload<ListShape> for BorrowedBuilders {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &List) -> Result<Vec<u8>, Error> {
        // The items borrow the pairs, so every pair is built first
        let mut pairs = Vec::with_capacity(input.items.len());
        for item in &input.items {
            pairs.push(pair(item)?);
        }

        let mut items = Vec::with_capacity(input.items.len());
        for (item, pair) in input.items.iter().zip(&pairs) {
            items.push(item_table(item, pair)?);
        }

        let mut list = TableBuilder::new(1, TableLayout::DEFAULT)?;
        list.set_vector(items.iter())?;

        Ok(list.into_bytes()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
        <Tafla as Workload<ListShape>>::deserialize(Tafla, bytes)
    }
}

/// The document's root, with every field but its columns set
fn document<'a>(input: &'a Document<'_>) -> Result<TableBuilder<'a>, BuildError> {
    let mut document = TableBuilder::new(4, DOCUMENT_LAYOUT)?;
    document.set_f64(input.x)?;
    document.set_f64(input.y)?;
    document.set_str(input.name.as_ref())?;

    Ok(document)
}

/// The document's columns, which borrow the input's
fn columns<'a>(input: &'a Document<'_>) -> Result<TableBuilder<'a>, BuildError> {
    let mut columns = TableBuilder::new(4, TableLayout::DEFAULT)?;
    columns.set_i64(input.base)?;
    columns.set_u32_array(input.keys.as_ref())?;
    columns.set_f32_array(input.a.as_ref())?;
    columns.set_f32_array(input.b.as_ref())?;

    Ok(columns)
}

fn pair(item: &Item) -> Result<TableBuilder<'static>, BuildError> {
    let mut pair = TableBuilder::new(2, TableLayout::DEFAULT)?;
    pair.set_f32(item.first)?;
    pair.set_f32(item.second)?;

    Ok(pair)
}

/// An item, with its pair moved in or borrowed
fn item_table<'a>(
    item: &Item,
    pair: impl Into<NestedTable<'a>>,
) -> Result<TableBuilder<'a>, BuildError> {
    let mut table = TableBuilder::new(2, TableLayout::DEFAULT)?;
    table.set_f32(item.value)?;
    table.set_table(pair)?;

    Ok(table)
}
