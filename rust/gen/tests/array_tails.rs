//! The code that tafla-gen generates from `go/tests/array_tails.tafla` for
//! each target that shares the schema, Go and Rust, whose writers lay out a
//! nested table that ends in arrays of numbers themselves, where the schema
//! fixes the padding before each array, and the Rust of it run. The Go tests
//! run the Go of it.

mod common;
mod tables;

// The tests write and read every field, leaving the views' other accessors
#[allow(dead_code)]
#[path = "array_tails/array_tails.rs"]
mod generated;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use generated::{
    FlaggedFields, Kind, Marks, MarksFields, Position, RangeFields, RisingFields, Series,
    SeriesFields, SummaryFields, Trace, TraceFields,
};
use proptest::{collection::vec, prelude::*};
use tables::{
    Bits, CASES, Fields, Header, Value, ViewOrder, arrays, bools, build, expected, float16_bits,
    float16s, float32s, float64s, integers, strings, table, to_vec, vector, view_items,
};
use tafla::{BuildError, F16, OffsetType, TableLayout};
use tafla_gen::{Options, Target, compile};

/// The directory of each target's generated code, from the root of the
/// repository
const TARGETS: [(Target, &str); 2] = [
    (Target::Go, "go/tests/arraytails"),
    (Target::Rust, "rust/gen/tests/array_tails"),
];

#[test]
fn the_writers_of_each_target_match_the_generated_code() {
    let path = "go/tests/array_tails.tafla";
    let source = include_str!("../../../go/tests/array_tails.tafla");
    let mut differences = Vec::new();

    for (target, directory) in TARGETS {
        let files = compile(path, source, target, &Options::default()).unwrap();
        differences.extend(compare_tree(&Path::new(REPOSITORY).join(directory), &files));
    }

    assert_no_differences(&differences);
}

/// A float16 before the arrays is converted by the runtime's `F16`, which no
/// other field of the schema names
#[test]
fn the_rust_of_a_float16_before_the_arrays_imports_its_type() {
    let source = "table Data { ratio: float16; bytes: [uint8]; } message Top { data: Data; }";
    let files = compile("top.tafla", source, Target::Rust, &Options::default()).unwrap();

    let code = &files[0].contents;
    assert!(code.contains("F16::f32_to_le_bytes(self.ratio)"), "{code}");
    assert!(code.contains("DecodeError, F16, TableLayout,"), "{code}");
}

/// The elements of a table's arrays, of each type that the schema has, for
/// the tables to borrow
#[derive(Clone, Debug, Default)]
struct Arrays {
    int64s: Vec<i64>,
    uint64s: Vec<u64>,
    float64s: Vec<f64>,
    uint32s: Vec<u32>,
    float32s: Vec<f32>,
    float16s: Vec<F16>,
    int16s: Vec<i16>,
    uint16s: Vec<u16>,
    int8s: Vec<i8>,
    uint8s: Vec<u8>,
    bools: Vec<bool>,
}

/// Arrays of lengths of their own, empty too
fn any_arrays() -> impl Strategy<Value = Arrays> {
    let eights = (
        arrays(integers(i64::MIN, i64::MAX)),
        arrays(integers(0, u64::MAX)),
        arrays(float64s()),
    );
    let fours = (arrays(integers(0, u32::MAX)), arrays(float32s()));
    let twos = (
        arrays(float16_bits()),
        arrays(integers(i16::MIN, i16::MAX)),
        arrays(integers(0, u16::MAX)),
    );
    let ones = (
        arrays(integers(i8::MIN, i8::MAX)),
        arrays(any::<u8>()),
        arrays(any::<bool>()),
    );

    (eights, fours, twos, ones).prop_map(|(eights, fours, twos, ones)| Arrays {
        int64s: eights.0,
        uint64s: eights.1,
        float64s: eights.2,
        uint32s: fours.0,
        float32s: fours.1,
        float16s: twos.0,
        int16s: twos.1,
        uint16s: twos.2,
        int8s: ones.0,
        uint8s: ones.1,
        bools: ones.2,
    })
}

/// The scalars of the tables, each of which takes those of its types
#[derive(Clone, Copy, Debug, Default)]
struct Scalars {
    uint8: u8,
    uint16: u16,
    uint32: u32,
    float16s: (f32, f32),
    float32s: (f32, f32),
    bool: bool,
}

