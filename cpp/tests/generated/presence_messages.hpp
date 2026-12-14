// The messages and the struct of `schemas/presence.tafla`: optional fields,
// which their writers leave out with the offset 0, as
// `TableBuilder::set_absent()` does, and fields that a later version of a
// message or a later revision of a table appends, which their readers find
// missing from the tables that don't hold them. A getter returns
// `std::nullopt` for a missing field, or a scalar's default, which
// `has_<field>()` tells apart, and which the descriptions of what a reader
// reads hold as absent. The messages and tables named `V1` are an earlier
// version or revision of the others.

#ifndef TAFLA_TEST_GENERATED_PRESENCE_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_PRESENCE_MESSAGES_HPP

#include <rapidcheck.h>

#include <bit>
#include <cmath>
#include <cstdint>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include "common/read_bits.hpp"
#include "common/strategy.hpp"
#include "common/values.hpp"
#include "messages.hpp"
#include "presence/presence.hpp"

namespace tafla::test::presence_messages {

// The struct

struct Extent : StructEntry<presence::Extent> {
    static constexpr std::string_view kName = "Extent";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(strategy::float32(), strategy::float32());
    }

    static void push_scalars(const Struct& extent, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{extent.width}, {extent.height}});
    }
};

// The pieces of the descriptions of optional values

inline std::optional<std::string_view> view_of(const std::optional<std::string>& string) {
    if (string) {
        return *string;
    }
    return std::nullopt;
}

inline std::optional<std::vector<std::string_view>> views_of(const std::optional<std::vector<std::string>>& strings) {
    if (strings) {
        return test::views_of(*strings);
    }
    return std::nullopt;
}

template <class T>
Field array_field(std::span<const T> values) {
    return {vector_of(values)};
}

template <class T>
Field array_read(const ArrayView<T>& values) {
    return {values.to_vector()};
}

inline Field bools_field(std::span<const bool> flags) {
    return {Bools(flags)};
}

inline Field bools_read(std::span<const std::uint8_t> flags) {
    return {Bools::from_bytes(flags)};
}

/// A float written as a float16: rounded to the nearest, and a NaN to the
/// quiet NaN of its sign
inline Field float16_field(float value) {
    return {Float16(value)};
}

/// A float16 as its getter reads it, the float that it widens to, which
/// must be one: its bits are a float16's, which a NaN keeps as its payload
inline Field float16_read(float value) {
    const auto bits = std::bit_cast<std::uint32_t>(value);
    const auto float16 = std::isnan(value) ? Float16::from_bits(static_cast<std::uint16_t>(
                                                 ((bits >> 16) & 0x8000U) | 0x7c00U | ((bits >> 13) & 0x3ffU)))
                                           : Float16(value);
    if (widened_float16(float16.bits()) != bits) {
        throw std::logic_error("A float16 read as a float that no float16 widens to");
    }
    return {float16};
}

// Messages

template <class Reader, class Fields>
struct PresenceMessage : Message<Reader, Fields> {
    static constexpr std::string_view kSchema = "presence";
};

/// The values of a record of either version, which its fields structs view:
/// the first's are those that the second has too, of its point's and
/// entries' first revisions
struct RecordValues {
    struct Entry {
        std::uint16_t key;
        std::optional<std::string> note;
        float weight;
    };

    struct Point {
        double x;
        double y;
        double z;
        std::optional<std::string> label;
    };

    std::uint32_t id;
    std::optional<std::string> name;
    std::optional<std::vector<double>> values;
    std::optional<Point> origin;
    std::optional<bool> flag;
    std::optional<std::vector<Entry>> entries;
    std::optional<std::int64_t> total;
    std::string label;
    std::optional<presence::Extent> extent;
};

inline rc::Gen<RecordValues> records() {
    const auto entries = rc::gen::construct<RecordValues::Entry>(
        values::integers<std::uint16_t>(), values::optional(values::strings()), strategy::float32());
    const auto points = rc::gen::construct<RecordValues::Point>(
        strategy::float64(), strategy::float64(), strategy::float64(), values::optional(values::strings()));

    return rc::gen::construct<RecordValues>(
        values::integers<std::uint32_t>(), values::optional(values::strings()),
        values::optional(values::arrays(strategy::float64(), 4)), values::optional(points),
        values::optional(rc::gen::arbitrary<bool>()), values::optional(values::arrays(entries, 3)),
        values::optional(values::integers<std::int64_t>()), values::strings(), values::optional(Extent::values()));
}

