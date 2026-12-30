//! Each vector item in `packed_items.tafla` has a field that crosses a word
//! boundary. Check the bytes of individual tables and complete vectors
//! against `TableBuilder` and read back every field by its bits.

mod common;

// The test reads the items in order, leaving the other accessors unused.
#[allow(dead_code)]
#[path = "packed_items/packed_items.rs"]
mod generated;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use generated::{
    Batch, BatchFields, DeepFields, GroupFields, IntervalFields, KindsFields, Level,
    MeasurementFields, MiddleFields, Mode, ModeTableFields, Reading, RevisedFields, SampleFields,
    SignedFields, Span, TailFields, Unit, WideFields,
};
use proptest::{collection::vec, prelude::*};
use tafla::{BuildError, DecodeError, OffsetType, TableBuilder, TableLayout};
use tafla_gen::{Options, Target, compile};

const PACKED: (&str, &str) = (
    "rust/gen/tests/packed_items.tafla",
    include_str!("packed_items.tafla"),
);

const UINT8: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
const UINT16: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);
const UINT32: TableLayout = TableLayout::DEFAULT;

#[test]
fn the_item_writers_match_the_generated_code() {
    let (path, source) = PACKED;
    let files = compile(path, source, Target::Rust, &Options::default()).unwrap();

    let directory = Path::new(REPOSITORY).join("rust/gen/tests/packed_items");
    assert_no_differences(&compare_tree(&directory, &files));
}

/// The bytes that every item takes its fields from, from the start
type Row = [u8; 12];

fn u32_at(row: &Row, start: usize) -> u32 {
    u32::from_le_bytes(row[start..start + 4].try_into().unwrap())
}

fn i32_at(row: &Row, start: usize) -> i32 {
    u32_at(row, start).cast_signed()
}

fn f32_at(row: &Row, start: usize) -> f32 {
    f32::from_bits(u32_at(row, start))
}

fn u64_at(row: &Row, start: usize) -> u64 {
    u64::from_le_bytes(row[start..start + 8].try_into().unwrap())
}

fn interval_of(row: &Row, start: usize) -> IntervalFields {
    IntervalFields {
        first: i32_at(row, start),
        last: u32_at(row, start + 4),
    }
}

fn measurement_of(row: &Row, start: usize) -> MeasurementFields {
    MeasurementFields {
        reading: Reading {
            value: f32_at(row, start),
        },
    }
}

impl From<&Row> for SampleFields {
    fn from(row: &Row) -> Self {
        Self {
            value: f32_at(row, 0),
            interval: interval_of(row, 4),
        }
    }
}

impl From<&Row> for GroupFields {
    fn from(row: &Row) -> Self {
        Self {
            scale: f64::from_bits(u64_at(row, 0)),
            measurement: measurement_of(row, 8),
        }
    }
}

impl From<&Row> for SignedFields {
    fn from(row: &Row) -> Self {
        Self {
            x: i32_at(row, 0),
            y: u32_at(row, 4),
            tail: TailFields {
                flag: u32_at(row, 8),
            },
        }
    }
}

impl From<&Row> for DeepFields {
    fn from(row: &Row) -> Self {
        Self {
            middle: MiddleFields {
                level: Level(i32_at(row, 0)),
                tail: TailFields {
                    flag: u32_at(row, 4),
                },
            },
        }
    }
}

impl From<&Row> for WideFields {
    fn from(row: &Row) -> Self {
        Self {
            left: measurement_of(row, 0),
            right: measurement_of(row, 4),
        }
    }
}

impl From<&Row> for KindsFields {
    fn from(row: &Row) -> Self {
        Self {
            span: Span {
                start: f32_at(row, 0),
                unit: Unit(u32_at(row, 4)),
            },
            measurement: measurement_of(row, 8),
        }
    }
}

impl From<&Row> for RevisedFields {
    fn from(row: &Row) -> Self {
        Self {
            mode: ModeTableFields {
                mode: Mode(u64_at(row, 0).cast_signed()),
            },
            tail: TailFields {
                flag: u32_at(row, 8),
            },
        }
    }
}

type Built = Result<TableBuilder<'static>, BuildError>;

