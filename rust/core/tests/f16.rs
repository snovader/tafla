//! float16s: the rounding of `f32`s to them, as `SPEC.md` describes it, their
//! widening back, and their scalars and arrays in tables. Floats are compared
//! by their bits, so that -0 isn't 0 and NaNs are told apart.

mod common;

use std::cmp::Ordering;

use common::at_byte_offset;
use proptest::{num, prelude::*};
use tafla::{F16, TableBuilder, TableLayout, TableReader, TableSizer};

/// Every float16 under Miri, which interprets the tests about 100 times
/// slower, would take long, so it checks every 97th
const STEP: usize = if cfg!(miri) { 97 } else { 1 };

/// The quiet NaN that every NaN rounds to, but for its sign
const QUIET_NAN: u16 = 0x7e00;

/// The value of a positive float16's `bits` from its exponent and fraction,
/// in arithmetic that's exact for them, with `0x7c00`, infinity, as 2^16,
/// the next value past the largest float16 that rounding considers
fn positive_value(bits: u16) -> f64 {
    let exponent = i32::from(bits >> 10);
    let fraction = f64::from(bits & 0x3ff);

    match exponent {
        0 => fraction * power_of_two(-24),
        _ => (1.0 + fraction / 1024.0) * power_of_two(exponent - 15),
    }
}

/// 2^`exponent`, from its bits rather than with `powi()`, which Miri
/// computes with an error, as some platforms do
fn power_of_two(exponent: i32) -> f64 {
    let biased = u64::try_from(exponent + 1023).unwrap();
    f64::from_bits(biased << 52)
}

/// 2^`exponent` as an `f32`, which holds it exactly
#[allow(clippy::cast_possible_truncation)]
fn power_of_two_f32(exponent: i32) -> f32 {
    power_of_two(exponent) as f32
}

/// The bits of the float16 nearest to `value`, the one whose last bit is 0
/// at a tie, found among the values of `positive_value()` by search, to
/// check the runtime's conversion against
fn nearest(value: f32) -> u16 {
    let sign = if value.is_sign_negative() { 0x8000 } else { 0 };
    if value.is_nan() {
        return sign | QUIET_NAN;
    }

    let magnitude = f64::from(value.abs());
    if magnitude >= positive_value(0x7c00) {
        return sign | 0x7c00;
    }

    // The largest float16 at most the magnitude, by bisection, since the
    // values of positive bits increase with them, and the next above it
    let (mut below, mut above) = (0_u16, 0x7c00_u16);
    while above - below > 1 {
        let middle = below + (above - below) / 2;
        if positive_value(middle) <= magnitude {
            below = middle;
        } else {
            above = middle;
        }
    }

    let down = magnitude - positive_value(below);
    let up = positive_value(above) - magnitude;
    let rounded = match down.total_cmp(&up) {
        Ordering::Less => below,
        Ordering::Equal if below % 2 == 0 => below,
        Ordering::Equal | Ordering::Greater => above,
    };

    sign | rounded
}

/// Every float16 whose bits are a NaN's
const fn is_nan(bits: u16) -> bool {
    bits & 0x7fff > 0x7c00
}

#[test]
fn test_every_float16_widens_to_its_value() {
    for bits in (0..=u16::MAX).step_by(STEP) {
        let widened = F16::from_bits(bits).to_f32();
        let negative = bits & 0x8000 != 0;
        assert_eq!(widened.is_sign_negative(), negative, "{bits:#06x}");

        if is_nan(bits) {
            // A NaN keeps its payload, shifted into the float32's fraction
            let payload = u32::from(bits & 0x3ff) << 13;
            assert!(widened.is_nan(), "{bits:#06x}");
            assert_eq!(widened.to_bits() & 0x7f_ffff, payload, "{bits:#06x}");
        } else {
            let magnitude = if bits & 0x7fff == 0x7c00 {
                f64::INFINITY
            } else {
                positive_value(bits & 0x7fff)
            };
            assert_eq!(f64::from(widened.abs()), magnitude, "{bits:#06x}");
        }
    }
}

#[test]
fn test_every_float16_rounds_back_to_its_bits_but_nans_to_the_quiet_nan() {
    for bits in (0..=u16::MAX).step_by(STEP) {
        let rounded = F16::from_f32(F16::from_bits(bits).to_f32()).to_bits();
        let expected = if is_nan(bits) {
            bits & 0x8000 | QUIET_NAN
        } else {
            bits
        };

        assert_eq!(rounded, expected, "{bits:#06x}");
    }
}

