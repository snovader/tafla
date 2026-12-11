//! UTF-8 validation 16 bytes at a time, with NEON on little-endian aarch64
//! and SSSE3 on x86-64, where the standard library's `str::from_utf8()`
//! checks bytes that aren't ASCII one at a time: dense text other than ASCII
//! of 64 bytes or more took 3 to 6 times as long as with SIMD (issue #365).
//! Big-endian aarch64, which no check runs, keeps `str::from_utf8()`.
//!
//! The algorithm is John Keiser's and Daniel Lemire's, "Validating UTF-8 In
//! Less Than One Instruction Per Byte" (2021), as simdjson implements it:
//! each byte's high nibble and the nibbles of the byte before it index three
//! tables, whose bits mark the errors that a pair of bytes can make, and the
//! AND of the three is nonzero where a pair makes one. Only the continuation
//! bytes that the third and fourth bytes of a character must be lie beyond a
//! pair, and they're compared on their own.
// The vector operations are functions of a trait, so that one check serves
// both instruction sets, as memchr does: on stable Rust, `#[target_feature]`
// can't be combined with `#[inline(always)]`, and the intrinsics are unsafe
// to call outside a function with the feature, even NEON, which every
// aarch64 target that Rust supports with `std` has. The operations are
// inlined into the functions below that enable the feature, or don't need
// to.
#![allow(clippy::inline_always)]
#![cfg_attr(
    not(any(
        all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ),
        target_arch = "x86_64"
    )),
    expect(
        dead_code,
        reason = "targets without SIMD read with `str::from_utf8()` alone"
    )
)]

#[cfg(any(
    all(
        target_arch = "aarch64",
        target_feature = "neon",
        target_endian = "little"
    ),
    target_arch = "x86_64"
))]
use core::str::Utf8Error;

/// Reads `bytes` as UTF-8, as `str::from_utf8()` does, with SIMD from 16
/// bytes.
///
/// # Errors
///
/// `str::from_utf8()`'s error if they aren't valid UTF-8.
// Out of line, so that the getters that call it when a string isn't ASCII
// don't grow: they're inlined into their callers, which is measured
#[cfg(any(
    all(
        target_arch = "aarch64",
        target_feature = "neon",
        target_endian = "little"
    ),
    target_arch = "x86_64"
))]
#[inline(never)]
pub fn from_utf8(bytes: &[u8]) -> Result<&str, Utf8Error> {
    // Shorter than a block, each character on its own, where SIMD took up
    // to 3.3 times as long. A jump from here to `str::from_utf8()` rather
    // than a check of their own took 1.04 to 1.13 times as long as calling
    // it directly did.
    let valid = if bytes.len() >= 16 {
        is_valid(bytes)
    } else {
        is_valid_short(bytes)
    };

    if valid {
        // SAFETY: they're valid UTF-8, as `is_valid_short()` or `is_valid()`
        // checked
        return Ok(unsafe { str::from_utf8_unchecked(bytes) });
    }

    // Bytes that aren't valid are read again, for the error's position
    str::from_utf8(bytes)
}

/// Reads bytes as UTF-8 on targets without SIMD
#[cfg(not(any(
    all(
        target_arch = "aarch64",
        target_feature = "neon",
        target_endian = "little"
    ),
    target_arch = "x86_64"
)))]
pub use core::str::from_utf8;

/// Whether `bytes`, shorter than a block, are valid UTF-8: each character in
/// turn, by the ranges of RFC 3629 that `str::from_utf8()` checks
#[cfg(any(
    all(
        target_arch = "aarch64",
        target_feature = "neon",
        target_endian = "little"
    ),
    target_arch = "x86_64"
))]
#[inline(always)]
fn is_valid_short(bytes: &[u8]) -> bool {
    let mut index = 0;
    while let Some(&first) = bytes.get(index) {
        if first < 0x80 {
            index += 1;
            continue;
        }

        // A continuation, 0x80 to 0xbf, wraps past the leads
        let Some(&Lead { width, low, span }) = LEADS.get(usize::from(first.wrapping_sub(0xc0)))
        else {
            return false;
        };
        let second = bytes
            .get(index + 1)
            .is_some_and(|&byte| byte.wrapping_sub(low) <= span);
        // The bytes after the second are continuations, of 0x80 to 0xbf
        let continues = |offset: usize| {
            bytes
                .get(index + offset)
                .is_some_and(|&byte| byte.cast_signed() < -64)
        };

        // Each width advances by its own constant, which the branch predicts,
        // rather than by `width`, which waits for the table
        match width {
            2 if second => index += 2,
            3 if second && continues(2) => index += 3,
            4 if second && continues(2) && continues(3) => index += 4,
            _ => return false,
        }
    }

    true
}

