//! The code generated from each schema of the benchmarks, for each suite
//! that `BENCHMARK_SCHEMAS` in `tests/common/mod.rs` lists, matches the files
//! checked in under the suite: the code of the shared schemas in
//! `benchmarks/schemas/`, of the workloads that every comparison suite runs,
//! the strings suites' table and the lists suites' lists, and of the
//! TypeScript suite of optional fields and the TypeScript tests of runs of
//! strings, of messages read straight from their bytes and of names that
//! hide built-ins. `TAFLA_GEN_UPDATE=1` rewrites the files.

mod common;

use common::{BENCHMARK_SCHEMAS, assert_no_differences, compare_tree};
use tafla_gen::{Target, compile};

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
