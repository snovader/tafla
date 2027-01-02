// Builds a table from its fields, set one after another.

#ifndef TAFLA_TABLE_BUILDER_HPP
#define TAFLA_TABLE_BUILDER_HPP

#include <algorithm>
#include <array>
#include <bit>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <ranges>
#include <span>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

#include "bools.hpp"
#include "bytes.hpp"
#include "element.hpp"
#include "errors.hpp"
#include "float16.hpp"
#include "float16_blocks.hpp"
#include "layout.hpp"
#include "table_length.hpp"
#include "table_writer.hpp"

namespace tafla {

class NestedTable;
class TableBuilder;

namespace detail {

/// A value that a builder owns until it writes its table, whatever its type
struct Owned {
    Owned() = default;
    Owned(const Owned&) = delete;
    Owned& operator=(const Owned&) = delete;
    Owned(Owned&&) = delete;
    Owned& operator=(Owned&&) = delete;
    virtual ~Owned() = default;
};

template <class T>
struct OwnedValue final : Owned {
    explicit OwnedValue(T&& owned) : value(std::move(owned)) {}

    T value;
};

/// Strings that a builder owns, and views of them, from which it writes a
/// vector of strings. Moving them keeps each string where it is, within the
/// vector's storage, so the views stay valid.
struct OwnedStrings {
    explicit OwnedStrings(std::vector<std::string>&& owned)
        : strings(std::move(owned)), views(std::from_range, strings) {}

    std::vector<std::string> strings;
    std::vector<std::string_view> views;
};

/// A container that a setter would view after the call that it's given to
/// ends, such as a `std::array` or a `const std::vector` returned by value,
/// which the builder can't own. A setter that borrows its value deletes the
/// overload of these, so that a call with one doesn't compile, where it would
/// otherwise convert to a `std::span` or `std::string_view` of it. Views,
/// such as spans, and containers that a setter owns from an rvalue are given
/// as they are.
template <class Range>
concept Temporary = std::ranges::contiguous_range<Range> && !std::ranges::borrowed_range<Range>;

/// The fields of a table that a `TableBuilder` records, as
/// `TableBuilder::Item`: the builder's setters, and what they record, which
/// the builder writes. The builder adds its construction from a layout and
/// `to_bytes()`, and inherits from it privately, so that the `Item` that
/// `set_table(fields, fill)` and `set_vector(count, fields, fill)` give to
/// `fill`, which is the builder itself, sets fields but can't be converted to
/// the builder, written, copied or moved. Only `TableBuilder` makes one.
class TableFields {
public:
    TableFields(const TableFields&) = delete;
    TableFields& operator=(const TableFields&) = delete;

    /// Sets a `std::int8_t` field. So do the other scalars' setters.
    ///
    /// Throws a `BuildError` if the table holds all its fields already, or
    /// the field would make it too long for its offset type.
    void set_int8(std::int8_t value) {
        set_scalar(value);
    }

    void set_uint8(std::uint8_t value) {
        set_scalar(value);
    }

    void set_int16(std::int16_t value) {
        set_scalar(value);
    }

    void set_uint16(std::uint16_t value) {
        set_scalar(value);
    }

    void set_int32(std::int32_t value) {
        set_scalar(value);
    }

    void set_uint32(std::uint32_t value) {
        set_scalar(value);
    }

    void set_int64(std::int64_t value) {
        set_scalar(value);
    }

    void set_uint64(std::uint64_t value) {
        set_scalar(value);
    }

    /// Sets a float16 field, `value` rounded to the nearest float16, ties to
    /// even, as `Float16(value)` rounds it
    void set_float16(float value) {
        set_scalar(Float16(value));
    }

    void set_float32(float value) {
        set_scalar(value);
    }

    void set_float64(double value) {
        set_scalar(value);
    }

    /// Sets an array field of `std::int8_t`, from a span that the builder
    /// borrows or a vector that it owns. So do the other arrays' setters,
    /// which don't take other temporaries, as `detail::Temporary` describes.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_int8_array(std::span<const std::int8_t> values) {
        set_array(values);
    }

