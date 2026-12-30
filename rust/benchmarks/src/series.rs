//! The vectors of series, without padding and aligned.
//!
//! Each holds 100 tables of eight float64s and a `uint8`, which makes a
//! table 81 bytes long: in a vector whose items follow one another without
//! padding, `SeriesList` of the workloads' schema, and in one declared
//! `(aligned)`, `AlignedSeriesList`, whose items each start at a multiple
//! of 8 from the table's start.
//!
//! Only tafla-gen's code writes and reads them, as in the other languages'
//! suites. The reads sum the float64s of the arrays they read, each as the
//! slice that `ArrayView::to_cow()` returns: the bytes themselves where the
//! array lies aligned in memory, as every array of the aligned vector does
//! in bytes that start at a multiple of 8, and a copy otherwise, as seven
//! arrays in eight of the vector without padding are.

use crate::codec::{Error, Workload};
use crate::codecs::TaflaGen;
use crate::item_access::no_items;
use crate::workloads::{AlignedSeriesListShape, SeriesList, SeriesListShape, Shape, sum_values};

/// One of the two vectors of series, which tafla-gen's code writes and reads
pub trait SeriesVector: for<'a> Shape<Value<'a> = SeriesList<'a>> {
    /// Writes the list
    ///
    /// # Errors
    ///
    /// tafla's error, if it can't write the list.
    fn write(list: &SeriesList<'_>) -> Result<Vec<u8>, Error>;

    /// Sums the last series' array, which a reader finds without reading
    /// the others
    ///
    /// # Errors
    ///
    /// A decode error, or an error if the vector is empty.
    fn last_series(bytes: &[u8]) -> Result<f64, Error>;

    /// Sums every series' array, in order
    ///
    /// # Errors
    ///
    /// A decode error.
    fn every_series(bytes: &[u8]) -> Result<f64, Error>;
}

impl SeriesVector for SeriesListShape {
    fn write(list: &SeriesList<'_>) -> Result<Vec<u8>, Error> {
        <TaflaGen as Workload<Self>>::serialize(TaflaGen, list)
    }

    fn last_series(bytes: &[u8]) -> Result<f64, Error> {
        TaflaGen.last_series(bytes)
    }

    fn every_series(bytes: &[u8]) -> Result<f64, Error> {
        TaflaGen.every_series(bytes)
    }
}

impl SeriesVector for AlignedSeriesListShape {
    fn write(list: &SeriesList<'_>) -> Result<Vec<u8>, Error> {
        <TaflaGen as Workload<Self>>::serialize(TaflaGen, list)
    }

    fn last_series(bytes: &[u8]) -> Result<f64, Error> {
        TaflaGen.last_aligned_series(bytes)
    }

    fn every_series(bytes: &[u8]) -> Result<f64, Error> {
        TaflaGen.every_aligned_series(bytes)
    }
}

/// Checks that the vector's reads sum the arrays of the list's bytes to the
/// sums of `list`'s values, which are exact, with the same bits
///
/// # Errors
///
/// A decode error, or an error that names the sum that differs.
pub fn check<S: SeriesVector>(list: &SeriesList<'_>, bytes: &[u8]) -> Result<(), Error> {
    let sums = list.series.iter().map(|series| sum_values(&series.values));
    let last_sum = sums.clone().next_back().ok_or_else(no_items)?;
    let every_sum = sums.fold(0.0, |sum, series| sum + series);

    let sums = [
        ("the last item's array", S::last_series(bytes)?, last_sum),
        ("every item's array", S::every_series(bytes)?, every_sum),
    ];
    for (arrays, sum, expected) in sums {
        if sum.to_bits() != expected.to_bits() {
            return Err(format!(
                "tafla-gen summed {arrays} of the {} as {sum} rather than {expected}",
                S::NAME
            )
            .into());
        }
    }

    Ok(())
}
