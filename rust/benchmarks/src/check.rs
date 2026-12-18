//! Checks that a codec reads back exactly what it wrote.
//!
//! Floats are compared by their bits, so that no benchmark times a codec that
//! skips or corrupts part of the work. The benchmarks run the checks before
//! timing, and the tests run them for every codec. The nested writes' ways
//! must also write the very bytes of the way they're compared with.

use crate::codec::{DocumentWorkload, Error, Workload};
use crate::workloads::{Document, Shape, sum_column};

/// Checks that `codec` reads `input` back from the bytes it wrote
///
/// # Errors
///
/// The codec's error, or an error that names the codec and the workload when
/// it reads back other values.
pub fn round_trip<S: Shape, C: Workload<S>>(codec: C, input: &S::Value<'_>) -> Result<(), Error> {
    let bytes = codec.serialize(input)?;
    let output = codec.deserialize(bytes.as_ref())?;

    if S::same(&output, input) {
        Ok(())
    } else {
        Err(format!("{} didn't read back the {}", C::NAME, S::NAME).into())
    }
}

/// Checks that `codec` sums column `a` of the bytes it wrote to the sum of
/// `input`'s, with the same bits
///
/// # Errors
///
/// The codec's error, or an error that names the codec when the sums differ.
pub fn sum_a<C: DocumentWorkload>(codec: C, input: &Document<'_>) -> Result<(), Error> {
    let bytes = codec.serialize(input)?;
    let sum = codec.sum_a(bytes.as_ref())?;
    let expected = sum_column(input.a.iter().copied());

    if sum.to_bits() == expected.to_bits() {
        Ok(())
    } else {
        Err(format!("{} summed column a to {sum}, not {expected}", C::NAME).into())
    }
}

/// Checks that `codec` writes the same bytes of `input` as `reference`
///
/// # Errors
///
/// Either codec's error, or an error that names both codecs and the workload
/// when the bytes differ.
pub fn same_bytes<S: Shape, R: Workload<S>, C: Workload<S>>(
    reference: R,
    codec: C,
    input: &S::Value<'_>,
) -> Result<(), Error> {
    let expected = reference.serialize(input)?;
    let bytes = codec.serialize(input)?;

    if bytes.as_ref() == expected.as_ref() {
        Ok(())
    } else {
        Err(format!(
            "{} didn't write the bytes of the {} that {} writes",
            C::NAME,
            S::NAME,
            R::NAME
        )
        .into())
    }
}
