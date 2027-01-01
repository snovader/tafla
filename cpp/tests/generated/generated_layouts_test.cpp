// The code generated from `schemas/layouts.tafla`, which has a message in
// each layout that the other example schemas don't declare, takes the
// properties of every message, which `message_properties.hpp` checks, and
// writes tables of `uint8` and `uint16` offsets up to the longest that they
// address, and fails past it, also for pages of `uint8` offsets nested in a
// batch of another offset type, which read within their own bytes whatever
// follows them, and which the batch aligns to their `float64` arrays

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <span>
#include <string>
#include <utility>
#include <variant>
#include <vector>

#include "common/build.hpp"
#include "common/cases.hpp"
#include "common/given_bytes.hpp"
#include "common/values.hpp"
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

/// A page is read within its own bytes in a batch of another offset type, so
/// that an end that cuts it short fails the reads past it, and in place in a
/// batch of its own, whose reads go on past its end. The batch's pages and
/// their children are aligned, as the conformance suite's table of the same
/// values has them.
TEST(GeneratedLayouts, BoundsOnlyThePagesOfAnotherOffsetTypeThanTheirBatch) {
    const std::array values{1.5};
    const std::array nested_values{-2.0};
    const std::span<const layouts::PageFields> empty;
    const std::array children{layouts::PageFields{.values = nested_values, .label = "bc", .children = empty}};
    const std::array pages{layouts::PageFields{.values = values, .label = "a", .children = empty},
                           layouts::PageFields{.label = "", .children = children}};

    const layouts::BatchFields fields{.tag = 7, .pages = pages, .tail = 9};
    auto bytes = fields.serialize().to_vector();
    EXPECT_EQ(bytes, read_file(conformance_directory() / "valid/aligned-pages.bin"));
    for (auto way : kWays) {
        const auto read = items_of(layouts::Batch(bytes).pages(), way);
        EXPECT_EQ(read.front().values().to_vector(), std::vector<double>{1.5}) << name_of(way);
        EXPECT_EQ(read.front().label(), "a") << name_of(way);
        EXPECT_EQ(read.back().children()->get(0).values().to_vector(), std::vector<double>{-2.0}) << name_of(way);
        EXPECT_EQ(read.back().children()->get(0).label(), "bc") << name_of(way);
    }

    // The first page's end follows the vector's count, each of two bytes. Its
    // values lie from 8 to 16 bytes after its start, which follows the count
    // and the two ends, so the end leaves it half of them.
    const auto vector = TableReader(bytes, layouts::Batch::LAYOUT).root_offset(1);
    bytes[vector + 2] = 6 + 12;
    bytes[vector + 3] = 0;
    for (auto way : kWays) {
        const auto cut = items_of(layouts::Batch(bytes).pages(), way);
        EXPECT_THROW(static_cast<void>(cut.front().values()), DecodeError) << name_of(way);
        EXPECT_THROW(static_cast<void>(cut.front().label()), DecodeError) << name_of(way);
    }

    // As the conformance suite's table of these pages does, whose first
    // page ends before its values
    const auto cut_short = read_file(conformance_directory() / "invalid/aligned-page-cut-short.bin");
    for (auto way : kWays) {
        const auto cut = items_of(layouts::Batch(cut_short).pages(), way);
        EXPECT_THROW(static_cast<void>(cut.front().values()), DecodeError) << name_of(way);
    }

    // The same end of a page in a batch of its own offset type, after a
    // count and an end of one byte each
    const layouts::SmallBatchFields small{.first = {}, .pages = std::span(pages).first(1)};
    auto in_place = small.serialize().to_vector();
    in_place[in_place[1] + 1U] = 2 + 12;
    for (auto way : kWays) {
        const auto cut = items_of(layouts::SmallBatch(in_place).pages(), way);
        EXPECT_EQ(cut.front().values().to_vector(), std::vector<double>{1.5}) << name_of(way);
        EXPECT_EQ(cut.front().label(), "a") << name_of(way);
    }
}

/// What a getter returned: its value, or the message of its decode error,
/// which holds the error's numbers
using Outcome = std::variant<Field, std::string>;

template <class Read>
Outcome outcome_of(Read read) {
    try {
        return read();
    } catch (const DecodeError& error) {
        return std::string(error.what());
    }
}

/// Reads each field of the page with its getter, and its children with theirs
std::vector<Outcome> read_fields(const layouts::Page& page) {
    const auto read_children = [](const layouts::PageVector& children) {
        return vector_field(children, layouts_messages::read_page, OffsetType::uint8, Alignment::eight);
    };

    return {outcome_of([&] { return Field{page.values().to_vector()}; }),
            outcome_of([&] { return described(page.label(), string_field); }),
            outcome_of([&] { return described(page.children(), read_children); })};
}

bool same(const std::vector<Outcome>& left, const std::vector<Outcome>& right) {
    return std::ranges::equal(left, right, [](const Outcome& a, const Outcome& b) {
        if (const auto* field = std::get_if<Field>(&a)) {
            return std::holds_alternative<Field>(b) && *field == std::get<Field>(b);
        }
        return std::holds_alternative<std::string>(b) && std::get<std::string>(a) == std::get<std::string>(b);
    });
}