fn scalars() -> impl Strategy<Value = Scalars> {
    (
        integers(0, u8::MAX),
        integers(0, u16::MAX),
        integers(0, u32::MAX),
        (float16s(), float16s()),
        (float32s(), float32s()),
        any::<bool>(),
    )
        .prop_map(
            |(uint8, uint16, uint32, float16s, float32s, bool)| Scalars {
                uint8,
                uint16,
                uint32,
                float16s,
                float32s,
                bool,
            },
        )
}

fn summary(arrays: &Arrays) -> SummaryFields<'_> {
    SummaryFields {
        totals: &arrays.int64s,
        counts: &arrays.uint32s,
        ratios: &arrays.float16s,
        levels: &arrays.int8s,
    }
}

fn series<'a>(arrays: &'a Arrays, scalars: &Scalars) -> SeriesFields<'a> {
    SeriesFields {
        channel: scalars.uint8,
        samples: &arrays.float64s,
        timestamps: &arrays.int64s,
        keys: &arrays.uint64s,
        offsets: &arrays.int16s,
    }
}

fn marks<'a>(arrays: &'a Arrays, scalars: &Scalars) -> MarksFields<'a> {
    MarksFields {
        origin: Position {
            x: scalars.float32s.0,
            y: scalars.float32s.1,
            z: scalars.uint8,
        },
        kind: Kind(scalars.uint16),
        range: RangeFields {
            low: scalars.float16s.0,
            high: scalars.float16s.1,
        },
        enabled: scalars.bool,
        kinds: &arrays.uint16s,
        bytes: &arrays.uint8s,
    }
}

fn rising<'a>(arrays: &'a Arrays, scalars: &Scalars) -> RisingFields<'a> {
    RisingFields {
        base: scalars.uint32,
        small: &arrays.uint16s,
        large: &arrays.float32s,
    }
}

fn flagged<'a>(arrays: &'a Arrays, scalars: &Scalars) -> FlaggedFields<'a> {
    FlaggedFields {
        base: scalars.uint32,
        values: &arrays.float32s,
        flags: &arrays.bools,
    }
}

// The values of the fields, of their types in the schema

fn describe(fields: &TraceFields) -> Vec<Value> {
    vec![
        Value::Table(describe_summary(&fields.summary)),
        Value::string(fields.name),
        Value::Vector(fields.series.iter().map(describe_series).collect()),
        Value::Vector(fields.marks.iter().map(describe_marks).collect()),
        Value::Table(vec![
            Value::U32(fields.rising.base),
            Value::U16Array(fields.rising.small.to_vec()),
            Value::f32_array(fields.rising.large.iter().copied()),
        ]),
        Value::Table(vec![
            Value::U32(fields.flagged.base),
            Value::f32_array(fields.flagged.values.iter().copied()),
            Value::BoolArray(fields.flagged.flags.to_vec()),
        ]),
    ]
}

fn describe_summary(fields: &SummaryFields) -> Vec<Value> {
    vec![
        Value::I64Array(fields.totals.to_vec()),
        Value::U32Array(fields.counts.to_vec()),
        Value::f16_array(fields.ratios.iter().copied()),
        Value::I8Array(fields.levels.to_vec()),
    ]
}

fn describe_series(fields: &SeriesFields) -> Vec<Value> {
    vec![
        Value::U8(fields.channel),
        Value::f64_array(fields.samples.iter().copied()),
        Value::I64Array(fields.timestamps.to_vec()),
        Value::U64Array(fields.keys.to_vec()),
        Value::I16Array(fields.offsets.to_vec()),
    ]
}

fn describe_marks(fields: &MarksFields) -> Vec<Value> {
    vec![
        Value::Struct(describe_position(fields.origin)),
        Value::U16(fields.kind.0),
        Value::Table(vec![
            Value::f16(fields.range.low),
            Value::f16(fields.range.high),
        ]),
        Value::Bool(fields.enabled),
        Value::U16Array(fields.kinds.to_vec()),
        Value::U8Array(fields.bytes.to_vec()),
    ]
}

fn describe_position(position: Position) -> Vec<Value> {
    vec![
        Value::f32(position.x),
        Value::f32(position.y),
        Value::U8(position.z),
    ]
}

// Reading every field with the generated getters

