//! Python's writer of a nested table that ends in arrays of numbers, which it
//! writes in one call. The Python tests run the message of
//! `python/core/tests/array_tables.tafla` through the same properties as the
//! example schemas.

mod common;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_tables_that_end_in_arrays_match_the_python_tests_fixture() {
    let path = "python/core/tests/array_tables.tafla";
    let source = include_str!("../../../python/core/tests/array_tables.tafla");
    let files = compile(path, source, Target::Python, &Options::default()).unwrap();
    let directory = Path::new(REPOSITORY).join("python/core/tests/array_tables");

    assert_no_differences(&compare_tree(&directory, &files));
}
