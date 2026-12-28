// The codec uses a part of the generated code. tafla-gen's tests check its
// code with clippy's pedantic lints, and this crate's nursery lints suggest
// otherwise, such as `map_or()` for a `match` of an `Option`.
#[allow(dead_code, clippy::nursery)]
#[path = "tafla_gen/workloads.rs"]
mod generated;

// The code that tafla-gen generates from `strings.tafla`, the strings
// comparison's schema, which lies apart from the workloads' code since each
// directory holds one schema's generated code and nothing else
#[allow(clippy::nursery)]
#[path = "tafla_gen_strings/strings.rs"]
mod strings;

use std::borrow::Cow;

use tafla::DecodeError;

use self::generated::{
    AlignedSeriesListFields, ColumnsFields, DocumentFields, ItemFields, ItemList, ItemListFields,
    NarrowItemFields, NarrowItemList, NarrowItemListFields, NarrowPairFields, PairFields,
    RecordFields, SeriesFields, SeriesListFields, SeriesVector, Triple, Triples, TriplesFields,
};
use self::strings::StringsFields;
use crate::codec::{Codec, DocumentWorkload, Error, Workload};
use crate::item_access::{ItemAccess, no_items, sum_item};
use crate::string_workloads::{COUNT, Strings, StringsShape};
use crate::workloads::{
    AlignedSeriesListShape, Document, DocumentShape, Item, List, ListShape, NarrowListShape,
    Record, RecordShape, Sample, SampleShape, Series, SeriesList, SeriesListShape, StructsShape,
    sum_column, sum_values,
};

/// The code that tafla-gen generates from `workloads.tafla`.
///
/// It writes each message's table in one call with a `TableSizer` and a
/// `TableWriter`, rather than nesting `TableBuilder`s, and reads it with the
/// generated getters, which borrow strings and arrays as the `Tafla` codec
/// does.
///
/// The generated code writes from structs of each table's fields, which
/// borrow strings and arrays. Its vector and array of structs take the
/// workload's items as they are, as an application writes its own types,
/// and convert each into the item's fields or struct as they write it. The
/// generated getters of the vector and of the array of structs return views,
/// whose `iter()` `deserialize()` reads into the workload's items.
#[derive(Clone, Copy, Debug)]
pub struct TaflaGen;

impl Codec for TaflaGen {
    const NAME: &'static str = "tafla-gen";
}

impl Workload<RecordShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &Record<'_>) -> Result<Vec<u8>, Error> {
        let fields = RecordFields {
            x: input.x,
            y: input.y,
            id: input.id,
            name: input.name.as_ref(),
        };

        Ok(fields.serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Record<'_>, Error> {
        let record = generated::Record::new(bytes);

        Ok(Record {
            x: record.x()?,
            y: record.y()?,
            id: record.id()?,
            name: Cow::Borrowed(record.name()?),
        })
    }
}

impl Workload<DocumentShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &Document<'_>) -> Result<Vec<u8>, Error> {
        let columns = ColumnsFields {
            base: input.base,
            keys: input.keys.as_ref(),
            a: input.a.as_ref(),
            b: input.b.as_ref(),
        };
        let fields = DocumentFields {
            x: input.x,
            y: input.y,
            name: input.name.as_ref(),
            columns,
        };

        Ok(fields.serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Document<'_>, Error> {
        let document = generated::Document::new(bytes)?;
        let columns = document.columns()?;

        Ok(Document {
            x: document.x()?,
            y: document.y()?,
            name: Cow::Borrowed(document.name()?),
            base: columns.base()?,
            keys: columns.keys()?.to_cow(),
            a: columns.a()?.to_cow(),
            b: columns.b()?.to_cow(),
        })
    }
}

impl DocumentWorkload for TaflaGen {
    fn sum_a(self, bytes: &[u8]) -> Result<f64, Error> {
        let a = generated::Document::new(bytes)?.columns()?.a()?;

        Ok(sum_column(a.iter()))
    }
}

