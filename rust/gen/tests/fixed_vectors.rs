//! The code that tafla-gen generates from `fixed_vectors.tafla` for each
//! target whose writer reserves a vector of fixed-size tables in one call,
//! and the Rust of it run with conversions from the same caller-owned rows:
//! vectors of 32-, 33-, 128- and 129-byte items, on either side of Go's limit
//! and of Rust's and C#'s. Java's limit, far past them, has a schema and a
//! test of its own.

mod common;

// The test reads the items by index, leaving the other accessors unused.
#[allow(dead_code)]
#[path = "fixed_vectors/fixed_vectors.rs"]
mod generated;

use std::path::Path;

use common::{Golden, REPOSITORY, assert_no_differences, compare_tree};
use generated::{
    At32Fields, At128Fields, Batch, BatchFields, Block, Past32Fields, Past128ByteItemLimitFields,
    Tagged, TaggedBlock,
};
use proptest::{collection::vec, option, prelude::*};
use tafla::{BuildError, DecodeError, InPlaceTable, TableBuilder, TableLayout};
use tafla_gen::{Options, Target, compile};

/// The directory of each target's generated code, from the root of the
/// repository, and the package of its Java classes, whose directory it is, or
/// of its C# namespace
const TARGETS: [(Target, &str, Option<&str>); 4] = [
    (Target::Rust, "rust/gen/tests/fixed_vectors", None),
    (Target::Go, "go/tests/fixedvectors", None),
    (
        Target::CSharp,
        "csharp/tests/fixed_vectors",
        Some("FixedVectors"),
    ),
    (
        Target::Java,
        "java/core/src/test/java/io/github/snovader/tafla/test/fixed_vectors",
        Some("io.github.snovader.tafla.test.fixed_vectors"),
    ),
];

#[test]
fn the_vector_writers_of_each_target_match_the_generated_code() {
    let path = "rust/gen/tests/fixed_vectors.tafla";
    let source = include_str!("fixed_vectors.tafla");
    let mut differences = Vec::new();

    for (target, directory, package) in TARGETS {
        // Only Java's paths start with the directories of its package
        let prefix = match (target, package) {
            (Target::Java, Some(package)) => format!("{}/", package.replace('.', "/")),
            _ => String::new(),
        };
        let golden = Golden {
            directory: Path::new(REPOSITORY).join(directory),
            options: Options {
                runtime: None,
                package: package.map(|package| package.parse().unwrap()),
            },
            prefix,
        };

        let files = compile(path, source, target, &golden.options).unwrap();
        differences.extend(compare_tree(&golden.directory, &golden.relative(files)));
    }

    assert_no_differences(&differences);
}

/// Java's limit keeps the bytecode of an item's `write()` within what
/// `HotSpot` compiles, and is too far past the other targets' for the schema
/// that they share to hold a table at it, so a schema of its own has a table
/// of 1,024 bytes and one of 1,025, whose code Java's tests run
#[test]
fn java_writes_a_vector_at_once_for_items_of_up_to_1024_bytes_and_longer_ones_by_field() {
    let files = java_package(
        "item_limit",
        "rust/gen/tests/java_item_limit.tafla",
        include_str!("java_item_limit.tafla"),
    );

    let of = |name: &str| {
        let file = files.iter().find(|file| file.path == name).unwrap();
        file.contents.as_str()
    };
    let message = of("Rows.java");
    for (item, size) in [("At1024", Some(1024)), ("Past1024", None)] {
        let at_once = size.is_some();
        let fixed = format!(", {item}::writeItems);");
        let by_field = format!("{item}.write(writer, item);");
        assert_eq!(message.contains(&fixed), at_once, "{item}");
        assert_eq!(message.contains(&by_field), !at_once, "{item}");

        let table = of(&format!("{item}.java"));
        let constant = size.map(|size| format!("static final int SIZE = {size};"));
        assert_eq!(constant.is_some_and(|c| table.contains(&c)), at_once);
        assert_eq!(table.contains(" writeItems("), at_once, "{item}");
    }
}

