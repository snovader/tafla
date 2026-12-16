// The declarations of an example schema in `schemas/`, as far as the tests of
// its generated code need them: the names of its messages and structs, which
// the tests' lists must name, each message's layout and versions, which the
// generated constants must equal, and the names of its fields, which name
// the field that a table differs in.

#ifndef TAFLA_TEST_GENERATED_SCHEMA_HPP
#define TAFLA_TEST_GENERATED_SCHEMA_HPP

#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "common/description.hpp"

namespace tafla::test {

/// A message as its schema declares it
struct SchemaMessage {
    std::string name;
    /// The header and offset type that the message's attributes give it
    Layout layout;
    /// Its `version` attribute
    std::optional<std::uint32_t> version;
    /// Its `since` attribute, the first version that its reader reads
    std::optional<std::uint32_t> since;
    /// The names of its fields, in order
    std::vector<std::string> fields;
};

struct Schema {
    std::string name;
    std::vector<SchemaMessage> messages;
    /// The names of its structs
    std::vector<std::string> structs;

    /// The message of `name`, or null if the schema declares none
    [[nodiscard]] const SchemaMessage* message(std::string_view message_name) const;

    [[nodiscard]] std::vector<std::string> message_names() const;
};

/// Reads the declarations of `schemas/<name>.tafla`. Throws
/// `std::runtime_error` if it can't read the file or one of a message's
/// attributes.
Schema read_schema(std::string_view name);

/// How `read`, a table read from a message of `schema`, differs from
/// `expected`, by the name of the first field that differs
std::string difference(const Table& read, const Table& expected, std::string_view schema, std::string_view message);

}  // namespace tafla::test

#endif
