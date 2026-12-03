// The shapes of tables that later changes to `TableBuilder` must hold, which
// the suite of nested builders writes after its own: tables of arrays and
// strings at the sizes where a builder could switch between copying and
// keeping a value, many short strings and scalars, vectors of many small
// tables, and a vector too long for its table. Each is nested in a root, and
// written as the suite writes its shapes: from a builder of its own, nested
// moved or by `const` reference, and in place. Every language's suite writes
// the same shapes with the same values. README.md describes them.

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

/// The byte of each uint8 array of the tables of arrays
inline constexpr std::uint8_t kArrayByte = 9;

/// The elements of each array of the tables of arrays of 1,000 elements
inline constexpr std::size_t kArrayElements = 1'000;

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

/// A table of `count` uint8 arrays, each the same bytes of 9
struct Uint8Arrays {
    std::string name;
    std::size_t count;
    std::vector<std::uint8_t> bytes;
};

/// A table of `count` int16 arrays of 1,000 elements, each its index - 500
struct Int16Arrays {
    std::string name;
    std::size_t count;
    std::vector<std::int16_t> elements = indexed_elements<std::int16_t>(kArrayElements, -500);
};

/// A table of a uint8, 1, and `count` float64 arrays of 1,000 elements, each
/// its index + 0.5. The uint8 makes the first array padded.
struct Float64Arrays {
    std::string name;
    std::size_t count;
    std::vector<double> elements = indexed_elements<double>(kArrayElements, 0.5);
};

/// A table of `count` strings, each `value`
struct Strings {
    std::string name;
    std::size_t count;
    std::string value;
};

/// A root of a uint8 array of one byte, 1, and a document: a uint32, its
/// count of rows, an int32 column, each row's index, and a float64 column,
/// each row's index + 0.5. The float64 column makes the document need 8-byte
/// alignment, which the array before it doesn't leave, so it's padded.
struct PaddedDocument {
    std::string name;
    std::size_t rows;
    std::vector<std::uint8_t> prefix = {1};
    std::vector<std::int32_t> ints = indexed_elements<std::int32_t>(rows, 0);
    std::vector<double> floats = indexed_elements<double>(rows, 0.5);
};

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

/// A table of `count` uint32s, each its index
struct Uint32s {
    std::string name;
    std::size_t count;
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
    std::vector<tables::Uint8Arrays> uint8_arrays;
    std::vector<tables::Int16Arrays> int16_arrays;
    std::vector<tables::Float64Arrays> float64_arrays;
    std::vector<tables::Strings> strings;
    std::vector<tables::PaddedDocument> documents;
    std::vector<tables::Strings> short_strings;
    std::vector<tables::SmallTables> small_tables;
    std::vector<tables::LargeTables> large_tables;
    std::vector<tables::Uint32s> uint32s;
    std::vector<tables::RejectedVector> rejected_vectors;
};

