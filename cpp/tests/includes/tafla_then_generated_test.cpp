// A translation unit that includes tafla/tafla.hpp before tafla/generated.hpp
// and generated code, whose include of the runtime then adds nothing.

#include <tafla/tafla.hpp>

#include <tafla/generated.hpp>

#include "shapes/shapes.hpp"

#include <gtest/gtest.h>

#include <string_view>

namespace tafla::test {
namespace {

TEST(TaflaThenGenerated, AMessageReadsWhatTableBuilderWrites) {
    TableBuilder builder(4, TableLayout());
    builder.set_float64(1.5);
    builder.set_float64(-2.0);
    builder.set_int64(3);
    builder.set_string("point");
    const Bytes bytes = builder.to_bytes();

    const shapes::Point point(bytes);
    EXPECT_EQ(point.id(), 3);
    EXPECT_EQ(point.name(), std::string_view("point"));
}

}  // namespace
}  // namespace tafla::test
