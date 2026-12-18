// The code generated from `schemas/layouts.tafla`, which has a message in
// each layout that the other example schemas don't declare, takes the
// properties of every message, which `message_properties.hpp` checks, and
// writes tables of `uint8` and `uint16` offsets up to the longest that they
// address, and fails past it

#include <gtest/gtest.h>

#include <cstddef>
#include <cstdint>
#include <functional>
#include <vector>

#include "common/build.hpp"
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
        if constexpr (layout.offset_type() != OffsetType::uint32) {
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

}  // namespace
}  // namespace tafla::test
