// Arrays are read in place, as ranges of their elements, at any alignment and
// in any host byte order

#include <gtest/gtest.h>

#include <algorithm>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <numeric>
#include <ranges>
#include <vector>

#include <tafla/tafla.hpp>

#include "common/at_byte_offset.hpp"

namespace tafla::test {
namespace {

static_assert(std::ranges::random_access_range<ArrayView<float>>);
static_assert(std::ranges::sized_range<ArrayView<std::uint64_t>>);
static_assert(std::random_access_iterator<ArrayView<std::int16_t>::iterator>);
static_assert(std::ranges::forward_range<Vector::Items>);

/// Whether an `ArrayView` of `T` is a type, which it isn't of `bool`: a byte
/// other than 0 or 1 is no `bool`, so an array of bools is never viewed as
/// bools, but read into `Bools`
template <class T>
concept Viewed = requires { typename ArrayView<T>; };

static_assert(Viewed<std::uint8_t>);
static_assert(!Viewed<bool>);

/// The little-endian bytes of `values`, at `byte_offset` from an aligned
/// address
template <class T>
AtByteOffset bytes_of(const std::vector<T>& values, std::size_t byte_offset) {
    std::vector<std::uint8_t> bytes(values.size() * sizeof(T));
    for (std::size_t index = 0; index < values.size(); ++index) {
        detail::store(bytes.data() + index * sizeof(T), values[index]);
    }
    return {bytes, byte_offset};
}

TEST(ArrayView, ReadsElementsAtAnyAlignment) {
    const std::vector<std::int32_t> values{-1, 0, 0x1234'5678, INT32_MIN, INT32_MAX};

    for (std::size_t byte_offset = 0; byte_offset < 8; ++byte_offset) {
        const auto copy = bytes_of(values, byte_offset);
        const ArrayView<std::int32_t> view(copy.bytes().data(), values.size());

        EXPECT_EQ(view.size(), values.size());
        EXPECT_FALSE(view.empty());
        EXPECT_EQ(view.front(), -1);
        EXPECT_EQ(view.back(), INT32_MAX);
        EXPECT_EQ(view.to_vector(), values);
        EXPECT_TRUE(std::ranges::equal(view, values));
        EXPECT_TRUE(std::ranges::equal(view | std::views::reverse, values | std::views::reverse));
        EXPECT_EQ(view.begin()[2], 0x1234'5678);
        EXPECT_EQ(view.end() - view.begin(), 5);
        EXPECT_EQ(std::accumulate(view.begin(), view.end(), std::int64_t{0}), std::int64_t{0x1234'5678} - 2);
        EXPECT_TRUE(std::ranges::equal(view.bytes(), copy.bytes()));

        const bool in_place = detail::kHostOrder && byte_offset % alignof(std::int32_t) == 0;
        EXPECT_EQ(view.as_span().has_value(), in_place) << byte_offset;
        if (const auto span = view.as_span()) {
            EXPECT_EQ(static_cast<const void*>(span->data()), static_cast<const void*>(copy.bytes().data()));
            EXPECT_TRUE(std::ranges::equal(*span, values));
        }
    }
}

TEST(ArrayView, BytesAreAlwaysInPlace) {
    const std::vector<std::int8_t> values{-128, 0, 127};
    for (std::size_t byte_offset = 0; byte_offset < 8; ++byte_offset) {
        const auto copy = bytes_of(values, byte_offset);
        const ArrayView<std::int8_t> view(copy.bytes().data(), values.size());

        ASSERT_TRUE(view.as_span().has_value());
        EXPECT_TRUE(std::ranges::equal(*view.as_span(), values));
    }
}

TEST(ArrayView, KeepsTheBitsOfFloats) {
    const std::vector<double> values{-0.0, std::bit_cast<double>(std::uint64_t{0x7ff0'0000'0000'0001}),
                                     std::numeric_limits<double>::denorm_min()};
    const auto copy = bytes_of(values, 3);
    const ArrayView<double> view(copy.bytes().data(), values.size());

    for (std::size_t index = 0; index < values.size(); ++index) {
        EXPECT_EQ(std::bit_cast<std::uint64_t>(view[index]), std::bit_cast<std::uint64_t>(values[index]));
    }
}

TEST(ArrayView, ReadsFloat16sInPlaceAtAnyAlignmentWithTheirBits) {
    // -0, 1.5, the largest finite value, a NaN with a payload, the smallest
    // subnormal and -infinity
    const std::vector<std::uint16_t> bits{0x8000, 0x3e00, 0x7bff, 0x7d01, 0x0001, 0xfc00};
    std::vector<Float16> values;
    for (const auto value : bits) {
        values.push_back(Float16::from_bits(value));
    }

    for (std::size_t byte_offset = 0; byte_offset < 4; ++byte_offset) {
        const auto copy = bytes_of(values, byte_offset);
        const ArrayView<Float16> view(copy.bytes().data(), values.size());

        const auto read = view.to_vector();
        for (std::size_t index = 0; index < values.size(); ++index) {
            EXPECT_EQ(view[index].bits(), bits[index]) << byte_offset;
            EXPECT_EQ(read[index].bits(), bits[index]) << byte_offset;
        }
        EXPECT_EQ(view[1].to_float(), 1.5F);
        EXPECT_EQ(static_cast<float>(view.back()), -std::numeric_limits<float>::infinity());

        const bool in_place = detail::kHostOrder && byte_offset % 2 == 0;
        EXPECT_EQ(view.as_span().has_value(), in_place) << byte_offset;
        if (const auto span = view.as_span()) {
            EXPECT_EQ(static_cast<const void*>(span->data()), static_cast<const void*>(copy.bytes().data()));
            EXPECT_EQ((*span)[3].bits(), 0x7d01);
        }
    }
}

TEST(ArrayView, AnEmptyArrayHasNoElements) {
    const ArrayView<double> view;
    EXPECT_TRUE(view.empty());
    EXPECT_EQ(view.begin(), view.end());
    EXPECT_TRUE(view.to_vector().empty());
    EXPECT_THROW(static_cast<void>(view.at(0)), std::out_of_range);
}

TEST(ArrayView, AtThrowsPastTheEnd) {
    const auto copy = bytes_of(std::vector<std::uint16_t>{1, 2}, 0);
    const ArrayView<std::uint16_t> view(copy.bytes().data(), 2);
    EXPECT_EQ(view.at(1), 2);
    EXPECT_THROW(static_cast<void>(view.at(2)), std::out_of_range);
}

/// A caller's struct that can be read into an existing value but can't be
/// copied or moved into a new one
struct Assignable {
    static constexpr std::size_t SIZE = 1;
    static constexpr Alignment ALIGNMENT = Alignment::one;

    std::uint8_t value{};

    Assignable() = default;
    explicit Assignable(std::uint8_t byte) : value(byte) {}
    Assignable(const Assignable&) = delete;
    Assignable& operator=(const Assignable&) = default;

    static Assignable from_bytes(const std::uint8_t* bytes) noexcept {
        return Assignable(*bytes);
    }

    void to_bytes(std::uint8_t* bytes) const noexcept {
        *bytes = value;
    }
};

TEST(StructArray, CopiesStructsThatCanOnlyBeAssigned) {
    const std::uint8_t bytes[]{0, 1, 255};
    const StructArray<Assignable> view(bytes);
    EXPECT_TRUE(std::ranges::equal(view.to_vector(), bytes, {}, &Assignable::value));
}

}  // namespace
}  // namespace tafla::test
