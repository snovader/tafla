// Reads and rebuilds the tables of tafla's conformance suite, which the
// TypeScript runtime writes, and its cases of presence, which lie apart from
// them: absent fields, and fields that a later revision of a table appends.
// See `conformance/README.md` at the root of the repository for the format of
// their descriptions in `cases.json`.

#include <gtest/gtest.h>

#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <vector>

#include "common/build.hpp"
#include "common/cases.hpp"
#include "common/read.hpp"
#include "common/read_bits.hpp"
#include "common/rejections.hpp"
#include "common/write.hpp"

namespace tafla::test {
namespace {

nlohmann::json suite() {
    return read_json(conformance_directory() / "cases.json");
}

nlohmann::json presence_suite() {
    return read_json(presence_directory() / "cases.json");
}

std::vector<std::uint8_t> bytes_of(const nlohmann::json& test_case,
                                   const std::filesystem::path& directory = conformance_directory()) {
    return read_file(directory / test_case.at("file").get<std::string>());
}

/// Whether a decode error has the kind and numbers that the suite describes
testing::AssertionResult has_description(const DecodeError& error, const nlohmann::json& description) {
    const auto& kind = description.at("kind").get_ref<const std::string&>();
    const auto number = [&description](const char* name) { return description.at(name).get<std::uint64_t>(); };

    bool same = false;
    if (kind == "out-of-range") {
        same = error.kind() == DecodeError::Kind::out_of_range && error.position() == number("position") &&
               error.byte_length() == number("byteLength") && error.available() == number("available");
    } else if (kind == "invalid-utf8") {
        same = error.kind() == DecodeError::Kind::invalid_utf8 && error.position() == number("position");
    } else if (kind == "item-ends-before-start") {
        same = error.kind() == DecodeError::Kind::item_ends_before_start && error.position() == number("position") &&
               error.end() == number("end");
    }

    if (same) {
        return testing::AssertionSuccess();
    }
    return testing::AssertionFailure() << error.what() << " rather than " << description.dump();
}

/// Whether a build error has the kind and numbers that the suite describes
testing::AssertionResult has_description(const BuildError& error, const nlohmann::json& description) {
    const auto& kind = description.at("kind").get_ref<const std::string&>();
    const auto number = [&description](const char* name) { return description.at(name).get<std::uint64_t>(); };
    const auto offset_type = [&description, &error] {
        return error.offset_type() == offset_type_of(description.at("offsetType").get<std::string>());
    };

    bool same = false;
    if (kind == "version-too-large") {
        same = error.kind() == BuildError::Kind::version_too_large && error.version() == number("version") &&
               offset_type();
    } else if (kind == "header-too-long") {
        same = error.kind() == BuildError::Kind::header_too_long && error.fields() == number("fields") && offset_type();
    } else if (kind == "too-many-fields") {
        same = error.kind() == BuildError::Kind::too_many_fields && error.fields() == number("fields");
    } else if (kind == "too-long") {
        same = error.kind() == BuildError::Kind::too_long && error.index() == number("index") &&
               error.length() == number("length") && offset_type();
    } else if (kind == "incomplete") {
        same = error.kind() == BuildError::Kind::incomplete && error.set() == number("set") &&
               error.fields() == number("fields");
    } else if (kind == "not-whole-structs") {
        same = error.kind() == BuildError::Kind::not_whole_structs && error.length() == number("length") &&
               error.size() == number("size");
    }

    if (same) {
        return testing::AssertionSuccess();
    }
    return testing::AssertionFailure() << error.what() << " rather than " << description.dump();
}

/// Whether two decode errors are the same, of the same kind and numbers
bool same_error(const DecodeError& left, const DecodeError& right) {
    return left.kind() == right.kind() && left.position() == right.position() &&
           left.byte_length() == right.byte_length() && left.available() == right.available() &&
           left.end() == right.end();
}

/// What a read returned: its value, or its decode error
template <class T>
struct Result {
    std::optional<T> value;
    std::optional<DecodeError> error;

    template <class Read>
    static Result of(Read read) {
        try {
            return {read(), std::nullopt};
        } catch (const DecodeError& error) {
            return {std::nullopt, error};
        }
    }

