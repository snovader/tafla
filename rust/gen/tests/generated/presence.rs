//! `schemas/presence.tafla`: optional fields, of float16s, arrays of bools
//! and vectors of strings too, which its writers leave out with an offset of
//! 0, and fields that a later version of a message or a later revision of a
//! table appends, which its readers return as `None`, or a scalar's default,
//! from the tables that don't hold them. Its entries in the tables of
//! messages and structs describe such a field as `Value::Absent`, and its
//! own tests read the tables of each first version or revision with the
//! reader of the second, and versions past the largest `i32`.
//! `typescript/core/test/generated/presence.test.ts` checks the generated
//! TypeScript and JavaScript alike.

// The tests nest entries only through records, so their alignments go
// unused, and take the lengths of vectors of them, rather than whether
// they're empty
#[allow(dead_code)]
#[path = "../golden/presence/rust/presence.rs"]
mod generated;

use generated::{
    Detail, DetailFields, DetailV1, DetailV1Fields, Entry, EntryFields, EntryV1, EntryV1Fields,
    EntryV1Vector, EntryVector, Extent, Graded, GradedFields, Interval, IntervalFields, IntervalV1,
    IntervalV1Fields, Level, Measured, MeasuredFields, MeasuredV1, MeasuredV1Fields, Point,
    PointFields, PointV1, PointV1Fields, Record, RecordFields, RecordV1, RecordV1Fields, Sample,
    SampleFields, SampleV1, SampleV1Fields, Wide, WideFields, WideV1, WideV1Fields,
};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use tafla::{Alignment, DecodeError, F16, TableBuilder, TableLayout};

use crate::messages::{Message, Versions};
use crate::structs::{Struct, structure};
use crate::tables::{
    Bits, CASES, Fields, Header, MAX_LENGTH, Value, ViewOrder, bools, defaulted, expected,
    float16_bits, float32s, float64s, integers, optional, placements, string_vector, strings,
    table, vector, view_items,
};

// The defaults that the schema gives the scalars that may be missing, or 0
const FLAG_DEFAULT: bool = true;
const TOTAL_DEFAULT: i64 = -1;
const Z_DEFAULT: f64 = -0.5;
const WEIGHT_DEFAULT: f32 = 0.1;
const COUNT_DEFAULT: u16 = 7;
const LEVEL_DEFAULT: u8 = 2;
const RATIO_DEFAULT: f32 = 1.5;
const WIDE_COUNT_DEFAULT: u32 = 7;

/// The layout of a `Record` and a `Measured`, sized, from their attributes
/// in the schema
const SIZED: TableLayout = TableLayout::DEFAULT.sized();

// The entries of the tables

pub const RECORD: Message<OwnedRecord> = Message {
    name: "Record",
    header: Header::versioned(SIZED, 2),
    versions: Some(Versions {
        first: 1,
        version_of: Record::version_of,
    }),
    fields: &[
        "id", "name", "values", "origin", "flag", "entries", "total", "label", "extent",
    ],
    strategy: || records().boxed(),
    serialize: |record| record.fields().serialize(),
    describe: describe_record,
    read: |bytes, order| Record::new(bytes).map(|record| read_record(&record, order)),
};

pub const RECORD_V1: Message<OwnedRecord> = Message {
    name: "RecordV1",
    header: Header::versioned(SIZED, 1),
    versions: Some(Versions {
        first: 1,
        version_of: RecordV1::version_of,
    }),
    fields: &["id", "name", "values", "origin", "flag", "entries", "total"],
    strategy: || records().boxed(),
    serialize: |record| record.first_version().serialize(),
    describe: describe_record_v1,
    read: |bytes, order| RecordV1::new(bytes).map(|record| read_record_v1(&record, order)),
};

pub const SAMPLE: Message<SampleFields> = Message {
    name: "Sample",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["key", "count"],
    strategy: || {
        (integers(0, u32::MAX), integers(0, u16::MAX))
            .prop_map(|(key, count)| SampleFields { key, count })
            .boxed()
    },
    serialize: SampleFields::serialize,
    describe: |sample| vec![Value::U32(sample.key), Value::U16(sample.count)],
    read: |bytes, _| {
        let sample = Sample::new(bytes);
        let count = sample.count();
        Ok(vec![
            sample.key().map(Value::U32),
            defaulted(
                "count",
                count,
                sample.has_count(),
                COUNT_DEFAULT,
                Value::U16,
            ),
        ])
    },
};

