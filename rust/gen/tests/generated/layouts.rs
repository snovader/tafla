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
use proptest::sample::Index;
use tafla::{Alignment, BuildError, DecodeError, OffsetType, TableLayout, TableReader};

use crate::messages::{Message, Versions};
use crate::tables::{
    CASES, Fields, Header, Value, ViewOrder, build, float64s, integers, optional, strings_up_to,
    to_vec, try_build, view_items, written_as_built,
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
            let by_hand = try_build(message.header, &values);
            assert!(
                written_as_built(&written, &by_hand),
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

/// A page's values, and those of the pages within it, which its generated
/// fields borrow
#[derive(Clone, Debug)]
pub struct OwnedPage {
    values: Vec<f64>,
    label: Option<String>,
    children: Option<Vec<OwnedPage>>,
}

impl OwnedPage {
    /// The generated fields of each of `pages`' children, which the pages'
    /// own fields borrow
    fn children_of<'a>(pages: &'a [&'a Self]) -> Vec<Option<Vec<PageFields<'a>>>> {
        let fields = |children: &'a Vec<Self>| children.iter().map(Self::leaf).collect();

        pages
            .iter()
            .map(|page| page.children.as_ref().map(fields))
            .collect()
    }

    /// The page's generated fields, with `children` from
    /// [`OwnedPage::children_of()`]
    fn fields<'a>(&'a self, children: Option<&'a [PageFields<'a>]>) -> PageFields<'a> {
        PageFields {
            values: &self.values,
            label: self.label.as_deref(),
            children,
        }
    }

    /// The generated fields of a page that holds none
    fn leaf(&self) -> PageFields<'_> {
        PageFields {
            values: &self.values,
            label: self.label.as_deref(),
            children: None,
        }
    }
}

/// Pages of up to about 140 bytes, each with up to three pages of its own
/// half the time, which make about one in fifty longer than its `uint8`
/// offsets address, and so one batch in eight
fn page() -> impl Strategy<Value = OwnedPage> {
    let leaf = || {
        (
            vec(float64s(), 0..=8),
            proptest::option::of(strings_up_to(16)),
        )
    };
    let children = vec(leaf(), 0..=3).prop_map(|children| {
        let page = |(values, label)| OwnedPage {
            values,
            label,
            children: None,
        };
        children.into_iter().map(page).collect()
    });

    (leaf(), proptest::option::of(children)).prop_map(|((values, label), children)| OwnedPage {
        values,
        label,
        children,
    })
}

fn describe_page(page: &OwnedPage) -> Vec<Value> {
    // A page's children are aligned, as the pages of a batch are
    let children = |children: &Vec<OwnedPage>| {
        pages(
            children.iter().map(describe_page).collect(),
            Alignment::Eight,
        )
    };

    vec![
        Value::f64_array(page.values.iter().copied()),
        Value::optional(page.label.as_deref(), Value::string),
        Value::optional(page.children.as_ref(), children),
    ]
}

