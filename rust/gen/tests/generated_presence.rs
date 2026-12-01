//! The code generated from `schemas/presence.tafla`: optional fields, of
//! float16s, arrays of bools and vectors of strings too, which its writers
//! leave out with an offset of 0, and fields that a later version of a
//! message or a later revision of a table appends, which its readers return
//! as `None`, or a scalar's default, from the tables that don't hold them. It writes the tables that `TableBuilder` writes by hand,
//! reads back what it writes, reads the tables of the first version with the
//! reader of the second, rejects other versions, and reads corrupted and
//! arbitrary bytes as values, `None`, defaults or decode errors without
//! panicking. `typescript/core/test/generated/presence.test.ts` checks the
//! generated TypeScript and JavaScript alike.

// The tests nest points and entries only through records, so their
// alignments and the views' lengths go unused, as does the helper of
// arrays of the struct, which no array holds
#[allow(dead_code)]
#[path = "golden/presence/rust/presence.rs"]
mod presence;
mod tables;

use presence::{
    Detail, DetailFields, DetailV1Fields, Entry, EntryFields, EntryV1, EntryV1Fields, Extent,
    Interval, IntervalFields, IntervalV1Fields, Measured, MeasuredFields, MeasuredV1,
    MeasuredV1Fields, Point, PointFields, PointV1, PointV1Fields, Record, RecordFields, RecordV1,
    RecordV1Fields, Sample, SampleFields, SampleV1, SampleV1Fields, Wide, WideFields, WideV1Fields,
};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use tables::{
    Bits, CASES, MAX_LENGTH, arbitrary_bytes, float32s, float64s, integers, overwrites, placements,
    strings,
};
use tafla::{BuildError, DecodeError, F16, StringVector, TableBuilder, TableLayout};

/// The layout of a `Record`, from its attributes in the schema, and the
/// position of its version, after its length
const RECORD: TableLayout<true> = TableLayout::DEFAULT
    .sized()
    .with_version(Record::FORMAT_VERSION);
const VERSION_AT: usize = 4;

// The defaults that the schema gives the scalars that may be missing
const FLAG_DEFAULT: bool = true;
const TOTAL_DEFAULT: i64 = -1;
const Z_DEFAULT: f64 = -0.5;
const WEIGHT_DEFAULT: f32 = 0.1;
const COUNT_DEFAULT: u16 = 7;
const RATIO_DEFAULT: f32 = 1.5;

/// The values of a `Record`'s fields, which `RecordFields` borrows
#[derive(Clone, Debug)]
struct OwnedRecord {
    id: u32,
    name: Option<String>,
    values: Option<Vec<f64>>,
    origin: Option<OwnedPoint>,
    flag: Option<bool>,
    entries: Option<Vec<OwnedEntry>>,
    total: Option<i64>,
    label: String,
    extent: Option<Extent>,
}

/// The values of a `Point`'s fields, which `PointFields` borrows
#[derive(Clone, Debug)]
struct OwnedPoint {
    x: f64,
    y: f64,
    z: f64,
    label: Option<String>,
}

impl OwnedPoint {
    fn fields(&self) -> PointFields<'_> {
        PointFields {
            x: self.x,
            y: self.y,
            z: self.z,
            label: self.label.as_deref(),
        }
    }
}

/// The values of an `Entry`'s fields, whose references convert into the
/// fields that a vector of entries writes, as its items of any type do
#[derive(Clone, Debug)]
struct OwnedEntry {
    key: u16,
    note: Option<String>,
    weight: f32,
}

impl<'a> From<&'a OwnedEntry> for EntryFields<'a> {
    fn from(entry: &'a OwnedEntry) -> Self {
        EntryFields {
            key: entry.key,
            note: entry.note.as_deref(),
            weight: entry.weight,
        }
    }
}

/// The first revision of an entry, without its weight
impl<'a> From<&'a OwnedEntry> for EntryV1Fields<'a> {
    fn from(entry: &'a OwnedEntry) -> Self {
        EntryV1Fields {
            key: entry.key,
            note: entry.note.as_deref(),
        }
    }
}