impl Workload<ListShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &List) -> Result<Vec<u8>, Error> {
        Ok(ItemListFields {
            items: &input.items,
        }
        .serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
        let tables = ItemList::new(bytes).items()?;

        let mut items = Vec::with_capacity(tables.len());
        for item in tables.iter() {
            let item = item?;
            let pair = item.pair()?;
            items.push(Item {
                value: item.value()?,
                first: pair.first()?,
                second: pair.second()?,
            });
        }

        Ok(List { items })
    }
}

/// The vector's items in tables of `uint8` offsets, in a table of `uint16`
/// offsets, which only the generated code writes. Its views read each item
/// within the item's end, since its offset type isn't the vector's table's.
impl Workload<NarrowListShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &List) -> Result<Vec<u8>, Error> {
        Ok(NarrowItemListFields {
            items: &input.items,
        }
        .serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
        let tables = NarrowItemList::new(bytes).items()?;

        let mut items = Vec::with_capacity(tables.len());
        for item in tables.iter() {
            let item = item?;
            let pair = item.pair()?;
            items.push(Item {
                value: item.value()?,
                first: pair.first()?,
                second: pair.second()?,
            });
        }

        Ok(List { items })
    }
}

/// The vector of series whose items follow one another without padding,
/// which only the generated code writes. An array that lands unaligned in
/// the bytes is copied.
impl Workload<SeriesListShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &SeriesList<'_>) -> Result<Vec<u8>, Error> {
        Ok(SeriesListFields {
            series: &input.series,
        }
        .serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<SeriesList<'_>, Error> {
        Ok(read_series(generated::SeriesList::new(bytes).series()?)?)
    }
}

/// The same series in the vector that the schema declares `(aligned)`,
/// whose items each start at a multiple of 8, so that every array is
/// borrowed from bytes that are aligned in memory
impl Workload<AlignedSeriesListShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &SeriesList<'_>) -> Result<Vec<u8>, Error> {
        Ok(AlignedSeriesListFields {
            series: &input.series,
        }
        .serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<SeriesList<'_>, Error> {
        let list = generated::AlignedSeriesList::new(bytes);

        Ok(read_series(list.series()?)?)
    }
}

impl Workload<StructsShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &List) -> Result<Vec<u8>, Error> {
        Ok(TriplesFields {
            items: &input.items,
        }
        .serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
        let items = Triples::new(bytes)
            .items()?
            .iter()
            .map(item_of_triple)
            .collect();

        Ok(List { items })
    }
}

impl Workload<SampleShape> for TaflaGen {
    type Bytes = [u8; generated::Sample::SIZE];

    fn serialize(self, input: &Sample) -> Result<[u8; generated::Sample::SIZE], Error> {
        let sample = generated::Sample {
            key: input.key,
            a: input.a,
            b: input.b,
        };

        Ok(sample.to_bytes())
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Sample, Error> {
        let sample = generated::Sample::read(bytes)?;

        Ok(Sample {
            key: sample.key,
            a: sample.a,
            b: sample.b,
        })
    }
}

/// The table of 16 string fields that the `Tafla` codec writes, whose
/// generated fields borrow the strings, and whose getters read each string
/// with `get_str()`
impl Workload<StringsShape> for TaflaGen {
    type Bytes = Vec<u8>;

    fn serialize(self, input: &Strings<'_>) -> Result<Vec<u8>, Error> {
        let strings: [&str; COUNT] = input.items.each_ref().map(AsRef::as_ref);
        let [
            s0,
            s1,
            s2,
            s3,
            s4,
            s5,
            s6,
            s7,
            s8,
            s9,
            s10,
            s11,
            s12,
            s13,
            s14,
            s15,
        ] = strings;

        let fields = StringsFields {
            s0,
            s1,
            s2,
            s3,
            s4,
            s5,
            s6,
            s7,
            s8,
            s9,
            s10,
            s11,
            s12,
            s13,
            s14,
            s15,
        };

        Ok(fields.serialize()?)
    }