/// The fields of the entries of a record of either version, whose entry
/// fields `entry_fields` makes, or nothing if it has none
template <class EntryFields, class Make>
std::optional<std::vector<EntryFields>> entries_of(const RecordValues& values, Make entry_fields) {
    if (!values.entries) {
        return std::nullopt;
    }

    std::vector<EntryFields> entries;
    for (const auto& entry : *values.entries) {
        entries.push_back(entry_fields(entry));
    }
    return entries;
}

template <class T>
std::optional<std::span<const T>> span_of(const std::optional<std::vector<T>>& values) {
    if (values) {
        return std::span<const T>(*values);
    }
    return std::nullopt;
}

struct Record : PresenceMessage<presence::Record, presence::RecordFields> {
    static constexpr std::string_view kName = "Record";

    static rc::Gen<RecordValues> values() {
        return records();
    }

    static presence::EntryFields entry_fields(const RecordValues::Entry& entry) {
        return {.key = entry.key, .note = view_of(entry.note), .weight = entry.weight};
    }

    template <class Use>
    static void with_fields(const RecordValues& values, Use use) {
        const auto entries = entries_of<presence::EntryFields>(values, entry_fields);
        std::optional<presence::PointFields> origin;
        if (values.origin) {
            const auto& point = *values.origin;
            origin = presence::PointFields{.x = point.x, .y = point.y, .z = point.z, .label = view_of(point.label)};
        }

        use(Fields{
            .id = values.id,
            .name = view_of(values.name),
            .values = span_of(values.values),
            .origin = origin,
            .flag = values.flag,
            .entries = span_of(entries),
            .total = values.total,
            .label = values.label,
            .extent = values.extent,
        });
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto describe_point = [](const presence::PointFields& point) {
            return nested({{point.x}, {point.y}, {point.z}, described(point.label, string_field)});
        };
        const auto describe_entries = [](std::span<const presence::EntryFields> entries) {
            return vector_field(entries, [](const presence::EntryFields& entry) {
                return std::vector<Field>{{entry.key}, described(entry.note, string_field), {entry.weight}};
            });
        };

        return {{fields.id},
                described(fields.name, string_field),
                described(fields.values, array_field<double>),
                described(fields.origin, describe_point),
                described(fields.flag, [](bool flag) { return Field{Bool{flag}}; }),
                described(fields.entries, describe_entries),
                described(fields.total, [](std::int64_t total) { return Field{total}; }),
                string_field(fields.label),
                described(fields.extent, struct_field<Extent>)};
    }

    static std::vector<Field> read(const Reader& record, Items way) {
        const auto read_point = [](const presence::Point& point) {
            return nested({{point.x()},
                           {point.y()},
                           scalar_read({point.z()}, point.has_z(), {-0.5}),
                           described(point.label(), string_field)});
        };
        const auto read_entries = [way](const presence::EntryVector& entries) {
            return vector_field(items_of(entries, way), [](const presence::Entry& entry) {
                return std::vector<Field>{{entry.key()},
                                          described(entry.note(), string_field),
                                          scalar_read({entry.weight()}, entry.has_weight(), {0.1F})};
            });
        };

        return {{record.id()},
                described(record.name(), string_field),
                described(record.values(), array_read<double>),
                described(record.origin(), read_point),
                scalar_read({Bool{record.flag()}}, record.has_flag(), {Bool{true}}),
                described(record.entries(), read_entries),
                scalar_read({record.total()}, record.has_total(), {std::int64_t{-1}}),
                described(record.label(), string_field),
                described(record.extent(), struct_field<Extent>)};
    }
};

struct RecordV1 : PresenceMessage<presence::RecordV1, presence::RecordV1Fields> {
    static constexpr std::string_view kName = "RecordV1";