/// A character's first byte that isn't ASCII: the character's width, and the
/// range of its second byte, from `low` to `low + span`
#[derive(Clone, Copy)]
struct Lead {
    width: u8,
    low: u8,
    span: u8,
}

/// The leads of 0xc0 to 0xff, by their byte less 0xc0. Those that can't
/// start a character, 0xc0, 0xc1 and 0xf5 to 0xff, are 0 bytes wide.
const LEADS: [Lead; 64] = {
    let mut leads = [Lead {
        width: 0,
        low: 0,
        span: 0,
    }; 64];

    let mut lead = 0xc2;
    while lead <= 0xf4 {
        let (width, low, high) = match lead {
            0xc2..=0xdf => (2, 0x80, 0xbf),
            0xe0 => (3, 0xa0, 0xbf),
            0xed => (3, 0x80, 0x9f),
            0xe1..=0xef => (3, 0x80, 0xbf),
            0xf0 => (4, 0x90, 0xbf),
            0xf4 => (4, 0x80, 0x8f),
            _ => (4, 0x80, 0xbf),
        };
        leads[lead - 0xc0] = Lead {
            width,
            low,
            span: high - low,
        };
        lead += 1;
    }

    leads
};

/// Whether `bytes`, 16 or more, are valid UTF-8
#[cfg(all(
    target_arch = "aarch64",
    target_feature = "neon",
    target_endian = "little"
))]
fn is_valid(bytes: &[u8]) -> bool {
    // SAFETY: the target has NEON, as the `cfg` requires
    unsafe { validate::<core::arch::aarch64::uint8x16_t>(bytes) }
}

/// Whether `bytes`, 16 or more, are valid UTF-8, with SSSE3 where the CPU
/// has it
#[cfg(target_arch = "x86_64")]
fn is_valid(bytes: &[u8]) -> bool {
    if is_x86_feature_detected!("ssse3") {
        // SAFETY: the CPU has SSSE3
        return unsafe { validate_ssse3(bytes) };
    }

    str::from_utf8(bytes).is_ok()
}

/// Whether `bytes`, 16 or more, are valid UTF-8, with SSSE3
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
unsafe fn validate_ssse3(bytes: &[u8]) -> bool {
    // SAFETY: the CPU has SSSE3, as the caller ensures
    unsafe { validate::<core::arch::x86_64::__m128i>(bytes) }
}

// The bits of the lookup tables, each an error that a byte and the byte
// before it make. Two errors share a bit where only the third table tells
// them apart.
const TOO_SHORT: u8 = 1 << 0; // A lead or ASCII where a continuation must be
const TOO_LONG: u8 = 1 << 1; // A continuation after ASCII
const OVERLONG_3: u8 = 1 << 2; // E0 80..9F
const TOO_LARGE: u8 = 1 << 3; // F4 90..BF, or a lead of F5..FF
const SURROGATE: u8 = 1 << 4; // ED A0..BF
const OVERLONG_2: u8 = 1 << 5; // C0 or C1
const TOO_LARGE_1000: u8 = 1 << 6; // F5..FF before a continuation
const OVERLONG_4: u8 = 1 << 6; // F0 80..8F
const TWO_CONTS: u8 = 1 << 7; // Two continuations, valid in a character
const CARRY: u8 = TOO_SHORT | TOO_LONG | TWO_CONTS;

