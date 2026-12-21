//! `schemas/layouts.tafla`, which has a message of the same fields in each
//! layout that the other example schemas don't use: their entries in the
//! table of messages, and the limits of short offsets.

#[path = "../golden/layouts/rust/layouts.rs"]
mod generated;

use generated::{
    Batch, BatchFields, Page, PageFields, PageVector, SmallBatch, SmallBatchFields,
    Uint8OffsetsVersioned, Uint8OffsetsVersionedFields, Uint16OffsetsSized,
    Uint16OffsetsSizedFields, Uint16OffsetsVersioned, Uint16OffsetsVersionedFields,
    Uint32OffsetsSized, Uint32OffsetsSizedFields,
};
use proptest::collection::vec;
use proptest::prelude::*;
use tafla::{Alignment, BuildError, DecodeError, OffsetType, TableLayout};

use crate::messages::{Message, Versions};
use crate::tables::{
    Fields, Header, Value, ViewOrder, build, float64s, integers, optional, strings_up_to, to_vec,
    view_items, written_as_built,
};

/// The values of the fields that every message of the schema holds, which
/// each message's generated fields borrow
#[derive(Clone, Debug)]
pub struct Owned {
    id: u32,
    name: String,
    values: Vec<u16>,
}

/// The `Message` of a generated message and its fields, with its layout and
/// version from its attributes. A versioned message reads its own version
/// alone, and its `new()` checks it, and returns a `Result`.
macro_rules! layout {
    ($message:ident, $fields:ident, $layout:expr) => {
        layout!(@message $message, $fields, Header::new($layout), None, |bytes, _| {
            Ok(read_fields!($message::new(bytes)))
        })
    };
    ($message:ident, $fields:ident, $layout:expr, version: $version:expr) => {
        layout!(
            @message $message,
            $fields,
            Header::versioned($layout, $version),
            Some(Versions {
                first: $version,
                version_of: $message::version_of,
            }),
            |bytes, _| $message::new(bytes).map(|message| read_fields!(message))
        )
    };
    (@message $message:ident, $fields:ident, $header:expr, $versions:expr, $read:expr) => {
        Message {
            name: stringify!($message),
            header: $header,
            versions: $versions,
            fields: &["id", "name", "values"],
            strategy: || owned().boxed(),
            serialize: |owned| {
                let fields = $fields {
                    id: owned.id,
                    name: &owned.name,
                    values: &owned.values,
                };
                fields.serialize()
            },
            describe,
            read: $read,
        }
    };
}

/// Reads every field of a message, including those after one that fails
macro_rules! read_fields {
    ($message:expr) => {{
        let message = $message;
        vec![
            message.id().map(Value::U32),
            message.name().map(Value::string),
            message.values().map(to_vec).map(Value::U16Array),
        ]
    }};
}

const UINT8: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint8);
const UINT16: TableLayout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);
const UINT32: TableLayout = TableLayout::DEFAULT;

pub const UINT8_OFFSETS_VERSIONED: Message<Owned> = layout!(
    Uint8OffsetsVersioned,
    Uint8OffsetsVersionedFields,
    UINT8,
    version: 255
);
pub const UINT16_OFFSETS_SIZED: Message<Owned> =
    layout!(Uint16OffsetsSized, Uint16OffsetsSizedFields, UINT16.sized());
pub const UINT16_OFFSETS_VERSIONED: Message<Owned> = layout!(
    Uint16OffsetsVersioned,
    Uint16OffsetsVersionedFields,
    UINT16,
    version: 65_535
);
pub const UINT32_OFFSETS_SIZED: Message<Owned> =
    layout!(Uint32OffsetsSized, Uint32OffsetsSizedFields, UINT32.sized());

/// The messages of short offsets
const SHORT_OFFSETS: [Message<Owned>; 3] = [
    UINT8_OFFSETS_VERSIONED,
    UINT16_OFFSETS_SIZED,
    UINT16_OFFSETS_VERSIONED,
];

fn describe(owned: &Owned) -> Vec<Value> {
    vec![
        Value::U32(owned.id),
        Value::string(&owned.name),
        Value::U16Array(owned.values.clone()),
    ]
}

/// The most characters of a name and elements of `values`, in tables of up
/// to about 600 bytes, so that those of `uint8` offsets are too long for their
/// offsets about half the time
const MAX_LENGTH: usize = 96;

