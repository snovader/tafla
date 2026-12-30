// The code generated from `schemas/presence.tafla` takes the properties of
// every message and struct, which `message_properties.hpp` and
// `struct_properties.hpp` check, with optional fields absent or present.
// Beside them, absent fields read as `std::nullopt` or their defaults, a
// generic fields struct writes an optional view of the caller's own items,
// a reader of a later version or revision reads an earlier one's tables
// with the fields that it lacks missing, and a reader reads the range of
// versions from its `since` to its own.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <ranges>
#include <span>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

#include "common/at_byte_offset.hpp"
#include "common/build.hpp"
#include "common/given_bytes.hpp"
#include "common/values.hpp"
#include "message_properties.hpp"
#include "presence_messages.hpp"
#include "struct_properties.hpp"

namespace tafla::test {
namespace {

using presence_messages::Measured;
using presence_messages::MeasuredV1;
using presence_messages::Record;
using presence_messages::RecordV1;

INSTANTIATE_TYPED_TEST_SUITE_P(Presence, GeneratedMessage, PresenceMessages::Types, EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(Presence, GeneratedVersionedMessage, VersionedMessages<PresenceMessages>::Types,
                               EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(Presence, GeneratedStruct, PresenceStructs::Types, EntryNames);

TEST(GeneratedPresence, ListsEveryMessageAndStruct) {
    expect_lists_every_message_and_struct<PresenceMessages, PresenceStructs>("presence");
}

/// An enum's values are constants of its integer type, the integers that the
/// schema gives them
TEST(GeneratedPresence, EnumValuesAreTheIntegersThatTheSchemaNames) {
    static_assert(std::is_same_v<std::underlying_type_t<presence::Level>, std::uint8_t>);
    static_assert(std::to_underlying(presence::Level::low) == 0);
    static_assert(std::to_underlying(presence::Level::high) == 2);
}

/// The generic fields struct writes an optional view of the caller's own
/// entries, which it converts as it writes them, as the plain one writes a
/// span of their fields
RC_GTEST_PROP(GeneratedPresence, AGenericRecordWritesAViewOfTheCallersEntriesAsTheirFields, ()) {
    const auto values = *Record::values();

    Record::with_fields(values, [&values](const presence::RecordFields& fields) {
        const std::vector<presence_messages::RecordValues::Entry> none;
        const auto& entries = values.entries ? *values.entries : none;
        const auto view = entries | std::views::transform(Record::entry_fields);
        using View = std::remove_const_t<decltype(view)>;
        const presence::generic::RecordFields<View> generic{
            .id = fields.id,
            .name = fields.name,
            .values = fields.values,
            .origin = fields.origin,
            .flag = fields.flag,
            .entries = values.entries ? std::optional<View>(view) : std::nullopt,
            .total = fields.total,
            .label = fields.label,
            .extent = fields.extent,
        };

        const auto bytes = generic.serialize();
        RC_ASSERT(bytes == fields.serialize());
        RC_ASSERT(written_into_any_bytes(generic, bytes.span()));
    });
}

TEST(GeneratedPresence, AbsentFieldsReadAsNulloptOrTheirDefaults) {
    const auto bytes = presence::RecordFields{.id = 7, .label = "a"}.serialize();
    const presence::Record record(bytes);

    EXPECT_EQ(record.id(), 7U);
    EXPECT_EQ(record.name(), std::nullopt);
    EXPECT_FALSE(record.values().has_value());
    EXPECT_FALSE(record.origin().has_value());
    EXPECT_TRUE(record.flag());
    EXPECT_FALSE(record.has_flag());
    EXPECT_FALSE(record.entries().has_value());
    EXPECT_EQ(record.total(), -1);
    EXPECT_FALSE(record.has_total());
    EXPECT_EQ(record.label(), "a");
    EXPECT_EQ(record.extent(), std::nullopt);
}

TEST(GeneratedPresence, ReadsAnOptionalLabelThroughAnOptionalOrigin) {
    const auto origin_label = [](const Bytes& bytes) {
        const presence::Record record(bytes);
        return record.origin().and_then(&presence::Point::label);
    };

    presence::RecordFields fields;
    EXPECT_EQ(origin_label(fields.serialize()), std::nullopt);
    fields.origin = presence::PointFields{};
    EXPECT_EQ(origin_label(fields.serialize()), std::nullopt);
    fields.origin->label = "";
    EXPECT_EQ(origin_label(fields.serialize()), "");

    fields.origin->label = "example";
    auto bytes = fields.serialize();
    const auto label = origin_label(bytes);
    ASSERT_EQ(label, "example");

    // Corrupt the label's first UTF-8 byte.
    const auto* first = reinterpret_cast<const std::uint8_t*>(label->data());
    bytes.data()[static_cast<std::size_t>(first - bytes.data())] = 0xff;
    EXPECT_THROW(static_cast<void>(origin_label(bytes)), DecodeError);
}

/// The description of a record of the first version as the reader of the
/// second reads it: the fields that the second version added to the record,
/// and the second revision to its point and its entries, are missing
Table record_as_second_version(Table table) {
    auto& fields = table.fields;
    if (auto* origin = std::get_if<TableField>(&fields[3].value)) {
        // The point's `z` and `label`, which its second revision appended
        origin->nested.table.fields.insert(origin->nested.table.fields.end(), 2, absent());
    }
    if (auto* entries = std::get_if<VectorField>(&fields[5].value)) {
        // Each entry's `weight`
        for (auto& entry : entries->items) {
            entry.table.fields.push_back(absent());
        }
    }

    // `label` and `extent`
    fields.insert(fields.end(), 2, absent());
    return table;
}

/// The description of a measured message of the first version as the reader
/// of the second reads it: the fields that the second version added, and the
/// second revision to its detail, are missing
Table measured_as_second_version(Table table) {
    auto& fields = table.fields;
    if (auto* detail = std::get_if<TableField>(&fields[5].value)) {
        // The detail's `names`, `flags` and `ratio`
        detail->nested.table.fields.insert(detail->nested.table.fields.end(), 3, absent());
    }

    // `tags` and `scale`
    fields.insert(fields.end(), 2, absent());
    return table;
}

/// The reader of a message's second version reads the first's tables at any
/// address, whose bytes lack the fields that the second added, and whose
/// nested tables lack those that their second revisions appended
template <class First, class Second, class AsSecondVersion>
void check_first_version_read_as_second(AsSecondVersion as_second_version) {
    const auto values = *First::values();
    const auto byte_offset = *rc::gen::inRange<std::size_t>(0, 8);

    First::with_fields(values, [&](const typename First::Fields& first) {
        const AtByteOffset copy(first.serialize(), byte_offset);
        const auto expected = as_second_version(expected_table<First>(first));
        for (const auto way : kWays) {
            const auto read = read_message<Second>(copy.bytes(), way);
            if (!(read == expected)) {
                RC_FAIL(difference(read, expected, Second::kSchema, Second::kName));
            }
        }
    });
}

RC_GTEST_PROP(GeneratedPresence, ARecordOfTheFirstVersionReadsWithTheFieldsThatTheSecondAddedMissing, ()) {
    check_first_version_read_as_second<RecordV1, Record>(record_as_second_version);
}

RC_GTEST_PROP(GeneratedPresence, AMeasuredMessageOfTheFirstVersionReadsWithTheFieldsOfTheSecondMissing, ()) {
    check_first_version_read_as_second<MeasuredV1, Measured>(measured_as_second_version);
}

/// Corrupted tables of the first version read with the second's reader as
/// values, `std::nullopt`, defaults or decode errors
RC_GTEST_PROP(GeneratedPresence, CorruptedTablesOfTheFirstVersionReadWithTheSecondsReaderAsValuesOrDecodeErrors, ()) {
    const auto records = *RecordV1::values();
    const auto measured = *MeasuredV1::values();
    const auto corruption = *values::corruptions();

    RecordV1::with_fields(records, [&](const presence::RecordV1Fields& fields) {
        for (const auto& bytes : values::corrupted(fields.serialize().to_vector(), corruption)) {
            check_reads_values_or_decode_errors<Record>(bytes);
        }
    });
    MeasuredV1::with_fields(measured, [&](const presence::MeasuredV1Fields& fields) {
        for (const auto& bytes : values::corrupted(fields.serialize().to_vector(), corruption)) {
            check_reads_values_or_decode_errors<Measured>(bytes);
        }
    });
}

TEST(GeneratedPresence, AReaderOfOneVersionKeepsRejectingEveryOther) {
    const auto bytes = presence::RecordFields{.id = 1, .label = ""}.serialize();

    EXPECT_EQ(presence::Record::FIRST_VERSION, 1U);
    EXPECT_EQ(presence::Record::FORMAT_VERSION, 2U);
    EXPECT_THROW(static_cast<void>(presence::RecordV1(bytes)), DecodeError);
}

/// A message without a version has revisions, whose reader finds the field
/// that the second appended missing from the first's bytes, from where its
/// first value starts
RC_GTEST_PROP(GeneratedPresence, ASampleOfTheFirstRevisionReadsTheDefaultOfTheFieldThatTheSecondAppended, ()) {
    const auto key = *values::integers<std::uint32_t>();
    const auto count = *values::integers<std::uint16_t>();
    const presence::SampleV1Fields first_fields{.key = key};
    const presence::SampleFields second_fields{.key = key, .count = count};

    const auto first = first_fields.serialize();
    const auto second = second_fields.serialize();

    RC_ASSERT(presence::Sample(first).key() == key);
    RC_ASSERT(presence::Sample(first).count() == 7U);
    RC_ASSERT(!presence::Sample(first).has_count());
    RC_ASSERT(presence::Sample(second).count() == count);
    RC_ASSERT(presence::Sample(second).has_count());

    // A reader of the first revision reads its fields of a later one
    RC_ASSERT(presence::SampleV1(second).key() == key);
}

/// A message whose versions lie past the largest 32-bit signed integer
/// compares them to find the fields that a later version added
RC_GTEST_PROP(GeneratedPresence, AWideMessageComparesVersionsPastTheLargestInt32, ()) {
    const auto id = *values::integers<std::uint32_t>();
    const auto label = *values::strings();
    const auto count = *values::integers<std::uint32_t>();

    const auto earlier = presence::WideV1Fields{.id = id}.serialize();
    const auto later = presence::WideFields{.id = id, .label = label, .count = count}.serialize();

    RC_ASSERT(presence::Wide::version_of(earlier) == 2'147'483'647U);
    RC_ASSERT(presence::Wide(earlier).id() == id);
    RC_ASSERT(!presence::Wide(earlier).label().has_value());
    RC_ASSERT(presence::Wide(earlier).count() == 7U);
    RC_ASSERT(!presence::Wide(earlier).has_count());

    RC_ASSERT(presence::Wide::version_of(later) == 4'294'967'295U);
    RC_ASSERT(presence::Wide(later).label() == std::optional<std::string_view>(label));
    RC_ASSERT(presence::Wide(later).count() == count);
    RC_ASSERT(presence::Wide(later).has_count());
}

/// A later version's reader reads an earlier version's table from bytes of
/// its length, such as an array that it was received in, without reading
/// the fields that the earlier version lacks. GCC knows the array's length,
/// and its -Warray-bounds checks the reads that the getters skip.
RC_GTEST_PROP(GeneratedPresence, AWideReaderReadsAnEarlierVersionFromAnArrayOfItsLength, ()) {
    const auto id = *values::integers<std::uint32_t>();

    const auto serialized = presence::WideV1Fields{.id = id}.serialize();
    std::array<std::uint8_t, 12> earlier{};
    RC_ASSERT(serialized.size() == earlier.size());
    std::ranges::copy(serialized, earlier.begin());

    RC_ASSERT(presence::Wide(earlier).id() == id);
    RC_ASSERT(!presence::Wide(earlier).label().has_value());
    RC_ASSERT(presence::Wide(earlier).count() == 7U);
}

/// A message whose fields both of its versions hold reads either, which its
/// reader checks without holding the version
RC_GTEST_PROP(GeneratedPresence, AnIntervalReadsEitherVersionAndRejectsEveryOther, ()) {
    const auto start = *values::integers<std::int32_t>();
    const auto stop = *values::integers<std::int32_t>();

    const auto first = presence::IntervalV1Fields{.start = start, .stop = stop}.serialize();
    RC_ASSERT(presence::Interval(first).start() == start);
    RC_ASSERT(presence::Interval(first).stop() == stop);

    for (const std::uint32_t version : {0U, 1U, 2U, 3U, 0xffff'ffffU}) {
        // The version is the header's only slot, which `at()` shows GCC,
        // whose warnings otherwise see a write into no bytes
        auto bytes = presence::IntervalFields{.start = start, .stop = stop}.serialize().to_vector();
        for (std::size_t byte = 0; byte < 4; ++byte) {
            bytes.at(byte) = static_cast<std::uint8_t>(version >> (8 * byte));
        }

        if (version == 1U || version == 2U) {
            RC_ASSERT(presence::Interval(bytes).stop() == stop);
            continue;
        }
        try {
            static_cast<void>(presence::Interval(bytes));
            RC_FAIL("An interval of a version that its reader doesn't read was read");
        } catch (const DecodeError& error) {
            RC_ASSERT(error.kind() == DecodeError::Kind::unsupported_version);
            RC_ASSERT(error.version() == version);
            RC_ASSERT(error.first_supported() == 1U);
            RC_ASSERT(error.supported() == 2U);
        }
    }
}

TEST(GeneratedPresence, AnEmptyTableReadsAsDecodeErrorsAsItsGettersCheckWhetherItHoldsAField) {
    EXPECT_THROW(static_cast<void>(presence::Point().z()), DecodeError);
    EXPECT_THROW(static_cast<void>(presence::Point().has_z()), DecodeError);
    EXPECT_THROW(static_cast<void>(presence::Entry().note()), DecodeError);
    EXPECT_THROW(static_cast<void>(presence::Entry().has_weight()), DecodeError);
}

}  // namespace
}  // namespace tafla::test
