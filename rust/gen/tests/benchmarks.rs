//! The code generated from each schema of the benchmarks, for each suite
//! that `BENCHMARK_SCHEMAS` in `tests/common/mod.rs` lists, matches the files
//! checked in under the suite: the code of the shared schemas in
//! `benchmarks/schemas/`, of the workloads that every comparison suite runs,
//! the strings suites' table and the lists suites' lists, and of the
//! TypeScript suite of optional fields and the TypeScript tests of runs of
//! strings and of names that hide built-ins, and of the Rust suite of packed
//! items, whose twin without packing is checked in beside it.
//! `TAFLA_GEN_UPDATE=1` rewrites the files.

mod common;

use std::fs;
use std::path::Path;

use common::{
    BENCHMARK_SCHEMAS, PACKED_ITEMS, REPOSITORY, UNPACKED_ITEMS, assert_no_differences,
    compare_tree,
};
use tafla_gen::{Options, Target, compile, compile_unpacked_rust};

#[test]
fn generated_code_matches_the_suites_files() {
    let mut differences = Vec::new();

    for schema in &BENCHMARK_SCHEMAS {
        let source = schema.source();

        for suite in schema.suites {
            let target = Target::from_name(suite.target).unwrap();
            let golden = suite.golden();
            let files = compile(schema.schema, &source, target, &golden.options)
                .unwrap_or_else(|_| panic!("{} has errors for {}", schema.schema, suite.target));

            differences.extend(compare_tree(&golden.directory, &golden.relative(files)));
        }
    }

    assert_no_differences(&differences);
}

/// The Rust suite of packed items times the code of its schema twice, as
/// tafla-gen generates it and without packing, in one binary
#[test]
fn the_unpacked_twin_of_the_packed_items_matches_the_suites_files() {
    let source = fs::read_to_string(Path::new(REPOSITORY).join(PACKED_ITEMS)).unwrap();
    let files = compile_unpacked_rust(PACKED_ITEMS, &source, &Options::default()).unwrap();

    let directory = Path::new(REPOSITORY).join(UNPACKED_ITEMS);
    assert_no_differences(&compare_tree(&directory, &files));
}
