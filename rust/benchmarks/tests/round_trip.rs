//! Checks that every codec reads back exactly what it wrote of every workload,
//! so that the benchmarks can't time a broken codec

use std::borrow::Cow;
use std::ops::Range;

use tafla::{Alignment, BuildError, OffsetType, TableBuilder, TableLayout};
use tafla_benchmarks::check;
use tafla_benchmarks::codec::{Error, Workload};
use tafla_benchmarks::codecs::{InPlace, LeBytes, Tafla, TaflaGen};
use tafla_benchmarks::item_access::{self, ItemBytes};
use tafla_benchmarks::packed_items::{
    self, ITEMS, ItemCodec, Large, Packed, large_items, small_items,
};
use tafla_benchmarks::series::{self, SeriesVector};
use tafla_benchmarks::string_workloads::{StringsShape, string_workloads};
use tafla_benchmarks::workloads::{
    self, AlignedSeriesListShape, DOCUMENT_ROWS, DocumentShape, Item, LIST_ITEMS, ListShape,
    NarrowListShape, RECORD, RecordShape, SAMPLE, SampleShape, Series, SeriesListShape, Shape,
    StructsShape,
};
use tafla_benchmarks::{
    for_each_codec, for_each_item_access, for_each_item_codec, for_each_nested_write, narrow_items,
    sized_items,
};

#[test]
fn every_codec_reads_back_the_record() -> Result<(), Error> {
    for_each_codec!(|codec| check::round_trip::<RecordShape, _>(codec, &RECORD)?);
    Ok(())
}

#[test]
fn every_codec_reads_back_the_documents() -> Result<(), Error> {
    for rows in DOCUMENT_ROWS {
        let document = workloads::document(rows);
        for_each_codec!(|codec| check::round_trip::<DocumentShape, _>(codec, &document)?);
    }

    Ok(())
}

#[test]
fn every_codec_sums_a_column_of_the_documents() -> Result<(), Error> {
    for rows in DOCUMENT_ROWS {
        let document = workloads::document(rows);
        for_each_codec!(|codec| check::sum_a(codec, &document)?);
    }

    Ok(())
}

#[test]
fn every_codec_reads_back_the_vector_of_nested_tables() -> Result<(), Error> {
    let list = workloads::list(LIST_ITEMS);
    for_each_codec!(|codec| check::round_trip::<ListShape, _>(codec, &list)?);

    Ok(())
}

#[test]
fn generated_code_reads_back_the_vector_of_nested_tables_with_narrow_offsets() -> Result<(), Error>
{
    let list = workloads::list(LIST_ITEMS);
    check::round_trip::<NarrowListShape, _>(TaflaGen, &list)?;

    let bytes = narrow_items::write(&list)?;
    narrow_items::check(&list, &bytes)
}

/// The generated code writes the items whole, at lengths that the schema
/// fixes: the bytes are those of builders of the tables' offset types, a
/// count and 100 ends of two bytes each, and 100 items of 16 bytes
#[test]
fn generated_code_writes_the_builders_table_of_narrow_offsets() -> Result<(), Error> {
    let list = workloads::list(LIST_ITEMS);
    let generated = narrow_items::write(&list)?;

    let items = list.items.iter().map(narrow_item);
    let items = items.collect::<Result<Vec<_>, _>>()?;
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);
    let mut builder = TableBuilder::new(1, layout)?;
    builder.set_vector(items)?;

    assert_eq!(generated.len(), 2 + 2 + 2 * LIST_ITEMS + 16 * LIST_ITEMS);
    assert_eq!(generated, builder.to_bytes()?);
    Ok(())
}

fn narrow_item(item: &Item) -> Result<TableBuilder<'static>, BuildError> {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);

    let mut pair = TableBuilder::new(2, layout)?;
    pair.set_f32(item.first)?;
    pair.set_f32(item.second)?;

    let mut table = TableBuilder::new(2, layout)?;
    table.set_f32(item.value)?;
    table.set_table(pair)?;

    Ok(table)
}

/// The suite of packed items: the generated code with packing and without
/// it reads back the items of 16 and of 32 bytes, in the same bytes
#[test]
fn packed_and_unpacked_code_read_back_the_items_in_the_same_bytes() -> Result<(), Error> {
    let count = u16::try_from(ITEMS)?;
    let small = small_items(count);
    let large = large_items(count);
    for_each_item_codec!(|codec, _name| packed_items::check(codec, &small, &large)?);

    Ok(())
}

