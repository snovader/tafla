// A view of a vector of tables of one type, each read when it's asked for.

#ifndef TAFLA_TABLE_VECTOR_HPP
#define TAFLA_TABLE_VECTOR_HPP

#include <cstddef>
#include <cstdint>
#include <iterator>
#include <span>
#include <type_traits>
#include <vector>

#include "vector.hpp"

namespace tafla {

/// The `ItemOffsetSize` of a `TableVector` whose items always have the
/// offset type of the table that holds the vector, and so are read in place
inline constexpr std::size_t kItemsInPlace = 0;

/// A view of a vector of tables that `T` reads, which reads each item when
/// it's asked for. `T` reads a table at a position of the bytes that it's
/// constructed with, as the readers of the tables that tafla-gen generates
/// do, and `to_vector()` is faster when `T` also has a default constructor,
/// as theirs have.
///
/// `ItemOffsetSize` is the offset size of the items' own offset type, 1, 2
/// or 4, as `T` reads them. Where it's the offset size of the table that
/// holds the vector, whose offset type the vector's count and ends have,
/// the items are read in place, from the bytes that
/// `Vector::get_in_place()` returns, and otherwise each within its own
/// bytes, from its start to its end, as `Vector::get()` returns them, as
/// `SPEC.md`'s "Reading nested tables" describes. `kItemsInPlace` says
/// instead that the items always have the offset type of the table that
/// holds the vector, without comparing the two: a `T` that reads another
/// offset type then misreads them, so it's for a table that is only ever
/// an item of tables of its own offset type, as tafla-gen knows from the
/// schema.
///
/// `T` needn't be complete where the view is named, so that a table can hold a
/// vector of its own type, but only where it's used.
///
/// `get()` finds any item from its end and the one before it, without reading
/// the others, and iterating reads each item's end when it's dereferenced,
/// and again as the next item's start. Reading an item throws a `DecodeError`
/// if its bytes are corrupt. It views bytes that the caller owns, so it's
/// valid for as long as they are.
template <class T, std::size_t ItemOffsetSize>
class TableVector {
    static_assert(ItemOffsetSize == kItemsInPlace || ItemOffsetSize == 1 || ItemOffsetSize == 2 || ItemOffsetSize == 4,
                  "an item's offset size is 1, 2 or 4 bytes, or kItemsInPlace");

public:
    class iterator;

    using value_type = T;
    using size_type = std::size_t;

    /// An empty vector
    TableVector() noexcept = default;

    /// Views the items of `vector`, which `TableReader::get_vector()` read
    explicit TableVector(Vector vector) noexcept : vector_(vector) {}

    /// The number of items
    [[nodiscard]] std::size_t size() const noexcept {
        return vector_.size();
    }

    [[nodiscard]] bool empty() const noexcept {
        return vector_.empty();
    }

    /// Reads item `index`, without reading the others. Throws
    /// `std::out_of_range` if `index` isn't less than `size()`, or a
    /// `DecodeError` if the item lies outside the bytes.
    [[nodiscard]] TAFLA_ALWAYS_INLINE T get(std::size_t index) const {
        return T(in_place() ? vector_.get_in_place(index) : vector_.get(index), 0);
    }

    [[nodiscard]] TAFLA_ALWAYS_INLINE iterator begin() const noexcept {
        return iterator(item_bytes().begin());
    }

    [[nodiscard]] TAFLA_ALWAYS_INLINE iterator end() const noexcept {
        return iterator(item_bytes().end());
    }

    /// Reads every item, as iterating reads them.
    ///
    /// It allocates a reader of each item, `size() * sizeof(T)` bytes: 16
    /// for tafla-gen's readers of tables on a 64-bit host, which view the
    /// bytes from their table's start. Each item takes at least the bytes of
    /// its end, so arbitrary bytes allocate at most about 4 times their
    /// length in a table of `uint32` offsets, and 16 bytes for each of the
    /// at most 255 or 65,535 items that a vector in a table of `uint8` or
    /// `uint16` offsets counts; the view allocates nothing.
    [[nodiscard]] std::vector<T> to_vector() const {
        // Assigning to default readers, which tafla-gen's readers of tables
        // have, compiles to a tighter loop than `emplace_back()`'s, which
        // copies each item through the stack and stores the vector's end
        if constexpr (std::is_default_constructible_v<T>) {
            std::vector<T> items(size());
            auto into = items.begin();
            for (const auto item : item_bytes()) {
                *into++ = T(item, 0);
            }
            return items;
        } else {
            std::vector<T> items;
            items.reserve(size());
            for (const auto item : item_bytes()) {
                items.emplace_back(item, 0);
            }
            return items;
        }
    }

    /// The vector of the items' bytes
    [[nodiscard]] Vector vector() const noexcept {
        return vector_;
    }

    /// A forward iterator over the items, which reads each one as it's
    /// dereferenced
    class iterator {
    public:
        using iterator_category = std::input_iterator_tag;
        using iterator_concept = std::forward_iterator_tag;
        using value_type = T;
        using difference_type = std::ptrdiff_t;
        using reference = T;
        using pointer = void;

        iterator() noexcept = default;

        [[nodiscard]] TAFLA_ALWAYS_INLINE T operator*() const {
            return T(*items_, 0);
        }

        TAFLA_ALWAYS_INLINE iterator& operator++() noexcept {
            ++items_;
            return *this;
        }

        iterator operator++(int) noexcept {
            auto previous = *this;
            ++*this;
            return previous;
        }

        [[nodiscard]] friend bool operator==(const iterator& left, const iterator& right) noexcept {
            return left.items_ == right.items_;
        }

    private:
        friend class TableVector;

        explicit iterator(Vector::Items::iterator items) noexcept : items_(items) {}

        Vector::Items::iterator items_;
    };

private:
    /// Whether the items have the offset type of the table that holds the
    /// vector, which is a constant for `kItemsInPlace`
    [[nodiscard]] TAFLA_ALWAYS_INLINE bool in_place() const noexcept {
        return ItemOffsetSize == kItemsInPlace || ItemOffsetSize == offset_size(vector_.offset_type());
    }

    /// The items' bytes, as `get()` reads each
    [[nodiscard]] TAFLA_ALWAYS_INLINE Vector::Items item_bytes() const noexcept {
        return in_place() ? vector_.items_in_place() : vector_.items();
    }

    Vector vector_;
};

}  // namespace tafla

#endif
