//! The vector of nested tables with narrow offsets: the same items in tables
//! of `uint8` offsets, in a table of `uint16` offsets, as `NarrowItemList`
//! of the workloads' schema declares them.
//!
//! Only tafla-gen's code writes and reads it, as in the other languages'
//! suites. An item's offset type isn't its vector's table's, so the
//! generated views read each item within its own bytes, to its end, rather
//! than in place, as they read the items of the vector of nested tables.
//! Like `item_access`, the reads sum the three float32s of the items they
//! read as `f64`s.

use crate::codec::{Error, Workload};
use crate::codecs::TaflaGen;
use crate::item_access::{no_items, sum_item};
use crate::workloads::{Item, List, NarrowListShape};

/// Writes the list with tafla-gen's code
///
/// # Errors
///
/// tafla's error, if it can't write the list.
pub fn write(list: &List) -> Result<Vec<u8>, Error> {
    <TaflaGen as Workload<NarrowListShape>>::serialize(TaflaGen, list)
}

/// Sums the last item, which a reader finds without reading the others
///
/// # Errors
///
/// A decode error, or an error if the vector is empty.
pub fn last_item(bytes: &[u8]) -> Result<f64, Error> {
    TaflaGen.last_narrow_table(bytes)
}

/// Sums every item, in order
///
/// # Errors
///
/// A decode error.
pub fn every_item(bytes: &[u8]) -> Result<f64, Error> {
    TaflaGen.every_narrow_table(bytes)
}

/// Checks that [`last_item()`] and [`every_item()`] sum the items of the
/// list's bytes to the sums of `list`'s items, with the same bits
///
/// # Errors
///
/// A decode error, or an error that names the sum that differs.
pub fn check(list: &List, bytes: &[u8]) -> Result<(), Error> {
    let sum_of = |item: &Item| sum_item(item.value, item.first, item.second);
    let last_sum = list.items.last().map(sum_of).ok_or_else(no_items)?;
    let every_sum = list
        .items
        .iter()
        .map(sum_of)
        .fold(0.0, |sum, item| sum + item);

    let sums = [
        ("the last item", last_item(bytes)?, last_sum),
        ("every item", every_item(bytes)?, every_sum),
    ];
    for (items, sum, expected) in sums {
        if sum.to_bits() != expected.to_bits() {
            return Err(format!(
                "tafla-gen summed {items} of the narrow vector as {sum} rather than {expected}"
            )
            .into());
        }
    }

    Ok(())
}