/// The values halfway between each two float16s, which round to the one whose
/// last bit is 0, and the float32s just below and above them, which round to
/// the nearer. Each is exact as a float32, which holds 13 more bits.
#[test]
fn test_values_between_float16s_round_to_the_nearest_ties_to_even() {
    for bits in (0..0x7c00_u16).step_by(STEP) {
        let halfway = f64::midpoint(positive_value(bits), positive_value(bits + 1));
        #[allow(clippy::cast_possible_truncation)]
        let halfway = halfway as f32;
        let even = if bits % 2 == 0 { bits } else { bits + 1 };

        for sign in [1.0, -1.0] {
            let sign_bit = if sign < 0.0 { 0x8000 } else { 0 };
            let value = sign * halfway;
            let below = f32::from_bits(value.to_bits() - 1);
            let above = f32::from_bits(value.to_bits() + 1);

            assert_eq!(F16::from_f32(value).to_bits(), sign_bit | even, "{value}");
            assert_eq!(F16::from_f32(below).to_bits(), sign_bit | bits, "{below}");
            assert_eq!(
                F16::from_f32(above).to_bits(),
                sign_bit | (bits + 1),
                "{above}"
            );
        }
    }
}

proptest! {
    #![proptest_config(common::config())]

    /// Any float32, NaNs with any payload among them, rounds to the nearest
    /// float16, as `nearest()` finds it
    #[test]
    fn test_any_float32_rounds_to_the_nearest_float16(
        value in num::f32::ANY | num::f32::SIGNALING_NAN,
    ) {
        prop_assert_eq!(F16::from_f32(value).to_bits(), nearest(value));
    }

    /// Float32s near the float16s' range, where every rounding happens
    #[test]
    fn test_float32s_within_the_float16s_range_round_to_the_nearest(
        magnitude in 0x3200_0000_u32..0x4780_0100,
        negative in any::<bool>(),
    ) {
        let value = f32::from_bits(magnitude | if negative { 0x8000_0000 } else { 0 });

        prop_assert_eq!(F16::from_f32(value).to_bits(), nearest(value));
    }
}

#[test]
fn test_round_signed_zero_infinities_and_limits() {
    let cases: [(f32, u16); 16] = [
        (0.0, 0x0000),
        (-0.0, 0x8000),
        (f32::INFINITY, 0x7c00),
        (f32::NEG_INFINITY, 0xfc00),
        (65_504.0, 0x7bff),
        (-65_504.0, 0xfbff),
        (65_520.0, 0x7c00),
        (f32::MAX, 0x7c00),
        (f32::MIN, 0xfc00),
        (power_of_two_f32(-14), 0x0400),
        (power_of_two_f32(-24), 0x0001),
        (-power_of_two_f32(-24), 0x8001),
        (power_of_two_f32(-25), 0x0000),
        (-power_of_two_f32(-25), 0x8000),
        // A float32 subnormal, and the least normal float32, both far below
        // the smallest float16
        (f32::from_bits(0x8000_0001), 0x8000),
        (f32::MIN_POSITIVE, 0x0000),
    ];

    for (value, bits) in cases {
        assert_eq!(F16::from_f32(value).to_bits(), bits, "{value}");
    }
}

#[test]
fn test_round_every_nan_to_the_quiet_nan_of_its_sign() {
    let nans: [(u32, u16); 6] = [
        (f32::NAN.to_bits(), 0x7e00),
        ((-f32::NAN).to_bits(), 0xfe00),
        // Signaling, and with payloads that a native conversion would keep
        // the top bits of
        (0x7f80_0001, 0x7e00),
        (0x7fbf_ffff, 0x7e00),
        (0x7fc1_2345, 0x7e00),
        (0xffff_ffff, 0xfe00),
    ];

    for (nan, bits) in nans {
        let value = f32::from_bits(nan);
        assert_eq!(F16::from_f32(value).to_bits(), bits, "{nan:#010x}");
        assert_eq!(
            F16::f32_to_le_bytes(value),
            bits.to_le_bytes(),
            "{nan:#010x}"
        );
    }
}

#[test]
fn test_compare_and_format_as_the_widened_f32() {
    let nan = F16::from_bits(0x7e00);
    assert_ne!(nan, nan);
    assert_eq!(F16::from_bits(0x8000), F16::from_bits(0x0000));
    assert!(F16::from_f32(1.5) < F16::from_f32(2.0));
    assert_eq!(format!("{:?}", F16::from_f32(1.5)), "1.5");
    assert_eq!(F16::from_f32(-0.25).to_string(), "-0.25");
    assert_eq!(
        f64::from(F16::from_bits(0x3555)),
        f64::from(F16::from_bits(0x3555).to_f32())
    );
    assert_eq!(F16::default().to_bits(), 0);
}

