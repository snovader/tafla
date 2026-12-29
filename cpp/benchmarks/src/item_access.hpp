// Ways to read the items of tafla's vector of nested tables and of its array
// of structs, which tafla and tafla-gen write alike.
//
// Each reads the last item alone, which a reader can find without reading the
// others, and every item. It sums the three float32s of the items it reads as
// doubles, as the TypeScript comparison adds them, so that it returns a number
// rather than collecting items of its own.

#ifndef TAFLA_BENCHMARKS_ITEM_ACCESS_HPP
#define TAFLA_BENCHMARKS_ITEM_ACCESS_HPP

#include <cstdint>
#include <span>
#include <stdexcept>
#include <string>

#include <tafla/tafla.hpp>

#include "codecs/tafla.hpp"
#include "tafla/workloads.hpp"
#include "workloads.hpp"

namespace tafla::benchmarks {

/// `TableReader`'s getters by hand: each item in place, from
/// `Vector::get_in_place()` of the last item or `items_in_place()`, and
/// `get_struct_array()`'s bytes
struct TaflaItems {
    static constexpr std::string_view name = "tafla";

    [[nodiscard]] double last_table(std::span<const std::uint8_t> bytes) const {
        const TableReader reader(bytes, TableLayout());
        const auto vector = reader.get_vector(reader.root_offset(0));
        return sum_table(vector.get_in_place(vector.size() - 1));
    }

    [[nodiscard]] double every_table(std::span<const std::uint8_t> bytes) const {
        const TableReader reader(bytes, TableLayout());
        const auto vector = reader.get_vector(reader.root_offset(0));

        double sum = 0;
        for (const auto item : vector.items_in_place()) {
            sum += sum_table(item);
        }
        return sum;
    }

    [[nodiscard]] double last_struct(std::span<const std::uint8_t> bytes) const {
        const TableReader reader(bytes, TableLayout());
        const auto structs = reader.get_struct_array(reader.root_offset(0), Tafla::kItemSize);
        return sum_struct(structs.data() + structs.size() - Tafla::kItemSize);
    }

    [[nodiscard]] double every_struct(std::span<const std::uint8_t> bytes) const {
        const TableReader reader(bytes, TableLayout());
        const auto structs = reader.get_struct_array(reader.root_offset(0), Tafla::kItemSize);

        double sum = 0;
        for (std::size_t start = 0; start < structs.size(); start += Tafla::kItemSize) {
            sum += sum_struct(structs.data() + start);
        }
        return sum;
    }

    static double sum_table(std::span<const std::uint8_t> bytes) {
        const TableReader item(bytes, TableLayout());
        const auto pair = item.root_offset(1);
        return sum_item(item.get_float32(item.root_offset(0)), item.get_float32(item.field_offset(pair, 0)),
                        item.get_float32(item.field_offset(pair, 1)));
    }

    static double sum_struct(const std::uint8_t* bytes) {
        return sum_item(load_le<float>(bytes), load_le<float>(bytes + 4), load_le<float>(bytes + 8));
    }
};

// The generated readers are a span of the bytes, which they're passed by as
// `TableReader`'s spans are by hand

inline double sum_of(::workloads::Item item) {
    const auto pair = item.pair();
    return sum_item(item.value(), pair.first(), pair.second());
}

inline double sum_of(::workloads::NarrowItem item) {
    const auto pair = item.pair();
    return sum_item(item.value(), pair.first(), pair.second());
}

inline double sum_of(::workloads::Triple triple) {
    return sum_item(triple.value, triple.first, triple.second);
}

/// The generated getters, `items()`, which return views: a vector's `get(i)`
/// reads one item, an array's `operator[]` reads one struct unchecked, as
/// `load_le()` does by hand, and their iterators read every item
struct TaflaGenItems {
    static constexpr std::string_view name = "tafla-gen";

    [[nodiscard]] double last_table(std::span<const std::uint8_t> bytes) const {
        const auto items = ::workloads::ItemList(bytes).items();
        return sum_of(items.get(items.size() - 1));
    }

    [[nodiscard]] double every_table(std::span<const std::uint8_t> bytes) const {
        double sum = 0;
        for (const auto item : ::workloads::ItemList(bytes).items()) {
            sum += sum_of(item);
        }
        return sum;
    }

    /// The same two reads of the vector with narrow offsets, whose items are
    /// each read within their own bytes
    [[nodiscard]] double last_narrow_table(std::span<const std::uint8_t> bytes) const {
        const auto items = ::workloads::NarrowItemList(bytes).items();
        return sum_of(items.get(items.size() - 1));
    }

    [[nodiscard]] double every_narrow_table(std::span<const std::uint8_t> bytes) const {
        double sum = 0;
        for (const auto item : ::workloads::NarrowItemList(bytes).items()) {
            sum += sum_of(item);
        }
        return sum;
    }

    [[nodiscard]] double last_struct(std::span<const std::uint8_t> bytes) const {
        const auto items = ::workloads::Triples(bytes).items();
        return sum_of(items[items.size() - 1]);
    }

    [[nodiscard]] double every_struct(std::span<const std::uint8_t> bytes) const {
        double sum = 0;
        for (const auto triple : ::workloads::Triples(bytes).items()) {
            sum += sum_of(triple);
        }
        return sum;
    }
};

/// The sums of the last item and of every item of `list`, as each way of
/// reading them must return them
struct ItemSums {
    double last = 0;
    double every = 0;

    explicit ItemSums(const List& list) {
        const auto& item = list.items.back();
        last = sum_item(item.value, item.first, item.second);
        for (const auto& each : list.items) {
            every += sum_item(each.value, each.first, each.second);
        }
    }

    /// Throws unless `sum`, which `name` read, has the bits of `expected`
    static void check(std::string_view name, double sum, double expected) {
        if (!same_bits(sum, expected)) {
            throw std::logic_error(std::string(name) + " summed the items as " + std::to_string(sum) + " rather than " +
                                   std::to_string(expected));
        }
    }
};

/// Checks that `access` sums the last item and every item of the list's
/// bytes to the sums of `list`'s items, with the same bits
template <class Access>
void check_items(const Access& access, const List& list, std::span<const std::uint8_t> tables,
                 std::span<const std::uint8_t> structs) {
    const ItemSums sums(list);
    ItemSums::check(Access::name, access.last_table(tables), sums.last);
    ItemSums::check(Access::name, access.every_table(tables), sums.every);
    ItemSums::check(Access::name, access.last_struct(structs), sums.last);
    ItemSums::check(Access::name, access.every_struct(structs), sums.every);
}

/// Checks the same of `access`'s reads of the vector with narrow offsets
template <class Access>
void check_narrow_items(const Access& access, const List& list, std::span<const std::uint8_t> tables) {
    const ItemSums sums(list);
    ItemSums::check(Access::name, access.last_narrow_table(tables), sums.last);
    ItemSums::check(Access::name, access.every_narrow_table(tables), sums.every);
}

}  // namespace tafla::benchmarks

#endif
