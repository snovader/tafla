//! `schemas/layouts.tafla`, which has a message of the same fields in every
//! layout: its entries in the table of messages, and the limits of short
//! offsets.

#[path = "../golden/layouts/rust/layouts.rs"]
mod generated;

use generated::{
    Uint8Offsets, Uint8OffsetsFields, Uint8OffsetsSized, Uint8OffsetsSizedFields,
    Uint8OffsetsSizedVersioned, Uint8OffsetsSizedVersionedFields, Uint8OffsetsVersioned,
    Uint8OffsetsVersionedFields, Uint16Offsets, Uint16OffsetsFields, Uint16OffsetsSized,
    Uint16OffsetsSizedFields, Uint16OffsetsSizedVersioned, Uint16OffsetsSizedVersionedFields,
    Uint16OffsetsVersioned, Uint16OffsetsVersionedFields, Uint32Offsets, Uint32OffsetsFields,
    Uint32OffsetsSized, Uint32OffsetsSizedFields, Uint32OffsetsSizedVersioned,
    Uint32OffsetsSizedVersionedFields, Uint32OffsetsVersioned, Uint32OffsetsVersionedFields,
};
use proptest::collection::vec;
use proptest::prelude::*;
use tafla::{OffsetType, TableLayout};

use crate::messages::{Message, Versions};
use crate::tables::{Header, Value, build, integers, strings_up_to, to_vec};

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

pub const UINT8_OFFSETS: Message<Owned> = layout!(Uint8Offsets, Uint8OffsetsFields, UINT8);
pub const UINT8_OFFSETS_SIZED: Message<Owned> =
    layout!(Uint8OffsetsSized, Uint8OffsetsSizedFields, UINT8.sized());
pub const UINT8_OFFSETS_VERSIONED: Message<Owned> = layout!(
    Uint8OffsetsVersioned,
    Uint8OffsetsVersionedFields,
    UINT8,
    version: 255
);
pub const UINT8_OFFSETS_SIZED_VERSIONED: Message<Owned> = layout!(
    Uint8OffsetsSizedVersioned,
    Uint8OffsetsSizedVersionedFields,
    UINT8.sized(),
    version: 0
);
pub const UINT16_OFFSETS: Message<Owned> = layout!(Uint16Offsets, Uint16OffsetsFields, UINT16);
pub const UINT16_OFFSETS_SIZED: Message<Owned> =
    layout!(Uint16OffsetsSized, Uint16OffsetsSizedFields, UINT16.sized());
pub const UINT16_OFFSETS_VERSIONED: Message<Owned> = layout!(
    Uint16OffsetsVersioned,
    Uint16OffsetsVersionedFields,
    UINT16,
    version: 65_535
);
pub const UINT16_OFFSETS_SIZED_VERSIONED: Message<Owned> = layout!(
    Uint16OffsetsSizedVersioned,
    Uint16OffsetsSizedVersionedFields,
    UINT16.sized(),
    version: 1
);
pub const UINT32_OFFSETS: Message<Owned> = layout!(Uint32Offsets, Uint32OffsetsFields, UINT32);
pub const UINT32_OFFSETS_SIZED: Message<Owned> =
    layout!(Uint32OffsetsSized, Uint32OffsetsSizedFields, UINT32.sized());
pub const UINT32_OFFSETS_VERSIONED: Message<Owned> = layout!(
    Uint32OffsetsVersioned,
    Uint32OffsetsVersionedFields,
    UINT32,
    version: 4_294_967_295
);
pub const UINT32_OFFSETS_SIZED_VERSIONED: Message<Owned> = layout!(
    Uint32OffsetsSizedVersioned,
    Uint32OffsetsSizedVersionedFields,
    UINT32.sized(),
    version: 2
);

/// The messages of short offsets
const SHORT_OFFSETS: [Message<Owned>; 8] = [
    UINT8_OFFSETS,
    UINT8_OFFSETS_SIZED,
    UINT8_OFFSETS_VERSIONED,
    UINT8_OFFSETS_SIZED_VERSIONED,
    UINT16_OFFSETS,
    UINT16_OFFSETS_SIZED,
    UINT16_OFFSETS_VERSIONED,
    UINT16_OFFSETS_SIZED_VERSIONED,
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
            let by_hand = build(message.header, &describe(&owned));
            assert_eq!(written, by_hand, "{}", message.name);
            match written {
                Ok(bytes) => longest = longest.max(bytes.len()),
                Err(_) => rejected = true,
            }
        }

        assert!(max - 1 <= longest, "{}: {longest} bytes", message.name);
        assert!(rejected, "{}", message.name);
    }
}