    static rc::Gen<RecordValues> values() {
        return records();
    }

    static presence::EntryV1Fields entry_fields(const RecordValues::Entry& entry) {
        return {.key = entry.key, .note = view_of(entry.note)};
    }

    template <class Use>
    static void with_fields(const RecordValues& values, Use use) {
        const auto entries = entries_of<presence::EntryV1Fields>(values, entry_fields);
        std::optional<presence::PointV1Fields> origin;
        if (values.origin) {
            origin = presence::PointV1Fields{.x = values.origin->x, .y = values.origin->y};
        }

        use(Fields{
            .id = values.id,
            .name = view_of(values.name),
            .values = span_of(values.values),
            .origin = origin,
            .flag = values.flag,
            .entries = span_of(entries),
            .total = values.total,
        });
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto describe_point = [](const presence::PointV1Fields& point) { return nested({{point.x}, {point.y}}); };
        const auto describe_entries = [](std::span<const presence::EntryV1Fields> entries) {
            return vector_field(entries, [](const presence::EntryV1Fields& entry) {
                return std::vector<Field>{{entry.key}, described(entry.note, string_field)};
            });
        };

        return {{fields.id},
                described(fields.name, string_field),
                described(fields.values, array_field<double>),
                described(fields.origin, describe_point),
                described(fields.flag, [](bool flag) { return Field{Bool{flag}}; }),
                described(fields.entries, describe_entries),
                described(fields.total, [](std::int64_t total) { return Field{total}; })};
    }

    static std::vector<Field> read(const Reader& record, Items way) {
        const auto read_point = [](const presence::PointV1& point) { return nested({{point.x()}, {point.y()}}); };
        const auto read_entries = [way](const presence::EntryV1Vector& entries) {
            return vector_field(items_of(entries, way), [](const presence::EntryV1& entry) {
                return std::vector<Field>{{entry.key()}, described(entry.note(), string_field)};
            });
        };

        return {{record.id()},
                described(record.name(), string_field),
                described(record.values(), array_read<double>),
                described(record.origin(), read_point),
                scalar_read({Bool{record.flag()}}, record.has_flag(), {Bool{true}}),
                described(record.entries(), read_entries),
                scalar_read({record.total()}, record.has_total(), {std::int64_t{-1}})};
    }
};

struct Sample : PresenceMessage<presence::Sample, presence::SampleFields> {
    static constexpr std::string_view kName = "Sample";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::uint32_t>(), values::integers<std::uint16_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.key}, {fields.count}};
    }

    static std::vector<Field> read(const Reader& sample, Items /*way*/) {
        return {{sample.key()}, scalar_read({sample.count()}, sample.has_count(), {std::uint16_t{7}})};
    }
};

struct SampleV1 : PresenceMessage<presence::SampleV1, presence::SampleV1Fields> {
    static constexpr std::string_view kName = "SampleV1";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::uint32_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.key}};
    }

    static std::vector<Field> read(const Reader& sample, Items /*way*/) {
        return {{sample.key()}};
    }
};

/// A message of enums that may be missing, whose second revision appended
/// `floor`
struct Graded : PresenceMessage<presence::Graded, presence::GradedFields> {
    static constexpr std::string_view kName = "Graded";

    struct Values {
        std::uint8_t grade;
        std::optional<presence::Level> level;
        std::optional<std::vector<std::uint8_t>> levels;
        presence::Level floor;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(
            values::integers<std::uint8_t>(), values::optional(values::enums<presence::Level>()),
            values::optional(values::arrays(values::integers<std::uint8_t>(), 8)), values::enums<presence::Level>());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{
            .grade = values.grade, .level = values.level, .levels = span_of(values.levels), .floor = values.floor});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.grade},
                described(fields.level, [](presence::Level level) { return Field{integer(level)}; }),
                described(fields.levels, array_field<std::uint8_t>),
                {integer(fields.floor)}};
    }

    static std::vector<Field> read(const Reader& graded, Items /*way*/) {
        return {{graded.grade()},
                scalar_read({integer(graded.level())}, graded.has_level(), {std::uint8_t{2}}),
                described(graded.levels(), array_field<std::uint8_t>),
                scalar_read({integer(graded.floor())}, graded.has_floor(), {std::uint8_t{0}})};
    }
};

