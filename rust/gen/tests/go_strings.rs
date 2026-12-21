//! Go's writer for a run of required strings, with and without fixed fields
//! before it. The Go tests run the mixed message through the same properties
//! as the example schemas.

mod common;

use std::fmt::Write as _;
use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_mixed_message_matches_the_go_tests_fixture() {
    let path = "go/tests/string_fields.tafla";
    let source = include_str!("../../../go/tests/string_fields.tafla");
    let files = compile(path, source, Target::Go, &Options::default()).unwrap();
    let directory = Path::new(REPOSITORY).join("go/tests/stringfields");

    assert_no_differences(&compare_tree(&directory, &files));
}

fn writer(layout: &str, fields: &str) -> String {
    let source = format!("message Row{layout} {{ {fields} }}");
    let files = compile("rows.tafla", &source, Target::Go, &Options::default()).unwrap();
    let go = &files[0].contents;
    let (_, body) = go.split_once(" AppendBinary(bytes []byte)").unwrap();
    body.split_once("\n}\n").unwrap().0.to_owned()
}

#[test]
fn only_the_trailing_strings_count_towards_the_limit() {
    for prefix in ["", "id: uint32; "] {
        for count in [1, 2, 16, 17, 31, 32, 33] {
            let mut fields = prefix.to_owned();
            for index in 0..count {
                write!(fields, "s{index}: string; ").unwrap();
            }
            let body = writer("", &fields);
            assert_eq!(body.contains("tafla.AppendTable("), count <= 32, "{fields}");
            assert_eq!(
                body.contains("range values"),
                (2..=32).contains(&count),
                "{fields}"
            );
        }
    }
}

#[test]
fn other_layouts_and_fields_keep_their_writers() {
    for fields in [
        "a: string; b: string?;",
        "a: string; b: uint16; c: string;",
        "a: [uint8]; b: string; c: string;",
    ] {
        assert!(
            writer("", fields).contains("tafla.NewTableSizer("),
            "{fields}"
        );
    }

    for layout in [" (sized)", " (offset_type: uint16)", " (version: 1)"] {
        assert!(
            writer(layout, "a: string; b: string;").contains("tafla.NewTableSizer("),
            "{layout}"
        );
        assert!(
            writer(layout, "id: uint16; a: string;").contains("tafla.AppendTable("),
            "{layout}"
        );
    }
}