fn interval(fields: &IntervalFields) -> Built {
    let mut table = TableBuilder::new(2, UINT8)?;
    table.set_i32(fields.first)?;
    table.set_u32(fields.last)?;
    Ok(table)
}

fn tail(fields: &TailFields) -> Built {
    let mut table = TableBuilder::new(1, UINT8)?;
    table.set_u32(fields.flag)?;
    Ok(table)
}

fn measurement(fields: &MeasurementFields) -> Built {
    let mut table = TableBuilder::new(1, UINT16)?;
    // A Reading is the bytes of its float32.
    table.set_f32(fields.reading.value)?;
    Ok(table)
}

fn sample(row: &Row) -> Built {
    let fields = SampleFields::from(row);
    let mut table = TableBuilder::new(2, UINT8)?;
    table.set_f32(fields.value)?;
    table.set_table(interval(&fields.interval)?)?;
    Ok(table)
}

fn group(row: &Row) -> Built {
    let fields = GroupFields::from(row);
    let mut table = TableBuilder::new(2, UINT8)?;
    table.set_f64(fields.scale)?;
    table.set_table(measurement(&fields.measurement)?)?;
    Ok(table)
}

fn signed(row: &Row) -> Built {
    let fields = SignedFields::from(row);
    let mut table = TableBuilder::new(3, UINT8)?;
    table.set_i32(fields.x)?;
    table.set_u32(fields.y)?;
    table.set_table(tail(&fields.tail)?)?;
    Ok(table)
}

fn deep(row: &Row) -> Built {
    let fields = DeepFields::from(row);
    let mut middle = TableBuilder::new(2, UINT8)?;
    middle.set_i32(fields.middle.level.0)?;
    middle.set_table(tail(&fields.middle.tail)?)?;

    let mut table = TableBuilder::new(1, UINT8)?;
    table.set_table(middle)?;
    Ok(table)
}

fn wide(row: &Row) -> Built {
    let fields = WideFields::from(row);
    let mut table = TableBuilder::new(2, UINT16)?;
    table.set_table(measurement(&fields.left)?)?;
    table.set_table(measurement(&fields.right)?)?;
    Ok(table)
}

fn kinds(row: &Row) -> Built {
    let fields = KindsFields::from(row);
    let mut table = TableBuilder::new(2, UINT8)?;
    // A Span holds the row's first float32 and uint32 in order.
    table.set_struct(row[..8].to_vec())?;
    table.set_table(measurement(&fields.measurement)?)?;
    Ok(table)
}

fn revised(row: &Row) -> Built {
    let fields = RevisedFields::from(row);
    let mut mode = TableBuilder::new(1, UINT8)?;
    mode.set_i64(fields.mode.mode.0)?;

    let mut table = TableBuilder::new(2, UINT8)?;
    table.set_table(mode)?;
    table.set_table(tail(&fields.tail)?)?;
    Ok(table)
}

/// The tables that `TableBuilder` writes for the rows, with `table`
fn tables(
    rows: &[Row],
    table: fn(&Row) -> Built,
) -> Result<Vec<TableBuilder<'static>>, BuildError> {
    rows.iter().map(table).collect()
}

/// The message that `TableBuilder` writes for the rows, field by field
fn build(rows: &[Row]) -> Result<Vec<u8>, BuildError> {
    let mut batch = TableBuilder::new(7, UINT32)?;
    for table in [sample, group, signed, deep, wide, kinds, revised] {
        batch.set_vector(tables(rows, table)?)?;
    }

    batch.into_bytes()
}

/// The items that `TableBuilder` writes for the rows, one after another, as
/// a message of only their vector holds them after its offset, the vector's
/// count and each item's end
fn items(rows: &[Row], table: fn(&Row) -> Built) -> Result<Vec<u8>, BuildError> {
    let mut message = TableBuilder::new(1, UINT32)?;
    message.set_vector(tables(rows, table)?)?;

    let bytes = message.into_bytes()?;
    Ok(bytes[4 + 4 * (rows.len() + 1)..].to_vec())
}

/// Checks that the `to_bytes()` of each row's fields, of `N` bytes, are the
/// bytes of the item that `TableBuilder` writes for it
fn check_bytes<const N: usize>(
    rows: &[Row],
    table: fn(&Row) -> Built,
    to_bytes: impl Fn(&Row) -> [u8; N],
) -> Result<(), TestCaseError> {
    let written: Vec<u8> = rows.iter().flat_map(to_bytes).collect();
    prop_assert_eq!(written, items(rows, table)?);

    Ok(())
}

