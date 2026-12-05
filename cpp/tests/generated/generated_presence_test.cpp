// The code generated from `schemas/presence.tafla`: optional fields, which
// its writers leave out with the offset 0, as `TableBuilder::set_absent()`
// does, and fields that a later version of a message or a later revision of
// a table appends, which its readers find missing from the tables that don't
// hold them. A getter returns `std::nullopt` for a missing field, or a
// scalar's default, which `has_<field>()` tells apart. The messages and
// tables named `V1` are an earlier version or revision of the others, whose
// bytes the tests read with them.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <ranges>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include "common/at_byte_offset.hpp"
#include "common/build.hpp"
#include "common/given_bytes.hpp"
#include "common/read_bits.hpp"
#include "common/values.hpp"
#include "presence/presence.hpp"

namespace tafla::test {
namespace {

// The values of a record, which its fields structs view

struct OwnedEntry {
    std::uint16_t key;
    std::optional<std::string> note;
    float weight;
};

struct OwnedPoint {
    double x;
    double y;
    double z;
    std::optional<std::string> label;
};

struct OwnedRecord {
    std::uint32_t id;
    std::optional<std::string> name;
    std::optional<std::vector<double>> values;
    std::optional<OwnedPoint> origin;
    std::optional<bool> flag;
    std::optional<std::vector<OwnedEntry>> entries;
    std::optional<std::int64_t> total;
    std::string label;
    std::optional<presence::Extent> extent;
};

/// A value, or nothing as often as not
template <class T>
rc::Gen<std::optional<T>> optional(rc::Gen<T> values) {
    return rc::gen::oneOf(rc::gen::just(std::optional<T>()),
                          rc::gen::map(values, [](T value) { return std::optional<T>(std::move(value)); }));
}

rc::Gen<OwnedEntry> entries() {
    return rc::gen::exec([] {
        return OwnedEntry{*values::integers<std::uint16_t>(), *optional(values::strings()), *strategy::float32()};
    });
}

rc::Gen<OwnedRecord> records() {
    return rc::gen::exec([] {
        const auto points = rc::gen::exec([] {
            return OwnedPoint{.x = *strategy::float64(),
                              .y = *strategy::float64(),
                              .z = *strategy::float64(),
                              .label = *optional(values::strings())};
        });
        const auto extents = rc::gen::exec(
            [] { return presence::Extent{.width = *strategy::float32(), .height = *strategy::float32()}; });

        return OwnedRecord{
            .id = *values::integers<std::uint32_t>(),
            .name = *optional(values::strings()),
            .values = *optional(values::arrays(strategy::float64(), 4)),
            .origin = *optional(points),
            .flag = *optional(rc::gen::arbitrary<bool>()),
            .entries = *optional(values::arrays(entries(), 3)),
            .total = *optional(values::integers<std::int64_t>()),
            .label = *values::strings(),
            .extent = *optional(extents),
        };
    });
}

std::optional<std::string_view> view_of(const std::optional<std::string>& string) {
    if (string) {
        return *string;
    }
    return std::nullopt;
}

presence::PointFields point_fields_of(const OwnedPoint& point) {
    return {.x = point.x, .y = point.y, .z = point.z, .label = view_of(point.label)};
}

presence::EntryFields entry_fields_of(const OwnedEntry& entry) {
    return {.key = entry.key, .note = view_of(entry.note), .weight = entry.weight};
}

/// The fields of a record, which view its values, and its entries' fields,
/// which `entries` keeps
presence::RecordFields fields_of(const OwnedRecord& record, std::vector<presence::EntryFields>& entries) {
    std::optional<std::span<const presence::EntryFields>> entry_fields;
    if (record.entries) {
        for (const auto& entry : *record.entries) {
            entries.push_back(entry_fields_of(entry));
        }
        entry_fields = entries;
    }

    std::optional<presence::PointFields> origin;
    if (record.origin) {
        origin = point_fields_of(*record.origin);
    }

    return {
        .id = record.id,
        .name = view_of(record.name),
        .values = record.values,
        .origin = origin,
        .flag = record.flag,
        .entries = entry_fields,
        .total = record.total,
        .label = record.label,
        .extent = record.extent,
    };
}

/// The fields of the first version of a record, without those that the
/// second added
presence::RecordV1Fields first_version_of(const OwnedRecord& record, std::vector<presence::EntryV1Fields>& entries) {
    std::optional<std::span<const presence::EntryV1Fields>> entry_fields;
    if (record.entries) {
        for (const auto& entry : *record.entries) {
            entries.push_back({.key = entry.key, .note = view_of(entry.note)});
        }
        entry_fields = entries;
    }

    std::optional<presence::PointV1Fields> origin;
    if (record.origin) {
        origin = presence::PointV1Fields{.x = record.origin->x, .y = record.origin->y};
    }

    return {
        .id = record.id,
        .name = view_of(record.name),
        .values = record.values,
        .origin = origin,
        .flag = record.flag,
        .entries = entry_fields,
        .total = record.total,
    };
}

// The descriptions of what the fields structs write, with each field that
// they leave out absent

const Layout kRecordLayout{true, true, OffsetType::uint32};

Field absent() {
    return {Absent{}};
}

/// The description of a value that may be left out, or of an absent field
template <class T, class Describe>
Field described(const std::optional<T>& value, Describe describe) {
    return value ? describe(*value) : absent();
}

Field nested(std::vector<Field> fields) {
    return {TableField{{Source::builder, {Layout::headerless(OffsetType::uint32), std::nullopt, std::move(fields)}},
                       std::nullopt}};
}

Nested item(std::vector<Field> fields) {
    return {Source::builder, {Layout::headerless(OffsetType::uint32), std::nullopt, std::move(fields)}};
}

Field string_field(std::string_view string) {
    return {std::string(string)};
}

Field extent_field(const presence::Extent& extent) {
    return {Struct{{{extent.width}, {extent.height}}}};
}

Table describe(const presence::RecordFields& fields) {
    const auto entries = [](std::span<const presence::EntryFields> items) {
        VectorField vector;
        for (const auto& entry : items) {
            vector.items.push_back(item({{entry.key}, described(entry.note, string_field), {entry.weight}}));
        }
        return Field{vector};
    };

    return {kRecordLayout,
            presence::Record::FORMAT_VERSION,
            {
                {fields.id},
                described(fields.name, string_field),
                described(fields.values,
                          [](std::span<const double> values) {
                              return Field{std::vector<double>(values.begin(), values.end())};
                          }),
                described(fields.origin,
                          [](const presence::PointFields& point) {
                              return nested({{point.x}, {point.y}, {point.z}, described(point.label, string_field)});
                          }),
                described(fields.flag, [](bool flag) { return Field{Bool{flag}}; }),
                described(fields.entries, entries),
                described(fields.total, [](std::int64_t total) { return Field{total}; }),
                string_field(fields.label),
                described(fields.extent, extent_field),
            }};
}

Table describe(const presence::RecordV1Fields& fields) {
    const auto entries = [](std::span<const presence::EntryV1Fields> items) {
        VectorField vector;
        for (const auto& entry : items) {
            vector.items.push_back(item({{entry.key}, described(entry.note, string_field)}));
        }
        return Field{vector};
    };

    return {kRecordLayout,
            presence::RecordV1::FORMAT_VERSION,
            {
                {fields.id},
                described(fields.name, string_field),
                described(fields.values,
                          [](std::span<const double> values) {
                              return Field{std::vector<double>(values.begin(), values.end())};
                          }),
                described(fields.origin,
                          [](const presence::PointV1Fields& point) { return nested({{point.x}, {point.y}}); }),
                described(fields.flag, [](bool flag) { return Field{Bool{flag}}; }),
                described(fields.entries, entries),
                described(fields.total, [](std::int64_t total) { return Field{total}; }),
            }};
}

/// The description of a table of the first version as the reader of the
/// second reads it: the fields that the second version added to the record,
/// and the second revision to its point and its entries, are missing
Table as_second_version(Table table) {
    auto& fields = table.fields;
    if (auto* origin = std::get_if<TableField>(&fields[3].value)) {
        // The point's `z` and `label`, which its second revision appended
        origin->nested.table.fields.push_back(absent());
        origin->nested.table.fields.push_back(absent());
    }
    if (auto* entries = std::get_if<VectorField>(&fields[5].value)) {
        for (auto& entry : entries->items) {
            entry.table.fields.push_back(absent());
        }
    }

    fields.push_back(absent());
    fields.push_back(absent());
    return table;
}

// The descriptions of what the readers read, through their getters

/// A scalar that may be missing, as its getter and `has_<field>()` read it:
/// its value when the table holds it, and otherwise absent, when the getter
/// returns its default, as it must
Field scalar_read(Field value, bool held, const Field& default_value) {
    if (held) {
        return value;
    }
    if (!(value == default_value)) {
        throw std::logic_error("A scalar that the table doesn't hold read as other than its default");
    }
    return absent();
}

Field point_read(const presence::Point& point) {
    return nested({{point.x()},
                   {point.y()},
                   scalar_read({point.z()}, point.has_z(), {-0.5}),
                   described(point.label(), string_field)});
}

Field entries_read(const presence::EntryVector& entries) {
    VectorField vector;
    for (const auto& entry : entries.to_vector()) {
        vector.items.push_back(item({{entry.key()},
                                     described(entry.note(), string_field),
                                     scalar_read({entry.weight()}, entry.has_weight(), {0.1F})}));
    }
    return {vector};
}

Table read_record(std::span<const std::uint8_t> bytes) {
    const presence::Record record(bytes);

    return {kRecordLayout,
            presence::Record::version_of(bytes),
            {
                {record.id()},
                described(record.name(), string_field),
                described(record.values(), [](const ArrayView<double>& values) { return Field{values.to_vector()}; }),
                described(record.origin(), point_read),
                scalar_read({Bool{record.flag()}}, record.has_flag(), {Bool{true}}),
                described(record.entries(), entries_read),
                scalar_read({record.total()}, record.has_total(), {std::int64_t{-1}}),
                described(record.label(), string_field),
                described(record.extent(), extent_field),
            }};
}

/// Writes a record's fields, as tables nested in place, and checks that
/// `TableBuilder` writes the same bytes from their description, absent fields
/// with `set_absent()`
RC_GTEST_PROP(GeneratedPresence, ARecordWithAbsentFieldsIsWrittenAsTableBuilderWritesItAndReadsBackAtAnyAddress, ()) {
    const auto record = *records();
    const auto byte_offset = *rc::gen::inRange<std::size_t>(0, 8);
    std::vector<presence::EntryFields> entries;
    const auto fields = fields_of(record, entries);

    const auto bytes = fields.serialize();
    RC_ASSERT(bytes == to_bytes(describe(fields)));
    RC_ASSERT(written_into_any_bytes(fields, bytes.span()));

    const AtByteOffset copy(bytes, byte_offset);
    RC_ASSERT(read_record(copy.bytes()) == describe(fields));
}

/// The generic fields struct writes an optional view of the caller's own
/// entries, which it converts as it writes them, as the plain one writes a
/// span of their fields
RC_GTEST_PROP(GeneratedPresence, AGenericRecordWritesAViewOfTheCallersEntriesAsTheirFields, ()) {
    const auto record = *records();
    std::vector<presence::EntryFields> entries;
    const auto fields = fields_of(record, entries);

    const std::vector<OwnedEntry> none;
    const auto view = (record.entries ? *record.entries : none) | std::views::transform(entry_fields_of);
    using View = std::remove_const_t<decltype(view)>;
    const presence::generic::RecordFields<View> generic{
        .id = fields.id,
        .name = fields.name,
        .values = fields.values,
        .origin = fields.origin,
        .flag = fields.flag,
        .entries = record.entries ? std::optional<View>(view) : std::nullopt,
        .total = fields.total,
        .label = fields.label,
        .extent = fields.extent,
    };

    const auto bytes = generic.serialize();
    RC_ASSERT(bytes == fields.serialize());
    RC_ASSERT(written_into_any_bytes(generic, bytes.span()));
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

/// The reader of the second version reads the first, whose bytes lack the
/// fields that the second added, and whose points and entries lack those
/// that their second revisions appended
RC_GTEST_PROP(GeneratedPresence, ARecordOfTheFirstVersionReadsWithTheFieldsThatTheSecondAddedMissing, ()) {
    const auto record = *records();
    std::vector<presence::EntryV1Fields> entries;
    const auto first = first_version_of(record, entries);

    const auto bytes = first.serialize();
    RC_ASSERT(bytes == to_bytes(describe(first)));
    RC_ASSERT(read_record(bytes) == as_second_version(describe(first)));
}

RC_GTEST_PROP(GeneratedPresence, ARecordOfAVersionBeforeTheFirstOrAfterItsOwnIsRejected, ()) {
    const auto version = *rc::gen::oneOf(rc::gen::inRange<std::uint32_t>(0, 4), values::integers<std::uint32_t>());

    // The version follows the length in the header, which `at()` shows GCC,
    // whose warnings otherwise see a write into no bytes
    auto bytes = presence::RecordFields{.label = "a"}.serialize().to_vector();
    for (std::size_t byte = 0; byte < 4; ++byte) {
        bytes.at(4 + byte) = static_cast<std::uint8_t>(version >> (8 * byte));
    }

    RC_ASSERT(presence::Record::version_of(bytes) == version);
    if (version >= presence::Record::FIRST_VERSION && version <= presence::Record::FORMAT_VERSION) {
        static_cast<void>(presence::Record(bytes));
        return;
    }

    try {
        static_cast<void>(presence::Record(bytes));
        RC_FAIL("A record of a version that its reader doesn't read was read");
    } catch (const DecodeError& error) {
        RC_ASSERT(error.kind() == DecodeError::Kind::unsupported_version);
        RC_ASSERT(error.version() == version);
        RC_ASSERT(error.first_supported() == 1U);
        RC_ASSERT(error.supported() == 2U);
    }
}

TEST(GeneratedPresence, AReaderOfOneVersionKeepsRejectingEveryOther) {
    const auto bytes = presence::RecordFields{.id = 1, .label = ""}.serialize();

    EXPECT_EQ(presence::Record::FIRST_VERSION, 1U);
    EXPECT_EQ(presence::Record::FORMAT_VERSION, 2U);
    EXPECT_THROW(static_cast<void>(presence::RecordV1(bytes)), DecodeError);
}

/// A message without a version has revisions, whose reader finds the field
/// that the second appended missing from the first's bytes, from where its
/// first value starts; it's written whole, every field at a constant
/// position
RC_GTEST_PROP(GeneratedPresence, ASampleOfTheFirstRevisionReadsTheDefaultOfTheFieldThatTheSecondAppended, ()) {
    const auto key = *values::integers<std::uint32_t>();
    const auto count = *values::integers<std::uint16_t>();
    const presence::SampleV1Fields first_fields{.key = key};
    const presence::SampleFields second_fields{.key = key, .count = count};

    const auto first = first_fields.serialize();
    const auto second = second_fields.serialize();
    RC_ASSERT(first == to_bytes({Layout{}, std::nullopt, {{key}}}));
    RC_ASSERT(second == to_bytes({Layout{}, std::nullopt, {{key}, {count}}}));
    RC_ASSERT(written_into_any_bytes(second_fields, second.span()));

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

/// Corrupted records of either version read as values, `std::nullopt`,
/// defaults or decode errors, never another exception, and a scalar that
/// `has_<field>()` finds missing reads as its default
RC_GTEST_PROP(GeneratedPresence, CorruptedRecordsReadAsValuesOrDecodeErrors, ()) {
    const auto record = *records();
    const auto corruption = *values::corruptions();
    std::vector<presence::EntryFields> entries;
    std::vector<presence::EntryV1Fields> first_entries;

    auto copies = values::corrupted(fields_of(record, entries).serialize().to_vector(), corruption);
    const auto first = values::corrupted(first_version_of(record, first_entries).serialize().to_vector(), corruption);
    copies.insert(copies.end(), first.begin(), first.end());

    for (const auto& bytes : copies) {
        try {
            static_cast<void>(read_record(bytes));
        } catch (const DecodeError&) {
            // Corrupted bytes may fail to read
        }
    }
}

/// Bytes, mostly small, so that offsets often lie within them
rc::Gen<std::vector<std::uint8_t>> small_bytes() {
    return values::arrays(rc::gen::weightedOneOf<std::uint8_t>({
                              {4, rc::gen::just(std::uint8_t{0})},
                              {4, rc::gen::inRange<std::uint8_t>(1, 16)},
                              {1, rc::gen::arbitrary<std::uint8_t>()},
                          }),
                          48);
}

RC_GTEST_PROP(GeneratedPresence, ArbitraryBytesReadAsASampleOfValuesOrDecodeErrors, ()) {
    const auto bytes = *small_bytes();
    const presence::Sample sample(bytes);

    try {
        static_cast<void>(sample.key());
    } catch (const DecodeError&) {
        // Arbitrary bytes may fail to read
    }

    try {
        if (!sample.has_count()) {
            RC_ASSERT(sample.count() == 7U);
        }
        static_cast<void>(sample.count());
    } catch (const DecodeError&) {
        // Arbitrary bytes may fail to read
    }
}

// Messages of float16s, arrays of bools and vectors of strings that may be
// missing, and a table of them

/// The values of a detail, whose second revision appended all but `count`
struct OwnedDetail {
    std::uint8_t count;
    std::optional<std::vector<std::string>> names;
    std::optional<Bools> flags;
    std::optional<float> ratio;
};

/// The values of a measured message, which its fields structs view
struct OwnedMeasured {
    std::uint32_t id;
    std::optional<float> ratio;
    std::optional<std::vector<Float16>> ratios;
    std::optional<Bools> flags;
    std::optional<std::vector<std::string>> names;
    std::optional<OwnedDetail> detail;
    std::vector<std::string> tags;
    float scale;
};

rc::Gen<std::vector<std::string>> string_vectors() {
    return values::arrays(values::strings(), 4);
}

/// Measured messages whose float16s are floats of any bits, which their
/// writers round, and whose arrays of float16s hold float16s of any bits,
/// which they write as they are
rc::Gen<OwnedMeasured> measured_messages() {
    return rc::gen::exec([] {
        const auto details = rc::gen::exec([] {
            return OwnedDetail{.count = *values::integers<std::uint8_t>(),
                               .names = *optional(string_vectors()),
                               .flags = *optional(values::bools()),
                               .ratio = *optional(strategy::float32())};
        });

        return OwnedMeasured{
            .id = *values::integers<std::uint32_t>(),
            .ratio = *optional(strategy::float32()),
            .ratios = *optional(values::arrays(strategy::float16())),
            .flags = *optional(values::bools()),
            .names = *optional(string_vectors()),
            .detail = *optional(details),
            .tags = *string_vectors(),
            .scale = *strategy::float32(),
        };
    });
}

/// Views of a measured message's strings, which its fields struct views in
/// turn
struct MeasuredStrings {
    std::optional<std::vector<std::string_view>> names;
    std::optional<std::vector<std::string_view>> detail_names;
    std::vector<std::string_view> tags;
};

std::optional<std::vector<std::string_view>> views_of(const std::optional<std::vector<std::string>>& strings) {
    if (strings) {
        return std::vector<std::string_view>(strings->begin(), strings->end());
    }
    return std::nullopt;
}

/// The fields of a measured message, which view its values, and the views of
/// its strings, which `strings` keeps
presence::MeasuredFields fields_of(const OwnedMeasured& measured, MeasuredStrings& strings) {
    strings.names = views_of(measured.names);
    strings.tags.assign(measured.tags.begin(), measured.tags.end());

    std::optional<presence::DetailFields> detail;
    if (measured.detail) {
        strings.detail_names = views_of(measured.detail->names);
        detail = presence::DetailFields{.count = measured.detail->count,
                                        .names = strings.detail_names,
                                        .flags = measured.detail->flags,
                                        .ratio = measured.detail->ratio};
    }

    return {
        .id = measured.id,
        .ratio = measured.ratio,
        .ratios = measured.ratios,
        .flags = measured.flags,
        .names = strings.names,
        .detail = detail,
        .tags = strings.tags,
        .scale = measured.scale,
    };
}

/// The fields of the first version of a measured message, without those that
/// the second added, and with a detail of the first revision
presence::MeasuredV1Fields first_version_of(const OwnedMeasured& measured, MeasuredStrings& strings) {
    strings.names = views_of(measured.names);

    std::optional<presence::DetailV1Fields> detail;
    if (measured.detail) {
        detail = presence::DetailV1Fields{.count = measured.detail->count};
    }

    return {
        .id = measured.id,
        .ratio = measured.ratio,
        .ratios = measured.ratios,
        .flags = measured.flags,
        .names = strings.names,
        .detail = detail,
    };
}

const Layout kMeasuredLayout{true, true, OffsetType::uint32};

/// A float written as a float16: rounded to the nearest, and a NaN to the
/// quiet NaN of its sign
Field float16_field(float value) {
    return {Float16(value)};
}

Field float16_array_field(std::span<const Float16> values) {
    return {std::vector<Float16>(values.begin(), values.end())};
}

Field bools_field(std::span<const bool> flags) {
    return {Bools(flags)};
}

Field string_vector_field(std::span<const std::string_view> strings) {
    return {StringVectorField{{strings.begin(), strings.end()}}};
}

Table describe(const presence::MeasuredFields& fields) {
    const auto nested_detail = [](const presence::DetailFields& detail) {
        return nested({{detail.count},
                       described(detail.names, string_vector_field),
                       described(detail.flags, bools_field),
                       described(detail.ratio, float16_field)});
    };

    return {kMeasuredLayout,
            presence::Measured::FORMAT_VERSION,
            {
                {fields.id},
                described(fields.ratio, float16_field),
                described(fields.ratios, float16_array_field),
                described(fields.flags, bools_field),
                described(fields.names, string_vector_field),
                described(fields.detail, nested_detail),
                string_vector_field(fields.tags),
                float16_field(fields.scale),
            }};
}

Table describe(const presence::MeasuredV1Fields& fields) {
    return {kMeasuredLayout,
            presence::MeasuredV1::FORMAT_VERSION,
            {
                {fields.id},
                described(fields.ratio, float16_field),
                described(fields.ratios, float16_array_field),
                described(fields.flags, bools_field),
                described(fields.names, string_vector_field),
                described(fields.detail,
                          [](const presence::DetailV1Fields& detail) { return nested({Field{detail.count}}); }),
            }};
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
    fields.push_back(absent());
    fields.push_back(absent());
    return table;
}

/// A float16 as its getter reads it, the float that it widens to, which
/// must be one: its bits are a float16's, which a NaN keeps as its payload
Field float16_read(float value) {
    const auto bits = std::bit_cast<std::uint32_t>(value);
    const auto float16 = std::isnan(value) ? Float16::from_bits(static_cast<std::uint16_t>(
                                                 ((bits >> 16) & 0x8000U) | 0x7c00U | ((bits >> 13) & 0x3ffU)))
                                           : Float16(value);
    if (widened_float16(float16.bits()) != bits) {
        throw std::logic_error("A float16 read as a float that no float16 widens to");
    }
    return {float16};
}

Field float16_array_read(const ArrayView<Float16>& values) {
    return {values.to_vector()};
}

Field bools_read(std::span<const std::uint8_t> flags) {
    return {Bools::from_bytes(flags)};
}

Field string_vector_read(const StringVector& strings) {
    const auto views = strings.to_vector();
    return {StringVectorField{{views.begin(), views.end()}}};
}

Field detail_read(const presence::Detail& detail) {
    return nested({{detail.count()},
                   described(detail.names(), string_vector_read),
                   described(detail.flags(), bools_read),
                   scalar_read(float16_read(detail.ratio()), detail.has_ratio(), {Float16(0.0F)})});
}

Table read_measured(std::span<const std::uint8_t> bytes) {
    const presence::Measured measured(bytes);

    return {kMeasuredLayout,
            presence::Measured::version_of(bytes),
            {
                {measured.id()},
                scalar_read(float16_read(measured.ratio()), measured.has_ratio(), {Float16(1.5F)}),
                described(measured.ratios(), float16_array_read),
                described(measured.flags(), bools_read),
                described(measured.names(), string_vector_read),
                described(measured.detail(), detail_read),
                described(measured.tags(), string_vector_read),
                scalar_read(float16_read(measured.scale()), measured.has_scale(), {Float16(0.0F)}),
            }};
}

Table read_first_version(std::span<const std::uint8_t> bytes) {
    const presence::MeasuredV1 measured(bytes);

    return {kMeasuredLayout,
            presence::MeasuredV1::version_of(bytes),
            {
                {measured.id()},
                scalar_read(float16_read(measured.ratio()), measured.has_ratio(), {Float16(1.5F)}),
                described(measured.ratios(), float16_array_read),
                described(measured.flags(), bools_read),
                described(measured.names(), string_vector_read),
                described(measured.detail(),
                          [](const presence::DetailV1& detail) { return nested({Field{detail.count()}}); }),
            }};
}

/// Optional float16s, arrays of float16s and of bools, vectors of strings
/// and a table of them are written as `TableBuilder` writes them, and read
/// back at any address as written, or as `std::nullopt` or a float16's
/// default where they're absent
RC_GTEST_PROP(GeneratedPresence, OptionalFloat16sBoolsAndStringsAreWrittenAsTableBuilderWritesThemAndReadBack, ()) {
    const auto measured = *measured_messages();
    const auto byte_offset = *rc::gen::inRange<std::size_t>(0, 8);
    MeasuredStrings strings;
    const auto fields = fields_of(measured, strings);

    const auto bytes = fields.serialize();
    RC_ASSERT(bytes == to_bytes(describe(fields)));
    RC_ASSERT(written_into_any_bytes(fields, bytes.span()));

    const AtByteOffset copy(bytes, byte_offset);
    RC_ASSERT(read_measured(copy.bytes()) == describe(fields));
}

/// The vector of strings and the float16 that the second version added, and
/// those that the second revision of the detail added, are missing from the
/// first version's bytes, which its own reader reads back
RC_GTEST_PROP(GeneratedPresence, AMeasuredMessageOfTheFirstVersionReadsWithTheFieldsOfTheSecondMissing, ()) {
    const auto measured = *measured_messages();
    const auto byte_offset = *rc::gen::inRange<std::size_t>(0, 8);
    MeasuredStrings strings;
    const auto first = first_version_of(measured, strings);

    const auto bytes = first.serialize();
    RC_ASSERT(bytes == to_bytes(describe(first)));
    RC_ASSERT(written_into_any_bytes(first, bytes.span()));

    const AtByteOffset copy(bytes, byte_offset);
    RC_ASSERT(presence::Measured::version_of(copy.bytes()) == 1U);
    RC_ASSERT(read_measured(copy.bytes()) == measured_as_second_version(describe(first)));
    RC_ASSERT(read_first_version(copy.bytes()) == describe(first));
}

/// Corrupted measured messages of either version read as values,
/// `std::nullopt`, defaults or decode errors with the readers of both
RC_GTEST_PROP(GeneratedPresence, CorruptedMeasuredMessagesReadAsValuesOrDecodeErrors, ()) {
    const auto measured = *measured_messages();
    const auto corruption = *values::corruptions();
    MeasuredStrings strings;
    MeasuredStrings first_strings;

    auto copies = values::corrupted(fields_of(measured, strings).serialize().to_vector(), corruption);
    const auto first = values::corrupted(first_version_of(measured, first_strings).serialize().to_vector(), corruption);
    copies.insert(copies.end(), first.begin(), first.end());

    for (const auto& bytes : copies) {
        try {
            static_cast<void>(read_measured(bytes));
        } catch (const DecodeError&) {
            // Corrupted bytes may fail to read
        }
        try {
            static_cast<void>(read_first_version(bytes));
        } catch (const DecodeError&) {
            // Corrupted bytes may fail to read
        }
    }
}

}  // namespace
}  // namespace tafla::test