fn owned() -> impl Strategy<Value = Owned> {
    let values = vec(integers(0, u16::MAX), 0..=MAX_LENGTH);

    (integers(0, u32::MAX), strings_up_to(MAX_LENGTH), values)
        .prop_map(|(id, name, values)| Owned { id, name, values })
}

/// Names of every length from 64 bytes short of the limit of `uint8` and
/// `uint16` offsets to past it, so that each message's longest table that
/// fits is written as `TableBuilder` writes it, and those longer fail as it
/// fails.
/// Each byte of the name makes the table a byte longer, or two with the
/// padding of the array after it, so the longest is at the limit or a byte
/// short of it.
#[test]
fn every_layout_of_short_offsets_is_written_up_to_their_limit_and_fails_past_it() {
    for message in SHORT_OFFSETS {
        let max = message.header.layout.offset_type().max_value() as usize;

        let mut longest = 0;
        let mut rejected = false;
        for length in max - 64..=max {
            let owned = Owned {
                id: u32::MAX,
                name: "a".repeat(length),
                values: vec![1, u16::MAX],
            };

            let written = (message.serialize)(&owned);
            let values = describe(&owned);
            let by_hand = build(message.header, &values);
            assert!(
                written_as_built(&written, &by_hand, values.len()),
                "{}: {written:?} rather than {by_hand:?}",
                message.name
            );
            match written {
                Ok(bytes) => longest = longest.max(bytes.len()),
                Err(_) => rejected = true,
            }
        }

        assert!(max - 1 <= longest, "{}: {longest} bytes", message.name);
        assert!(rejected, "{}", message.name);
    }
}

/// Page values for the message properties. The suite also nests pages
/// within a page, which the example below writes from borrowed fields.
#[derive(Clone, Debug)]
pub struct OwnedPage {
    values: Vec<f64>,
    label: Option<String>,
}

impl<'a> From<&'a OwnedPage> for PageFields<'a> {
    fn from(page: &'a OwnedPage) -> Self {
        Self {
            values: &page.values,
            label: page.label.as_deref(),
            children: None,
        }
    }
}

fn page() -> impl Strategy<Value = OwnedPage> {
    (
        vec(float64s(), 0..=8),
        proptest::option::of(strings_up_to(16)),
    )
        .prop_map(|(values, label)| OwnedPage { values, label })
}

fn describe_page(page: &OwnedPage) -> Vec<Value> {
    vec![
        Value::f64_array(page.values.iter().copied()),
        Value::optional(page.label.as_deref(), Value::string),
        Value::Absent,
    ]
}

fn pages(items: Vec<Vec<Value>>, alignment: Alignment) -> Value {
    Value::Vector {
        layout: UINT8,
        alignment,
        items,
    }
}

fn read_page(page: &Page<'_>, order: ViewOrder) -> Fields {
    vec![
        page.values().map(|values| Value::f64_array(to_vec(values))),
        page.label()
            .map(|label| Value::optional(label, Value::string)),
        page.children().and_then(|children| {
            optional(children, |view| read_pages(view, order, Alignment::Eight))
        }),
    ]
}

fn read_pages(
    view: PageVector<'_>,
    order: ViewOrder,
    alignment: Alignment,
) -> Result<Value, DecodeError> {
    let mut items = Vec::with_capacity(view.len());
    for page in view_items!(view, order) {
        let fields = read_page(&page?, order);
        items.push(fields.into_iter().collect::<Result<_, _>>()?);
    }
    Ok(pages(items, alignment))
}

pub const BATCH: Message<(u8, Vec<OwnedPage>, u8)> = Message {
    name: "Batch",
    header: Header::new(UINT16.sized()),
    versions: None,
    fields: &["tag", "pages", "tail"],
    strategy: || (any::<u8>(), vec(page(), 0..=8), any::<u8>()).boxed(),
    serialize: |(tag, items, tail)| {
        BatchFields {
            tag: *tag,
            pages: items,
            tail: *tail,
        }
        .serialize()
    },
    describe: |(tag, items, tail)| {
        vec![
            Value::U8(*tag),
            pages(items.iter().map(describe_page).collect(), Alignment::Eight),
            Value::U8(*tail),
        ]
    },
    read: |bytes, order| {
        let batch = Batch::new(bytes);
        Ok(vec![
            batch.tag().map(Value::U8),
            batch
                .pages()
                .and_then(|view| read_pages(view, order, Alignment::Eight)),
            batch.tail().map(Value::U8),
        ])
    },
};

