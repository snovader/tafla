// Parses the conformance suite's rejections, tables that a builder can't
// write, and builds them, and their neighbours, up to the step that must
// fail. See `conformance/README.md` at the root of the repository.

#ifndef TAFLA_TEST_REJECTIONS_HPP
#define TAFLA_TEST_REJECTIONS_HPP

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <variant>
#include <vector>

#include <nlohmann/json.hpp>

#include "common/description.hpp"

namespace tafla::test {

/// Where a rejection fails: creating the builder, setting field `field`, or
/// writing the table
struct BuildStep {
    enum class At : std::uint8_t { constructor, field, finish };

    At at = At::finish;
    std::size_t field = 0;
};

struct RejectionTable;

/// A nested table of a rejection, from its builder or its bytes
struct RejectionItem {
    Source from = Source::builder;
    std::shared_ptr<RejectionTable> table;
};

/// An array of structs given as their bytes, whose size and alignment may be
/// what no struct has
struct StructBytes {
    std::vector<std::uint8_t> bytes;
    std::size_t size = 0;
    Alignment alignment = Alignment::one;
};

struct RejectionTableField {
    RejectionItem item;
    std::optional<Alignment> alignment;
};

struct RejectionVector {
    std::vector<RejectionItem> items;
};

/// A vector of `count` copies of one item, whose builder is built once and
/// nested by reference
struct RepeatedVector {
    RejectionItem item;
    std::size_t count = 0;
};

using RejectionField = std::variant<Field, StructBytes, RejectionTableField, RejectionVector, RepeatedVector>;

/// A table of a rejection: a builder of `count` fields, or as many as
/// `fields`, of `layout` and `version`, and the fields to set on it
struct RejectionTable {
    Layout layout;
    std::optional<std::uint32_t> version;
    std::optional<std::size_t> count;
    std::vector<RejectionField> fields;

    /// Builds the table up to `step`, which may throw `BuildError`, as every
    /// step before it must not, and returns the bytes when the step is the
    /// last. A table of fewer fields than a field step's index sets them
    /// all. With `finish`, a step that succeeds is followed by the rest, and
    /// the bytes are returned.
    [[nodiscard]] std::optional<Bytes> build_to(BuildStep step, bool finish) const;
};

/// The rejection table that JSON describes, with its fills repeated
RejectionTable rejection_table_of(const nlohmann::json& table);

BuildStep build_step_of(const nlohmann::json& step);

}  // namespace tafla::test

#endif
