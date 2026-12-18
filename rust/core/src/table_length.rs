//! How `TableBuilder` and `TableSizer` count a field's bytes, as the C++
//! runtime's `table_length.hpp` does. Lengths are counted in u64, so that
//! they don't wrap at the limit of `uint32` offsets in a 32-bit usize, and
//! a vector's bytes saturate at `u64::MAX`, far past the longest table, so
//! that no count of its items or size of its strings wraps them. Each is
//! inlined, as the code it replaced was, so that it folds for the builder's
//! setter or sizer's adder that calls it.

use crate::Alignment;

/// The bytes of an array field at `offset` from the start of its table
/// before its elements: its count of `width` bytes, and the padding that
/// aligns its elements to `alignment` from the table's start.
///
/// The elements' bytes follow, which the sizer adds saturating, since it
/// multiplies their count, and the builder adds as they are, since they're
/// a slice's: saturating them here took two more instructions for each of
/// the builder's arrays.
#[allow(clippy::inline_always)]
#[inline(always)]
pub const fn array_head_bytes(offset: u64, width: u64, alignment: Alignment) -> u64 {
    // The padding depends only on the remainder, which a sum that wraps
    // keeps, and a field at such an offset saturates the table's length
    width + alignment.length_padding(offset.wrapping_add(width))
}

/// The bytes of a vector of `count` tables before its items: its count and
/// the end of each item, of `width` bytes each
#[allow(clippy::inline_always)]
#[inline(always)]
pub const fn vector_bytes(count: usize, width: u64) -> u64 {
    (count as u64).saturating_add(1).saturating_mul(width)
}

/// The bytes of a vector of `strings`: its count and the end of each
/// string, of `width` bytes each, and the strings' UTF-8 bytes
#[allow(clippy::inline_always)]
#[inline(always)]
pub fn str_vector_bytes<S: AsRef<str>>(strings: &[S], width: u64) -> u64 {
    strings
        .iter()
        .fold(vector_bytes(strings.len(), width), |length, string| {
            length.saturating_add(string.as_ref().len() as u64)
        })
}
