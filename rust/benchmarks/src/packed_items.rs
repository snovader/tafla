//! The vector items that tafla-gen's Rust writes as four-byte words, which
//! the suite of packed items times beside the same items written field by
//! field.
//!
//! tafla-gen generates `packed_items/generated/` from `packed_items.tafla`,
//! beside it, and `packed_items/unpacked/` from the same schema without
//! packing, which is the code that it generated before it packed items. The
//! two write the same bytes, and differ only in the `to_bytes()` of the
//! items, so that one binary times both. `benches/packed_items.rs` times
//! them, and README.md describes the suite.

// The codecs use a part of the generated code. tafla-gen's tests check its
// code with clippy's pedantic lints, and this crate's nursery lints suggest
// otherwise, such as `map_or()` for a `match` of an `Option`.
#[allow(dead_code, clippy::nursery)]
#[path = "packed_items/generated/packed_items.rs"]
mod packed;
#[allow(dead_code, clippy::nursery)]
#[path = "packed_items/unpacked/packed_items.rs"]
mod unpacked;

use crate::codec::Error;

/// The number of items in each vector, as in the comparison's vectors
pub const ITEMS: usize = 100;

/// An item of 16 bytes in its table: the workloads' item of narrow offsets
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Small {
    pub value: f32,
    pub first: f32,
    pub second: f32,
}

/// An item of 32 bytes in its table
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Large {
    pub scale: f64,
    pub value: f32,
    pub first: i32,
    pub last: u32,
}

/// `count` items of 16 bytes: quarters, which are exact as float32s, with
/// either sign
#[must_use]
pub fn small_items(count: u16) -> Vec<Small> {
    (0..count)
        .map(|index| {
            let quarters = f32::from(index) / 4.0;
            Small {
                value: quarters,
                first: 2.0 - quarters,
                second: quarters * 50.0,
            }
        })
        .collect()
}

/// `count` items of 32 bytes, whose integers have bits in every byte
#[must_use]
pub fn large_items(count: u16) -> Vec<Large> {
    (0..count)
        .map(|index| {
            let index = u32::from(index);
            Large {
                scale: f64::from(index) / 8.0 - 3.0,
                value: f32::from_bits(0x4049_0fdb + index),
                first: (index.wrapping_mul(0x9e37_79b9)).cast_signed(),
                last: !index.wrapping_mul(0x85eb_ca6b),
            }
        })
        .collect()
}

/// A way to write and read the vectors of items
pub trait ItemCodec: Copy {
    /// The way's name, which names its benchmarks
    const NAME: &'static str;

    /// Writes a vector of the items of 16 bytes
    ///
    /// # Errors
    ///
    /// tafla's error, if it can't write them.
    fn serialize_small(self, items: &[Small]) -> Result<Vec<u8>, Error>;

    /// Reads every item of 16 bytes, in order
    ///
    /// # Errors
    ///
    /// A decode error, if the bytes aren't such a vector's table.
    fn deserialize_small(self, bytes: &[u8]) -> Result<Vec<Small>, Error>;

    /// Writes a vector of the items of 32 bytes
    ///
    /// # Errors
    ///
    /// tafla's error, if it can't write them.
    fn serialize_large(self, items: &[Large]) -> Result<Vec<u8>, Error>;

    /// Reads every item of 32 bytes, in order
    ///
    /// # Errors
    ///
    /// A decode error, if the bytes aren't such a vector's table.
    fn deserialize_large(self, bytes: &[u8]) -> Result<Vec<Large>, Error>;
}

/// tafla-gen's code, which stores each item as words that combine its
/// offsets with the fields that straddle them
#[derive(Clone, Copy, Debug)]
pub struct Packed;

/// The code that tafla-gen generates without packing, which stores each
/// item's offsets and fields one by one
#[derive(Clone, Copy, Debug)]
pub struct Unpacked;

