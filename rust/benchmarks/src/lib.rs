//! Compares tafla's runtime with other Rust crates that encode small tables
//! and numeric columns, on the workloads of the TypeScript comparison, as
//! README.md describes. `benches/comparison.rs` times them, and then the
//! nested writes, tafla's ways of nesting tables, which `codecs` holds with
//! tafla's codec. `benches/strings.rs` times how the crates write and read
//! strings, and the `report` and `encoding` binaries print the results and
//! the encoded sizes.
//! `benches/lists.rs` times how tafla-gen's code writes and reads lists of
//! strings, which `lists` holds, and `benches/builders.rs` how
//! `TableBuilder` writes tables nested in one another, which `builders`
//! holds. `results` finds where Criterion keeps each suite's results.

pub mod builders;
pub mod check;
pub mod codec;
pub mod codecs;
pub mod item_access;
pub mod lists;
pub mod results;
pub mod sized_items;
pub mod string_workloads;
pub mod workloads;
