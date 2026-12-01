//! Reads and rebuilds the tables of tafla's conformance suite, which the
//! TypeScript runtime writes, and its cases of presence, which lie apart from
//! the others in `presence/`. See `conformance/README.md` at the root of the
//! repository for the format of their descriptions in `cases.json`.

mod common;

use std::{fs, path::Path};

use common::{
    cases::{float32, table_of},
    description::Table,
    read::{ReadError, read_root_field, read_table},
};
use serde_json::Value;
use tafla::{F16, TableBuilder, TableLayout, TableReader, TableSizer};

const CONFORMANCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance");

/// The cases of absent fields and of tables that a later revision of their
/// format reads, whose descriptions have fields of `"type": "absent"` and
/// tables with a count of `missing` fields
const PRESENCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/presence");

struct ValidCase {
    name: String,
    bytes: Vec<u8>,
    table: Table,
}

/// The `cases.json` of a suite's directory
fn suite(directory: &str) -> Value {
    let json = fs::read_to_string(Path::new(directory).join("cases.json")).unwrap();
    serde_json::from_str(&json).unwrap()
}

fn read_file(directory: &str, case: &Value) -> Vec<u8> {
    fs::read(Path::new(directory).join(case["file"].as_str().unwrap())).unwrap()
}

fn valid_cases(directory: &str, suite: &Value) -> Vec<ValidCase> {
    let cases = suite["valid"].as_array().unwrap();

    cases
        .iter()
        .map(|case| ValidCase {
            name: case["name"].as_str().unwrap().to_owned(),
            bytes: read_file(directory, case),
            table: table_of(&case["table"]),
        })
        .collect()
}

/// Returns the description of the valid case that an equivalent or invalid
/// case names as its `case`
fn table_of_case<'a>(valid: &'a [ValidCase], case: &Value) -> &'a Table {
    let name = case["case"].as_str().unwrap();
    let valid = valid.iter().find(|valid| valid.name == name);
    let valid = valid.unwrap_or_else(|| panic!("There's no valid case {name}"));

    &valid.table
}

/// Reads every valid table of the suite in `directory`, which must read as
/// its description, with its count of missing fields when it has one
fn reads_every_valid_table(directory: &str) {
    for case in valid_cases(directory, &suite(directory)) {
        assert_eq!(
            read_table(&case.bytes, &case.table),
            Ok(case.table),
            "{}",
            case.name
        );
    }
}

fn rebuilds_every_valid_table_byte_for_byte(directory: &str) {
    for case in valid_cases(directory, &suite(directory)) {
        assert_eq!(case.table.to_bytes(), Ok(case.bytes), "{}", case.name);
    }
}

/// Reads the root fields before each invalid case's `field`, which must hold
/// their described values, and then `field`, which must fail with a decode
/// error
fn reads_invalid_tables_up_to_the_field_that_fails(directory: &str) {
    let suite = suite(directory);
    let valid = valid_cases(directory, &suite);

    for case in suite["invalid"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let field = usize::try_from(case["field"].as_u64().unwrap()).unwrap();
        let table = table_of_case(&valid, case);
        let bytes = read_file(directory, case);

        for (index, expected) in table.fields[..field].iter().enumerate() {
            let read = read_root_field(&bytes, table.layout, index, expected);
            assert_eq!(read.as_ref(), Ok(expected), "{name}/{index}");
        }

        let read = read_root_field(&bytes, table.layout, field, &table.fields[field]);
        assert!(
            matches!(read, Err(ReadError::Decode(_))),
            "{name}/{field}: {read:?}"
        );
    }
}

#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_reads_every_valid_table() {
    reads_every_valid_table(CONFORMANCE);
}

#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_rebuilds_every_valid_table_byte_for_byte() {
    rebuilds_every_valid_table_byte_for_byte(CONFORMANCE);
}

/// Reads every equivalent table, whose bytes differ from its valid case's,
/// as the valid case's description, header included
#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_reads_equivalent_tables_as_their_valid_case() {
    let suite = suite(CONFORMANCE);
    let valid = valid_cases(CONFORMANCE, &suite);

    for case in suite["equivalent"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let table = table_of_case(&valid, case);

        assert_eq!(
            read_table(&read_file(CONFORMANCE, case), table).as_ref(),
            Ok(table),
            "{name}"
        );
    }
}

#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_reads_invalid_tables_up_to_the_field_that_fails() {
    reads_invalid_tables_up_to_the_field_that_fails(CONFORMANCE);
}

/// Absent fields must have the offset 0, and a reader of a later revision
/// must find as many fields missing as the description counts
#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_reads_every_valid_table_of_presence() {
    reads_every_valid_table(PRESENCE);
}