/// The errors that the byte before each byte can make, by its high nibble
// Each row is a range of the nibble that indexes the table
#[rustfmt::skip]
const BYTE_1_HIGH: [u8; 16] = [
    TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, TOO_LONG, // 0..7
    TWO_CONTS, TWO_CONTS, TWO_CONTS, TWO_CONTS, // 8..B
    TOO_SHORT | OVERLONG_2, // C
    TOO_SHORT, // D
    TOO_SHORT | OVERLONG_3 | SURROGATE, // E
    TOO_SHORT | TOO_LARGE | TOO_LARGE_1000 | OVERLONG_4, // F
];

/// The errors that the byte before each byte can make, by its low nibble
#[rustfmt::skip]
const BYTE_1_LOW: [u8; 16] = [
    CARRY | OVERLONG_3 | OVERLONG_2 | OVERLONG_4, // 0
    CARRY | OVERLONG_2, // 1
    CARRY, CARRY, // 2..3
    CARRY | TOO_LARGE, // 4
    CARRY | TOO_LARGE | TOO_LARGE_1000, CARRY | TOO_LARGE | TOO_LARGE_1000, // 5..6
    CARRY | TOO_LARGE | TOO_LARGE_1000, CARRY | TOO_LARGE | TOO_LARGE_1000, // 7..8
    CARRY | TOO_LARGE | TOO_LARGE_1000, CARRY | TOO_LARGE | TOO_LARGE_1000, // 9..A
    CARRY | TOO_LARGE | TOO_LARGE_1000, CARRY | TOO_LARGE | TOO_LARGE_1000, // B..C
    CARRY | TOO_LARGE | TOO_LARGE_1000 | SURROGATE, // D
    CARRY | TOO_LARGE | TOO_LARGE_1000, CARRY | TOO_LARGE | TOO_LARGE_1000, // E..F
];

/// The bits that every continuation sets, of the errors that it makes after
/// ASCII, after C0 or C1, or as a valid continuation
const CONTINUATION: u8 = TOO_LONG | OVERLONG_2 | TWO_CONTS;

/// The errors that each byte can make after the byte before it, by its high
/// nibble
#[rustfmt::skip]
const BYTE_2_HIGH: [u8; 16] = [
    TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, // 0..7
    CONTINUATION | OVERLONG_3 | TOO_LARGE_1000 | OVERLONG_4, // 8
    CONTINUATION | OVERLONG_3 | TOO_LARGE, // 9
    CONTINUATION | SURROGATE | TOO_LARGE, CONTINUATION | SURROGATE | TOO_LARGE, // A..B
    TOO_SHORT, TOO_SHORT, TOO_SHORT, TOO_SHORT, // C..F
];

/// The largest of each of the last 3 bytes of a block that doesn't end within
/// a character
const COMPLETE: [u8; 16] = {
    let mut complete = [255; 16];
    complete[13] = 0xf0 - 1;
    complete[14] = 0xe0 - 1;
    complete[15] = 0xc0 - 1;
    complete
};