pub const SAMPLE_V1: Message<SampleV1Fields> = Message {
    name: "SampleV1",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["key"],
    strategy: || {
        integers(0, u32::MAX)
            .prop_map(|key| SampleV1Fields { key })
            .boxed()
    },
    serialize: SampleV1Fields::serialize,
    describe: |sample| vec![Value::U32(sample.key)],
    read: |bytes, _| Ok(vec![SampleV1::new(bytes).key().map(Value::U32)]),
};

pub const GRADED: Message<OwnedGraded> = Message {
    name: "Graded",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["grade", "level", "levels", "floor"],
    strategy: || graded().boxed(),
    serialize: |graded| graded.fields().serialize(),
    describe: |graded| {
        vec![
            Value::U8(graded.grade),
            Value::optional(graded.level, |level| Value::U8(level.0)),
            Value::optional(graded.levels.clone(), Value::U8Array),
            Value::U8(graded.floor.0),
        ]
    },
    read: |bytes, _| Ok(read_graded(&Graded::new(bytes))),
};

pub const MEASURED: Message<OwnedMeasured> = Message {
    name: "Measured",
    header: Header::versioned(SIZED, 2),
    versions: Some(Versions {
        first: 1,
        version_of: Measured::version_of,
    }),
    fields: &[
        "id", "ratio", "ratios", "flags", "names", "detail", "tags", "scale",
    ],
    strategy: || measured().boxed(),
    serialize: OwnedMeasured::serialize,
    describe: describe_measured,
    read: |bytes, order| Measured::new(bytes).map(|measured| read_measured(&measured, order)),
};

pub const MEASURED_V1: Message<OwnedMeasured> = Message {
    name: "MeasuredV1",
    header: Header::versioned(SIZED, 1),
    versions: Some(Versions {
        first: 1,
        version_of: MeasuredV1::version_of,
    }),
    fields: &["id", "ratio", "ratios", "flags", "names", "detail"],
    strategy: || measured().boxed(),
    serialize: OwnedMeasured::serialize_first_version,
    describe: describe_measured_v1,
    read: |bytes, order| MeasuredV1::new(bytes).map(|measured| read_measured_v1(&measured, order)),
};

pub const WIDE: Message<OwnedWide> = Message {
    name: "Wide",
    header: Header::versioned(TableLayout::DEFAULT, 4_294_967_295),
    versions: Some(Versions {
        first: 1,
        version_of: Wide::version_of,
    }),
    fields: &["id", "label", "count"],
    strategy: || wides().boxed(),
    serialize: |wide| wide.fields().serialize(),
    describe: |wide| {
        vec![
            Value::U32(wide.id),
            Value::string(&wide.label),
            Value::U32(wide.count),
        ]
    },
    read: |bytes, _| {
        let wide = Wide::new(bytes)?;
        let count = wide.count();
        Ok(vec![
            wide.id().map(Value::U32),
            wide.label()
                .map(|label| Value::optional(label, Value::string)),
            defaulted(
                "count",
                count,
                wide.has_count(),
                WIDE_COUNT_DEFAULT,
                Value::U32,
            ),
        ])
    },
};

pub const WIDE_V1: Message<WideV1Fields> = Message {
    name: "WideV1",
    header: Header::versioned(TableLayout::DEFAULT, 2_147_483_647),
    versions: Some(Versions {
        first: 2_147_483_647,
        version_of: WideV1::version_of,
    }),
    fields: &["id"],
    strategy: || {
        integers(0, u32::MAX)
            .prop_map(|id| WideV1Fields { id })
            .boxed()
    },
    serialize: WideV1Fields::serialize,
    describe: |wide| vec![Value::U32(wide.id)],
    read: |bytes, _| Ok(vec![WideV1::new(bytes)?.id().map(Value::U32)]),
};

