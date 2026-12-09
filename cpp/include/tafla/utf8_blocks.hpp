// Validates UTF-8 16 bytes at a time, with NEON on little-endian AArch64 and
// with SSSE3 where the compiler targets it, which `valid_utf8()` calls for
// strings of 16 bytes or more that aren't ASCII. Checked a character at a
// time, dense text other than ASCII took 2 to 6 times as long (issue #365).
//
// The algorithm is John Keiser's and Daniel Lemire's, "Validating UTF-8 In
// Less Than One Instruction Per Byte" (2021), as simdjson implements it: each
// byte's high nibble and the nibbles of the byte before it index three
// tables, whose bits mark the errors that a pair of bytes can make, and the
// AND of the three is nonzero where a pair makes one. Only the continuations
// that the third and fourth bytes of a character must be lie beyond a pair,
// and they're compared on their own.
//
// The instruction set is chosen when the header is compiled, by the target's
// macros, as C++ has no portable detection at run time: an x86-64 build
// without `-mssse3`, or a `-march` that includes it, checks a character at a
// time. Every translation unit of a program must be compiled for the same
// target, since `valid_utf8()` would differ between them otherwise, against
// the one-definition rule.

#ifndef TAFLA_UTF8_BLOCKS_HPP
#define TAFLA_UTF8_BLOCKS_HPP

#if defined(__aarch64__) && defined(__ARM_NEON) && defined(__AARCH64EL__)
#define TAFLA_UTF8_BLOCKS 1
#include <arm_neon.h>
#elif defined(__SSSE3__)
#define TAFLA_UTF8_BLOCKS 1
#include <tmmintrin.h>
#endif

#if defined(TAFLA_UTF8_BLOCKS)

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>

#include "element.hpp"

