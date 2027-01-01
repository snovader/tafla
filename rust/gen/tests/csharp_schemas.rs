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

/// A table that ends in arrays is reserved whole in every offset type, under
/// parents of any. A table of `uint8` or `uint16` offsets names its offset
/// type to `WriteArray()`, and one whose parent has another offset type
/// checks its length with a sizer of its own. A table of `uint32` offsets
/// under parents of the same is written as it was.
#[test]
fn nested_array_positions_take_every_offset_type() {
    let narrow = |offsets: &str| format!("WriteArray(bytes, global::Tafla.OffsetType.{offsets}, ");
    for (table, parent, offset_type, own_sizer) in [
        ("", "", None, false),
        ("", "(offset_type: uint16)", None, true),
        (
            "(offset_type: uint16)",
            "(offset_type: uint16)",
            Some("UInt16"),
            false,
        ),
        ("(offset_type: uint16)", "", Some("UInt16"), true),
        (
            "(offset_type: uint8)",
            "(offset_type: uint8)",
            Some("UInt8"),
            false,
        ),
        (
            "(offset_type: uint8)",
            "(offset_type: uint16)",
            Some("UInt8"),
            true,
        ),
    ] {
        let source = format!(
            "table Data {table} {{ id: uint8; values: [uint16]; }}
             message Root {parent} {{ data: Data; items: [Data]; }}"
        );
        let files = compile("arrays.tafla", &source, Target::CSharp, &Options::default()).unwrap();
        let code = &files[0].contents;

        assert!(
            code.contains("writer.ReserveTableBytes((int)MaxByteLength())"),
            "{source}"
        );
        assert!(!code.contains("StartTable(2"), "{source}");
        for offsets in ["UInt8", "UInt16"] {
            assert_eq!(
                code.contains(&narrow(offsets)),
                offset_type == Some(offsets),
                "{source}"
            );
        }
        assert_eq!(
            code.contains("TableWriter.WriteArray(bytes, 4, "),
            offset_type.is_none(),
            "{source}"
        );
        assert_eq!(
            code.contains("parent.AddTableBytes(1, sizer.GetByteLength());"),
            own_sizer,
            "{source}"
        );
    }
}

/// A table whose fixed fields and counts alone are longer than its offset
/// type addresses can't be written, and its positions wouldn't fit the
/// offsets that the generated code writes as constants, so its fields are
/// added and written one by one, and the sizer rejects it.
#[test]
fn nested_arrays_past_their_offset_type_are_written_field_by_field() {
    // Twelve offsets, seven blocks of 32 bytes, two uint64s, the two last
    // fields and the count: 255 bytes with a uint8 and a uint8, and 256
    // with a uint16 and a uint8
    for (z, positioned) in [("uint8", true), ("uint16", false)] {
        let blocks = (0..7)
            .map(|index| format!("b{index}: Block;"))
            .collect::<Vec<_>>()
            .join(" ");
        let source = format!(
            "struct Block {{ a: uint64; b: uint64; c: uint64; d: uint64; }}
             table Data (offset_type: uint8) {{
                 {blocks} x: uint64; y: uint64; z: {z}; w: uint8; values: [uint8];
             }}
             message Root {{ data: Data; }}"
        );
        let files = compile("arrays.tafla", &source, Target::CSharp, &Options::default()).unwrap();
        assert_eq!(
            files[0].contents.contains("TableWriter.WriteArray("),
            positioned,
            "{source}"
        );
    }
}

/// An aligned vector is sized with `AddTable()` before each item and written
/// with the runtime's aligned calls, which take the vector's count and its
/// alignment, the largest element size of its items' arrays, so that the
/// rule that the last item has no padding after it lies in the runtime. The
/// room of `SerializeTo()` counts each item's end and the most padding that
/// it can take. A vector that isn't aligned is sized and written as it was.
#[test]
fn aligned_vectors_pass_their_count_and_alignment_to_the_runtime() {
    for (element, alignment) in [("uint16", 2), ("float32", 4), ("float64", 8)] {
        let source = format!(
            "message Book {{ tag: uint8; pages: [Page] (aligned); }}
             table Page {{ values: [{element}]; id: uint8; }}"
        );
        let files = compile("book.tafla", &source, Target::CSharp, &Options::default()).unwrap();
        let code = &files[0].contents;
        let aligned = [
            format!("sizer.AddTable(alignment: {alignment});\n"),
            format!("var vector1 = writer.SetVectorAligned(1, items1.Length, {alignment});\n"),
            format!("writer.SetItemEndAligned(vector1, item, items1.Length, {alignment});\n"),
            format!("{}L * Pages.Length;\n", 4 + alignment - 1),
        ];
        for call in &aligned {
            assert!(code.contains(call), "{call}: {code}");
        }
        assert!(
            !code.contains("writer.SetVector(") && !code.contains("writer.SetItemEnd("),
            "{code}"
        );

        let source = source.replace(" (aligned)", "");
        let files = compile("book.tafla", &source, Target::CSharp, &Options::default()).unwrap();
        let code = &files[0].contents;
        let unaligned = [
            "var vector1 = writer.SetVector(1, items1.Length);\n",
            "writer.SetItemEnd(vector1, item);\n",
            "4L * Pages.Length;\n",
        ];
        for call in unaligned {
            assert!(code.contains(call), "{call}: {code}");
        }
        assert!(
            !code.contains("Aligned") && !code.contains("sizer.AddTable("),
            "{code}"
        );
    }
}