/// Checks that the items read back as the values of the rows that they were
/// written from, which `read` and `expected` give with floats as their bits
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

fn read_interval(interval: &generated::Interval) -> Result<(i32, u32), DecodeError> {
    Ok((interval.first()?, interval.last()?))
}

fn reading_bits(table: &generated::Measurement) -> Result<u32, DecodeError> {
    Ok(table.reading()?.value.to_bits())
}

/// Rows of any bytes, and of the bytes that a store of a wrong word or a
/// shift by a wrong count would lose or spread: all ones, and none
fn rows() -> impl Strategy<Value = Vec<Row>> {
    let row = prop_oneof![
        8 => any::<Row>(),
        1 => Just([0xff; 12]),
        1 => Just([0; 12]),
    ];
    vec(row, 0..=9)
}

proptest! {
    #[test]
    fn every_packed_item_writes_the_same_bytes_as_the_builder(rows in rows()) {
        check_bytes(&rows, sample, |row| SampleFields::from(row).to_bytes())?;
        check_bytes(&rows, group, |row| GroupFields::from(row).to_bytes())?;
        check_bytes(&rows, signed, |row| SignedFields::from(row).to_bytes())?;
        check_bytes(&rows, deep, |row| DeepFields::from(row).to_bytes())?;
        check_bytes(&rows, wide, |row| WideFields::from(row).to_bytes())?;
        check_bytes(&rows, kinds, |row| KindsFields::from(row).to_bytes())?;
        check_bytes(&rows, revised, |row| RevisedFields::from(row).to_bytes())?;
    }

    #[test]
    fn every_vector_writes_the_same_bytes_as_the_builder_and_reads_back(rows in rows()) {
        let fields = BatchFields {
            samples: &rows,
            groups: &rows,
            signed: &rows,
            deep: &rows,
            wide: &rows,
            kinds: &rows,
            revised: &rows,
        };
        let bytes = fields.serialize()?;
        prop_assert_eq!(&bytes, &build(&rows)?);

        let batch = Batch::new(&bytes);
        check_items(
            batch.samples()?.iter(),
            &rows,
            |item| Ok((item.value()?.to_bits(), read_interval(&item.interval()?)?)),
            |row| (u32_at(row, 0), (i32_at(row, 4), u32_at(row, 8))),
        )?;
        check_items(
            batch.groups()?.iter(),
            &rows,
            |item| Ok((item.scale()?.to_bits(), reading_bits(&item.measurement()?)?)),
            |row| (u64_at(row, 0), u32_at(row, 8)),
        )?;
        check_items(
            batch.signed()?.iter(),
            &rows,
            |item| Ok((item.x()?, item.y()?, item.tail()?.flag()?)),
            |row| (i32_at(row, 0), u32_at(row, 4), u32_at(row, 8)),
        )?;
        check_items(
            batch.deep()?.iter(),
            &rows,
            |item| {
                let middle = item.middle()?;
                Ok((middle.level()?, middle.tail()?.flag()?))
            },
            |row| (Level(i32_at(row, 0)), u32_at(row, 4)),
        )?;
        check_items(
            batch.wide()?.iter(),
            &rows,
            |item| Ok((reading_bits(&item.left()?)?, reading_bits(&item.right()?)?)),
            |row| (u32_at(row, 0), u32_at(row, 4)),
        )?;
        check_items(
            batch.kinds()?.iter(),
            &rows,
            |item| {
                let span = item.span()?;
                Ok((span.start.to_bits(), span.unit, reading_bits(&item.measurement()?)?))
            },
            |row| (u32_at(row, 0), Unit(u32_at(row, 4)), u32_at(row, 8)),
        )?;
        check_items(
            batch.revised()?.iter(),
            &rows,
            |item| {
                let flag = item.tail()?.map(|tail| tail.flag()).transpose()?;
                Ok((item.mode()?.mode()?, flag))
            },
            |row| (Mode(u64_at(row, 0).cast_signed()), Some(u32_at(row, 8))),
        )?;
    }
}
