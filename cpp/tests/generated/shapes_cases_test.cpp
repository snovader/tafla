// The code generated from `schemas/shapes.tafla` writes the tables of
// `conformance/generated`, which the generated TypeScript wrote, byte for
// byte, and reads back their values. `conformance/generated/README.md`
// describes the cases in `shapes.json`.

#include <gtest/gtest.h>

#include <bit>
#include <cmath>
#include <string>
#include <vector>

#include "common/cases.hpp"
#include "shapes_messages.hpp"

namespace tafla::test {
namespace {

namespace entry = shapes_messages;

/// The quiet NaNs that the cases' `"NaN"` stands for, which JavaScript writes
constexpr std::uint32_t kQuietNan32 = 0x7fc0'0000;

std::filesystem::path generated() {
    return conformance_directory() / "generated";
}

float float32_of(const nlohmann::json& value) {
    const double number = float_of(value);
    if (std::isnan(number)) {
        return std::bit_cast<float>(kQuietNan32);
    }

    const auto narrowed = static_cast<float>(number);
    EXPECT_EQ(std::bit_cast<std::uint64_t>(static_cast<double>(narrowed)), std::bit_cast<std::uint64_t>(number))
        << number << " isn't a float32";
    return narrowed;
}

template <class T, class Convert>
std::vector<T> elements(const nlohmann::json& values, Convert convert) {
    std::vector<T> elements;
    for (const auto& value : values) {
        elements.push_back(convert(value));
    }
    return elements;
}

/// What the generated code writes from a case's fields and reads from its
/// bytes, and the values that it should read
struct Outcome {
    std::vector<std::uint8_t> written;
    Table read;
    Table expected;
};

Outcome point(const nlohmann::json& json, std::span<const std::uint8_t> bytes) {
    const auto name = json.at("name").get<std::string>();
    const shapes::PointFields fields{
        .x = float_of(json.at("x")),
        .y = float_of(json.at("y")),
        .id = integer_of<std::int64_t>(json.at("id")),
        .name = name,
    };

    return {fields.serialize().to_vector(), read_message<entry::Point>(bytes, Items::collected),
            expected_table<entry::Point>(fields)};
}

Outcome document(const nlohmann::json& json, std::span<const std::uint8_t> bytes) {
    const auto name = json.at("name").get<std::string>();
    const auto& columns = json.at("columns");
    const auto keys =
        elements<std::uint32_t>(columns.at("keys"), [](const auto& key) { return key.template get<std::uint32_t>(); });
    const auto a = elements<float>(columns.at("a"), float32_of);
    const auto b = elements<float>(columns.at("b"), float32_of);
    const shapes::DocumentFields fields{
        .x = float_of(json.at("x")),
        .y = float_of(json.at("y")),
        .name = name,
        .columns = {.base = integer_of<std::int64_t>(columns.at("base")), .keys = keys, .a = a, .b = b},
    };

    return {fields.serialize().to_vector(), read_message<entry::Document>(bytes, Items::collected),
            expected_table<entry::Document>(fields)};
}

Outcome item_list(const nlohmann::json& json, std::span<const std::uint8_t> bytes) {
    const auto items = elements<shapes::ItemFields>(json.at("items"), [](const nlohmann::json& item) {
        const auto& pair = item.at("pair");
        return shapes::ItemFields{
            .value = float32_of(item.at("value")),
            .pair = {.first = float32_of(pair.at("first")), .second = float32_of(pair.at("second"))},
        };
    });
    const shapes::ItemListFields fields{.items = items};
    const auto expected = expected_table<entry::ItemList>(fields);

    EXPECT_EQ(read_message<entry::ItemList>(bytes, Items::by_index), expected);
    EXPECT_EQ(read_message<entry::ItemList>(bytes, Items::iterated), expected);
    return {fields.serialize().to_vector(), read_message<entry::ItemList>(bytes, Items::collected), expected};
}

Outcome sample(const nlohmann::json& json, std::span<const std::uint8_t> bytes) {
    const shapes::Sample sample{
        .key = json.at("key").get<std::uint32_t>(),
        .a = float32_of(json.at("a")),
        .b = float32_of(json.at("b")),
    };

    std::vector<std::uint8_t> written(shapes::Sample::SIZE);
    sample.to_bytes(written.data());
    return {written,
            {Layout{}, std::nullopt, scalars_of<entry::Sample>(shapes::Sample::read(bytes))},
            {Layout{}, std::nullopt, scalars_of<entry::Sample>(sample)}};
}

/// A task of enums, which the JSON holds as their integers, named or not
Outcome task(const nlohmann::json& json, std::span<const std::uint8_t> bytes) {
    const auto name = json.at("name").get<std::string>();
    const auto history = elements<std::uint16_t>(json.at("history"),
                                                 [](const auto& state) { return state.template get<std::uint16_t>(); });
    const auto& step = json.at("step");
    const shapes::TaskFields fields{
        .priority = static_cast<shapes::Priority>(json.at("priority").get<std::int8_t>()),
        .history = history,
        .step = {.state = static_cast<shapes::State>(step.at("state").get<std::uint16_t>()),
                 .priority = static_cast<shapes::Priority>(step.at("priority").get<std::int8_t>()),
                 .seconds = step.at("seconds").get<std::uint32_t>()},
        .name = name,
    };

    return {fields.serialize().to_vector(), read_message<entry::Task>(bytes, Items::collected),
            expected_table<entry::Task>(fields)};
}

std::vector<std::pair<std::string, Outcome>> cases() {
    const auto suite = read_json(generated() / "shapes.json");
    EXPECT_EQ(suite.at("schema"), "schemas/shapes.tafla");

    std::vector<std::pair<std::string, Outcome>> outcomes;
    for (const auto& test_case : suite.at("cases")) {
        const auto name = test_case.at("name").get<std::string>();
        const auto bytes = read_file(generated() / test_case.at("file").get<std::string>());
        const auto& fields = test_case.at("fields");
        const auto type = test_case.at("type").get<std::string>();

        Outcome outcome;
        if (type == "Point") {
            outcome = point(fields, bytes);
        } else if (type == "Document") {
            outcome = document(fields, bytes);
        } else if (type == "ItemList") {
            outcome = item_list(fields, bytes);
        } else if (type == "Sample") {
            outcome = sample(fields, bytes);
        } else if (type == "Task") {
            outcome = task(fields, bytes);
        } else {
            ADD_FAILURE() << name << ": shapes.tafla has no " << type;
            continue;
        }

        EXPECT_EQ(outcome.written, bytes) << name;
        outcomes.emplace_back(name, std::move(outcome));
    }
    return outcomes;
}

TEST(ShapesCases, TheGeneratedCodeWritesEveryCaseByteForByteAndReadsItsValues) {
    const auto outcomes = cases();
    EXPECT_EQ(outcomes.size(), 9U);

    for (const auto& [name, outcome] : outcomes) {
        EXPECT_EQ(outcome.read, outcome.expected) << name;
    }
}

}  // namespace
}  // namespace tafla::test