/// The files that Java's target generates from a schema of the tests into
/// the package `io.github.snovader.tafla.test.<name>`, by their paths in
/// its directory, checked against the golden files there
fn java_package(name: &str, path: &str, source: &str) -> Vec<tafla_gen::GeneratedFile> {
    let package = format!("io.github.snovader.tafla.test.{name}");
    let directory = package.replace('.', "/");
    let golden = Golden {
        directory: Path::new(REPOSITORY)
            .join("java/core/src/test/java")
            .join(&directory),
        options: Options {
            runtime: None,
            package: Some(package.parse().unwrap()),
        },
        prefix: format!("{directory}/"),
    };

    let files = compile(path, source, Target::Java, &golden.options).unwrap();
    let files = golden.relative(files);
    assert_no_differences(&compare_tree(&golden.directory, &files));

    files
}

/// Whether the Java of a vector's parent writes the vector of `item` at
/// once, and the item's own class has the `writeItems()` that does so,
/// rather than writing it field by field
fn java_writes_at_once(files: &[tafla_gen::GeneratedFile], parent: &str, item: &str) -> bool {
    let of = |name: &str| {
        let file = files.iter().find(|file| file.path == name).unwrap();
        file.contents.as_str()
    };
    let at_once = of(parent).contains(&format!(", {item}::writeItems);"));
    let by_field = of(parent).contains(&format!("{item}.write(writer, item);"));
    assert_ne!(at_once, by_field, "{item} in {parent}");
    assert_eq!(
        of(item_file(item).as_str()).contains(" writeItems("),
        at_once
    );

    at_once
}

fn item_file(item: &str) -> String {
    format!("{item}.java")
}

/// Java writes the ends of a vector in its parent's offset type and an
/// item's offsets in the item's own, so the vectors of narrow tables are
/// written at once too, whose code Java's tests run. A table that vectors of
/// two offset types hold has no one width of ends, and is written by field.
#[test]
fn java_writes_a_vector_at_once_for_narrow_ends_and_items_of_any_offset_type() {
    let files = java_package(
        "narrow_vectors",
        "rust/gen/tests/java_narrow_vectors.tafla",
        include_str!("java_narrow_vectors.tafla"),
    );
    let of = |name: &str| {
        let file = files.iter().find(|file| file.path == name).unwrap();
        file.contents.as_str()
    };

    // Each item, the bytes of its vector's ends and of its own offsets
    for (parents, item, ends, offsets) in [
        (["Ends8", "Held8"].as_slice(), "Item8In8", 1, 1),
        (&["Ends8", "Held8"], "Item16In8", 1, 2),
        (&["Ends8", "Held8"], "Item32In8", 1, 4),
        (&["Ends16", "Held16"], "Item8In16", 2, 1),
        (&["Ends16", "Held16"], "Item16In16", 2, 2),
        (&["Ends16", "Held16"], "Item32In16", 2, 4),
        (&["Ends32"], "Item8In32", 4, 1),
        (&["Ends32"], "Item16In32", 4, 2),
    ] {
        for parent in parents {
            assert!(java_writes_at_once(&files, &item_file(parent), item));
        }

        let table = of(&item_file(item));
        let (end, next) = match ends {
            1 => ("bytes[slot] = (byte) end;", "slot++;"),
            2 => ("INT16.set(bytes, slot, (short) end);", "slot += 2;"),
            _ => ("INT32.set(bytes, slot, end);", "slot += 4;"),
        };
        assert!(table.contains(end), "{item}");
        assert!(table.contains(next), "{item}");

        // Four offsets, of which the first is that of the field after them
        let first = match offsets {
            1 => "bytes[offset] = (byte) 4;",
            2 => "INT16.set(bytes, offset, (short) 8);",
            _ => "INT32.set(bytes, offset, 16);",
        };
        assert!(table.contains(first), "{item}");
    }

    for parent in ["Ends32", "Held16"] {
        assert!(!java_writes_at_once(&files, &item_file(parent), "Shared"));
    }
}

