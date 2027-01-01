//! `schemas/fixed_fields.tafla`, whose fields' sizes the schema fixes, which
//! the generated code writes whole, in runs, or as nested tables whole, as
//! the Go and C++ code does, whose tests run the same schema: its entries in
//! the tables of messages and structs, and the messages that are too long
//! for their offset type.

// The tests take the length of a vector of ranges, rather than whether it's
// empty
#[allow(dead_code)]
#[path = "../golden/fixed_fields/rust/fixed_fields.rs"]
mod generated;

use generated::{
    Block, Box as BoxMessage, BoxFields, Frame, FrameFields, Header as HeaderMessage, HeaderFields,
    Label, LabelFields, Overflow, OverflowFields, Pixel, PixelFields, Quad, Range, RangeFields,
    ReadingFields, Series, SeriesFields, Span, SpanFields, Strip, StripFields, Tagged,
    TaggedFields, Tiny, TinyFields, Track, TrackFields, Vec2,
};
use proptest::prelude::*;
use tafla::{Alignment, BuildError, OffsetType, TableLayout};

use crate::messages::{self, Message, Versions};
use crate::structs::{Struct, structure};
use crate::tables::{
    Fields, Header, Value, ViewOrder, arrays, float32s, float64s, integers, strings, strings_up_to,
    table, to_vec, vector, view_items,
};

// The entries of the tables, with the headers of the messages from their
// attributes in the schema

const UINT8: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
const UINT16: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);

pub const TINY: Message<TinyFields> = Message {
    name: "Tiny",
    header: Header::new(UINT8.sized()),
    versions: None,
    fields: &["id", "kind"],
    strategy: || tinies().boxed(),
    serialize: TinyFields::serialize,
    describe: |tiny| vec![Value::U16(tiny.id), Value::U8(tiny.kind)],
    read: |bytes, _| {
        let tiny = Tiny::new(bytes);
        Ok(vec![tiny.id().map(Value::U16), tiny.kind().map(Value::U8)])
    },
};

/// Labels of up to 320 bytes, of which 237 fit after the fixed fields in
/// `uint8` offsets, so the longer ones fail as `TableBuilder` fails
pub const TAGGED: Message<OwnedTagged> = Message {
    name: "Tagged",
    header: Header::versioned(UINT8.sized(), 3),
    versions: Some(Versions {
        first: 3,
        version_of: Tagged::version_of,
    }),
    fields: &["id", "position", "label"],
    strategy: || tagged().boxed(),
    serialize: |tagged| tagged.fields().serialize(),
    describe: |tagged| {
        vec![
            Value::U32(tagged.id),
            Value::Struct(vec2_scalars(tagged.position)),
            Value::string(&tagged.label),
        ]
    },
    read: |bytes, _| Tagged::new(bytes).map(|tagged| read_tagged(&tagged)),
};

pub const HEADER: Message<OwnedHeader> = Message {
    name: "Header",
    header: Header::new(UINT8),
    versions: None,
    fields: &["kind", "length", "values"],
    strategy: || headers().boxed(),
    serialize: |header| header.fields().serialize(),
    describe: |header| {
        vec![
            Value::U8(header.kind),
            Value::U16(header.length),
            Value::U8Array(header.values.clone()),
        ]
    },
    read: |bytes, _| {
        let header = HeaderMessage::new(bytes);
        Ok(vec![
            header.kind().map(Value::U8),
            header.length().map(Value::U16),
            header.values().map(<[u8]>::to_vec).map(Value::U8Array),
        ])
    },
};

pub const PIXEL: Message<PixelFields> = Message {
    name: "Pixel",
    header: Header::versioned(UINT16.sized(), 2),
    versions: Some(Versions {
        first: 2,
        version_of: Pixel::version_of,
    }),
    fields: &["position", "color"],
    strategy: || pixels().boxed(),
    serialize: PixelFields::serialize,
    describe: |pixel| {
        vec![
            Value::Struct(vec2_scalars(pixel.position)),
            Value::U32(pixel.color),
        ]
    },
    read: |bytes, _| {
        let pixel = Pixel::new(bytes)?;
        Ok(vec![
            pixel.position().map(vec2_scalars).map(Value::Struct),
            pixel.color().map(Value::U32),
        ])
    },
};