pub const SMALL_BATCH: Message<(OwnedPage, Vec<OwnedPage>)> = Message {
    name: "SmallBatch",
    header: Header::new(UINT8),
    versions: None,
    fields: &["first", "pages"],
    strategy: || (page(), vec(page(), 0..=5)).boxed(),
    serialize: |(first, items)| {
        SmallBatchFields {
            first: first.into(),
            pages: items,
        }
        .serialize()
    },
    describe: |(first, items)| {
        vec![
            Value::Table {
                layout: UINT8,
                fields: describe_page(first),
            },
            pages(items.iter().map(describe_page).collect(), Alignment::One),
        ]
    },
    read: |bytes, order| {
        let batch = SmallBatch::new(bytes);
        Ok(vec![
            batch.first().and_then(|first| {
                let fields = read_page(&first, order)
                    .into_iter()
                    .collect::<Result<_, _>>()?;
                Ok(Value::Table {
                    layout: UINT8,
                    fields,
                })
            }),
            batch
                .pages()
                .and_then(|view| read_pages(view, order, Alignment::One)),
        ])
    },
};

#[test]
fn aligned_pages_have_the_suites_bytes_and_end_at_their_uint16_ends()
-> Result<(), Box<dyn std::error::Error>> {
    let children = [PageFields {
        values: &[-2.0],
        label: Some("bc"),
        children: Some(&[]),
    }];
    let rows = [
        PageFields {
            values: &[1.5],
            label: Some("a"),
            children: Some(&[]),
        },
        PageFields {
            values: &[],
            label: Some(""),
            children: Some(&children),
        },
    ];
    let bytes = BatchFields {
        tag: 7,
        pages: &rows,
        tail: 9,
    }
    .serialize()?;
    assert_eq!(
        bytes,
        include_bytes!("../../../../conformance/valid/aligned-pages.bin")
    );
    let pages = Batch::new(&bytes).pages()?;
    assert!(pages.get(0).unwrap()?.children()?.unwrap().is_empty());
    let second = pages.get(1).unwrap()?;
    let inner = second.children()?.unwrap().get(0).unwrap()?;
    assert_eq!(inner.label()?, Some("bc"));

    let cut = include_bytes!("../../../../conformance/invalid/aligned-page-cut-short.bin");
    let pages = Batch::new(cut).pages()?;
    assert!(pages.get(0).unwrap()?.values().is_err());
    assert!(pages.iter().next().unwrap()?.values().is_err());
    Ok(())
}

#[test]
fn a_same_width_page_may_read_past_its_end() -> Result<(), Box<dyn std::error::Error>> {
    let first = PageFields {
        values: &[],
        label: None,
        children: None,
    };
    let rows = [PageFields {
        values: &[1.5],
        ..first
    }];
    let mut bytes = SmallBatchFields {
        first,
        pages: &rows,
    }
    .serialize()?;
    let vector = usize::from(bytes[1]);
    // The count and end, then eight bytes up to the array elements.
    bytes[vector + 1] = 2 + 8;
    let pages = SmallBatch::new(&bytes).pages()?;
    let values = pages.get(0).unwrap()?.values()?;
    assert_eq!(to_vec(values)[0].to_bits(), 1.5_f64.to_bits());
    Ok(())
}

#[test]
fn the_padding_after_a_full_page_counts_only_towards_its_parent() -> Result<(), BuildError> {
    let text = "a".repeat(247);
    let write = |length| {
        let empty = PageFields {
            values: &[],
            label: None,
            children: None,
        };
        let rows = [
            PageFields {
                label: Some(&text[..length]),
                ..empty
            },
            empty,
        ];
        BatchFields {
            tag: 7,
            pages: &rows,
            tail: 9,
        }
        .serialize()
    };
    // Two 16-bit ends and the count, the first item at 16, then a page
    // of 255 bytes and one of padding, a page of eight bytes and the tail.
    assert_eq!(write(246)?.len(), 16 + 256 + 8 + 1);
    assert!(matches!(
        write(247),
        Err(BuildError::TooLong {
            offset_type: OffsetType::Uint8,
            length: 256,
            ..
        })
    ));
    Ok(())
}
