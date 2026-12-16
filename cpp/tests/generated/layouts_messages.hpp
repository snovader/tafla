// The messages of `schemas/layouts.tafla`, one in each layout, every one of
// which has the same fields: an id, a name and values

#ifndef TAFLA_TEST_GENERATED_LAYOUTS_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_LAYOUTS_MESSAGES_HPP

#include <rapidcheck.h>

#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

#include "common/values.hpp"
#include "layouts/layouts.hpp"
#include "messages.hpp"

namespace tafla::test::layouts_messages {

/// The values of every message's fields, which its fields struct views
struct Values {
    std::uint32_t id;
    std::string name;
    std::vector<std::uint16_t> values;
};

template <class Reader, class Fields>
struct LayoutsMessage : Message<Reader, Fields> {
    static constexpr std::string_view kSchema = "layouts";

    static rc::Gen<layouts_messages::Values> values() {
        return rc::gen::construct<layouts_messages::Values>(values::integers<std::uint32_t>(), values::strings(),
                                                            values::arrays(values::integers<std::uint16_t>(), 40));
    }

    template <class Use>
    static void with_fields(const layouts_messages::Values& values, Use use) {
        use(Fields{.id = values.id, .name = values.name, .values = values.values});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id}, string_field(fields.name), {vector_of(fields.values)}};
    }

    static std::vector<Field> read(const Reader& message, Items /*way*/) {
        return {{message.id()}, string_field(message.name()), {message.values().to_vector()}};
    }
};

struct Uint8Offsets : LayoutsMessage<layouts::Uint8Offsets, layouts::Uint8OffsetsFields> {
    static constexpr std::string_view kName = "Uint8Offsets";
};

struct Uint8OffsetsSized : LayoutsMessage<layouts::Uint8OffsetsSized, layouts::Uint8OffsetsSizedFields> {
    static constexpr std::string_view kName = "Uint8OffsetsSized";
};

struct Uint8OffsetsVersioned : LayoutsMessage<layouts::Uint8OffsetsVersioned, layouts::Uint8OffsetsVersionedFields> {
    static constexpr std::string_view kName = "Uint8OffsetsVersioned";
};

struct Uint8OffsetsSizedVersioned
    : LayoutsMessage<layouts::Uint8OffsetsSizedVersioned, layouts::Uint8OffsetsSizedVersionedFields> {
    static constexpr std::string_view kName = "Uint8OffsetsSizedVersioned";
};

struct Uint16Offsets : LayoutsMessage<layouts::Uint16Offsets, layouts::Uint16OffsetsFields> {
    static constexpr std::string_view kName = "Uint16Offsets";
};

struct Uint16OffsetsSized : LayoutsMessage<layouts::Uint16OffsetsSized, layouts::Uint16OffsetsSizedFields> {
    static constexpr std::string_view kName = "Uint16OffsetsSized";
};

struct Uint16OffsetsVersioned : LayoutsMessage<layouts::Uint16OffsetsVersioned, layouts::Uint16OffsetsVersionedFields> {
    static constexpr std::string_view kName = "Uint16OffsetsVersioned";
};

struct Uint16OffsetsSizedVersioned
    : LayoutsMessage<layouts::Uint16OffsetsSizedVersioned, layouts::Uint16OffsetsSizedVersionedFields> {
    static constexpr std::string_view kName = "Uint16OffsetsSizedVersioned";
};

struct Uint32Offsets : LayoutsMessage<layouts::Uint32Offsets, layouts::Uint32OffsetsFields> {
    static constexpr std::string_view kName = "Uint32Offsets";
};

struct Uint32OffsetsSized : LayoutsMessage<layouts::Uint32OffsetsSized, layouts::Uint32OffsetsSizedFields> {
    static constexpr std::string_view kName = "Uint32OffsetsSized";
};

struct Uint32OffsetsVersioned : LayoutsMessage<layouts::Uint32OffsetsVersioned, layouts::Uint32OffsetsVersionedFields> {
    static constexpr std::string_view kName = "Uint32OffsetsVersioned";
};

struct Uint32OffsetsSizedVersioned
    : LayoutsMessage<layouts::Uint32OffsetsSizedVersioned, layouts::Uint32OffsetsSizedVersionedFields> {
    static constexpr std::string_view kName = "Uint32OffsetsSizedVersioned";
};

}  // namespace tafla::test::layouts_messages

namespace tafla::test {

using LayoutsMessages = List<layouts_messages::Uint8Offsets, layouts_messages::Uint8OffsetsSized,
                             layouts_messages::Uint8OffsetsVersioned, layouts_messages::Uint8OffsetsSizedVersioned,
                             layouts_messages::Uint16Offsets, layouts_messages::Uint16OffsetsSized,
                             layouts_messages::Uint16OffsetsVersioned, layouts_messages::Uint16OffsetsSizedVersioned,
                             layouts_messages::Uint32Offsets, layouts_messages::Uint32OffsetsSized,
                             layouts_messages::Uint32OffsetsVersioned, layouts_messages::Uint32OffsetsSizedVersioned>;

using LayoutsStructs = List<>;

}  // namespace tafla::test

#endif
