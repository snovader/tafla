use std::{borrow::Cow, cmp::Ordering, fmt, slice};

/// A float16, an IEEE 754 binary16, as a table stores it: its bits, which
/// [`F16::to_f32()`] widens exactly and [`F16::from_f32()`] rounds a float32
/// to.
///
/// It's the element of an array of float16s, which
/// [`TableReader::get_f16_array()`](crate::TableReader::get_f16_array) reads
/// in place as an [`ArrayView`](crate::ArrayView) and the array setters take
/// as a slice, written as their bits. Scalar getters and setters of float16s
/// return and take an `f32`. Rust's own `f16` isn't stable in the crate's
/// minimum Rust version, so the conversions are the crate's own.
///
/// Comparisons are those of the `f32`s that the values widen to, so a NaN
/// equals nothing, and -0 equals 0. [`F16::to_bits()`] tells them apart.
///
/// ```
/// use tafla::F16;
///
/// let value = F16::from_f32(0.1);
/// assert_eq!(value.to_bits(), 0x2e66);
/// assert_eq!(value.to_f32(), 0.099975586);
/// assert_eq!(F16::from_f32(65_520.0).to_f32(), f32::INFINITY);
/// ```
#[derive(Clone, Copy, Default)]
#[repr(transparent)]
pub struct F16(u16);

impl F16 {
    /// The float16 of `bits`, unconverted, NaNs' payloads too
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// The bits of the float16
    pub const fn to_bits(self) -> u16 {
        self.0
    }

    /// The float16 of little-endian `bytes`, as a table stores it
    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }

    /// The float16's bytes, little-endian, as a table stores it
    pub const fn to_le_bytes(self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    /// Rounds `value` to the nearest float16, as `SPEC.md` describes: a value
    /// halfway between two float16s to the one whose last bit is 0, a
    /// magnitude of 65,520 or more to the infinity of its sign, one below
    /// the smallest normal float16, 2^-14, to its subnormals, and one of at
    /// most 2^-25 to the zero of its sign. A NaN is the quiet NaN `0x7e00`,
    /// or `0xfe00` when its sign bit is set, without its payload.
    // The bits of a float16 are those of the float32 shifted by 13, with the
    // exponent's bias of 127 made 15, so each case is a range of the
    // float32's magnitude
    #[allow(clippy::cast_possible_truncation)]
    pub const fn from_f32(value: f32) -> Self {
        let bits = value.to_bits();
        let sign = (bits >> 16) as u16 & 0x8000;
        let magnitude = bits & 0x7fff_ffff;

        let rounded = if magnitude > F32_INFINITY {
            QUIET_NAN
        } else if magnitude >= OVERFLOW {
            INFINITY
        } else if magnitude >= MIN_NORMAL {
            // The exponent rebiased, and the 13 bits that a float16 doesn't
            // hold rounded off, to even at a tie: a carry out of the
            // fraction increments the exponent, as the next float16 has it
            let rebiased = magnitude - (BIAS_DIFFERENCE << 23);
            let even = (rebiased >> 13) & 1;
            ((rebiased + 0x0fff + even) >> 13) as u16
        } else if magnitude > UNDERFLOW {
            subnormal(magnitude)
        } else {
            0
        };

        Self(sign | rounded)
    }

    /// The float16 widened to an `f32`, which holds every float16 exactly. A
    /// NaN is a NaN of the same sign, whose payload is the float16's.
    pub const fn to_f32(self) -> f32 {
        let sign = ((self.0 & 0x8000) as u32) << 16;
        let exponent = ((self.0 >> 10) & 0x1f) as u32;
        let fraction = (self.0 & 0x3ff) as u32;

        let magnitude = match exponent {
            0 if fraction == 0 => 0,
            // A subnormal, fraction × 2^-24, normalized: its highest bit,
            // `top`, is the float32's implicit bit
            0 => {
                let top = fraction.ilog2();
                let exponent = top + 127 - 24;
                (exponent << 23) | ((fraction << (23 - top)) & 0x7f_ffff)
            }
            0x1f => F32_INFINITY | (fraction << 13),
            _ => ((exponent + BIAS_DIFFERENCE) << 23) | (fraction << 13),
        };

        f32::from_bits(sign | magnitude)
    }

    /// The `f32` that the little-endian `bytes` of a float16 widen to, as
    /// [`F16::from_le_bytes()`] and [`F16::to_f32()`] read it, for the code
    /// that tafla-gen generates, which reads structs at fixed offsets
    pub const fn f32_from_le_bytes(bytes: [u8; 2]) -> f32 {
        Self::from_le_bytes(bytes).to_f32()
    }

    /// The little-endian bytes of `value` rounded to a float16, as
    /// [`F16::from_f32()`] rounds it, for the code that tafla-gen generates,
    /// which writes structs at fixed offsets
    pub const fn f32_to_le_bytes(value: f32) -> [u8; 2] {
        Self::from_f32(value).to_le_bytes()
    }
}

