// `Float16` rounds a float to the nearest float16, ties to even, as SPEC.md's
// float16 section describes, and widens to the float that it equals

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <bit>
#include <cmath>
#include <cstdint>
#include <initializer_list>
#include <limits>
#include <type_traits>

#include <tafla/tafla.hpp>

#include "common/read_bits.hpp"

namespace tafla::test {
namespace {

static_assert(std::is_trivially_copyable_v<Float16>);
static_assert(sizeof(Float16) == 2);

// Both conversions are constant expressions
static_assert(Float16(1.5F).bits() == 0x3e00);
static_assert(Float16::from_bits(0x3e00).to_float() == 1.5F);
static_assert(Float16().bits() == 0);

// Rounding is explicit, and widening implicit, since it's exact
static_assert(!std::is_convertible_v<float, Float16>);
static_assert(std::is_convertible_v<Float16, float>);

std::uint16_t bits_of(float value) {
    return Float16(value).bits();
}

std::uint32_t float_bits(Float16 value) {
    return std::bit_cast<std::uint32_t>(value.to_float());
}

TEST(Float16, WritesEveryNaNAsTheQuietNaNOfItsSign) {
    const auto quiet = std::numeric_limits<float>::quiet_NaN();
    const auto signalling = std::numeric_limits<float>::signaling_NaN();

    EXPECT_EQ(bits_of(quiet), 0x7e00);
    EXPECT_EQ(bits_of(-quiet), 0xfe00);
    EXPECT_EQ(bits_of(signalling), 0x7e00);

    // Payloads in the bits that a float16 keeps and in those it doesn't
    EXPECT_EQ(bits_of(std::bit_cast<float>(0x7fbf'e000U)), 0x7e00);
    EXPECT_EQ(bits_of(std::bit_cast<float>(0x7f80'0001U)), 0x7e00);
    EXPECT_EQ(bits_of(std::bit_cast<float>(0xffff'ffffU)), 0xfe00);
}

TEST(Float16, WidensNaNsWithTheirSignAndPayload) {
    for (const std::uint16_t bits : std::initializer_list<std::uint16_t>{0x7e00, 0xfe00, 0x7c01, 0x7d01, 0xffff}) {
        const auto value = Float16::from_bits(bits).to_float();
        EXPECT_TRUE(std::isnan(value)) << bits;
        EXPECT_TRUE(same_read_bits<float>(std::bit_cast<std::uint32_t>(value), widened_float16(bits))) << bits;
    }
}

TEST(Float16, EveryFloat16WidensAndRoundsBackToItself) {
    for (std::uint32_t bits = 0; bits <= 0xffff; ++bits) {
        const auto value = Float16::from_bits(static_cast<std::uint16_t>(bits));
        ASSERT_TRUE(same_read_bits<float>(float_bits(value), widened_float16(value.bits()))) << bits;

        const bool nan = (bits & 0x7c00) == 0x7c00 && (bits & 0x3ff) != 0;
        const auto expected = nan ? (bits & 0x8000) | 0x7e00 : bits;
        ASSERT_EQ(Float16(value.to_float()).bits(), expected) << bits;
    }
}

// A float rounds to one of the two float16s around it, the nearer, or the
// even one when it's halfway, and to infinity from 65,520
RC_GTEST_PROP(Float16, RoundsAnyFloatToTheNearestFloat16, (std::uint32_t float_bits)) {
    const auto value = std::bit_cast<float>(float_bits);
    RC_PRE(!std::isnan(value));

    const auto rounded = Float16(value);
    const double magnitude = std::fabs(static_cast<double>(value));
    RC_ASSERT(std::signbit(rounded.to_float()) == std::signbit(value));

    if (magnitude >= 65520.0) {
        RC_ASSERT(std::isinf(rounded.to_float()));
        return;
    }

    // The float16s below and above the value's magnitude, which a float16 of
    // the same sign holds exactly in a double
    const auto down = static_cast<std::uint16_t>(rounded.bits() & 0x7fff);
    const double at = static_cast<double>(Float16::from_bits(down).to_float());
    const auto other = static_cast<std::uint16_t>(at > magnitude ? down - 1 : down + 1);
    const double neighbour = static_cast<double>(Float16::from_bits(other).to_float());

    const double error = std::fabs(at - magnitude);
    const double other_error = std::fabs(neighbour - magnitude);
    RC_ASSERT(error <= other_error);
    if (error == other_error && error != 0) {
        RC_ASSERT((down & 1) == 0);
    }
}

}  // namespace
}  // namespace tafla::test
