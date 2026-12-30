// The code generated from `schemas/shapes.tafla` takes the properties of
// every message and struct, which `message_properties.hpp` and
// `struct_properties.hpp` check. Its enums are the integers that the schema
// names, a generic fields struct writes views of the caller's own items, its
// views read each item when it's asked for, in place, and a table nested in
// a field reads from its own start.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <limits>
#include <ranges>
#include <span>
#include <stdexcept>
#include <type_traits>
#include <utility>
#include <vector>

#include "common/given_bytes.hpp"
#include "message_properties.hpp"
#include "shapes_messages.hpp"
#include "struct_properties.hpp"

namespace tafla::test {
namespace {

INSTANTIATE_TYPED_TEST_SUITE_P(Shapes, GeneratedMessage, ShapesMessages::Types, EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(Shapes, GeneratedVersionedMessage, VersionedMessages<ShapesMessages>::Types, EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(Shapes, GeneratedStruct, ShapesStructs::Types, EntryNames);

TEST(GeneratedShapes, ListsEveryMessageAndStruct) {
    expect_lists_every_message_and_struct<ShapesMessages, ShapesStructs>("shapes");
}

/// Each enum's values are constants of its integer type, the integers that
/// the schema gives them
TEST(GeneratedShapes, EnumValuesAreTheIntegersThatTheSchemaNames) {
    static_assert(std::is_same_v<std::underlying_type_t<shapes::Priority>, std::int8_t>);
    static_assert(std::to_underlying(shapes::Priority::low) == -1);
    static_assert(std::to_underlying(shapes::Priority::normal) == 0);
    static_assert(std::to_underlying(shapes::Priority::high) == 1);

    static_assert(std::is_same_v<std::underlying_type_t<shapes::State>, std::uint16_t>);
    static_assert(std::to_underlying(shapes::State::waiting) == 0);
    static_assert(std::to_underlying(shapes::State::running) == 1);
    static_assert(std::to_underlying(shapes::State::done) == 2);
    static_assert(std::to_underlying(shapes::State::failed) == 1000);
}

/// An item of the caller's own, which converts into the generated fields
struct OwnItem {
    float value;
    float first;
    float second;

    operator shapes::ItemFields() const {
        return {.value = value, .pair = {.first = first, .second = second}};
    }
};

/// The generic fields struct writes a view of the caller's own items, which
/// it converts into their fields as it writes them, as `ItemListFields`
/// writes a span of the fields: through `std::views::transform()`, and
/// through the items' own conversion
RC_GTEST_PROP(GeneratedShapes, AnItemListIsWrittenFromAViewOfOtherItemsAsFromTheirFields, ()) {
    const auto list = *shapes_messages::ItemList::values();
    std::vector<OwnItem> own;
    own.reserve(list.size());
    for (const auto& item : list) {
        own.push_back({.value = item.value, .first = item.pair.first, .second = item.pair.second});
    }
    const auto expected = shapes::ItemListFields{.items = list}.serialize();

    const auto fields_of = [](const OwnItem& item) { return static_cast<shapes::ItemFields>(item); };
    const shapes::generic::ItemListFields transformed{.items = own | std::views::transform(fields_of)};
    const shapes::generic::ItemListFields converted{.items = std::span<const OwnItem>(own)};

    RC_ASSERT(transformed.serialize() == expected);
    RC_ASSERT(converted.serialize() == expected);
    RC_ASSERT(written_into_any_bytes(transformed, expected.span()));
    RC_ASSERT(written_into_any_bytes(converted, expected.span()));
}

#if __cpp_lib_ranges_zip >= 202110L
/// The columns in tafla-gen's README, with no intermediate list of rows
TEST(GeneratedShapes, AnItemListIsWrittenFromColumnsAsFromItsFields) {
    const float values[]{1, 2};
    const float first[]{0.5F, 1.5F};
    const float second[]{1.5F, 2.5F};
    const auto item = [](float value, float a, float b) {
        return shapes::ItemFields{.value = value, .pair = {.first = a, .second = b}};
    };
    const auto items = std::views::zip_transform(item, values, first, second);
    const shapes::generic::ItemListFields fields{.items = items};

    const shapes::ItemFields rows[]{{1, {0.5F, 1.5F}}, {2, {1.5F, 2.5F}}};
    const auto expected = shapes::ItemListFields{.items = rows}.serialize();
    EXPECT_EQ(fields.serialize(), expected);
}
#endif

/// Items are read in place, so an item whose offsets lead past its end reads
/// the bytes after it, within its item list's bytes, as every target reads it
TEST(GeneratedShapes, AnItemIsReadInPlacePastItsEndWithinTheBytesOfItsItemList) {
    const std::vector<shapes::ItemFields> list{
        {.value = 1.0F, .pair = {.first = 2.0F, .second = 3.0F}},
        {.value = 4.0F, .pair = {.first = 5.0F, .second = 6.0F}},
    };
    auto bytes = shapes::ItemListFields{.items = list}.serialize().to_vector();

    // The first item's offset of its value, at the start of the item, points
    // at the second item's value
    const TableReader reader(bytes, TableLayout());
    const auto vector = reader.get_vector(reader.root_offset(0));
    const auto first = static_cast<std::size_t>(vector.get(0).data() - bytes.data());
    const auto second = static_cast<std::size_t>(vector.get(1).data() - bytes.data());
    const auto value = second - first + 8;
    detail::store(bytes.data() + first, static_cast<std::uint32_t>(value));

    const shapes::ItemList read(bytes);
    EXPECT_EQ(read.items().get(0).value(), 4.0F);
    EXPECT_EQ(read.items().to_vector()[0].value(), 4.0F);
}

/// The getter of a vector returns a view of its items, which reads each item
/// when it's asked for, so a corrupt item fails when it's read rather than
/// when the getter is called, and the items before it read
TEST(GeneratedShapes, ACorruptItemFailsWhenItIsReadRatherThanWhenTheGetterIsCalled) {
    const std::vector<shapes::ItemFields> list{
        {.value = 1.0F, .pair = {.first = 2.0F, .second = 3.0F}},
        {.value = 4.0F, .pair = {.first = 5.0F, .second = 6.0F}},
        {.value = 7.0F, .pair = {.first = 8.0F, .second = 9.0F}},
    };
    auto bytes = shapes::ItemListFields{.items = list}.serialize().to_vector();

    // The last item's end, after the vector's count and the two ends before
    // it, lies past the bytes
    const TableReader reader(bytes, TableLayout());
    store_le(bytes.data() + reader.root_offset(0) + 3 * 4, std::uint32_t{0xffff'ffff});

    const auto items = shapes::ItemList(bytes).items();
    ASSERT_EQ(items.size(), 3U);
    EXPECT_EQ(items.get(1).value(), 4.0F);
    EXPECT_THROW(static_cast<void>(items.get(2)), DecodeError);
    EXPECT_THROW(static_cast<void>(items.to_vector()), DecodeError);

    std::vector<float> values;
    EXPECT_THROW(
        {
            for (const auto item : items) {
                values.push_back(item.value());
            }
        },
        DecodeError);
    EXPECT_EQ(values, (std::vector<float>{1.0F, 4.0F}));
}

TEST(GeneratedShapes, AViewOfAnEmptyVectorHoldsNoItems) {
    const auto bytes = shapes::ItemListFields{}.serialize();
    const auto view = shapes::ItemList(bytes).items();

    EXPECT_TRUE(view.empty());
    EXPECT_EQ(view.begin(), view.end());
    EXPECT_THROW(static_cast<void>(view.get(0)), std::out_of_range);
}

/// A default reader of a table reads no bytes, so that a vector of them can
/// be sized before they're read
TEST(GeneratedShapes, ADefaultTableReadsAsDecodeErrors) {
    const shapes::Pair pair;
    EXPECT_THROW(static_cast<void>(pair.first()), DecodeError);

    const shapes::Columns columns;
    EXPECT_THROW(static_cast<void>(columns.base()), DecodeError);
    EXPECT_THROW(static_cast<void>(columns.keys()), DecodeError);
}

/// The error that `read` throws
template <class Read>
DecodeError decode_error_of(Read read) {
    try {
        read();
    } catch (const DecodeError& error) {
        return error;
    }
    throw std::logic_error("The read didn't fail");
}

/// The getter of a table nested in a field throws the decode error when the
/// table's offset leads past the bytes, rather than returning a reader whose
/// reads would all fail
TEST(GeneratedShapes, AGetterOfATableNestedPastTheBytesThrows) {
    const std::vector<std::uint32_t> keys{1, 2, 3};
    const std::vector<float> a{0.5F, 1.5F, 2.5F};
    const std::vector<float> b{2.5F, 3.5F, 4.5F};
    auto bytes =
        shapes::DocumentFields{.x = 1, .y = 2, .name = "a", .columns = {.base = 0, .keys = keys, .a = a, .b = b}}
            .serialize()
            .to_vector();

    // The columns' offset, the document's last, after its length, version and
    // three other offsets. `at()` checks that the bytes hold it, so that GCC
    // sees no path that writes through the null data of empty bytes
    const auto past = static_cast<std::uint32_t>(bytes.size() + 1);
    store_le(&bytes.at(5 * 4), past);

    const shapes::Document document(bytes);
    EXPECT_EQ(document.x(), 1.0);
    const auto error = decode_error_of([&] { static_cast<void>(document.columns()); });
    EXPECT_EQ(error.kind(), DecodeError::Kind::out_of_range);
    EXPECT_EQ(error.position(), past);
    EXPECT_EQ(error.available(), bytes.size());
}

/// A reader of a table nested in a field reads it from the table's start, so
/// its decode errors report positions from there, as a vector item's do, and
/// as a `TableReader` of the table's bytes reports them
TEST(GeneratedShapes, ATableNestedInAFieldReportsDecodeErrorsFromItsOwnStart) {
    const std::vector<std::uint32_t> keys{1, 2, 3};
    const std::vector<float> a{0.5F, 1.5F, 2.5F};
    const std::vector<float> b{2.5F, 3.5F, 4.5F};
    const auto bytes =
        shapes::DocumentFields{.x = 1, .y = 2, .name = "a", .columns = {.base = 0, .keys = keys, .a = a, .b = b}}
            .serialize();

    // Cut inside `b`, the last column, which the columns' offsets still find
    const auto truncated = bytes.span().first(bytes.size() - 2);
    const auto columns = TableReader(truncated, shapes::Document::LAYOUT).root_offset(3);
    const TableReader nested(truncated.subspan(columns), TableLayout());

    const auto expected =
        decode_error_of([&] { static_cast<void>(nested.get_float32_array(nested.field_offset(0, 3))); });
    const auto error = decode_error_of([&] { static_cast<void>(shapes::Document(truncated).columns().b()); });
    EXPECT_EQ(error.kind(), DecodeError::Kind::out_of_range);
    EXPECT_EQ(error.position(), expected.position());
    EXPECT_EQ(error.byte_length(), expected.byte_length());
    EXPECT_EQ(error.available(), truncated.size() - columns);
}

}  // namespace
}  // namespace tafla::test