/// The bits of float16s, which `TableBuilder` records as an array of
/// `u16`s, since they're written alike: borrowed as the same slice, or the
/// elements of a `Vec` that's owned converted in its allocation
pub fn bits_of(values: Cow<'_, [F16]>) -> Cow<'_, [u16]> {
    match values {
        Cow::Borrowed(values) => {
            let pointer = values.as_ptr().cast::<u16>();

            // SAFETY: An `F16` is a transparent `u16`, so a slice of them is a
            // slice of `u16`s of the same length, borrowed for as long
            Cow::Borrowed(unsafe { slice::from_raw_parts(pointer, values.len()) })
        }
        Cow::Owned(values) => Cow::Owned(values.into_iter().map(F16::to_bits).collect()),
    }
}

/// The difference between a float32's exponent bias, 127, and a float16's, 15
const BIAS_DIFFERENCE: u32 = 127 - 15;

/// The bits of a float32's infinity, past which its magnitudes are NaNs
const F32_INFINITY: u32 = 0x7f80_0000;

/// 65,520, halfway from the largest float16 to 2^16, from which float32s
/// round to infinity
const OVERFLOW: u32 = 0x477f_f000;

/// 2^-14 as a float32, the smallest normal float16
const MIN_NORMAL: u32 = 0x3880_0000;

/// 2^-25 as a float32, half the smallest subnormal float16, up to which
/// float32s round to 0
const UNDERFLOW: u32 = 0x3300_0000;

/// A float16's infinity
const INFINITY: u16 = 0x7c00;

/// The quiet NaN that every NaN is written as, but for its sign
const QUIET_NAN: u16 = 0x7e00;

/// The float16 bits of a float32 `magnitude` between 2^-25 and 2^-14, a
/// multiple of 2^-24 rounded to even at a tie, which is 2^-14 itself, the
/// smallest normal float16, for those that round up to it
#[allow(clippy::cast_possible_truncation)]
const fn subnormal(magnitude: u32) -> u16 {
    // The significand with its implicit bit, a multiple of 2^-24 shifted
    // left by `shift`: 24 for 2^-25, whose exponent is 102, down to 14
    let significand = (magnitude & 0x7f_ffff) | 0x80_0000;
    let shift = 126 - (magnitude >> 23);

    let multiple = significand >> shift;
    let remainder = significand & ((1 << shift) - 1);
    let half = 1 << (shift - 1);
    let up = remainder > half || (remainder == half && multiple & 1 == 1);

    (if up { multiple + 1 } else { multiple }) as u16
}

impl From<F16> for f32 {
    fn from(value: F16) -> Self {
        value.to_f32()
    }
}

impl From<F16> for f64 {
    fn from(value: F16) -> Self {
        Self::from(value.to_f32())
    }
}

impl PartialEq for F16 {
    fn eq(&self, other: &Self) -> bool {
        self.to_f32() == other.to_f32()
    }
}

impl PartialOrd for F16 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        self.to_f32().partial_cmp(&other.to_f32())
    }
}

/// As the `f32` that it widens to
impl fmt::Debug for F16 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_f32(), f)
    }
}

/// As the `f32` that it widens to
impl fmt::Display for F16 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.to_f32(), f)
    }
}