namespace tafla::detail::utf8_blocks {

#if defined(__ARM_NEON)

using Block = uint8x16_t;

TAFLA_ALWAYS_INLINE Block load(const std::uint8_t* bytes) noexcept {
    return vld1q_u8(bytes);
}

TAFLA_ALWAYS_INLINE Block splat(std::uint8_t byte) noexcept {
    return vdupq_n_u8(byte);
}

/// The 16 bytes from byte `Start` of `previous` followed by `input`'s: with
/// 15, the byte before each of `input`'s
template <int Start>
TAFLA_ALWAYS_INLINE Block after(Block input, Block previous) noexcept {
    return vextq_u8(previous, input, Start);
}

TAFLA_ALWAYS_INLINE Block high_nibbles(Block block) noexcept {
    return vshrq_n_u8(block, 4);
}

/// The byte of `table` that each byte of `indexes` indexes, or 0 where the
/// index's high bit is set
TAFLA_ALWAYS_INLINE Block shuffle(Block table, Block indexes) noexcept {
    return vqtbl1q_u8(table, indexes);
}

TAFLA_ALWAYS_INLINE Block and_of(Block first, Block second) noexcept {
    return vandq_u8(first, second);
}

TAFLA_ALWAYS_INLINE Block or_of(Block first, Block second) noexcept {
    return vorrq_u8(first, second);
}

TAFLA_ALWAYS_INLINE Block xor_of(Block first, Block second) noexcept {
    return veorq_u8(first, second);
}

TAFLA_ALWAYS_INLINE Block saturating_sub(Block first, Block second) noexcept {
    return vqsubq_u8(first, second);
}

TAFLA_ALWAYS_INLINE bool ascii(Block block) noexcept {
    return vmaxvq_u8(block) < 0x80;
}

TAFLA_ALWAYS_INLINE bool zero(Block block) noexcept {
    return vmaxvq_u8(block) == 0;
}

#else

using Block = __m128i;

// Through memcpy, which compiles to the unaligned load, rather than a cast
// to `const __m128i*`, which -Wcast-align reports
TAFLA_ALWAYS_INLINE Block load(const std::uint8_t* bytes) noexcept {
    Block block;
    std::memcpy(&block, bytes, sizeof block);
    return block;
}

TAFLA_ALWAYS_INLINE Block splat(std::uint8_t byte) noexcept {
    return _mm_set1_epi8(static_cast<char>(byte));
}

template <int Start>
TAFLA_ALWAYS_INLINE Block after(Block input, Block previous) noexcept {
    return _mm_alignr_epi8(input, previous, Start);
}

// x86 shifts no lanes narrower than 16 bits, so the bits shifted in from the
// byte above are cleared
TAFLA_ALWAYS_INLINE Block high_nibbles(Block block) noexcept {
    return _mm_and_si128(_mm_srli_epi16(block, 4), splat(0x0f));
}

TAFLA_ALWAYS_INLINE Block shuffle(Block table, Block indexes) noexcept {
    return _mm_shuffle_epi8(table, indexes);
}

TAFLA_ALWAYS_INLINE Block and_of(Block first, Block second) noexcept {
    return _mm_and_si128(first, second);
}

TAFLA_ALWAYS_INLINE Block or_of(Block first, Block second) noexcept {
    return _mm_or_si128(first, second);
}

TAFLA_ALWAYS_INLINE Block xor_of(Block first, Block second) noexcept {
    return _mm_xor_si128(first, second);
}

TAFLA_ALWAYS_INLINE Block saturating_sub(Block first, Block second) noexcept {
    return _mm_subs_epu8(first, second);
}

TAFLA_ALWAYS_INLINE bool ascii(Block block) noexcept {
    return _mm_movemask_epi8(block) == 0;
}

TAFLA_ALWAYS_INLINE bool zero(Block block) noexcept {
    return _mm_movemask_epi8(_mm_cmpeq_epi8(block, _mm_setzero_si128())) == 0xffff;
}

#endif

// The bits of the lookup tables, each an error that a byte and the byte
// before it make. Two errors share a bit where only the third table tells
// them apart.
inline constexpr std::uint8_t kTooShort = 1 << 0;      // A lead or ASCII where a continuation must be
inline constexpr std::uint8_t kTooLong = 1 << 1;       // A continuation after ASCII
inline constexpr std::uint8_t kOverlong3 = 1 << 2;     // E0 80..9F
inline constexpr std::uint8_t kTooLarge = 1 << 3;      // F4 90..BF, or a lead of F5..FF
inline constexpr std::uint8_t kSurrogate = 1 << 4;     // ED A0..BF
inline constexpr std::uint8_t kOverlong2 = 1 << 5;     // C0 or C1
inline constexpr std::uint8_t kTooLarge1000 = 1 << 6;  // F5..FF before a continuation
inline constexpr std::uint8_t kOverlong4 = 1 << 6;     // F0 80..8F
inline constexpr std::uint8_t kTwoConts = 1 << 7;      // Two continuations, valid within a character
inline constexpr std::uint8_t kCarry = kTooShort | kTooLong | kTwoConts;

/// The errors that the byte before each byte can make, by its high nibble
inline constexpr std::array<std::uint8_t, 16> kByte1High{
    kTooLong,                                            // 0
    kTooLong,                                            // 1
    kTooLong,                                            // 2
    kTooLong,                                            // 3
    kTooLong,                                            // 4
    kTooLong,                                            // 5
    kTooLong,                                            // 6
    kTooLong,                                            // 7
    kTwoConts,                                           // 8
    kTwoConts,                                           // 9
    kTwoConts,                                           // A
    kTwoConts,                                           // B
    kTooShort | kOverlong2,                              // C
    kTooShort,                                           // D
    kTooShort | kOverlong3 | kSurrogate,                 // E
    kTooShort | kTooLarge | kTooLarge1000 | kOverlong4,  // F
};

/// The errors that the byte before each byte can make, by its low nibble
inline constexpr std::array<std::uint8_t, 16> kByte1Low{
    kCarry | kOverlong3 | kOverlong2 | kOverlong4,    // 0
    kCarry | kOverlong2,                              // 1
    kCarry,                                           // 2
    kCarry,                                           // 3
    kCarry | kTooLarge,                               // 4
    kCarry | kTooLarge | kTooLarge1000,               // 5
    kCarry | kTooLarge | kTooLarge1000,               // 6
    kCarry | kTooLarge | kTooLarge1000,               // 7
    kCarry | kTooLarge | kTooLarge1000,               // 8
    kCarry | kTooLarge | kTooLarge1000,               // 9
    kCarry | kTooLarge | kTooLarge1000,               // A
    kCarry | kTooLarge | kTooLarge1000,               // B
    kCarry | kTooLarge | kTooLarge1000,               // C
    kCarry | kTooLarge | kTooLarge1000 | kSurrogate,  // D
    kCarry | kTooLarge | kTooLarge1000,               // E
    kCarry | kTooLarge | kTooLarge1000,               // F
};

/// The bits that every continuation sets, of the errors that it makes after
/// ASCII, after C0 or C1, or as a valid continuation
inline constexpr std::uint8_t kContinuation = kTooLong | kOverlong2 | kTwoConts;

/// The errors that each byte can make after the byte before it, by its high
/// nibble
inline constexpr std::array<std::uint8_t, 16> kByte2High{
    kTooShort,                                                // 0
    kTooShort,                                                // 1
    kTooShort,                                                // 2
    kTooShort,                                                // 3
    kTooShort,                                                // 4
    kTooShort,                                                // 5
    kTooShort,                                                // 6
    kTooShort,                                                // 7
    kContinuation | kOverlong3 | kTooLarge1000 | kOverlong4,  // 8
    kContinuation | kOverlong3 | kTooLarge,                   // 9
    kContinuation | kSurrogate | kTooLarge,                   // A
    kContinuation | kSurrogate | kTooLarge,                   // B
    kTooShort,                                                // C
    kTooShort,                                                // D
    kTooShort,                                                // E
    kTooShort,                                                // F
};

/// The largest that each of the last 3 bytes of a block may be where the
/// block doesn't end within a character
inline constexpr std::array<std::uint8_t, 16> kComplete{
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0xf0 - 1, 0xe0 - 1, 0xc0 - 1,
};

/// Indexes of `shuffle()`, which from `kShifts[count]` move the first
/// `count` bytes of a block to its end, after zeros
inline constexpr std::array<std::uint8_t, 32> kShifts{
    0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80,
    0,    1,    2,    3,    4,    5,    6,    7,    8,    9,    10,   11,   12,   13,   14,   15,
};

TAFLA_ALWAYS_INLINE Block lookup(const std::array<std::uint8_t, 16>& table, Block indexes) noexcept {
    return shuffle(load(table.data()), indexes);
}

/// The errors of the block `input`, after the block `previous`: nonzero where
/// a byte and the byte before it are an error, or where a byte must be a
/// continuation of a character of 3 or 4 bytes and isn't, or is and needn't
TAFLA_ALWAYS_INLINE Block check(Block input, Block previous) noexcept {
    const Block previous_1 = after<15>(input, previous);
    const Block byte_1_high = lookup(kByte1High, high_nibbles(previous_1));
    const Block byte_1_low = lookup(kByte1Low, and_of(previous_1, splat(0x0f)));
    const Block byte_2_high = lookup(kByte2High, high_nibbles(input));
    const Block special = and_of(and_of(byte_1_high, byte_1_low), byte_2_high);

    // 0x80 where the byte 2 before is a lead of 3 bytes or more, or the byte
    // 3 before is one of 4: there, and only there, a continuation must follow
    // a continuation, which `special` marks with kTwoConts, so that the XOR
    // leaves an error where the two disagree
    const Block third = saturating_sub(after<14>(input, previous), splat(0xe0 - 0x80));
    const Block fourth = saturating_sub(after<13>(input, previous), splat(0xf0 - 0x80));
    const Block must_continue = and_of(or_of(third, fourth), splat(0x80));

    return xor_of(must_continue, special);
}

}  // namespace tafla::detail::utf8_blocks