/// The indices that move a block's first `n` bytes to its end, from byte `n`
/// of the table on: `16 - n` bytes of 0x80, which pick zeros, and then
/// `0..n`
#[rustfmt::skip]
const SHIFTED: [u8; 32] = [
    0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80,
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

/// The operations on 16 bytes that the check needs. Each is unsafe to call
/// where the target or the CPU lacks its instructions.
trait Block: Copy {
    unsafe fn load(bytes: &[u8; 16]) -> Self;
    unsafe fn splat(byte: u8) -> Self;
    /// The 16 bytes from byte `START` of `previous` followed by `self`'s:
    /// with 15, the byte before each of `self`'s
    unsafe fn after<const START: i32>(self, previous: Self) -> Self;
    unsafe fn shift_right_4(self) -> Self;
    /// The byte of `table` that each byte, less than 16, indexes
    unsafe fn lookup(self, table: &[u8; 16]) -> Self;
    /// The byte of `self` that each byte of `indices` indexes, or 0 where
    /// it's 0x80 or more
    unsafe fn shuffle(self, indices: Self) -> Self;
    unsafe fn and(self, other: Self) -> Self;
    unsafe fn or(self, other: Self) -> Self;
    unsafe fn xor(self, other: Self) -> Self;
    unsafe fn saturating_sub(self, other: Self) -> Self;
    unsafe fn is_ascii(self) -> bool;
    unsafe fn is_zero(self) -> bool;
}

/// Whether `bytes`, 16 or more, are valid UTF-8: 64 bytes at a time, skipped
/// where they're ASCII, then 16 at a time, and then the last 16 as a block
/// that overlaps the block before it.
///
/// Skipping blocks of 16 bytes of ASCII rather than 64 mispredicted on Latin
/// prose, and skipping none took 2.3 times as long on 1 KiB of ASCII with a
/// late character that isn't. A last block padded with zeros rather than
/// overlapping took up to twice the time at 33 to 63 bytes.
#[inline(always)]
unsafe fn validate<V: Block>(bytes: &[u8]) -> bool {
    let length = bytes.len();
    debug_assert!(length >= 16, "{length} bytes, which don't fill a block");

    // A string mustn't end within a character, which no block after it
    // checks
    if bytes[length - 1] >= 0xc0 || bytes[length - 2] >= 0xe0 || bytes[length - 3] >= 0xf0 {
        return false;
    }

    unsafe {
        let mut error = V::splat(0);
        let mut previous = V::splat(0);

        let (blocks, rest) = bytes.as_chunks::<16>();
        let (chunks, blocks) = blocks.as_chunks::<4>();
        for [a, b, c, d] in chunks {
            let [a, b, c, d] = [V::load(a), V::load(b), V::load(c), V::load(d)];
            if a.or(b).or(c.or(d)).is_ascii() {
                // ASCII must not follow a character that the previous block
                // didn't finish
                error = error.or(previous.saturating_sub(V::load(&COMPLETE)));
            } else {
                error = error.or(check(a, previous));
                error = error.or(check(b, a));
                error = error.or(check(c, b));
                error = error.or(check(d, c));
            }
            previous = d;
        }

        for block in blocks {
            let input = V::load(block);
            error = error.or(check(input, previous));
            previous = input;
        }

        if !rest.is_empty() {
            // SAFETY: 16 bytes or more, and 32 or more for the block before
            let last = V::load(&*bytes.as_ptr().add(length - 16).cast());
            let before = if length >= 32 {
                V::load(&*bytes.as_ptr().add(length - 32).cast())
            } else {
                // 17 to 31 bytes: the first block, which is `previous`, moved
                // to end where the last block starts, after zeros that start
                // no character. Copied into zeros instead, they called
                // `memcpy()`, for which every call saved registers, a short
                // string's too.
                let indices = &*SHIFTED.as_ptr().add(length - 16).cast();
                previous.shuffle(V::load(indices))
            };
            error = error.or(check(last, before));
        }

        error.is_zero()
    }
}

/// The errors of the block `input`, after the block `previous`: nonzero where
/// a byte and the byte before it are an error, or a byte must be a
/// continuation of a character of 3 or 4 bytes and isn't, or is and needn't
#[inline(always)]
unsafe fn check<V: Block>(input: V, previous: V) -> V {
    unsafe {
        let previous_1 = input.after::<15>(previous);
        let byte_1_high = previous_1.shift_right_4().lookup(&BYTE_1_HIGH);
        let byte_1_low = previous_1.and(V::splat(0x0f)).lookup(&BYTE_1_LOW);
        let byte_2_high = input.shift_right_4().lookup(&BYTE_2_HIGH);
        let special = byte_1_high.and(byte_1_low).and(byte_2_high);

        // 0x80 where the byte 2 before is a lead of 3 bytes or more, or the
        // byte 3 before is one of 4: there, and only there, a continuation
        // must follow a continuation, which `special` marks with TWO_CONTS,
        // so that the XOR leaves an error where the two disagree
        let third = input
            .after::<14>(previous)
            .saturating_sub(V::splat(0xe0 - 0x80));
        let fourth = input
            .after::<13>(previous)
            .saturating_sub(V::splat(0xf0 - 0x80));
        let must_continue = third.or(fourth).and(V::splat(0x80));

        must_continue.xor(special)
    }
}

#[cfg(all(
    target_arch = "aarch64",
    target_feature = "neon",
    target_endian = "little"
))]
mod neon {
    use core::arch::aarch64::{
        uint8x16_t, vandq_u8, vdupq_n_u8, veorq_u8, vextq_u8, vld1q_u8, vmaxvq_u8, vorrq_u8,
        vqsubq_u8, vqtbl1q_u8, vshrq_n_u8,
    };

