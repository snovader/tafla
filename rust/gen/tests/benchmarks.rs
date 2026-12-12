//! The code generated from each comparison suite's schema of its workloads
//! matches the files checked in under the suite, as `BENCHMARK_SCHEMAS` in
//! `tests/common/mod.rs` lists them, and the suites' schemas are the same.
//! So do the code generated from each strings suite's schema and the
//! schemas, which `STRINGS_SCHEMAS` lists, from each lists suite's, which
//! `LISTS_SCHEMAS` lists, the code generated from the TypeScript suite of
//! optional fields, which `PRESENCE_SCHEMAS` lists, and the code generated
//! from the schema of the TypeScript tests of runs of strings, which
//! `STRING_RUNS_SCHEMAS` lists. `TAFLA_GEN_UPDATE=1` rewrites the files.

mod common;

use common::{
    BENCHMARK_SCHEMAS, BenchmarkSchema, LISTS_SCHEMAS, PRESENCE_SCHEMAS, STRING_RUNS_SCHEMAS,
    STRINGS_SCHEMAS, assert_no_differences, compare_tree,
};
use tafla_gen::{Target, compile};

#[test]
fn generated_code_matches_the_suites_files() {
    let mut differences = Vec::new();

    let suites = BENCHMARK_SCHEMAS
        .iter()
        .chain(&STRINGS_SCHEMAS)
        .chain(LISTS_SCHEMAS)
        .chain(&PRESENCE_SCHEMAS)
        .chain(&STRING_RUNS_SCHEMAS);
    for suite in suites {
        let Some(target) = Target::from_name(suite.target) else {
            continue; // A build without the target's feature
        };
        let golden = suite.golden();
        let files = compile(suite.schema, &suite.source(), target, &golden.options)
            .unwrap_or_else(|_| panic!("{} has errors", suite.schema));

        differences.extend(compare_tree(&golden.directory, &golden.relative(files)));
    }

    assert_no_differences(&differences);
}

#[test]
fn every_suite_has_the_same_schema() {
    assert_same_schemas(&BENCHMARK_SCHEMAS);
}

#[test]
fn every_strings_suite_has_the_same_schema() {
    assert_same_schemas(&STRINGS_SCHEMAS);
}

#[test]
fn every_lists_suite_has_the_same_schema() {
    assert_same_schemas(LISTS_SCHEMAS);
}

fn assert_same_schemas(suites: &[BenchmarkSchema]) {
    let [first, others @ ..] = suites else {
        return;
    };
    let source = first.source();

    for suite in others {
        assert!(
            suite.source() == source,
            "{} differs from {}",
            suite.schema,
            first.schema
        );
    }
}