fn read(trace: &Trace, order: ViewOrder) -> Fields {
    vec![
        trace.summary().and_then(|summary| {
            table(vec![
                summary.totals().map(to_vec).map(Value::I64Array),
                summary.counts().map(to_vec).map(Value::U32Array),
                summary.ratios().map(to_vec).map(Value::f16_array),
                summary.levels().map(to_vec).map(Value::I8Array),
            ])
        }),
        trace.name().map(Value::string),
        trace.series().and_then(|view| {
            let items: Vec<Series> = view_items!(view, order)
                .into_iter()
                .collect::<Result<_, _>>()?;
            vector(items.iter().map(read_series))
        }),
        trace.marks().and_then(|view| {
            let items: Vec<Marks> = view_items!(view, order)
                .into_iter()
                .collect::<Result<_, _>>()?;
            vector(items.iter().map(read_marks))
        }),
        trace.rising().and_then(|rising| {
            table(vec![
                rising.base().map(Value::U32),
                rising.small().map(to_vec).map(Value::U16Array),
                rising.large().map(Value::f32_array),
            ])
        }),
        trace.flagged().and_then(|flagged| {
            table(vec![
                flagged.base().map(Value::U32),
                flagged.values().map(Value::f32_array),
                flagged.flags().map(bools).map(Value::BoolArray),
            ])
        }),
    ]
}

fn read_series(series: &Series) -> Fields {
    vec![
        series.channel().map(Value::U8),
        series.samples().map(Value::f64_array),
        series.timestamps().map(to_vec).map(Value::I64Array),
        series.keys().map(to_vec).map(Value::U64Array),
        series.offsets().map(to_vec).map(Value::I16Array),
    ]
}

fn read_marks(marks: &Marks) -> Fields {
    vec![
        marks.origin().map(describe_position).map(Value::Struct),
        marks.kind().map(|kind| Value::U16(kind.0)),
        marks.range().and_then(|range| {
            table(vec![
                range.low().map(|low| Value::F16(Bits(low))),
                range.high().map(|high| Value::F16(Bits(high))),
            ])
        }),
        marks.enabled().map(Value::Bool),
        marks.kinds().map(to_vec).map(Value::U16Array),
        marks.bytes().map(|bytes| Value::U8Array(bytes.to_vec())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    /// Whichever arrays are empty, and wherever the tables start, which the
    /// name before them shifts
    #[test]
    fn tables_that_end_in_arrays_are_written_as_the_builder_writes_them(
        first in (any_arrays(), scalars()),
        items in vec((any_arrays(), scalars()), 0..=3),
        name in strings(),
    ) {
        let all_series: Vec<_> = items.iter().map(|(a, s)| series(a, s)).collect();
        let all_marks: Vec<_> = items.iter().map(|(a, s)| marks(a, s)).collect();
        let (arrays, scalars) = &first;
        let fields = TraceFields {
            summary: summary(arrays),
            name: &name,
            series: &all_series,
            marks: &all_marks,
            rising: rising(arrays, scalars),
            flagged: flagged(arrays, scalars),
        };

        let bytes = fields.serialize()?;
        let values = describe(&fields);
        prop_assert_eq!(&bytes, &build(Header::new(TableLayout::DEFAULT), &values)?);

        for order in ViewOrder::ALL {
            let read = read(&Trace::new(&bytes), order);
            prop_assert_eq!(read, expected(values.clone()), "{:?}", order);
        }
    }
}

/// Series that share one array of samples make a message of 4 GiB, a byte
/// longer than `uint32` offsets address, without as much memory. It fails
/// with the length of all its fields, which overflows a 32-bit `usize`.
#[test]
fn a_table_of_arrays_a_byte_too_long_for_its_offsets_fails() {
    const LENGTH: u64 = 1 << 32;
    let arrays = Arrays {
        float64s: vec![0.0; 1 << 17],
        ..Arrays::default()
    };
    let scalars = Scalars::default();
    let all_series = vec![series(&arrays, &scalars); 4095];
    let empty_series = vec![
        SeriesFields {
            samples: &[],
            ..series(&arrays, &scalars)
        };
        all_series.len()
    ];
    let trace = |series| TraceFields {
        summary: summary(&arrays),
        name: "",
        series,
        marks: &[],
        rising: rising(&arrays, &scalars),
        flagged: flagged(&arrays, &scalars),
    };

    let empty = trace(&empty_series).serialize().unwrap().len() as u64;
    let samples = size_of_val(&arrays.float64s[..]) as u64 * all_series.len() as u64;
    let flags = vec![false; usize::try_from(LENGTH - empty - samples).unwrap()];
    let mut fields = trace(&all_series);
    fields.flagged.flags = &flags;

    let error = BuildError::TooLong {
        index: 5,
        length: LENGTH,
        offset_type: OffsetType::Uint32,
    };
    assert_eq!(fields.serialize(), Err(error));
}