    fn deserialize(self, bytes: &[u8]) -> Result<Strings<'_>, Error> {
        let table = strings::Strings::new(bytes);

        Ok(Strings {
            items: [
                Cow::Borrowed(table.s0()?),
                Cow::Borrowed(table.s1()?),
                Cow::Borrowed(table.s2()?),
                Cow::Borrowed(table.s3()?),
                Cow::Borrowed(table.s4()?),
                Cow::Borrowed(table.s5()?),
                Cow::Borrowed(table.s6()?),
                Cow::Borrowed(table.s7()?),
                Cow::Borrowed(table.s8()?),
                Cow::Borrowed(table.s9()?),
                Cow::Borrowed(table.s10()?),
                Cow::Borrowed(table.s11()?),
                Cow::Borrowed(table.s12()?),
                Cow::Borrowed(table.s13()?),
                Cow::Borrowed(table.s14()?),
                Cow::Borrowed(table.s15()?),
            ],
        })
    }
}

/// The views that the generated getters return, which read each item when
/// it's asked for
impl ItemAccess for TaflaGen {
    const NAME: &'static str = "tafla-gen";

    fn last_table(self, bytes: &[u8]) -> Result<f64, Error> {
        let items = ItemList::new(bytes).items()?;
        let last = items.len().checked_sub(1).ok_or_else(no_items)?;

        Ok(sum_table(&items.get(last).ok_or_else(no_items)??)?)
    }

    fn every_table(self, bytes: &[u8]) -> Result<f64, Error> {
        let items = ItemList::new(bytes).items()?;

        let mut sum = 0.0;
        for item in items.iter() {
            sum += sum_table(&item?)?;
        }

        Ok(sum)
    }

    fn last_struct(self, bytes: &[u8]) -> Result<f64, Error> {
        let triples = Triples::new(bytes).items()?;
        let last = triples.len().checked_sub(1).ok_or_else(no_items)?;

        Ok(sum_triple(triples.get(last).ok_or_else(no_items)?))
    }

    fn every_struct(self, bytes: &[u8]) -> Result<f64, Error> {
        let triples = Triples::new(bytes).items()?;

        Ok(triples
            .iter()
            .map(sum_triple)
            .fold(0.0, |sum, item| sum + item))
    }
}

/// The views of the vector of narrow offsets, which `narrow_items` times
impl TaflaGen {
    /// Sums the last item of the vector of nested tables of narrow offsets
    ///
    /// # Errors
    ///
    /// A decode error, or an error if the vector is empty.
    pub fn last_narrow_table(self, bytes: &[u8]) -> Result<f64, Error> {
        let items = NarrowItemList::new(bytes).items()?;
        let last = items.len().checked_sub(1).ok_or_else(no_items)?;

        Ok(sum_narrow_table(&items.get(last).ok_or_else(no_items)??)?)
    }

    /// Sums every item of the vector of nested tables of narrow offsets, in
    /// order
    ///
    /// # Errors
    ///
    /// A decode error.
    pub fn every_narrow_table(self, bytes: &[u8]) -> Result<f64, Error> {
        let items = NarrowItemList::new(bytes).items()?;

        let mut sum = 0.0;
        for item in items.iter() {
            sum += sum_narrow_table(&item?)?;
        }

        Ok(sum)
    }
}

/// The views of the vectors of series, which `series` times
impl TaflaGen {
    /// Sums the array of the last series of the vector without padding
    ///
    /// # Errors
    ///
    /// A decode error, or an error if the vector is empty.
    pub fn last_series(self, bytes: &[u8]) -> Result<f64, Error> {
        sum_last_series(generated::SeriesList::new(bytes).series()?)
    }

    /// Sums the arrays of every series of the vector without padding, in
    /// order
    ///
    /// # Errors
    ///
    /// A decode error.
    pub fn every_series(self, bytes: &[u8]) -> Result<f64, Error> {
        Ok(sum_every_series(
            generated::SeriesList::new(bytes).series()?,
        )?)
    }

