// The code generated from `schemas/fixed_fields.tafla`, whose fields' sizes
// the schema fixes, takes the properties of every message and struct, which
// `message_properties.hpp` and `struct_properties.hpp` check: those that it
// writes whole, laying out their fields and the fixed tables in them itself,
// and those that it writes with `TableSizer` and `TableWriter`. A fixed table
// writes the bytes that `TableBuilder` nests, and a message fails to write
// what `TableBuilder` fails to: a message written whole whose string makes it
// too long for its offsets, and `Overflow`, whose fixed fields alone are. The
// Go tests run the same schema.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

#include "common/build.hpp"
#include "common/cases.hpp"
#include "common/given_bytes.hpp"
#include "common/values.hpp"
#include "fixed_fields_messages.hpp"
#include "message_properties.hpp"
#include "struct_properties.hpp"

namespace tafla::test {
namespace {

using namespace fixed_fields;
using fixed_fields_messages::describe_frame;
using fixed_fields_messages::describe_range;

INSTANTIATE_TYPED_TEST_SUITE_P(FixedFields, GeneratedMessage, FixedFieldsMessages::Types, EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(FixedFields, GeneratedVersionedMessage, VersionedMessages<FixedFieldsMessages>::Types,
                               EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(FixedFields, GeneratedStruct, FixedFieldsStructs::Types, EntryNames);

TEST(GeneratedFixedFields, ListsEveryMessageAndStruct) {
    expect_lists_every_message_and_struct<FixedFieldsMessages, FixedFieldsStructs>("fixed_fields", {"Overflow"});
}

TEST(GeneratedFixedFields, TheEndOfAReadingAlsoBoundsItsNestedRange) {
    const std::array readings{
        ReadingFields{.origin = {1.5F, -0.0F}, .range = {7, 42}},
        ReadingFields{.origin = {-2.0F, 3.0F}, .range = {42, 0xffffffffU}},
    };
    const SeriesFields fields{.readings = readings};
    EXPECT_EQ(fields.serialize().to_vector(), read_file(conformance_directory() / "valid/mixed-width-readings.bin"));

    const auto bytes = read_file(conformance_directory() / "invalid/nested-range-cut-short.bin");
    for (auto way : kWays) {
        const auto first = items_of(Series(bytes).readings(), way).front();
        const auto range = first.range();
        EXPECT_EQ(range.start(), 7U);
        EXPECT_THROW(static_cast<void>(range.end()), DecodeError);
    }
}

/// A table of only fixed fields writes, at any address, the `SIZE` bytes that
/// `TableBuilder` writes for it, which it nests in its parent as they are
RC_GTEST_PROP(GeneratedFixedFields, FixedTablesWriteTheBytesThatTableBuilderNests, ()) {
    const auto range = *fixed_fields_messages::ranges();
    const auto frame = *fixed_fields_messages::frames();
    const auto offset = *rc::gen::inRange<std::size_t>(0, 8);
    const auto headerless = Layout::headerless(OffsetType::uint32);

    std::vector<std::uint8_t> range_bytes(offset + RangeFields::SIZE);
    range.to_bytes(range_bytes.data() + offset);
    RC_ASSERT(std::vector(range_bytes.begin() + static_cast<std::ptrdiff_t>(offset), range_bytes.end()) ==
              to_bytes({headerless, std::nullopt, describe_range(range)}).to_vector());

    std::vector<std::uint8_t> frame_bytes(offset + FrameFields::SIZE);
    frame.to_bytes(frame_bytes.data() + offset);
    RC_ASSERT(std::vector(frame_bytes.begin() + static_cast<std::ptrdiff_t>(offset), frame_bytes.end()) ==
              to_bytes({headerless, std::nullopt, describe_frame(frame)}).to_vector());
}

TEST(GeneratedFixedFields, AMessageWrittenWholeHoldsAStringUpToTheLongestThatItsOffsetsAddress) {
    constexpr Vec2 origin{.x = 1.5F, .y = -0.0F};

    // The header, the offsets, the id, the position and the label's count
    // take 18 of the 255 bytes that `uint8` offsets address
    const std::string longest(237, 'a');
    const TaggedFields fields{.id = 1, .position = origin, .label = longest};
    const auto tagged = fields.serialize();
    EXPECT_EQ(tagged.size(), 255U);
    EXPECT_EQ(tagged[0], 255U);
    EXPECT_EQ(Tagged(tagged).label(), longest);
    EXPECT_TRUE(written_into(fields, tagged.span(), 1, 0xa5));
    EXPECT_TRUE(rejects_too_short(fields, tagged.size(), 0xa5));

    const std::string longer(238, 'a');
    const TaggedFields too_long{.id = 1, .position = origin, .label = longer};
    try {
        static_cast<void>(too_long.serialize());
        ADD_FAILURE() << "A table too long for its offsets was written";
    } catch (const BuildError& error) {
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.index(), 2U);
        EXPECT_EQ(error.length(), 256U);
        EXPECT_EQ(error.offset_type(), OffsetType::uint8);
    }

    // Into bytes that would hold it, it fails alike
    std::vector<std::uint8_t> given(256);
    try {
        static_cast<void>(too_long.serialize_into(given));
        ADD_FAILURE() << "A table too long for its offsets was written into given bytes";
    } catch (const BuildError& error) {
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.length(), 256U);
    }
}

// `Overflow`, whose block alone is longer than its `uint8` offsets address,
// isn't in the list of messages, since it can't be written and read back

TEST(GeneratedFixedFields, AMessageWhoseFixedFieldsAreTooLongForItsOffsetsFailsToWrite) {
    constexpr Quad quad{.a = 1, .b = 2, .c = 3, .d = 4, .e = 5, .f = 6, .g = 7, .h = 8};
    const OverflowFields fields{.id = 1, .block = {.first = quad, .second = quad, .third = quad, .fourth = quad}};

    // The offsets, the id and then the block's 256 bytes
    try {
        static_cast<void>(fields.serialize());
        ADD_FAILURE() << "A table too long for its offsets was written";
    } catch (const BuildError& error) {
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.index(), 1U);
        EXPECT_EQ(error.length(), 259U);
        EXPECT_EQ(error.offset_type(), OffsetType::uint8);
    }

    // A table that something else wrote reads as values or decode errors
    const std::vector<std::uint8_t> other{2, 3, 1};
    const Overflow read(other);
    EXPECT_EQ(read.id(), 1U);
    EXPECT_THROW(static_cast<void>(read.block()), DecodeError);
}

RC_GTEST_PROP(GeneratedFixedFields, AnOverflowOfAnyFieldsFailsToWriteAsTableBuilderFails, ()) {
    check_written<fixed_fields_messages::Overflow>(*fixed_fields_messages::Overflow::values());
}

RC_GTEST_PROP(GeneratedFixedFields, ArbitraryBytesReadAsAnOverflowOfValuesOrDecodeErrors, ()) {
    check_reads_values_or_decode_errors<fixed_fields_messages::Overflow>(*values::small_bytes());
}

}  // namespace
}  // namespace tafla::test