pub const STRIP: Message<OwnedStrip> = Message {
    name: "Strip",
    header: Header::new(UINT16),
    versions: None,
    fields: &["id", "origin", "values"],
    strategy: || strips().boxed(),
    serialize: |strip| strip.fields().serialize(),
    describe: |strip| {
        vec![
            Value::U32(strip.id),
            Value::Struct(vec2_scalars(strip.origin)),
            Value::U16Array(strip.values.clone()),
        ]
    },
    read: |bytes, _| {
        let strip = Strip::new(bytes);
        Ok(vec![
            strip.id().map(Value::U32),
            strip.origin().map(vec2_scalars).map(Value::Struct),
            strip.values().map(to_vec).map(Value::U16Array),
        ])
    },
};

pub const BOX: Message<BoxFields> = Message {
    name: "Box",
    header: Header::versioned(TableLayout::DEFAULT, 1),
    versions: Some(Versions {
        first: 1,
        version_of: BoxMessage::version_of,
    }),
    fields: &["min", "max", "range"],
    strategy: || boxes().boxed(),
    serialize: BoxFields::serialize,
    describe: |fields| {
        vec![
            Value::Struct(vec2_scalars(fields.min)),
            Value::Struct(vec2_scalars(fields.max)),
            Value::table(describe_range(&fields.range)),
        ]
    },
    read: |bytes, _| {
        let read = BoxMessage::new(bytes)?;
        Ok(vec![
            read.min().map(vec2_scalars).map(Value::Struct),
            read.max().map(vec2_scalars).map(Value::Struct),
            read.range().and_then(|range| table(read_range(&range))),
        ])
    },
};

pub const TRACK: Message<OwnedTrack> = Message {
    name: "Track",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["id", "origin", "frame", "points", "name"],
    strategy: || tracks().boxed(),
    serialize: |track| track.fields().serialize(),
    describe: |track| {
        vec![
            Value::U32(track.id),
            Value::Struct(vec2_scalars(track.origin)),
            Value::table(describe_frame(&track.frame)),
            Value::f32_array(track.points.iter().copied()),
            Value::string(&track.name),
        ]
    },
    read: |bytes, _| {
        let track = Track::new(bytes);
        Ok(vec![
            track.id().map(Value::U32),
            track.origin().map(vec2_scalars).map(Value::Struct),
            track.frame().and_then(|frame| table(read_frame(&frame))),
            track.points().map(Value::f32_array),
            track.name().map(Value::string),
        ])
    },
};

pub const LABEL: Message<String> = Message {
    name: "Label",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["text"],
    strategy: || strings().boxed(),
    serialize: |text| LabelFields { text }.serialize(),
    describe: |text| vec![Value::string(text)],
    read: |bytes, _| Ok(vec![Label::new(bytes).text().map(Value::string)]),
};

pub const SPAN: Message<OwnedSpan> = Message {
    name: "Span",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["name", "range", "frame", "ranges"],
    strategy: || spans().boxed(),
    serialize: |span| span.fields().serialize(),
    describe: |span| {
        vec![
            Value::string(&span.name),
            Value::table(describe_range(&span.range)),
            Value::table(describe_frame(&span.frame)),
            Value::vector(span.ranges.iter().map(describe_range).collect()),
        ]
    },
    read: |bytes, order| Ok(read_span(&Span::new(bytes), order)),
};

fn readings(items: Vec<Vec<Value>>) -> Value {
    Value::Vector {
        layout: UINT8,
        alignment: Alignment::One,
        items,
    }
}

pub const SERIES: Message<Vec<ReadingFields>> = Message {
    name: "Series",
    header: Header::new(UINT16),
    versions: None,
    fields: &["readings"],
    strategy: || {
        let reading =
            (vec2s(), ranges()).prop_map(|(origin, range)| ReadingFields { origin, range });
        arrays(reading).boxed()
    },
    serialize: |items| SeriesFields { readings: items }.serialize(),
    describe: |items| {
        let describe = |item: &ReadingFields| {
            vec![
                Value::Struct(vec2_scalars(item.origin)),
                Value::table(describe_range(&item.range)),
            ]
        };
        vec![readings(items.iter().map(describe).collect())]
    },
    read: |bytes, order| {
        let series = Series::new(bytes);
        Ok(vec![series.readings().and_then(|view| {
            let mut items = Vec::with_capacity(view.len());
            for item in view_items!(view, order) {
                let item = item?;
                items.push(vec![
                    Value::Struct(vec2_scalars(item.origin()?)),
                    table(read_range(&item.range()?))?,
                ]);
            }
            Ok(readings(items))
        })])
    },
};

