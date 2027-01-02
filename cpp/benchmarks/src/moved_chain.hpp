// The C++ builder's cost of moving a growing table into one parent after
// another. This workload runs separately from the cross-language comparison.

#ifndef TAFLA_BENCHMARKS_MOVED_CHAIN_HPP
#define TAFLA_BENCHMARKS_MOVED_CHAIN_HPP

#include <cstddef>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>

#include <tafla/tafla.hpp>

#include "harness.hpp"

namespace tafla::benchmarks {

inline constexpr std::size_t kChainDepth = 2'000;

/// One string at the leaf, then the same string and the child at each level
inline Bytes moved_chain(std::string_view value) {
    TableBuilder child(1, TableLayout());
    child.set_string(value);
    for (std::size_t level = 0; level < kChainDepth; ++level) {
        TableBuilder parent(2, TableLayout());
        parent.set_string(value);
        parent.set_table(std::move(child));
        child = std::move(parent);
    }
    return child.to_bytes();
}

inline Benchmark moved_chain_benchmark() {
    const std::string value(100, 'c');
    const auto bytes = moved_chain(value);
    const TableReader reader(bytes, TableLayout());

    // The first field follows two offsets at every level except the leaf.
    std::size_t table = 0;
    for (std::size_t level = 0; level <= kChainDepth; ++level) {
        const auto first = reader.field_offset(table, 0);
        const auto fields = level == kChainDepth ? 1U : 2U;
        if (first != table + fields * TableLayout().offset_size() || reader.get_string(first) != value) {
            throw std::logic_error("The chain of moved builders didn't read back");
        }
        if (level != kChainDepth) {
            table = reader.field_offset(table, 1);
        }
    }

    return {"chain of 2,000 nested tables",
            {variant("moved builders", [value] { return moved_chain(*opaque(&value)); })}};
}

}  // namespace tafla::benchmarks

#endif
