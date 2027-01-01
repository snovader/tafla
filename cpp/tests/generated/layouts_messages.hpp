// The messages of `schemas/layouts.tafla`: one in each layout that the other
// example schemas don't declare, each with an id, a name and values, and two
// that hold pages of `uint8` offsets, one with that offset type and one with
// another

#ifndef TAFLA_TEST_GENERATED_LAYOUTS_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_LAYOUTS_MESSAGES_HPP

#include <rapidcheck.h>

#include <cstdint>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <vector>

#include "common/strategy.hpp"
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

struct Uint8OffsetsVersioned : LayoutsMessage<layouts::Uint8OffsetsVersioned, layouts::Uint8OffsetsVersionedFields> {
    static constexpr std::string_view kName = "Uint8OffsetsVersioned";
};

struct Uint16OffsetsSized : LayoutsMessage<layouts::Uint16OffsetsSized, layouts::Uint16OffsetsSizedFields> {
    static constexpr std::string_view kName = "Uint16OffsetsSized";
};

struct Uint16OffsetsVersioned : LayoutsMessage<layouts::Uint16OffsetsVersioned, layouts::Uint16OffsetsVersionedFields> {
    static constexpr std::string_view kName = "Uint16OffsetsVersioned";
};

struct Uint32OffsetsSized : LayoutsMessage<layouts::Uint32OffsetsSized, layouts::Uint32OffsetsSizedFields> {
    static constexpr std::string_view kName = "Uint32OffsetsSized";
};

struct PageValues {
    std::vector<double> values;
    std::optional<std::string> label;
};

inline rc::Gen<std::vector<PageValues>> pages() {
    return values::arrays(
        rc::gen::construct<PageValues>(values::arrays(strategy::float64(), 12), values::optional(values::strings())),
        6);
}

inline std::vector<layouts::PageFields> page_fields(const std::vector<PageValues>& values) {
    std::vector<layouts::PageFields> fields;
    for (const auto& page : values) {
        fields.push_back({.values = page.values, .label = page.label});
    }
    return fields;
}

inline std::vector<Field> describe_page(const layouts::PageFields& fields) {
    return {{vector_of(fields.values)}, described(fields.label, string_field), absent()};
}

inline std::vector<Field> read_page(const layouts::Page& page) {
    return {{page.values().to_vector()},
            described(page.label(), string_field),
            described(page.children(), [](const auto& children) {
                return vector_field(children, read_page, OffsetType::uint8, Alignment::eight);
            })};
}

struct Batch : Message<layouts::Batch, layouts::BatchFields> {
    static constexpr std::string_view kSchema = "layouts";
    static constexpr std::string_view kName = "Batch";

    static auto values() {
        return pages();
    }

    template <class Use>
    static void with_fields(const std::vector<PageValues>& values, Use use) {
        const auto fields = page_fields(values);
        use(Fields{.tag = 7, .pages = fields, .tail = 9});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.tag},
                vector_field(fields.pages, describe_page, OffsetType::uint8, Alignment::eight),
                {fields.tail}};
    }

    static std::vector<Field> read(const Reader& batch, Items way) {
        return {{batch.tag()},
                vector_field(items_of(batch.pages(), way), read_page, OffsetType::uint8, Alignment::eight),
                {batch.tail()}};
    }
};

struct SmallBatch : Message<layouts::SmallBatch, layouts::SmallBatchFields> {
    static constexpr std::string_view kSchema = "layouts";
    static constexpr std::string_view kName = "SmallBatch";

    static auto values() {
        return pages();
    }

    template <class Use>
    static void with_fields(const std::vector<PageValues>& values, Use use) {
        const auto fields = page_fields(values);
        use(Fields{.first = {}, .pages = fields});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{TableField{item(describe_page(fields.first), OffsetType::uint8), Alignment::eight}},
                vector_field(fields.pages, describe_page, OffsetType::uint8)};
    }

    static std::vector<Field> read(const Reader& batch, Items way) {
        return {{TableField{item(read_page(batch.first()), OffsetType::uint8), Alignment::eight}},
                vector_field(items_of(batch.pages(), way), read_page, OffsetType::uint8)};
    }
};

}  // namespace tafla::test::layouts_messages

namespace tafla::test {

using LayoutsMessages = List<layouts_messages::Uint8OffsetsVersioned, layouts_messages::Uint16OffsetsSized,
                             layouts_messages::Uint16OffsetsVersioned, layouts_messages::Uint32OffsetsSized,
                             layouts_messages::Batch, layouts_messages::SmallBatch>;

using LayoutsStructs = List<>;

}  // namespace tafla::test

#endif
