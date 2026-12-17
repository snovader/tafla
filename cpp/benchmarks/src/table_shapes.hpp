// The vectors of tables that later changes to `TableBuilder` must hold, which
// the suite of nested builders writes after its own: vectors of many small
// tables and of large tables, and a vector too long for its table. Each is
// nested in a root, and written as the suite writes its shapes: from a
// builder of each table, nested moved or by `const` reference, and in place,
// with the values of TypeScript's and Python's suites. README.md describes
// them.

#ifndef TAFLA_BENCHMARKS_TABLE_SHAPES_HPP
#define TAFLA_BENCHMARKS_TABLE_SHAPES_HPP

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include <tafla/tafla.hpp>

#include "harness.hpp"
#include "nested_builders.hpp"
#include "workloads.hpp"

namespace tafla::benchmarks {

// The shapes, in a namespace of their own, where `ShapeBenchmark` finds the
// overloads of `read_back()` below by argument-dependent lookup
namespace tables {

/// The byte of each uint8 array of the rejected vector's items
inline constexpr std::uint8_t kArrayByte = 9;

/// The layout of the vector that's rejected, whose uint16 offsets limit a
/// table to 65,535 bytes
inline constexpr auto kUint16Layout = TableLayout().with_offset_type(OffsetType::uint16);

/// Whether the floats read, `array`, have the bits of `expected`, as the
/// suites compare floats, which tells -0 from 0 and compares NaNs
template <class Array, class T>
bool same_float_bits(const Array& array, const std::vector<T>& expected) {
    return std::ranges::equal(array, expected, [](T left, T right) { return same_bits(left, right); });
}

/// `count` elements, each its index + `offset`, converted to `T`
template <class T>
std::vector<T> indexed_elements(std::size_t count, double offset) {
    std::vector<T> elements(count);
    for (std::size_t index = 0; index < count; ++index) {
        elements[index] = static_cast<T>(static_cast<double>(index) + offset);
    }
    return elements;
}

/// A root of a vector of `count` tables of 32 bytes, each of a uint32, its
/// index, and a string of 16 `r`s
struct SmallTables {
    std::string name;
    std::size_t count;
    std::string value = std::string(16, 'r');
};

/// A root of a vector of `count` tables of 512 bytes, each of a uint32, its
/// index, and a float32 array of 124 elements, each its index + 0.25
struct LargeTables {
    std::string name;
    std::size_t count;
    std::vector<float> elements = indexed_elements<float>(124, 0.25);
};

/// A root of uint16 offsets, of a vector of `count` tables of uint16 offsets
/// of 1,000 bytes, each of a uint8 array of 996 bytes of 9, which the builder
/// rejects: the items make the table far longer than uint16 offsets reach
struct RejectedVector {
    std::string name;
    std::size_t count;
    std::vector<std::uint8_t> bytes = std::vector<std::uint8_t>(996, kArrayByte);
};

}  // namespace tables

/// Every table shape, in the order that results list them
struct TableShapes {
    std::vector<tables::SmallTables> small_tables;
    std::vector<tables::LargeTables> large_tables;
    std::vector<tables::RejectedVector> rejected_vectors;
};

inline TableShapes table_shapes() {
    return {
        .small_tables = {{"vector of 5,000 tables of 32 B", 5'000}},
        .large_tables = {{"vector of 1,000 tables of 512 B", 1'000}},
        .rejected_vectors = {{"rejected vector of 2,000 tables of 1,000 B", 2'000}},
    };
}

namespace tables {

using nested::expect;
using nested::Nesting;

// Vectors of tables

/// The fields of each item of the vectors of small and large tables
inline constexpr std::size_t kItemFields = 2;

template <class Table>
void set_item(Table& item, const SmallTables& input, std::size_t index) {
    item.set_uint32(static_cast<std::uint32_t>(index));
    item.set_string(std::string_view(input.value));
}

template <class Table>
void set_item(Table& item, const LargeTables& input, std::size_t index) {
    item.set_uint32(static_cast<std::uint32_t>(index));
    item.set_float32_array(std::span<const float>(input.elements));
}

/// A root of a vector of the shape's items, from a builder of each, moved
/// into the vector or nested by `const` reference
template <Nesting How, class Input>
Bytes items_of_builders(const Input& input) {
    return nested::vector_of_builders<How>(
        input.count, kItemFields, [&](TableBuilder& item, std::size_t index) { set_item(item, input, index); });
}

/// A root of a vector of the shape's items, in place
template <class Input>
Bytes items_in_place(const Input& input) {
    TableBuilder root(1, TableLayout());
    root.set_vector(input.count, kItemFields,
                    [&](std::size_t index, TableBuilder::Item& item) { set_item(item, input, index); });
    return root.to_bytes();
}

// The vector that's rejected

/// The length that `input` makes its root: the offset of the root's one
/// field, the vector's count and the end of each item, and the items, each of
/// an offset, its array's count and the array
inline std::uint64_t rejected_length(const RejectedVector& input) {
    constexpr std::uint64_t offset = 2;
    const std::uint64_t item = offset + 2 + input.bytes.size();

    return offset + 2 + ((2 + item) * input.count);
}

/// The empty bytes of a table that `write` must fail to write, once it has
/// thrown the builder's error for a table too long for uint16 offsets, for
/// the root's one field and the length that `input` makes the root. Throws
/// what else it throws, such as an item's own error, and if it writes the
/// table.
template <class Write>
Bytes rejected(const RejectedVector& input, Write write) {
    try {
        static_cast<void>(write());
    } catch (const BuildError& error) {
        if (error.kind() == BuildError::Kind::too_long && error.offset_type() == OffsetType::uint16 &&
            error.index() == 0 && error.length() == rejected_length(input)) {
            return {};
        }
        throw;
    }
    throw std::logic_error("The builder wrote a vector too long for uint16 offsets");
}

template <Nesting How>
Bytes rejected_vector_of_builders(const RejectedVector& input) {
    const std::span<const std::uint8_t> bytes(input.bytes);
    const auto set_item = [bytes](TableBuilder& item, std::size_t) { item.set_uint8_array(bytes); };

    return rejected(input, [&] { return nested::vector_of_builders<How>(input.count, 1, set_item, kUint16Layout); });
}

inline Bytes rejected_vector_in_place(const RejectedVector& input) {
    const std::span<const std::uint8_t> bytes(input.bytes);
    const auto set_item = [bytes](std::size_t, TableBuilder::Item& item) { item.set_uint8_array(bytes); };

    TableBuilder root(1, kUint16Layout);
    return rejected(input, [&] {
        root.set_vector(input.count, 1, set_item);
        return root.to_bytes();
    });
}

// Reading the shapes back

inline void read_back(const SmallTables& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto items = reader.get_vector(reader.root_offset(0));
    expect(items.size() == input.count, input.name, "every item");

    for (std::size_t index = 0; index < items.size(); ++index) {
        const TableReader item(items.get(index), TableLayout());
        expect(item.get_uint32(item.root_offset(0)) == index && item.get_string(item.root_offset(1)) == input.value,
               input.name, "an item");
    }
}

inline void read_back(const LargeTables& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto items = reader.get_vector(reader.root_offset(0));
    expect(items.size() == input.count, input.name, "every item");

    for (std::size_t index = 0; index < items.size(); ++index) {
        const TableReader item(items.get(index), TableLayout());
        expect(item.get_uint32(item.root_offset(0)) == index &&
                   same_float_bits(item.get_float32_array(item.root_offset(1)), input.elements),
               input.name, "an item");
    }
}

/// The ways of the vector that's rejected checked the builder's error, and
/// wrote no bytes
inline void read_back(const RejectedVector& input, std::span<const std::uint8_t> bytes) {
    expect(bytes.empty(), input.name, "as rejected");
}

}  // namespace tables

/// The benchmarks of every table shape, in the order that results list them.
/// Each has the names of the suite of nested builders' variants. The shapes
/// must outlive them.
inline std::vector<Benchmark> table_shape_benchmarks(const TableShapes& shapes) {
    using namespace tables;
    using nested::ShapeBenchmark;

    std::vector<Benchmark> all;

    const auto add_items = [&all]<class Input>(const Input& input) {
        all.push_back(ShapeBenchmark(input)
                          .template add<items_of_builders<Nesting::moved, Input>>(kFromBuilders)
                          .template add<items_of_builders<Nesting::by_reference, Input>>(kByReference)
                          .template add<items_in_place<Input>>(kInPlace)
                          .benchmark());
    };

    std::ranges::for_each(shapes.small_tables, add_items);
    std::ranges::for_each(shapes.large_tables, add_items);
    for (const auto& vector : shapes.rejected_vectors) {
        all.push_back(ShapeBenchmark(vector)
                          .add<rejected_vector_of_builders<Nesting::moved>>(kFromBuilders)
                          .add<rejected_vector_of_builders<Nesting::by_reference>>(kByReference)
                          .add<rejected_vector_in_place>(kInPlace)
                          .benchmark());
    }
    return all;
}

}  // namespace tafla::benchmarks

#endif