impl OwnedRecord {
    fn fields(&self) -> RecordFields<'_, OwnedEntry> {
        RecordFields {
            id: self.id,
            name: self.name.as_deref(),
            values: self.values.as_deref(),
            origin: self.origin.as_ref().map(OwnedPoint::fields),
            flag: self.flag,
            entries: self.entries.as_deref(),
            total: self.total,
            label: &self.label,
            extent: self.extent,
        }
    }

    /// The fields of the first version, without those that the second added
    fn first_version(&self) -> RecordV1Fields<'_, OwnedEntry> {
        let origin = self.origin.as_ref();

        RecordV1Fields {
            id: self.id,
            name: self.name.as_deref(),
            values: self.values.as_deref(),
            origin: origin.map(|origin| PointV1Fields {
                x: origin.x,
                y: origin.y,
            }),
            flag: self.flag,
            entries: self.entries.as_deref(),
            total: self.total,
        }
    }

    /// The record as a reader of its version reads it: absent fields `None`,
    /// and each absent scalar its default
    fn expected(&self) -> ReadRecord {
        let origin = self.origin.as_ref();
        let entry = |entry: &OwnedEntry| ReadEntry {
            key: entry.key,
            note: entry.note.clone(),
            weight: Some((Bits(entry.weight), true)),
        };

        ReadRecord {
            origin: origin.map(|origin| ReadPoint {
                x: Bits(origin.x),
                y: Bits(origin.y),
                z: Some((Bits(origin.z), true)),
                label: origin.label.clone(),
            }),
            entries: self
                .entries
                .as_ref()
                .map(|entries| entries.iter().map(entry).collect()),
            label: Some(self.label.clone()),
            extent: self
                .extent
                .map(|extent| (Bits(extent.width), Bits(extent.height))),
            ..self.expected_of_first_version()
        }
    }

    /// The fields of the first version, as a reader of either version reads
    /// them from a table of the first, with the fields that the second
    /// version, or the second revision of a nested table, added `None` or
    /// their defaults
    fn expected_of_first_version(&self) -> ReadRecord {
        let origin = self.origin.as_ref();
        let entry = |entry: &OwnedEntry| ReadEntry {
            key: entry.key,
            note: entry.note.clone(),
            weight: Some((Bits(WEIGHT_DEFAULT), false)),
        };

        ReadRecord {
            id: self.id,
            name: self.name.clone(),
            values: self
                .values
                .as_ref()
                .map(|values| values.iter().copied().map(Bits).collect()),
            origin: origin.map(|origin| ReadPoint {
                x: Bits(origin.x),
                y: Bits(origin.y),
                z: Some((Bits(Z_DEFAULT), false)),
                label: None,
            }),
            flag: self.flag.map_or((FLAG_DEFAULT, false), |flag| (flag, true)),
            entries: self
                .entries
                .as_ref()
                .map(|entries| entries.iter().map(entry).collect()),
            total: self
                .total
                .map_or((TOTAL_DEFAULT, false), |total| (total, true)),
            label: None,
            extent: None,
        }
    }

    /// Writes the record by hand with `TableBuilder`, as the generated code
    /// writes it, setting each field that it leaves out absent
    fn build(&self) -> Result<Vec<u8>, BuildError> {
        let mut builder = TableBuilder::new(9, RECORD)?;
        builder.set_u32(self.id)?;
        match &self.name {
            Some(name) => builder.set_str(name.as_str())?,
            None => builder.set_absent()?,
        }
        match &self.values {
            Some(values) => builder.set_f64_array(values)?,
            None => builder.set_absent()?,
        }
        match &self.origin {
            Some(origin) => builder.set_table_with(4, |point| {
                point.set_f64(origin.x)?;
                point.set_f64(origin.y)?;
                point.set_f64(origin.z)?;
                match &origin.label {
                    Some(label) => point.set_str(label.as_str()),
                    None => point.set_absent(),
                }
            })?,
            None => builder.set_absent()?,
        }
        match self.flag {
            Some(flag) => builder.set_u8(u8::from(flag))?,
            None => builder.set_absent()?,
        }
        match &self.entries {
            Some(entries) => builder.set_vector_with(entries.len(), 3, |index, item| {
                let entry = &entries[index];
                item.set_u16(entry.key)?;
                match &entry.note {
                    Some(note) => item.set_str(note.as_str())?,
                    None => item.set_absent()?,
                }
                item.set_f32(entry.weight)
            })?,
            None => builder.set_absent()?,
        }
        match self.total {
            Some(total) => builder.set_i64(total)?,
            None => builder.set_absent()?,
        }
        builder.set_str(self.label.as_str())?;
        match self.extent {
            Some(extent) => builder.set_struct(extent.to_bytes().to_vec())?,
            None => builder.set_absent()?,
        }

        builder.to_bytes()
    }
}

