// The messages and structs of `schemas/fixed_fields.tafla`, whose fields'
// sizes the schema fixes: messages that tafla-gen writes whole, laying out
// their fields and the fixed tables in them itself, and messages that it
// writes with `TableSizer` and `TableWriter`, in every offset type and header

#ifndef TAFLA_TEST_GENERATED_FIXED_FIELDS_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_FIXED_FIELDS_MESSAGES_HPP

#include <rapidcheck.h>

#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

#include "common/strategy.hpp"
#include "common/values.hpp"
#include "fixed_fields/fixed_fields.hpp"
#include "messages.hpp"

namespace tafla::test::fixed_fields_messages {

// Structs

struct Vec2 : StructEntry<fixed_fields::Vec2> {
    static constexpr std::string_view kName = "Vec2";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(strategy::float32(), strategy::float32());
    }

    static void push_scalars(const Struct& vec2, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{vec2.x}, {vec2.y}});
    }
};

struct Quad : StructEntry<fixed_fields::Quad> {
    static constexpr std::string_view kName = "Quad";

    static rc::Gen<Struct> values() {
        const auto float64 = strategy::float64();
        return rc::gen::construct<Struct>(float64, float64, float64, float64, float64, float64, float64, float64);
    }

    static void push_scalars(const Struct& quad, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{quad.a}, {quad.b}, {quad.c}, {quad.d}, {quad.e}, {quad.f}, {quad.g}, {quad.h}});
    }
};

struct Block : StructEntry<fixed_fields::Block> {
    static constexpr std::string_view kName = "Block";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(Quad::values(), Quad::values(), Quad::values(), Quad::values());
    }

    static void push_scalars(const Struct& block, std::vector<Field>& scalars) {
        for (const auto& quad : {block.first, block.second, block.third, block.fourth}) {
            Quad::push_scalars(quad, scalars);
        }
    }
};

// Tables of fixed fields, which messages nest

inline rc::Gen<fixed_fields::RangeFields> ranges() {
    return rc::gen::construct<fixed_fields::RangeFields>(values::integers<std::uint32_t>(),
                                                         values::integers<std::uint32_t>());
}

inline rc::Gen<fixed_fields::FrameFields> frames() {
    return rc::gen::construct<fixed_fields::FrameFields>(Vec2::values(), ranges(), values::integers<std::uint16_t>());
}

inline std::vector<Field> describe_range(const fixed_fields::RangeFields& range) {
    return {{range.start}, {range.end}};
}

inline std::vector<Field> read_range(const fixed_fields::Range& range) {
    return {{range.start()}, {range.end()}};
}

inline std::vector<Field> describe_frame(const fixed_fields::FrameFields& frame) {
    return {struct_field<Vec2>(frame.origin), nested(describe_range(frame.range)), {frame.flags}};
}

inline std::vector<Field> read_frame(const fixed_fields::Frame& frame) {
    return {struct_field<Vec2>(frame.origin()), nested(read_range(frame.range())), {frame.flags()}};
}

// Messages

template <class Reader, class Fields>
struct FixedFieldsMessage : Message<Reader, Fields> {
    static constexpr std::string_view kSchema = "fixed_fields";
};

struct Tiny : FixedFieldsMessage<fixed_fields::Tiny, fixed_fields::TinyFields> {
    static constexpr std::string_view kName = "Tiny";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::uint16_t>(), values::integers<std::uint8_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}, {fields.kind}};
    }

    static std::vector<Field> read(const Reader& tiny, Items /*way*/) {
        return {{tiny.id()}, {tiny.kind()}};
    }
};

struct Tagged : FixedFieldsMessage<fixed_fields::Tagged, fixed_fields::TaggedFields> {
    static constexpr std::string_view kName = "Tagged";

    struct Values {
        std::uint32_t id;
        fixed_fields::Vec2 position;
        std::string label;
    };