/// Implements [`ItemCodec`] for `$codec` with the generated code of
/// `$module`, which takes the suite's items as they are, as an application
/// writes its own types, and converts each into the item's fields as it
/// writes it
macro_rules! item_codec {
    ($codec:ident, $module:ident, $name:literal) => {
        impl From<&Small> for $module::SmallItemFields {
            fn from(item: &Small) -> Self {
                Self {
                    value: item.value,
                    pair: $module::SmallPairFields {
                        first: item.first,
                        second: item.second,
                    },
                }
            }
        }

        impl From<&Large> for $module::LargeItemFields {
            fn from(item: &Large) -> Self {
                Self {
                    scale: item.scale,
                    measurement: $module::MeasurementFields {
                        reading: $module::Reading { value: item.value },
                    },
                    interval: $module::IntervalFields {
                        first: item.first,
                        last: item.last,
                    },
                }
            }
        }

        impl ItemCodec for $codec {
            const NAME: &'static str = $name;

            fn serialize_small(self, items: &[Small]) -> Result<Vec<u8>, Error> {
                Ok($module::SmallItemListFields { items }.serialize()?)
            }

            fn deserialize_small(self, bytes: &[u8]) -> Result<Vec<Small>, Error> {
                let tables = $module::SmallItemList::new(bytes).items()?;

                let mut items = Vec::with_capacity(tables.len());
                for item in tables.iter() {
                    let item = item?;
                    let pair = item.pair()?;
                    items.push(Small {
                        value: item.value()?,
                        first: pair.first()?,
                        second: pair.second()?,
                    });
                }

                Ok(items)
            }

            fn serialize_large(self, items: &[Large]) -> Result<Vec<u8>, Error> {
                Ok($module::LargeItemListFields { items }.serialize()?)
            }

            fn deserialize_large(self, bytes: &[u8]) -> Result<Vec<Large>, Error> {
                let tables = $module::LargeItemList::new(bytes).items()?;

                let mut items = Vec::with_capacity(tables.len());
                for item in tables.iter() {
                    let item = item?;
                    let interval = item.interval()?;
                    items.push(Large {
                        scale: item.scale()?,
                        value: item.measurement()?.reading()?.value,
                        first: interval.first()?,
                        last: interval.last()?,
                    });
                }

                Ok(items)
            }
        }
    };
}

item_codec!(Packed, packed, "tafla-gen packed");
item_codec!(Unpacked, unpacked, "tafla-gen unpacked");

/// Expands `$body` once for each way of writing and reading the items.
///
/// The ways come in the order that results list them, with `$name` bound to
/// the name it's timed by: the packed code, the code without packing, and
/// the packed code again, an A/A pair that shows the harness's noise.
#[macro_export]
macro_rules! for_each_item_codec {
    (|$codec:ident, $name:ident| $body:expr) => {{
        {
            let $codec = $crate::packed_items::Packed;
            let $name = <$crate::packed_items::Packed as $crate::packed_items::ItemCodec>::NAME;
            $body;
        }
        {
            let $codec = $crate::packed_items::Unpacked;
            let $name = <$crate::packed_items::Unpacked as $crate::packed_items::ItemCodec>::NAME;
            $body;
        }
        {
            let $codec = $crate::packed_items::Packed;
            let $name = "tafla-gen packed A/A";
            $body;
        }
    }};
}

/// Checks that the codec reads back the items that it wrote, with the same
/// bits, and that it wrote the bytes that the code without packing writes
///
/// # Errors
///
/// tafla's error, a decode error, or an error that names what differs.
pub fn check<C: ItemCodec>(codec: C, small: &[Small], large: &[Large]) -> Result<(), Error> {
    let bytes = codec.serialize_small(small)?;
    let read = codec.deserialize_small(&bytes)?;
    let bits = |item: &Small| [item.value, item.first, item.second].map(f32::to_bits);
    if !read.iter().map(bits).eq(small.iter().map(bits)) {
        return Err(format!("{} read back other items of 16 bytes", C::NAME).into());
    }
    if bytes != Unpacked.serialize_small(small)? {
        return Err(format!("{} wrote other bytes for the items of 16 bytes", C::NAME).into());
    }

    let bytes = codec.serialize_large(large)?;
    let read = codec.deserialize_large(&bytes)?;
    let bits = |item: &Large| {
        (
            item.scale.to_bits(),
            item.value.to_bits(),
            item.first,
            item.last,
        )
    };
    if !read.iter().map(bits).eq(large.iter().map(bits)) {
        return Err(format!("{} read back other items of 32 bytes", C::NAME).into());
    }
    if bytes != Unpacked.serialize_large(large)? {
        return Err(format!("{} wrote other bytes for the items of 32 bytes", C::NAME).into());
    }

    Ok(())
}
