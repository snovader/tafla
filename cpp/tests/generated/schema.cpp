#include "schema.hpp"

#include <algorithm>
#include <charconv>
#include <filesystem>
#include <fstream>
#include <regex>
#include <sstream>
#include <stdexcept>

namespace tafla::test {
namespace {

/// The schema's text without its comments, which run from `//` to the end of
/// a line
std::string declarations_of(const std::filesystem::path& path) {
    std::ifstream file(path);
    if (!file) {
        throw std::runtime_error("Can't read " + path.string());
    }

    std::string text;
    for (std::string line; std::getline(file, line);) {
        text += line.substr(0, line.find("//"));
        text += '\n';
    }
    return text;
}

std::string trimmed(const std::string& text) {
    const auto* const space = " \t\r\n";
    const auto first = text.find_first_not_of(space);
    return first == std::string::npos ? "" : text.substr(first, text.find_last_not_of(space) - first + 1);
}

/// The parts of `text` between `separator`s, trimmed, without the empty ones
std::vector<std::string> split(const std::string& text, char separator) {
    std::vector<std::string> parts;
    std::istringstream stream(text);
    for (std::string part; std::getline(stream, part, separator);) {
        if (auto part_trimmed = trimmed(part); !part_trimmed.empty()) {
            parts.push_back(std::move(part_trimmed));
        }
    }
    return parts;
}

std::uint32_t version_of(const std::string& text) {
    std::uint32_t version = 0;
    const auto* const end = text.data() + text.size();
    if (std::from_chars(text.data(), end, version).ptr != end) {
        throw std::runtime_error("'" + text + "' isn't a version");
    }
    return version;
}

OffsetType offset_type_of(const std::string& name) {
    for (const auto type : {OffsetType::uint8, OffsetType::uint16, OffsetType::uint32}) {
        if (name == "uint" + std::to_string(8 * offset_size(type))) {
            return type;
        }
    }
    throw std::runtime_error("'" + name + "' isn't an offset type");
}

/// Sets what a message's attributes, such as `sized, version: 2`, give it
void set_attributes(const std::string& attributes, SchemaMessage& message) {
    for (const auto& attribute : split(attributes, ',')) {
        const auto colon = attribute.find(':');
        const auto key = trimmed(attribute.substr(0, colon));
        const auto value = colon == std::string::npos ? "" : trimmed(attribute.substr(colon + 1));

        if (key == "sized") {
            message.layout.sized = true;
        } else if (key == "offset_type") {
            message.layout.offset_type = offset_type_of(value);
        } else if (key == "version") {
            message.layout.versioned = true;
            message.version = version_of(value);
        } else if (key == "since") {
            message.since = version_of(value);
        } else {
            throw std::runtime_error("A message has no attribute '" + key + "'");
        }
    }
}

/// The names of the fields in a declaration's body, each of which starts a
/// statement, before its colon
std::vector<std::string> field_names(const std::string& body) {
    std::vector<std::string> names;
    for (const auto& statement : split(body, ';')) {
        names.push_back(trimmed(statement.substr(0, statement.find(':'))));
    }
    return names;
}

}  // namespace

const SchemaMessage* Schema::message(std::string_view message_name) const {
    const auto found = std::ranges::find(messages, message_name, &SchemaMessage::name);
    return found == messages.end() ? nullptr : &*found;
}

std::vector<std::string> Schema::message_names() const {
    std::vector<std::string> names;
    for (const auto& message : messages) {
        names.push_back(message.name);
    }
    return names;
}

Schema read_schema(std::string_view name) {
    const auto path = std::filesystem::path(TAFLA_SCHEMAS) / (std::string(name) + ".tafla");
    const auto text = declarations_of(path);

    // A declaration's kind and name, a message's attributes in parentheses,
    // an enum's type, and its body in braces, which holds no braces
    const std::regex declaration(R"(\b(message|table|struct|enum)\s+(\w+)\s*(?:\(([^)]*)\))?[^{(]*\{([^}]*)\})");

    Schema schema{std::string(name), {}, {}};
    for (std::sregex_iterator match(text.begin(), text.end(), declaration), end; match != end; ++match) {
        const auto kind = (*match)[1].str();
        if (kind == "struct") {
            schema.structs.push_back((*match)[2].str());
        } else if (kind == "message") {
            SchemaMessage message{(*match)[2].str(), {}, std::nullopt, std::nullopt, field_names((*match)[4].str())};
            set_attributes((*match)[3].str(), message);
            schema.messages.push_back(std::move(message));
        }
    }
    return schema;
}

std::string difference(const Table& read, const Table& expected, std::string_view schema, std::string_view message) {
    std::ostringstream stream;
    stream << schema << ".tafla's " << message << ": ";

    if (!(read.layout == expected.layout) || read.version != expected.version) {
        const Table read_header{read.layout, read.version, {}};
        const Table expected_header{expected.layout, expected.version, {}};
        stream << "its header is " << read_header << " rather than " << expected_header;
        return stream.str();
    }

    if (read.fields.size() != expected.fields.size()) {
        stream << "it holds " << read.fields.size() << " fields rather than " << expected.fields.size();
        return stream.str();
    }

    const auto [differing, expected_field] = std::ranges::mismatch(read.fields, expected.fields);
    if (differing == read.fields.end()) {
        stream << "the tables differ in no field";
        return stream.str();
    }

    const auto index = static_cast<std::size_t>(differing - read.fields.begin());
    const auto declarations = read_schema(schema);
    const auto* const declared = declarations.message(message);
    stream << "field " << index;
    if (declared != nullptr && index < declared->fields.size()) {
        stream << " (" << declared->fields[index] << ")";
    }
    stream << " is\n    " << *differing << "\nrather than\n    " << *expected_field;
    return stream.str();
}

}  // namespace tafla::test