    use super::Block;

    impl Block for uint8x16_t {
        #[inline(always)]
        unsafe fn load(bytes: &[u8; 16]) -> Self {
            unsafe { vld1q_u8(bytes.as_ptr()) }
        }

        #[inline(always)]
        unsafe fn splat(byte: u8) -> Self {
            unsafe { vdupq_n_u8(byte) }
        }

        #[inline(always)]
        unsafe fn after<const START: i32>(self, previous: Self) -> Self {
            unsafe { vextq_u8::<START>(previous, self) }
        }

        #[inline(always)]
        unsafe fn shift_right_4(self) -> Self {
            unsafe { vshrq_n_u8::<4>(self) }
        }

        #[inline(always)]
        unsafe fn lookup(self, table: &[u8; 16]) -> Self {
            unsafe { vqtbl1q_u8(Self::load(table), self) }
        }

        #[inline(always)]
        unsafe fn shuffle(self, indices: Self) -> Self {
            unsafe { vqtbl1q_u8(self, indices) }
        }

        #[inline(always)]
        unsafe fn and(self, other: Self) -> Self {
            unsafe { vandq_u8(self, other) }
        }

        #[inline(always)]
        unsafe fn or(self, other: Self) -> Self {
            unsafe { vorrq_u8(self, other) }
        }

        #[inline(always)]
        unsafe fn xor(self, other: Self) -> Self {
            unsafe { veorq_u8(self, other) }
        }

        #[inline(always)]
        unsafe fn saturating_sub(self, other: Self) -> Self {
            unsafe { vqsubq_u8(self, other) }
        }

        #[inline(always)]
        unsafe fn is_ascii(self) -> bool {
            unsafe { vmaxvq_u8(self) < 0x80 }
        }

        #[inline(always)]
        unsafe fn is_zero(self) -> bool {
            unsafe { vmaxvq_u8(self) == 0 }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod ssse3 {
    use core::arch::x86_64::{
        __m128i, _mm_alignr_epi8, _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128,
        _mm_movemask_epi8, _mm_or_si128, _mm_set1_epi8, _mm_setzero_si128, _mm_shuffle_epi8,
        _mm_srli_epi16, _mm_subs_epu8, _mm_xor_si128,
    };

    use super::Block;

    impl Block for __m128i {
        #[inline(always)]
        unsafe fn load(bytes: &[u8; 16]) -> Self {
            unsafe { _mm_loadu_si128(bytes.as_ptr().cast()) }
        }

        #[inline(always)]
        unsafe fn splat(byte: u8) -> Self {
            unsafe { _mm_set1_epi8(byte.cast_signed()) }
        }

        #[inline(always)]
        unsafe fn after<const START: i32>(self, previous: Self) -> Self {
            unsafe { _mm_alignr_epi8::<START>(self, previous) }
        }

        // x86 shifts no lanes narrower than 16 bits, so the bits shifted in
        // from the byte above are cleared
        #[inline(always)]
        unsafe fn shift_right_4(self) -> Self {
            unsafe { _mm_and_si128(_mm_srli_epi16::<4>(self), _mm_set1_epi8(0x0f)) }
        }

        #[inline(always)]
        unsafe fn lookup(self, table: &[u8; 16]) -> Self {
            unsafe { _mm_shuffle_epi8(Self::load(table), self) }
        }

        #[inline(always)]
        unsafe fn shuffle(self, indices: Self) -> Self {
            unsafe { _mm_shuffle_epi8(self, indices) }
        }

        #[inline(always)]
        unsafe fn and(self, other: Self) -> Self {
            unsafe { _mm_and_si128(self, other) }
        }

        #[inline(always)]
        unsafe fn or(self, other: Self) -> Self {
            unsafe { _mm_or_si128(self, other) }
        }

        #[inline(always)]
        unsafe fn xor(self, other: Self) -> Self {
            unsafe { _mm_xor_si128(self, other) }
        }

        #[inline(always)]
        unsafe fn saturating_sub(self, other: Self) -> Self {
            unsafe { _mm_subs_epu8(self, other) }
        }

        #[inline(always)]
        unsafe fn is_ascii(self) -> bool {
            unsafe { _mm_movemask_epi8(self) == 0 }
        }

        #[inline(always)]
        unsafe fn is_zero(self) -> bool {
            unsafe { _mm_movemask_epi8(_mm_cmpeq_epi8(self, _mm_setzero_si128())) == 0xffff }
        }
    }
}

// The validator, as well as the readers' tests through `from_utf8()`: bytes
// that it rejects are read again by `str::from_utf8()`, so that a validator
// that rejected valid UTF-8 would only read it slower
#[cfg(all(
    test,
    any(
        all(
            target_arch = "aarch64",
            target_feature = "neon",
            target_endian = "little"
        ),
        target_arch = "x86_64"
    )
))]
mod tests {
    use std::ops::Range;

