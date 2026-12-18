// A translation unit that includes generated code, which includes
// tafla/generated.hpp, and then tafla/tafla.hpp, for TableBuilder, writes and
// reads tables with both.

#include "shapes/shapes.hpp"

#include <tafla/tafla.hpp>

#include <gtest/gtest.h>

#include <algorithm>
#include <cstdint>
#include <span>
#include <string_view>

namespace tafla::test {
namespace {

TEST(GeneratedThenTafla, AMessageReadsWhatTableBuilderWritesAndWritesTheSameBytes) {
    TableBuilder builder(4, TableLayout());
    builder.set_float64(1.5);
    builder.set_float64(-2.0);
    builder.set_int64(3);
    builder.set_string("point");
    const Bytes built = builder.to_bytes();

    const shapes::Point point(built);
    EXPECT_EQ(point.x(), 1.5);
    EXPECT_EQ(point.name(), std::string_view("point"));

    const Bytes serialized = shapes::PointFields{.x = 1.5, .y = -2.0, .id = 3, .name = "point"}.serialize();
    const std::span<const std::uint8_t> expected = built;
    const std::span<const std::uint8_t> actual = serialized;
    EXPECT_TRUE(std::ranges::equal(actual, expected));
}

}  // namespace
}  // namespace tafla::test