/// The 128-field limit applies to a narrow table both as an item and nested
/// in one. With uint32 offsets all 204 bools that fit in 1,024 bytes are
/// still written at once.
#[test]
fn java_limits_the_field_count_only_for_narrow_tables_in_vector_items() {
    let bools = |count: usize| -> String {
        let fields = (0..count).map(|index| format!("b{index}: bool;"));
        fields.collect::<Vec<_>>().join(" ")
    };
    let source = format!(
        "message Rows (offset_type: uint16) {{
            at: [At]; past: [Past]; holds_at: [HoldsAt]; holds_past: [HoldsPast];
        }}
        message WideRows {{ wide: [Wide]; }}
        table At (offset_type: uint16) {{ {at} }}
        table Past (offset_type: uint16) {{ {past} }}
        table HoldsAt {{ at: At; }}
        table HoldsPast {{ past: Past; }}
        table Wide {{ {wide} }}",
        at = bools(128),
        past = bools(129),
        wide = bools(204),
    );

    let options = Options::default();
    let files = compile("field_limit.tafla", &source, Target::Java, &options).unwrap();
    let files: Vec<_> = files
        .into_iter()
        .map(|mut file| {
            file.path = file.path.rsplit('/').next().unwrap().to_owned();
            file
        })
        .collect();

    for (item, at_once) in [
        ("At", true),
        ("Past", false),
        ("HoldsAt", true),
        ("HoldsPast", false),
    ] {
        assert_eq!(java_writes_at_once(&files, "Rows.java", item), at_once);
    }
    assert!(java_writes_at_once(&files, "WideRows.java", "Wide"));
}

/// The bytes of every item: each table takes its fields from the start
type Row = [u8; 125];

fn uint64_at(row: &Row, start: usize) -> u64 {
    u64::from_le_bytes(row[start..start + 8].try_into().unwrap())
}

impl From<&Row> for At32Fields {
    fn from(row: &Row) -> Self {
        Self {
            x: uint64_at(row, 0),
            y: uint64_at(row, 8),
            z: u32::from_le_bytes(row[16..20].try_into().unwrap()),
        }
    }
}

impl From<&Row> for Past32Fields {
    fn from(row: &Row) -> Self {
        Self {
            x: uint64_at(row, 0),
            y: uint64_at(row, 8),
            z: Tagged::read(&row[16..]).unwrap(),
        }
    }
}

impl From<&Row> for At128Fields {
    fn from(row: &Row) -> Self {
        Self {
            value: Block::read(row).unwrap(),
        }
    }
}

impl From<&Row> for Past128ByteItemLimitFields {
    fn from(row: &Row) -> Self {
        Self {
            value: TaggedBlock::read(row).unwrap(),
        }
    }
}

fn set_at32<'a>(row: &'a Row, item: &mut InPlaceTable<'_, 'a>) -> Result<(), BuildError> {
    item.set_u64(uint64_at(row, 0))?;
    item.set_u64(uint64_at(row, 8))?;
    item.set_struct(&row[16..20])
}

fn set_past32<'a>(row: &'a Row, item: &mut InPlaceTable<'_, 'a>) -> Result<(), BuildError> {
    item.set_u64(uint64_at(row, 0))?;
    item.set_u64(uint64_at(row, 8))?;
    item.set_struct(&row[16..21])
}

fn set_at128<'a>(row: &'a Row, item: &mut InPlaceTable<'_, 'a>) -> Result<(), BuildError> {
    item.set_struct(&row[..124])
}

fn set_past128<'a>(row: &'a Row, item: &mut InPlaceTable<'_, 'a>) -> Result<(), BuildError> {
    item.set_struct(&row[..])
}

