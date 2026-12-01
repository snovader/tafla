//! The conversions of float16s, IEEE 754 binary16s, to and from Python's
//! floats, which are float64s, as `SPEC.md` fixes them and as the pure-Python
//! runtime's `tafla.float16` converts them. Rust 1.88, the crate's
//! `rust-version`, has no stable `f16`, so they're done on the bits.

/// 2^24, the reciprocal of the smallest subnormal float16
const SUBNORMALS: f64 = 16_777_216.0;

/// The bits of the float64s from which a float16 is infinity, 65,520,
/// halfway from the largest float16, 65,504, to 2^16, and normal, 2^-14
const OVERFLOW: u64 = 0x40ef_fe00_0000_0000;
const MIN_NORMAL: u64 = 0x3f10_0000_0000_0000;

/// The bits of `value` rounded to the nearest float16, ties to even, straight
/// from the float64: a magnitude of 65,520 or more rounds to the infinity of
/// its sign, one below the smallest normal float16, 2^-14, to its subnormals
/// and the zeros of its sign, and a NaN is the quiet NaN `0x7e00`, with its
/// sign, without its payload
pub fn bits_of(value: f64) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 48) & 0x8000) as u16;
    let magnitude = bits & !(1 << 63);

    if magnitude > f64::INFINITY.to_bits() {
        return sign | 0x7e00;
    }
    // 65,520 rounds to the even one of its two float16s, infinity, as
    // everything past it does
    if magnitude >= OVERFLOW {
        return sign | 0x7c00;
    }

    // A normal float16, from 2^-14: the exponent rebiased from 1023 to 15, and
    // the fraction's 52 bits rounded to 10, ties to even. A fraction that
    // rounds up past its 10 bits carries into the exponent, as it should, and
    // no magnitude below 65,520 carries into infinity's.
    if magnitude >= MIN_NORMAL {
        let rebiased = magnitude - ((1023 - 15) << 52);
        let truncated = rebiased >> 42;
        let rest = rebiased & ((1 << 42) - 1);
        let half = 1 << 41;
        let round_up = rest > half || (rest == half && truncated & 1 == 1);
        #[allow(clippy::cast_possible_truncation)]
        return sign | (truncated + u64::from(round_up)) as u16;
    }

    // A subnormal, a multiple of 2^-24, which the scaled magnitude counts:
    // scaling by a power of 2 is exact, and the count is at most 2^10, the
    // bits of the smallest normal float16, which it then is
    let count = (f64::from_bits(magnitude) * SUBNORMALS).round_ties_even();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = count as u16;
    sign | count
}

/// The float64 of a float16's bits, which holds it exactly, or `None` for a
/// NaN, whose conversion `struct` decides
pub fn widen(bits: u16) -> Option<f64> {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = (bits >> 10) & 0x1f;
    let fraction = bits & 0x3ff;

    match exponent {
        // Zeros and subnormals, multiples of 2^-24
        0 => Some(sign * f64::from(fraction) / SUBNORMALS),
        0x1f if fraction == 0 => Some(sign * f64::INFINITY),
        0x1f => None,
        _ => {
            let sign = u64::from(bits & 0x8000) << 48;
            let exponent = u64::from(exponent) + (1023 - 15);
            Some(f64::from_bits(
                sign | exponent << 52 | u64::from(fraction) << 42,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{bits_of, widen};

    #[test]
    fn names_the_bits_of_the_bounds() {
        assert_eq!(f64::from_bits(super::OVERFLOW), 65520.0);
        assert_eq!(f64::from_bits(super::MIN_NORMAL), 2f64.powi(-14));
    }

    #[test]
    fn rounds_to_the_nearest_float16_ties_to_even() {
        let cases: &[(f64, u16)] = &[
            (1.5, 0x3e00),
            (-1.5, 0xbe00),
            (0.1, 0x2e66),
            // Below, above and at halfway from 1 to the next float16, and
            // halfway from that to the one after
            (1.0 + 2f64.powi(-12), 0x3c00),
            (1.0 + 2f64.powi(-11) + 2f64.powi(-40), 0x3c01),
            (1.0 + 2f64.powi(-11), 0x3c00),
            (1.0 + 2f64.powi(-10) + 2f64.powi(-11), 0x3c02),
            (2049.0, 0x6800),
            (2051.0, 0x6802),
            (65504.0, 0x7bff),
            (65519.996, 0x7bff),
            (65520.0, 0x7c00),
            (-65520.0, 0xfc00),
            (1e10, 0x7c00),
            (f64::MAX, 0x7c00),
            (f64::INFINITY, 0x7c00),
            (f64::NEG_INFINITY, 0xfc00),
            (0.0, 0x0000),
            (-0.0, 0x8000),
            (2f64.powi(-14), 0x0400),
            // The largest subnormal, and halfway from it to the smallest
            // normal float16, which rounds to the even one
            (1023.0 * 2f64.powi(-24), 0x03ff),
            (1023.5 * 2f64.powi(-24), 0x0400),
            (2f64.powi(-24), 0x0001),
            (1.5 * 2f64.powi(-24), 0x0002),
            (2.5 * 2f64.powi(-24), 0x0002),
            (2f64.powi(-25), 0x0000),
            (2f64.powi(-25) + 2f64.powi(-60), 0x0001),
            (-(2f64.powi(-25)), 0x8000),
            (2f64.powi(-30), 0x0000),
            (f64::from_bits(1), 0x0000),
        ];
        for &(value, bits) in cases {
            assert_eq!(bits_of(value), bits, "{value:e}");
        }
    }

    #[test]
    fn writes_every_nan_as_the_quiet_nan_of_its_sign() {
        for nan in [
            0x7ff8_0000_0000_0000u64,
            0x7ff0_0000_0000_0001,
            0x7ffc_0000_0000_0000,
            0x7fff_ffff_ffff_ffff,
            0x7ff0_0400_0000_0000,
        ] {
            assert_eq!(bits_of(f64::from_bits(nan)), 0x7e00, "{nan:x}");
            assert_eq!(bits_of(f64::from_bits(nan | 1 << 63)), 0xfe00, "{nan:x}");
        }
    }

    #[test]
    fn widens_every_float16_but_nan_exactly() {
        for bits in 0..=u16::MAX {
            match widen(bits) {
                // A float16 rounds back to its own bits, -0 too
                Some(value) => assert_eq!(bits_of(value), bits, "{bits:x}"),
                None => assert!(bits & 0x7fff > 0x7c00, "{bits:x}"),
            }
        }
        assert_eq!(widen(0x0001), Some(2f64.powi(-24)));
        assert_eq!(widen(0x7bff), Some(65504.0));
        assert_eq!(widen(0xfc00), Some(f64::NEG_INFINITY));
    }
}