/// A vector of pages, which each start at a multiple of `alignment`: 8
/// where the schema declares the vector aligned, for the pages' float64
/// arrays, and 1 where it doesn't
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
        let items: Vec<&OwnedPage> = items.iter().collect();
        let children = OwnedPage::children_of(&items);
        let pages: Vec<PageFields<'_>> = items
            .iter()
            .zip(&children)
            .map(|(page, children)| page.fields(children.as_deref()))
            .collect();

        BatchFields {
            tag: *tag,
            pages: &pages,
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
        let items: Vec<&OwnedPage> = std::iter::once(first).chain(items).collect();
        let children = OwnedPage::children_of(&items);
        let pages: Vec<PageFields<'_>> = items
            .iter()
            .zip(&children)
            .map(|(page, children)| page.fields(children.as_deref()))
            .collect();

        SmallBatchFields {
            first: pages[0].clone(),
            pages: &pages[1..],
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

/// The bytes that the generated code writes for an aligned vector, apart
/// from `TableBuilder`, which the other tests compare them with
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
fn a_page_of_another_width_ends_at_its_uint16_end() -> Result<(), Box<dyn std::error::Error>> {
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
    let mut bytes = BatchFields {
        tag: 7,
        pages: &rows,
        tail: 9,
    }
    .serialize()?;
    let pages = Batch::new(&bytes).pages()?;
    assert!(pages.get(0).unwrap()?.children()?.unwrap().is_empty());
    let second = pages.get(1).unwrap()?;
    let inner = second.children()?.unwrap().get(0).unwrap()?;
    assert_eq!(inner.label()?, Some("bc"));

    // The vector's offset follows the length and the tag's offset. Its
    // first end follows its count: the three slots, then the eight bytes
    // of the first page up to its array's elements.
    let vector = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    bytes[vector + 2..vector + 4].copy_from_slice(&(6_u16 + 8).to_le_bytes());
    let pages = Batch::new(&bytes).pages()?;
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

/// A batch of `count` pages with a label each, of `filler` bytes but for
/// the last, of `last`, whose values and children are `empty`'s
fn labelled_batch(
    count: usize,
    filler: usize,
    last: usize,
    empty: &PageFields<'_>,
) -> Result<Vec<u8>, BuildError> {
    let text = "a".repeat(filler.max(last));
    let page = |length| PageFields {
        label: Some(&text[..length]),
        ..empty.clone()
    };
    let mut rows = vec![page(filler); count - 1];
    rows.push(page(last));

    BatchFields {
        tag: 7,
        pages: &rows,
        tail: 9,
    }
    .serialize()
}

/// What `TableBuilder` writes for [`labelled_batch()`], by hand
fn built_labelled_batch(
    count: usize,
    filler: usize,
    last: usize,
    empty: &OwnedPage,
) -> Result<Vec<u8>, BuildError> {
    let page = |length| OwnedPage {
        label: Some("a".repeat(length)),
        ..empty.clone()
    };
    let mut rows = vec![describe_page(&page(filler)); count - 1];
    rows.push(describe_page(&page(last)));

    let fields = [Value::U8(7), pages(rows, Alignment::Eight), Value::U8(9)];

    build(BATCH.header, &fields)
}

const EMPTY_FIELDS: PageFields<'static> = PageFields {
    values: &[],
    label: None,
    children: None,
};

const EMPTY_PAGE: OwnedPage = OwnedPage {
    values: Vec::new(),
    label: None,
    children: None,
};

/// A page's length is limited by its own `uint8` offsets, in a batch of
/// `uint16` offsets: each byte of its label makes it a byte longer, up to
/// 255 bytes, which are written and read back, and a page of 256 is
/// rejected, naming the page's last field and its length
#[test]
fn a_page_is_written_up_to_255_bytes_and_rejected_past_them()
-> Result<(), Box<dyn std::error::Error>> {
    let empty = EMPTY_FIELDS;
    // Three offsets, the array's count and its padding to 8, and the
    // label's length
    let overhead = 3 + 5 + 1;

    for length in [0, 1, 200, 255 - overhead] {
        let bytes = labelled_batch(2, 3, length, &empty)?;
        assert_eq!(bytes, built_labelled_batch(2, 3, length, &EMPTY_PAGE)?);

        let pages = Batch::new(&bytes).pages()?;
        let page = pages.get(1).unwrap()?;
        assert_eq!(page.label()?.map(str::len), Some(length));
        assert_eq!(pages.iter().nth(1).unwrap()?.label()?, page.label()?);
        assert_eq!(Batch::new(&bytes).tail()?, 9);
    }

    let error = BuildError::TooLong {
        index: 2,
        length: 256,
        offset_type: OffsetType::Uint8,
    };
    let length = 256 - overhead;
    assert_eq!(labelled_batch(2, 3, length, &empty), Err(error));
    // TableBuilder names the label, the field that makes the page too long
    let built = BuildError::TooLong {
        index: 1,
        length: 256,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(built_labelled_batch(2, 3, length, &EMPTY_PAGE), Err(built));

    Ok(())
}

/// The padding after a page counts towards the batch's length and the
/// page's end, not the page's own length: a page of 255 bytes, the most
/// that its `uint8` offsets address, is written before another, a byte of
/// padding after it, and one of 256 is rejected for its own offset type
#[test]
fn the_padding_after_a_full_page_counts_only_towards_its_parent()
-> Result<(), Box<dyn std::error::Error>> {
    // Three offsets, the array's count and its padding to 8, and the
    // label's length
    let overhead = 3 + 5 + 1;
    let write = |length| {
        let text = "a".repeat(length);
        let rows = [
            PageFields {
                label: Some(&text),
                ..EMPTY_FIELDS
            },
            EMPTY_FIELDS,
        ];

        BatchFields {
            tag: 7,
            pages: &rows,
            tail: 9,
        }
        .serialize()
    };
    let built = |length| {
        let full = OwnedPage {
            label: Some("a".repeat(length)),
            ..EMPTY_PAGE
        };
        let rows = vec![describe_page(&full), describe_page(&EMPTY_PAGE)];
        let fields = [Value::U8(7), pages(rows, Alignment::Eight), Value::U8(9)];

        build(BATCH.header, &fields)
    };

    // The count and the two 16-bit ends bring the first page to 16. Then a
    // page of 255 bytes and one of padding, a page of 8 bytes and the tail.
    let bytes = write(255 - overhead)?;
    assert_eq!(bytes.len(), 16 + 256 + 8 + 1);
    assert_eq!(bytes, built(255 - overhead)?);
    assert_eq!(page_range(&bytes, 0), (16, 16 + 256));
    assert_eq!(page_range(&bytes, 1), (16 + 256, 16 + 256 + 8));
    let label = Batch::new(&bytes).pages()?.get(0).unwrap()?.label()?;
    assert_eq!(label.map(str::len), Some(255 - overhead));

    let error = BuildError::TooLong {
        index: 2,
        length: 256,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(write(256 - overhead), Err(error));
    assert!(matches!(
        built(256 - overhead),
        Err(BuildError::TooLong {
            length: 256,
            offset_type: OffsetType::Uint8,
            ..
        })
    ));

    Ok(())
}

/// The pages within a page count towards its 255 bytes, though each fits
/// its own
#[test]
fn a_page_is_limited_with_the_pages_within_it() -> Result<(), Box<dyn std::error::Error>> {
    let child = |length| OwnedPage {
        label: Some("b".repeat(length)),
        ..EMPTY_PAGE
    };
    // The parent's offsets and array, the vector's count and two ends
    // after the padding that brings the first child to 16, and the two
    // children, of 9 bytes and their labels, the second after the padding
    // that brings it from 125 to 128
    let write = |length| {
        let page = OwnedPage {
            children: Some(vec![child(100), child(length)]),
            ..EMPTY_PAGE
        };
        let serialized = (BATCH.serialize)(&(7, vec![page.clone()], 9));
        let built = try_build(BATCH.header, &(BATCH.describe)(&(7, vec![page], 9)));
        assert!(
            written_as_built(&serialized, &built),
            "{serialized:?} rather than {built:?}"
        );

        serialized
    };
    let longest = 255 - (16 + 9 + 100 + 3 + 9);

    let bytes = write(longest)?;
    let page = Batch::new(&bytes).pages()?.get(0).unwrap()?;
    let children = page.children()?.unwrap();
    let labels = children.iter().map(|child| child?.label());
    let labels = labels.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        labels
            .iter()
            .map(|label| label.map(str::len))
            .collect::<Vec<_>>(),
        [Some(100), Some(longest)]
    );

    let error = BuildError::TooLong {
        index: 2,
        length: 256,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(write(longest + 1), Err(error));

    Ok(())
}

/// A batch's length is limited by its own `uint16` offsets, whatever its
/// pages', which each fit theirs: a batch of 65,535 bytes is written, and
/// one of 65,536 is rejected, naming the batch's last field
#[test]
fn a_batch_of_pages_is_written_up_to_65535_bytes_and_rejected_past_them()
-> Result<(), Box<dyn std::error::Error>> {
    let empty = EMPTY_FIELDS;
    // Each page but the last is 209 bytes and the 7 of padding that align
    // the next, and takes an end of two
    let (pages, filler) = (301, 200);
    let shortest = labelled_batch(pages, filler, 0, &empty)?.len();
    let last = 65_535 - shortest;
    assert!(last <= 200, "{shortest} bytes");

    let bytes = labelled_batch(pages, filler, last, &empty)?;
    assert_eq!(bytes.len(), 65_535);
    assert!(bytes == built_labelled_batch(pages, filler, last, &EMPTY_PAGE)?);
    let view = Batch::new(&bytes).pages()?;
    let page = view.get(pages - 1).unwrap()?;
    assert_eq!(page.label()?.map(str::len), Some(last));
    assert_eq!(Batch::new(&bytes).tail()?, 9);

    let error = BuildError::TooLong {
        index: 2,
        length: 65_536,
        offset_type: OffsetType::Uint16,
    };
    assert_eq!(labelled_batch(pages, filler, last + 1, &empty), Err(error));
    assert_eq!(
        built_labelled_batch(pages, filler, last + 1, &EMPTY_PAGE),
        Err(error)
    );

    Ok(())
}

/// A small batch's pages each fit their `uint8` offsets, which are also the
/// batch's own: together they're limited by the batch's
#[test]
fn a_small_batch_is_limited_by_its_own_offsets_though_its_pages_fit() {
    let page = |length| OwnedPage {
        label: Some("c".repeat(length)),
        ..EMPTY_PAGE
    };
    let write = |length| {
        let owned = (page(100), vec![page(length)]);
        let serialized = (SMALL_BATCH.serialize)(&owned);
        let built = try_build(SMALL_BATCH.header, &(SMALL_BATCH.describe)(&owned));
        assert!(
            written_as_built(&serialized, &built),
            "{serialized:?} rather than {built:?}"
        );

        serialized
    };

    let lengths: Vec<_> = (100..=140).map(|length| (length, write(length))).collect();
    let longest = lengths
        .iter()
        .rev()
        .find_map(|(_, written)| written.as_ref().ok());
    assert!(
        longest.is_some_and(|bytes| bytes.len() >= 248),
        "{longest:?}"
    );

    let (_, rejected) = lengths.last().unwrap();
    assert!(
        matches!(
            rejected,
            Err(BuildError::TooLong {
                index: 1,
                offset_type: OffsetType::Uint8,
                ..
            })
        ),
        "{rejected:?}"
    );
}

/// Of a batch that its first page makes too long and a later page that is
/// too long itself, the page is reported, since it ends before the batch
/// does: a table's length is checked where the table ends, and the root's
/// last
#[test]
fn a_page_too_long_is_reported_before_the_batch_that_an_earlier_page_makes_too_long() {
    let page = |length| OwnedPage {
        label: Some("c".repeat(length)),
        ..EMPTY_PAGE
    };
    // A page of 248 bytes, which follows the batch's two offsets and their
    // padding to 8, and so ends at 256
    let first = page(248 - 9);
    let too_long = OwnedPage {
        children: Some(vec![page(150), page(150)]),
        ..EMPTY_PAGE
    };
    let write = |pages: Vec<OwnedPage>| {
        let owned = (first.clone(), pages);
        let serialized = (SMALL_BATCH.serialize)(&owned);
        let built = try_build(SMALL_BATCH.header, &(SMALL_BATCH.describe)(&owned));
        assert!(
            written_as_built(&serialized, &built),
            "{serialized:?} rather than {built:?}"
        );

        serialized
    };

    // The page's offsets and array, its vector's count and two ends after
    // the padding that brings the first page within it to 16, and the two
    // pages, of 9 bytes and their labels, with a byte of padding between
    // them
    let page_error = BuildError::TooLong {
        index: 2,
        length: 16 + (9 + 150) + 1 + (9 + 150),
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(write(vec![page(1), too_long]), Err(page_error));

    // The first page's end, and the vector's count
    let batch_error = BuildError::TooLong {
        index: 1,
        length: 256 + 1,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(write(Vec::new()), Err(batch_error));
}

/// Where page `item` of a batch starts and ends in its bytes
fn page_range(bytes: &[u8], item: usize) -> (usize, usize) {
    let reader = TableReader::new(bytes, UINT16.sized());
    let position = reader.root_offset(1).unwrap();
    let page = reader.get_vector(position).unwrap().get(item).unwrap();
    let page = page.unwrap();
    let start = page.as_ptr() as usize - bytes.as_ptr() as usize;

    (start, start + page.len())
}

/// Reads every field of page `item` of a batch, and of the pages within it,
/// by index or in order
fn read_batch_page(bytes: &[u8], item: usize, order: ViewOrder) -> Result<Fields, DecodeError> {
    let pages = Batch::new(bytes).pages()?;
    let page = match order {
        ViewOrder::FromLast => pages.get(item),
        ViewOrder::Iterated => pages.iter().nth(item),
    };

    Ok(read_page(&page.expect("a page at the index")?, order))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    /// A page of a batch has `uint8` offsets in a table of `uint16` offsets,
    /// so it's read within its own bytes: with bytes within it overwritten,
    /// its fields, and those of the pages within it, read as the same
    /// values, or fail with the same errors, whatever the bytes after its
    /// end hold
    #[test]
    fn a_page_of_a_batch_reads_nothing_after_its_end(
        owned in (BATCH.strategy)(),
        item in any::<Index>(),
        overwrites in vec((any::<Index>(), any::<u8>()), 0..=4),
        after in vec(any::<u8>(), 1..=8),
    ) {
        prop_assume!(!owned.1.is_empty());
        let Ok(mut bytes) = (BATCH.serialize)(&owned) else {
            return Ok(());
        };
        let item = item.index(owned.1.len());
        let (start, end) = page_range(&bytes, item);

        for (position, byte) in overwrites {
            bytes[start + position.index(end - start)] = byte;
        }
        // Each byte after the page, replaced by another
        let mut others = bytes.clone();
        for (byte, other) in others[end..].iter_mut().zip(after.iter().cycle()) {
            *byte ^= other | 1;
        }

        for order in ViewOrder::ALL {
            let read = read_batch_page(&bytes, item, order);
            prop_assert_eq!(&read, &read_batch_page(&others, item, order));
        }
    }
}
