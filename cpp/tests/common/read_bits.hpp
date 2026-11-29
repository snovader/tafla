// The bits of a scalar read as a value, which 32-bit x86 may quiet when it's
// a signalling NaN, and of the float that a float16 widens to

#ifndef TAFLA_TEST_READ_BITS_HPP
#define TAFLA_TEST_READ_BITS_HPP

#include <bit>
#include <cmath>
#include <cstdint>
#include <type_traits>

#include <tafla/element.hpp>

namespace tafla::test {

/// The bits of the float that the float16 of `bits` equals, as IEEE 754
/// defines both, computed with `std::ldexp()` rather than with `Float16`'s
/// conversion, which the tests check: a NaN keeps its sign, and its payload at
/// the top of the float's
inline std::uint32_t widened_float16(std::uint16_t bits) {
    const std::uint32_t sign = std::uint32_t{bits & 0x8000U} << 16;
    const int exponent = (bits >> 10) & 0x1f;
    const int fraction = bits & 0x3ff;

    if (exponent == 0x1f) {
        return sign | 0x7f80'0000U | static_cast<std::uint32_t>(fraction) << 13;
    }

    // A subnormal is `fraction` × 2^-24, and a normal value has an implicit
    // leading bit
    const float magnitude = exponent == 0 ? std::ldexp(static_cast<float>(fraction), -24)
                                          : std::ldexp(static_cast<float>(fraction + 0x400), exponent - 25);
    return sign | std::bit_cast<std::uint32_t>(magnitude);
}

/// Whether the host's ABI passes floats through x87 registers, which quiet a
/// signalling NaN as they load it: 32-bit x86, which returns floats and
/// doubles on the x87 stack. Whether a value read passes through them
/// depends on the compiler's code, so it keeps its bits or is quieted.
inline constexpr bool kX87Floats =
#if defined(__i386__) || defined(_M_IX86)
    true;
#else
    false;
#endif

/// Whether `read`, the bits of a `T` read as a value, are `expected`, or, for
/// a float on a host of x87 floats, `expected` quieted where it's a
/// signalling NaN
template <class T>
bool same_read_bits(detail::BitsOf<T> read, detail::BitsOf<T> expected) {
    if (read == expected) {
        return true;
    }

    if constexpr (kX87Floats && std::is_floating_point_v<T>) {
        using Bits = detail::BitsOf<T>;
        constexpr int mantissa = sizeof(T) == 4 ? 23 : 52;
        constexpr Bits quiet = Bits{1} << (mantissa - 1);
        constexpr Bits exponent = ((Bits{1} << (8 * sizeof(T) - 1 - mantissa)) - 1) << mantissa;
        constexpr Bits fraction = (Bits{1} << mantissa) - 1;

        const bool signalling =
            (expected & exponent) == exponent && (expected & fraction) != 0 && (expected & quiet) == 0;
        return signalling && read == (expected | quiet);
    }
    return false;
}

}  // namespace tafla::test

#endif
