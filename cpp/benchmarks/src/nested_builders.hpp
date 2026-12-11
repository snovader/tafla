// The suite of nested builders: chains of tables, trees, vectors of many small
// tables, and tables nested in one another, each padded, written by
// `TableBuilder` from a builder of each table, nested in its parent moved or
// by `const` reference, and in place. Every language's suite writes the same
// shapes with the same values. Before anything is timed, each shape's
// variants must write the same bytes, which read back as the shape.
// README.md describes the suite.

#ifndef TAFLA_BENCHMARKS_NESTED_BUILDERS_HPP
#define TAFLA_BENCHMARKS_NESTED_BUILDERS_HPP

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include <tafla/tafla.hpp>

#include "harness.hpp"

namespace tafla::benchmarks {

/// A chain of tables: an innermost table of the string, nested in `length`
/// tables of the string and the table before it, the last of which is the
/// root
struct Chain {
    std::string name;
    std::size_t length;
    std::string value = std::string(100, 'c');
};

/// A tree of tables `depth` levels above its leaves. A node holds its level,
/// as a uint32, and a vector of `fanout` nodes of the level below; a leaf
/// holds a uint32 of 1, a float64 of 2 and a string.
struct Tree {
    std::string name;
    std::size_t depth;
    std::size_t fanout;
    std::string value = std::string(20, 'd');
};

/// A root of a vector of `count` tables of one uint32 each, the item's index
struct Uint32Items {
    std::string name;
    std::size_t count;
};

/// A root of a vector of `count` tables of a uint32 of 1 and a string each
struct StringItems {
    std::string name;
    std::size_t count;
    std::string value = std::string(300, 'e');
};

/// The number of byte arrays of the innermost table of a padded nesting
inline constexpr std::size_t kPaddedArrays = 500;

/// A root of a table of level `depth`, nested in it. A table of level k holds
/// a uint8 of 1 and the table of level k - 1, and that of level 0 the
/// innermost table: an array of four float64 and 500 arrays of 200 bytes.
/// The float64 array makes every table around it start at a multiple of 8,
/// so each is padded.
struct PaddedNesting {
    std::string name;
    std::size_t depth;
    std::vector<double> column = std::vector<double>(4, 1.5);
    std::vector<std::uint8_t> small = std::vector<std::uint8_t>(200, 7);
};

/// Every shape. The long one, which every language's suite leaves out of a
/// default run, is made only when it's asked for.
struct NestedBuilderShapes {
    std::vector<Chain> chains;
    std::vector<Tree> trees;
    std::vector<Uint32Items> uint32_items;
    std::vector<StringItems> string_items;
    std::vector<PaddedNesting> nestings;
};

inline NestedBuilderShapes nested_builder_shapes(bool long_rows) {
    NestedBuilderShapes shapes{
        .chains = {{"chain of 10 tables", 10}, {"chain of 200 tables", 200}, {"chain of 400 tables", 400}},
        .trees = {{"deep tree (depth 12, fanout 2)", 12, 2}, {"wide tree (depth 4, fanout 10)", 4, 10}},
        .uint32_items = {},
        .string_items = {{"vector of 5,000 tables of a string", 5'000}},
        .nestings = {{"padded nesting of depth 1", 1},
                     {"padded nesting of depth 10", 10},
                     {"padded nesting of depth 100", 100},
                     {"padded nesting of depth 400", 400}},
    };
    if (long_rows) {
        shapes.uint32_items.push_back({"vector of 100,000 tables of a uint32", 100'000});
    }
    return shapes;
}

namespace nested {

/// How a builder is nested in its parent
enum class Nesting : std::uint8_t {
    moved,
    by_reference,
};

/// Nests `table` in `parent`, moved or by `const` reference
inline void nest(TableBuilder& parent, TableBuilder& table, Nesting nesting) {
    if (nesting == Nesting::moved) {
        parent.set_table(std::move(table));
    } else {
        parent.set_table(std::as_const(table));
    }
}

// Chains

template <Nesting How>
Bytes chain_of_builders(const Chain& chain) {
    const std::string_view value = chain.value;
    TableBuilder inner(1, TableLayout());
    inner.set_string(value);

    for (std::size_t level = 0; level < chain.length; ++level) {
        TableBuilder outer(2, TableLayout());
        outer.set_string(value);
        nest(outer, inner, How);
        inner = std::move(outer);
    }
    return inner.to_bytes();
}

/// Sets the fields of the table `level` tables above the chain's innermost
template <class Table>
void set_chain_level(Table& table, std::string_view value, std::size_t level) {
    table.set_string(value);
    if (level > 0) {
        table.set_table(level > 1 ? 2 : 1,
                        [&](TableBuilder::Item& inner) { set_chain_level(inner, value, level - 1); });
    }
}

inline Bytes chain_in_place(const Chain& chain) {
    TableBuilder root(2, TableLayout());
    set_chain_level(root, chain.value, chain.length);
    return root.to_bytes();
}

// Trees

/// The builder of a node of the tree, `level` levels above its leaves, with
/// the builders of its children moved into it
inline TableBuilder tree_node(const Tree& tree, std::size_t level) {
    if (level == 0) {
        TableBuilder leaf(3, TableLayout());
        leaf.set_uint32(1);
        leaf.set_float64(2.0);
        leaf.set_string(std::string_view(tree.value));
        return leaf;
    }

    std::vector<NestedTable> children;
    children.reserve(tree.fanout);
    for (std::size_t index = 0; index < tree.fanout; ++index) {
        children.emplace_back(tree_node(tree, level - 1));
    }

    TableBuilder node(2, TableLayout());
    node.set_uint32(static_cast<std::uint32_t>(level));
    node.set_vector(std::move(children));
    return node;
}

inline Bytes tree_of_builders(const Tree& tree) {
    return tree_node(tree, tree.depth).to_bytes();
}

/// Sets the fields of a node of the tree, `level` levels above its leaves,
/// and of its children, in place
template <class Table>
void set_tree_node(Table& node, const Tree& tree, std::size_t level) {
    if (level == 0) {
        node.set_uint32(1);
        node.set_float64(2.0);
        node.set_string(std::string_view(tree.value));
        return;
    }

    node.set_uint32(static_cast<std::uint32_t>(level));
    node.set_vector(tree.fanout, level > 1 ? 2 : 3,
                    [&](std::size_t, TableBuilder::Item& child) { set_tree_node(child, tree, level - 1); });
}

inline Bytes tree_in_place(const Tree& tree) {
    TableBuilder root(tree.depth > 0 ? 2 : 3, TableLayout());
    set_tree_node(root, tree, tree.depth);
    return root.to_bytes();
}

// Vectors of tables

/// A root of a vector of the items' builders, each moved into the vector, or
/// kept in a vector of builders and nested by `const` reference, the root and
/// every item in `layout`. `set_item(builder, index)` sets an item's fields.
template <Nesting How, class SetItem>
Bytes vector_of_builders(std::size_t count, std::size_t fields, SetItem set_item,
                         TableLayout<> layout = TableLayout()) {
    std::vector<TableBuilder> builders;
    std::vector<NestedTable> items;
    items.reserve(count);
    if constexpr (How == Nesting::by_reference) {
        builders.reserve(count);
    }

    for (std::size_t index = 0; index < count; ++index) {
        TableBuilder item(fields, layout);
        set_item(item, index);
        if constexpr (How == Nesting::moved) {
            items.emplace_back(std::move(item));
        } else {
            builders.push_back(std::move(item));
            items.emplace_back(std::as_const(builders.back()));
        }
    }

    TableBuilder root(1, layout);
    root.set_vector(std::move(items));
    return root.to_bytes();
}

template <Nesting How>
Bytes uint32_builders(const Uint32Items& input) {
    return vector_of_builders<How>(input.count, 1, [](TableBuilder& item, std::size_t index) {
        item.set_uint32(static_cast<std::uint32_t>(index));
    });
}

inline Bytes uint32_items_in_place(const Uint32Items& input) {
    TableBuilder root(1, TableLayout());
    root.set_vector(input.count, 1, [](std::size_t index, TableBuilder::Item& item) {
        item.set_uint32(static_cast<std::uint32_t>(index));
    });
    return root.to_bytes();
}

template <Nesting How>
Bytes string_builders(const StringItems& input) {
    const std::string_view value = input.value;
    return vector_of_builders<How>(input.count, 2, [value](TableBuilder& item, std::size_t) {
        item.set_uint32(1);
        item.set_string(value);
    });
}

inline Bytes string_items_in_place(const StringItems& input) {
    const std::string_view value = input.value;
    TableBuilder root(1, TableLayout());
    root.set_vector(input.count, 2, [value](std::size_t, TableBuilder::Item& item) {
        item.set_uint32(1);
        item.set_string(value);
    });
    return root.to_bytes();
}

// Padded nesting

template <class Table>
void set_innermost(Table& table, const PaddedNesting& input) {
    table.set_float64_array(std::span<const double>(input.column));
    for (std::size_t array = 0; array < kPaddedArrays; ++array) {
        table.set_uint8_array(std::span<const std::uint8_t>(input.small));
    }
}

/// Each table from a builder of its own, moved into the builder of the table
/// around it
inline Bytes padded_nesting_of_builders(const PaddedNesting& input) {
    TableBuilder inner(1 + kPaddedArrays, TableLayout());
    set_innermost(inner, input);

    for (std::size_t level = 0; level <= input.depth; ++level) {
        TableBuilder outer(2, TableLayout());
        outer.set_uint8(1);
        outer.set_table(std::move(inner));
        inner = std::move(outer);
    }

    TableBuilder root(1, TableLayout());
    root.set_table(std::move(inner));
    return root.to_bytes();
}

/// Sets the fields of the table of `level`, and of the tables in it, in place
inline void set_padded_level(TableBuilder::Item& table, const PaddedNesting& input, std::size_t level) {
    table.set_uint8(1);
    if (level > 0) {
        table.set_table(2, [&](TableBuilder::Item& inner) { set_padded_level(inner, input, level - 1); });
    } else {
        table.set_table(1 + kPaddedArrays, [&](TableBuilder::Item& inner) { set_innermost(inner, input); });
    }
}

inline Bytes padded_nesting_in_place(const PaddedNesting& input) {
    TableBuilder root(1, TableLayout());
    root.set_table(2, [&](TableBuilder::Item& table) { set_padded_level(table, input, input.depth); });
    return root.to_bytes();
}

// Reading the shapes back

/// Throws, naming the shape, unless `holds`
inline void expect(bool holds, const std::string& shape, const char* what) {
    if (!holds) {
        throw std::logic_error(shape + " didn't read back " + what);
    }
}

/// Whether the table at `table` holds `fields` fields, from where its first
/// field starts: right after the fields' offsets, for a first field that
/// needs no padding, so that a table of another number of fields fails
inline bool has_fields(std::size_t table, std::size_t fields, std::size_t first_field) {
    return first_field - table == fields * TableLayout().offset_size();
}

/// Reads every level's string, and checks that each table has its own number
/// of fields, so that the bytes of a longer chain fail too
inline void read_back(const Chain& chain, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    expect(has_fields(0, 2, reader.root_offset(0)), chain.name, "the root's fields");
    expect(reader.get_string(reader.root_offset(0)) == chain.value, chain.name, "the root's string");

    auto table = reader.root_offset(1);
    for (std::size_t level = 1; level < chain.length; ++level) {
        expect(has_fields(table, 2, reader.field_offset(table, 0)), chain.name, "a level's fields");
        expect(reader.get_string(reader.field_offset(table, 0)) == chain.value, chain.name, "a level's string");
        table = reader.field_offset(table, 1);
    }
    expect(has_fields(table, 1, reader.field_offset(table, 0)), chain.name, "the innermost table's fields");
    expect(reader.get_string(reader.field_offset(table, 0)) == chain.value, chain.name, "the innermost string");
}

/// The number of leaves of the node of `level` that `reader`'s table holds,
/// after checking its values and its children's
inline std::size_t read_tree_node(const TableReader<>& reader, const Tree& tree, std::size_t level) {
    if (level == 0) {
        expect(reader.get_uint32(reader.root_offset(0)) == 1 && reader.get_float64(reader.root_offset(1)) == 2.0 &&
                   reader.get_string(reader.root_offset(2)) == tree.value,
               tree.name, "a leaf");
        return 1;
    }

    expect(reader.get_uint32(reader.root_offset(0)) == level, tree.name, "a node's level");
    const auto children = reader.get_vector(reader.root_offset(1));
    expect(children.size() == tree.fanout, tree.name, "a node's children");

    std::size_t leaves = 0;
    for (std::size_t index = 0; index < children.size(); ++index) {
        leaves += read_tree_node(TableReader(children.get(index), TableLayout()), tree, level - 1);
    }
    return leaves;
}

inline void read_back(const Tree& tree, std::span<const std::uint8_t> bytes) {
    std::size_t leaves = 1;
    for (std::size_t level = 0; level < tree.depth; ++level) {
        leaves *= tree.fanout;
    }
    expect(read_tree_node(TableReader(bytes, TableLayout()), tree, tree.depth) == leaves, tree.name, "every leaf");
}

inline void read_back(const Uint32Items& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto items = reader.get_vector(reader.root_offset(0));
    expect(items.size() == input.count, input.name, "every item");

    for (std::size_t index = 0; index < items.size(); ++index) {
        const TableReader item(items.get(index), TableLayout());
        expect(item.get_uint32(item.root_offset(0)) == index, input.name, "an item's index");
    }
}

inline void read_back(const StringItems& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    const auto items = reader.get_vector(reader.root_offset(0));
    expect(items.size() == input.count, input.name, "every item");

    for (std::size_t index = 0; index < items.size(); ++index) {
        const TableReader item(items.get(index), TableLayout());
        expect(item.get_uint32(item.root_offset(0)) == 1 && item.get_string(item.root_offset(1)) == input.value,
               input.name, "an item");
    }
}

/// Reads the levels down to the innermost table, and checks its arrays, and
/// that its float64 array starts at a multiple of 8 from the root's start,
/// which the padding of every table around it makes it
inline void read_back(const PaddedNesting& input, std::span<const std::uint8_t> bytes) {
    const TableReader reader(bytes, TableLayout());
    auto table = reader.root_offset(0);
    for (std::size_t level = 0; level <= input.depth; ++level) {
        expect(reader.get_uint8(reader.field_offset(table, 0)) == 1, input.name, "a level's uint8");
        table = reader.field_offset(table, 1);
    }

    const auto column = reader.get_float64_array(reader.field_offset(table, 0));
    expect(column.size() == input.column.size(), input.name, "the float64 array");
    for (std::size_t index = 0; index < column.size(); ++index) {
        expect(column[index] == input.column[index], input.name, "the float64 array");
    }
    expect((reader.field_offset(table, 0) + sizeof(std::uint32_t)) % sizeof(double) == 0, input.name,
           "the float64 array aligned");

    for (std::size_t array = 0; array < kPaddedArrays; ++array) {
        const auto small = reader.get_uint8_array(reader.field_offset(table, 1 + array));
        expect(std::ranges::equal(small, input.small), input.name, "a byte array");
    }
}

/// The benchmark of a shape, whose variants each write the bytes of the first,
/// which read back as the shape. The shape must outlive it.
template <class Input>
class ShapeBenchmark {
public:
    explicit ShapeBenchmark(const Input& input) : input_(&input), benchmark_{input.name, {}} {}

    /// Adds the variant that `Write` writes, after checking its bytes
    template <auto Write>
    ShapeBenchmark&& add(std::string_view name) && {
        check(Write(*input_), name);

        const auto* input = input_;
        benchmark_.variants.push_back(variant(std::string(name), [input] { return Write(*opaque(input)); }));
        return std::move(*this);
    }

    [[nodiscard]] Benchmark benchmark() && {
        return std::move(benchmark_);
    }

private:
    void check(Bytes bytes, std::string_view name) {
        if (!expected_) {
            read_back(*input_, bytes.span());
            expected_ = std::move(bytes);
        } else if (bytes != *expected_) {
            throw std::logic_error(std::string(name) + " wrote other bytes than " + benchmark_.variants.front().name +
                                   " for " + input_->name);
        }
    }

    const Input* input_;
    Benchmark benchmark_;
    std::optional<Bytes> expected_;
};

}  // namespace nested

/// The names of the variants: a builder of each table, moved into its parent,
/// or nested by `const` reference, and every table in place
inline constexpr std::string_view kFromBuilders = "builders";
inline constexpr std::string_view kByReference = "builders, by reference";
inline constexpr std::string_view kInPlace = "in place";

/// The benchmarks of every shape, in the order that results list them. The
/// shapes must outlive them.
inline std::vector<Benchmark> nested_builder_benchmarks(const NestedBuilderShapes& shapes) {
    using namespace nested;

    std::vector<Benchmark> all;

    for (const auto& chain : shapes.chains) {
        all.push_back(ShapeBenchmark(chain)
                          .add<chain_of_builders<Nesting::moved>>(kFromBuilders)
                          .add<chain_of_builders<Nesting::by_reference>>(kByReference)
                          .add<chain_in_place>(kInPlace)
                          .benchmark());
    }
    for (const auto& tree : shapes.trees) {
        all.push_back(
            ShapeBenchmark(tree).add<tree_of_builders>(kFromBuilders).add<tree_in_place>(kInPlace).benchmark());
    }
    for (const auto& items : shapes.uint32_items) {
        all.push_back(ShapeBenchmark(items)
                          .add<uint32_builders<Nesting::moved>>(kFromBuilders)
                          .add<uint32_builders<Nesting::by_reference>>(kByReference)
                          .add<uint32_items_in_place>(kInPlace)
                          .benchmark());
    }
    for (const auto& items : shapes.string_items) {
        all.push_back(ShapeBenchmark(items)
                          .add<string_builders<Nesting::moved>>(kFromBuilders)
                          .add<string_builders<Nesting::by_reference>>(kByReference)
                          .add<string_items_in_place>(kInPlace)
                          .benchmark());
    }
    for (const auto& nesting : shapes.nestings) {
        all.push_back(ShapeBenchmark(nesting)
                          .add<padded_nesting_of_builders>(kFromBuilders)
                          .add<padded_nesting_in_place>(kInPlace)
                          .benchmark());
    }
    return all;
}

}  // namespace tafla::benchmarks

#endif
