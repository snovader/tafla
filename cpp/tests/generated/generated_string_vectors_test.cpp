// The vectors of strings of `schemas/all_types.tafla`, whose getters return a
// `tafla::StringVector` and whose fields structs take spans of
// `std::string_view`s, beside the properties of their messages, which
// `generated_all_types_test.cpp` checks: a generic fields struct writes them
// beside a view of the caller's own items, and fails within the table when
// the items change after sizing, a message too long for its offsets is
// rejected, a string that isn't valid UTF-8 fails alone, and the views of
// empty vectors hold no strings.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <ranges>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include "all_types_messages.hpp"

namespace tafla::test {
namespace {

using StringVectors = all_types_messages::StringVectors;

/// A generic fields struct writes its vector of entries from a view of the
/// caller's own items, beside the vectors of strings, as from the fields
RC_GTEST_PROP(GeneratedStringVectors, AreWrittenBesideAViewOfOtherItemsAsBesideTheirFields, ()) {
    const auto owned = *StringVectors::values();
    const StringVectors::Views views(owned);
    const auto fields = views.fields();

    std::vector<std::vector<std::string_view>> aliases;
    for (const auto& entry : owned.entries) {
        aliases.push_back(views_of(entry.aliases));
    }
    const auto to_fields = [&](const StringVectors::Entry& entry) {
        const auto index = static_cast<std::size_t>(&entry - owned.entries.data());
        return all_types::EntryFields{.key = entry.key, .aliases = aliases[index]};
    };
    const all_types::generic::StringVectorsFields generic{
        .id = fields.id,
        .tags = fields.tags,
        .labels = fields.labels,
        .entries = owned.entries | std::views::transform(to_fields),
    };

    RC_ASSERT(generic.serialize() == fields.serialize());
}

/// A generic fields struct converts its items with the caller's code as it
/// sizes them and again as it writes them, which may give other items the
/// second time, as a transform that counts its calls does here. Its writer
/// checks each write, so an item longer than it sized fails with the error of
/// fields not as sized, and writes nothing past the table's length, into new
/// bytes or given ones, where the plain fields struct's unchecked writer, which
/// writes the items that it sized, would write past it. A shorter one fails so
/// too.
TEST(GeneratedStringVectors, AGenericFieldsStructWhoseItemsChangeAfterSizingFailsWithinTheTable) {
    const std::vector<StringVectors::Entry> owned{{.key = "a key", .aliases = {}}};
    const std::vector<all_types::EntryFields> entries{{.key = owned[0].key}};
    const auto sized = all_types::StringVectorsFields{.id = 7, .labels = {}, .entries = entries}.serialize().size();

    for (const std::string_view written_key : {"a key longer than the one sized", ""}) {
        std::size_t conversions = 0;
        const auto to_fields = [&](const StringVectors::Entry& entry) {
            const bool sizing = conversions++ == 0;
            return all_types::EntryFields{.key = sizing ? std::string_view(entry.key) : written_key};
        };
        const all_types::generic::StringVectorsFields generic{
            .id = 7,
            .labels = {},
            .entries = owned | std::views::transform(to_fields),
        };

        try {
            static_cast<void>(generic.serialize());
            ADD_FAILURE() << "The table was written";
        } catch (const BuildError& error) {
            EXPECT_EQ(error.kind(), BuildError::Kind::not_as_sized);
        }

        conversions = 0;
        std::vector<std::uint8_t> given(sized + 64, 0xa5);
        try {
            static_cast<void>(generic.serialize_into(given));
            ADD_FAILURE() << "The table was written into the given bytes";
        } catch (const BuildError& error) {
            EXPECT_EQ(error.kind(), BuildError::Kind::not_as_sized);
        }
        EXPECT_TRUE(
            std::ranges::all_of(std::span(given).subspan(sized), [](std::uint8_t byte) { return byte == 0xa5; }));
    }
}

TEST(GeneratedStringVectors, NarrowStringVectorsTooLongForUint16OffsetsAreRejected) {
    const std::vector<std::string> names{std::string(0x8000, 'a'), std::string(0x8000, 'b')};
    const auto name_views = views_of(names);
    const all_types::NarrowStringVectorsFields fields{.names = name_views, .count = 0};

    try {
        static_cast<void>(fields.serialize());
        FAIL() << "The message was written";
    } catch (const BuildError& error) {
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.offset_type(), OffsetType::uint16);
        EXPECT_EQ(error.index(), 0U);
    }

    std::vector<std::uint8_t> buffer(0x10010);
    EXPECT_THROW(static_cast<void>(fields.serialize_into(buffer)), BuildError);
}

TEST(GeneratedStringVectors, ATagThatIsntValidUtf8FailsAndTheOthersRead) {
    const std::vector<std::string_view> tags{"ok", "bad"};
    auto bytes = all_types::StringVectorsFields{.id = 1, .tags = tags, .labels = {}}.serialize().to_vector();
    // The second tag's first byte, after the count, two ends and "ok"
    const auto position = TableReader(bytes, TableLayout()).root_offset(1);
    bytes[position + 3 * 4 + 2] = 0xc0;
    const all_types::StringVectors table(bytes);

    EXPECT_EQ(table.tags().get(0), "ok");
    EXPECT_THROW(static_cast<void>(table.tags().get(1)), DecodeError);
    EXPECT_THROW(static_cast<void>(table.tags().to_vector()), DecodeError);
    EXPECT_EQ(table.id(), 1U);
    EXPECT_TRUE(table.labels().values().empty());
}

#if __cpp_range_based_for >= 202211L
TEST(GeneratedStringVectors, TheTemporaryBytesOfTheTagsLiveThroughTheLoop) {
    const std::string_view tags[]{"one", "two"};
    const all_types::StringVectorsFields fields{.tags = tags, .labels = {}};

    std::vector<std::string> copies;
    for (const auto tag : all_types::StringVectors(fields.serialize()).tags()) {
        copies.emplace_back(tag);
    }

    EXPECT_TRUE(std::ranges::equal(copies, tags));
}
#endif

TEST(GeneratedStringVectors, ViewsOfEmptyVectorsOfStringsHoldNoStrings) {
    const auto bytes = all_types::StringVectorsFields{}.serialize();
    const all_types::StringVectors table(bytes);

    EXPECT_TRUE(table.tags().empty());
    EXPECT_TRUE(table.tags().to_vector().empty());
    EXPECT_TRUE(table.labels().values().empty());
    EXPECT_TRUE(table.entries().empty());
    EXPECT_THROW(static_cast<void>(table.tags().get(0)), std::out_of_range);
}

}  // namespace
}  // namespace tafla::test
