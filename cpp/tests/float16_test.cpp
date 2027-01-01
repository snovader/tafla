// `Float16` rounds a float to the nearest float16, ties to even, as SPEC.md's
// float16 section describes, and widens to the float that it equals

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <initializer_list>
#include <limits>
#include <memory>
#include <span>
#include <type_traits>
#include <vector>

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

// Both writers must produce the same bytes as rounding each float on its
// own, including when the start of the table is unaligned.
void expect_rounded_array(std::span<const float> values) {
    TableBuilder scalars(1, TableLayout());
    scalars.set_float16_array(std::vector<Float16>(values.begin(), values.end()));
    const auto expected = scalars.to_bytes();

    TableBuilder builder(1, TableLayout());
    builder.set_float16_array(values);
    EXPECT_EQ(builder.to_bytes(), expected);

    TableSizer sizer(1, TableLayout());
    sizer.add_float16_array(values.size());
    const auto length = sizer.byte_length();
    const auto buffer = std::make_unique_for_overwrite<std::uint8_t[]>(length + 2);
    const std::span bytes(buffer.get(), length + 2);
    std::ranges::fill(bytes, 0xa5);
    const auto output = bytes.subspan(1, length);
    const auto check = [&](auto writer) {
        writer.set_float16_array(0, values);
        EXPECT_EQ(writer.finish_into(), expected.size());
        EXPECT_TRUE(std::ranges::equal(output, expected));
        EXPECT_EQ(bytes.front(), 0xa5);
        EXPECT_EQ(bytes.back(), 0xa5);
    };
    check(sizer.writer(output));
    std::ranges::fill(output, 0x5a);
    check(sizer.unchecked_writer(output));
}

TEST(Float16, ArraysRoundMixedValuesAtDifferentLengths) {
    const std::array values{-0.0F,
                            0x1p-25F,
                            -0x1.8p-24F,
                            1.0F + 0x1p-11F,
                            65520.0F,
                            -std::numeric_limits<float>::infinity(),
                            std::bit_cast<float>(0x7f80'0001U),
                            std::bit_cast<float>(0xffc1'2345U),
                            0.0F,
                            -0x1p-25F,
                            0x1p-14F,
                            1.0F + 0x3p-11F,
                            -65504.0F,
                            std::numeric_limits<float>::max(),
                            std::numeric_limits<float>::denorm_min(),
                            -0.1F,
                            0.1F};

    // Repeat the 17 values so that successive blocks start on different
    // values, with every possible number of floats left after a block.
    std::array<float, 65> repeated;
    for (std::size_t i = 0; i < repeated.size(); ++i) {
        repeated[i] = values[i % values.size()];
    }

    for (std::size_t count = 0; count <= repeated.size(); ++count) {
        SCOPED_TRACE(count);
        expect_rounded_array(std::span(repeated).first(count));
    }
}

TEST(Float16, ArraysRoundEveryMidpointAndTheFloatsOnEitherSide) {
    std::vector<float> values;
    values.reserve(0x7c00 * 6);
    for (std::uint16_t bits = 0; bits < 0x7c00; ++bits) {
        // The last midpoint is 65,520, halfway to the next power of two.
        const auto low = Float16::from_bits(bits).to_float();
        const auto high =
            bits == 0x7bff ? 65536.0F : Float16::from_bits(static_cast<std::uint16_t>(bits + 1)).to_float();
        const auto halfway = (low + high) * 0.5F;
        for (const auto value : {std::nextafter(halfway, low), halfway, std::nextafter(halfway, high)}) {
            values.push_back(value);
            values.push_back(-value);
        }
    }
    expect_rounded_array(values);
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
