#![doc = include_str!("../README.md")]

mod array_view;
mod element;
mod errors;
mod f16;
mod layout;
mod string_vector;
mod table_builder;
mod table_length;
mod table_reader;
mod table_writer;
mod vector;

cfg_select! {
    any(
        all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ),
        target_arch = "x86_64",
    ) => {
        mod utf8;
    }
    _ => {
        use core::str as utf8;
    }
}

pub use array_view::{ArrayView, Iter};
pub use element::Element;
pub use errors::{BuildError, DecodeError};
pub use f16::F16;
pub use layout::{Alignment, OffsetType, TableLayout};
pub use string_vector::{StringVector, Strings};
pub use table_builder::{InPlaceTable, NestedTable, TableBuilder};
pub use table_reader::TableReader;
pub use table_writer::{SizerParent, TableSizer, TableWriter, VectorPosition, WriterParent};
pub use vector::{Items, ItemsInPlace, Vector};
