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

TEST(Float16, RoundsExactValuesToThemselves) {
    EXPECT_EQ(bits_of(0.0F), 0x0000);
    EXPECT_EQ(bits_of(1.0F), 0x3c00);
    EXPECT_EQ(bits_of(-2.0F), 0xc000);
    EXPECT_EQ(bits_of(0.0999755859375F), 0x2e66);
}

TEST(Float16, KeepsTheSignOfZero) {
    EXPECT_EQ(bits_of(-0.0F), 0x8000);
    EXPECT_EQ(float_bits(Float16::from_bits(0x8000)), 0x8000'0000U);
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

TEST(Float16, KeepsInfinities) {
    const auto infinity = std::numeric_limits<float>::infinity();
    EXPECT_EQ(bits_of(infinity), 0x7c00);
    EXPECT_EQ(bits_of(-infinity), 0xfc00);
    EXPECT_EQ(Float16::from_bits(0x7c00).to_float(), infinity);
    EXPECT_EQ(Float16::from_bits(0xfc00).to_float(), -infinity);
}

TEST(Float16, RoundsFrom65520ToInfinity) {
    EXPECT_EQ(bits_of(65504.0F), 0x7bff);
    EXPECT_EQ(Float16::from_bits(0x7bff).to_float(), 65504.0F);

    // Below halfway from the largest float16 to 2^16, by float's ulp there
    EXPECT_EQ(bits_of(std::nextafter(65520.0F, 0.0F)), 0x7bff);
    EXPECT_EQ(bits_of(65520.0F), 0x7c00);
    EXPECT_EQ(bits_of(-65520.0F), 0xfc00);
    EXPECT_EQ(bits_of(std::numeric_limits<float>::max()), 0x7c00);
}

TEST(Float16, RoundsSmallValuesToSubnormalsAndZeros) {
    // The smallest normal float16, 2^-14, and the largest subnormal
    EXPECT_EQ(bits_of(0x1p-14F), 0x0400);
    EXPECT_EQ(bits_of(0x3ffp-24F), 0x03ff);
    EXPECT_EQ(Float16::from_bits(0x03ff).to_float(), 0x3ffp-24F);

    // The smallest subnormal, 2^-24, and values halfway to it and to 0
    EXPECT_EQ(bits_of(0x1p-24F), 0x0001);
    EXPECT_EQ(Float16::from_bits(0x0001).to_float(), 0x1p-24F);
    EXPECT_EQ(bits_of(0x1p-25F), 0x0000);
    EXPECT_EQ(bits_of(-0x1p-25F), 0x8000);
    EXPECT_EQ(bits_of(std::nextafter(0x1p-25F, 1.0F)), 0x0001);
    EXPECT_EQ(bits_of(0x3p-25F), 0x0002);
    EXPECT_EQ(bits_of(std::numeric_limits<float>::denorm_min()), 0x0000);
    EXPECT_EQ(bits_of(-std::numeric_limits<float>::denorm_min()), 0x8000);

    // A subnormal that rounds up to the smallest normal value
    EXPECT_EQ(bits_of(std::nextafter(0x1p-14F, 0.0F)), 0x0400);
}

TEST(Float16, RoundsHalfwayToEven) {
    // 1 + 2^-11 lies halfway from 1 to 1 + 2^-10, and 1 + 3 × 2^-11 from
    // 1 + 2^-10 to 1 + 2^-9
    EXPECT_EQ(bits_of(1.0F + 0x1p-11F), 0x3c00);
    EXPECT_EQ(bits_of(1.0F + 0x3p-11F), 0x3c02);
    EXPECT_EQ(bits_of(std::nextafter(1.0F + 0x1p-11F, 2.0F)), 0x3c01);
    EXPECT_EQ(bits_of(2049.0F), 0x6800);
    EXPECT_EQ(bits_of(2051.0F), 0x6802);

    // Halfway between subnormals, and from the largest to 2^-14
    EXPECT_EQ(bits_of(0x5p-25F), 0x0002);
    EXPECT_EQ(bits_of(0x7p-25F), 0x0004);
    EXPECT_EQ(bits_of(0x7ffp-25F), 0x0400);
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