/// The values of a measured message of either version, which its fields
/// structs view: the first's are those that the second has too, of its
/// detail's first revision. Its float16s are floats of any bits, which the
/// writers round, and its arrays of float16s hold float16s of any bits,
/// which they write as they are.
struct MeasuredValues {
    /// The values of a detail, whose second revision appended all but
    /// `count`
    struct Detail {
        std::uint8_t count;
        std::optional<std::vector<std::string>> names;
        std::optional<Bools> flags;
        std::optional<float> ratio;
    };

    std::uint32_t id;
    std::optional<float> ratio;
    std::optional<std::vector<Float16>> ratios;
    std::optional<Bools> flags;
    std::optional<std::vector<std::string>> names;
    std::optional<Detail> detail;
    std::vector<std::string> tags;
    float scale;
};

inline rc::Gen<MeasuredValues> measured_values() {
    const auto strings = values::arrays(values::strings(), 4);
    const auto details = rc::gen::construct<MeasuredValues::Detail>(
        values::integers<std::uint8_t>(), values::optional(strings), values::optional(values::bools()),
        values::optional(strategy::float32()));

    return rc::gen::construct<MeasuredValues>(values::integers<std::uint32_t>(), values::optional(strategy::float32()),
                                              values::optional(values::arrays(strategy::float16())),
                                              values::optional(values::bools()), values::optional(strings),
                                              values::optional(details), strings, strategy::float32());
}

inline std::optional<std::span<const bool>> span_of(const std::optional<Bools>& bools) {
    if (bools) {
        return std::span<const bool>(*bools);
    }
    return std::nullopt;
}

struct Measured : PresenceMessage<presence::Measured, presence::MeasuredFields> {
    static constexpr std::string_view kName = "Measured";

    static rc::Gen<MeasuredValues> values() {
        return measured_values();
    }

    template <class Use>
    static void with_fields(const MeasuredValues& values, Use use) {
        const auto names = views_of(values.names);
        const auto tags = test::views_of(values.tags);

        std::optional<std::vector<std::string_view>> detail_names;
        std::optional<presence::DetailFields> detail;
        if (values.detail) {
            detail_names = views_of(values.detail->names);
            detail = presence::DetailFields{.count = values.detail->count,
                                            .names = span_of(detail_names),
                                            .flags = span_of(values.detail->flags),
                                            .ratio = values.detail->ratio};
        }

        use(Fields{
            .id = values.id,
            .ratio = values.ratio,
            .ratios = span_of(values.ratios),
            .flags = span_of(values.flags),
            .names = span_of(names),
            .detail = detail,
            .tags = tags,
            .scale = values.scale,
        });
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto describe_detail = [](const presence::DetailFields& detail) {
            return nested({{detail.count},
                           described(detail.names, strings_field),
                           described(detail.flags, bools_field),
                           described(detail.ratio, float16_field)});
        };

        return {{fields.id},
                described(fields.ratio, float16_field),
                described(fields.ratios, array_field<Float16>),
                described(fields.flags, bools_field),
                described(fields.names, strings_field),
                described(fields.detail, describe_detail),
                strings_field(fields.tags),
                float16_field(fields.scale)};
    }

    static std::vector<Field> read(const Reader& measured, Items way) {
        const auto read_strings = [way](const StringVector& strings) { return strings_read(strings, way); };
        const auto read_detail = [&read_strings](const presence::Detail& detail) {
            return nested({{detail.count()},
                           described(detail.names(), read_strings),
                           described(detail.flags(), bools_read),
                           scalar_read(float16_read(detail.ratio()), detail.has_ratio(), {Float16(0.0F)})});
        };

        return {{measured.id()},
                scalar_read(float16_read(measured.ratio()), measured.has_ratio(), {Float16(1.5F)}),
                described(measured.ratios(), array_read<Float16>),
                described(measured.flags(), bools_read),
                described(measured.names(), read_strings),
                described(measured.detail(), read_detail),
                described(measured.tags(), read_strings),
                scalar_read(float16_read(measured.scale()), measured.has_scale(), {Float16(0.0F)})};
    }
};