inline TableShapes table_shapes() {
    using tables::kArrayByte;
    const std::string short_string(8, 'h');

    return {
        .uint8_arrays = {{"table of 1,000 uint8 arrays of 63 B", 1'000, std::vector<std::uint8_t>(63, kArrayByte)},
                         {"table of 1,000 uint8 arrays of 255 B", 1'000, std::vector<std::uint8_t>(255, kArrayByte)}},
        .int16_arrays = {{"table of 100 int16 arrays of 1,000", 100}},
        .float64_arrays = {{"table of 100 float64 arrays of 1,000", 100}},
        .strings = {{"table of 2,000 strings of 63 B", 2'000, std::string(63, 's')},
                    {"table of 2,000 strings of 64 B", 2'000, std::string(64, 's')},
                    {"table of 2,000 strings of 255 B", 2'000, std::string(255, 's')},
                    {"table of 2,000 strings of 256 B", 2'000, std::string(256, 's')}},
        .documents = {{"padded document of 1,000 rows", 1'000}},
        .short_strings = {{"table of 16 strings of 8 B", 16, short_string},
                          {"table of 100 strings of 8 B", 100, short_string},
                          {"table of 20,000 strings of 8 B", 20'000, short_string}},
        .small_tables = {{"vector of 5,000 tables of 32 B", 5'000}},
        .large_tables = {{"vector of 1,000 tables of 512 B", 1'000}},
        .uint32s = {{"table of 20,000 uint32s", 20'000}},
        .rejected_vectors = {{"rejected vector of 2,000 tables of 1,000 B", 2'000}},
    };
}

namespace tables {

using nested::expect;
using nested::Nesting;

// The fields of each table nested in a root, and the function that sets them

inline std::size_t fields_of(const Uint8Arrays& input) {
    return input.count;
}

template <class Table>
void set_fields(Table& table, const Uint8Arrays& input) {
    for (std::size_t index = 0; index < input.count; ++index) {
        table.set_uint8_array(std::span<const std::uint8_t>(input.bytes));
    }
}

inline std::size_t fields_of(const Int16Arrays& input) {
    return input.count;
}

template <class Table>
void set_fields(Table& table, const Int16Arrays& input) {
    for (std::size_t index = 0; index < input.count; ++index) {
        table.set_int16_array(std::span<const std::int16_t>(input.elements));
    }
}

inline std::size_t fields_of(const Float64Arrays& input) {
    return 1 + input.count;
}

template <class Table>
void set_fields(Table& table, const Float64Arrays& input) {
    table.set_uint8(1);
    for (std::size_t index = 0; index < input.count; ++index) {
        table.set_float64_array(std::span<const double>(input.elements));
    }
}

inline std::size_t fields_of(const Strings& input) {
    return input.count;
}

template <class Table>
void set_fields(Table& table, const Strings& input) {
    const std::string_view value = input.value;
    for (std::size_t index = 0; index < input.count; ++index) {
        table.set_string(value);
    }
}

inline std::size_t fields_of(const Uint32s& input) {
    return input.count;
}

template <class Table>
void set_fields(Table& table, const Uint32s& input) {
    for (std::size_t index = 0; index < input.count; ++index) {
        table.set_uint32(static_cast<std::uint32_t>(index));
    }
}

/// A root of one field, the shape's table, from a builder of its own, moved
/// into the root or nested by `const` reference
template <Nesting How, class Input>
Bytes table_of_builder(const Input& input) {
    TableBuilder table(fields_of(input), TableLayout());
    set_fields(table, input);

    TableBuilder root(1, TableLayout());
    nested::nest(root, table, How);
    return root.to_bytes();
}

/// A root of one field, the shape's table, in place
template <class Input>
Bytes table_in_place(const Input& input) {
    TableBuilder root(1, TableLayout());
    root.set_table(fields_of(input), [&](TableBuilder::Item& table) { set_fields(table, input); });
    return root.to_bytes();
}

// The padded document

/// The fields of the padded document
inline constexpr std::size_t kDocumentFields = 3;

template <class Table>
void set_document(Table& document, const PaddedDocument& input) {
    document.set_uint32(static_cast<std::uint32_t>(input.rows));
    document.set_int32_array(std::span<const std::int32_t>(input.ints));
    document.set_float64_array(std::span<const double>(input.floats));
}

template <Nesting How>
Bytes document_of_builder(const PaddedDocument& input) {
    TableBuilder document(kDocumentFields, TableLayout());
    set_document(document, input);

    TableBuilder root(2, TableLayout());
    root.set_uint8_array(std::span<const std::uint8_t>(input.prefix));
    nested::nest(root, document, How);
    return root.to_bytes();
}

inline Bytes document_in_place(const PaddedDocument& input) {
    TableBuilder root(2, TableLayout());
    root.set_uint8_array(std::span<const std::uint8_t>(input.prefix));
    root.set_table(kDocumentFields, [&](TableBuilder::Item& document) { set_document(document, input); });
    return root.to_bytes();
}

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

inline void read_back(const Uint8Arrays& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto table = reader.root_offset(0);
    for (std::size_t index = 0; index < input.count; ++index) {
        const auto array = reader.get_uint8_array(reader.field_offset(table, index));
        expect(std::ranges::equal(array, input.bytes), input.name, "an array");
    }
}

inline void read_back(const Int16Arrays& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto table = reader.root_offset(0);
    for (std::size_t index = 0; index < input.count; ++index) {
        const auto array = reader.get_int16_array(reader.field_offset(table, index));
        expect(std::ranges::equal(array, input.elements), input.name, "an array");
    }
}

/// Reads the uint8 and every array, and checks that each array starts at a
/// multiple of 8 from the root's start, which the nested table's padding and
/// its own make it
inline void read_back(const Float64Arrays& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto table = reader.root_offset(0);
    expect(reader.get_uint8(reader.field_offset(table, 0)) == 1, input.name, "the uint8");

    for (std::size_t index = 1; index <= input.count; ++index) {
        const auto field = reader.field_offset(table, index);
        expect((field + sizeof(std::uint32_t)) % sizeof(double) == 0, input.name, "an array aligned");
        expect(same_float_bits(reader.get_float64_array(field), input.elements), input.name, "an array");
    }
}

inline void read_back(const Strings& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto table = reader.root_offset(0);
    for (std::size_t index = 0; index < input.count; ++index) {
        expect(reader.get_string(reader.field_offset(table, index)) == input.value, input.name, "a string");
    }
}

/// Reads the prefix and the document's values, and checks that the document
/// and its float64 column start at a multiple of 8 from the root's start
inline void read_back(const PaddedDocument& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    expect(std::ranges::equal(reader.get_uint8_array(reader.root_offset(0)), input.prefix), input.name, "the prefix");

    const auto document = reader.root_offset(1);
    expect(document % sizeof(double) == 0, input.name, "the document aligned");
    expect(reader.get_uint32(reader.field_offset(document, 0)) == input.rows, input.name, "the rows");
    expect(std::ranges::equal(reader.get_int32_array(reader.field_offset(document, 1)), input.ints), input.name,
           "the int32 column");

    const auto column = reader.field_offset(document, 2);
    expect((column + sizeof(std::uint32_t)) % sizeof(double) == 0, input.name, "the float64 column aligned");
    expect(same_float_bits(reader.get_float64_array(column), input.floats), input.name, "the float64 column");
}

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

inline void read_back(const Uint32s& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto table = reader.root_offset(0);
    for (std::size_t index = 0; index < input.count; ++index) {
        expect(reader.get_uint32(reader.field_offset(table, index)) == index, input.name, "a uint32");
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

    // A table nested in a root, a document in a root, and a vector of tables
    const auto add_table = [&all]<class Input>(const Input& input) {
        all.push_back(ShapeBenchmark(input)
                          .template add<table_of_builder<Nesting::moved, Input>>(kFromBuilders)
                          .template add<table_of_builder<Nesting::by_reference, Input>>(kByReference)
                          .template add<table_in_place<Input>>(kInPlace)
                          .benchmark());
    };
    const auto add_items = [&all]<class Input>(const Input& input) {
        all.push_back(ShapeBenchmark(input)
                          .template add<items_of_builders<Nesting::moved, Input>>(kFromBuilders)
                          .template add<items_of_builders<Nesting::by_reference, Input>>(kByReference)
                          .template add<items_in_place<Input>>(kInPlace)
                          .benchmark());
    };

    std::ranges::for_each(shapes.uint8_arrays, add_table);
    std::ranges::for_each(shapes.int16_arrays, add_table);
    std::ranges::for_each(shapes.float64_arrays, add_table);
    std::ranges::for_each(shapes.strings, add_table);
    for (const auto& document : shapes.documents) {
        all.push_back(ShapeBenchmark(document)
                          .add<document_of_builder<Nesting::moved>>(kFromBuilders)
                          .add<document_of_builder<Nesting::by_reference>>(kByReference)
                          .add<document_in_place>(kInPlace)
                          .benchmark());
    }
    std::ranges::for_each(shapes.short_strings, add_table);
    std::ranges::for_each(shapes.small_tables, add_items);
    std::ranges::for_each(shapes.large_tables, add_items);
    std::ranges::for_each(shapes.uint32s, add_table);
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
