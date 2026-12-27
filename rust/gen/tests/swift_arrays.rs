//! Swift's writer of a nested table that ends in arrays of numbers, which it
//! reserves in one call where the schema fixes the padding before each array,
//! as Go's and C#'s do. The Swift tests run the message of
//! `swift/Tests/array_tails.tafla` through the same properties as the example
//! schemas.

mod common;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_tables_that_end_in_arrays_match_the_swift_tests_module() {
    let path = "swift/Tests/array_tails.tafla";
    let source = include_str!("../../../swift/Tests/array_tails.tafla");
    let files = compile(path, source, Target::Swift, &Options::default()).unwrap();
    let directory = Path::new(REPOSITORY).join("swift/Tests/array_tails");

    assert_no_differences(&compare_tree(&directory, &files));
}