/// Sets a vector of a table of `fields` for each row, which `set` sets the
/// fields of, or leaves the field absent when there are no rows
fn set_rows<'a>(
    builder: &mut TableBuilder<'a>,
    rows: Option<&'a [Row]>,
    fields: usize,
    set: fn(&'a Row, &mut InPlaceTable<'_, 'a>) -> Result<(), BuildError>,
) -> Result<(), BuildError> {
    match rows {
        Some(rows) => builder.set_vector_with(rows.len(), fields, |i, item| set(&rows[i], item)),
        None => builder.set_absent(),
    }
}

/// The table that `TableBuilder` writes for the fields
fn build(fields: &BatchFields<Row, Row, Row, Row, Row, Row>) -> Result<Vec<u8>, BuildError> {
    let mut builder = TableBuilder::new(6, TableLayout::DEFAULT)?;
    set_rows(&mut builder, fields.optional32, 3, set_at32)?;
    set_rows(&mut builder, Some(fields.at32), 3, set_at32)?;
    set_rows(&mut builder, Some(fields.past32), 3, set_past32)?;
    set_rows(&mut builder, fields.optional128, 1, set_at128)?;
    set_rows(&mut builder, Some(fields.at128), 1, set_at128)?;
    set_rows(&mut builder, Some(fields.past128), 1, set_past128)?;

    builder.to_bytes()
}

/// Checks that the items read back as the rows that they were written from
fn check_items<T, U: PartialEq + std::fmt::Debug>(
    items: impl ExactSizeIterator<Item = Result<T, DecodeError>>,
    rows: &[Row],
    read: impl Fn(&T) -> Result<U, DecodeError>,
    expected: impl Fn(&Row) -> U,
) -> Result<(), TestCaseError> {
    prop_assert_eq!(items.len(), rows.len());
    for (item, row) in items.zip(rows) {
        prop_assert_eq!(read(&item?)?, expected(row));
    }

    Ok(())
}

proptest! {
    #[test]
    fn every_vector_writes_the_same_bytes_as_the_builder(
        rows in vec(any::<Row>(), 0..=4),
        optional32 in option::of(vec(any::<Row>(), 0..=4)),
        optional128 in option::of(vec(any::<Row>(), 0..=4)),
    ) {
        // The optional vectors hold rows of their own, so that a writer that
        // wrote a required vector's items in their place fails
        let fields = BatchFields {
            optional32: optional32.as_deref(),
            at32: &rows,
            past32: &rows,
            optional128: optional128.as_deref(),
            at128: &rows,
            past128: &rows,
        };
        let bytes = fields.serialize()?;
        prop_assert_eq!(&bytes, &build(&fields)?);

        let batch = Batch::new(&bytes);
        let at32 = |item: &generated::At32| Ok((item.x()?, item.y()?, item.z()?));
        let row32 = |row: &Row| {
            let fields = At32Fields::from(row);
            (fields.x, fields.y, fields.z)
        };
        let past32 = |item: &generated::Past32| Ok((item.x()?, item.y()?, item.z()?));
        let row33 = |row: &Row| {
            let fields = Past32Fields::from(row);
            (fields.x, fields.y, fields.z)
        };
        let value128 = |item: &generated::At128| item.value();
        let value129 = |item: &generated::Past128ByteItemLimit| item.value();

        let optional = batch.optional32()?;
        prop_assert_eq!(optional.is_some(), optional32.is_some());
        if let (Some(items), Some(rows)) = (optional, &optional32) {
            check_items(items.iter(), rows, at32, row32)?;
        }
        check_items(batch.at32()?.iter(), &rows, at32, row32)?;
        check_items(batch.past32()?.iter(), &rows, past32, row33)?;

        let optional = batch.optional128()?;
        prop_assert_eq!(optional.is_some(), optional128.is_some());
        if let (Some(items), Some(rows)) = (optional, &optional128) {
            check_items(items.iter(), rows, value128, |row| Block::read(row).unwrap())?;
        }
        check_items(batch.at128()?.iter(), &rows, value128, |row| Block::read(row).unwrap())?;
        check_items(batch.past128()?.iter(), &rows, value129, |row| TaggedBlock::read(row).unwrap())?;
    }
}
