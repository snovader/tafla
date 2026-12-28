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

/// A table of `uint8` offsets whose fields before its array end at 259, past
/// the 255 that its offsets address: no `UInt8` holds their offsets, so it's
/// written field by field, which the sizer fails as too long. One that ends
/// in the same array within its offset type is reserved whole.
#[test]
fn a_table_whose_fixed_fields_pass_its_offset_type_is_written_field_by_field() {
    let source = "message Root { past: Past; within: Within; }
        table Past (offset_type: uint8) { block: Block; values: [uint8]; }
        table Within (offset_type: uint8) { id: uint8; values: [uint8]; }
        struct Block { a: Half; b: Half; c: Half; d: Half; }
        struct Half { a: uint64; b: uint64; c: uint64; d: uint64;
                      e: uint64; f: uint64; g: uint64; h: uint64; }";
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

    let within = writer_of("Within");
    assert!(within.contains("writer.writeArrayTable(fixed: 3, arrays: arrays)"));
    assert!(within.contains("table.storeArray(self.values, offsetAt: 1, offsets: UInt8.self)"));
}