#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_rebuilds_every_valid_table_of_presence_byte_for_byte() {
    rebuilds_every_valid_table_byte_for_byte(PRESENCE);
}

#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_reads_invalid_tables_of_presence_up_to_the_field_that_fails() {
    reads_invalid_tables_up_to_the_field_that_fails(PRESENCE);
}

/// A conversion of a value to a type that doesn't hold it, which a writer
/// rounds, and the little-endian bytes that it writes
struct Conversion {
    name: String,
    value: f32,
    bytes: [u8; 2],
}

/// The suite's conversions, each of a value to a float16, which every value
/// is exact as a float32 for, so that the setters that take one write it
fn conversions(suite: &Value) -> Vec<Conversion> {
    let conversions = suite["conversions"].as_array().unwrap();

    conversions
        .iter()
        .map(|conversion| {
            assert_eq!(conversion["type"], "float16");
            let bytes: Vec<u8> = conversion["bytes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|byte| u8::try_from(byte.as_u64().unwrap()).unwrap())
                .collect();

            Conversion {
                name: conversion["name"].as_str().unwrap().to_owned(),
                value: float32(&conversion["value"]),
                bytes: bytes.try_into().unwrap(),
            }
        })
        .collect()
}

/// Writes each conversion's value with every setter of float16s, as a field
/// and as an array's element, and compares the bytes with the conversion's
#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_writes_every_conversion_as_its_bytes() {
    for Conversion { name, value, bytes } in conversions(&suite(CONFORMANCE)) {
        let field = [4, 0, 0, 0, bytes[0], bytes[1]];
        let array = [4, 0, 0, 0, 1, 0, 0, 0, bytes[0], bytes[1]];

        let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
        builder.set_f16(value).unwrap();
        assert_eq!(builder.to_bytes().unwrap(), field, "{name}");

        let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
        sizer.add_f16();
        let mut writer = sizer.writer().unwrap();
        writer.set_f16(0, value);
        assert_eq!(writer.into_bytes().unwrap(), field, "{name}");

        let element = F16::from_f32(value);
        let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
        builder.set_f16_array(vec![element]).unwrap();
        assert_eq!(builder.to_bytes().unwrap(), array, "{name}");

        let mut sizer = TableSizer::new(1, TableLayout::DEFAULT).unwrap();
        sizer.add_f16_array(1);
        let mut writer = sizer.writer().unwrap();
        writer.set_f16_array(0, &[element]);
        assert_eq!(writer.into_bytes().unwrap(), array, "{name}");

        // As the code that tafla-gen generates writes structs
        assert_eq!(element.to_le_bytes(), bytes, "{name}");
        assert_eq!(F16::f32_to_le_bytes(value), bytes, "{name}");
    }
}

/// Reads each conversion's bytes as the float16 that its value rounds to,
/// widened to an `f32`, which `float16_value()` works out from the bytes on
/// its own
#[test]
#[cfg_attr(miri, ignore = "reads files, which Miri isolates")]
fn test_reads_every_conversion_as_the_value_rounded() {
    for Conversion { name, bytes, .. } in conversions(&suite(CONFORMANCE)) {
        let expected = float16_value(bytes).to_bits();

        let field = [4, 0, 0, 0, bytes[0], bytes[1]];
        let reader = TableReader::new(&field, TableLayout::DEFAULT);
        let read = reader.get_f16(reader.root_offset(0).unwrap()).unwrap();
        assert_eq!(read.to_bits(), expected, "{name}");

        let array = [1, 0, 0, 0, bytes[0], bytes[1]];
        let reader = TableReader::new(&array, TableLayout::DEFAULT);
        let read = reader.get_f16_array(0).unwrap().get(0).unwrap();
        assert_eq!(read.to_f32().to_bits(), expected, "{name}");

        // As the code that tafla-gen generates reads structs
        assert_eq!(F16::f32_from_le_bytes(bytes).to_bits(), expected, "{name}");
    }
}

/// The value of a float16's little-endian bytes, from its sign, exponent and
/// fraction in floating-point arithmetic, which is exact, with a NaN as the
/// quiet NaN of its sign, as the suite's NaNs are. Powers of two are made
/// from their bits, 2^-24 from a float32 exponent of 103.
fn float16_value(bytes: [u8; 2]) -> f32 {
    let bits = u16::from_le_bytes(bytes);
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let fraction = f32::from(bits & 0x3ff);

    match exponent {
        0 => sign * fraction * f32::from_bits(103 << 23),
        0x1f if fraction == 0.0 => sign * f32::INFINITY,
        0x1f => f32::NAN.copysign(sign),
        _ => {
            let scale = f32::from_bits(u32::try_from(exponent - 15 + 127).unwrap() << 23);
            sign * (1.0 + fraction / 1024.0) * scale
        }
    }
}