/// A record as its getters read it, every field of it and of the tables in
/// it: `None` for each field that it doesn't hold but a scalar, which reads
/// as its getter's value and whether `has_<field>()` finds it. A field that
/// a reader doesn't know is `None` too.
#[derive(Debug, PartialEq)]
struct ReadRecord {
    id: u32,
    name: Option<String>,
    values: Option<Vec<Bits<f64>>>,
    origin: Option<ReadPoint>,
    flag: (bool, bool),
    entries: Option<Vec<ReadEntry>>,
    total: (i64, bool),
    label: Option<String>,
    extent: Option<(Bits<f32>, Bits<f32>)>,
}

impl ReadRecord {
    /// The record as the reader of the first version reads it, which knows
    /// none of the fields that the second version, or the second revision
    /// of a nested table, added
    fn of_first_reader(mut self) -> Self {
        if let Some(point) = &mut self.origin {
            point.z = None;
            point.label = None;
        }
        for entry in self.entries.iter_mut().flatten() {
            entry.weight = None;
        }

        self
    }
}

#[derive(Debug, PartialEq)]
struct ReadPoint {
    x: Bits<f64>,
    y: Bits<f64>,
    z: Option<(Bits<f64>, bool)>,
    label: Option<String>,
}

#[derive(Debug, PartialEq)]
struct ReadEntry {
    key: u16,
    note: Option<String>,
    weight: Option<(Bits<f32>, bool)>,
}

/// Reads every field of a record of the second version through its getters,
/// and each item of its vector both from iterating and by index
fn read_record(record: &Record<'_>) -> Result<ReadRecord, DecodeError> {
    let entries = match record.entries()? {
        Some(entries) => {
            let mut read = Vec::with_capacity(entries.len());
            for (index, entry) in entries.iter().enumerate() {
                let entry = read_entry(&entry?)?;
                let by_index = entries.get(index).expect("an item within the count");
                assert_eq!(read_entry(&by_index?)?, entry);
                read.push(entry);
            }
            assert!(entries.get(entries.len()).is_none());
            Some(read)
        }
        None => None,
    };

    Ok(ReadRecord {
        id: record.id()?,
        name: record.name()?.map(str::to_owned),
        values: record
            .values()?
            .map(|values| values.iter().map(Bits).collect()),
        origin: record
            .origin()?
            .map(|point| read_point(&point))
            .transpose()?,
        flag: (record.flag()?, record.has_flag()?),
        entries,
        total: (record.total()?, record.has_total()?),
        label: record.label()?.map(str::to_owned),
        extent: record
            .extent()?
            .map(|extent| (Bits(extent.width), Bits(extent.height))),
    })
}

fn read_point(point: &Point<'_>) -> Result<ReadPoint, DecodeError> {
    Ok(ReadPoint {
        x: Bits(point.x()?),
        y: Bits(point.y()?),
        z: Some((Bits(point.z()?), point.has_z()?)),
        label: point.label()?.map(str::to_owned),
    })
}

fn read_entry(entry: &Entry<'_>) -> Result<ReadEntry, DecodeError> {
    Ok(ReadEntry {
        key: entry.key()?,
        note: entry.note()?.map(str::to_owned),
        weight: Some((Bits(entry.weight()?), entry.has_weight()?)),
    })
}

/// Reads every field of a record of the first version with the reader of
/// the first version, which doesn't know the fields that the second added
fn read_record_v1(record: &RecordV1<'_>) -> Result<ReadRecord, DecodeError> {
    let read_point = |point: PointV1<'_>| {
        Ok::<_, DecodeError>(ReadPoint {
            x: Bits(point.x()?),
            y: Bits(point.y()?),
            z: None,
            label: None,
        })
    };
    let read_entry = |entry: Result<EntryV1<'_>, DecodeError>| {
        let entry = entry?;
        Ok(ReadEntry {
            key: entry.key()?,
            note: entry.note()?.map(str::to_owned),
            weight: None,
        })
    };

    Ok(ReadRecord {
        id: record.id()?,
        name: record.name()?.map(str::to_owned),
        values: record
            .values()?
            .map(|values| values.iter().map(Bits).collect()),
        origin: record.origin()?.map(read_point).transpose()?,
        flag: (record.flag()?, record.has_flag()?),
        entries: record
            .entries()?
            .map(|entries| entries.iter().map(read_entry).collect())
            .transpose()?,
        total: (record.total()?, record.has_total()?),
        label: None,
        extent: None,
    })
}