    use proptest::{
        char,
        collection::vec,
        prelude::*,
        sample::Index,
        test_runner::{Config, RngAlgorithm},
    };

    use super::{is_valid, is_valid_short};

    proptest! {
        #![proptest_config(config())]

        /// Text of characters of every length, with bytes overwritten, cut
        /// short, and any bytes
        #[test]
        fn test_bytes_are_valid_where_the_standard_library_finds_them_valid(
            bytes in prop_oneof![
                overwritten(text(0..120)),
                cut(text(0..120)),
                vec(any::<u8>(), 16..96),
            ],
        ) {
            prop_assume!(bytes.len() >= 16);
            prop_assert_eq!(is_valid(&bytes), str::from_utf8(&bytes).is_ok());
        }

        /// Text shorter than a block, with bytes overwritten, cut short, and
        /// any bytes
        #[test]
        fn test_short_bytes_are_valid_where_the_standard_library_finds_them_valid(
            bytes in prop_oneof![
                overwritten(text(0..8)),
                cut(text(0..8)),
                vec(any::<u8>(), 0..16),
            ],
        ) {
            prop_assume!(bytes.len() < 16);
            prop_assert_eq!(is_valid_short(&bytes), str::from_utf8(&bytes).is_ok());
        }
    }

    /// Characters of 1 to 4 bytes, valid and not, and the leads of those of
    /// 2 to 4 bytes alone, at a string's start, near it, and on either side
    /// of the boundaries of the blocks of 16 bytes and the chunks of 64,
    /// after ASCII and after other characters, and before 0, 1, 13, 15, 20
    /// and 70 bytes of ASCII, are valid where `str::from_utf8()` finds them
    /// valid. A string shorter than a block is checked a character at a time,
    /// and one of 17 bytes or more that isn't a multiple of 16 ends with a
    /// block that overlaps the block before it, which starts within the
    /// character before 13 or 15 bytes, and 70 bytes of ASCII after an
    /// incomplete character skip a chunk.
    #[test]
    fn test_characters_across_blocks_are_valid_where_the_standard_library_finds_them_valid() {
        let valid = [
            "é",
            "\u{7ff}",
            "\u{800}",
            "\u{d7ff}",
            "\u{e000}",
            "\u{ffff}",
            "\u{1_0000}",
            "\u{10_ffff}",
        ];
        let invalid: [&[u8]; 14] = [
            // Continuations alone, and after a whole character
            &[0x80],
            &[0xbf],
            &[0xc3, 0xa9, 0xa9],
            &[0xe0, 0xa0, 0x80, 0x80],
            // Overlong
            &[0xc0, 0x80],
            &[0xc1, 0xbf],
            &[0xe0, 0x9f, 0xbf],
            &[0xf0, 0x8f, 0xbf, 0xbf],
            // Surrogates
            &[0xed, 0xa0, 0x80],
            &[0xed, 0xbf, 0xbf],
            // Past U+10FFFF
            &[0xf4, 0x90, 0x80, 0x80],
            &[0xf5, 0x80, 0x80, 0x80],
            &[0xff],
            &[0xfe, 0x80],
        ];

        let mut sequences: Vec<&[u8]> = invalid.to_vec();
        for character in valid {
            let bytes = character.as_bytes();
            // The character, and its first bytes, which a string can't end with
            // and ASCII can't follow
            sequences.extend((1..=bytes.len()).map(|length| &bytes[..length]));
        }

        // Under Miri, which interprets each check about 100 times slower, a
        // start on either side of each boundary, and the ends that the last
        // block and a skipped chunk check
        let (starts, afters): (&[usize], &[usize]) = if cfg!(miri) {
            (&[0, 14, 16, 30, 63, 64], &[0, 1, 15, 70])
        } else {
            (
                &[0, 1, 13, 14, 15, 16, 29, 30, 31, 61, 62, 63, 64],
                &[0, 1, 13, 15, 20, 70],
            )
        };

        for sequence in sequences {
            for &start in starts {
                for before in [ascii_of(start), text_of(start)] {
                    for &after in afters {
                        let bytes = [&before, sequence, &ascii_of(after)].concat();
                        assert_valid_as_utf8_is(&bytes);
                    }
                }
            }
        }
    }

