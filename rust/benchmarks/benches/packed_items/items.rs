//! The packed-items benchmark and its round-trip test compile both writers
//! here so they don't affect code generation in the comparison suite.

use tafla_benchmarks::check;
use tafla_benchmarks::codec::{Codec, Error, Workload};
use tafla_benchmarks::workloads::{Item, List, NarrowListShape, Shape};

// The suite uses a subset of the generated API. The generator's tests lint
// it with pedantic lints, where this crate's nursery lints may disagree.
#[allow(dead_code, clippy::nursery)]
#[path = "generated/packed_items.rs"]
mod packed;
#[allow(dead_code, clippy::nursery)]
#[path = "unpacked/packed_items.rs"]
mod unpacked;

/// The two floats of an item's pair, in an item of 12 bytes
pub struct PairListShape;

impl Shape for PairListShape {
    const NAME: &'static str = "vector of pairs";
    type Value<'a> = Vec<[f32; 2]>;

    fn same(left: &Self::Value<'_>, right: &Self::Value<'_>) -> bool {
        let bits = |pair: &[f32; 2]| pair.map(f32::to_bits);
        left.iter().map(bits).eq(right.iter().map(bits))
    }
}

pub fn pairs(list: &List) -> Vec<[f32; 2]> {
    list.items
        .iter()
        .map(|item| [item.first, item.second])
        .collect()
}

/// Only the generated writers differ. Both take the workloads' values
/// directly, converting each item to its fields as they write it.
macro_rules! item_codec {
    ($codec:ident, $module:ident, $name:literal) => {
        #[derive(Clone, Copy)]
        pub struct $codec;

        impl Codec for $codec {
            const NAME: &'static str = $name;
        }

        impl From<&[f32; 2]> for $module::PairFields {
            fn from(pair: &[f32; 2]) -> Self {
                Self {
                    first: pair[0],
                    last: $module::LastFields { value: pair[1] },
                }
            }
        }

        impl Workload<PairListShape> for $codec {
            type Bytes = Vec<u8>;

            fn serialize(self, pairs: &Vec<[f32; 2]>) -> Result<Vec<u8>, Error> {
                Ok($module::PairListFields { items: pairs }.serialize()?)
            }

            fn deserialize(self, bytes: &[u8]) -> Result<Vec<[f32; 2]>, Error> {
                let tables = $module::PairList::new(bytes).items()?;
                let mut pairs = Vec::with_capacity(tables.len());
                for pair in tables.iter() {
                    let pair = pair?;
                    pairs.push([pair.first()?, pair.last()?.value()?]);
                }
                Ok(pairs)
            }
        }

        impl From<&Item> for $module::TripleFields {
            fn from(item: &Item) -> Self {
                Self {
                    value: item.value,
                    pair: $module::TailFields {
                        first: item.first,
                        second: item.second,
                    },
                }
            }
        }

        impl Workload<NarrowListShape> for $codec {
            type Bytes = Vec<u8>;

            fn serialize(self, list: &List) -> Result<Vec<u8>, Error> {
                Ok($module::TripleListFields { items: &list.items }.serialize()?)
            }

            fn deserialize(self, bytes: &[u8]) -> Result<List, Error> {
                let tables = $module::TripleList::new(bytes).items()?;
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
    };
}

item_codec!(Packed, packed, "tafla-gen packed");
item_codec!(Unpacked, unpacked, "tafla-gen unpacked");

pub fn check<S: Shape>(input: &S::Value<'_>) -> Result<(), Error>
where
    Packed: Workload<S>,
    Unpacked: Workload<S>,
{
    check::round_trip::<S, _>(Packed, input)?;
    check::round_trip::<S, _>(Unpacked, input)?;
    check::same_bytes::<S, _, _>(Unpacked, Packed, input)
}
