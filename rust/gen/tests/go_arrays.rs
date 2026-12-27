//! Go's writer of a nested table that ends in arrays of numbers, which it
//! reserves in one call where the schema fixes the padding before each array.
//! The Go tests run the message of `go/tests/array_tails.tafla` through the
//! same properties as the example schemas.

mod common;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_tables_that_end_in_arrays_match_the_go_tests_fixture() {
    let path = "go/tests/array_tails.tafla";
    let source = include_str!("../../../go/tests/array_tails.tafla");
    let files = compile(path, source, Target::Go, &Options::default()).unwrap();
    let directory = Path::new(REPOSITORY).join("go/tests/arraytails");

    assert_no_differences(&compare_tree(&directory, &files));
}

/// Tables of narrow offsets, which keep the writer's calls: the Go tests run
/// the message of `go/tests/narrow_tails.tafla` through the same properties.
#[test]
fn the_narrow_tables_that_end_in_arrays_match_the_go_tests_fixture() {
    let path = "go/tests/narrow_tails.tafla";
    let source = include_str!("../../../go/tests/narrow_tails.tafla");
    let files = compile(path, source, Target::Go, &Options::default()).unwrap();
    let directory = Path::new(REPOSITORY).join("go/tests/narrowtails");

    assert_no_differences(&compare_tree(&directory, &files));
}
