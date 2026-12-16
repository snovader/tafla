#include "common/rejections.hpp"

#include <algorithm>
#include <deque>
#include <span>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>

#include "common/build.hpp"
#include "common/cases.hpp"

namespace tafla::test {

namespace {

/// The length of a fill, `{ "fill": value, "length": n }`
std::size_t fill_length(const nlohmann::json& fill) {
    return fill.at("length").get<std::size_t>();
}

bool is_fill(const nlohmann::json& value) {
    return value.is_object() && value.contains("fill");
}

/// An array of `count` copies of the only element of `one`
Field repeat(const Field& one, std::size_t count) {
    return std::visit(
        [count](const auto& value) -> Field {
            using T = std::decay_t<decltype(value)>;
            if constexpr (requires { typename T::allocator_type; } && !std::is_same_v<T, std::string>) {
                return {T(count, value.front())};
            } else {
                throw std::invalid_argument("Only an array of scalars repeats its element");
            }
        },
        one.value);
}

RejectionItem rejection_item_of(const nlohmann::json& item) {
    return {source_of(item), std::make_shared<RejectionTable>(rejection_table_of(item.at("table")))};
}

RejectionField rejection_field_of(const nlohmann::json& field) {
    const auto& type = field.at("type").get_ref<const std::string&>();

    if (type == "struct[]" && field.contains("bytes")) {
        return StructBytes{field.at("bytes").get<std::vector<std::uint8_t>>(), field.at("size").get<std::size_t>(),
                           alignment_of_bytes(field.at("alignment").get<std::uint64_t>())};
    }
    if (type == "table") {
        std::optional<Alignment> alignment;
        if (field.contains("alignment")) {
            alignment = alignment_of_bytes(field.at("alignment").get<std::uint64_t>());
        }
        return RejectionTableField{rejection_item_of(field), alignment};
    }
    if (type == "vector") {
        const auto& items = field.at("items");
        if (is_fill(items)) {
            return RepeatedVector{rejection_item_of(items.at("fill")), fill_length(items)};
        }

        RejectionVector vector;
        for (const auto& item : items) {
            vector.items.push_back(rejection_item_of(item));
        }
        return vector;
    }
    if (type == "string[]") {
        StringVectorField strings;
        for (const auto& string : field.at("value")) {
            strings.strings.push_back(is_fill(string)
                                          ? std::string(fill_length(string), string.at("fill").get<std::string>().at(0))
                                          : string.get<std::string>());
        }
        return Field{strings};
    }
    if (field.contains("value") && is_fill(field.at("value"))) {
        const auto& fill = field.at("value");
        const auto one = field_of({{"type", type}, {"value", nlohmann::json::array({fill.at("fill")})}});
        return repeat(one, fill_length(fill));
    }
    return field_of(field);
}

TableBuilder builder_of(const RejectionTable& table) {
    const auto layout = table.layout.unversioned();
    const auto count = table.count.value_or(table.fields.size());

    if (table.layout.versioned) {
        return {count, layout.with_version(table.version.value())};
    }
    return {count, layout};
}

/// A nested table, built once, as its builder or its bytes, which tables
/// nest by reference
struct Built {
    std::optional<TableBuilder> builder;
    std::optional<Bytes> bytes;