/// The items of 32 bytes are those of builders of the tables' offset types,
/// after a count and 100 ends of four bytes each. The items of 16 bytes are
/// the items of narrow offsets above.
#[test]
fn packed_code_writes_the_builders_items_of_32_bytes() -> Result<(), Error> {
    let large = large_items(u16::try_from(ITEMS)?);
    let generated = Packed.serialize_large(&large)?;

    let items = large.iter().map(large_item);
    let items = items.collect::<Result<Vec<_>, _>>()?;
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
    builder.set_vector(items)?;

    assert_eq!(generated.len(), 4 + 4 + 4 * ITEMS + 32 * ITEMS);
    assert_eq!(generated, builder.to_bytes()?);
    Ok(())
}

fn large_item(item: &Large) -> Result<TableBuilder<'static>, BuildError> {
    let mut measurement = TableBuilder::new(1, TableLayout::DEFAULT)?;
    // The struct of a float32 is the float32's bytes
    measurement.set_f32(item.value)?;

    let mut interval =
        TableBuilder::new(2, TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8))?;
    interval.set_i32(item.first)?;
    interval.set_u32(item.last)?;

    let mut table =
        TableBuilder::new(3, TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16))?;
    table.set_f64(item.scale)?;
    table.set_table(measurement)?;
    table.set_table(interval)?;

    Ok(table)
}

#[test]
fn generated_code_reads_back_the_vectors_of_series_and_sums_their_arrays() -> Result<(), Error> {
    let list = workloads::series_list(LIST_ITEMS);

    check::round_trip::<SeriesListShape, _>(TaflaGen, &list)?;
    let bytes = SeriesListShape::write(&list)?;
    series::check::<SeriesListShape>(&list, &bytes)?;
    assert_eq!(
        SeriesListShape::last_series(&bytes)?.to_bits(),
        1591_f64.to_bits()
    );
    assert_eq!(
        SeriesListShape::every_series(&bytes)?.to_bits(),
        79_900_f64.to_bits()
    );

    check::round_trip::<AlignedSeriesListShape, _>(TaflaGen, &list)?;
    let bytes = AlignedSeriesListShape::write(&list)?;
    series::check::<AlignedSeriesListShape>(&list, &bytes)
}

/// The bytes that every language's suite writes: the vector's offset, its
/// count and 100 ends, and 100 series of 81 bytes, which the aligned vector
/// pads to 88 each but for the last. `TableBuilder` writes the same bytes,
/// with `set_vector()` and with `set_vector_aligned()`.
#[test]
fn generated_code_writes_the_builders_vectors_of_series() -> Result<(), Error> {
    let list = workloads::series_list(LIST_ITEMS);
    let items = || {
        list.series
            .iter()
            .map(series_table)
            .collect::<Result<Vec<_>, _>>()
    };

    let unaligned = SeriesListShape::write(&list)?;
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
    builder.set_vector(items()?)?;
    assert_eq!(unaligned.len(), 4 + 4 + 4 * LIST_ITEMS + 81 * LIST_ITEMS);
    assert_eq!(unaligned.len(), 8508);
    assert_eq!(unaligned, builder.to_bytes()?);

    let aligned = AlignedSeriesListShape::write(&list)?;
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
    builder.set_vector_aligned(items()?, Alignment::Eight)?;
    assert_eq!(
        aligned.len(),
        4 + 4 + 4 * LIST_ITEMS + 88 * (LIST_ITEMS - 1) + 81
    );
    assert_eq!(aligned.len(), 9201);
    assert_eq!(aligned, builder.to_bytes()?);

    Ok(())
}

fn series_table<'a>(series: &'a Series<'_>) -> Result<TableBuilder<'a>, BuildError> {
    let mut table = TableBuilder::new(2, TableLayout::DEFAULT)?;
    table.set_f64_array(&*series.values)?;
    table.set_u8(series.id)?;

    Ok(table)
}

