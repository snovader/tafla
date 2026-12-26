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

/// The bodies of the `size()` and `write()` of a nested table of `fields`
fn size_and_write(fields: &str) -> (String, String) {
    let source = format!("table Data {{ {fields} }} message Root {{ data: Data; }}");
    let files = compile("arrays.tafla", &source, Target::Go, &Options::default()).unwrap();
    let body = |method: &str| {
        let (_, after) = files[0]
            .contents
            .split_once(&format!("func (f *DataFields) {method}("))
            .unwrap();
        after.split_once("\n}\n").unwrap().0.to_owned()
    };

    (body("size"), body("write"))
}

#[test]
fn only_a_table_whose_padding_the_schema_fixes_is_reserved_whole() {
    for (fields, whole) in [
        ("v: [uint8];", true),
        ("a: [uint32]; b: [float32];", true),
        (
            "x: uint8; a: [float64]; b: [int64]; c: [float16]; d: [int8];",
            true,
        ),
        ("a: [uint8]; b: [uint16];", false),
        ("a: [uint32]; b: [uint64];", false),
        ("a: uint8?; v: [int32];", false),
        ("v: [uint32]?;", false),
        ("v: [bool];", false),
        ("v: [uint8]; name: string;", false),
        ("name: string; v: [uint8];", false),
    ] {
        let (size, write) = size_and_write(fields);
        assert_eq!(size.contains("sizer.StartTable("), !whole, "{fields}");
        assert_eq!(write.contains("writer.StartTable("), !whole, "{fields}");
        assert_eq!(
            write.matches("writer.ReserveTableBytes(").count(),
            usize::from(whole),
            "{fields}"
        );
    }
}