    [[nodiscard]] NestedTable nested() const {
        if (builder) {
            return {*builder};
        }
        return {*bytes};
    }
};

TableBuilder build_complete(const RejectionTable& table);

/// The nested table of `item`, which owns its builder or bytes
NestedTable nested_of(const RejectionItem& item) {
    auto builder = build_complete(*item.table);
    if (item.from == Source::builder) {
        return {std::move(builder)};
    }
    return {builder.to_bytes()};
}

/// Sets a field on `builder`, nesting `repeated` for a vector of copies of
/// an item. The builder borrows the field's values.
void set(const RejectionField& field, TableBuilder& builder, const Built* repeated) {
    std::visit(
        [&builder, repeated](const auto& value) {
            using T = std::decay_t<decltype(value)>;
            if constexpr (std::is_same_v<T, Field>) {
                set_field(value, builder);
            } else if constexpr (std::is_same_v<T, StructBytes>) {
                builder.set_struct_array(std::span(value.bytes), value.size, value.alignment);
            } else if constexpr (std::is_same_v<T, RejectionTableField>) {
                auto nested = nested_of(value.item);
                if (value.alignment) {
                    builder.set_table(std::move(nested), *value.alignment);
                } else {
                    builder.set_table(std::move(nested));
                }
            } else if constexpr (std::is_same_v<T, RejectionVector>) {
                std::vector<NestedTable> items;
                for (const auto& item : value.items) {
                    items.push_back(nested_of(item));
                }
                builder.set_vector(std::move(items));
            } else {
                static_assert(std::is_same_v<T, RepeatedVector>);
                std::vector<NestedTable> items;
                items.reserve(value.count);
                for (std::size_t index = 0; index < value.count; ++index) {
                    items.push_back(repeated->nested());
                }
                builder.set_vector(std::move(items));
            }
        },
        field);
}

/// Builds a table, which must have all its fields, for a parent to nest
TableBuilder build_complete(const RejectionTable& table) {
    auto builder = builder_of(table);
    for (const auto& field : table.fields) {
        if (std::holds_alternative<RepeatedVector>(field)) {
            throw std::invalid_argument("Only a root field repeats an item");
        }
        set(field, builder, nullptr);
    }
    return builder;
}

}  // namespace

std::optional<Bytes> RejectionTable::build_to(BuildStep step, bool finish) const {
    if (step.at == BuildStep::At::constructor && !finish) {
        static_cast<void>(builder_of(*this));
        return std::nullopt;
    }

    // The items that vectors repeat, built once, which outlive the builder
    // that borrows them
    std::deque<Built> repeated;
    std::vector<const Built*> repeated_of_field;
    for (const auto& field : fields) {
        const auto* vector = std::get_if<RepeatedVector>(&field);
        if (vector == nullptr) {
            repeated_of_field.push_back(nullptr);
            continue;
        }

        auto built = build_complete(*vector->item.table);
        if (vector->item.from == Source::builder) {
            repeated.push_back({std::move(built), std::nullopt});
        } else {
            repeated.push_back({std::nullopt, built.to_bytes()});
        }
        repeated_of_field.push_back(&repeated.back());
    }

    auto builder = builder_of(*this);
    const auto before = step.at == BuildStep::At::field ? std::min(step.field, fields.size()) : fields.size();
    for (std::size_t index = 0; index < before; ++index) {
        try {
            set(fields[index], builder, repeated_of_field[index]);
        } catch (const BuildError& error) {
            throw std::logic_error("Field " + std::to_string(index) + " before the step failed: " + error.what());
        }
    }

    if (step.at == BuildStep::At::field) {
        if (before < fields.size()) {
            set(fields[before], builder, repeated_of_field[before]);
        }
        if (!finish) {
            return std::nullopt;
        }

        for (auto index = before + 1; index < fields.size(); ++index) {
            set(fields[index], builder, repeated_of_field[index]);
        }
    }

    return builder.to_bytes();
}

RejectionTable rejection_table_of(const nlohmann::json& table) {
    RejectionTable result{layout_of(table.at("layout")), std::nullopt, std::nullopt, {}};
    if (table.contains("version")) {
        result.version = table.at("version").get<std::uint32_t>();
    }
    if (table.contains("count")) {
        result.count = table.at("count").get<std::size_t>();
    }
    for (const auto& field : table.at("fields")) {
        result.fields.push_back(rejection_field_of(field));
    }
    return result;
}

BuildStep build_step_of(const nlohmann::json& step) {
    const auto& at = step.at("at").get_ref<const std::string&>();
    if (at == "constructor") {
        return {BuildStep::At::constructor, 0};
    }
    if (at == "field") {
        return {BuildStep::At::field, step.at("field").get<std::size_t>()};
    }
    if (at == "finish") {
        return {BuildStep::At::finish, 0};
    }
    throw std::invalid_argument("No build step " + at);
}

}  // namespace tafla::test