struct MeasuredV1 : PresenceMessage<presence::MeasuredV1, presence::MeasuredV1Fields> {
    static constexpr std::string_view kName = "MeasuredV1";

    static rc::Gen<MeasuredValues> values() {
        return measured_values();
    }

    template <class Use>
    static void with_fields(const MeasuredValues& values, Use use) {
        const auto names = views_of(values.names);

        std::optional<presence::DetailV1Fields> detail;
        if (values.detail) {
            detail = presence::DetailV1Fields{.count = values.detail->count};
        }

        use(Fields{
            .id = values.id,
            .ratio = values.ratio,
            .ratios = span_of(values.ratios),
            .flags = span_of(values.flags),
            .names = span_of(names),
            .detail = detail,
        });
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id},
                described(fields.ratio, float16_field),
                described(fields.ratios, array_field<Float16>),
                described(fields.flags, bools_field),
                described(fields.names, strings_field),
                described(fields.detail,
                          [](const presence::DetailV1Fields& detail) { return nested({Field{detail.count}}); })};
    }

    static std::vector<Field> read(const Reader& measured, Items way) {
        const auto read_strings = [way](const StringVector& strings) { return strings_read(strings, way); };

        return {{measured.id()},
                scalar_read(float16_read(measured.ratio()), measured.has_ratio(), {Float16(1.5F)}),
                described(measured.ratios(), array_read<Float16>),
                described(measured.flags(), bools_read),
                described(measured.names(), read_strings),
                described(measured.detail(),
                          [](const presence::DetailV1& detail) { return nested({Field{detail.count()}}); })};
    }
};

/// A message whose versions lie past the largest 32-bit signed integer
struct Wide : PresenceMessage<presence::Wide, presence::WideFields> {
    static constexpr std::string_view kName = "Wide";

    struct Values {
        std::uint32_t id;
        std::string label;
        std::uint32_t count;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::integers<std::uint32_t>(), values::strings(),
                                          values::integers<std::uint32_t>());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.id = values.id, .label = values.label, .count = values.count});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}, string_field(fields.label), {fields.count}};
    }

    static std::vector<Field> read(const Reader& wide, Items /*way*/) {
        return {{wide.id()},
                described(wide.label(), string_field),
                scalar_read({wide.count()}, wide.has_count(), {std::uint32_t{7}})};
    }
};

struct WideV1 : PresenceMessage<presence::WideV1, presence::WideV1Fields> {
    static constexpr std::string_view kName = "WideV1";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::uint32_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}};
    }

    static std::vector<Field> read(const Reader& wide, Items /*way*/) {
        return {{wide.id()}};
    }
};

/// A message whose fields both of its versions hold
struct Interval : PresenceMessage<presence::Interval, presence::IntervalFields> {
    static constexpr std::string_view kName = "Interval";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::int32_t>(), values::integers<std::int32_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.start}, {fields.stop}};
    }

    static std::vector<Field> read(const Reader& interval, Items /*way*/) {
        return {{interval.start()}, {interval.stop()}};
    }
};

struct IntervalV1 : PresenceMessage<presence::IntervalV1, presence::IntervalV1Fields> {
    static constexpr std::string_view kName = "IntervalV1";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::int32_t>(), values::integers<std::int32_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.start}, {fields.stop}};
    }

    static std::vector<Field> read(const Reader& interval, Items /*way*/) {
        return {{interval.start()}, {interval.stop()}};
    }
};

}  // namespace tafla::test::presence_messages

namespace tafla::test {

using PresenceMessages =
    List<presence_messages::Record, presence_messages::RecordV1, presence_messages::Sample, presence_messages::SampleV1,
         presence_messages::Graded, presence_messages::Measured, presence_messages::MeasuredV1, presence_messages::Wide,
         presence_messages::WideV1, presence_messages::Interval, presence_messages::IntervalV1>;

using PresenceStructs = List<presence_messages::Extent>;

}  // namespace tafla::test

#endif