    /// `length` bytes of ASCII
    fn ascii_of(length: usize) -> Vec<u8> {
        (b'!'..=b'~').cycle().take(length).collect()
    }

    /// `length` bytes of characters of 2, 3 and 4 bytes, and as much ASCII after
    /// them as fills the bytes that they don't
    fn text_of(length: usize) -> Vec<u8> {
        let characters = "é€𝄞".chars().cycle();
        let mut text = String::new();
        for character in characters {
            if text.len() + character.len_utf8() > length {
                break;
            }
            text.push(character);
        }

        let padding = length - text.len();
        [text.into_bytes(), ascii_of(padding)].concat()
    }

    /// The configuration of `tests/common`: 256 cases, or 6 under Miri,
    /// which keeps them from saving failures, from proptest's `XorShift`
    /// generator, which Miri seeds faster
    fn config() -> Config {
        if !cfg!(miri) {
            return Config::with_cases(256);
        }

        Config {
            failure_persistence: None,
            rng_algorithm: RngAlgorithm::XorShift,
            ..Config::with_cases(6)
        }
    }

    /// Checks that `bytes` are valid where `str::from_utf8()` finds them
    /// valid, and read as it reads them
    fn assert_valid_as_utf8_is(bytes: &[u8]) {
        let valid = str::from_utf8(bytes).is_ok();
        if bytes.len() >= 16 {
            assert_eq!(is_valid(bytes), valid, "{bytes:x?}");
        } else {
            assert_eq!(is_valid_short(bytes), valid, "{bytes:x?}");
        }
        assert_eq!(super::from_utf8(bytes), str::from_utf8(bytes));
    }

    /// Text of `characters` characters of 1 to 4 bytes in UTF-8, of which
    /// most aren't ASCII
    fn text(characters: Range<usize>) -> impl Strategy<Value = Vec<u8>> {
        let character = prop_oneof![
            2 => char::range(' ', '~'),
            1 => char::range('\u{80}', '\u{7ff}'),
            1 => char::range('\u{800}', '\u{ffff}'),
            1 => char::range('\u{1_0000}', '\u{10_ffff}'),
        ];

        vec(character, characters).prop_map(|characters| String::from_iter(characters).into_bytes())
    }

    /// Text with up to 3 bytes overwritten
    fn overwritten(text: impl Strategy<Value = Vec<u8>>) -> impl Strategy<Value = Vec<u8>> {
        (text, vec((any::<Index>(), any::<u8>()), 0..=3)).prop_map(|(mut text, overwrites)| {
            if !text.is_empty() {
                for (at, byte) in overwrites {
                    *at.get_mut(&mut text) = byte;
                }
            }
            text
        })
    }

    /// Text cut short anywhere, where a character can be incomplete
    fn cut(text: impl Strategy<Value = Vec<u8>>) -> impl Strategy<Value = Vec<u8>> {
        (text, any::<Index>()).prop_map(|(mut text, at)| {
            text.truncate(at.index(text.len() + 1));
            text
        })
    }
}