pub const INTERVAL: Message<IntervalFields> = Message {
    name: "Interval",
    header: Header::versioned(TableLayout::DEFAULT, 2),
    versions: Some(Versions {
        first: 1,
        version_of: Interval::version_of,
    }),
    fields: &["start", "stop"],
    strategy: || {
        (any::<i32>(), any::<i32>())
            .prop_map(|(start, stop)| IntervalFields { start, stop })
            .boxed()
    },
    serialize: IntervalFields::serialize,
    describe: |interval| vec![Value::I32(interval.start), Value::I32(interval.stop)],
    read: |bytes, _| {
        let interval = Interval::new(bytes)?;
        Ok(vec![
            interval.start().map(Value::I32),
            interval.stop().map(Value::I32),
        ])
    },
};

pub const INTERVAL_V1: Message<IntervalV1Fields> = Message {
    name: "IntervalV1",
    header: Header::versioned(TableLayout::DEFAULT, 1),
    versions: Some(Versions {
        first: 1,
        version_of: IntervalV1::version_of,
    }),
    fields: &["start", "stop"],
    strategy: || {
        (any::<i32>(), any::<i32>())
            .prop_map(|(start, stop)| IntervalV1Fields { start, stop })
            .boxed()
    },
    serialize: IntervalV1Fields::serialize,
    describe: |interval| vec![Value::I32(interval.start), Value::I32(interval.stop)],
    read: |bytes, _| {
        let interval = IntervalV1::new(bytes)?;
        Ok(vec![
            interval.start().map(Value::I32),
            interval.stop().map(Value::I32),
        ])
    },
};

pub const EXTENT: Struct<Extent> =
    structure!(Extent, 8, Alignment::Four, extents(), extent_scalars);

// Records

/// The values of a `Record`'s fields, which `RecordFields` borrows, and
/// `RecordV1Fields` but for those that the second version added
#[derive(Clone, Debug)]
pub struct OwnedRecord {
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
}

/// The values of the fields that both versions of a record hold, with its
/// point and its entries as `point` and `entry` describe them
fn describe_fields_of_both_versions(
    record: &OwnedRecord,
    point: fn(&OwnedPoint) -> Vec<Value>,
    entry: fn(&OwnedEntry) -> Vec<Value>,
) -> Vec<Value> {
    let entries = record.entries.as_deref();

    vec![
        Value::U32(record.id),
        Value::optional(record.name.as_deref(), Value::string),
        Value::optional(record.values.clone(), Value::f64_array),
        Value::optional(record.origin.as_ref(), |origin| Value::Table(point(origin))),
        Value::optional(record.flag, Value::Bool),
        Value::optional(entries, |entries| {
            Value::Vector(entries.iter().map(entry).collect())
        }),
        Value::optional(record.total, Value::I64),
    ]
}

fn describe_record(record: &OwnedRecord) -> Vec<Value> {
    let added = [
        Value::string(&record.label),
        Value::optional(record.extent, |extent| {
            Value::Struct(extent_scalars(extent))
        }),
    ];

    [
        describe_fields_of_both_versions(record, describe_point, describe_entry),
        added.to_vec(),
    ]
    .concat()
}

fn describe_point(point: &OwnedPoint) -> Vec<Value> {
    vec![
        Value::f64(point.x),
        Value::f64(point.y),
        Value::f64(point.z),
        Value::optional(point.label.as_deref(), Value::string),
    ]
}

fn describe_entry(entry: &OwnedEntry) -> Vec<Value> {
    vec![
        Value::U16(entry.key),
        Value::optional(entry.note.as_deref(), Value::string),
        Value::f32(entry.weight),
    ]
}

fn describe_record_v1(record: &OwnedRecord) -> Vec<Value> {
    describe_fields_of_both_versions(record, describe_point_v1, describe_entry_v1)
}

fn describe_point_v1(point: &OwnedPoint) -> Vec<Value> {
    vec![Value::f64(point.x), Value::f64(point.y)]
}

fn describe_entry_v1(entry: &OwnedEntry) -> Vec<Value> {
    vec![
        Value::U16(entry.key),
        Value::optional(entry.note.as_deref(), Value::string),
    ]
}