#[test]
fn the_end_of_a_reading_also_bounds_its_range() -> Result<(), Box<dyn std::error::Error>> {
    let items = [
        ReadingFields {
            origin: Vec2 { x: 1.5, y: -0.0 },
            range: RangeFields { start: 7, end: 42 },
        },
        ReadingFields {
            origin: Vec2 { x: -2.0, y: 3.0 },
            range: RangeFields {
                start: 42,
                end: u32::MAX,
            },
        },
    ];
    let bytes = SeriesFields { readings: &items }.serialize()?;
    assert_eq!(
        bytes,
        include_bytes!("../../../../conformance/valid/mixed-width-readings.bin")
    );

    let cut = include_bytes!("../../../../conformance/invalid/nested-range-cut-short.bin");
    let view = Series::new(cut).readings()?;
    let range = view.get(0).unwrap()?.range()?;
    assert_eq!(range.start()?, 7);
    assert!(range.end().is_err());
    assert!(view.iter().next().unwrap()?.range()?.end().is_err());
    Ok(())
}

/// A message whose fixed fields alone are too long for its `uint8` offsets,
/// which isn't in the table of messages: no table of it is ever written, so
/// none can be read back or corrupted. Its tests below check the properties
/// of the table that it can take.
pub const OVERFLOW: Message<OverflowFields> = Message {
    name: "Overflow",
    header: Header::new(UINT8),
    versions: None,
    fields: &["id", "block"],
    strategy: || overflows().boxed(),
    serialize: OverflowFields::serialize,
    describe: |overflow| {
        vec![
            Value::U8(overflow.id),
            Value::Struct(block_scalars(overflow.block)),
        ]
    },
    read: |bytes, _| {
        let overflow = Overflow::new(bytes);
        Ok(vec![
            overflow.id().map(Value::U8),
            overflow.block().map(block_scalars).map(Value::Struct),
        ])
    },
};

pub const VEC2: Struct<Vec2> = structure!(Vec2, 8, Alignment::Four, vec2s(), vec2_scalars);
pub const QUAD: Struct<Quad> = structure!(Quad, 64, Alignment::Eight, quads(), quad_scalars);
pub const BLOCK: Struct<Block> = structure!(Block, 256, Alignment::Eight, blocks(), block_scalars);

// Reading every field with the generated getters, including those after one
// that fails

fn read_tagged(tagged: &Tagged) -> Fields {
    vec![
        tagged.id().map(Value::U32),
        tagged.position().map(vec2_scalars).map(Value::Struct),
        tagged.label().map(Value::string),
    ]
}

fn read_range(range: &Range) -> Fields {
    vec![range.start().map(Value::U32), range.end().map(Value::U32)]
}

fn read_frame(frame: &Frame) -> Fields {
    vec![
        frame.origin().map(vec2_scalars).map(Value::Struct),
        frame.range().and_then(|range| table(read_range(&range))),
        frame.flags().map(Value::U16),
    ]
}

fn read_span(span: &Span, order: ViewOrder) -> Fields {
    vec![
        span.name().map(Value::string),
        span.range().and_then(|range| table(read_range(&range))),
        span.frame().and_then(|frame| table(read_frame(&frame))),
        span.ranges().and_then(|view| {
            let ranges: Vec<Range> = view_items!(view, order)
                .into_iter()
                .collect::<Result<_, _>>()?;
            vector(ranges.iter().map(read_range))
        }),
    ]
}

// The values of the fields, of their types in the schema

fn vec2_scalars(vec2: Vec2) -> Vec<Value> {
    vec![Value::f32(vec2.x), Value::f32(vec2.y)]
}

fn quad_scalars(quad: Quad) -> Vec<Value> {
    [
        quad.a, quad.b, quad.c, quad.d, quad.e, quad.f, quad.g, quad.h,
    ]
    .map(Value::f64)
    .to_vec()
}

