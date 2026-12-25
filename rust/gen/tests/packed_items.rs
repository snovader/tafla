//! Fixed items with fields spanning the words that hold their offsets.
//! Compare the whole vector with a builder that writes each field separately.

mod common;

#[allow(dead_code)]
#[path = "packed_items/packed_items.rs"]
mod generated;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use generated::{
    Batch, BatchFields, GroupFields, IntervalFields, MeasurementFields, Reading, Sample,
    SampleFields,
};
use proptest::{collection::vec, prelude::*};
use tafla::{BuildError, OffsetType, TableBuilder, TableLayout};
use tafla_gen::{Options, Target, compile};

#[test]
fn the_item_writers_match_the_generated_code() {
    let files = compile(
        "rust/gen/tests/packed_items.tafla",
        include_str!("packed_items.tafla"),
        Target::Rust,
        &Options::default(),
    )
    .unwrap();

    let directory = Path::new(REPOSITORY).join("rust/gen/tests/packed_items");
    assert_no_differences(&compare_tree(&directory, &files));
}

fn interval(fields: &IntervalFields) -> Result<TableBuilder<'static>, BuildError> {
    let mut table = TableBuilder::new(2, TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8))?;
    table.set_i32(fields.first)?;
    table.set_u32(fields.last)?;
    Ok(table)
}

fn build(rows: &[GroupFields]) -> Result<Vec<u8>, BuildError> {
    let mut samples = Vec::new();
    let mut groups = Vec::new();
    for row in rows {
        let value = row.measurement.reading.value;
        let mut sample =
            TableBuilder::new(2, TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8))?;
        sample.set_f32(value)?;
        sample.set_table(interval(&row.interval)?)?;
        samples.push(sample);

        let mut measurement = TableBuilder::new(1, TableLayout::DEFAULT)?;
        // A Reading holds just the float, with no offset of its own.
        measurement.set_f32(value)?;

        let mut group =
            TableBuilder::new(3, TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16))?;
        group.set_f64(row.scale)?;
        group.set_table(measurement)?;
        group.set_table(interval(&row.interval)?)?;
        groups.push(group);
    }

    let mut batch = TableBuilder::new(2, TableLayout::DEFAULT)?;
    batch.set_vector(samples)?;
    batch.set_vector(groups)?;
    batch.into_bytes()
}

fn check_sample(item: Sample<'_>, fields: &SampleFields) -> Result<(), TestCaseError> {
    prop_assert_eq!(item.value()?.to_bits(), fields.value.to_bits());
    let interval = item.interval()?;
    prop_assert_eq!(interval.first()?, fields.interval.first);
    prop_assert_eq!(interval.last()?, fields.interval.last);
    Ok(())
}

fn groups() -> impl Strategy<Value = GroupFields> {
    let scales = prop_oneof![
        Just((-0.0_f64).to_bits()),
        Just(0x7ff8_0000_0000_1234),
        any::<u64>()
    ];
    let values = prop_oneof![Just((-0.0_f32).to_bits()), Just(0xffc0_1234), any::<u32>()];
    (scales, values, any::<i32>(), any::<u32>()).prop_map(|(scale, value, first, last)| {
        GroupFields {
            scale: f64::from_bits(scale),
            measurement: MeasurementFields {
                reading: Reading {
                    value: f32::from_bits(value),
                },
            },
            interval: IntervalFields { first, last },
        }
    })
}

proptest! {
    #[test]
    fn both_vectors_preserve_every_field_bit(rows in vec(groups(), 0..=32)) {
        let samples: Vec<_> = rows.iter().map(|row| SampleFields {
            value: row.measurement.reading.value, interval: row.interval.clone(),
        }).collect();
        let fields = BatchFields { samples: &samples, groups: &rows };
        let bytes = fields.serialize()?;
        prop_assert_eq!(&bytes, &build(&rows)?);

        let batch = Batch::new(&bytes);
        let items = batch.samples()?;
        let groups = batch.groups()?;
        prop_assert_eq!(items.len(), rows.len());
        prop_assert_eq!(groups.len(), rows.len());
        for (item, sample) in items.iter().zip(&samples) {
            check_sample(item?, sample)?;
        }
        for (group, row) in groups.iter().zip(&rows) {
            let group = group?;
            prop_assert_eq!(group.scale()?.to_bits(), row.scale.to_bits());
            let reading = group.measurement()?.reading()?;
            prop_assert_eq!(reading.value.to_bits(), row.measurement.reading.value.to_bits());
            prop_assert_eq!(group.interval()?.first()?, row.interval.first);
            prop_assert_eq!(group.interval()?.last()?, row.interval.last);
        }
    }
}