    /// The value, or the error thrown
    T get() const {
        if (error) {
            throw *error;
        }
        return *value;
    }
};

/// Whether two reads found the same bytes, or failed with the same error
template <class T>
bool same(const Result<T>& left, const Result<T>& right) {
    if (left.value.has_value() != right.value.has_value()) {
        return false;
    }
    if (left.value) {
        return left.value->data() == right.value->data() && left.value->size() == right.value->size();
    }
    return same_error(*left.error, *right.error);
}

/// The item `index` of an iteration, stepping past the items before it
/// without reading them
template <class Items>
auto nth(const Items& items, std::size_t index) {
    auto it = items.begin();
    for (std::size_t step = 0; step < index; ++step) {
        ++it;
    }
    return *it;
}

/// The bytes of item `index` of a vector, which finding it from its ends, in
/// place or not, and iterating to it must all find, or fail alike for
std::vector<std::uint8_t> vector_item(const Vector& vector, std::size_t index) {
    using ItemBytes = std::span<const std::uint8_t>;
    const auto item = Result<ItemBytes>::of([&] { return vector.get(index); });
    const auto iterated = Result<ItemBytes>::of([&] { return nth(vector.items(), index); });
    const auto in_place = Result<ItemBytes>::of([&] { return vector.get_in_place(index); });
    const auto iterated_in_place = Result<ItemBytes>::of([&] { return nth(vector.items_in_place(), index); });

    EXPECT_TRUE(same(iterated, item));
    EXPECT_TRUE(same(iterated_in_place, in_place));
    EXPECT_EQ(in_place.error.has_value(), item.error.has_value());
    if (in_place.error && item.error) {
        EXPECT_TRUE(same_error(*in_place.error, *item.error));
    }

    const auto bytes = item.get();
    return {bytes.begin(), bytes.end()};
}

/// String `index` of a vector of strings, which iterating to it must find,
/// or fail alike for
std::string string_item(const StringVector& view, std::size_t index) {
    const auto string = Result<std::string_view>::of([&] { return view.get(index); });
    const auto iterated = Result<std::string_view>::of([&] { return nth(view, index); });
    EXPECT_TRUE(same(iterated, string));

    return std::string(string.get());
}

/// Reads a value of a field's type, as reading a field of a table reads it,
/// and returns it as the suite describes it
nlohmann::json read_as_field(std::span<const std::uint8_t> bytes, const nlohmann::json& read) {
    // A field of the type, whose value a read that fails doesn't need
    const auto& type = read.at("read").get_ref<const std::string&>();
    nlohmann::json value = 0;
    if (read.contains("value")) {
        value = read.at("value");
    } else if (type.ends_with("[]")) {
        value = nlohmann::json::array();
    } else if (type == "string") {
        value = "";
    }
    const auto field = field_of({{"type", type}, {"value", value}});

    const auto layout = layout_of(read.at("layout"));
    const auto position = read.at("position").get<std::size_t>();
    EXPECT_EQ(read_field(bytes, layout, position, field), field) << read.at("name");
    return value;
}

/// Performs a read, and returns its value as the suite describes values
nlohmann::json perform_read(const nlohmann::json& read) {
    const auto bytes = read.at("bytes").get<std::vector<std::uint8_t>>();
    const TableReader reader(bytes, layout_of(read.at("layout")).unversioned());
    const auto position = read.at("position").get<std::size_t>();
    const auto& type = read.at("read").get_ref<const std::string&>();
    const auto number = [&read](const char* name) { return read.at(name).get<std::size_t>(); };

    if (type == "field-offset") {
        return reader.field_offset(position, number("index"));
    }
    if (type == "struct") {
        const auto structure = reader.get_struct(position, number("size"));
        return std::vector<std::uint8_t>(structure.begin(), structure.end());
    }
    if (type == "struct[]") {
        const auto structs = reader.get_struct_array(position, number("size"));
        return std::vector<std::uint8_t>(structs.begin(), structs.end());
    }
    if (type == "vector") {
        const auto vector = reader.get_vector(position);
        if (read.contains("index")) {
            return vector_item(vector, number("index"));
        }
        return vector.size();
    }
    if (type == "string[]" && read.contains("index")) {
        return string_item(reader.get_string_vector(position), number("index"));
    }
    return read_as_field(bytes, read);
}

/// Reads the root fields before the invalid case's `field`, which must hold
/// their described values, and then `field`, which must fail with a decode
/// error, and with its `error` when it has one
void read_invalid_cases(const nlohmann::json& json, const std::filesystem::path& directory) {
    const auto valid = valid_cases(json, directory);
    ASSERT_FALSE(json.at("invalid").empty());

    for (const auto& test_case : json.at("invalid")) {
        const auto name = test_case.at("name").get<std::string>();
        const auto field = test_case.at("field").get<std::size_t>();
        const auto& table = table_of_case(valid, test_case);
        const auto bytes = bytes_of(test_case, directory);

        for (std::size_t index = 0; index < field; ++index) {
            EXPECT_EQ(read_root_field(bytes, table.layout, index, table.fields[index]), table.fields[index])
                << name << "/" << index;
        }

        try {
            static_cast<void>(read_root_field(bytes, table.layout, field, table.fields[field]));
            ADD_FAILURE() << name << "/" << field << " read without a decode error";
        } catch (const DecodeError& error) {
            if (test_case.contains("error")) {
                EXPECT_TRUE(has_description(error, test_case.at("error"))) << name << "/" << field;
            }
        }
    }
}

TEST(Conformance, ReadsEveryValidTable) {
    const auto cases = valid_cases(suite());
    ASSERT_FALSE(cases.empty());

    for (const auto& test_case : cases) {
        EXPECT_EQ(read_table(test_case.bytes, test_case.table), test_case.table) << test_case.name;
    }
}

TEST(Conformance, RebuildsEveryValidTableByteForByte) {
    for (const auto& test_case : valid_cases(suite())) {
        EXPECT_EQ(to_bytes(test_case.table).to_vector(), test_case.bytes) << test_case.name;
    }
}

/// The sizer and writer write a table whose nested tables they can write in
/// place byte for byte as `TableBuilder` does
TEST(Conformance, WritesEveryValidTableWithNestedTablesInPlaceAsTheBuilderDoes) {
    for (const auto& test_case : valid_cases(suite())) {
        const auto table = nested_in_place(test_case.table);
        EXPECT_EQ(write(table), to_bytes(table)) << test_case.name;
    }
}

/// Reads every equivalent table, whose bytes differ from its valid case's, as
/// the valid case's description, header included
TEST(Conformance, ReadsEquivalentTablesAsTheirValidCase) {
    const auto json = suite();
    const auto valid = valid_cases(json);
    ASSERT_FALSE(json.at("equivalent").empty());

    for (const auto& test_case : json.at("equivalent")) {
        const auto& table = table_of_case(valid, test_case);
        EXPECT_EQ(read_table(bytes_of(test_case), table), table) << test_case.at("name");
    }
}

TEST(Conformance, ReadsInvalidTablesUpToTheFieldThatFails) {
    read_invalid_cases(suite(), conformance_directory());
}

/// Performs each read of bytes that aren't a table's, which must return its
/// value or fail with its error
TEST(Conformance, ReadsReturnTheirValuesOrErrors) {
    const auto json = suite();
    ASSERT_FALSE(json.at("reads").empty());

    for (const auto& read : json.at("reads")) {
        const auto name = read.at("name").get<std::string>();
        try {
            const auto value = perform_read(read);
            if (read.contains("error")) {
                ADD_FAILURE() << name << ": read " << value.dump() << " rather than " << read.at("error").dump();
            } else {
                EXPECT_EQ(value, read.at("value")) << name;
            }
        } catch (const DecodeError& error) {
            if (read.contains("error")) {
                EXPECT_TRUE(has_description(error, read.at("error"))) << name;
            } else {
                ADD_FAILURE() << name << ": " << error.what();
            }
        }
    }
}

/// Builds each rejection up to its step, which must fail with its error, and
/// its neighbour, which must succeed at that step, and when it has a length,
/// finish as that many bytes
TEST(Conformance, BuildersRejectEachRejectionAndBuildItsNeighbour) {
    const auto json = suite();
    ASSERT_FALSE(json.at("rejections").empty());

    for (const auto& rejection : json.at("rejections")) {
        const auto name = rejection.at("name").get<std::string>();
        const auto step = build_step_of(rejection.at("fails"));

        try {
            static_cast<void>(rejection_table_of(rejection.at("table")).build_to(step, false));
            ADD_FAILURE() << name << ": built without a build error";
        } catch (const BuildError& error) {
            EXPECT_TRUE(has_description(error, rejection.at("error"))) << name;
        }

        if (!rejection.contains("neighbour")) {
            continue;
        }
        const auto& neighbour = rejection.at("neighbour");
        const bool finish = neighbour.contains("length");
        try {
            const auto bytes = rejection_table_of(neighbour.at("table")).build_to(step, finish);
            if (finish) {
                EXPECT_EQ(bytes->size(), neighbour.at("length").get<std::uint64_t>()) << name;
            }
        } catch (const BuildError& error) {
            ADD_FAILURE() << name << ": the neighbour failed with " << error.what();
        }
    }
}

/// Reads every valid table of presence as its description sets it out: an
/// absent field's offset must be 0, and a table that a reader of a later
/// revision reads must lack each of its `missing` fields
TEST(ConformancePresence, ReadsEveryValidTable) {
    const auto cases = valid_cases(presence_suite(), presence_directory());
    ASSERT_FALSE(cases.empty());

    for (const auto& test_case : cases) {
        EXPECT_EQ(read_table(test_case.bytes, test_case.table), test_case.table) << test_case.name;
    }
}

/// Rebuilds every valid table of presence byte for byte, with
/// `TableBuilder`, with tables recorded in place, and with `TableSizer` and
/// `TableWriter`
TEST(ConformancePresence, RebuildsEveryValidTableByteForByte) {
    for (const auto& test_case : valid_cases(presence_suite(), presence_directory())) {
        const auto table = nested_in_place(test_case.table);
        EXPECT_EQ(to_bytes(test_case.table).to_vector(), test_case.bytes) << test_case.name;
        EXPECT_EQ(to_bytes_in_place(table).to_vector(), test_case.bytes) << test_case.name;
        EXPECT_EQ(write(table).to_vector(), test_case.bytes) << test_case.name;
    }
}

TEST(ConformancePresence, ReadsInvalidTablesUpToTheFieldThatFails) {
    read_invalid_cases(presence_suite(), presence_directory());
}

/// Writes every conversion's value, as a float, with each writer's float16
/// setters, as a field, as an array's only element and as a struct's scalar,
/// and compares the bytes with the conversion's
TEST(Conformance, WritesEveryConversionAsItsBytes) {
    const auto json = suite();
    ASSERT_FALSE(json.at("conversions").empty());

    for (const auto& conversion : json.at("conversions")) {
        const auto name = conversion.at("name").get<std::string>();
        ASSERT_EQ(conversion.at("type").get<std::string>(), "float16") << name;

        const auto value = static_cast<float>(float_of(conversion.at("value")));
        const auto bytes = conversion.at("bytes").get<std::vector<std::uint8_t>>();
        const std::vector<std::uint8_t> field = {4, 0, 0, 0, bytes[0], bytes[1]};
        const std::vector<std::uint8_t> array = {4, 0, 0, 0, 1, 0, 0, 0, bytes[0], bytes[1]};
        const std::vector<float> floats = {value};
        const std::vector<Float16> float16s = {Float16(value)};

        TableBuilder builder(1, TableLayout());
        builder.set_float16(value);
        EXPECT_EQ(builder.to_bytes().to_vector(), field) << name;

        TableBuilder floats_builder(1, TableLayout());
        floats_builder.set_float16_array(std::span(floats));
        EXPECT_EQ(floats_builder.to_bytes().to_vector(), array) << name;

        TableBuilder float16s_builder(1, TableLayout());
        float16s_builder.set_float16_array(std::span(float16s));
        EXPECT_EQ(float16s_builder.to_bytes().to_vector(), array) << name;

        TableSizer sizer(1, TableLayout());
        sizer.add_float16();
        auto writer = sizer.writer();
        writer.set_float16(0, value);
        EXPECT_EQ(writer.finish().to_vector(), field) << name;

        TableSizer array_sizer(1, TableLayout());
        array_sizer.add_float16_array(1);
        auto floats_writer = array_sizer.writer();
        floats_writer.set_float16_array(0, std::span(floats));
        EXPECT_EQ(floats_writer.finish().to_vector(), array) << name;

        std::vector<std::uint8_t> scalar(2);
        store_le(scalar.data(), Float16(value));
        EXPECT_EQ(scalar, bytes) << name;
    }
}

/// Reads every conversion's bytes back as the float16 that they hold, the
/// value rounded, with the sign of the value
TEST(Conformance, ReadsEveryConversionsBytesAsTheValueRounded) {
    const auto json = suite();
    for (const auto& conversion : json.at("conversions")) {
        const auto name = conversion.at("name").get<std::string>();
        const auto bytes = conversion.at("bytes").get<std::vector<std::uint8_t>>();
        const std::vector<std::uint8_t> field = {4, 0, 0, 0, bytes[0], bytes[1]};

        const TableReader reader(field, TableLayout());
        const float read = reader.get_float16(reader.root_offset(0));

        const auto bits = static_cast<std::uint16_t>(bytes[0] | bytes[1] << 8);
        EXPECT_EQ(std::bit_cast<std::uint32_t>(read), widened_float16(bits)) << name;
        EXPECT_EQ(std::signbit(read), std::signbit(float_of(conversion.at("value")))) << name;
    }
}

}  // namespace
}  // namespace tafla::test