    /// Sums the array of the last series of the aligned vector
    ///
    /// # Errors
    ///
    /// A decode error, or an error if the vector is empty.
    pub fn last_aligned_series(self, bytes: &[u8]) -> Result<f64, Error> {
        sum_last_series(generated::AlignedSeriesList::new(bytes).series()?)
    }

    /// Sums the arrays of every series of the aligned vector, in order
    ///
    /// # Errors
    ///
    /// A decode error.
    pub fn every_aligned_series(self, bytes: &[u8]) -> Result<f64, Error> {
        let list = generated::AlignedSeriesList::new(bytes);

        Ok(sum_every_series(list.series()?)?)
    }
}

/// Reads every field of every series. An array is borrowed from the bytes
/// where it lies aligned in memory, and copied otherwise, as
/// `ArrayView::to_cow()` returns it.
fn read_series(view: SeriesVector<'_>) -> Result<SeriesList<'_>, DecodeError> {
    let mut series = Vec::with_capacity(view.len());
    for item in view.iter() {
        let item = item?;
        series.push(Series {
            values: item.values()?.to_cow(),
            id: item.id()?,
        });
    }

    Ok(SeriesList { series })
}

/// Sums the last series' array, as the slice that its getter's view
/// returns: the bytes themselves where they lie aligned, and a copy
/// otherwise
fn sum_last_series(view: SeriesVector<'_>) -> Result<f64, Error> {
    let last = view.len().checked_sub(1).ok_or_else(no_items)?;
    let series = view.get(last).ok_or_else(no_items)??;

    Ok(sum_values(&series.values()?.to_cow()))
}

/// Sums every series' array, each as [`sum_last_series()`] sums the last
fn sum_every_series(view: SeriesVector<'_>) -> Result<f64, DecodeError> {
    let mut sum = 0.0;
    for series in view.iter() {
        sum += sum_values(&series?.values()?.to_cow());
    }

    Ok(sum)
}

/// Sums an item of the vector, with the decode error that the hand-written
/// `Tafla` returns from its own
fn sum_table(item: &generated::Item<'_>) -> Result<f64, DecodeError> {
    let pair = item.pair()?;

    Ok(sum_item(item.value()?, pair.first()?, pair.second()?))
}

fn sum_narrow_table(item: &generated::NarrowItem<'_>) -> Result<f64, DecodeError> {
    let pair = item.pair()?;

    Ok(sum_item(item.value()?, pair.first()?, pair.second()?))
}

fn sum_triple(triple: Triple) -> f64 {
    sum_item(triple.value, triple.first, triple.second)
}

/// A workload's item, as the vector's generated fields hold it
impl From<&Item> for ItemFields {
    fn from(item: &Item) -> Self {
        Self {
            value: item.value,
            pair: PairFields {
                first: item.first,
                second: item.second,
            },
        }
    }
}

/// A workload's item, as the generated fields of the vector of narrow
/// offsets hold it
impl From<&Item> for NarrowItemFields {
    fn from(item: &Item) -> Self {
        Self {
            value: item.value,
            pair: NarrowPairFields {
                first: item.first,
                second: item.second,
            },
        }
    }
}

/// A workload's series, as the generated fields of either vector of series
/// borrow it
impl<'a> From<&'a Series<'_>> for SeriesFields<'a> {
    fn from(series: &'a Series<'_>) -> Self {
        Self {
            values: &series.values,
            id: series.id,
        }
    }
}

/// A workload's item, as the array's generated struct holds it
impl From<&Item> for Triple {
    fn from(item: &Item) -> Self {
        Self {
            value: item.value,
            first: item.first,
            second: item.second,
        }
    }
}

const fn item_of_triple(triple: Triple) -> Item {
    Item {
        value: triple.value,
        first: triple.first,
        second: triple.second,
    }
}
