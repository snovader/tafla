//! Go's writer of a nested table that ends in arrays of numbers, which it
//! reserves in one call where the schema fixes the padding before each array,
//! and whose offsets and counts it writes in the table's own offset type.
//! The Go tests run the message of `go/tests/array_tails.tafla` through the
//! same properties as the example schemas.

mod common;

use std::fmt::Write as _;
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

/// Tables of narrow offsets, which are reserved whole too: the Go tests run
/// the messages of `go/tests/narrow_tails.tafla` through the same properties.
#[test]
fn the_narrow_tables_that_end_in_arrays_match_the_go_tests_fixture() {
    let path = "go/tests/narrow_tails.tafla";
    let source = include_str!("../../../go/tests/narrow_tails.tafla");
    let files = compile(path, source, Target::Go, &Options::default()).unwrap();
    let directory = Path::new(REPOSITORY).join("go/tests/narrowtails");

    assert_no_differences(&compare_tree(&directory, &files));
}

/// The body of the method `method` of the struct of the fields of `table`,
/// in the Go generated from `source`
fn method(source: &str, table: &str, method: &str) -> String {
    let files = compile("tails.tafla", source, Target::Go, &Options::default()).unwrap();
    let go = &files[0].contents;
    let declaration = format!("func (f *{table}Fields) {method}(");
    let (_, body) = go.split_once(&declaration).expect("the method is declared");
    body.split_once("\n}\n").unwrap().0.to_owned()
}

/// A table of its parent's offset type is added to the sizer as its bytes
/// alone, since the parent's length limits it. One of another offset type,
/// narrower or wider, is started and ended in it too, between which the
/// sizer checks its length against its own offset type, after the offsets
/// that the start counts.
#[test]
fn a_table_of_another_offset_type_than_its_parents_is_sized_within_its_own() {
    for (parent, table, start) in [
        ("", "", None),
        (" (offset_type: uint8)", " (offset_type: uint8)", None),
        (" (offset_type: uint16)", " (offset_type: uint16)", None),
        ("", " (offset_type: uint8)", Some(("Uint8", 4))),
        ("", " (offset_type: uint16)", Some(("Uint16", 6))),
        (
            " (offset_type: uint16)",
            " (offset_type: uint8)",
            Some(("Uint8", 4)),
        ),
        (
            " (offset_type: uint8)",
            " (offset_type: uint16)",
            Some(("Uint16", 6)),
        ),
        (" (offset_type: uint8)", "", Some(("Uint32", 10))),
    ] {
        let source = format!(
            "message Root{parent} {{ tail: Tail; }}
             table Tail{table} {{ id: uint16; values: [uint16]; marks: [uint8]; }}"
        );
        let size = method(&source, "Tail", "size");
        let write = method(&source, "Tail", "write");

        match start {
            Some((offsets, rest)) => {
                assert!(
                    size.contains(&format!(
                        "parent := sizer.StartTableWithOffsetType(3, tafla.{offsets})\n\tsizer.AddTableBytes(1, {rest})\n"
                    )),
                    "{source}\n{size}"
                );
                assert!(
                    size.ends_with("\tsizer.EndTable(parent)"),
                    "{source}\n{size}"
                );
            }
            None => assert!(!size.contains("parent"), "{source}\n{size}"),
        }
        assert!(
            write.contains("writer.ReserveTableBytes("),
            "{source}\n{write}"
        );
        assert!(!write.contains("StartTable"), "{source}\n{write}");
    }
}

/// Each array's offset and count are as wide as the table's offset type,
/// those of an array that follows another at a position that only the
/// write knows too
#[test]
fn the_offsets_and_counts_of_the_arrays_are_as_wide_as_the_tables_offset_type() {
    let cases = [
        (
            " (offset_type: uint8)",
            [
                "bytes[1] = 5\n",
                "bytes[5] = uint8(len(f.Values))\n",
                "bytes[2] = uint8(position)\n",
                "bytes[position] = uint8(len(f.Marks))\n",
                "tafla.PutElements(bytes[position+1:], f.Marks)\n",
            ],
        ),
        (
            " (offset_type: uint16)",
            [
                "binary.LittleEndian.PutUint16(bytes[2:], 8)\n",
                "binary.LittleEndian.PutUint16(bytes[8:], uint16(len(f.Values)))\n",
                "binary.LittleEndian.PutUint16(bytes[4:], uint16(position))\n",
                "binary.LittleEndian.PutUint16(bytes[position:], uint16(len(f.Marks)))\n",
                "tafla.PutElements(bytes[position+2:], f.Marks)\n",
            ],
        ),
        (
            "",
            [
                "binary.LittleEndian.PutUint32(bytes[4:], 14)\n",
                "binary.LittleEndian.PutUint32(bytes[14:], uint32(len(f.Values)))\n",
                "binary.LittleEndian.PutUint32(bytes[8:], uint32(position))\n",
                "binary.LittleEndian.PutUint32(bytes[position:], uint32(len(f.Marks)))\n",
                "tafla.PutElements(bytes[position+4:], f.Marks)\n",
            ],
        ),
    ];

    for (table, lines) in cases {
        let source = format!(
            "message Root {{ tail: Tail; }}
             table Tail{table} {{ id: uint16; values: [uint16]; marks: [uint8]; }}"
        );
        let write = method(&source, "Tail", "write") + "\n";
        for line in lines {
            assert!(write.contains(line), "{table}: {line}\n{write}");
        }
    }
}

/// A table that's longer than its offset type addresses while its arrays are
/// empty is one that no writer can write. Its first array's position isn't a
/// constant of its offsets' type, so it keeps the writer's calls, and its
/// sizer's error. A table that ends where its offset type does is reserved
/// whole.
#[test]
fn a_table_too_long_for_its_offsets_with_empty_arrays_keeps_the_writers_calls() {
    // 31 uint64s, which end at 250 after 2 offsets of a byte
    let mut scalars = String::new();
    for index in 0..31 {
        write!(scalars, "f{index}: uint64; ").unwrap();
    }
    let source = |array: &str| {
        format!(
            "message Root {{ tail: Tail; }}
             table Tail (offset_type: uint8) {{ block: Block; values: [{array}]; }}
             struct Block {{ {scalars} }}"
        )
    };

    // A byte of padding, the count at 255, and elements of 8 bytes from 256
    let write = method(&source("uint64"), "Tail", "write");
    assert!(
        write.contains("writer.StartTableWithOffsetType(2, tafla.Uint8)"),
        "{write}"
    );
    assert!(!write.contains("ReserveTableBytes"), "{write}");

    // A byte of padding, the count at 251, and elements of 4 bytes from 252
    let write = method(&source("uint32"), "Tail", "write");
    assert!(
        write.contains("writer.ReserveTableBytes(252 + 4*len(f.Values))"),
        "{write}"
    );
    assert!(write.contains("bytes[1] = 251\n"), "{write}");
}