// Clang's preserve_most convention keeps the caller's general registers, so
// that a reader that inlines `valid_utf8()` needn't save registers of its
// own in its prologue, on every path, for this call: reading a string of 16
// bytes of ASCII took 1.10 to 1.19 times as long otherwise. GCC has no such
// convention. The ABI tag names the function apart, so that a program whose
// translation units two compilers built doesn't link a call of one
// convention to a definition of the other.
#if defined(__clang__) && (defined(__x86_64__) || defined(__aarch64__))
#define TAFLA_PRESERVE_MOST [[clang::preserve_most, gnu::abi_tag("preserve_most")]]
#else
#define TAFLA_PRESERVE_MOST
#endif

namespace tafla::detail {

/// Whether the bytes from `start` to `length`, 16 or more, are UTF-8, as
/// `valid_utf8()` defines it, where those before `start` are ASCII: 64 bytes
/// at a time, skipped where they're ASCII, then 16 at a time, and then the
/// last 16 as a block that overlaps the block before it.
///
/// Out of line, so that the readers that inline `valid_utf8()` don't grow.
/// The bytes before `start` are ASCII, so the block before the first is
/// zeros, which end no character. The last block's is the 16 bytes before
/// it, which lie within a string of 32 bytes or more, and otherwise the first
/// block's bytes that precede the last block, after zeros.
TAFLA_PRESERVE_MOST TAFLA_NOINLINE inline bool valid_utf8_blocks(const std::uint8_t* bytes, std::size_t start,
                                                                 std::size_t length) noexcept {
    using namespace utf8_blocks;

    // A string mustn't end within a character, which no block after it checks
    if (bytes[length - 1] >= 0xc0 || bytes[length - 2] >= 0xe0 || bytes[length - 3] >= 0xf0) {
        return false;
    }

    Block error = splat(0);
    Block previous = splat(0);
    std::size_t index = start;
    for (; length - index >= 64; index += 64) {
        const Block a = load(bytes + index);
        const Block b = load(bytes + index + 16);
        const Block c = load(bytes + index + 32);
        const Block d = load(bytes + index + 48);
        if (ascii(or_of(or_of(a, b), or_of(c, d)))) {
            // ASCII mustn't follow a character that the previous block didn't
            // finish
            error = or_of(error, saturating_sub(previous, load(kComplete.data())));
        } else {
            error = or_of(error, check(a, previous));
            error = or_of(error, check(b, a));
            error = or_of(error, check(c, b));
            error = or_of(error, check(d, c));
        }
        previous = d;
    }

    for (; length - index >= 16; index += 16) {
        const Block input = load(bytes + index);
        error = or_of(error, check(input, previous));
        previous = input;
    }

    if (index < length) {
        // In a string shorter than 32 bytes, the block before the last is the
        // first, at `start`, whose first `length - index` bytes precede the
        // last block, after the ASCII before `start`
        const Block before =
            length >= 32 ? load(bytes + length - 32) : shuffle(previous, load(kShifts.data() + (length - index)));
        error = or_of(error, check(load(bytes + length - 16), before));
    }

    return zero(error);
}

}  // namespace tafla::detail

#endif

#endif