/// What the aligned vector is for: in bytes that start at a multiple of 8
/// in memory, every series' array is read in place, where the vector
/// without padding leaves one in eight aligned, those of the series whose
/// index is a multiple of 8, since each is 81 bytes after the one before
#[test]
#[cfg(target_endian = "little")]
fn only_the_aligned_vector_borrows_every_array_from_aligned_bytes() -> Result<(), Error> {
    let list = workloads::series_list(LIST_ITEMS);
    let borrowed = |series: &Series<'_>| matches!(series.values, Cow::Borrowed(_));

    let written = AlignedSeriesListShape::write(&list)?;
    let (backing, range) = aligned_to_8(&written);
    let bytes = &backing[range];
    let aligned = <TaflaGen as Workload<AlignedSeriesListShape>>::deserialize(TaflaGen, bytes)?;
    assert!(aligned.series.iter().all(borrowed));

    let written = SeriesListShape::write(&list)?;
    let (backing, range) = aligned_to_8(&written);
    let bytes = &backing[range];
    let unaligned = <TaflaGen as Workload<SeriesListShape>>::deserialize(TaflaGen, bytes)?;
    let in_place: Vec<_> = unaligned
        .series
        .iter()
        .filter(|series| borrowed(series))
        .map(|series| series.id)
        .collect();
    assert_eq!(in_place, (0..100).step_by(8).collect::<Vec<u8>>());

    Ok(())
}

/// A buffer that holds a copy of `bytes`, and where in it: at a multiple
/// of 8 in memory
fn aligned_to_8(bytes: &[u8]) -> (Vec<u8>, Range<usize>) {
    let mut backing = vec![0; bytes.len() + 8];
    let start = backing.as_ptr().align_offset(8);
    let range = start..start + bytes.len();
    backing[range.clone()].copy_from_slice(bytes);

    (backing, range)
}

#[test]
fn every_codec_reads_back_the_array_of_structs() -> Result<(), Error> {
    let list = workloads::list(LIST_ITEMS);
    for_each_codec!(|codec| check::round_trip::<StructsShape, _>(codec, &list)?);

    Ok(())
}

#[test]
fn every_codec_reads_back_the_fixed_size_record() -> Result<(), Error> {
    for_each_codec!(|codec| check::round_trip::<SampleShape, _>(codec, &SAMPLE)?);
    check::round_trip::<SampleShape, _>(LeBytes, &SAMPLE)
}

#[test]
fn every_codec_reads_back_every_shape_of_strings() -> Result<(), Error> {
    for workload in string_workloads() {
        let input = workload.input();
        for_each_codec!(|codec| check::round_trip::<StringsShape, _>(codec, &input)?);
    }

    Ok(())
}

#[test]
fn every_access_sums_the_last_item_and_every_item() -> Result<(), Error> {
    let list = workloads::list(LIST_ITEMS);
    let bytes = ItemBytes::write(&list)?;
    for_each_item_access!(|access, _name| item_access::check(access, &list, &bytes)?);

    Ok(())
}

#[test]
fn every_sized_item_reads_back_as_a_table_of_its_own() -> Result<(), Error> {
    let list = workloads::list(LIST_ITEMS);
    let bytes = sized_items::write(&list)?;

    sized_items::check(&list, &bytes)
}

#[test]
fn every_nested_write_writes_the_bytes_in_place_and_reads_them_back() -> Result<(), Error> {
    for rows in DOCUMENT_ROWS {
        let document = workloads::document(rows);
        for_each_nested_write!(|codec| {
            check::same_bytes::<DocumentShape, _, _>(InPlace, codec, &document)?;
            check::round_trip::<DocumentShape, _>(codec, &document)?;
        });
    }

    let list = workloads::list(LIST_ITEMS);
    for_each_nested_write!(|codec| {
        check::same_bytes::<ListShape, _, _>(InPlace, codec, &list)?;
        check::round_trip::<ListShape, _>(codec, &list)?;
    });

    Ok(())
}

#[test]
fn generated_code_writes_the_builders_tables() -> Result<(), Error> {
    let list = workloads::list(LIST_ITEMS);

    assert_same_bytes::<RecordShape>(&RECORD)?;
    for rows in DOCUMENT_ROWS {
        assert_same_bytes::<DocumentShape>(&workloads::document(rows))?;
    }
    assert_same_bytes::<ListShape>(&list)?;
    assert_same_bytes::<StructsShape>(&list)?;
    assert_same_bytes::<SampleShape>(&SAMPLE)?;
    for workload in string_workloads() {
        assert_same_bytes::<StringsShape>(&workload.input())?;
    }

    Ok(())
}

fn assert_same_bytes<S: Shape>(input: &S::Value<'_>) -> Result<(), Error>
where
    Tafla: Workload<S>,
    TaflaGen: Workload<S>,
{
    let built = Tafla.serialize(input)?;
    let generated = TaflaGen.serialize(input)?;

    assert_eq!(generated.as_ref(), built.as_ref(), "the {}", S::NAME);
    Ok(())
}
