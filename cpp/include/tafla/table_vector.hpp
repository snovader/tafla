// A view of a vector of tables of one type, read in place.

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

/// A view of a vector of tables that `T` reads, which reads each item when
/// it's asked for. By default the items have their parent's offsets and are
/// read in place. Pass the item's offset size when its offsets may differ,
/// so that such an item is read only up to its end. `T` reads a table at
/// a position of the bytes that it's constructed with, as the readers of the
/// tables that tafla-gen generates do, and `to_vector()` is faster when `T`
/// also has a default constructor, as theirs have.
///
/// `T` needn't be complete where the view is named, so that a table can hold a
/// vector of its own type, but only where it's used.
///
/// `get()` finds any item from its end and the one before it, without reading
/// the others, and iterating reads each item's end when it's dereferenced,
/// and again as the next item's start. Reading an item throws a `DecodeError`
/// if its bytes are corrupt. It views bytes that the caller owns, so it's
/// valid for as long as they are.
template <class T, std::size_t ItemOffsetSize = 0>
class TableVector {
    static_assert(ItemOffsetSize == 0 || ItemOffsetSize == 1 || ItemOffsetSize == 2 || ItemOffsetSize == 4);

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
    /// bytes from their table's start. Each item needs one end in the
    /// input of the width of the parent's offsets. The view allocates nothing.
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
    [[nodiscard]] bool in_place() const noexcept {
        return ItemOffsetSize == 0 || ItemOffsetSize == offset_size(vector_.offset_type());
    }

    [[nodiscard]] Vector::Items item_bytes() const noexcept {
        return in_place() ? vector_.items_in_place() : vector_.items();
    }

    Vector vector_;
};

}  // namespace tafla

#endif
