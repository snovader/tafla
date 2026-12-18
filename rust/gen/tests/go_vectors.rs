//! The Go tests compile and run a vector whose items are exactly 32 bytes
//! and one whose items are one byte larger. Keep the two loops in the
//! golden output, including the case of an optional vector.

mod common;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_go_tests_vectors_match_the_generated_code() {
    let path = "go/tests/vectors.tafla";
    let root = Path::new(REPOSITORY);
    let source = std::fs::read_to_string(root.join(path)).unwrap();
    let files = compile(path, &source, Target::Go, &Options::default()).unwrap();

    assert_no_differences(&compare_tree(&root.join("go/tests/vectors"), &files));
}
