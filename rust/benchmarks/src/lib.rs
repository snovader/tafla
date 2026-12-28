//! Compares tafla's runtime with other Rust crates that encode small tables
//! and numeric columns, on the workloads of the TypeScript comparison, as
//! README.md describes. `benches/comparison.rs` times them, and then the
//! nested writes, tafla's ways of nesting tables, which `codecs` holds with
//! tafla's codec. `narrow_items` holds the vector of nested tables with narrow
//! offsets, and `series` the vectors of series, without padding and
//! aligned, which only tafla-gen's code writes. `benches/strings.rs` times how the crates write and read
//! strings, and the `report` and `encoding` binaries print the results and
//! the encoded sizes.
//! `benches/lists.rs` times how tafla-gen's code writes and reads lists of
//! strings, which `lists` holds, and `benches/packed_items.rs` how it writes
//! small vector items as packed words and field by field, which
//! `packed_items` holds. `results` finds where Criterion keeps each suite's
//! results.

pub mod check;
pub mod codec;
pub mod codecs;
pub mod item_access;
pub mod lists;
pub mod narrow_items;
pub mod packed_items;
pub mod results;
pub mod series;
pub mod sized_items;
pub mod string_workloads;
pub mod workloads;