/// Calls every getter of a record, of its point and of each of its entries,
/// whatever the others return, and returns what each returned
fn every_getter(record: &Record<'_>) -> Vec<Result<String, DecodeError>> {
    let mut reads = vec![
        record.id().map(|id| format!("{id}")),
        record.name().map(|name| format!("{name:?}")),
        record
            .values()
            .map(|values| format!("{:?}", values.map(|values| values.to_vec()))),
        record.flag().map(|flag| format!("{flag}")),
        record.has_flag().map(|has| format!("{has}")),
        record.total().map(|total| format!("{total}")),
        record.has_total().map(|has| format!("{has}")),
        record.label().map(|label| format!("{label:?}")),
        record.extent().map(|extent| format!("{extent:?}")),
    ];

    if let Ok(Some(point)) = record.origin() {
        reads.extend([
            point.x().map(|x| format!("{:?}", Bits(x))),
            point.y().map(|y| format!("{:?}", Bits(y))),
            point.z().map(|z| format!("{:?}", Bits(z))),
            point.has_z().map(|has| format!("{has}")),
            point.label().map(|label| format!("{label:?}")),
        ]);
    }

    if let Ok(Some(entries)) = record.entries() {
        for entry in entries.iter() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    reads.push(Err(error));
                    continue;
                }
            };
            reads.extend([
                entry.key().map(|key| format!("{key}")),
                entry.note().map(|note| format!("{note:?}")),
                entry.weight().map(|weight| format!("{:?}", Bits(weight))),
                entry.has_weight().map(|has| format!("{has}")),
            ]);
        }
    }

    reads
}

/// Values of the type, or `None` as often as not
fn optional<S: Strategy>(values: S) -> impl Strategy<Value = Option<S::Value>> {
    option::weighted(0.5, values)
}

fn entries() -> impl Strategy<Value = OwnedEntry> {
    (integers(0, u16::MAX), optional(strings()), float32s())
        .prop_map(|(key, note, weight)| OwnedEntry { key, note, weight })
}

fn points() -> impl Strategy<Value = OwnedPoint> {
    (float64s(), float64s(), float64s(), optional(strings()))
        .prop_map(|(x, y, z, label)| OwnedPoint { x, y, z, label })
}

fn records() -> impl Strategy<Value = OwnedRecord> {
    let extents = (float32s(), float32s()).prop_map(|(width, height)| Extent { width, height });

    (
        (
            integers(0, u32::MAX),
            optional(strings()),
            optional(vec(float64s(), 0..=MAX_LENGTH)),
            optional(points()),
            optional(any::<bool>()),
        ),
        (
            optional(vec(entries(), 0..=3)),
            optional(integers(i64::MIN, i64::MAX)),
            strings(),
            optional(extents),
        ),
    )
        .prop_map(
            |((id, name, values, origin, flag), (entries, total, label, extent))| OwnedRecord {
                id,
                name,
                values,
                origin,
                flag,
                entries,
                total,
                label,
                extent,
            },
        )
}

