//! Checks that every codec reads back exactly what it wrote of every workload,
//! so that the benchmarks can't time a broken codec

use tafla::{BuildError, OffsetType, TableBuilder, TableLayout};
use tafla_benchmarks::check;
use tafla_benchmarks::codec::{Error, Workload};
use tafla_benchmarks::codecs::{InPlace, LeBytes, Tafla, TaflaGen};
use tafla_benchmarks::item_access::{self, ItemBytes};
use tafla_benchmarks::string_workloads::{StringsShape, string_workloads};
use tafla_benchmarks::workloads::{
    self, DOCUMENT_ROWS, DocumentShape, Item, LIST_ITEMS, ListShape, NarrowListShape, RECORD,
    RecordShape, SAMPLE, SampleShape, Shape, StructsShape,
};
use tafla_benchmarks::{
    for_each_codec, for_each_item_access, for_each_nested_write, narrow_items, sized_items,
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