/// A few pages of a few values and a short label each, so that a page with
/// children of them fits its 255 bytes
rc::Gen<std::vector<layouts_messages::PageValues>> short_pages(std::size_t max) {
    const auto values = values::arrays(strategy::float64(), 3);
    const auto label = values::optional(strategy::strings(4));

    return values::arrays(rc::gen::construct<layouts_messages::PageValues>(values, label), max);
}

/// A page of a batch, of another offset type than the batch's, is read by
/// the generated code within its own bytes: with any of them overwritten,
/// each getter of it, and of its children, returns the same value or fails
/// with the same decode error whatever bytes follow the page, or none
RC_GTEST_PROP(GeneratedLayouts, APageOfABatchReadsTheSameWhateverFollowsIt, ()) {
    const auto values = *rc::gen::nonEmpty(short_pages(4));
    const auto child_values = *short_pages(3);
    const auto parent = *rc::gen::inRange<std::size_t>(0, values.size());
    const auto item = *rc::gen::inRange<std::size_t>(0, values.size());

    const auto children = layouts_messages::page_fields(child_values);
    auto pages = layouts_messages::page_fields(values);
    pages[parent].children = children;

    const layouts::BatchFields fields{.tag = 7, .pages = pages, .tail = 9};
    const auto bytes = fields.serialize().to_vector();

    // Where the page lies
    const auto page_bytes = layouts::Batch(bytes).pages().vector().get(item);
    const auto start = static_cast<std::size_t>(page_bytes.data() - bytes.data());
    const auto end = start + page_bytes.size();

    // Overwritten within the page, mostly with small bytes, which as offsets,
    // counts and ends often lead just past it
    auto corrupted = bytes;
    const auto overwrites = *values::arrays(rc::gen::pair(rc::gen::inRange(start, end), values::small_byte()), 4);
    for (const auto& [position, byte] : overwrites) {
        corrupted[position] = byte;
    }
    const auto expected = read_fields(layouts::Batch(corrupted).pages().get(item));
    const bool fails = std::ranges::any_of(
        expected, [](const Outcome& outcome) { return std::holds_alternative<std::string>(outcome); });
    RC_CLASSIFY(fails, "a getter fails");

    // With other bytes after it, in every way of reading a vector's items,
    // which read each item's end
    auto followed = corrupted;
    const auto after = *rc::gen::container<std::vector<std::uint8_t>>(bytes.size() - end, values::small_byte());
    std::ranges::copy(after, followed.begin() + static_cast<std::ptrdiff_t>(end));
    for (auto way : kWays) {
        const auto read = items_of(layouts::Batch(followed).pages(), way);
        RC_ASSERT(same(read_fields(read[item]), expected));
    }

    // And with none
    const auto alone = std::span<const std::uint8_t>(corrupted).first(end);
    RC_ASSERT(same(read_fields(layouts::Batch(alone).pages().get(item)), expected));
}

/// A page holds up to the 255 bytes that its own offset type addresses,
/// whatever its batch's, and whatever padding the batch's aligned vector
/// puts after it, which lies within the page's end but belongs to the
/// batch. A batch of `uint8` offsets fails for a page that fits, since the
/// batch then doesn't.
TEST(GeneratedLayouts, APageIsWrittenUpToTheLimitOfItsOwnOffsetTypeAndFailsPastIt) {
    const auto item_length = [](const layouts::BatchFields& batch, std::size_t item) {
        const auto bytes = batch.serialize();
        return layouts::Batch(bytes).pages().vector().get(item).size();
    };

    // The last page has no padding after it, so its bytes are its own length
    std::array pages{layouts::PageFields{}, layouts::PageFields{.label = ""}};
    const layouts::BatchFields fields{.pages = pages};
    const std::size_t max = max_value(OffsetType::uint8);
    const auto empty = item_length(fields, 1);
    ASSERT_LT(empty, max);

    std::string label(max - empty, 'a');
    pages[1].label = label;
    EXPECT_EQ(item_length(fields, 1), max);

    // Before another page, it ends after a byte of padding, which brings
    // that page to a multiple of 8, and which its 255 bytes don't count
    std::swap(pages[0], pages[1]);
    EXPECT_EQ(item_length(fields, 0), max + 1);
    const auto bytes = fields.serialize();
    for (auto way : kWays) {
        const auto read = items_of(layouts::Batch(bytes).pages(), way);
        EXPECT_EQ(read.front().label(), label) << name_of(way);
        EXPECT_FALSE(read.back().label().has_value()) << name_of(way);
    }

    // The page fits, but not the batch that holds it and another
    const layouts::SmallBatchFields small{.first = {}, .pages = pages};
    std::vector<std::uint8_t> given(1024);
    const std::array<std::function<void()>, 4> writes{
        [&] { static_cast<void>(small.serialize()); },
        [&] { static_cast<void>(small.serialize_into(given)); },
        // And a page of one byte more fits no batch
        [&] { static_cast<void>(fields.serialize()); },
        [&] { static_cast<void>(fields.serialize_into(given)); },
    };
    for (std::size_t index = 0; index < writes.size(); ++index) {
        if (index == 2) {
            label.push_back('b');
            pages[0].label = label;
        }

        try {
            writes[index]();
            ADD_FAILURE() << "A table too long for its offset type was written by write " << index;
        } catch (const BuildError& error) {
            EXPECT_EQ(error.kind(), BuildError::Kind::too_long) << index;
            EXPECT_EQ(error.offset_type(), OffsetType::uint8) << index;
        }
    }
}

}  // namespace
}  // namespace tafla::test