/// The scalars of a `Block`, those of its quads in their place
fn block_scalars(block: Block) -> Vec<Value> {
    [block.first, block.second, block.third, block.fourth]
        .into_iter()
        .flat_map(quad_scalars)
        .collect()
}

fn describe_range(range: &RangeFields) -> Vec<Value> {
    vec![Value::U32(range.start), Value::U32(range.end)]
}

fn describe_frame(frame: &FrameFields) -> Vec<Value> {
    vec![
        Value::Struct(vec2_scalars(frame.origin)),
        Value::table(describe_range(&frame.range)),
        Value::U16(frame.flags),
    ]
}

// Arbitrary values of the fields

/// The values of a `Tagged`'s fields, whose label `TaggedFields` borrows
#[derive(Clone, Debug)]
pub struct OwnedTagged {
    id: u32,
    position: Vec2,
    label: String,
}

impl OwnedTagged {
    fn fields(&self) -> TaggedFields<'_> {
        TaggedFields {
            id: self.id,
            position: self.position,
            label: &self.label,
        }
    }
}

/// The values of a `Header`'s fields, whose array `HeaderFields` borrows
#[derive(Clone, Debug)]
pub struct OwnedHeader {
    kind: u8,
    length: u16,
    values: Vec<u8>,
}

impl OwnedHeader {
    fn fields(&self) -> HeaderFields<'_> {
        HeaderFields {
            kind: self.kind,
            length: self.length,
            values: &self.values,
        }
    }
}

/// The values of a `Strip`'s fields, whose array `StripFields` borrows
#[derive(Clone, Debug)]
pub struct OwnedStrip {
    id: u32,
    origin: Vec2,
    values: Vec<u16>,
}

impl OwnedStrip {
    fn fields(&self) -> StripFields<'_> {
        StripFields {
            id: self.id,
            origin: self.origin,
            values: &self.values,
        }
    }
}

/// The values of a `Track`'s fields, whose array and name `TrackFields`
/// borrows
#[derive(Clone, Debug)]
pub struct OwnedTrack {
    id: u32,
    origin: Vec2,
    frame: FrameFields,
    points: Vec<f32>,
    name: String,
}

impl OwnedTrack {
    fn fields(&self) -> TrackFields<'_> {
        TrackFields {
            id: self.id,
            origin: self.origin,
            frame: self.frame.clone(),
            points: &self.points,
            name: &self.name,
        }
    }
}

/// The values of a `Span`'s fields, whose name and ranges `SpanFields`
/// borrows
#[derive(Clone, Debug)]
pub struct OwnedSpan {
    name: String,
    range: RangeFields,
    frame: FrameFields,
    ranges: Vec<RangeFields>,
}

impl OwnedSpan {
    fn fields(&self) -> SpanFields<'_> {
        SpanFields {
            name: &self.name,
            range: self.range.clone(),
            frame: self.frame.clone(),
            ranges: &self.ranges,
        }
    }
}

fn vec2s() -> impl Strategy<Value = Vec2> {
    (float32s(), float32s()).prop_map(|(x, y)| Vec2 { x, y })
}

fn quads() -> impl Strategy<Value = Quad> {
    prop::array::uniform8(float64s()).prop_map(|[a, b, c, d, e, f, g, h]| Quad {
        a,
        b,
        c,
        d,
        e,
        f,
        g,
        h,
    })
}

fn blocks() -> impl Strategy<Value = Block> {
    prop::array::uniform4(quads()).prop_map(|[first, second, third, fourth]| Block {
        first,
        second,
        third,
        fourth,
    })
}

fn ranges() -> impl Strategy<Value = RangeFields> {
    let values = || integers(u32::MIN, u32::MAX);
    (values(), values()).prop_map(|(start, end)| RangeFields { start, end })
}

fn frames() -> impl Strategy<Value = FrameFields> {
    (vec2s(), ranges(), integers(u16::MIN, u16::MAX)).prop_map(|(origin, range, flags)| {
        FrameFields {
            origin,
            range,
            flags,
        }
    })
}

fn tinies() -> impl Strategy<Value = TinyFields> {
    (integers(u16::MIN, u16::MAX), integers(u8::MIN, u8::MAX))
        .prop_map(|(id, kind)| TinyFields { id, kind })
}