/// The values of a record of the first version as the reader of the second
/// reads them, which finds the fields that the second version, or the
/// second revision of the point and the entries, added absent
fn describe_record_v1_as_record(record: &OwnedRecord) -> Vec<Value> {
    let point = |point: &OwnedPoint| [describe_point_v1(point), vec![Value::Absent; 2]].concat();
    let entry = |entry: &OwnedEntry| [describe_entry_v1(entry), vec![Value::Absent]].concat();

    [
        describe_fields_of_both_versions(record, point, entry),
        vec![Value::Absent; 2],
    ]
    .concat()
}

fn extent_scalars(extent: Extent) -> Vec<Value> {
    vec![Value::f32(extent.width), Value::f32(extent.height)]
}

/// Reads every field of a record, and of its point and its entries, which
/// it holds in their second revision
fn read_record(record: &Record, order: ViewOrder) -> Fields {
    let (flag, total) = (record.flag(), record.total());
    let entries = |view: EntryVector| {
        let entries: Vec<Entry> = view_items!(view, order)
            .into_iter()
            .collect::<Result<_, _>>()?;
        vector(entries.iter().map(read_entry))
    };

    vec![
        record.id().map(Value::U32),
        record
            .name()
            .map(|name| Value::optional(name, Value::string)),
        record
            .values()
            .map(|values| Value::optional(values, Value::f64_array)),
        record
            .origin()
            .and_then(|origin| optional(origin, |point| table(read_point(&point)))),
        defaulted("flag", flag, record.has_flag(), FLAG_DEFAULT, Value::Bool),
        record.entries().and_then(|view| optional(view, entries)),
        defaulted(
            "total",
            total,
            record.has_total(),
            TOTAL_DEFAULT,
            Value::I64,
        ),
        record
            .label()
            .map(|label| Value::optional(label, Value::string)),
        record
            .extent()
            .map(|extent| Value::optional(extent, |extent| Value::Struct(extent_scalars(extent)))),
    ]
}

fn read_point(point: &Point) -> Fields {
    vec![
        point.x().map(Value::f64),
        point.y().map(Value::f64),
        defaulted("z", point.z(), point.has_z(), Z_DEFAULT, Value::f64),
        point
            .label()
            .map(|label| Value::optional(label, Value::string)),
    ]
}

fn read_entry(entry: &Entry) -> Fields {
    let weight = entry.weight();

    vec![
        entry.key().map(Value::U16),
        entry
            .note()
            .map(|note| Value::optional(note, Value::string)),
        defaulted(
            "weight",
            weight,
            entry.has_weight(),
            WEIGHT_DEFAULT,
            Value::f32,
        ),
    ]
}

/// Reads every field of a record with the reader of the first version,
/// which doesn't know the fields that the second added
fn read_record_v1(record: &RecordV1, order: ViewOrder) -> Fields {
    let (flag, total) = (record.flag(), record.total());
    let entries = |view: EntryV1Vector| {
        let entries: Vec<EntryV1> = view_items!(view, order)
            .into_iter()
            .collect::<Result<_, _>>()?;
        vector(entries.iter().map(read_entry_v1))
    };

    vec![
        record.id().map(Value::U32),
        record
            .name()
            .map(|name| Value::optional(name, Value::string)),
        record
            .values()
            .map(|values| Value::optional(values, Value::f64_array)),
        record
            .origin()
            .and_then(|origin| optional(origin, |point| table(read_point_v1(&point)))),
        defaulted("flag", flag, record.has_flag(), FLAG_DEFAULT, Value::Bool),
        record.entries().and_then(|view| optional(view, entries)),
        defaulted(
            "total",
            total,
            record.has_total(),
            TOTAL_DEFAULT,
            Value::I64,
        ),
    ]
}

fn read_point_v1(point: &PointV1) -> Fields {
    vec![point.x().map(Value::f64), point.y().map(Value::f64)]
}

fn read_entry_v1(entry: &EntryV1) -> Fields {
    vec![
        entry.key().map(Value::U16),
        entry
            .note()
            .map(|note| Value::optional(note, Value::string)),
    ]
}