#[test]
fn test_write_and_read_float16_scalars() {
    let values = [1.5, -0.0, f32::NAN, 0.1];
    let bits = [0x3e00_u16, 0x8000, 0x7e00, 0x2e66];

    let mut builder = TableBuilder::new(5, TableLayout::DEFAULT).unwrap();
    builder.set_u8(7).unwrap();
    for value in values {
        builder.set_f16(value).unwrap();
    }
    let bytes = builder.to_bytes().unwrap();

    // Unpadded, after the uint8 at 20, from an odd position
    let written: Vec<u8> = bits.iter().flat_map(|bits| bits.to_le_bytes()).collect();
    assert_eq!(bytes[21..], written);

    let mut sizer = TableSizer::new(5, TableLayout::DEFAULT).unwrap();
    sizer.add_u8();
    for _ in values {
        sizer.add_f16();
    }
    let mut writer = sizer.writer().unwrap();
    writer.set_u8(0, 7);
    for (index, value) in values.into_iter().enumerate() {
        writer.set_f16(index + 1, value);
    }
    assert_eq!(writer.into_bytes(), Ok(bytes.clone()));

    let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    for (index, bits) in bits.into_iter().enumerate() {
        let read = reader.get_f16(reader.root_offset(index + 1).unwrap());
        let expected = F16::from_bits(bits).to_f32().to_bits();
        assert_eq!(read.map(f32::to_bits), Ok(expected), "{index}");
    }
}

#[test]
fn test_write_float16_arrays_as_their_bits_aligned_to_2() {
    // A NaN's payload too, since arrays take float16s rather than f32s
    let values = [0x3e00, 0x7d01, 0x8001].map(F16::from_bits);

    let mut builder = TableBuilder::new(4, TableLayout::DEFAULT).unwrap();
    builder.set_u8(7).unwrap();
    builder.set_f16_array(&values).unwrap();
    builder.set_f16_array(Vec::new()).unwrap();
    builder.set_f16_array(values.to_vec()).unwrap();
    let bytes = builder.to_bytes().unwrap();

    // After the offsets and the uint8 at 16, a byte of padding, so that the
    // elements start at 22, a multiple of 2, and then the empty array's
    // count and the owned array's, whose elements start at 36
    let elements = [0x00, 0x3e, 0x01, 0x7d, 0x01, 0x80];
    let mut expected = vec![7, 0, 3, 0, 0, 0];
    expected.extend(elements);
    expected.extend([0, 0, 0, 0, 3, 0, 0, 0]);
    expected.extend(elements);
    assert_eq!(bytes[16..], expected);

    let mut sizer = TableSizer::new(4, TableLayout::DEFAULT).unwrap();
    sizer.add_u8();
    sizer.add_f16_array(3);
    sizer.add_f16_array(0);
    sizer.add_f16_array(3);
    let mut writer = sizer.writer().unwrap();
    writer.set_u8(0, 7);
    writer.set_f16_array(1, &values);
    writer.set_f16_array(2, &[]);
    writer.set_f16_array(3, &values);
    assert_eq!(writer.into_bytes(), Ok(bytes));
}

/// An array of float16s reads its elements at any address, and in place
/// where they're aligned on a little-endian host
#[test]
fn test_read_float16_arrays_at_any_alignment() {
    let bits = [0x3e00_u16, 0x7d01, 0x8001, 0xfc00];
    let mut bytes = vec![4, 0, 0, 0];
    bytes.extend(bits.iter().flat_map(|bits| bits.to_le_bytes()));

    for byte_offset in 0..8 {
        let shifted = at_byte_offset(&bytes, byte_offset);
        let reader = TableReader::new(shifted.bytes(), TableLayout::DEFAULT);
        let array = reader.get_f16_array(0).unwrap();

        let read: Vec<u16> = array.iter().map(F16::to_bits).collect();
        assert_eq!(read, bits, "{byte_offset}");
        assert_eq!(array.get(3).map(F16::to_f32), Some(f32::NEG_INFINITY));
        assert_eq!(array.get(4).map(F16::to_bits), None);

        let copied: Vec<u16> = array.to_cow().iter().map(|value| value.to_bits()).collect();
        assert_eq!(copied, bits, "{byte_offset}");
        let copied: Vec<u16> = array.to_vec().into_iter().map(F16::to_bits).collect();
        assert_eq!(copied, bits, "{byte_offset}");

        let in_place = cfg!(target_endian = "little") && byte_offset % 2 == 0;
        assert_eq!(array.as_slice().is_some(), in_place, "{byte_offset}");
    }
}
