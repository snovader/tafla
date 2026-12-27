//! Python's writer of a nested table that ends in arrays of numbers, which it
//! writes in one call, unless the table has another offset type than a
//! parent's. The Python tests run the message of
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

/// The same fields in each table, which end in an array of numbers. `Plain`
/// and `Medium` have the offset type of the only message that holds them.
/// `Narrow` and `Wide` have another than theirs, and `Shared` another than
/// one of the two that hold it.
const OFFSET_TYPES: &str = "\
message Outline {
    plain: Plain;
    narrow: Narrow;
    shared: Shared;
}

message Compact (offset_type: uint16) {
    medium: Medium;
    wide: [Wide];
    shared: [Shared];
}

table Plain {
    base: uint16;
    values: [uint16];
}

table Narrow (offset_type: uint8) {
    base: uint16;
    values: [uint16];
}

table Medium (offset_type: uint16) {
    base: uint16;
    values: [uint16];
}

table Wide {
    base: uint16;
    values: [uint16];
}

table Shared {
    base: uint16;
    values: [uint16];
}
";

/// The body of the `write()` of the class `name` in generated Python
fn write_of<'a>(code: &'a str, name: &str) -> &'a str {
    let class = format!("\nclass {name}:\n");
    let start = code.find(&class).unwrap_or_else(|| panic!("no {name}"));
    let body = &code[start + class.len()..];
    let body = &body[body.find("    def write(").expect("a write()")..];
    let end = body.find("\n\n").unwrap_or(body.len());

    &body[..end]
}

#[test]
fn a_table_of_another_offset_type_than_a_parents_is_written_field_by_field() {
    let files = compile(
        "offset_types.tafla",
        OFFSET_TYPES,
        Target::Python,
        &Options::default(),
    )
    .unwrap();
    let [file] = files.as_slice() else {
        panic!("one file");
    };

    for name in ["Plain", "Medium"] {
        let write = write_of(&file.contents, name);
        assert!(write.contains("writer.write_array_table("), "{write}");
        assert!(!write.contains("start_table"), "{write}");
    }

    for (name, offset_type) in [
        ("Narrow", "uint8"),
        ("Wide", "uint32"),
        ("Shared", "uint32"),
    ] {
        let write = write_of(&file.contents, name);
        let start = format!("writer.start_table_with_offset_type(2, \"{offset_type}\")");
        assert!(!write.contains("write_array_table"), "{write}");
        assert!(write.contains(&start), "{write}");
        assert!(
            write.contains("writer.end_table_with_offset_type(parent)"),
            "{write}"
        );
    }
}
