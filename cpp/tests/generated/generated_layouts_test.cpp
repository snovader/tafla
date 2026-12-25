// The code generated from `schemas/layouts.tafla`, which has a message in
// each layout that the other example schemas don't declare, takes the
// properties of every message, which `message_properties.hpp` checks, and
// writes tables of `uint8` and `uint16` offsets up to the longest that they
// address, and fails past it

#include <gtest/gtest.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <span>
#include <string>
#include <vector>

#include "common/build.hpp"
#include "common/cases.hpp"
#include "common/given_bytes.hpp"
#include "layouts_messages.hpp"
#include "message_properties.hpp"

namespace tafla::test {
namespace {

INSTANTIATE_TYPED_TEST_SUITE_P(Layouts, GeneratedMessage, LayoutsMessages::Types, EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(Layouts, GeneratedVersionedMessage, VersionedMessages<LayoutsMessages>::Types,
                               EntryNames);

TEST(GeneratedLayouts, ListsEveryMessage) {
    expect_lists_every_message_and_struct<LayoutsMessages, LayoutsStructs>("layouts");
}

/// Tables of `uint8` and `uint16` offsets hold values up to the longest that
/// their offsets address, and fail with one more
TEST(GeneratedLayouts, EveryLayoutOfShortOffsetsIsWrittenUpToItsLimitAndFailsPastIt) {
    LayoutsMessages::for_each([]<class M>() {
        using Fields = typename M::Fields;
        constexpr auto layout = M::Reader::LAYOUT;
        if constexpr (layout.offset_type() != OffsetType::uint32 && requires(Fields fields) { fields.values; }) {
            SCOPED_TRACE(M::kName);
            const std::size_t max = max_value(layout.offset_type());
            const auto empty = Fields{}.serialize().size();
            // The values are padded to 2 from the end of the empty table,
            // which is where they'd start, so the room is whole values
            const auto count = (max - empty) / 2;

            const std::vector<std::uint16_t> values(count, 7);
            const Fields longest{.values = values};
            const auto bytes = longest.serialize();
            EXPECT_GT(bytes.size(), max - 2);
            EXPECT_LE(bytes.size(), max);
            EXPECT_EQ(bytes, to_bytes(expected_table<M>(longest)));
            EXPECT_TRUE(written_into(longest, bytes.span(), 1, 0xa5));

            const std::vector<std::uint16_t> more(count + 1, 7);
            const Fields too_long{.values = more};
            std::vector<std::uint8_t> given(max + 1);
            for (const auto& write :
                 {std::function<void()>([&] { static_cast<void>(too_long.serialize()); }),
                  std::function<void()>([&] { static_cast<void>(too_long.serialize_into(given)); })}) {
                try {
                    write();
                    ADD_FAILURE() << "A table too long for its offsets was written";
                } catch (const BuildError& error) {
                    EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
                    EXPECT_EQ(error.index(), 2U);
                    EXPECT_EQ(error.offset_type(), layout.offset_type());
                }
            }
        }
    });
}

TEST(GeneratedLayouts, AlignsRecursivePagesAndBoundsOnlyTheItemsOfAnotherOffsetType) {
    const std::array values{1.5};
    const std::array nested_values{-2.0};
    const std::span<const layouts::PageFields> empty;
    const std::array children{layouts::PageFields{.values = nested_values, .label = "bc", .children = empty}};
    const std::array pages{layouts::PageFields{.values = values, .label = "a", .children = empty},
                           layouts::PageFields{.label = "", .children = children}};
    const layouts::BatchFields fields{.tag = 7, .pages = pages, .tail = 9};
    auto bytes = fields.serialize().to_vector();
    ASSERT_EQ(bytes, read_file(conformance_directory() / "valid/aligned-pages.bin"));
    EXPECT_EQ(layouts::Batch(bytes).pages().get(1).children()->get(0).values().to_vector(), std::vector<double>{-2.0});

    bytes = read_file(conformance_directory() / "invalid/aligned-page-cut-short.bin");
    for (auto way : kWays) {
        const auto cut = items_of(layouts::Batch(bytes).pages(), way);
        EXPECT_THROW(static_cast<void>(cut.front().values()), DecodeError);
    }

    const layouts::SmallBatchFields small{.first = {}, .pages = std::span(pages).first(1)};
    auto packed = small.serialize().to_vector();
    packed[packed[1] + 1U] = 10;
    for (auto way : kWays) {
        const auto cut = items_of(layouts::SmallBatch(packed).pages(), way);
        EXPECT_EQ(cut.front().values().to_vector(), std::vector<double>{1.5});
    }
}

TEST(GeneratedLayouts, PaddingBelongsToTheParentAndDoesNotCountAgainstThePageLimit) {
    std::string label(246, 'a');
    std::array pages{layouts::PageFields{.label = label}, layouts::PageFields{}};
    const layouts::BatchFields fields{.pages = pages};
    EXPECT_EQ(fields.serialize().size(), 281U);
    label.push_back('b');
    pages[0].label = label;
    EXPECT_THROW(static_cast<void>(fields.serialize()), BuildError);
    const layouts::SmallBatchFields small{.first = {}, .pages = pages};
    label.pop_back();
    pages[0].label = label;
    EXPECT_THROW(static_cast<void>(small.serialize()), BuildError);
}

}  // namespace
}  // namespace tafla::test