/// Values of the type, or `None` as often as not
fn optionals<S: Strategy>(values: S) -> impl Strategy<Value = Option<S::Value>> {
    option::weighted(0.5, values)
}

fn entries() -> impl Strategy<Value = OwnedEntry> {
    (integers(0, u16::MAX), optionals(strings()), float32s())
        .prop_map(|(key, note, weight)| OwnedEntry { key, note, weight })
}

fn points() -> impl Strategy<Value = OwnedPoint> {
    (float64s(), float64s(), float64s(), optionals(strings()))
        .prop_map(|(x, y, z, label)| OwnedPoint { x, y, z, label })
}

fn extents() -> impl Strategy<Value = Extent> {
    (float32s(), float32s()).prop_map(|(width, height)| Extent { width, height })
}

fn records() -> impl Strategy<Value = OwnedRecord> {
    (
        (
            integers(0, u32::MAX),
            optionals(strings()),
            optionals(vec(float64s(), 0..=MAX_LENGTH)),
            optionals(points()),
            optionals(any::<bool>()),
        ),
        (
            optionals(vec(entries(), 0..=3)),
            optionals(integers(i64::MIN, i64::MAX)),
            strings(),
            optionals(extents()),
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

// Graded messages

/// The values of a `Graded`'s fields, whose levels `GradedFields` borrows
#[derive(Clone, Debug)]
pub struct OwnedGraded {
    grade: u8,
    level: Option<Level>,
    levels: Option<Vec<u8>>,
    floor: Level,
}

impl OwnedGraded {
    fn fields(&self) -> GradedFields<'_> {
        GradedFields {
            grade: self.grade,
            level: self.level,
            levels: self.levels.as_deref(),
            floor: self.floor,
        }
    }
}

/// Reads each enum as the integer that stores it
fn read_graded(graded: &Graded) -> Fields {
    let level = graded.level().map(|level| level.0);
    let floor = graded.floor().map(|floor| floor.0);

    vec![
        graded.grade().map(Value::U8),
        defaulted("level", level, graded.has_level(), LEVEL_DEFAULT, Value::U8),
        graded
            .levels()
            .map(|levels| Value::optional(levels.map(<[u8]>::to_vec), Value::U8Array)),
        defaulted("floor", floor, graded.has_floor(), 0, Value::U8),
    ]
}

/// Levels of any `uint8`, most of which `Level` doesn't name, and half of
/// the time one that it names
fn levels() -> impl Strategy<Value = Level> {
    prop_oneof![
        integers(0, u8::MAX).prop_map(Level),
        prop::sample::select(vec![Level::LOW, Level::HIGH]),
    ]
}

fn graded() -> impl Strategy<Value = OwnedGraded> {
    let levels_of_bytes = vec(levels().prop_map(|level| level.0), 0..=MAX_LENGTH);

    (
        integers(0, u8::MAX),
        optionals(levels()),
        optionals(levels_of_bytes),
        levels(),
    )
        .prop_map(|(grade, level, levels, floor)| OwnedGraded {
            grade,
            level,
            levels,
            floor,
        })
}

// Measured messages

/// The values of a `Measured`'s fields, which `MeasuredFields` borrows, and
/// `MeasuredV1Fields` but for those that the second version added, of
/// float16s, arrays of bools and vectors of strings that may be missing
#[derive(Clone, Debug)]
pub struct OwnedMeasured {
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

/// The `&str`s of strings, which the fields of a vector of strings borrow
fn strs(strings: &[String]) -> Vec<&str> {
    strings.iter().map(String::as_str).collect()
}

impl OwnedMeasured {
    fn serialize(&self) -> Result<Vec<u8>, tafla::BuildError> {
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
    fn serialize_first_version(&self) -> Result<Vec<u8>, tafla::BuildError> {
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
}

/// The values of the fields that both versions of a measured message hold,
/// with its detail as `detail` describes it
fn describe_fields_of_both_versions_measured(
    measured: &OwnedMeasured,
    detail: fn(&OwnedDetail) -> Vec<Value>,
) -> Vec<Value> {
    vec![
        Value::U32(measured.id),
        Value::optional(measured.ratio, Value::f16),
        Value::optional(measured.ratios.clone(), Value::f16_array),
        Value::optional(measured.flags.clone(), Value::BoolArray),
        Value::optional(measured.names.as_deref(), Value::strings),
        Value::optional(measured.detail.as_ref(), |detail_of| {
            Value::Table(detail(detail_of))
        }),
    ]
}

fn describe_measured(measured: &OwnedMeasured) -> Vec<Value> {
    let added = [Value::strings(&measured.tags), Value::f16(measured.scale)];

    [
        describe_fields_of_both_versions_measured(measured, describe_detail),
        added.to_vec(),
    ]
    .concat()
}

fn describe_detail(detail: &OwnedDetail) -> Vec<Value> {
    vec![
        Value::U8(detail.count),
        Value::optional(detail.names.as_deref(), Value::strings),
        Value::optional(detail.flags.clone(), Value::BoolArray),
        Value::optional(detail.ratio, Value::f16),
    ]
}

fn describe_measured_v1(measured: &OwnedMeasured) -> Vec<Value> {
    describe_fields_of_both_versions_measured(measured, |detail| vec![Value::U8(detail.count)])
}

/// The values of a measured message of the first version as the reader of
/// the second reads them, which finds the fields that the second version,
/// or the second revision of the detail, added absent
fn describe_measured_v1_as_measured(measured: &OwnedMeasured) -> Vec<Value> {
    let detail =
        |detail: &OwnedDetail| [vec![Value::U8(detail.count)], vec![Value::Absent; 3]].concat();

    [
        describe_fields_of_both_versions_measured(measured, detail),
        vec![Value::Absent; 2],
    ]
    .concat()
}

/// The value of a float16 that a getter widened to an `f32`
fn float16(value: f32) -> Value {
    Value::F16(Bits(value))
}

fn read_measured(measured: &Measured, order: ViewOrder) -> Fields {
    let (ratio, scale) = (measured.ratio(), measured.scale());
    let strings = |view| string_vector(view, order);

    vec![
        measured.id().map(Value::U32),
        defaulted("ratio", ratio, measured.has_ratio(), RATIO_DEFAULT, float16),
        measured
            .ratios()
            .map(|ratios| Value::optional(ratios, Value::f16_array)),
        measured
            .flags()
            .map(|flags| Value::optional(flags.map(bools), Value::BoolArray)),
        measured.names().and_then(|names| optional(names, strings)),
        measured
            .detail()
            .and_then(|detail| optional(detail, |detail| table(read_detail(&detail, order)))),
        measured.tags().and_then(|tags| optional(tags, strings)),
        defaulted("scale", scale, measured.has_scale(), 0.0, float16),
    ]
}

fn read_detail(detail: &Detail, order: ViewOrder) -> Fields {
    let ratio = detail.ratio();

    vec![
        detail.count().map(Value::U8),
        detail
            .names()
            .and_then(|names| optional(names, |names| string_vector(names, order))),
        detail
            .flags()
            .map(|flags| Value::optional(flags.map(bools), Value::BoolArray)),
        defaulted("ratio", ratio, detail.has_ratio(), 0.0, float16),
    ]
}

fn read_measured_v1(measured: &MeasuredV1, order: ViewOrder) -> Fields {
    let ratio = measured.ratio();
    let read_detail = |detail: DetailV1| table(vec![detail.count().map(Value::U8)]);

    vec![
        measured.id().map(Value::U32),
        defaulted("ratio", ratio, measured.has_ratio(), RATIO_DEFAULT, float16),
        measured
            .ratios()
            .map(|ratios| Value::optional(ratios, Value::f16_array)),
        measured
            .flags()
            .map(|flags| Value::optional(flags.map(bools), Value::BoolArray)),
        measured
            .names()
            .and_then(|names| optional(names, |names| string_vector(names, order))),
        measured
            .detail()
            .and_then(|detail| optional(detail, read_detail)),
    ]
}

fn string_vectors() -> impl Strategy<Value = Vec<String>> {
    vec(strings(), 0..=MAX_LENGTH)
}

fn details() -> impl Strategy<Value = OwnedDetail> {
    (
        any::<u8>(),
        optionals(string_vectors()),
        optionals(vec(any::<bool>(), 0..=MAX_LENGTH)),
        optionals(float32s()),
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
            optionals(float32s()),
            optionals(vec(float16_bits(), 0..=MAX_LENGTH)),
            optionals(vec(any::<bool>(), 0..=MAX_LENGTH)),
        ),
        (
            optionals(string_vectors()),
            optionals(details()),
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

// Wide messages

/// The values of a `Wide`'s fields, whose label `WideFields` borrows
#[derive(Clone, Debug)]
pub struct OwnedWide {
    id: u32,
    label: String,
    count: u32,
}

impl OwnedWide {
    fn fields(&self) -> WideFields<'_> {
        WideFields {
            id: self.id,
            label: &self.label,
            count: self.count,
        }
    }
}

fn wides() -> impl Strategy<Value = OwnedWide> {
    (integers(0, u32::MAX), strings(), integers(0, u32::MAX))
        .prop_map(|(id, label, count)| OwnedWide { id, label, count })
}

// One version or revision read by the reader of another

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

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
        let read = (RECORD.read)(placed.bytes(), ViewOrder::Iterated);
        prop_assert_eq!(read, Ok(expected(describe_record_v1_as_record(&record))));
        let read = (RECORD_V1.read)(placed.bytes(), ViewOrder::Iterated);
        prop_assert_eq!(read, Ok(expected(describe_record_v1(&record))));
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
        let read = (MEASURED.read)(placed.bytes(), ViewOrder::Iterated);
        prop_assert_eq!(read, Ok(expected(describe_measured_v1_as_measured(&measured))));
        let read = (MEASURED_V1.read)(placed.bytes(), ViewOrder::Iterated);
        prop_assert_eq!(read, Ok(expected(describe_measured_v1(&measured))));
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

    /// A graded message of the first revision, without its floor, which the
    /// schema has no message of, reads the floor as `Level(0)`
    #[test]
    fn a_graded_message_of_the_first_revision_reads_level_0_for_the_floor_that_the_second_appended(
        graded in graded(),
    ) {
        let mut builder = TableBuilder::new(3, TableLayout::DEFAULT)?;
        builder.set_u8(graded.grade)?;
        match graded.level {
            Some(level) => builder.set_u8(level.0)?,
            None => builder.set_absent()?,
        }
        match &graded.levels {
            Some(levels) => builder.set_u8_array(levels)?,
            None => builder.set_absent()?,
        }
        let bytes = builder.to_bytes()?;

        let read = Graded::new(&bytes);
        prop_assert_eq!(read.floor(), Ok(Level(0)));
        prop_assert_eq!(read.has_floor(), Ok(false));
        prop_assert_eq!(read.level(), Ok(graded.level.unwrap_or(Level::HIGH)));
        prop_assert_eq!(read.has_level(), Ok(graded.level.is_some()));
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
}

#[test]
fn an_absent_field_is_written_as_table_builder_set_absent_writes_it() {
    let written = record_of_required_fields(7, "a").fields().serialize();

    let mut builder = TableBuilder::new(9, SIZED.with_version(2)).unwrap();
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
    let mut builder = TableBuilder::new(9, SIZED.with_version(2)).unwrap();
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

/// The constants are the integers that the schema gives the values, and a
/// graded message without its level reads the one that the schema gives
#[test]
fn levels_name_the_integers_that_the_schema_declares_and_the_default() {
    assert_eq!([Level::LOW, Level::HIGH], [Level(0), Level(2)]);

    let fields = GradedFields {
        grade: 1,
        level: None,
        levels: None,
        floor: Level::LOW,
    };
    let bytes = fields.serialize().unwrap();

    let graded = Graded::new(&bytes);
    assert_eq!(
        (graded.level(), graded.has_level()),
        (Ok(Level::HIGH), Ok(false))
    );
    assert_eq!(graded.levels(), Ok(None));
    assert_eq!(
        (graded.floor(), graded.has_floor()),
        (Ok(Level::LOW), Ok(true))
    );
}
