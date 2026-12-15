//! Tables nested in one another, which the builders suite times.
//!
//! Its shapes are chains of tables, trees of them, vectors of many small
//! tables, and tables nested deep around a padded one, and then the tables
//! of arrays, strings and scalars, and the vectors, that later changes to
//! the builder must hold. Every language's suite writes the same shapes
//! with the same values, and README.md describes them.
//!
//! Each shape is written in each of the ways that the builder offers to nest
//! a table: from a builder of its own, moved into its parent with
//! `set_table()` or `set_vector()`, or borrowed by it, and in place, with
//! `set_table_with()` and `set_vector_with()`, without a builder of its own.
//! Every way of a shape writes the same bytes, which [`check()`] checks
//! before timing, with the structure that it reads back.

mod chain;
mod nesting;
mod tables;
mod tree;
mod vectors;

pub use self::chain::{Chain, chains};
pub use self::nesting::{Nesting, nestings};
pub use self::tables::{
    Fields, Float64Arrays, Int16Arrays, ItemContents, LargeItem, NestedShape, PaddedDocument,
    RejectedVector, SmallItem, StringFields, TableContents, Uint8Arrays, Uint32Fields, VectorShape,
    float64_arrays, int16_arrays, large_items, padded_document, rejected_vector,
    short_string_fields, small_items, string_fields, uint8_arrays, uint32_fields,
};
pub use self::tree::{Tree, trees};
pub use self::vectors::{StringItems, Uint32Items, string_items, uint32_items};

use tafla::{BuildError, TableLayout, TableReader};

use crate::codec::Error;

/// A shape of nested tables, and the ways of writing it
pub trait Shape: Sized + 'static {
    /// The ways of writing the shape, in the order that results list them:
    /// from builders first, to whose time the others' are compared
    const VARIANTS: &'static [Variant<Self>];

    /// The shape's name, which names its group of benchmarks
    fn name(&self) -> &str;

    /// Whether the shape takes long enough to write that only a long run
    /// times it
    fn is_long(&self) -> bool;

    /// Reads the table that the shape's ways write, and checks its
    /// structure and values
    ///
    /// # Errors
    ///
    /// A decode error, or an error that names what differs.
    fn read(&self, bytes: &[u8]) -> Result<(), Error>;
}

/// A way of writing a shape, and its name, which names its benchmark
pub struct Variant<S> {
    pub name: &'static str,
    /// Writes the shape's root table, and returns its bytes
    pub write: fn(&S) -> Result<Vec<u8>, BuildError>,
}

/// Nested tables from builders of their own, each moved into its parent
pub const BUILDERS: &str = "builders";

/// Nested tables from builders of their own, each borrowed by its parent
pub const BY_REFERENCE: &str = "builders, by reference";

/// Nested tables recorded in place, in their parent's builder
pub const IN_PLACE: &str = "in place";

/// Checks that every way of writing `shape` writes the same bytes, and that
/// they read back as the shape
///
/// # Errors
///
/// A builder's error, an error that names the way that wrote other bytes,
/// or the error of reading them back.
pub fn check<S: Shape>(shape: &S) -> Result<(), Error> {
    let mut variants = S::VARIANTS.iter();
    let first = variants.next().ok_or("A shape has a way of writing it")?;
    let bytes = (first.write)(shape)?;

    for variant in variants {
        if (variant.write)(shape)? != bytes {
            return Err(format!(
                "{}: {} wrote other bytes than {}",
                shape.name(),
                variant.name,
                first.name
            )
            .into());
        }
    }

    shape.read(&bytes)
}

/// Reads the table at `position` of `reader`'s bytes, a table nested in
/// place, which has no header and the root's offset type, as a table of its
/// own
fn nested_table<'a>(reader: &TableReader<'a>, position: usize) -> Result<TableReader<'a>, Error> {
    let bytes = reader.bytes();
    let table = bytes.get(position..).ok_or_else(|| {
        format!(
            "A nested table at {position} starts past the end, {}",
            bytes.len()
        )
    })?;

    Ok(TableReader::new(table, TableLayout::DEFAULT))
}

/// Checks that `table`, read in the default layout, holds `fields` fields,
/// from where its first field starts: right after the fields' offsets, for
/// a first field that needs no padding, so that a table of another number
/// of fields fails
fn expect_fields(table: &TableReader<'_>, fields: usize) -> Result<(), Error> {
    let first = table.root_offset(0)?;
    let offsets = fields * TableLayout::DEFAULT.offset_size();

    expect("The position of a table's first field", first, offsets)
}

/// Checks that a value that the shape's table holds is the one expected
fn expect<T>(what: &str, value: T, expected: T) -> Result<(), Error>
where
    T: Copy + PartialEq + std::fmt::Debug,
{
    if value == expected {
        Ok(())
    } else {
        Err(format!("{what} is {value:?} rather than {expected:?}").into())
    }
}