    /// Labels of characters of every length in UTF-8, and of letters about
    /// as long as a `Tagged`'s `uint8` offsets address after its fixed
    /// fields, 237 bytes, and longer
    static rc::Gen<Values> values() {
        const auto letters = [](std::size_t length) {
            return rc::gen::container<std::string>(length, rc::gen::inRange('a', static_cast<char>('z' + 1)));
        };
        const auto labels =
            rc::gen::oneOf(values::strings(), rc::gen::mapcat(rc::gen::inRange<std::size_t>(230, 246), letters));
        return rc::gen::construct<Values>(values::integers<std::uint32_t>(), Vec2::values(), labels);
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.id = values.id, .position = values.position, .label = values.label});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}, struct_field<Vec2>(fields.position), string_field(fields.label)};
    }

    static std::vector<Field> read(const Reader& tagged, Items /*way*/) {
        return {{tagged.id()}, struct_field<Vec2>(tagged.position()), string_field(tagged.label())};
    }
};

struct Header : FixedFieldsMessage<fixed_fields::Header, fixed_fields::HeaderFields> {
    static constexpr std::string_view kName = "Header";

    struct Values {
        std::uint8_t kind;
        std::uint16_t length;
        std::vector<std::uint8_t> values;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::integers<std::uint8_t>(), values::integers<std::uint16_t>(),
                                          values::arrays(values::integers<std::uint8_t>()));
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.kind = values.kind, .length = values.length, .values = values.values});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.kind}, {fields.length}, {vector_of(fields.values)}};
    }

    static std::vector<Field> read(const Reader& header, Items /*way*/) {
        return {{header.kind()}, {header.length()}, {vector_of(header.values())}};
    }
};

struct Pixel : FixedFieldsMessage<fixed_fields::Pixel, fixed_fields::PixelFields> {
    static constexpr std::string_view kName = "Pixel";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(Vec2::values(), values::integers<std::uint32_t>());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {struct_field<Vec2>(fields.position), {fields.color}};
    }

    static std::vector<Field> read(const Reader& pixel, Items /*way*/) {
        return {struct_field<Vec2>(pixel.position()), {pixel.color()}};
    }
};

struct Strip : FixedFieldsMessage<fixed_fields::Strip, fixed_fields::StripFields> {
    static constexpr std::string_view kName = "Strip";

    struct Values {
        std::uint32_t id;
        fixed_fields::Vec2 origin;
        std::vector<std::uint16_t> values;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::integers<std::uint32_t>(), Vec2::values(),
                                          values::arrays(values::integers<std::uint16_t>()));
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.id = values.id, .origin = values.origin, .values = values.values});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}, struct_field<Vec2>(fields.origin), {vector_of(fields.values)}};
    }

    static std::vector<Field> read(const Reader& strip, Items /*way*/) {
        return {{strip.id()}, struct_field<Vec2>(strip.origin()), {strip.values().to_vector()}};
    }
};

struct Box : FixedFieldsMessage<fixed_fields::Box, fixed_fields::BoxFields> {
    static constexpr std::string_view kName = "Box";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(Vec2::values(), Vec2::values(), ranges());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {struct_field<Vec2>(fields.min_), struct_field<Vec2>(fields.max_), nested(describe_range(fields.range))};
    }

    static std::vector<Field> read(const Reader& box, Items /*way*/) {
        return {struct_field<Vec2>(box.min_()), struct_field<Vec2>(box.max_()), nested(read_range(box.range()))};
    }
};

struct Track : FixedFieldsMessage<fixed_fields::Track, fixed_fields::TrackFields> {
    static constexpr std::string_view kName = "Track";

    struct Values {
        std::uint32_t id;
        fixed_fields::Vec2 origin;
        fixed_fields::FrameFields frame;
        std::vector<float> points;
        std::string name;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::integers<std::uint32_t>(), Vec2::values(), frames(),
                                          values::arrays(strategy::float32()), values::strings());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.id = values.id,
                   .origin = values.origin,
                   .frame = values.frame,
                   .points = values.points,
                   .name = values.name});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id},
                struct_field<Vec2>(fields.origin),
                nested(describe_frame(fields.frame)),
                {vector_of(fields.points)},
                string_field(fields.name)};
    }

    static std::vector<Field> read(const Reader& track, Items /*way*/) {
        return {{track.id()},
                struct_field<Vec2>(track.origin()),
                nested(read_frame(track.frame())),
                {track.points().to_vector()},
                string_field(track.name())};
    }
};

