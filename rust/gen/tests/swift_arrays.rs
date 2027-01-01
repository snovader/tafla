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

/// Two offsets and a 252-byte block leave one byte for the array's count.
/// An empty byte array fits exactly. Padding for a float64 array takes the
/// table to 256 bytes, so the sizer rejects it as it does a longer block.
#[test]
fn a_table_is_reserved_whole_only_if_it_fits_its_offset_type_with_empty_arrays() {
    let source = "message Root { past: Past; padded: Padded; within: Within; }
        table Past (offset_type: uint8) { block: Larger; values: [uint8]; }
        table Padded (offset_type: uint8) { block: Block; values: [float64]; }
        table Within (offset_type: uint8) { block: Block; values: [uint8]; }
        struct Larger { block: Block; extra: uint32; }
        struct Block { a: Chunk; b: Chunk; c: Chunk; d: Chunk; e: Chunk; f: Chunk; g: Chunk; }
        struct Chunk { a: uint64; b: uint64; c: uint64; d: uint64; e: uint32; }";
    let files = compile("tails.tafla", source, Target::Swift, &Options::default()).unwrap();
    let code = &files[0].contents;
    let writer_of = |name: &str| {
        let start = code
            .find(&format!("public struct {name}Fields"))
            .expect("the table's fields");
        let rest = &code[start..];
        let write = rest.find("public func write(to writer").unwrap();
        &rest[write..write + rest[write..].find("\n    }\n").unwrap()]
    };

    let past = writer_of("Past");
    assert!(past.contains("writer.startTable(fields: 2, offsetType: .uint8)"));
    assert!(past.contains("writer.setUInt8Array(1, self.values)"));
    assert!(!past.contains("writeArrayTable"));

    let padded = writer_of("Padded");
    assert!(padded.contains("writer.setFloat64Array(1, self.values)"));
    assert!(!padded.contains("writeArrayTable"));

    let within = writer_of("Within");
    assert!(within.contains("writer.writeArrayTable(fixed: 254, arrays: arrays)"));
    assert!(within.contains("table.storeArray(self.values, offsetAt: 1, offsets: UInt8.self)"));
}
