// tafla/generated.hpp, which the code that tafla-gen generates includes,
// declares the readers and writers that the code calls, without
// TableBuilder, as the first header of a translation unit.

#include <tafla/generated.hpp>

#include <gtest/gtest.h>

#include <cstdint>
#include <string_view>

// Classes of the builder's names outside tafla, which an unqualified name
// finds beside the names that a using-directive of tafla's brings, and fails
// to compile as ambiguous if the header declares tafla's. (The writer's
// friend declarations of TableBuilder name it without declaring it to such
// lookup.)
struct TableBuilder;
struct NestedTable;

[[maybe_unused]] static void names_the_builder_unambiguously() {
    using namespace tafla;
    [[maybe_unused]] const TableBuilder* builder = nullptr;
    [[maybe_unused]] const NestedTable* nested = nullptr;
}

namespace tafla::test {
namespace {

TEST(GeneratedHeader, WritesATableWithItsWriterAndReadsItBack) {
    TableSizer sizer(2, TableLayout());
    sizer.add_float64();
    sizer.add_string("generated");

    auto writer = sizer.writer();
    writer.set_float64(0, 1.5);
    writer.set_string(1, "generated");
    const Bytes bytes = writer.finish();

    const TableReader reader(bytes, TableLayout());
    EXPECT_EQ(reader.get_float64(reader.root_offset(0)), 1.5);
    EXPECT_EQ(reader.get_string(reader.root_offset(1)), std::string_view("generated"));
}

}  // namespace
}  // namespace tafla::test