    void set_int8_array(std::vector<std::int8_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_int8_array(Values&& values) = delete;

    void set_uint8_array(std::span<const std::uint8_t> values) {
        set_array(values);
    }

    void set_uint8_array(std::vector<std::uint8_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_uint8_array(Values&& values) = delete;

    void set_int16_array(std::span<const std::int16_t> values) {
        set_array(values);
    }

    void set_int16_array(std::vector<std::int16_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_int16_array(Values&& values) = delete;

    void set_uint16_array(std::span<const std::uint16_t> values) {
        set_array(values);
    }

    void set_uint16_array(std::vector<std::uint16_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_uint16_array(Values&& values) = delete;

    void set_int32_array(std::span<const std::int32_t> values) {
        set_array(values);
    }

    void set_int32_array(std::vector<std::int32_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_int32_array(Values&& values) = delete;

    void set_uint32_array(std::span<const std::uint32_t> values) {
        set_array(values);
    }

    void set_uint32_array(std::vector<std::uint32_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_uint32_array(Values&& values) = delete;

    void set_int64_array(std::span<const std::int64_t> values) {
        set_array(values);
    }

    void set_int64_array(std::vector<std::int64_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_int64_array(Values&& values) = delete;

    void set_uint64_array(std::span<const std::uint64_t> values) {
        set_array(values);
    }

    void set_uint64_array(std::vector<std::uint64_t>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_uint64_array(Values&& values) = delete;

    /// Sets an array field of float16s, from `Float16`s, written as their
    /// bits, in a span that the builder borrows or a vector that it owns, or
    /// from floats, which it rounds as `Float16(value)` rounds each into
    /// `Float16`s of its own, allocating them as it owns a vector. Floats are
    /// copied, so they may be a temporary.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_float16_array(std::span<const Float16> values) {
        set_array(values);
    }

    void set_float16_array(std::vector<Float16>&& values) {
        set_owned_array(std::move(values));
    }

    void set_float16_array(std::span<const float> values) {
        // Checked before the floats are rounded, so that a field too long for
        // the table allocates nothing
        static_cast<void>(check_array(values.size(), sizeof(Float16)));

#if defined(TAFLA_FLOAT16_AVX2)
        // The builder also initializes its vector. Two blocks paid for
        // that extra work on the x86-64 hosts we measured.
        if (values.size() >= 2 * float16_blocks::kSize && float16_blocks::supported()) {
            std::vector<Float16> converted(values.size());
            const auto count = float16_blocks::write(std::as_writable_bytes(std::span(converted)), values);
            for (std::size_t i = count; i < values.size(); ++i) {
                converted[i] = Float16(values[i]);
            }
            set_owned_array(std::move(converted));
            return;
        }
#endif

        if (use_neon_float16(values.size())) {
            // With a function pointer in the view, GCC 16 calls it once per
            // float. With a lambda it vectorizes the conversion.
            const auto rounded =
                values | std::views::transform([](float value) { return round_float16_element(value); });
            set_owned_array(std::vector<Float16>(std::from_range, rounded));
            return;
        }

        set_owned_array(std::vector<Float16>(values.begin(), values.end()));
    }

    template <detail::Temporary Values>
        requires(!std::convertible_to<Values, std::span<const float>>)
    void set_float16_array(Values&& values) = delete;

    void set_float32_array(std::span<const float> values) {
        set_array(values);
    }

    void set_float32_array(std::vector<float>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_float32_array(Values&& values) = delete;

    void set_float64_array(std::span<const double> values) {
        set_array(values);
    }

    void set_float64_array(std::vector<double>&& values) {
        set_owned_array(std::move(values));
    }

    template <detail::Temporary Values>
    void set_float64_array(Values&& values) = delete;

    /// Sets an array field of bools, written as a `uint8` array of 1 for each
    /// true value and 0 for each false one, from a span that the builder
    /// borrows or `Bools` that it owns, as those that
    /// `TableReader::get_bool_array()` reads.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_bool_array(std::span<const bool> values) {
        set_array(values);
    }

    void set_bool_array(Bools&& values) {
        const auto length = check_array(values.size(), sizeof(bool));
        const auto& owned = own(std::move(values));
        commit(array_field(owned.data(), owned.size()), length);
    }

    template <detail::Temporary Values>
    void set_bool_array(Values&& values) = delete;

    /// Sets a string field, from its UTF-8 bytes, which the builder borrows
    /// from a view or owns of a string.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_string(std::string_view string) {
        const auto length = check_field(detail::saturating_sum(width(), string.size()));
        commit(bytes_field(Kind::string, string.data(), string.size()), length);
    }

    void set_string(const char* string) {
        set_string(std::string_view(string));
    }

    void set_string(std::string&& string) {
        const auto length = check_field(detail::saturating_sum(width(), string.size()));
        const auto& owned = own(std::move(string));
        commit(bytes_field(Kind::string, owned.data(), owned.size()), length);
    }

    template <detail::Temporary String>
    void set_string(String&& string) = delete;

    /// Sets a struct field from its bytes: its scalars, little-endian, one
    /// after another, which are written as they are, without padding.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_struct(std::span<const std::uint8_t> bytes) {
        const auto length = check_field(bytes.size());
        commit(bytes_field(Kind::structure, bytes.data(), bytes.size()), length);
    }

    void set_struct(std::vector<std::uint8_t>&& bytes) {
        const auto length = check_field(bytes.size());
        const auto& owned = own(std::move(bytes));
        commit(bytes_field(Kind::structure, owned.data(), owned.size()), length);
    }

    template <detail::Temporary Range>
    void set_struct(Range&& bytes) = delete;

    /// Sets an array of structs of `size` bytes each, from their bytes one
    /// after another, which it counts. It's padded so that the structs start
    /// at a multiple of `alignment` from the start of the table, which is
    /// the size of the structs' largest scalar.
    ///
    /// Throws a `BuildError` if `size` is 0 or the bytes aren't a whole
    /// number of structs, or as the scalars' setters do.
    void set_struct_array(std::span<const std::uint8_t> bytes, std::size_t size, Alignment alignment) {
        const auto length = check_struct_array(bytes.size(), size, alignment);
        values_.reserve(values_.size() + 3);
        commit_struct_array(bytes.data(), bytes.size(), size, alignment, length);
    }

    void set_struct_array(std::vector<std::uint8_t>&& bytes, std::size_t size, Alignment alignment) {
        const auto length = check_struct_array(bytes.size(), size, alignment);
        values_.reserve(values_.size() + 3);
        const auto& owned = own(std::move(bytes));
        commit_struct_array(owned.data(), owned.size(), size, alignment, length);
    }

    template <detail::Temporary Range>
    void set_struct_array(Range&& bytes, std::size_t size, Alignment alignment) = delete;

    /// Sets the next field as absent: the offset 0 and no value. A reader
    /// finds it by comparing the field's offset, from
    /// `TableReader::root_offset()`, with 0, or one from `field_offset()` with
    /// the nested table's position, before it reads the field, so only a
    /// format whose readers make that check for the field can leave it out.
    ///
    /// Throws a `BuildError` if the table holds all its fields already.
    void set_absent() {
        const auto length = check_field(0);
        commit(Field::of(Kind::absent, Alignment::one, 0), length);
    }

    /// Sets a vector of strings, from their UTF-8 bytes, after the end of
    /// each, which lets readers find any string without reading the others.
    /// It takes no more bytes for each string than its end, where a vector of
    /// tables of one string takes each table's offset and the string's count
    /// too. The builder borrows the views of a span, and the strings that
    /// they view, or owns the strings of a vector.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_string_vector(std::span<const std::string_view> strings) {
        const auto length = check_field(detail::string_vector_bytes(strings, width()));
        commit(string_vector_field(strings.data(), strings.size()), length);
    }

    void set_string_vector(std::vector<std::string>&& strings) {
        const auto length = check_field(detail::string_vector_bytes(strings, width()));
        const auto& owned = own(detail::OwnedStrings(std::move(strings)));
        commit(string_vector_field(owned.views.data(), owned.views.size()), length);
    }

    template <detail::Temporary Strings>
    void set_string_vector(Strings&& strings) = delete;

    /// Embeds a table, from its builder or its bytes, without a length
    /// prefix. Readers find the fields of a table without a header and with
    /// this table's offset type in place, with `TableReader::field_offset()`
    /// from the field's position. A table of another layout, such as one with
    /// an offset type of its own, is read by a reader of that layout, from
    /// the bytes that `TableReader::get_table()` returns, which end where
    /// this table's do.
    ///
    /// A builder must have all its fields set. Without a header, it's
    /// written straight into this table when this table is written, with
    /// its own offset type and without bytes of its own: its fields are
    /// recorded among this table's, and this builder takes what it owns,
    /// from an rvalue, or shares it, from a `const` reference. With a
    /// header, it's written into bytes of its own, in its own layout, at
    /// once, which this builder keeps. Either way, the nested builder may
    /// then change or be destroyed; only the values that it borrows must
    /// outlive this builder's last `to_bytes()`.
    ///
    /// The nested table's arrays are aligned from its own start, so it's
    /// padded to start at a multiple of an alignment, which they need to be
    /// read in place. For a builder, that's the largest alignment of its
    /// arrays, of scalars and of structs, of its nested tables and of its
    /// vectors of aligned items, or 1 if it has none. For bytes, it's 4,
    /// which suits tables of 8-, 16- and 32-bit elements; the overload with
    /// an `Alignment` takes another.
    ///
    /// Throws a `BuildError` if the builder has fields left to set, or as the
    /// scalars' setters do.
    void set_table(NestedTable table);

    /// Embeds a table as the overload without an alignment does, padded to
    /// start at a multiple of `alignment`, such as `Alignment::eight` for a
    /// table of 64-bit arrays given as bytes
    void set_table(NestedTable table, Alignment alignment);

    /// Writes a vector of tables, from their builders or their bytes, after
    /// the end of each, which lets readers find any item without reading the
    /// others. Builders must have all their fields set, and are written as
    /// `set_table()` writes them: straight into this table, or into bytes of
    /// their own, in their own layout, and copied. The count and the ends
    /// have this table's offset type, and each item its own. Items aren't
    /// padded, so their arrays are read in place only when they happen to be
    /// aligned.
    ///
    /// Throws a `BuildError` if a builder has fields left to set, or as the
    /// scalars' setters do, and leaves the builder as it was, as it does if
    /// writing a builder with a header or an allocation fails.
    void set_vector(std::vector<NestedTable> items);

    /// Writes a vector of tables as the overload without an alignment does,
    /// with each item padded to start at a multiple of `alignment` from this
    /// table's start, so that a reader borrows the arrays of every item in
    /// place, as `SPEC.md`'s "Alignment of nested tables" describes. Give it
    /// the largest alignment of the items: `NestedTable`'s of a builder is
    /// that of its arrays and of the tables nested in it. The padding
    /// before an item lies within the end of the item before it, the last
    /// item has none after it, and a vector of no items has none.
    /// `Alignment::one` writes what the overload without an alignment
    /// writes.
    ///
    /// The table then has at least that alignment itself, so that a table
    /// that nests it pads it, and the items stay aligned from the start of
    /// the bytes.
    ///
    /// Throws as the overload without an alignment does, with the padding
    /// counted in the table's length.
    void set_vector(std::vector<NestedTable> items, Alignment alignment);

    /// Records a table of `fields` fields nested in this one, in place, as a
    /// nested builder would be, but without a builder of its own: `fill` sets
    /// its fields, in order, on the `Item` that it's given, and each is
    /// recorded straight among this builder's fields. The table is padded to
    /// start at a multiple of its largest alignment, as `set_table()` pads a
    /// builder.
    ///
    /// The builder itself mustn't be used within `fill`, only the `Item`.
    ///
    /// Throws a `BuildError` if `fill` leaves fields of the table unset, or as
    /// the setters do, and passes on what `fill` throws, leaving the builder
    /// as it was either way.
    template <std::invocable<TableFields&> Fill>
    TAFLA_ALWAYS_INLINE void set_table(std::size_t fields, Fill&& fill);

    /// Records a vector of `count` tables of `fields` fields each, in place,
    /// as `set_table(fields, fill)` records one: `fill(index, item)` sets the
    /// fields of item `index`, for each in order. Items have this table's
    /// offset type, and aren't padded, as `set_vector(items)` doesn't pad
    /// them.
    ///
    /// The builder takes memory in proportion to the fields that the items
    /// record, rather than to `count` times the first item's, so a first
    /// item far longer than the others, such as one that nests tables, costs
    /// no more for the vector's count. It stops at the item that makes the
    /// table too long, without calling `fill` for the items after it, so
    /// however long such a vector is, it holds no more at once than the
    /// longest table that fits would, and that item's fields and owned
    /// values.
    ///
    /// Throws a `BuildError` if the vector's count makes the table too long
    /// before any item is recorded, with the length that its count and its
    /// items' ends make it, if `fill` leaves an item's fields unset, or as
    /// the setters do, and passes on what `fill` throws, leaving the builder
    /// as it was either way. Items that make the table too long throw once
    /// `fill` has set the item that does, with the length up to that item.
    template <std::invocable<std::size_t, TableFields&> Fill>
    void set_vector(std::size_t count, std::size_t fields, Fill&& fill);

private:
    friend class tafla::NestedTable;
    friend class tafla::TableBuilder;

    enum class Kind : std::uint8_t {
        scalar,
        array,
        string,
        structure,
        struct_array,
        /// A table nested in place, as a field or a vector's item, whose own
        /// fields follow it
        table,
        /// A table nested as its bytes
        table_bytes,
        /// A vector, whose items follow it
        vector,
        /// A field left out, which takes the offset 0 and no bytes
        absent,
        /// A vector of strings, from the `std::string_view`s of its strings
        string_vector,
        /// The number of structs of the array of structs before it, whose
        /// own field holds its bytes' length
        structs,
    };

    /// The first word of a field that the builder records
    struct Head {
        Kind kind;
        /// The size of a scalar or of an array's elements
        std::uint8_t size;
        /// The alignment that the field needs from its table's start
        Alignment alignment;
        /// The offset type of a table recorded in place, in the byte that
        /// would otherwise pad the head
        OffsetType offset_type;
        /// The number of an array's elements, a vector's items or strings,
        /// the fields of a table in place or an array's structs, the byte
        /// length of a string, a struct, the structs of an array or a table's
        /// bytes, which the table's length limits to 32 bits, or the bits of
        /// a scalar of up to 4 bytes
        std::uint32_t count;
    };

    /// A word of the fields that the builder records: a field's head, or the
    /// value that follows it, of a scalar of 8 bytes or a field of bytes. A
    /// field's kind says which its words are.
    union Word {
        Head head;
        /// A scalar's bits
        std::uint64_t bits;
        /// The bytes of an array, string, struct or table, or the views of a
        /// vector's strings
        const void* data;
        /// Once the fields spill, the unused inline array's first word
        /// points to the first field, which may have room before it.
        Word* first;
    };

    static_assert(sizeof(Word) == 8, "a word takes 8 bytes");

    /// A field that the builder records, to write it with the others, in one
    /// word or two: its head, and then its value, if it has one. A scalar of
    /// up to 4 bytes, an absent field, and the head of a table in place or a
    /// vector take one word, and other fields two, so that a table of many
    /// small scalars records no more bytes than it takes. An array of structs,
    /// which needs both its bytes' length and its number of structs, records
    /// the number in a field of `Kind::structs` after it.
    ///
    /// A table nested in place is followed by its own fields, and a vector by
    /// its items, so that a table and every table written in place in it are
    /// one sequence of fields, in the order that they're written.
    struct Field {
        Head head;
        Word value;

        /// A field of `kind` without a value, of `count`
        static Field of(Kind kind, Alignment alignment, std::uint32_t count) noexcept {
            Field field{};
            field.head = {kind, 0, alignment, OffsetType::uint32, count};
            return field;
        }

        /// A field of `kind` of `count` and the bytes at `data`
        static Field of(Kind kind, Alignment alignment, std::uint32_t count, const void* data) noexcept {
            Field field{};
            field.head = {kind, 0, alignment, OffsetType::uint32, count};
            field.value.data = data;
            return field;
        }

        /// The head of a table of `fields` fields recorded in place, whose
        /// offsets have `offset_type`
        static Field table(Alignment alignment, std::uint32_t fields, OffsetType offset_type) noexcept {
            Field field{};
            field.head = {Kind::table, 0, alignment, offset_type, fields};
            return field;
        }

        /// A scalar of `size` bytes, whose bits are `bits`, in its head when
        /// they fit in it
        static Field scalar(std::uint8_t size, std::uint64_t bits) noexcept {
            Field field{};
            if (size <= sizeof(std::uint32_t)) {
                field.head = {Kind::scalar, size, Alignment::one, OffsetType::uint32, static_cast<std::uint32_t>(bits)};
            } else {
                field.head = {Kind::scalar, size, Alignment::one, OffsetType::uint32, 0};
                field.value.bits = bits;
            }
            return field;
        }

        /// The words that the field takes: its head, and its value if it has
        /// one
        [[nodiscard]] std::size_t words() const noexcept {
            return has_value(head) ? 2 : 1;
        }
    };

    /// Whether a word of value follows the field of `head`
    static bool has_value(const Head& head) noexcept {
        switch (head.kind) {
            case Kind::scalar:
                return head.size > sizeof(std::uint32_t);
            case Kind::table:
            case Kind::vector:
            case Kind::absent:
            case Kind::structs:
                return false;
            default:
                return true;
        }
    }

    /// The words of the fields that a builder records: the first `Inline`
    /// within it, and the others in an array that it allocates, which holds
    /// them all once they don't fit. The array is allocated for words that
    /// are written before they're read, rather than a vector, so that a field
    /// of two words is appended with one check of the room for both.
    class Fields {
    public:
        /// The words within the builder, 128 bytes: the fields of a table of
        /// up to 16 small scalars, or 8 strings. 8 words left a table of 9 to
        /// 16 fields to allocate, and 24 made a builder slower to move, as
        /// the items of a vector of builders are.
        static constexpr std::size_t Inline = 16;

        Fields() = default;

        /// Leaves `other` without fields, since its array is moved, and its
        /// size would otherwise count words that its inline array doesn't
        /// hold
        Fields(Fields&& other) noexcept
            : inline_(other.inline_),
              spilled_(std::move(other.spilled_)),
              capacity_(std::exchange(other.capacity_, 0)),
              size_(std::exchange(other.size_, 0)) {}

        Fields& operator=(Fields&& other) noexcept {
            if (this != &other) {
                inline_ = other.inline_;
                spilled_ = std::move(other.spilled_);
                capacity_ = std::exchange(other.capacity_, 0);
                size_ = std::exchange(other.size_, 0);
            }
            return *this;
        }

        Fields(const Fields&) = delete;
        Fields& operator=(const Fields&) = delete;
        ~Fields() = default;

        /// The number of words
        [[nodiscard]] std::size_t size() const noexcept {
            return size_;
        }

        [[nodiscard]] const Word* data() const noexcept {
            return spilled_ ? inline_[0].first : inline_.data();
        }

        [[nodiscard]] Word* data() noexcept {
            return spilled_ ? inline_[0].first : inline_.data();
        }

        /// Appends a field's words, inline while the array or the allocated
        /// one has room for them, which is every field of a small table and
        /// most of a large one, so that setting one doesn't call a function
        TAFLA_ALWAYS_INLINE void push_back(const Field& field) {
            if (!push_back_in_room(field)) [[unlikely]] {
                push_back_spilled(field);
            }
        }

        /// Appends a field's words if the array that holds the others has
        /// room for them, and returns whether it had
        TAFLA_ALWAYS_INLINE bool push_back_in_room(const Field& field) noexcept {
            const auto words = field.words();
            const auto size = size_;
            Word* to = nullptr;
            // Most fields of a long vector recorded in place go into the
            // allocated array. Keep that path straight through the loop.
            if (!spilled_) [[unlikely]] {
                if (size + words > Inline) [[unlikely]] {
                    return false;
                }
                to = inline_.data() + size;
            } else {
                if (capacity_ - size < words) [[unlikely]] {
                    return false;
                }
                to = inline_[0].first + size;
            }
            put(to, field, words, size);
            return true;
        }

        /// Appends a field's words to the allocated array, moving the inline
        /// array's words into it first when there's none. It takes the field
        /// by value, in registers, so that the setter that calls it needn't
        /// keep the field in memory.
        void push_back_spilled(Field field) {
            const auto words = field.words();
            const auto size = size_;
            reserve(size + words);
            put(inline_[0].first + size, field, words, size);
        }

        /// Appends a nested table's head and fields together, so that a
        /// failed allocation leaves neither
        void append(Head head, const Fields& fields) {
            const auto size = size_ + 1 + fields.size_;
            reserve(size);
            auto* next = data() + size_;
            next->head = head;
            std::copy_n(fields.data(), fields.size_, next + 1);
            size_ = size;
        }

        /// A flat table needs at most three words per field, for an
        /// array of structs. Leave room for parents only when the child
        /// already holds nested fields and appending it would grow this
        /// array. A vector of builders has already made room.
        [[nodiscard]] bool can_take(Head head, const Fields& child) const noexcept {
            return child.size_ > Inline && child.size_ > 3 * head.count && child.size_ > size_ &&
                   size_ + 1 + child.size_ > capacity_;
        }

        /// Takes a larger child's allocated array, putting these fields
        /// and the child's head before its fields. On growth, split the
        /// spare room between the ends for parents that set fields on
        /// either side of the child.
        void take_child(Head head, Fields&& child) {
            const auto prefix = size_ + 1;
            const auto size = prefix + child.size_;
            const auto before = child.inline_[0].first - child.spilled_.get();
            if (static_cast<std::size_t>(before) < prefix) {
                child.reallocate(2 * size, size / 2 + prefix);
            }

            auto* first = child.inline_[0].first - prefix;
            std::copy_n(data(), size_, first);
            first[size_].head = head;

            spilled_ = std::move(child.spilled_);
            inline_[0].first = first;
            capacity_ = std::exchange(child.capacity_, 0) + prefix;
            size_ = size;
            child.size_ = 0;
        }

        /// Sets the alignment of the field whose head is at `index`, a table
        /// recorded in place, which is known once its fields are
        void set_alignment(std::size_t index, Alignment alignment) noexcept {
            data()[index].head.alignment = alignment;
        }

        /// Removes the words past the first `size`, which leaves the room
        /// for them
        void truncate(std::size_t size) noexcept {
            size_ = size;
        }

        /// Makes room for `size` words, within the builder while they fit,
        /// and otherwise in the allocated array, which grows at least
        /// twofold, so that fields added a few at a time take amortized
        /// constant time
        TAFLA_ALWAYS_INLINE void reserve(std::size_t size) {
            const auto capacity = spilled_ ? capacity_ : Inline;
            if (size > capacity) [[unlikely]] {
                reallocate((std::max)(size, 2 * capacity), 0);
            }
        }

    private:
        /// Moves the fields to a new array of `capacity` words, leaving
        /// `before` words free at its start
        void reallocate(std::size_t capacity, std::size_t before) {
            // NOLINTNEXTLINE(cppcoreguidelines-avoid-c-arrays): the words are written before they're read
            auto spilled = std::make_unique_for_overwrite<Word[]>(capacity);
            auto* first = spilled.get() + before;
            if (spilled_) {
                std::copy_n(inline_[0].first, size_, first);
            } else {
                // The inline array holds every word, so there are at most
                // `Inline`, which the bound shows GCC, whose warnings
                // otherwise see a copy past the array
                std::copy_n(inline_.data(), (std::min)(size_, Inline), first);
            }
            spilled_ = std::move(spilled);
            inline_[0].first = first;
            capacity_ = capacity - before;
        }

        /// Writes a field's `words` words at `to`, which has room for them,
        /// after the `size` words already there. The new size is counted from
        /// `size`, rather than from `size_` again, which the compiler would
        /// otherwise reload, since the words written may alias it.
        TAFLA_ALWAYS_INLINE void put(Word* to, const Field& field, std::size_t words, std::size_t size) noexcept {
            to->head = field.head;
            if (words == 2) {
                to[1] = field.value;
            }
            size_ = size + words;
        }

        std::array<Word, Inline> inline_{};
        // NOLINTNEXTLINE(cppcoreguidelines-avoid-c-arrays): see the class
        std::unique_ptr<Word[]> spilled_;
        /// Words from the first in use to the end of the allocated array
        std::size_t capacity_ = 0;
        std::size_t size_ = 0;
    };

    TableFields(std::size_t fields, std::uint32_t header, bool sized, std::optional<std::uint32_t> version,
                OffsetType offset_type);
    TableFields(TableFields&& other) noexcept;
    TableFields& operator=(TableFields&& other) noexcept;
    ~TableFields();

    /// What the builder counts of the table whose fields it's recording: its
    /// own, or those of a table that it records in place
    struct Counters {
        std::uint32_t fields;
        std::uint32_t set;
        std::uint32_t length;
        Alignment alignment;
    };

    [[nodiscard]] Counters counters() const noexcept {
        return {fields_, set_, length_, alignment_};
    }

    void restore(const Counters& counters) noexcept {
        fields_ = counters.fields;
        set_ = counters.set;
        length_ = counters.length;
        alignment_ = counters.alignment;
    }

    /// Makes room, after the first of a vector's `count` items recorded
    /// `first` words, for the others' words: as many as the first's, so
    /// that items alike, which a vector of one table's items usually is,
    /// record theirs without growing the fields, but no more than twice the
    /// `least` that each records, a word for its table and for each of its
    /// fields, so that the room is never more than twice the words that the
    /// items record, as growing by doubling would leave it. Nor is it more
    /// than the others can record in the `bytes_left` that the table holds
    /// after the first: each records its table, after its `header` of
    /// offsets, and each other field, of up to two words, is one of their
    /// offsets.
    void reserve_items_like(std::size_t first, std::size_t count, std::uint64_t least, std::uint32_t header,
                            std::uint64_t bytes_left) {
        const auto others = count - 1;
        const auto like_first = detail::saturating_product(others, first);
        const auto at_most =
            detail::saturating_product(2, detail::saturating_sum(first, detail::saturating_product(others, least)));
        auto room = (std::min)(like_first, at_most - first);
        // Room whose words would each take an offset of the bytes left fits.
        // Checking that first leaves the divisions to a vector near the
        // limit, out of line: inline, they kept this function from inlining
        // into `set_vector()`.
        if (detail::saturating_product(room, width()) > bytes_left) [[unlikely]] {
            room = (std::min)(room, words_that_fit(others, header, bytes_left, width()));
        }
        if (room < SIZE_MAX - values_.size()) {
            values_.reserve(values_.size() + static_cast<std::size_t>(room));
        }
    }

    /// The most words that `items` tables recorded in place, after `header`
    /// bytes of offsets each, record in `bytes_left` bytes: a word each for
    /// their tables, and up to two for each other field, which is one of
    /// their offsets, of `width` bytes
    TAFLA_COLD static std::uint64_t words_that_fit(std::uint64_t items, std::uint64_t header, std::uint64_t bytes_left,
                                                   std::uint64_t width) noexcept {
        const auto tables = header == 0 ? items : (std::min)(items, bytes_left / header);
        return detail::saturating_sum(tables, detail::saturating_product(2, bytes_left / width));
    }

    /// Records a table of `fields` fields in place, whose header, of
    /// `header` bytes, holds only their offsets, and starts counting its
    /// fields rather than this table's
    void start_in_place(std::size_t fields, std::uint32_t header) {
        values_.push_back(Field::table(Alignment::one, static_cast<std::uint32_t>(fields), offset_type_));
        restore({static_cast<std::uint32_t>(fields), 0, header, Alignment::one});
    }

    /// The length of the header, which the constructor checked
    [[nodiscard]] std::uint32_t header_length() const noexcept {
        const auto slots = fields_ + (sized() ? 1U : 0U) + (versioned() ? 1U : 0U);
        return static_cast<std::uint32_t>(slots * offset_size(offset_type_));
    }

    /// Leaves the builder as its constructor did, without fields
    void clear() noexcept {
        set_ = 0;
        length_ = header_length();
        plain_ = true;
        alignment_ = Alignment::one;
    }

    /// A field of bytes, whose length the table's length check limits
    static Field bytes_field(Kind kind, const void* data, std::size_t length) noexcept {
        return Field::of(kind, Alignment::one, static_cast<std::uint32_t>(length), data);
    }

    /// Records an array of structs, whose bytes `check_struct_array()`
    /// checked are whole structs of `size` bytes, and whose length the table's
    /// length check limits, which makes the table `table_length` bytes long.
    /// It takes two fields, of three words: the bytes, and then their number
    /// of structs, which the table holds, rather than their size, which may
    /// be wider than 32 bits for no structs. The caller makes room for them,
    /// so that recording them doesn't throw.
    void commit_struct_array(const void* data, std::size_t length, std::size_t size, Alignment alignment,
                             std::uint32_t table_length) {
        values_.push_back(Field::of(Kind::struct_array, alignment, static_cast<std::uint32_t>(length), data));
        values_.push_back(Field::of(Kind::structs, Alignment::one, static_cast<std::uint32_t>(length / size)));
        set(table_length, alignment);
    }

    /// A field of a vector of the `count` strings that `strings` view, whose
    /// number the table's length check limits, since each takes an end
    static Field string_vector_field(const std::string_view* strings, std::size_t count) noexcept {
        return Field::of(Kind::string_vector, Alignment::one, static_cast<std::uint32_t>(count), strings);
    }

    template <class T>
    static Field array_field(const T* data, std::size_t count) noexcept {
        auto field = Field::of(Kind::array, static_cast<Alignment>(sizeof(T)), static_cast<std::uint32_t>(count), data);
        field.head.size = static_cast<std::uint8_t>(sizeof(T));
        return field;
    }

    template <class T>
    TAFLA_ALWAYS_INLINE void set_scalar(T value) {
        const auto length = check_field(sizeof(T));
        const auto bits = std::bit_cast<detail::BitsOf<T>>(value);
        commit(Field::scalar(static_cast<std::uint8_t>(sizeof(T)), bits), length);
    }

    template <class T>
    void set_array(std::span<const T> values) {
        const auto length = check_array(values.size(), sizeof(T));
        commit(array_field(values.data(), values.size()), length);
    }

    template <class T>
    void set_owned_array(std::vector<T>&& values) {
        const auto length = check_array(values.size(), sizeof(T));
        const auto& owned = own(std::move(values));
        commit(array_field(owned.data(), owned.size()), length);
    }

    /// Keeps a value until the table is written, and returns it where it's
    /// kept, which moving the builder doesn't change. It makes room for the
    /// field that holds the value first, its head and the value's bytes, so
    /// that recording the field doesn't throw, and leaves the value and the
    /// builder as they were if an allocation fails.
    template <class T>
    const T& own(T&& value) {
        values_.reserve(values_.size() + 2);
        reserve_owned(1);

        auto owned = std::make_shared<detail::OwnedValue<T>>(std::move(value));
        const T& kept = owned->value;
        owned_.push_back(std::move(owned));
        return kept;
    }

    /// Makes room for `count` more owned values, growing at least twofold,
    /// so that keeping them doesn't throw
    void reserve_owned(std::size_t count) {
        const auto size = owned_.size() + count;
        if (size > owned_.capacity()) {
            owned_.reserve((std::max)(size, 2 * owned_.capacity()));
        }
    }

    /// Removes the fields and owned values recorded past the first `values`
    /// and `owned`, which leaves the builder as it was before a call that
    /// failed partway
    void truncate(std::size_t values, std::size_t owned) noexcept {
        values_.truncate(values);
        owned_.erase(owned_.begin() + static_cast<std::ptrdiff_t>(owned), owned_.end());
    }

    /// The offset size, the width of offsets, counts and lengths: 2 to the
    /// power of the offset type's enumerator, a shift, where `offset_size()`
    /// compiled to two compare-and-select pairs in each setter
    [[nodiscard]] std::uint64_t width() const noexcept {
        static_assert(std::to_underlying(OffsetType::uint8) == 0 && std::to_underlying(OffsetType::uint16) == 1 &&
                      std::to_underlying(OffsetType::uint32) == 2);
        return std::uint64_t{1} << std::to_underlying(offset_type_);
    }

    /// The table's length with an array of `count` elements of `size` bytes,
    /// padded so that they're aligned to their size
    [[nodiscard]] std::uint32_t check_array(std::size_t count, std::size_t size) const {
        const auto elements = detail::saturating_product(count, size);
        return check_field(detail::array_bytes(length_, width(), elements, static_cast<Alignment>(size)));
    }

    [[nodiscard]] std::uint32_t check_struct_array(std::size_t length, std::size_t size, Alignment alignment) const {
        if (size == 0 || length % size != 0) [[unlikely]] {
            throw_not_whole_structs(length, size);
        }

        return check_field(detail::array_bytes(length_, width(), length, alignment));
    }

    /// The table's length with a field of `byte_length` bytes, its padding
    /// included, which checking here, rather than when writing the table,
    /// reports a field too long for the layout from its own setter and leaves
    /// the builder as it was. Every offset, count, length and item end is at
    /// most the table's length, so that's the one value to check. It's
    /// inlined into each setter, with its errors thrown from cold functions,
    /// as is recording the field, which made building the 200 small tables of
    /// the benchmarks' vector of nested tables 22% faster than calls did.
    [[nodiscard]] TAFLA_ALWAYS_INLINE std::uint32_t check_field(std::uint64_t byte_length) const {
        if (set_ == fields_) [[unlikely]] {
            throw_too_many_fields(fields_);
        }

        const auto length = detail::saturating_sum(length_, byte_length);
        if (length > max_length_) [[unlikely]] {
            throw_too_long(set_, length, offset_type_);
        }
        return static_cast<std::uint32_t>(length);
    }

    /// Throws the error of `check_field()` that `throw_too_long()` doesn't
    [[noreturn]] TAFLA_COLD static void throw_too_many_fields(std::size_t fields) {
        throw BuildError::too_many_fields(fields);
    }

    [[noreturn]] TAFLA_COLD static void throw_not_whole_structs(std::size_t length, std::size_t size) {
        throw BuildError::not_whole_structs(length, size);
    }

    /// Records a field of the table, which makes it `length` bytes long
    TAFLA_ALWAYS_INLINE void commit(const Field& field, std::uint32_t length) {
        if (!values_.push_back_in_room(field)) [[unlikely]] {
            commit_spilled(field, length);
            return;
        }
        set(length, field.head.alignment);
    }

    /// Records a field for which the fields' array has no room, which happens
    /// once each time that it grows. The setter calls it last, as a tail
    /// call, so that it calls no other function that returns, and needs no
    /// stack frame beyond its frame pointer.
    TAFLA_COLD void commit_spilled(Field field, std::uint32_t length) {
        values_.push_back_spilled(field);
        set(length, field.head.alignment);
    }

    /// Counts a field of the table, which makes it `length` bytes long and
    /// needs `alignment` from its start
    TAFLA_ALWAYS_INLINE void set(std::uint32_t length, Alignment alignment) noexcept {
        ++set_;
        length_ = length;
        // A field aligned to one never raises the table's alignment, and a
        // scalar's or a string's setter, where that's known, then neither
        // loads nor stores it
        if (alignment != Alignment::one) {
            alignment_ = (std::max)(alignment_, alignment);
        }
    }

    void check_complete() const {
        if (set_ != fields_) [[unlikely]] {
            throw_incomplete(set_, fields_);
        }
    }

    [[noreturn]] TAFLA_COLD static void throw_incomplete(std::size_t set, std::size_t fields) {
        throw BuildError::incomplete(set, fields);
    }

    /// The bits of `header_`: the table's length and its version
    static constexpr std::uint8_t kSized = 1;
    static constexpr std::uint8_t kVersioned = 2;

    [[nodiscard]] bool sized() const noexcept {
        return (header_ & kSized) != 0;
    }

    [[nodiscard]] bool versioned() const noexcept {
        return (header_ & kVersioned) != 0;
    }

    /// Whether the table is written in place in the table that nests it:
    /// without a header, whatever its offset type
    [[nodiscard]] bool headerless() const noexcept {
        return header_ == 0;
    }

    /// Sets either overload's table without moving its builder again
    void set_nested(NestedTable& table, Alignment alignment);

    /// Takes the child's fields and keeps the larger array of owners.
    /// Reserve before taking the fields so that either allocation may fail.
    void take_child(TableFields& child, Head head) {
        const bool take_owners = child.owned_.size() > owned_.size();
        if (take_owners) {
            child.reserve_owned(owned_.size());
        } else {
            reserve_owned(child.owned_.size());
        }
        values_.take_child(head, std::move(child.values_));

        // Fields point into their values, so the child's owners may be in
        // any order. Keep the parent's at the front for a fill that throws.
        // The caller appends the remaining owners, now in the smaller array.
        if (take_owners) {
            std::ranges::swap_ranges(owned_, child.owned_);
            owned_.swap(child.owned_);
        }
    }

    /// Records a nested table, as a field or a vector's item: a builder
    /// written in place with its fields, whose owned values it takes or
    /// shares, and anything else as its bytes, which it keeps until the table
    /// is written
    void append_nested(NestedTable&& table, Alignment alignment);

    /// Records a vector of `items`, which are complete, as a field that
    /// makes the table `length` bytes, with its items at multiples of
    /// `alignment`. `recorded` is the number of words that the vector and
    /// its items record. Inlined, so that the vector without an alignment
    /// is recorded by the code that recorded it before there was one.
    TAFLA_ALWAYS_INLINE void record_vector(std::vector<NestedTable>& items, std::size_t recorded, std::uint32_t length,
                                           Alignment alignment);

    /// A table, or a vector of tables, whose fields or items `write_fields()`
    /// is writing. `Parent` is what the writer's `start_table()` returns:
    /// a `WriterParent` in a walk of tables of one offset type, and a
    /// `WriterParentWithOffsetType` in a walk of tables of several, which
    /// is also the walk of vectors of aligned items.
    template <class Parent>
    struct Level {
        /// What a level holds: a table's fields, or a vector's items
        enum class Holds : std::uint32_t { fields, items };

        /// The level already holds `VectorPosition`'s count. Keeping
        /// just the position leaves room for the alignment alongside it
        /// in the space of a `WriterParent`.
        struct VectorItems {
            std::size_t position;
            Alignment alignment;
        };

        /// The level of a table of `fields` fields, which started in the
        /// table that `parent` holds
        static Level table(Parent parent, std::uint32_t fields) noexcept {
            Level level;
            level.parent = parent;
            level.count = fields;
            level.next = 0;
            level.holds = Holds::fields;
            return level;
        }

        /// The level of a vector at `vector`, whose count came from the
        /// 32-bit count in its head
        static Level vector_of(VectorPosition vector, Alignment alignment = Alignment::one) noexcept {
            Level level;
            level.vector = {vector.position_, alignment};
            level.count = static_cast<std::uint32_t>(vector.count_);
            level.next = 0;
            level.holds = Holds::items;
            return level;
        }

        // The factories initialize only the levels that the walk uses.
        // Default initializers would write every slot of the inline stack.
        union {
            /// The table that a table was started in, where it ends
            Parent parent;
            VectorItems vector;
        };
        /// The number of fields or items, from `fields_` or `Head::count`
        std::uint32_t count;
        /// The field or item to write next
        std::uint32_t next;
        Holds holds;
    };

    /// The levels that `write_fields()` is within, outside the one that it's
    /// writing: the first `Inline` within it, and any deeper in a vector,
    /// which it allocates only for them
    template <class Parent>
    class Levels {
    public:
        using Level = TableFields::Level<Parent>;

        static constexpr std::size_t Inline = 16;

        [[nodiscard]] bool empty() const noexcept {
            return size_ == 0;
        }

        void push(const Level& level) {
            if (size_ < Inline) [[likely]] {
                inline_[size_] = level;
            } else {
                spilled_.push_back(level);
            }
            ++size_;
        }

        Level pop() noexcept {
            --size_;
            if (size_ < Inline) [[likely]] {
                return inline_[size_];
            }

            const Level level = spilled_.back();
            spilled_.pop_back();
            return level;
        }

    private:
        std::array<Level, Inline> inline_;
        std::vector<Level> spilled_;
        std::size_t size_ = 0;
    };

    /// The writer of `to_bytes()`, which skips a `TableWriter`'s checks of
    /// its room, indexes and items, since the setters checked each field as
    /// they recorded it, and counted the table's length
    using Writer = BasicTableWriter<false>;

    /// The version that the writer writes in the header, if the table has
    /// one. The constructor checked the header and the version, and each
    /// setter its field and the table's length, so the writer doesn't check
    /// them again.
    [[nodiscard]] std::optional<std::uint32_t> header_version() const noexcept {
        std::optional<std::uint32_t> version;
        if (versioned()) {
            version = version_;
        }
        return version;
    }

    /// Writes a table whose tables recorded in place all have its offset
    /// type, `Type`, through a writer of it, into which `write_fields()` is
    /// inlined
    template <OffsetType Type>
    Bytes write_table() const {
        Writer writer(length_, fields_, sized(), header_version(), Type);
        write_fields<WriterParent>(writer);
        return writer.finish();
    }

    /// Writes a table in which a table recorded in place has another offset
    /// type, through a writer that changes its offset type with each, or in
    /// which a vector's items are aligned
    Bytes write_mixed_table() const {
        Writer writer(length_, fields_, sized(), header_version(), offset_type_);
        write_fields<WriterParentWithOffsetType>(writer);
        return writer.finish();
    }

    /// Starts a table recorded in place, whose head is `head`: with the
    /// writer's offset type in a walk of tables of one, and with its own
    /// otherwise
    template <class Parent>
    TAFLA_ALWAYS_INLINE static Parent start_table(Writer& writer, const Head& head) noexcept {
        if constexpr (std::same_as<Parent, WriterParent>) {
            return writer.start_table(head.count);
        } else {
            return writer.start_table(head.count, head.offset_type);
        }
    }

    /// Starts a nonempty vector. The walk of tables of one offset
    /// type only writes vectors of unaligned items.
    template <class Parent>
    TAFLA_ALWAYS_INLINE static Level<Parent> start_vector(Writer& writer, std::size_t index,
                                                          const Head& head) noexcept {
        if constexpr (std::same_as<Parent, WriterParent>) {
            return Level<Parent>::vector_of(writer.set_vector(index, head.count));
        } else {
            const auto vector = head.alignment == Alignment::one ? writer.set_vector(index, head.count)
                                                                 : writer.set_vector(index, head.count, head.alignment);

            return Level<Parent>::vector_of(vector, head.alignment);
        }
    }

    /// Writes the end of the item just written, including any padding
    /// that aligns the next item
    template <class Parent>
    TAFLA_ALWAYS_INLINE static void end_item(Writer& writer, const Level<Parent>& level) noexcept {
        const VectorPosition vector(level.vector.position, level.count);
        const auto item = level.next - 1;
        if constexpr (std::same_as<Parent, WriterParent>) {
            writer.set_item_end(vector, item);
        } else {
            // An alignment of one adds no padding, so this walk needs
            // no separate case for unaligned items.
            writer.set_item_end(vector, item, level.vector.alignment);
        }
    }

    /// Writes the fields that were set, and the tables written in place in
    /// them, in the order that `values_` holds them, as the fields of the
    /// table that `writer` is writing.
    ///
    /// It walks the tables nested in place with a stack of its own, rather
    /// than by recursing, so that it's inlined into `write_table()`, whose
    /// writer nothing else sees. A call that took the writer's address would
    /// leave the writer's position in memory, where it's reloaded after each
    /// byte written, since the byte may alias it. A profile of the recursive
    /// walk that it replaces, of the benchmarks' vector of 100 nested tables,
    /// found the most time spent on checks of a position just reloaded.
    ///
    /// `write_table()` is a copy of the walk for each offset type, in which
    /// the offset size and the store of each slot are constants. In a single
    /// walk that read them from the writer, every slot's store branched on
    /// the offset type, and Clang, short of registers, kept the writer's
    /// position on the stack, loading it 47 times; in each copy it stays in a
    /// register. Only a table that records tables of another offset type in
    /// place, or a vector of aligned items, takes that single walk, in
    /// `write_mixed_table()`, whose `Parent` holds the offset type that each
    /// table's end restores, and which applies each vector's alignment.
    template <class Parent>
    TAFLA_ALWAYS_INLINE void write_fields(Writer& writer) const;

    /// Writes field `index`, of a kind that nests no table in place, whose
    /// head is `head`, and whose value, if it has one, `words` points to and
    /// then past
    TAFLA_ALWAYS_INLINE static void write_field(Writer& writer, std::size_t index, const Head& head,
                                                const Word*& words) noexcept;

    /// Writes an array's elements, from `data`, after its count, little-endian
    TAFLA_ALWAYS_INLINE static void write_elements(Writer& writer, const Head& head, const void* data) noexcept;

    /// The fields that were set, and the fields of the tables nested in place
    /// in them
    Fields values_;
    /// The values that the builder owns, which its fields point into. Builders
    /// nested in place share them, so that a builder nested by reference may
    /// be destroyed before its parent is written.
    std::vector<std::shared_ptr<const detail::Owned>> owned_;
    /// The number of fields that the table holds, which a header of `uint32`
    /// offsets limits to fewer than 2^30
    std::uint32_t fields_;
    /// The number of fields set so far
    std::uint32_t set_ = 0;
    /// The table's length so far, which is where the next field goes
    std::uint32_t length_;
    std::uint32_t version_;
    /// What the header holds before the offsets, `kSized` and `kVersioned`,
    /// in one byte rather than a bool each, which leaves one for
    /// `plain_` without growing a builder, and which moving a
    /// builder copies at once. As bit-fields of a byte, which a move copies
    /// one by one, building the tables of `to_bytes()`'s walk took 1.8% more
    /// instructions.
    std::uint8_t header_;
    /// Whether every table recorded in place has this table's offset type,
    /// and no vector's items are aligned, so that `to_bytes()` writes them
    /// all through the walk of that type. It has a byte of its own, so that
    /// `append_nested()` updates it without masking the header's flags. A
    /// setter that fails after recording another table leaves it unset,
    /// which only chooses the walk that writes any table.
    bool plain_ = true;
    OffsetType offset_type_;
    Alignment alignment_ = Alignment::one;
    /// The longest table that the offset type addresses, `max_value()` of
    /// it, which each setter checks the table's length against with one load
    /// of it, where computing it took two compare-and-select pairs. It takes
    /// the room that the builder's alignment left after the fields above.
    std::uint32_t max_length_;
};

}  // namespace detail

/// Builds a table, which a `TableReader` reads back.
///
/// A table is a header with one offset per field, after the table's total
/// length and version when its layout has them, followed by the fields in
/// the order they're set. Arrays, strings and vectors start with their
/// count, and a vector then holds the end of each item. Arrays of scalars
/// and of structs are padded so their elements are aligned from the start of
/// the table. Fields are read back by index with `TableReader::root_offset()`,
/// or `TableReader::field_offset()` for a table nested in another.
///
/// Setting a field records it, and `to_bytes()` then writes every field
/// through a `TableWriter`, into bytes of the table's exact length. Tables
/// nested from their builders are written by the same writer, straight into
/// this one, when they have no header. Their fields are recorded among this
/// table's when they're nested. A builder records its
/// first few fields within itself, so that a small table, nested or not,
/// allocates nothing until it's written.
///
/// A setter that takes a `std::span` or a `std::string_view` borrows its
/// value, which must outlive the builder's last `to_bytes()`, as a view
/// would. One that takes a `std::vector`, a `std::string`, a `Bytes` or a
/// builder by rvalue reference owns it. A call with a temporary of another
/// container, such as a `std::array` returned by value, doesn't compile,
/// since the builder would view it after it's destroyed. A builder nested by
/// `const` reference is recorded as it is when it's nested, as
/// `set_table()` describes, so it needn't outlive this one.
///
/// A setter throws a `BuildError`, and leaves the builder as it was, when the
/// table already holds all its fields or the field would make it too long
/// for the layout's offset type: longer than 255 bytes, 64 KiB or 4 GiB.
class TableBuilder : private detail::TableFields {
public:
    /// Starts a table of `fields` fields in `layout`, which its readers must
    /// use too, with the layout's version in its header when it has one.
    ///
    /// Throws a `BuildError` if the layout's version doesn't fit in its
    /// offset type, or the header alone is too long for it.
    template <bool Versioned>
    TableBuilder(std::size_t fields, TableLayout<Versioned> layout)
        : TableFields(fields, detail::checked_header(fields, layout), layout.is_sized(), detail::header_version(layout),
                      layout.offset_type()) {}

    /// Moves `other`'s fields and what it owns, and leaves it as a builder
    /// that was just started, with its layout and number of fields, which
    /// throws a `BuildError` until every field is set again
    TableBuilder(TableBuilder&& other) noexcept = default;
    TableBuilder& operator=(TableBuilder&& other) noexcept = default;
    TableBuilder(const TableBuilder&) = delete;
    TableBuilder& operator=(const TableBuilder&) = delete;
    ~TableBuilder() = default;

    /// Writes the table, at its exact size.
    ///
    /// Throws a `BuildError` if fewer fields were set than the table holds.
    [[nodiscard]] Bytes to_bytes() const {
        check_complete();

        if (!plain_) {
            return write_mixed_table();
        }

        // Through a writer of each offset type, as `write_fields()` describes
        switch (offset_type_) {
            case OffsetType::uint8:
                return write_table<OffsetType::uint8>();
            case OffsetType::uint16:
                return write_table<OffsetType::uint16>();
            case OffsetType::uint32:
                break;
        }
        return write_table<OffsetType::uint32>();
    }

    /// The table's byte length with the fields set so far
    [[nodiscard]] std::size_t byte_length() const noexcept {
        return length_;
    }

    /// The largest alignment that a field needs from the table's start,
    /// which `set_table()` pads it to when it's nested from its builder
    [[nodiscard]] Alignment alignment() const noexcept {
        return alignment_;
    }

    /// The fields of a table that the builder records in place, as one of
    /// its own fields or an item of a vector, which `set_table(fields, fill)`
    /// and `set_vector(count, fields, fill)` give to the function that sets
    /// them. Its setters are the builder's, taking the same values and
    /// throwing the same errors, and record each field among the builder's
    /// own, so the table needs no builder of its own and its fields are never
    /// copied. It's valid only within that function.
    using Item = detail::TableFields;

    // The setters, which `detail::TableFields` describes
    using TableFields::set_absent;
    using TableFields::set_bool_array;
    using TableFields::set_float16;
    using TableFields::set_float16_array;
    using TableFields::set_float32;
    using TableFields::set_float32_array;
    using TableFields::set_float64;
    using TableFields::set_float64_array;
    using TableFields::set_int16;
    using TableFields::set_int16_array;
    using TableFields::set_int32;
    using TableFields::set_int32_array;
    using TableFields::set_int64;
    using TableFields::set_int64_array;
    using TableFields::set_int8;
    using TableFields::set_int8_array;
    using TableFields::set_string;
    using TableFields::set_string_vector;
    using TableFields::set_struct;
    using TableFields::set_struct_array;
    using TableFields::set_table;
    using TableFields::set_uint16;
    using TableFields::set_uint16_array;
    using TableFields::set_uint32;
    using TableFields::set_uint32_array;
    using TableFields::set_uint64;
    using TableFields::set_uint64_array;
    using TableFields::set_uint8;
    using TableFields::set_uint8_array;
    using TableFields::set_vector;

private:
    // Nested builders' fields and what they own are read through their base
    friend class NestedTable;
    friend class detail::TableFields;
};

/// A table to nest with `TableBuilder::set_table()` or in
/// `TableBuilder::set_vector()`: a builder or bytes, which it borrows from a
/// `const` reference or span and owns from an rvalue. A temporary that it
/// can't own, such as a `const Bytes` or a `std::array` returned by value,
/// doesn't convert to one.
///
/// A headerless builder of any offset type is written straight into its
/// parent, which records its fields and takes or shares what it
/// owns. Other builders are written into their own bytes when they're
/// nested, and bytes are copied when the parent is written.
class NestedTable {
public:
    // NOLINTBEGIN(google-explicit-constructor): each converts as an argument
    NestedTable(TableBuilder&& builder) : table_(std::move(builder)) {}

    NestedTable(const TableBuilder& builder) noexcept : table_(&builder) {}

    NestedTable(std::span<const std::uint8_t> bytes) noexcept : table_(bytes) {}

    NestedTable(const std::vector<std::uint8_t>& bytes) noexcept : table_(std::span<const std::uint8_t>(bytes)) {}

    NestedTable(const Bytes& bytes) noexcept : table_(bytes.span()) {}

    NestedTable(std::vector<std::uint8_t>&& bytes) noexcept : table_(std::move(bytes)) {}

    NestedTable(Bytes&& bytes) noexcept : table_(std::move(bytes)) {}

    NestedTable(const TableBuilder&& builder) = delete;

    template <detail::Temporary Range>
    NestedTable(Range&& bytes) = delete;
    // NOLINTEND(google-explicit-constructor)

private:
    friend class detail::TableFields;

    [[nodiscard]] const TableBuilder* builder() const noexcept {
        if (const auto* borrowed = std::get_if<const TableBuilder*>(&table_)) {
            return *borrowed;
        }
        return std::get_if<TableBuilder>(&table_);
    }

    /// The bytes of a table nested as bytes, which a builder has none of
    [[nodiscard]] std::span<const std::uint8_t> bytes() const noexcept {
        if (const auto* borrowed = std::get_if<std::span<const std::uint8_t>>(&table_)) {
            return *borrowed;
        }
        if (const auto* owned = std::get_if<Bytes>(&table_)) {
            return owned->span();
        }
        if (const auto* owned = std::get_if<std::vector<std::uint8_t>>(&table_)) {
            return *owned;
        }
        return {};
    }

    [[nodiscard]] std::size_t byte_length() const noexcept {
        const auto* table = builder();
        return table != nullptr ? table->length_ : bytes().size();
    }

    [[nodiscard]] Alignment default_alignment() const noexcept {
        const auto* table = builder();
        return table != nullptr ? table->alignment_ : Alignment::four;
    }

    void check_complete() const {
        if (const auto* table = builder()) {
            table->check_complete();
        }
    }

    /// Recording a table adds its head and its fields' words when it's
    /// written in place, and otherwise its head and the view of its bytes
    [[nodiscard]] std::size_t recorded_words() const noexcept {
        const auto* table = builder();
        return table != nullptr && table->headerless() ? 1 + table->values_.size() : 2;
    }

    std::variant<const TableBuilder*, TableBuilder, std::span<const std::uint8_t>, Bytes, std::vector<std::uint8_t>>
        table_;
};

// When vector items contain a nested table, Clang can otherwise leave
// a call to set_table in the code that fills each item.
template <std::invocable<detail::TableFields&> Fill>
TAFLA_ALWAYS_INLINE void detail::TableFields::set_table(std::size_t fields, Fill&& fill) {
    if (set_ == fields_) [[unlikely]] {
        throw_too_many_fields(fields_);
    }
    const auto header = detail::header_length(fields, false, false, offset_type_);

    const auto values = values_.size();
    const auto owned = owned_.size();
    const auto parent = counters();
    try {
        start_in_place(fields, header);
        std::invoke(fill, *this);
        check_complete();

        // Padded from this table's length, as a nested builder is
        const auto table = counters();
        restore(parent);
        const std::uint64_t padding = detail::padding<std::uint64_t>(length_, table.alignment);
        const auto length = check_field(padding + table.length);

        // start_in_place() already recorded an alignment of one.
        if (table.alignment != Alignment::one) {
            values_.set_alignment(values, table.alignment);
        }
        set(length, table.alignment);
    } catch (...) {
        restore(parent);
        truncate(values, owned);
        throw;
    }
}

template <std::invocable<std::size_t, detail::TableFields&> Fill>
void detail::TableFields::set_vector(std::size_t count, std::size_t fields, Fill&& fill) {
    // The count and the items' ends, which fail before any item is recorded,
    // and the most bytes that the vector may take
    const auto slots = detail::vector_bytes(count, width());
    static_cast<void>(check_field(slots));
    const std::uint64_t limit = max_length_ - length_;
    const auto header = detail::header_length(fields, false, false, offset_type_);

    const auto values = values_.size();
    const auto owned = owned_.size();
    const auto parent = counters();
    try {
        // Room for the vector and the words that its first item records, a
        // word for its table and up to two for each of its fields, which
        // sets every one, and then for the others as many as the first
        // recorded, but no more than twice the fewest, a word for each
        // field, that each can record
        const auto first = detail::saturating_sum(detail::saturating_product(2, fields), 1);
        if (first < SIZE_MAX - values - 1) {
            values_.reserve(values + 1 + static_cast<std::size_t>(first));
        }
        const auto least = detail::saturating_sum(fields, 1);
        values_.push_back(Field::of(Kind::vector, Alignment::one, static_cast<std::uint32_t>(count)));

        std::uint64_t bytes = slots;
        for (std::size_t index = 0; index < count; ++index) {
            start_in_place(fields, header);
            std::invoke(fill, index, *this);
            check_complete();

            // The item that makes the vector too long throws, and the catch
            // below removes what the items recorded. The first item that fits
            // reserves room for the others. Clang peels the first item off the
            // loop, which leaves the others one comparison. With a threshold
            // that only the first item passed in the loop, it didn't, and the
            // deep tree that `tafla_builders` timed, of vectors of 2 items,
            // took 3% longer. GCC 15 doesn't peel it, and compares each
            // item's index too, but peeling it by hand made GCC's trees 3-7%
            // slower, by inlining `fill` twice, and its vectors no faster.
            bytes = detail::saturating_sum(bytes, length_);
            if (bytes > limit) [[unlikely]] {
                throw_too_long(parent.set, detail::saturating_sum(parent.length, bytes), offset_type_);
            }
            if (index == 0) {
                reserve_items_like(values_.size() - values - 1, count, least, header, limit - bytes);
            }
        }

        // Each item starts its own counters. Restore the parent's once.
        restore(parent);
        set(static_cast<std::uint32_t>(length_ + bytes), Alignment::one);
    } catch (...) {
        restore(parent);
        truncate(values, owned);
        throw;
    }
}

inline detail::TableFields::TableFields(std::size_t fields, std::uint32_t header, bool sized,
                                        std::optional<std::uint32_t> version, OffsetType offset_type)
    // The header holds an offset of at least a byte per field
    : fields_(static_cast<std::uint32_t>(fields)),
      length_(header),
      version_(version.value_or(0)),
      header_(static_cast<std::uint8_t>((sized ? kSized : 0) | (version.has_value() ? kVersioned : 0))),
      offset_type_(offset_type),
      max_length_(max_value(offset_type)) {
    // Room for two words for each field of a table of up to a few hundred,
    // which a table of more grows from as they're set, rather than for
    // every field that a header can hold, up to 2^30, whatever is set. Two
    // words, as a string or an 8-byte scalar takes, since a word each made
    // a table of 100 strings grow at its 51st. A table of no more fields
    // than the builder holds words reserves nothing, so that one of small
    // scalars allocates only its table.
    constexpr std::size_t reserved = 256;
    if (fields > Fields::Inline) {
        values_.reserve(2 * (std::min)(fields, reserved));
    }
}

inline detail::TableFields::TableFields(TableFields&& other) noexcept
    : values_(std::move(other.values_)),
      owned_(std::move(other.owned_)),
      fields_(other.fields_),
      set_(other.set_),
      length_(other.length_),
      version_(other.version_),
      header_(other.header_),
      plain_(other.plain_),
      offset_type_(other.offset_type_),
      alignment_(other.alignment_),
      max_length_(other.max_length_) {
    other.owned_.clear();
    other.clear();
}

inline detail::TableFields& detail::TableFields::operator=(TableFields&& other) noexcept {
    if (this != &other) {
        values_ = std::move(other.values_);
        owned_ = std::move(other.owned_);
        fields_ = other.fields_;
        set_ = other.set_;
        length_ = other.length_;
        version_ = other.version_;
        header_ = other.header_;
        plain_ = other.plain_;
        offset_type_ = other.offset_type_;
        alignment_ = other.alignment_;
        max_length_ = other.max_length_;
        other.owned_.clear();
        other.clear();
    }
    return *this;
}

inline detail::TableFields::~TableFields() = default;

inline void detail::TableFields::set_table(NestedTable table) {
    set_nested(table, table.default_alignment());
}

inline void detail::TableFields::set_table(NestedTable table, Alignment alignment) {
    set_nested(table, alignment);
}

inline void detail::TableFields::set_nested(NestedTable& table, Alignment alignment) {
    table.check_complete();

    // Padded from the table's length, unlike an array, since it has no count
    const std::uint64_t padding = detail::padding<std::uint64_t>(length_, alignment);
    const auto length = check_field(padding + table.byte_length());

    append_nested(std::move(table), alignment);
    set(length, alignment);
}

inline void detail::TableFields::set_vector(std::vector<NestedTable> items) {
    std::uint64_t nested_bytes = 0;
    std::size_t recorded = 1;
    for (const auto& item : items) {
        item.check_complete();
        nested_bytes = detail::saturating_sum(nested_bytes, item.byte_length());
        recorded += item.recorded_words();
    }

    const auto slots = detail::vector_bytes(items.size(), width());
    const auto length = check_field(detail::saturating_sum(slots, nested_bytes));

    record_vector(items, recorded, length, Alignment::one);
}

inline void detail::TableFields::set_vector(std::vector<NestedTable> items, Alignment alignment) {
    // The count and the ends, and then each item after its padding, as
    // `TableSizer` counts them. The writer pads the first item before the
    // count instead, which is the same number of bytes.
    auto bytes = detail::vector_bytes(items.size(), width());
    std::size_t recorded = 1;
    for (const auto& item : items) {
        item.check_complete();
        bytes = detail::saturating_sum(bytes, detail::padding(length_ + bytes, alignment));
        bytes = detail::saturating_sum(bytes, item.byte_length());
        recorded += item.recorded_words();
    }
    const auto length = check_field(bytes);

    record_vector(items, recorded, length, alignment);
    plain_ &= alignment == Alignment::one;
}

inline void detail::TableFields::record_vector(std::vector<NestedTable>& items, std::size_t recorded,
                                               std::uint32_t length, Alignment alignment) {
    // Each item may allocate, or write a builder with a header, so the
    // items recorded before one that fails are removed
    const auto values = values_.size();
    const auto owned = owned_.size();
    values_.reserve(values + recorded);
    values_.push_back(Field::of(Kind::vector, alignment, static_cast<std::uint32_t>(items.size())));
    try {
        for (auto& item : items) {
            append_nested(std::move(item), Alignment::one);
        }
    } catch (...) {
        truncate(values, owned);
        throw;
    }
    set(length, alignment);
}

inline void detail::TableFields::append_nested(NestedTable&& table, Alignment alignment) {
    // Make room for the owners before committing the fields.
    if (auto* child = std::get_if<TableBuilder>(&table.table_); child != nullptr && child->headerless()) {
        const auto head = Field::table(alignment, child->fields_, child->offset_type_).head;
        if (values_.can_take(head, child->values_)) [[unlikely]] {
            take_child(*child, head);
        } else {
            reserve_owned(child->owned_.size());
            values_.append(head, child->values_);
        }
        plain_ &= child->plain_ && child->offset_type_ == offset_type_;
        if (!child->owned_.empty()) {
            owned_.append_range(child->owned_ | std::views::as_rvalue);
        }
        return;
    }

    if (const auto* const* borrowed = std::get_if<const TableBuilder*>(&table.table_);
        borrowed != nullptr && (*borrowed)->headerless()) {
        const auto& child = **borrowed;
        reserve_owned(child.owned_.size());
        values_.append(Field::table(alignment, child.fields_, child.offset_type_).head, child.values_);
        plain_ &= child.plain_ && child.offset_type_ == offset_type_;
        if (!child.owned_.empty()) {
            owned_.append_range(child.owned_);
        }
        return;
    }

    // Builders with a header are written into bytes of their own, and
    // bytes that the table owns are kept by this builder
    std::span<const std::uint8_t> bytes;
    if (const auto* builder = table.builder()) {
        bytes = own(builder->to_bytes()).span();
    } else if (auto* owned_bytes = std::get_if<Bytes>(&table.table_)) {
        bytes = own(std::move(*owned_bytes)).span();
    } else if (auto* owned_vector = std::get_if<std::vector<std::uint8_t>>(&table.table_)) {
        bytes = own(std::move(*owned_vector));
    } else {
        bytes = table.bytes();
    }
    values_.push_back(Field::of(Kind::table_bytes, alignment, static_cast<std::uint32_t>(bytes.size()), bytes.data()));
}

template <class Parent>
TAFLA_ALWAYS_INLINE void detail::TableFields::write_fields(Writer& writer) const {
    using ParentLevel = Level<Parent>;

    const Word* words = values_.data();
    Levels<Parent> outer;
    auto level = ParentLevel::table({}, fields_);

    for (;;) {
        // A table or vector that's written ends, and the walk goes on in the
        // level that holds it, after the end of the item that it may be
        if (level.next == level.count) {
            if (outer.empty()) {
                return;
            }

            if (level.holds == ParentLevel::Holds::fields) {
                writer.end_table(level.parent);
            }
            level = outer.pop();
            if (level.holds == ParentLevel::Holds::items) {
                end_item(writer, level);
            }
            continue;
        }

        const Head head = (words++)->head;
        const std::size_t index = level.next++;
        if (level.holds == ParentLevel::Holds::items) {
            if (head.kind == Kind::table) {
                outer.push(level);
                level = ParentLevel::table(start_table<Parent>(writer, head), head.count);
            } else {
                writer.copy_table({static_cast<const std::uint8_t*>((words++)->data), head.count});
                end_item(writer, level);
            }
            continue;
        }

        switch (head.kind) {
            case Kind::table:
                writer.set_table(index, head.alignment);
                outer.push(level);
                level = ParentLevel::table(start_table<Parent>(writer, head), head.count);
                break;
            case Kind::vector:
                // An empty vector is just its count. No padding or level
                // is needed, even for a vector of aligned items.
                if (head.count == 0) {
                    static_cast<void>(writer.set_vector(index, 0));
                    break;
                }

                outer.push(level);
                level = start_vector<Parent>(writer, index, head);
                break;
            case Kind::struct_array: {
                // Its bytes, and then its number of structs
                const void* data = (words++)->data;
                const std::uint32_t structs = (words++)->head.count;
                writer.start_array(index, structs, head.alignment);
                writer.push(data, head.count);
                break;
            }
            default:
                write_field(writer, index, head, words);
                break;
        }
    }
}

TAFLA_ALWAYS_INLINE void detail::TableFields::write_field(Writer& writer, std::size_t index, const Head& head,
                                                          const Word*& words) noexcept {
    switch (head.kind) {
        case Kind::scalar:
            writer.set_offset(index);
            switch (head.size) {
                case 1:
                    writer.push_scalar(static_cast<std::uint8_t>(head.count));
                    return;
                case 2:
                    writer.push_scalar(static_cast<std::uint16_t>(head.count));
                    return;
                case 4:
                    writer.push_scalar(head.count);
                    return;
                default:
                    writer.push_scalar((words++)->bits);
                    return;
            }
        case Kind::array:
            writer.start_array(index, head.count, head.alignment);
            write_elements(writer, head, (words++)->data);
            return;
        case Kind::string:
            writer.set_string(index, {static_cast<const char*>((words++)->data), head.count});
            return;
        case Kind::structure:
            writer.set_struct(index, {static_cast<const std::uint8_t*>((words++)->data), head.count});
            return;
        case Kind::table_bytes:
            writer.set_table(index, head.alignment);
            writer.copy_table({static_cast<const std::uint8_t*>((words++)->data), head.count});
            return;
        case Kind::string_vector:
            writer.set_string_vector(index, {static_cast<const std::string_view*>((words++)->data), head.count});
            return;
        case Kind::absent:
            writer.set_absent(index);
            return;
        case Kind::table:
        case Kind::vector:
        case Kind::struct_array:
        case Kind::structs:
            // `write_fields()` writes them, with the tables they nest and the
            // fields that follow them
            return;
    }
}

TAFLA_ALWAYS_INLINE void detail::TableFields::write_elements(Writer& writer, const Head& head,
                                                             const void* data) noexcept {
    const std::size_t byte_length = std::size_t{head.count} * head.size;

    // Elements of a byte are copied as they are, bools among them, as
    // `BasicTableWriter::set_bool_array()` copies them
    if (detail::kHostOrder || head.size == 1) {
        writer.push(data, byte_length);
        return;
    }

    switch (head.size) {
        case 2:
            writer.push_elements(static_cast<const std::uint16_t*>(data), head.count);
            return;
        case 4:
            writer.push_elements(static_cast<const std::uint32_t*>(data), head.count);
            return;
        default:
            writer.push_elements(static_cast<const std::uint64_t*>(data), head.count);
            return;
    }
}

}  // namespace tafla

#endif