/// A record with only its required fields
fn record_of_required_fields(id: u32, label: &str) -> OwnedRecord {
    OwnedRecord {
        id,
        name: None,
        values: None,
        origin: None,
        flag: None,
        entries: None,
        total: None,
        label: label.to_owned(),
        extent: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    fn optional_fields_read_back_as_written_or_as_none_or_their_defaults_wherever_the_bytes_lie(
        record in records(),
        placement in placements(),
    ) {
        let bytes = record.fields().serialize()?;
        let placed = placement.place(&bytes);

        let read = read_record(&Record::new(placed.bytes())?);
        prop_assert_eq!(read, Ok(record.expected()));
    }

    #[test]
    fn absent_fields_are_written_as_table_builder_sets_them_absent(record in records()) {
        prop_assert_eq!(record.fields().serialize(), record.build());
    }

    /// The fields that the second version, and the second revisions of the
    /// point and the entries, added are `None` or their defaults
    #[test]
    fn a_record_of_the_first_version_reads_with_the_fields_of_the_second_missing(
        record in records(),
        placement in placements(),
    ) {
        let bytes = record.first_version().serialize()?;
        let placed = placement.place(&bytes);

        prop_assert_eq!(Record::version_of(placed.bytes()), Ok(1));
        let read = read_record(&Record::new(placed.bytes())?);
        prop_assert_eq!(read, Ok(record.expected_of_first_version()));
        let read = read_record_v1(&RecordV1::new(placed.bytes())?);
        prop_assert_eq!(read, Ok(record.expected_of_first_version().of_first_reader()));
    }

    #[test]
    fn a_record_of_a_version_before_the_first_or_after_its_own_is_rejected(
        record in records(),
        version in prop_oneof![0..=3_u32, any::<u32>()],
    ) {
        let mut bytes = record.fields().serialize()?;
        bytes[VERSION_AT..VERSION_AT + 4].copy_from_slice(&version.to_le_bytes());

        prop_assert_eq!(Record::version_of(&bytes), Ok(version));
        let read = Record::new(&bytes);
        if (Record::FIRST_VERSION..=Record::FORMAT_VERSION).contains(&version) {
            prop_assert!(read.is_ok());
        } else {
            let error = DecodeError::VersionOutsideRange { version, first: 1, last: 2 };
            prop_assert_eq!(read.map(|_| ()), Err(error));
        }
    }

    /// A message without a version finds the field that its second revision
    /// appended from its first field's offset, and a reader of the first
    /// revision reads its fields from a table of the second
    #[test]
    fn a_sample_of_the_first_revision_reads_the_default_for_the_field_that_the_second_appended(
        key in integers(0, u32::MAX),
        count in integers(0, u16::MAX),
    ) {
        let first = SampleV1Fields { key }.serialize()?;
        let second = SampleFields { key, count }.serialize()?;

        let sample = Sample::new(&first);
        prop_assert_eq!(sample.key(), Ok(key));
        prop_assert_eq!(sample.count(), Ok(COUNT_DEFAULT));
        prop_assert_eq!(sample.has_count(), Ok(false));

        let sample = Sample::new(&second);
        prop_assert_eq!(sample.count(), Ok(count));
        prop_assert_eq!(sample.has_count(), Ok(true));
        prop_assert_eq!(SampleV1::new(&second).key(), Ok(key));
    }

    /// A message whose versions lie past the largest 32-bit signed integer
    /// compares them to find the fields that a later version added
    #[test]
    fn a_wide_message_compares_versions_past_the_largest_i32(
        id in integers(0, u32::MAX),
        label in any::<String>(),
        count in integers(0, u32::MAX),
    ) {
        let earlier = WideV1Fields { id }.serialize()?;
        let later = WideFields { id, label: &label, count }.serialize()?;

        prop_assert_eq!(Wide::version_of(&earlier), Ok(2_147_483_647));
        let wide = Wide::new(&earlier)?;
        prop_assert_eq!(wide.id(), Ok(id));
        prop_assert_eq!(wide.label(), Ok(None));
        prop_assert_eq!(wide.count(), Ok(7));
        prop_assert_eq!(wide.has_count(), Ok(false));

        prop_assert_eq!(Wide::version_of(&later), Ok(4_294_967_295));
        let wide = Wide::new(&later)?;
        prop_assert_eq!(wide.label(), Ok(Some(label.as_str())));
        prop_assert_eq!(wide.count(), Ok(count));
        prop_assert_eq!(wide.has_count(), Ok(true));
    }

    /// A message whose fields both of its versions hold reads either, which
    /// its reader checks without holding the version
    #[test]
    fn an_interval_reads_either_version_and_rejects_every_other(
        start in any::<i32>(),
        stop in any::<i32>(),
    ) {
        let first = IntervalV1Fields { start, stop }.serialize()?;
        let interval = Interval::new(&first)?;
        prop_assert_eq!(interval.start(), Ok(start));
        prop_assert_eq!(interval.stop(), Ok(stop));

        for version in [0, 1, 2, 3, u32::MAX] {
            let mut bytes = IntervalFields { start, stop }.serialize()?;
            bytes[..4].copy_from_slice(&version.to_le_bytes());

            let read = Interval::new(&bytes);
            if version == 1 || version == 2 {
                prop_assert_eq!(read?.stop(), Ok(stop));
            } else {
                let error = DecodeError::VersionOutsideRange { version, first: 1, last: 2 };
                prop_assert_eq!(read.map(|_| ()), Err(error));
            }
        }
    }

    /// Overwritten and cut bytes read as values, `None`, defaults or decode
    /// errors, alike wherever they lie
    #[test]
    fn corrupted_records_read_as_values_none_defaults_or_decode_errors(
        record in records(),
        overwrites in vec(overwrites(), 1..=3),
        cut in any::<prop::sample::Index>(),
        placements in (placements(), placements()),
    ) {
        let mut bytes = record.fields().serialize()?;
        for overwrite in overwrites {
            bytes = overwrite.apply(&bytes);
        }
        bytes.truncate(cut.index(bytes.len() + 1));

        let (first, second) = (placements.0.place(&bytes), placements.1.place(&bytes));
        let read = |bytes| Record::new(bytes).map(|record| every_getter(&record));
        prop_assert_eq!(read(first.bytes()), read(second.bytes()));
    }

    /// Arbitrary bytes, with a version that the reader reads in their slot,
    /// read as a record, and without a version as a sample, as values,
    /// `None`, defaults or decode errors
    #[test]
    fn arbitrary_bytes_read_as_values_none_defaults_or_decode_errors(
        bytes in arbitrary_bytes(),
        version in 1..=2_u32,
    ) {
        let header = tables::Header::versioned(TableLayout::DEFAULT.sized(), version);
        let versioned = header.write_version(&bytes);
        if let Ok(record) = Record::new(&versioned) {
            every_getter(&record);
        }

        let sample = Sample::new(&bytes);
        let _ = (sample.key(), sample.count(), sample.has_count());
    }
}

#[test]
fn an_absent_field_is_written_as_table_builder_set_absent_writes_it() {
    let written = record_of_required_fields(7, "a").fields().serialize();

    let mut builder = TableBuilder::new(9, RECORD).unwrap();
    builder.set_u32(7).unwrap();
    for _ in 1..7 {
        builder.set_absent().unwrap();
    }
    builder.set_str("a").unwrap();
    builder.set_absent().unwrap();

    assert_eq!(written, builder.to_bytes());
}

#[test]
fn a_reader_of_one_version_rejects_the_others() {
    let bytes = record_of_required_fields(1, "")
        .fields()
        .serialize()
        .unwrap();

    let error = DecodeError::UnsupportedVersion {
        version: 2,
        supported: 1,
    };
    assert_eq!(RecordV1::new(&bytes).map(|_| ()), Err(error));
    assert_eq!(RecordV1::version_of(&bytes), Ok(2));
}

/// A field whose offset is 0 reads as absent, and a field that a later
/// revision appended reads as missing when its offset lies in the padding
/// before the table's first value, which is 0
#[test]
fn a_field_of_a_later_revision_is_missing_where_its_offset_reads_as_0() {
    // A Sample of the first revision whose first value lies after 4 bytes of
    // zeros, where the offset of the field of the second revision would be
    let bytes = [8, 0, 0, 0, 0, 0, 0, 0, 42, 0, 0, 0];

    let sample = Sample::new(&bytes);
    assert_eq!(sample.key(), Ok(42));
    assert_eq!(sample.count(), Ok(COUNT_DEFAULT));
    assert_eq!(sample.has_count(), Ok(false));
}

/// A nested table's field that a later revision appended, whose offset is 0
/// from the table's start, reads as missing, as it would in the padding
/// before the table's first value
#[test]
fn a_field_of_a_later_revision_is_missing_from_a_nested_table_where_its_offset_is_0() {
    let mut builder = TableBuilder::new(9, RECORD).unwrap();
    builder.set_u32(1).unwrap();
    builder.set_absent().unwrap();
    builder.set_absent().unwrap();
    builder
        .set_table_with(4, |point| {
            point.set_f64(2.0)?;
            point.set_f64(3.0)?;
            point.set_absent()?;
            point.set_absent()
        })
        .unwrap();
    builder.set_absent().unwrap();
    builder
        .set_vector_with(1, 3, |_, entry| {
            entry.set_u16(4)?;
            entry.set_absent()?;
            entry.set_absent()
        })
        .unwrap();
    builder.set_absent().unwrap();
    builder.set_str("").unwrap();
    builder.set_absent().unwrap();
    let bytes = builder.to_bytes().unwrap();

    let record = Record::new(&bytes).unwrap();
    let point = record.origin().unwrap().unwrap();
    assert_eq!((point.z(), point.has_z()), (Ok(Z_DEFAULT), Ok(false)));
    assert_eq!(point.label(), Ok(None));
    let entry = record.entries().unwrap().unwrap().get(0).unwrap().unwrap();
    assert_eq!(
        (entry.weight(), entry.has_weight()),
        (Ok(WEIGHT_DEFAULT), Ok(false))
    );
}

/// The values of a `Measured`'s fields, which `MeasuredFields` borrows, of
/// float16s, arrays of bools and vectors of strings that may be missing
#[derive(Clone, Debug)]
struct OwnedMeasured {
    id: u32,
    ratio: Option<f32>,
    ratios: Option<Vec<F16>>,
    flags: Option<Vec<bool>>,
    names: Option<Vec<String>>,
    detail: Option<OwnedDetail>,
    tags: Vec<String>,
    scale: f32,
}

/// The values of a `Detail`'s fields, whose second revision appended all but
/// `count`
#[derive(Clone, Debug)]
struct OwnedDetail {
    count: u8,
    names: Option<Vec<String>>,
    flags: Option<Vec<bool>>,
    ratio: Option<f32>,
}

/// What the getters of a `Measured` read: the float16s by their bits, as
/// float32s or as the arrays' elements, and an array of bools as its bytes
#[derive(Debug, PartialEq)]
struct ReadMeasured {
    id: u32,
    ratio: (Bits<f32>, bool),
    ratios: Option<Vec<u16>>,
    flags: Option<Vec<u8>>,
    names: Option<Vec<String>>,
    detail: Option<ReadDetail>,
    tags: Option<Vec<String>>,
    scale: (Bits<f32>, bool),
}

#[derive(Debug, PartialEq)]
struct ReadDetail {
    count: u8,
    names: Option<Vec<String>>,
    flags: Option<Vec<u8>>,
    ratio: (Bits<f32>, bool),
}

/// The `&str`s of strings, which the fields of a vector of strings borrow
fn strs(strings: &[String]) -> Vec<&str> {
    strings.iter().map(String::as_str).collect()
}

/// A float32 written as a float16 and widened again: rounded to the nearest,
/// and a NaN to the quiet NaN of its sign
fn as_float16(value: f32) -> Bits<f32> {
    Bits(F16::from_f32(value).to_f32())
}

/// The bytes of an array of bools: 1 for true and 0 for false
fn bool_bytes(flags: &[bool]) -> Vec<u8> {
    flags.iter().map(|&flag| u8::from(flag)).collect()
}

fn read_strings(strings: StringVector<'_>) -> Result<Vec<String>, DecodeError> {
    Ok(strings.to_vec()?.into_iter().map(str::to_owned).collect())
}

impl OwnedMeasured {
    fn serialize(&self) -> Result<Vec<u8>, BuildError> {
        let names = self.names.as_deref().map(strs);
        let tags = strs(&self.tags);
        let detail = self.detail.as_ref();
        let detail_names = detail.and_then(|detail| detail.names.as_deref().map(strs));

        MeasuredFields {
            id: self.id,
            ratio: self.ratio,
            ratios: self.ratios.as_deref(),
            flags: self.flags.as_deref(),
            names: names.as_deref(),
            detail: detail.map(|detail| DetailFields {
                count: detail.count,
                names: detail_names.as_deref(),
                flags: detail.flags.as_deref(),
                ratio: detail.ratio,
            }),
            tags: &tags,
            scale: self.scale,
        }
        .serialize()
    }

    /// The first version's fields, which lack the second's, and a detail
    /// of the first revision
    fn serialize_first_version(&self) -> Result<Vec<u8>, BuildError> {
        let names = self.names.as_deref().map(strs);

        MeasuredV1Fields {
            id: self.id,
            ratio: self.ratio,
            ratios: self.ratios.as_deref(),
            flags: self.flags.as_deref(),
            names: names.as_deref(),
            detail: self.detail.as_ref().map(|detail| DetailV1Fields {
                count: detail.count,
            }),
        }
        .serialize()
    }

    /// What the reader of the second version reads from the bytes that
    /// `serialize()` writes
    fn expected(&self) -> ReadMeasured {
        ReadMeasured {
            id: self.id,
            ratio: self.ratio.map_or((Bits(RATIO_DEFAULT), false), |ratio| {
                (as_float16(ratio), true)
            }),
            ratios: self
                .ratios
                .as_ref()
                .map(|ratios| ratios.iter().map(|ratio| ratio.to_bits()).collect()),
            flags: self.flags.as_deref().map(bool_bytes),
            names: self.names.clone(),
            detail: self.detail.as_ref().map(|detail| ReadDetail {
                count: detail.count,
                names: detail.names.clone(),
                flags: detail.flags.as_deref().map(bool_bytes),
                ratio: detail
                    .ratio
                    .map_or((Bits(0.0), false), |ratio| (as_float16(ratio), true)),
            }),
            tags: Some(self.tags.clone()),
            scale: (as_float16(self.scale), true),
        }
    }

    /// What it reads from the bytes that `serialize_first_version()` writes,
    /// in which the second version's fields and the second revision's of
    /// the detail are missing
    fn expected_of_first_version(&self) -> ReadMeasured {
        let mut expected = self.expected();
        expected.tags = None;
        expected.scale = (Bits(0.0), false);
        if let Some(detail) = &mut expected.detail {
            detail.names = None;
            detail.flags = None;
            detail.ratio = (Bits(0.0), false);
        }
        expected
    }
}

fn read_measured(measured: &Measured<'_>) -> Result<ReadMeasured, DecodeError> {
    let detail = match measured.detail()? {
        Some(detail) => Some(read_detail(&detail)?),
        None => None,
    };

    Ok(ReadMeasured {
        id: measured.id()?,
        ratio: (Bits(measured.ratio()?), measured.has_ratio()?),
        ratios: measured
            .ratios()?
            .map(|ratios| ratios.iter().map(F16::to_bits).collect()),
        flags: measured.flags()?.map(<[u8]>::to_vec),
        names: measured.names()?.map(read_strings).transpose()?,
        detail,
        tags: measured.tags()?.map(read_strings).transpose()?,
        scale: (Bits(measured.scale()?), measured.has_scale()?),
    })
}

fn read_detail(detail: &Detail<'_>) -> Result<ReadDetail, DecodeError> {
    Ok(ReadDetail {
        count: detail.count()?,
        names: detail.names()?.map(read_strings).transpose()?,
        flags: detail.flags()?.map(<[u8]>::to_vec),
        ratio: (Bits(detail.ratio()?), detail.has_ratio()?),
    })
}

/// Float16s of any bits, NaNs with any payload too, which arrays of them
/// hold as they are
fn float16s() -> impl Strategy<Value = F16> {
    any::<u16>().prop_map(F16::from_bits)
}

fn string_vectors() -> impl Strategy<Value = Vec<String>> {
    vec(strings(), 0..=MAX_LENGTH)
}

fn details() -> impl Strategy<Value = OwnedDetail> {
    (
        any::<u8>(),
        optional(string_vectors()),
        optional(vec(any::<bool>(), 0..=MAX_LENGTH)),
        optional(float32s()),
    )
        .prop_map(|(count, names, flags, ratio)| OwnedDetail {
            count,
            names,
            flags,
            ratio,
        })
}

fn measured() -> impl Strategy<Value = OwnedMeasured> {
    (
        (
            integers(0, u32::MAX),
            optional(float32s()),
            optional(vec(float16s(), 0..=MAX_LENGTH)),
            optional(vec(any::<bool>(), 0..=MAX_LENGTH)),
        ),
        (
            optional(string_vectors()),
            optional(details()),
            string_vectors(),
            float32s(),
        ),
    )
        .prop_map(
            |((id, ratio, ratios, flags), (names, detail, tags, scale))| OwnedMeasured {
                id,
                ratio,
                ratios,
                flags,
                names,
                detail,
                tags,
                scale,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    /// Optional float16s, arrays of float16s and of bools, vectors of
    /// strings and a table of them read back as written, or as `None` or a
    /// float16's default where they're absent
    #[test]
    fn optional_float16s_bools_and_strings_read_back_as_written_or_as_none_or_their_defaults(
        measured in measured(),
        placement in placements(),
    ) {
        let bytes = measured.serialize()?;
        let placed = placement.place(&bytes);

        let read = read_measured(&Measured::new(placed.bytes())?);
        prop_assert_eq!(read, Ok(measured.expected()));
    }

    /// The vector of strings and the float16 that the second version added,
    /// and those that the second revision of the detail added, are `None`
    /// or 0
    #[test]
    fn a_measured_message_of_the_first_version_reads_with_the_fields_of_the_second_missing(
        measured in measured(),
        placement in placements(),
    ) {
        let bytes = measured.serialize_first_version()?;
        let placed = placement.place(&bytes);

        prop_assert_eq!(Measured::version_of(placed.bytes()), Ok(1));
        let read = read_measured(&Measured::new(placed.bytes())?);
        prop_assert_eq!(read, Ok(measured.expected_of_first_version()));

        let first = MeasuredV1::new(placed.bytes())?;
        prop_assert_eq!(first.id(), Ok(measured.id));
        prop_assert_eq!(
            first.detail()?.map(|detail| detail.count()),
            measured.detail.as_ref().map(|detail| Ok(detail.count))
        );
    }
}
