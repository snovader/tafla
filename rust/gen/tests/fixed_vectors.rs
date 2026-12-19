//! The generated Rust of a vector at the 128-byte limit and one beyond it.
//! Exercise both with conversions from the same caller-owned rows.

mod common;

// The test reads the items by index, leaving the other accessors unused.
#[allow(dead_code)]
#[path = "fixed_vectors/fixed_vectors.rs"]
mod generated;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use generated::{Batch, BatchFields, Block, LargeFields, SmallFields, Tagged};
use proptest::{collection::vec, prelude::*};
use tafla::{TableBuilder, TableLayout};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_compiled_vector_writers_match_the_generated_code() {
    let path = "rust/gen/tests/fixed_vectors.tafla";
    let source = include_str!("fixed_vectors.tafla");
    let files = compile(path, source, Target::Rust, &Options::default()).unwrap();

    let directory = Path::new(REPOSITORY).join("rust/gen/tests/fixed_vectors");
    assert_no_differences(&compare_tree(&directory, &files));
}

type Row = [u8; 125];

impl From<&Row> for SmallFields {
    fn from(row: &Row) -> Self {
        Self {
            value: Block::read(row).unwrap(),
        }
    }
}

impl From<&Row> for LargeFields {
    fn from(row: &Row) -> Self {
        Self {
            value: Tagged::read(row).unwrap(),
        }
    }
}

proptest! {
    #[test]
    fn both_vectors_write_the_same_bytes_as_the_builder(
        rows in vec(any::<Row>(), 0..=4),
        present in any::<bool>(),
    ) {
        let fields = BatchFields {
            small: present.then_some(rows.as_slice()),
            large: &rows,
        };
        let bytes = fields.serialize()?;

        let mut builder = TableBuilder::new(2, TableLayout::DEFAULT)?;
        if present {
            builder.set_vector_with(rows.len(), 1, |i, item| item.set_struct(&rows[i][..124]))?;
        } else {
            builder.set_absent()?;
        }
        builder.set_vector_with(rows.len(), 1, |i, item| item.set_struct(&rows[i][..]))?;
        prop_assert_eq!(&bytes, &builder.to_bytes()?);

        let batch = Batch::new(&bytes);
        let small = batch.small()?;
        prop_assert_eq!(small.is_some(), present);
        if let Some(items) = small {
            prop_assert_eq!(items.len(), rows.len());
            for (i, row) in rows.iter().enumerate() {
                prop_assert_eq!(items.get(i).unwrap()?.value()?, Block::read(row)?);
            }
        }
        let large = batch.large()?;
        prop_assert_eq!(large.len(), rows.len());
        for (i, row) in rows.iter().enumerate() {
            prop_assert_eq!(large.get(i).unwrap()?.value()?, Tagged::read(row)?);
        }
    }
}
