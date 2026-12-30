// The float16 that tables store, an IEEE 754 binary16, as its bits, and its
// conversions from and to `float`.

#ifndef TAFLA_FLOAT16_HPP
#define TAFLA_FLOAT16_HPP

#include <algorithm>
#include <bit>
#include <cstddef>
#include <cstdint>

namespace tafla {

/// A float16, an IEEE 754 binary16, held as its bits: the element of the
/// arrays that `TableReader::get_float16_array()` views in place and that the
/// writers' `set_float16_array()` copies as they are. C++23's
/// `std::float16_t` is optional. `Float16` converts from and to `float` with
/// integer arithmetic, alike on every host and in constant expressions.
///
/// `Float16(value)` rounds a float to the nearest float16, and one halfway
/// between two to the one whose last bit is 0, as SPEC.md's float16 section
/// describes: a magnitude of 65,520 or more rounds to the infinity of its
/// sign, one below 2^-14 to the subnormals, multiples of 2^-24, and one of at
/// most 2^-25 to the zero of its sign. A NaN becomes the quiet NaN `0x7e00`,
/// or `0xfe00` with its sign bit set, without its payload.
///
/// It widens to a `float` exactly, and implicitly, as a `std::float16_t`
/// does, a NaN to a NaN with its payload. So two compare as the floats that
/// they widen to, where a NaN equals nothing and -0 equals 0, and `bits()`
/// tells them apart.
class Float16 {
public:
    /// +0
    constexpr Float16() noexcept = default;

    /// `value` rounded to the nearest float16, as the class describes
    constexpr explicit Float16(float value) noexcept : bits_(round(value)) {}

    /// The float16 of `bits`, as they are
    [[nodiscard]] static constexpr Float16 from_bits(std::uint16_t bits) noexcept {
        Float16 value;
        value.bits_ = bits;
        return value;
    }

    [[nodiscard]] constexpr std::uint16_t bits() const noexcept {
        return bits_;
    }

    /// The float that equals this float16, and a NaN with its payload
    [[nodiscard]] constexpr float to_float() const noexcept {
        const std::uint32_t sign = std::uint32_t{bits_ & 0x8000U} << 16;
        const std::uint32_t exponent = (bits_ >> 10) & 0x1fU;
        const std::uint32_t fraction = bits_ & 0x3ffU;

        // Rebiased from float16's exponent bias, 15, to float's, 127, with
        // the fraction's 10 bits at the top of float's 23
        std::uint32_t bits = sign;
        if (exponent == 0x1f) {
            bits |= 0x7f80'0000U | (fraction << 13);
        } else if (exponent != 0) {
            bits |= ((exponent + 112) << 23) | (fraction << 13);
        } else if (fraction != 0) {
            // A subnormal, `fraction` × 2^-24, shifted until its leading bit
            // is float's implicit one, at 2^-14
            const auto shift = static_cast<std::uint32_t>(std::countl_zero(static_cast<std::uint16_t>(fraction)) - 5);
            bits |= ((113 - shift) << 23) | (((fraction << shift) & 0x3ffU) << 13);
        }
        return std::bit_cast<float>(bits);
    }

    // Implicit, since widening is exact, as `std::float16_t`'s is
    constexpr operator float() const noexcept {
        return to_float();
    }

private:
    /// `value`'s bits rounded to the nearest float16, ties to even
    [[nodiscard]] static constexpr std::uint16_t round(float value) noexcept {
        const auto bits = std::bit_cast<std::uint32_t>(value);
        const std::uint32_t sign = (bits >> 16) & 0x8000U;
        const std::uint32_t magnitude = bits & 0x7fff'ffffU;

        // A NaN, whose payload isn't kept
        if (magnitude > 0x7f80'0000U) {
            return static_cast<std::uint16_t>(sign | 0x7e00U);
        }
        // 65,520, halfway from the largest float16 to 2^16, and up
        if (magnitude >= 0x477f'f000U) {
            return static_cast<std::uint16_t>(sign | 0x7c00U);
        }
        // From 2^-14, the smallest normal float16: rebiased from float's
        // exponent bias, 127, to float16's, 15, and rounded at the 13 bits
        // that it drops, where a carry into the exponent is the next power
        // of 2
        if (magnitude >= 0x3880'0000U) {
            const std::uint32_t rounded = magnitude + 0xfffU + ((magnitude >> 13) & 1U);
            return static_cast<std::uint16_t>(sign | ((rounded >> 13) - (112U << 10)));
        }
        // At most 2^-25, halfway to the smallest subnormal
        if (magnitude <= 0x3300'0000U) {
            return static_cast<std::uint16_t>(sign);
        }

        // A subnormal: the significand, with its implicit bit, in multiples
        // of 2^-24, where it rounds at the 14 to 24 bits below them
        const std::uint32_t significand = (magnitude & 0x7f'ffffU) | 0x80'0000U;
        const std::uint32_t shift = 126 - (magnitude >> 23);
        const std::uint32_t half = 1U << (shift - 1);
        const std::uint32_t remainder = significand & ((half << 1) - 1);

        std::uint32_t multiples = significand >> shift;
        if (remainder > half || (remainder == half && (multiples & 1U) != 0)) {
            ++multiples;
        }
        return static_cast<std::uint16_t>(sign | multiples);
    }

    std::uint16_t bits_ = 0;
};

static_assert(sizeof(Float16) == 2 && alignof(Float16) == 2, "a Float16 is the two bytes of its bits");

namespace detail {

/// NEON can shift each lane by a different count. With GCC and Clang on
/// arm64 the vectorized loop was faster starting at eight floats.
constexpr bool use_vectorized_float16([[maybe_unused]] std::size_t count) noexcept {
#if defined(__aarch64__) && defined(__ARM_NEON)
    return count >= 8;
#else
    return false;
#endif
}

/// Rounds as Float16(value) does, with the same shifts and additions for
/// every lane. The scalar constructor is faster for a float on its own.
constexpr Float16 round_float16_element(float value) noexcept {
    const auto bits = std::bit_cast<std::uint32_t>(value);
    const auto sign = (bits >> 16) & 0x8000U;
    const auto magnitude = bits & 0x7fff'ffffU;

    // Below 2^-14, remove the exponent and restore the implicit bit.
    // From 2^-14 (biased exponent 113), the same subtraction and addition
    // change the exponent bias from 127 to 15, subtracting 113 - 1.
    const auto exponent = std::min<std::uint32_t>(magnitude >> 23, 113U);
    const auto unrounded = magnitude - (exponent << 23) + (1U << 23);

    // Drop 13 bits for normals. For subnormals, round in units of 2^-24
    // by dropping 126 - exponent bits. At 25 bits (exponent 101) even
    // the largest 24-bit significand rounds to zero.
    const auto shift = 126U - std::max<std::uint32_t>(exponent, 101U);

    // Adding one less than half a unit plus the low bit we keep rounds a
    // tie to even. Clamp overflow to infinity and keep only a NaN's sign.
    const auto below_half = (1U << (shift - 1)) - 1U;
    const auto rounded = (unrounded + below_half + ((unrounded >> shift) & 1U)) >> shift;
    const auto body = magnitude > 0x7f80'0000U ? 0x7e00U : std::min<std::uint32_t>(rounded, 0x7c00U);
    return Float16::from_bits(static_cast<std::uint16_t>(sign | body));
}

}  // namespace detail

}  // namespace tafla

#endif