fn tagged() -> impl Strategy<Value = OwnedTagged> {
    (integers(u32::MIN, u32::MAX), vec2s(), strings_up_to(80)).prop_map(|(id, position, label)| {
        OwnedTagged {
            id,
            position,
            label,
        }
    })
}

fn headers() -> impl Strategy<Value = OwnedHeader> {
    let fields = (
        integers(u8::MIN, u8::MAX),
        integers(u16::MIN, u16::MAX),
        arrays(any::<u8>()),
    );

    fields.prop_map(|(kind, length, values)| OwnedHeader {
        kind,
        length,
        values,
    })
}

fn pixels() -> impl Strategy<Value = PixelFields> {
    (vec2s(), integers(u32::MIN, u32::MAX))
        .prop_map(|(position, color)| PixelFields { position, color })
}

fn strips() -> impl Strategy<Value = OwnedStrip> {
    let fields = (integers(u32::MIN, u32::MAX), vec2s(), arrays(any::<u16>()));

    fields.prop_map(|(id, origin, values)| OwnedStrip { id, origin, values })
}

fn boxes() -> impl Strategy<Value = BoxFields> {
    (vec2s(), vec2s(), ranges()).prop_map(|(min, max, range)| BoxFields { min, max, range })
}

fn tracks() -> impl Strategy<Value = OwnedTrack> {
    let fields = (
        integers(u32::MIN, u32::MAX),
        vec2s(),
        frames(),
        arrays(float32s()),
        strings(),
    );

    fields.prop_map(|(id, origin, frame, points, name)| OwnedTrack {
        id,
        origin,
        frame,
        points,
        name,
    })
}

fn spans() -> impl Strategy<Value = OwnedSpan> {
    (strings(), ranges(), frames(), arrays(ranges())).prop_map(|(name, range, frame, ranges)| {
        OwnedSpan {
            name,
            range,
            frame,
            ranges,
        }
    })
}

fn overflows() -> impl Strategy<Value = OverflowFields> {
    (integers(u8::MIN, u8::MAX), blocks()).prop_map(|(id, block)| OverflowFields { id, block })
}

// The messages that are too long for their offset type

/// Every `Overflow` fails to write as `TableBuilder` fails to, since the
/// table of its fields is longer than its offsets address
#[test]
fn overflow_fails_to_write_as_table_builder_fails() {
    messages::is_written_as_table_builder_writes_it_or_fails_as_it_fails(&OVERFLOW);
}

#[test]
fn overflow_reads_arbitrary_bytes_as_values_or_decode_errors() {
    messages::reads_arbitrary_bytes_as_values_or_decode_errors(&OVERFLOW);
}

#[test]
fn a_message_whose_fixed_fields_are_too_long_for_its_offsets_fails_to_write() {
    let quad = Quad {
        a: 1.0,
        b: 2.0,
        c: 3.0,
        d: 4.0,
        e: 5.0,
        f: 6.0,
        g: 7.0,
        h: 8.0,
    };
    let fields = OverflowFields {
        id: 1,
        block: Block {
            first: quad,
            second: quad,
            third: quad,
            fourth: quad,
        },
    };

    // The offsets, the id and then the block's 256 bytes
    assert_eq!(
        fields.serialize().unwrap_err(),
        BuildError::TooLong {
            index: 1,
            length: 259,
            offset_type: OffsetType::Uint8,
        }
    );

    // A table that something else wrote reads as values or decode errors
    let read = Overflow::new(&[2, 3, 1]);
    assert_eq!(read.id(), Ok(1));
    assert!(read.block().is_err());
}

#[test]
fn a_whole_message_whose_string_makes_it_too_long_fails_to_write() {
    // The header, offsets, fields and length take 18 of the 255 bytes
    let fits = "a".repeat(237);
    let tagged = TaggedFields {
        id: 1,
        position: Vec2 { x: 1.5, y: -0.0 },
        label: &fits,
    };
    assert_eq!(tagged.serialize().map(|bytes| bytes.len()), Ok(255));

    let too_long = "a".repeat(238);
    let tagged = TaggedFields {
        label: &too_long,
        ..tagged
    };
    assert_eq!(
        tagged.serialize(),
        Err(BuildError::TooLong {
            index: 2,
            length: 256,
            offset_type: OffsetType::Uint8,
        })
    );
}
