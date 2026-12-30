//! Python's writer of a nested table that ends in arrays of numbers, or is of
//! fixed fields and a string alone, which it writes in one call: the one that
//! takes the table's offset type when the table has another than a parent's.
//! The Python tests run the messages of `python/core/tests/array_tables.tafla`
//! through the same properties as the example schemas.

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
/// one of the two that hold it. `Label` is of fixed fields and a string, and
/// `Mixed` has a vector after its fixed fields.
const OFFSET_TYPES: &str = "\
message Outline {
    plain: Plain;
    narrow: Narrow;
    shared: Shared;
    label: Label;
    mixed: Mixed;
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

table Label (offset_type: uint16) {
    id: uint32;
    text: string;
}

table Mixed (offset_type: uint8) {
    low: uint16;
    high: uint16;
    names: [string];
}
";

/// The generated Python of [`OFFSET_TYPES`]
fn offset_types() -> String {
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

    file.contents.clone()
}

/// The class `name` in generated Python, up to its `write()`
fn class_of<'a>(code: &'a str, name: &str) -> &'a str {
    let class = format!("\nclass {name}:\n");
    let start = code.find(&class).unwrap_or_else(|| panic!("no {name}"));
    let body = &code[start + class.len()..];

    &body[..body.find("    def write(").expect("a write()")]
}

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
fn a_table_of_its_parents_offset_type_is_written_as_it_was() {
    let code = offset_types();

    for name in ["Plain", "Medium"] {
        let write = write_of(&code, name);
        assert!(write.contains("writer.write_array_table("), "{write}");
        assert!(!write.contains("offset_type"), "{write}");
        assert!(!class_of(&code, name).contains("layout="), "{name}");
    }
}

#[test]
fn a_table_of_another_offset_type_than_a_parents_is_written_in_the_call_that_takes_it() {
    let code = offset_types();

    for (name, offset_type, method) in [
        ("Narrow", "uint8", "write_array_table_with_offset_type"),
        ("Wide", "uint32", "write_array_table_with_offset_type"),
        ("Shared", "uint32", "write_array_table_with_offset_type"),
        ("Label", "uint16", "write_table_with_offset_type"),
    ] {
        let write = write_of(&code, name);
        assert!(write.contains(&format!("writer.{method}(")), "{write}");
        assert!(!write.contains("start_table"), "{write}");
        assert!(!write.contains("end_table"), "{write}");

        // The call takes the offset type from the layout of the fields
        let class = class_of(&code, name);
        let layout = if offset_type == "uint32" {
            "_LAYOUT: Final = TableLayout.DEFAULT".to_owned()
        } else {
            format!("_LAYOUT: Final = TableLayout(offset_type=\"{offset_type}\")")
        };
        assert!(class.contains(&layout), "{class}");
        assert!(class.contains("layout=_LAYOUT)"), "{class}");
    }
}

#[test]
fn a_table_with_fields_after_its_fixed_ones_is_started_and_ended_with_its_offset_type() {
    let code = offset_types();
    let write = write_of(&code, "Mixed");

    assert!(
        write.contains("parent = writer.start_table_with_offset_type(3, \"uint8\")"),
        "{write}"
    );
    assert!(write.contains("writer.set_fields("), "{write}");
    assert!(
        write.contains("writer.end_table_with_offset_type(parent)"),
        "{write}"
    );
}