struct Label : FixedFieldsMessage<fixed_fields::Label, fixed_fields::LabelFields> {
    static constexpr std::string_view kName = "Label";

    static rc::Gen<std::string> values() {
        return values::strings();
    }

    template <class Use>
    static void with_fields(const std::string& text, Use use) {
        use(Fields{.text = text});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {string_field(fields.text)};
    }

    static std::vector<Field> read(const Reader& label, Items /*way*/) {
        return {string_field(label.text())};
    }
};

struct Span : FixedFieldsMessage<fixed_fields::Span, fixed_fields::SpanFields> {
    static constexpr std::string_view kName = "Span";

    struct Values {
        std::string name;
        fixed_fields::RangeFields range;
        fixed_fields::FrameFields frame;
        std::vector<fixed_fields::RangeFields> ranges;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::strings(), fixed_fields_messages::ranges(), frames(),
                                          values::arrays(fixed_fields_messages::ranges(), 8));
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.name = values.name, .range = values.range, .frame = values.frame, .ranges = values.ranges});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {string_field(fields.name), nested(describe_range(fields.range)), nested(describe_frame(fields.frame)),
                vector_field(fields.ranges, describe_range)};
    }

    static std::vector<Field> read(const Reader& span, Items way) {
        return {string_field(span.name()), nested(read_range(span.range())), nested(read_frame(span.frame())),
                vector_field(items_of(span.ranges(), way), read_range)};
    }
};

struct Series : FixedFieldsMessage<fixed_fields::Series, fixed_fields::SeriesFields> {
    static constexpr std::string_view kName = "Series";

    static auto values() {
        return values::arrays(rc::gen::construct<fixed_fields::ReadingFields>(Vec2::values(), ranges()), 8);
    }

    template <class Use>
    static void with_fields(const std::vector<fixed_fields::ReadingFields>& values, Use use) {
        use(Fields{.readings = values});
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto describe_reading = [](const fixed_fields::ReadingFields& reading) -> std::vector<Field> {
            return {struct_field<Vec2>(reading.origin), nested(describe_range(reading.range))};
        };
        return {vector_field(fields.readings, describe_reading, OffsetType::uint8)};
    }

    static std::vector<Field> read(const Reader& series, Items way) {
        const auto read_reading = [](const fixed_fields::Reading& reading) -> std::vector<Field> {
            return {struct_field<Vec2>(reading.origin()), nested(read_range(reading.range()))};
        };
        return {vector_field(items_of(series.readings(), way), read_reading, OffsetType::uint8)};
    }
};

/// A message whose fixed fields alone are too long for its offsets, which
/// isn't in the list, since it can't be written: it has tests of its own
struct Overflow : FixedFieldsMessage<fixed_fields::Overflow, fixed_fields::OverflowFields> {
    static constexpr std::string_view kName = "Overflow";

    static rc::Gen<Fields> values() {
        return rc::gen::construct<Fields>(values::integers<std::uint8_t>(), Block::values());
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}, struct_field<Block>(fields.block)};
    }

    static std::vector<Field> read(const Reader& overflow, Items /*way*/) {
        return {{overflow.id()}, struct_field<Block>(overflow.block())};
    }
};

}  // namespace tafla::test::fixed_fields_messages

namespace tafla::test {

using FixedFieldsMessages =
    List<fixed_fields_messages::Tiny, fixed_fields_messages::Tagged, fixed_fields_messages::Header,
         fixed_fields_messages::Pixel, fixed_fields_messages::Strip, fixed_fields_messages::Box,
         fixed_fields_messages::Track, fixed_fields_messages::Label, fixed_fields_messages::Span,
         fixed_fields_messages::Series>;

using FixedFieldsStructs = List<fixed_fields_messages::Vec2, fixed_fields_messages::Quad, fixed_fields_messages::Block>;

}  // namespace tafla::test

#endif
