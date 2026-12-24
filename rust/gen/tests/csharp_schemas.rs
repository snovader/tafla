//! The C# tests compile and run one file per schema in `csharp/tests/`.
//! `names.tafla` covers names that would clash and `cursor.tafla` covers
//! vectors of strings. `struct_arrays.tafla` covers array element layouts.
//! `array_positions.tafla` covers independent arrays in vector items.
//! `tests/fixed_vectors.rs` checks the C# of the
//! schema of fixed-size items that Go and Rust share.
//! `TAFLA_GEN_UPDATE=1` rewrites each file beside its schema.

mod common;

use std::fs;
use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

/// Each schema's name, and the package of its namespace
const SCHEMAS: [(&str, &str); 4] = [
    ("names", "Names.event.global"),
    ("cursor", "Cursor"),
    ("struct_arrays", "StructArrays"),
    ("array_positions", "ArrayPositions"),
];

#[test]
fn generated_code_of_the_csharp_tests_schemas_matches_their_files() {
    let tests = Path::new(REPOSITORY).join("csharp/tests");

    for (name, package) in SCHEMAS {
        let file_name = format!("csharp/tests/{name}.tafla");
        let source = fs::read_to_string(tests.join(format!("{name}.tafla"))).unwrap();
        let options = Options {
            runtime: None,
            package: Some(package.parse().unwrap()),
        };
        let files = compile(&file_name, &source, Target::CSharp, &options)
            .unwrap_or_else(|_| panic!("{file_name} has errors"));

        assert_no_differences(&compare_tree(&tests.join(name), &files));
    }
}

/// Only an array element that has the same representation on the wire and
/// in little-endian memory needs a fixed CLR layout. The nested struct in
/// this schema isn't itself held in an array.
#[test]
fn explicit_layout_is_limited_to_compatible_array_elements() {
    for (fields, array, explicit) in [
        ("v: uint8;", true, true),
        ("x: int16; y: uint16; z: int16;", true, true),
        ("x: float32; y: int32;", true, true),
        ("x: float64; y: int64;", true, true),
        ("v: bool;", true, false),
        ("v: float16;", true, false),
        ("v: Code;", true, false),
        ("x: uint8; y: int32;", true, false),
        ("v: Child;", true, false),
        ("v: uint32;", false, false),
    ] {
        let field = if array { "[Entry]" } else { "Entry" };
        let source = format!(
            "enum Code: uint16 {{ first = 0; }}
             struct Child {{ value: uint32; }}
             struct Entry {{ {fields} }}
             message Root {{ data: {field}; }}"
        );
        let files = compile(
            "entries.tafla",
            &source,
            Target::CSharp,
            &Options::default(),
        )
        .unwrap();
        let code = &files[0].contents;
        assert_eq!(code.contains("LayoutKind.Explicit"), explicit, "{source}");
    }
}

/// A nested table can include padding of a known length, even when it
/// depends on the sizes of previous elements. An optional field or a
/// stricter alignment after a smaller element needs the ordinary writer.
#[test]
fn nested_array_positions_require_constant_padding() {
    for (fields, positioned) in [
        ("v: [uint8];", true),
        ("x: uint8; a: [float64]; b: [int64]; c: [float16];", true),
        ("a: [uint32]; b: [float32];", true),
        ("a: [uint8]; b: [uint16];", false),
        ("a: [uint32]; b: [uint64];", false),
        ("a: uint8?; v: [int32];", false),
        ("v: [uint32]?;", false),
        ("v: [bool];", false),
        ("v: [uint8]; name: string;", false),
    ] {
        let source = format!("table Data {{ {fields} }} message Root {{ data: Data; }}");
        let files = compile("arrays.tafla", &source, Target::CSharp, &Options::default()).unwrap();
        assert_eq!(
            files[0].contents.contains("TableWriter.WriteArray("),
            positioned,
            "{source}"
        );
    }
}
