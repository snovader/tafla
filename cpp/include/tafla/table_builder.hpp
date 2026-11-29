// Builds a table from its fields, set one after another.

#ifndef TAFLA_TABLE_BUILDER_HPP
#define TAFLA_TABLE_BUILDER_HPP

#include <algorithm>
#include <array>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <initializer_list>
#include <memory>
#include <optional>
#include <ranges>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <variant>
#include <vector>

#include "bytes.hpp"
#include "element.hpp"
#include "errors.hpp"
#include "layout.hpp"
#include "table_length.hpp"
#include "table_writer.hpp"

namespace tafla {

class NestedTable;

namespace detail {

/// A container that a `NestedTable` would view after the call that it's
/// given to ends, such as a `std::array` or a `const std::vector` returned by
/// value, which it can't own. `NestedTable` deletes its constructor from
/// these, so that a call with one doesn't compile, where it would otherwise
/// convert to a `std::span` of it. Views, such as spans, and containers that
/// it owns from an rvalue are given as they are.
template <class Range>
concept Temporary = std::ranges::contiguous_range<Range> && !std::ranges::borrowed_range<Range>;

/// The bytes that a `TableBuilder` writes its tables into, as their fields
/// are set: an allocation of the builder's own, which grows, or bytes of the
/// caller's, which don't.
///
/// Its bytes aren't initialized: a builder writes each byte that it adds,
/// though not in order, since a field's offset is written once its bytes
/// are, and a vector's item ends once its items are. A `std::vector`, which
/// initializes every byte up to its size, zeroed the room it grew into, and
/// made the tables that outgrow their first bytes take 1.2 to 1.9 times as
/// long to write: 1.50 times main's builder's time for the comparison's
/// document of 100 rows, and 1.61 for one of 5 float64 columns, against 1.05
/// and 1.15 from this. Growing with `std::realloc()`, as Rust's `Vec` does,
/// took 1.31 and 1.42 times: it extended the document of 100,000 rows in
/// place in 3 processes of 10, at main's time, against 2.44 times from this,
/// but copied 25 MB of arrays more slowly, in 1.80 times main's time against
/// 1.39.
class TableBuffer {
public:
    /// The least room that a builder's first bytes are allocated with,
    /// which holds a small table whole, as Rust's builder starts
    static constexpr std::size_t kFirstCapacity = 256;
    /// The room that a builder's first bytes are allocated with for each
    /// field of its table, beyond its header, up to `kMostRoomForFields`, so
    /// that a table of many fields grows its bytes fewer times
    static constexpr std::size_t kRoomForAField = 64;
    static constexpr std::size_t kMostRoomForFields = 64 << 10;
    /// The capacity below which the bytes grow fourfold rather than twofold,
    /// which grows a table of many short fields fewer times, and above which
    /// they waste no more than half their capacity
    static constexpr std::size_t kFourfoldBelow = 64 << 10;

    /// No bytes, which the first table allocates
    TableBuffer() noexcept = default;

    /// The caller's bytes, which are never grown
    explicit TableBuffer(std::span<std::uint8_t> bytes) noexcept
        : data_(bytes.data()), capacity_(bytes.size()), fixed_(true) {}

    /// Moves `other`'s bytes, and leaves it without any
    TableBuffer(TableBuffer&& other) noexcept
        : owned_(std::move(other.owned_)),
          data_(std::exchange(other.data_, nullptr)),
          size_(std::exchange(other.size_, 0)),
          capacity_(std::exchange(other.capacity_, 0)),
          fixed_(std::exchange(other.fixed_, false)) {}

    TableBuffer& operator=(TableBuffer&& other) noexcept {
        if (this != &other) {
            owned_ = std::move(other.owned_);
            data_ = std::exchange(other.data_, nullptr);
            size_ = std::exchange(other.size_, 0);
            capacity_ = std::exchange(other.capacity_, 0);
            fixed_ = std::exchange(other.fixed_, false);
        }
        return *this;
    }

    TableBuffer(const TableBuffer&) = delete;
    TableBuffer& operator=(const TableBuffer&) = delete;
    ~TableBuffer() = default;

    [[nodiscard]] std::uint8_t* data() noexcept {
        return data_;
    }

    [[nodiscard]] const std::uint8_t* data() const noexcept {
        return data_;
    }

    [[nodiscard]] std::size_t size() const noexcept {
        return size_;
    }

    /// The bytes that can be added without growing the buffer
    [[nodiscard]] std::size_t room() const noexcept {
        return capacity_ - size_;
    }

    /// Whether the bytes are the caller's, which aren't grown
    [[nodiscard]] bool fixed() const noexcept {
        return fixed_;
    }

    /// The room for the next table, of `fields` fields after a header of
    /// `header` bytes: the header, and room for its fields, unless the bytes
    /// have more
    [[nodiscard]] static std::size_t first_capacity(std::size_t header, std::size_t fields) noexcept {
        const auto room = static_cast<std::size_t>(
            (std::min<std::uint64_t>)(saturating_product(fields, kRoomForAField), kMostRoomForFields));
        // A header past what a 32-bit host addresses saturates, and fails
        // to be allocated
        const auto capacity = header > SIZE_MAX - room ? SIZE_MAX : header + room;
        return (std::max)(kFirstCapacity, capacity);
    }

    /// Makes room for a new table of `header` bytes of header and `capacity`
    /// in all, discarding the bytes written, which it leaves as they were if
    /// that fails. The caller's bytes need only hold the header.
    void start(std::size_t header, std::size_t capacity) {
        if (fixed_) {
            if (header > capacity_) {
                throw_too_short(header, capacity_);
            }
        } else if (capacity > capacity_) {
            replace(capacity, 0);
        }
        size_ = 0;
    }

    /// Adds `count` bytes, which the caller writes, and returns where they
    /// start. Leaves the bytes as they were if growing them fails.
    TAFLA_ALWAYS_INLINE std::uint8_t* extend(std::size_t count) {
        if (count > capacity_ - size_) [[unlikely]] {
            grow(count);
        }
        std::uint8_t* at = data_ + size_;
        size_ += count;
        return at;
    }

    /// Makes room for `count` more bytes, so that adding them doesn't grow
    /// the bytes
    TAFLA_ALWAYS_INLINE void reserve_more(std::size_t count) {
        if (count > capacity_ - size_) [[unlikely]] {
            grow(count);
        }
    }

    /// Makes room for `count` more bytes, as `reserve_more()` does, unless
    /// the bytes are the caller's, which can't grow: room that the bytes
    /// may need, rather than room that they do
    void reserve_likely(std::size_t count) {
        if (!fixed_) {
            reserve_more(count);
        }
    }

    /// Removes the bytes past the first `size`
    void truncate(std::size_t size) noexcept {
        size_ = size;
    }

    /// Returns the first `size()` bytes as `Bytes`, which take the
    /// allocation, with its spare room, or a copy of the caller's bytes, and
    /// leaves the buffer without any
    [[nodiscard]] Bytes release() {
        if (fixed_) {
            auto copy = Bytes::copy_of({data_, size_});
            *this = TableBuffer();
            return copy;
        }

        Bytes released(std::move(owned_), size_);
        *this = TableBuffer();
        return released;
    }

    /// Hands over the allocation, which isn't the caller's, and leaves the
    /// buffer without any
    [[nodiscard]] std::unique_ptr<std::uint8_t[]> take() noexcept {
        auto taken = std::move(owned_);
        *this = TableBuffer();
        return taken;
    }

    /// Replaces the bytes with a new allocation of `size` bytes, all
    /// written, which `write` writes, or throws as growing the caller's
    /// bytes to `size` does, leaving them as they were
    template <class Write>
    void rewrite(std::size_t size, Write write) {
        if (fixed_) {
            throw_too_short(size, capacity_);
        }

        auto written = std::make_unique_for_overwrite<std::uint8_t[]>(size);
        write(written.get());
        owned_ = std::move(written);
        data_ = owned_.get();
        size_ = size;
        capacity_ = size;
    }

private:
    /// Grows the bytes to hold `count` more: fourfold, or twofold from
    /// `kFourfoldBelow`, or to what they need if that's more
    TAFLA_COLD void grow(std::size_t count) {
        const auto needed = count > SIZE_MAX - size_ ? SIZE_MAX : size_ + count;
        if (fixed_) {
            throw_too_short(needed, capacity_);
        }

        const std::size_t factor = capacity_ < kFourfoldBelow ? 4 : 2;
        const auto grown = capacity_ > SIZE_MAX / factor ? SIZE_MAX : factor * capacity_;
        constexpr std::size_t most = PTRDIFF_MAX;
        if (needed > most) {
            throw std::bad_alloc();
        }
        replace((std::max)({needed, (std::min)(grown, most), kFirstCapacity}), size_);
    }

    /// Replaces the bytes with `capacity` new ones, holding the first `keep`
    /// of the old, and leaves them as they were if that fails
    void replace(std::size_t capacity, std::size_t keep) {
        auto grown = std::make_unique_for_overwrite<std::uint8_t[]>(capacity);
        copy(grown.get(), data_, keep);
        owned_ = std::move(grown);
        data_ = owned_.get();
        capacity_ = capacity;
    }

    /// The builder's own allocation, unless the bytes are the caller's
    std::unique_ptr<std::uint8_t[]> owned_;
    std::uint8_t* data_ = nullptr;
    /// The bytes written
    std::size_t size_ = 0;
    /// The bytes that can be written
    std::size_t capacity_ = 0;
    /// Whether the bytes are the caller's, which aren't grown
    bool fixed_ = false;
};

/// A table that a builder keeps rather than copying it into its buffer: the
/// buffer of a complete builder that was moved into it, and the tables that
/// that builder kept in turn. They're written into the table once, when it's
/// finished, so that a builder nested in a builder nested in another is
/// copied once, rather than once at each level.
struct KeptTable {
    /// The position in its keeper's buffer before which it goes
    std::size_t at;
    /// Its length, with the tables that it keeps
    std::size_t length;
    /// The length of its keeper's tables kept up to it, and of it
    std::size_t through;
    /// How deep the tables that it keeps nest in one another, 0 if it keeps
    /// none, which `TableBuilder::kMostKeptDepth` limits
    std::size_t depth;
    /// Its own bytes, as long as `length` less its kept tables'
    std::unique_ptr<std::uint8_t[]> bytes;
    std::vector<KeptTable> kept;
};

/// The length of the tables in `kept`
[[nodiscard]] inline std::size_t kept_length(const std::vector<KeptTable>& kept) noexcept {
    return kept.empty() ? 0 : kept.back().through;
}

/// How deep the tables in `kept` nest: 1 more than the deepest's depth, or 0
/// for none
[[nodiscard]] inline std::size_t kept_depth(const std::vector<KeptTable>& kept) noexcept {
    std::size_t depth = 0;
    for (const auto& table : kept) {
        depth = (std::max)(depth, table.depth + 1);
    }
    return depth;
}

/// Writes the table of `size` bytes at `own`, with the tables in `kept`
/// between them where they go, to `to`. It calls itself for each kept
/// table, no deeper than they nest.
inline void write_kept(std::uint8_t* to, const std::uint8_t* own, std::size_t size,
                       const std::vector<KeptTable>& kept) noexcept {
    std::size_t from = 0;
    for (const auto& table : kept) {
        copy(to, own + from, table.at - from);
        to += table.at - from;
        write_kept(to, table.bytes.get(), table.length - kept_length(table.kept), table.kept);
        to += table.length;
        from = table.at;
    }
    copy(to, own + from, size - from);
}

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
/// The builder writes the table forward into one buffer as its fields are
/// set: the header when it's started, and then each field's bytes after the
/// last's, and its offset into the header. Each setter copies its value, so
/// a value may change or be destroyed once its setter returns. The table
/// comes out three ways:
///
/// - `finish()` lends it, as a view of the buffer;
/// - `std::move(builder).into_bytes()` hands over the buffer, as `Bytes` as
///   long as the table, which hold its spare room;
/// - `to_bytes()` copies it into `Bytes` of its exact length.
///
/// The buffer is an allocation of the builder's own, which isn't zeroed, and
/// starts with room for 64 bytes a field, at least 256 and up to 64 KiB, or
/// for as many as `with_capacity()` is given, and grows fourfold, or twofold
/// past 64 KiB. `with_bytes()` writes into the caller's bytes instead, which
/// it never grows. `reset()` starts the next table in the same buffer, so
/// that a loop allocates only while its tables outgrow it.
///
/// A nested builder that's moved in, with `set_table(std::move(builder))`
/// or in a `NestedTable` of `set_vector()`, can't change before the table is
/// written, so one of `kKeepFrom` bytes or more is kept rather than copied:
/// the builder takes its buffer, with the builders that it kept in turn, and
/// writes them into the table once, when it's finished or copied. A chain of
/// builders, each nested in the next, is then written in time proportional
/// to its length, where copying each into the next took time proportional
/// to its square. A builder nested by `const` reference, which may change or
/// be destroyed before then, is copied at once, as are a shorter one and one
/// that writes into the caller's bytes. Nesting in place, with
/// `set_table(fields, fill)`, writes a table once without keeping anything.
///
/// A setter throws a `BuildError`, and leaves the builder as it was, when the
/// table already holds all its fields or the field would make it too long
/// for the layout's offset type: longer than 255 bytes, 64 KiB or 4 GiB. One
/// whose allocation fails throws `std::bad_alloc`, and one that outgrows the
/// caller's bytes `std::invalid_argument`, and leaves the builder as it was
/// too.
class TableBuilder {
public:
    /// The length from which a builder moved into this one is kept, rather
    /// than copied, as the class describes. Keeping a builder saves copies
    /// only when it's nested again, in a chain or a tree of builders; one
    /// nested once took longer to keep than to copy, at every length
    /// measured, from 64 to 512 bytes. From 1 KiB, a chain of builders is
    /// copied up to its first kilobyte, and kept from there.
    static constexpr std::size_t kKeepFrom = 1024;
    /// How deep the builders that a builder keeps may nest in one another.
    /// A builder that would nest them deeper writes them into its own buffer
    /// first, as `finish()` does, so that a chain of builders is copied once
    /// for each `kMostKeptDepth` of them, and writing and destroying the
    /// tables kept, which recurse for each level, stays within a thread's
    /// stack. Without the limit, a chain of 12,000 builders overflowed the
    /// 512 KiB stack of a thread other than the main one on macOS, and one of
    /// 200,000 the main thread's 8 MiB; with it, a chain of 2,000 is written
    /// on a thread of 16 KiB, the least that macOS allows.
    static constexpr std::size_t kMostKeptDepth = 256;

    /// Starts a table of `fields` fields in `layout`, which its readers must
    /// use too, writing its header: an offset for each field, and the slots
    /// of the layout's length and version, with the layout's version when it
    /// has one. Nested tables use the default layout.
    ///
    /// Throws a `BuildError` if the layout's version doesn't fit in its
    /// offset type, or the header alone is too long for it, and
    /// `std::bad_alloc` if the buffer can't be allocated.
    template <bool Versioned>
    TableBuilder(std::size_t fields, TableLayout<Versioned> layout)
        : TableBuilder(detail::TableBuffer(), 0, fields, layout) {}

    /// Starts a table as the constructor does, in a buffer with room for at
    /// least `capacity` bytes, so that a table that fits in them allocates
    /// once, as the comparison's document of 100,000 rows, which took 2.44
    /// times main's builder's time from a new builder's buffer, took 1.00
    /// times from one of its length.
    ///
    /// Throws as the constructor does.
    template <bool Versioned>
    [[nodiscard]] static TableBuilder with_capacity(std::size_t capacity, std::size_t fields,
                                                    TableLayout<Versioned> layout) {
        return TableBuilder(detail::TableBuffer(), capacity, fields, layout);
    }

    /// Starts a table as the constructor does, in `bytes`, the caller's,
    /// which must outlive the builder and the table that `finish()` lends,
    /// and which the builder never grows, so that it allocates nothing. A
    /// setter of a field that the bytes can't hold throws
    /// `std::invalid_argument`, as `TableWriter::finish_into()` does for bytes
    /// shorter than its table, and leaves the builder as it was, so that it
    /// can still `reset()`.
    ///
    /// Throws as the constructor does, or `std::invalid_argument` if `bytes`
    /// can't hold the header.
    template <bool Versioned>
    [[nodiscard]] static TableBuilder with_bytes(std::span<std::uint8_t> bytes, std::size_t fields,
                                                 TableLayout<Versioned> layout) {
        return TableBuilder(detail::TableBuffer(bytes), 0, fields, layout);
    }

    /// Moves `other`'s buffer, and leaves it as a builder that was just
    /// started, with its layout and number of fields, which throws a
    /// `BuildError` until every field is set again. It writes its header
    /// again, into a buffer of its own, when its first field is set, or its
    /// table is written, so that moving it allocates nothing.
    TableBuilder(TableBuilder&& other) noexcept;
    TableBuilder& operator=(TableBuilder&& other) noexcept;
    TableBuilder(const TableBuilder&) = delete;
    TableBuilder& operator=(const TableBuilder&) = delete;
    ~TableBuilder() = default;

    /// Starts the next table, of `fields` fields in `layout`, in the same
    /// buffer, discarding the table written so far, finished or not. It
    /// allocates only if the buffer has less room than a new builder starts
    /// with.
    ///
    /// Throws as the constructor does, leaving the builder as it was.
    template <bool Versioned>
    void reset(std::size_t fields, TableLayout<Versioned> layout) {
        reset(fields, layout, 0);
    }

    /// Writes the tables that the builder kept into its buffer, once, and a
    /// sized table's length into its header, and lends the table: the
    /// builder's buffer, as long as the table. The view is valid until the
    /// builder is next changed, reset, moved or destroyed.
    ///
    /// Throws a `BuildError` if fewer fields were set than the table holds,
    /// and, for a builder that was moved from, as its first setter would,
    /// and `std::bad_alloc` if the buffer can't grow to hold the tables
    /// kept, leaving the builder as it was.
    [[nodiscard]] std::span<const std::uint8_t> finish() {
        check_complete();
        if (restarting_) {
            restart_now();
        }
        if (!kept_.empty()) [[unlikely]] {
            write_kept_tables();
        }

        if (sized_) {
            detail::store_slot(bytes_.data(), bytes_.size(), offset_type_);
        }
        return {bytes_.data(), bytes_.size()};
    }

    /// Writes the table as `finish()` does, and hands over the buffer, as
    /// `Bytes` as long as the table, which hold the buffer's room past it
    /// until they're destroyed. The caller's bytes of `with_bytes()` are
    /// copied into new `Bytes` instead. The builder is left as a moved-from
    /// builder is.
    ///
    /// Throws as `finish()` does, leaving the builder as it was.
    [[nodiscard]] Bytes into_bytes() && {
        static_cast<void>(finish());
        auto bytes = bytes_.release();
        restart();
        return bytes;
    }

    /// Copies the table into `Bytes` of its exact length, as `finish()` would
    /// write it, leaving the builder as it is.
    ///
    /// Throws a `BuildError` if fewer fields were set than the table holds.
    [[nodiscard]] Bytes to_bytes() const {
        check_complete();

        auto bytes = Bytes::for_overwrite(byte_length());
        copy_table(bytes.data());
        return bytes;
    }

    /// The table's byte length with the fields set so far, and the tables
    /// that it keeps
    [[nodiscard]] std::size_t byte_length() const noexcept {
        return restarting_ ? header_length(restart_fields_) : bytes_.size() + detail::kept_length(kept_);
    }

    /// The largest alignment that a field needs from the table's start,
    /// which `set_table()` pads it to when it's nested from its builder
    [[nodiscard]] Alignment alignment() const noexcept {
        return alignment_;
    }

    /// Sets a `std::int8_t` field. So do the other scalars' setters.
    ///
    /// Throws a `BuildError` if the table holds all its fields already, or
    /// the field would make it too long for its offset type.
    TAFLA_ALWAYS_INLINE void set_int8(std::int8_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint8(std::uint8_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_int16(std::int16_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint16(std::uint16_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_int32(std::int32_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint32(std::uint32_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_int64(std::int64_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint64(std::uint64_t value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_float32(float value) {
        set_scalar(value);
    }

    TAFLA_ALWAYS_INLINE void set_float64(double value) {
        set_scalar(value);
    }

    /// Sets an array field of `std::int8_t`, copying the values of a span, or
    /// of anything that converts to one, such as a `std::vector` or a
    /// `std::array`. So do the other arrays' setters.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_int8_array(std::span<const std::int8_t> values) {
        set_array(values);
    }

    void set_uint8_array(std::span<const std::uint8_t> values) {
        set_array(values);
    }

    void set_int16_array(std::span<const std::int16_t> values) {
        set_array(values);
    }

    void set_uint16_array(std::span<const std::uint16_t> values) {
        set_array(values);
    }

    void set_int32_array(std::span<const std::int32_t> values) {
        set_array(values);
    }

    void set_uint32_array(std::span<const std::uint32_t> values) {
        set_array(values);
    }

    void set_int64_array(std::span<const std::int64_t> values) {
        set_array(values);
    }

    void set_uint64_array(std::span<const std::uint64_t> values) {
        set_array(values);
    }

    void set_float32_array(std::span<const float> values) {
        set_array(values);
    }

    void set_float64_array(std::span<const double> values) {
        set_array(values);
    }

    /// Sets an array field of bools, written as a `uint8` array of 1 for each
    /// true value and 0 for each false one, from a span or `Bools`, as those
    /// that `TableReader::get_bool_array()` reads.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_bool_array(std::span<const bool> values) {
        set_array(values);
    }

    /// Sets a string field, from its UTF-8 bytes.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_string(std::string_view string) {
        check_field(detail::saturating_sum(width(), string.size()));
        put_counted(0, string.size(), string.data(), string.size(), Alignment::one);
    }

    void set_string(const char* string) {
        set_string(std::string_view(string));
    }

    /// Sets a struct field from its bytes: its scalars, little-endian, one
    /// after another, which are written as they are, without padding.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_struct(std::span<const std::uint8_t> bytes) {
        check_field(bytes.size());

        const auto start = bytes_.size();
        auto* at = bytes_.extend(bytes.size());
        write_offset(start);
        detail::copy(at, bytes.data(), bytes.size());
        commit(Alignment::one);
    }

    /// Sets an array of structs of `size` bytes each, from their bytes one
    /// after another, which it counts. It's padded so that the structs start
    /// at a multiple of `alignment` from the start of the table, which is
    /// the size of the structs' largest scalar.
    ///
    /// Throws a `BuildError` if `size` is 0 or the bytes aren't a whole
    /// number of structs, or as the scalars' setters do.
    void set_struct_array(std::span<const std::uint8_t> bytes, std::size_t size, Alignment alignment) {
        const auto padding = check_struct_array(bytes.size(), size, alignment);
        put_counted(padding, bytes.size() / size, bytes.data(), bytes.size(), alignment);
    }

    /// Sets a vector of strings, from their UTF-8 bytes, after the end of
    /// each, which lets readers find any string without reading the others.
    /// It takes no more bytes for each string than its end, where a vector of
    /// tables of one string takes each table's offset and the string's count
    /// too. The strings are views, `std::string`s, such as those of a
    /// `std::vector`, or a list of either: `{"sensor", "outdoor"}`.
    ///
    /// Throws a `BuildError` as the scalars' setters do.
    void set_string_vector(std::span<const std::string_view> strings) {
        put_string_vector(strings);
    }

    void set_string_vector(std::span<const std::string> strings) {
        put_string_vector(strings);
    }

    void set_string_vector(std::initializer_list<std::string_view> strings) {
        put_string_vector(strings);
    }

    /// Embeds a table, from its builder or its bytes, without a length
    /// prefix. Readers find its fields with `TableReader::field_offset()` from
    /// the field's position, which reads offsets of the parent's offset type,
    /// so the table should have no header and the parent's offset type:
    /// that's the default layout in a parent of `uint32` offsets.
    ///
    /// A builder must have all its fields set, and is written in its own
    /// layout. One moved in, of `kKeepFrom` bytes or more, is kept, and
    /// written when this table is, as the class describes; any other is
    /// copied into this table at once, so it may then change or be
    /// destroyed.
    ///
    /// The nested table's arrays are aligned from its own start, so it's
    /// padded to start at a multiple of an alignment, which they need to be
    /// read in place. For a builder, that's the largest alignment of its
    /// arrays, of scalars and of structs, and of its nested tables, or 1 if
    /// it has neither. For bytes, it's 4, which suits tables of 8-, 16- and
    /// 32-bit elements; the overload with an `Alignment` takes another.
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
    /// others. Builders must have all their fields set, and are kept or
    /// copied as `set_table()` keeps or copies them. Items aren't padded, so
    /// their arrays are read in place only when they happen to be aligned.
    ///
    /// Throws a `BuildError` if a builder has fields left to set, or as the
    /// scalars' setters do, and leaves the builder as it was, as it does if
    /// an allocation fails.
    void set_vector(std::vector<NestedTable> items);

    class Item;

    /// Writes a table of `fields` fields nested in this one, in place, as a
    /// nested builder would be, but without a builder of its own: `fill` sets
    /// its fields, in order, on the `Item` that it's given, and each is
    /// written straight into this builder's buffer. The table is padded to
    /// start at a multiple of its largest alignment, as `set_table()` pads a
    /// builder: it's written where this table's next field goes, and moved
    /// forward by its padding once its fields are set, which changes none of
    /// its offsets, since they count from its own start. The overload with an
    /// `Alignment` pads it first, which avoids the move.
    ///
    /// The builder itself mustn't be used within `fill`, only the `Item`.
    ///
    /// Throws a `BuildError` if `fill` leaves fields of the table unset, or as
    /// the setters do, and passes on what `fill` throws, leaving the builder
    /// as it was either way: without the table, and the builders moved into
    /// it, which are discarded, and left as builders moved from.
    template <std::invocable<Item&> Fill>
    void set_table(std::size_t fields, Fill&& fill);

    /// Writes a table in place as the overload without an alignment does,
    /// padded first to start at a multiple of `alignment`, before `fill` sets
    /// its fields: the largest alignment of its arrays and nested tables,
    /// which its fields fix, since each must be set. It's then never moved,
    /// unless its fields need a larger alignment, as they do from a smaller
    /// `alignment` than theirs. From a larger one, it's padded more than the
    /// overload without an alignment pads it, as `set_table(table, alignment)`
    /// pads a builder.
    ///
    /// Throws as the overload without an alignment does.
    template <std::invocable<Item&> Fill>
    void set_table(std::size_t fields, Alignment alignment, Fill&& fill);

    /// Writes a vector of `count` tables of `fields` fields each, in place,
    /// as `set_table(fields, fill)` writes one: `fill(index, item)` sets the
    /// fields of item `index`, for each in order. Items aren't padded, as
    /// `set_vector()` doesn't pad them.
    ///
    /// Throws a `BuildError` if the vector's count makes the table too long
    /// before any item is written, with the length that its count and its
    /// items' ends make it, if `fill` leaves an item's fields unset, or as
    /// the setters do, and passes on what `fill` throws, leaving the builder
    /// as it was either way, as `set_table(fields, fill)` does.
    template <std::invocable<std::size_t, Item&> Fill>
    void set_vector(std::size_t count, std::size_t fields, Fill&& fill);

private:
    friend class NestedTable;

    /// Embeds `table`, padded for `alignment`, keeping or copying a builder
    /// as `set_table()` describes
    void nest(NestedTable& table, Alignment alignment);

    /// The most room that a vector written in place makes for its items
    /// after its first, as `reserve_items_like()` describes. Without that
    /// room, the comparison's vector of 100 nested tables, of 3.2 KB, took 8%
    /// longer, growing its bytes twice more, and with room for twice the
    /// least that the other items write, their headers, as the recording
    /// builder bounded its records, 5% longer.
    static constexpr std::uint64_t kItemsRoom = 64 << 10;

    /// What the builder counts of the table that it's writing: its own, or
    /// one that it writes in place
    struct Counters {
        /// The position in the buffer that the table's offsets count from:
        /// where it starts, less the length of the tables kept before the
        /// buffer's end, which go between its bytes, so that a field written
        /// at the end has its offset from the table's start
        std::size_t origin;
        /// The position in the buffer of the table's first offset
        std::size_t offsets;
        std::uint32_t fields;
        std::uint32_t set;
        Alignment alignment;
    };

    /// What the builder holds, which a nested table or vector whose `fill`
    /// throws is truncated back to
    struct Checkpoint {
        Counters counters;
        std::size_t bytes;
        /// The number of tables kept
        std::size_t kept;
    };

    template <bool Versioned>
    TableBuilder(detail::TableBuffer&& buffer, std::size_t capacity, std::size_t fields, TableLayout<Versioned> layout)
        : bytes_(std::move(buffer)) {
        reset(fields, layout, capacity);
    }

    /// Starts a table in a buffer with room for at least `capacity` bytes,
    /// and for the first capacity of its fields
    template <bool Versioned>
    void reset(std::size_t fields, TableLayout<Versioned> layout, std::size_t capacity) {
        const auto header = detail::checked_header(fields, layout);
        bytes_.start(header, (std::max)(capacity, detail::TableBuffer::first_capacity(header, fields)));
        start(fields, header, detail::header_version(layout), layout.is_sized(), layout.offset_type());
    }

    /// Starts a table in the buffer, which has room for its header of
    /// `header` bytes
    void start(std::size_t fields, std::uint32_t header, std::optional<std::uint32_t> version, bool sized,
               OffsetType offset_type) noexcept {
        // The header holds an offset of at least a byte per field
        fields_ = static_cast<std::uint32_t>(fields);
        set_ = 0;
        restart_fields_ = 0;
        version_ = version.value_or(0);
        alignment_ = Alignment::one;
        versioned_ = version.has_value();
        sized_ = sized;
        restarting_ = false;
        offset_type_ = offset_type;
        origin_ = 0;
        kept_.clear();
        write_header(header);
    }

    /// The offset size, the width of offsets, counts and lengths
    [[nodiscard]] std::size_t width() const noexcept {
        return offset_size(offset_type_);
    }

    /// The length of the header of the builder's table with `fields` fields,
    /// which the constructor checked
    [[nodiscard]] std::uint32_t header_length(std::uint32_t fields) const noexcept {
        const auto slots = fields + (sized_ ? 1U : 0U) + (versioned_ ? 1U : 0U);
        return static_cast<std::uint32_t>(slots * width());
    }

    /// Writes the header of `header` bytes, for which the buffer has room:
    /// its length's slot, which `finish()` writes, its version and its
    /// offsets, written as each field is set. It isn't zeroed first, as
    /// `start_in_place()` describes.
    void write_header(std::uint32_t header) noexcept {
        auto* at = bytes_.extend(header);
        if (versioned_) {
            detail::store_slot(at + (sized_ ? width() : 0), version_, offset_type_);
        }
        offsets_ = ((sized_ ? 1U : 0U) + (versioned_ ? 1U : 0U)) * width();
    }

    /// Leaves the builder as its constructor did, without fields, after its
    /// buffer was moved. Its header is written again, into a buffer of its
    /// own, when its first field is set or its table is written, so that
    /// moving the builder doesn't allocate.
    void restart() noexcept {
        restart_fields_ = restarting_ ? restart_fields_ : fields_;
        restarting_ = true;
        fields_ = 0;
        set_ = 0;
        origin_ = 0;
        offsets_ = 0;
        alignment_ = Alignment::one;
        kept_.clear();
    }

    /// Writes the header of a builder that was moved from, into a buffer of
    /// its own
    TAFLA_COLD void restart_now() {
        const auto fields = restart_fields_;
        const auto header = header_length(fields);
        bytes_.start(header, detail::TableBuffer::first_capacity(header, fields));
        start(fields, header, versioned_ ? std::optional<std::uint32_t>(version_) : std::nullopt, sized_, offset_type_);
    }

    /// The length of the table being written, which is where its next field
    /// goes, with the tables kept in it
    [[nodiscard]] std::size_t table_length() const noexcept {
        return bytes_.size() - origin_;
    }

    [[nodiscard]] Counters counters() const noexcept {
        return {origin_, offsets_, fields_, set_, alignment_};
    }

    void set_counters(const Counters& counters) noexcept {
        origin_ = counters.origin;
        offsets_ = counters.offsets;
        fields_ = counters.fields;
        set_ = counters.set;
        alignment_ = counters.alignment;
    }

    [[nodiscard]] Checkpoint checkpoint() const noexcept {
        return {counters(), bytes_.size(), kept_.size()};
    }

    /// Returns to the table that was being written at `checkpoint`, after a
    /// table in place whose fields are set, counting its offsets past the
    /// tables kept since
    void restore(const Checkpoint& checkpoint) noexcept {
        set_counters(checkpoint.counters);
        if (kept_.size() != checkpoint.kept) [[unlikely]] {
            const auto before = checkpoint.kept == 0 ? 0 : kept_[checkpoint.kept - 1].through;
            origin_ -= detail::kept_length(kept_) - before;
        }
    }

    /// Removes what was written since `checkpoint`, and the tables kept
    void truncate(const Checkpoint& checkpoint) noexcept {
        set_counters(checkpoint.counters);
        bytes_.truncate(checkpoint.bytes);
        kept_.erase(kept_.begin() + static_cast<std::ptrdiff_t>(checkpoint.kept), kept_.end());
    }

    /// Checks that the builder's table has every field set, for it to be
    /// written or nested
    void check_complete() const {
        if (restarting_) {
            if (restart_fields_ != 0) {
                throw BuildError::incomplete(0, restart_fields_);
            }
            return;
        }
        check_filled();
    }

    /// Checks that the table being written, the builder's or one in place,
    /// has every field set
    void check_filled() const {
        if (set_ != fields_) {
            throw BuildError::incomplete(set_, fields_);
        }
    }

    /// Checks that the table has a field left to set, and that a field of
    /// `byte_length` bytes, which don't depend on where it starts, leaves it
    /// short enough. Every offset, count, length and item end is at most the
    /// table's length, so that's the one value to check. It's inlined into
    /// each setter, with its errors thrown from cold functions.
    TAFLA_ALWAYS_INLINE void check_field(std::uint64_t byte_length) {
        check_room();
        check_length(detail::saturating_sum(table_length(), byte_length));
    }

    /// Checks that the table has a field left to set
    TAFLA_ALWAYS_INLINE void check_room() {
        if (set_ == fields_) [[unlikely]] {
            restart_or_throw();
        }
    }

    /// Checks that the table is short enough at `length`, after its field
    /// `set_`
    TAFLA_ALWAYS_INLINE void check_length(std::uint64_t length) const {
        if (length > max_value(offset_type_)) [[unlikely]] {
            throw_too_long(set_, length, offset_type_);
        }
    }

    /// Throws the error of a field past the table's last, unless the builder
    /// was moved from: then it writes the header again, and its fields are
    /// set again, from the first, unless it has none
    TAFLA_COLD void restart_or_throw() {
        if (restarting_) {
            restart_now();
        }
        if (set_ == fields_) {
            throw BuildError::too_many_fields(fields_);
        }
    }

    [[noreturn]] TAFLA_COLD static void throw_too_long(std::size_t index, std::uint64_t length,
                                                       OffsetType offset_type) {
        throw BuildError::too_long(index, length, offset_type);
    }

    /// Checks an array of structs, and returns the padding before its count
    [[nodiscard]] std::size_t check_struct_array(std::size_t length, std::size_t size, Alignment alignment) {
        if (size == 0 || length % size != 0) {
            throw BuildError::not_whole_structs(length, size);
        }
        return check_array(length, alignment);
    }

    /// Checks an array field of `byte_length` bytes of elements, aligned to
    /// `alignment`, and returns the padding before its count, which depends
    /// on the table's length, and so follows the check of its room, which
    /// writes the header of a builder that was moved from
    [[nodiscard]] TAFLA_ALWAYS_INLINE std::size_t check_array(std::uint64_t byte_length, Alignment alignment) {
        check_room();

        const auto length = table_length();
        check_length(detail::saturating_sum(length, detail::array_bytes(length, width(), byte_length, alignment)));
        return detail::padding(length + width(), alignment);
    }

    /// Writes the offset of the field being set, which starts at `position`
    /// in the buffer, past every table kept so far
    TAFLA_ALWAYS_INLINE void write_offset(std::size_t position) noexcept {
        store_offset(position - origin_);
    }

    /// Writes `offset` as the offset of the field being set
    TAFLA_ALWAYS_INLINE void store_offset(std::size_t offset) noexcept {
        detail::store_slot(bytes_.data() + offsets_ + std::size_t{set_} * width(), offset, offset_type_);
    }

    /// Counts the field just written, which needs `alignment` from the
    /// table's start
    TAFLA_ALWAYS_INLINE void commit(Alignment alignment) noexcept {
        ++set_;
        alignment_ = (std::max)(alignment_, alignment);
    }

    template <class T>
    TAFLA_ALWAYS_INLINE void set_scalar(T value) {
        check_field(sizeof(T));

        const auto start = bytes_.size();
        auto* at = bytes_.extend(sizeof(T));
        write_offset(start);
        detail::store(at, value);
        commit(Alignment::one);
    }

    template <class T>
    void set_array(std::span<const T> values) {
        constexpr auto alignment = static_cast<Alignment>(sizeof(T));
        const auto padding = check_array(detail::saturating_product(values.size(), sizeof(T)), alignment);
        if constexpr (detail::kHostOrder || sizeof(T) == 1) {
            put_counted(padding, values.size(), values.data(), values.size_bytes(), alignment);
        } else {
            put_swapped(padding, values);
        }
    }

    /// Writes a field of a count, `count`, and then `size` bytes from `data`,
    /// after `padding` zeros, and its offset, once the setter checked it.
    ///
    /// Forced inline, so that each setter that calls it has a copy fitted
    /// to its kind of value. Called out of line, as Clang chose in a loop of
    /// `set_string()` calls, it made setting 20,000 strings of 100 bytes
    /// take 1.56 times as long in #212's builder, 2,000 of 255 bytes 1.43
    /// times, and the comparison's document of 100 rows 1.10 times.
    TAFLA_ALWAYS_INLINE void put_counted(std::size_t padding, std::size_t count, const void* data, std::size_t size,
                                         Alignment alignment) {
        const auto start = bytes_.size() + padding;
        auto* at = bytes_.extend(padding + width() + size);

        detail::zero(at, padding);
        write_offset(start);
        detail::store_slot(at + padding, count, offset_type_);
        detail::copy(at + padding + width(), data, size);
        commit(alignment);
    }

    /// Writes an array whose elements are swapped to little-endian one by
    /// one, on a big-endian host
    template <class T>
    void put_swapped(std::size_t padding, std::span<const T> values) {
        const auto start = bytes_.size() + padding;
        auto* at = bytes_.extend(padding + width() + values.size_bytes());
        detail::zero(at, padding);
        write_offset(start);
        detail::store_slot(at + padding, values.size(), offset_type_);

        auto* element = at + padding + width();
        for (const T value : values) {
            detail::store(element, value);
            element += sizeof(T);
        }
        commit(static_cast<Alignment>(sizeof(T)));
    }

    /// Writes a field of a vector of `strings`: its count, the end of each
    /// string, counted from the vector's position, and the strings' bytes.
    /// It makes room for the whole field first, so that nothing after that
    /// throws.
    template <class Strings>
    void put_string_vector(const Strings& strings) {
        const auto length = detail::string_vector_bytes(strings, width());
        check_field(length);
        // Within the table's length, which `check_field()` limited
        bytes_.reserve_more(static_cast<std::size_t>(length));

        const auto vector = bytes_.size();
        const auto count = strings.size();
        auto* at = bytes_.extend((count + 1) * width());
        write_offset(vector);
        detail::store_slot(at, count, offset_type_);

        auto end = vector + width();
        for (const auto& string : strings) {
            const std::string_view view(string);
            detail::copy(bytes_.extend(view.size()), view.data(), view.size());
            detail::store_slot(bytes_.data() + end, bytes_.size() - vector, offset_type_);
            end += width();
        }
        commit(Alignment::one);
    }

    /// Copies the complete table, as `finish()` would write it, to `to`,
    /// which has room for `byte_length()` bytes
    void copy_table(std::uint8_t* to) const noexcept {
        const auto length = byte_length();
        if (restarting_) {
            // A table of no fields, whose builder was moved from: its slots,
            // two of 4 bytes at most
            std::array<std::uint8_t, 8> slots{};
            if (sized_) {
                detail::store_slot(slots.data(), length, offset_type_);
            }
            if (versioned_) {
                detail::store_slot(slots.data() + (sized_ ? width() : 0), version_, offset_type_);
            }
            detail::copy(to, slots.data(), length);
            return;
        }

        // Copied at once when it keeps no tables, as most builders, so
        // that a builder copied into its parent doesn't call through the
        // writer of kept tables
        if (kept_.empty()) [[likely]] {
            detail::copy(to, bytes_.data(), length);
        } else {
            detail::write_kept(to, bytes_.data(), bytes_.size(), kept_);
        }
        // A sized table holds its length's slot, so it's never empty
        if (sized_ && length != 0) {
            detail::store_slot(to, length, offset_type_);
        }
    }

    /// Writes the tables kept into the buffer, where they go, so that it
    /// holds the whole table and keeps none: in place, from the last back,
    /// if the buffer has room, as each stretch of its own bytes moves past
    /// the tables before it, or into a new allocation of the table's length,
    /// which holds the bytes on their way, otherwise. Each table kept is
    /// copied once, either way.
    ///
    /// Throws `std::bad_alloc` if the allocation fails, leaving the builder
    /// as it was.
    TAFLA_COLD void write_kept_tables() {
        const auto own = bytes_.size();
        const auto kept = detail::kept_length(kept_);
        if (bytes_.room() >= kept) {
            auto* data = bytes_.data();
            bytes_.extend(kept);
            auto end = own + kept;
            auto from = own;
            for (auto table = kept_.rbegin(); table != kept_.rend(); ++table) {
                const auto stretch = from - table->at;
                std::memmove(data + end - stretch, data + table->at, stretch);
                end -= stretch + table->length;
                detail::write_kept(data + end, table->bytes.get(), table->length - detail::kept_length(table->kept),
                                   table->kept);
                from = table->at;
            }
        } else {
            bytes_.rewrite(own + kept, [&](std::uint8_t* to) { detail::write_kept(to, bytes_.data(), own, kept_); });
        }

        origin_ += kept;
        kept_.clear();
    }

    /// Makes room, after the first of a vector's `count` items wrote `first`
    /// bytes, for the others: as many bytes each as the first's, so that
    /// items alike, as a vector's usually are, grow the buffer at most once,
    /// but for no more than `kItemsRoom`, so that a first item far longer
    /// than the others leaves little room unused, and the buffer grows past it
    /// as it would anyway
    void reserve_items_like(std::size_t first, std::size_t count) {
        const auto like_first = detail::saturating_product(count - 1, first);
        bytes_.reserve_likely(static_cast<std::size_t>((std::min<std::uint64_t>)(like_first, kItemsRoom)));
    }

    /// Writes item `index` of a vector in place that already makes its table
    /// too long, as `set_vector(count, fields, fill)` writes one, and removes
    /// it, returning its length, which the vector's error counts. It's called
    /// rather than inlined, since no table that fits calls it.
    template <class Fill>
    TAFLA_COLD std::uint64_t discard_item(std::size_t index, std::size_t fields, std::uint32_t header, Fill& fill);

    /// Starts a table of `fields` fields in place, whose header of `header`
    /// bytes holds only their offsets, at the next byte, and counts its
    /// fields rather than its parent's.
    ///
    /// Its header isn't zeroed: each offset is written when its field is
    /// set, and a table is written or nested only once every field is.
    /// Zeroing the headers made building the comparison's record 28% slower
    /// in #212's builder, a vector of 100 nested builders 23%, and builders
    /// nested 3 deep 12%.
    TAFLA_ALWAYS_INLINE void start_in_place(std::uint32_t fields, std::uint32_t header) {
        const auto start = bytes_.size();
        bytes_.extend(header);
        set_counters({start, start, fields, 0, Alignment::one});
    }

    /// Moves the table written in place from `start` to the buffer's end
    /// forward by `padding`, with the tables kept in it, and zeros the
    /// padding before it. None of the comparison's tables needs it, so it's
    /// called rather than inlined.
    TAFLA_COLD void move_by(std::size_t padding, std::size_t start) {
        const auto length = bytes_.size() - start;
        bytes_.extend(padding);
        auto* table = bytes_.data() + start;
        std::memmove(table + padding, table, length);
        detail::zero(table, padding);

        // Its header comes first, so the tables kept in it go past its start
        for (auto kept = kept_.rbegin(); kept != kept_.rend() && kept->at > start; ++kept) {
            kept->at += padding;
        }
    }

    /// Whether the builder keeps `table`, a builder moved into it, rather
    /// than copying it, as the class describes
    [[nodiscard]] bool keeps(const TableBuilder& table) const noexcept {
        return !table.restarting_ && !table.bytes_.fixed() && !bytes_.fixed() && table.byte_length() >= kKeepFrom;
    }

    /// Makes room to keep `count` more tables, growing the list of them as a
    /// `std::vector` grows when it adds one, so that keeping them doesn't
    /// throw
    void reserve_kept(std::size_t count) {
        const auto needed = kept_.size() + count;
        if (needed > kept_.capacity()) {
            kept_.reserve((std::max)(needed, 2 * kept_.capacity()));
        }
    }

    /// Writes the tables that `table` keeps into its buffer if keeping it
    /// would nest them deeper than `kMostKeptDepth`, and returns how deep
    /// they then nest
    static std::size_t limit_depth(TableBuilder& table) {
        auto depth = detail::kept_depth(table.kept_);
        if (depth >= kMostKeptDepth) [[unlikely]] {
            table.write_kept_tables();
            depth = 0;
        }
        return depth;
    }

    /// Keeps `table`, of `length` bytes and kept tables `depth` deep, where
    /// the table being written's next field goes, for which `reserve_kept()`
    /// made room: takes its buffer, and the tables that it keeps, leaving it
    /// as a builder moved from, and counts its length in this table's
    void keep(TableBuilder& table, std::size_t length, std::size_t depth) noexcept {
        // A nested table's length is written as a builder writes it
        if (table.sized_) {
            detail::store_slot(table.bytes_.data(), length, table.offset_type_);
        }

        const auto through = detail::kept_length(kept_) + length;
        kept_.push_back({bytes_.size(), length, through, depth, table.bytes_.take(), std::move(table.kept_)});
        table.restart();
        origin_ -= length;
    }

    detail::TableBuffer bytes_;
    /// The tables kept, in the order that they go in the table, as `keep()`
    /// keeps them
    std::vector<detail::KeptTable> kept_;
    /// The position in the buffer that the offsets of the table being
    /// written count from, as `Counters` describes: 0 for the builder's own,
    /// until it keeps a table
    std::size_t origin_ = 0;
    /// The position in the buffer of that table's first offset
    std::size_t offsets_ = 0;
    /// The number of fields that the table being written holds, which a
    /// header of `uint32` offsets limits to fewer than 2^30
    std::uint32_t fields_ = 0;
    /// The number of its fields set so far
    std::uint32_t set_ = 0;
    /// The fields of a builder that was moved from, whose header is written
    /// again when the first is set, while `fields_` is 0 so that it's
    /// checked for room
    std::uint32_t restart_fields_ = 0;
    std::uint32_t version_ = 0;
    Alignment alignment_ = Alignment::one;
    bool versioned_ = false;
    bool sized_ = false;
    bool restarting_ = false;
    OffsetType offset_type_ = OffsetType::uint32;
};

/// A table to nest with `TableBuilder::set_table()` or in
/// `TableBuilder::set_vector()`: a builder or bytes, which it borrows from a
/// `const` reference or span and owns from an rvalue, so that a
/// `std::vector` of them can hold items built in a loop. A temporary that it
/// can't own, such as a `const Bytes` or a `std::array` returned by value,
/// doesn't convert to one.
///
/// A builder that it owns may be kept by the parent that it's nested in, as
/// `TableBuilder` describes, which takes its buffer and leaves it as a
/// builder moved from. Any other builder, and bytes, are copied into the
/// parent when they're nested.
class NestedTable {
public:
    // NOLINTBEGIN(google-explicit-constructor): each converts as an argument
    NestedTable(TableBuilder&& builder) noexcept : table_(std::move(builder)) {}

    NestedTable(const TableBuilder& builder) noexcept : table_(&builder) {}

    NestedTable(std::span<const std::uint8_t> bytes) noexcept : table_(bytes) {}

    NestedTable(const std::vector<std::uint8_t>& bytes) noexcept : table_(std::span<const std::uint8_t>(bytes)) {}

    NestedTable(const Bytes& bytes) noexcept : table_(bytes.span()) {}

    NestedTable(std::vector<std::uint8_t>&& bytes) noexcept : table_(std::move(bytes)) {}

    NestedTable(Bytes&& bytes) noexcept : table_(std::move(bytes)) {}

    NestedTable(const TableBuilder&& builder) = delete;

    // Out of line, so that GCC 15 for 32-bit x86 doesn't warn, with
    // -Wmaybe-uninitialized, of the other alternatives of a table that a
    // `std::vector` of tables moves as it grows. Only growing moves a table.
    TAFLA_NOINLINE NestedTable(NestedTable&& other) noexcept : table_(std::move(other.table_)) {}

    TAFLA_NOINLINE NestedTable& operator=(NestedTable&& other) noexcept {
        table_ = std::move(other.table_);
        return *this;
    }

    NestedTable(const NestedTable&) = delete;
    NestedTable& operator=(const NestedTable&) = delete;
    ~NestedTable() = default;

    template <detail::Temporary Range>
    NestedTable(Range&& bytes) = delete;
    // NOLINTEND(google-explicit-constructor)

private:
    friend class TableBuilder;

    [[nodiscard]] const TableBuilder* builder() const noexcept {
        if (const auto* borrowed = std::get_if<const TableBuilder*>(&table_)) {
            return *borrowed;
        }
        return std::get_if<TableBuilder>(&table_);
    }

    /// The builder that it owns, which a parent may keep, or null
    [[nodiscard]] TableBuilder* owned_builder() noexcept {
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
        return table != nullptr ? table->byte_length() : bytes().size();
    }

    [[nodiscard]] Alignment default_alignment() const noexcept {
        const auto* table = builder();
        return table != nullptr ? table->alignment() : Alignment::four;
    }

    void check_complete() const {
        if (const auto* table = builder()) {
            table->check_complete();
        }
    }

    /// Copies the table to `to`, which has room for `byte_length()` bytes
    void copy_to(std::uint8_t* to) const noexcept {
        if (const auto* table = builder()) {
            table->copy_table(to);
        } else {
            const auto table_bytes = bytes();
            detail::copy(to, table_bytes.data(), table_bytes.size());
        }
    }

    std::variant<const TableBuilder*, TableBuilder, std::span<const std::uint8_t>, Bytes, std::vector<std::uint8_t>>
        table_;
};

/// The fields of a table that a `TableBuilder` writes in place, as one of its
/// own fields or an item of a vector, which its `set_table(fields, fill)` and
/// `set_vector(count, fields, fill)` give to the function that sets them. Its
/// setters are the builder's, taking the same values and throwing the same
/// errors, and write each field straight into the builder's buffer, so the
/// table needs no builder of its own and is never copied, unless it's moved
/// by its padding. It's valid only within that function.
class TableBuilder::Item {
public:
    Item(const Item&) = delete;
    Item& operator=(const Item&) = delete;
    ~Item() = default;

    TAFLA_ALWAYS_INLINE void set_int8(std::int8_t value) {
        builder_->set_int8(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint8(std::uint8_t value) {
        builder_->set_uint8(value);
    }

    TAFLA_ALWAYS_INLINE void set_int16(std::int16_t value) {
        builder_->set_int16(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint16(std::uint16_t value) {
        builder_->set_uint16(value);
    }

    TAFLA_ALWAYS_INLINE void set_int32(std::int32_t value) {
        builder_->set_int32(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint32(std::uint32_t value) {
        builder_->set_uint32(value);
    }

    TAFLA_ALWAYS_INLINE void set_int64(std::int64_t value) {
        builder_->set_int64(value);
    }

    TAFLA_ALWAYS_INLINE void set_uint64(std::uint64_t value) {
        builder_->set_uint64(value);
    }

    TAFLA_ALWAYS_INLINE void set_float32(float value) {
        builder_->set_float32(value);
    }

    TAFLA_ALWAYS_INLINE void set_float64(double value) {
        builder_->set_float64(value);
    }

    void set_int8_array(std::span<const std::int8_t> values) {
        builder_->set_int8_array(values);
    }

    void set_uint8_array(std::span<const std::uint8_t> values) {
        builder_->set_uint8_array(values);
    }

    void set_int16_array(std::span<const std::int16_t> values) {
        builder_->set_int16_array(values);
    }

    void set_uint16_array(std::span<const std::uint16_t> values) {
        builder_->set_uint16_array(values);
    }

    void set_int32_array(std::span<const std::int32_t> values) {
        builder_->set_int32_array(values);
    }

    void set_uint32_array(std::span<const std::uint32_t> values) {
        builder_->set_uint32_array(values);
    }

    void set_int64_array(std::span<const std::int64_t> values) {
        builder_->set_int64_array(values);
    }

    void set_uint64_array(std::span<const std::uint64_t> values) {
        builder_->set_uint64_array(values);
    }

    void set_float32_array(std::span<const float> values) {
        builder_->set_float32_array(values);
    }

    void set_float64_array(std::span<const double> values) {
        builder_->set_float64_array(values);
    }

    void set_bool_array(std::span<const bool> values) {
        builder_->set_bool_array(values);
    }

    void set_string(std::string_view string) {
        builder_->set_string(string);
    }

    void set_string(const char* string) {
        builder_->set_string(string);
    }

    void set_struct(std::span<const std::uint8_t> bytes) {
        builder_->set_struct(bytes);
    }

    void set_struct_array(std::span<const std::uint8_t> bytes, std::size_t size, Alignment alignment) {
        builder_->set_struct_array(bytes, size, alignment);
    }

    void set_string_vector(std::span<const std::string_view> strings) {
        builder_->set_string_vector(strings);
    }

    void set_string_vector(std::span<const std::string> strings) {
        builder_->set_string_vector(strings);
    }

    void set_string_vector(std::initializer_list<std::string_view> strings) {
        builder_->set_string_vector(strings);
    }

    void set_table(NestedTable table) {
        builder_->nest(table, table.default_alignment());
    }

    void set_table(NestedTable table, Alignment alignment) {
        builder_->nest(table, alignment);
    }

    template <std::invocable<Item&> Fill>
    TAFLA_ALWAYS_INLINE void set_table(std::size_t fields, Fill&& fill) {
        builder_->set_table(fields, std::forward<Fill>(fill));
    }

    template <std::invocable<Item&> Fill>
    TAFLA_ALWAYS_INLINE void set_table(std::size_t fields, Alignment alignment, Fill&& fill) {
        builder_->set_table(fields, alignment, std::forward<Fill>(fill));
    }

    void set_vector(std::vector<NestedTable> items) {
        builder_->set_vector(std::move(items));
    }

    template <std::invocable<std::size_t, Item&> Fill>
    void set_vector(std::size_t count, std::size_t fields, Fill&& fill) {
        builder_->set_vector(count, fields, std::forward<Fill>(fill));
    }

private:
    friend class TableBuilder;

    explicit Item(TableBuilder& builder) noexcept : builder_(&builder) {}

    TableBuilder* builder_;
};

// Inlined into the caller, as the scalars' setters are, so that the fields
// that `fill` sets are written by code inlined where they're set
template <std::invocable<TableBuilder::Item&> Fill>
TAFLA_ALWAYS_INLINE void TableBuilder::set_table(std::size_t fields, Fill&& fill) {
    set_table(fields, Alignment::one, std::forward<Fill>(fill));
}

template <std::invocable<TableBuilder::Item&> Fill>
TAFLA_ALWAYS_INLINE void TableBuilder::set_table(std::size_t fields, Alignment alignment, Fill&& fill) {
    check_room();
    const auto header = detail::header_length(fields, false, false, offset_type_);

    const auto saved = checkpoint();
    try {
        // Padded for the alignment given, from the parent's length where the
        // table starts, as a nested builder is
        const auto declared = detail::padding(table_length(), alignment);
        detail::zero(bytes_.extend(declared), declared);

        const auto start = bytes_.size();
        start_in_place(static_cast<std::uint32_t>(fields), header);
        Item item(*this);
        std::invoke(fill, item);
        check_filled();

        // Moved forward by the padding that its fields need beyond that,
        // which a multiple of a larger alignment than theirs needs none of.
        // Its offset is where it starts in this table, counted from the
        // origins of both, past the same tables kept.
        const auto origin = origin_;
        const auto needed = alignment_;
        restore(saved);
        const auto position = origin - origin_;
        const auto padding = detail::padding(position, needed);
        check_length(detail::saturating_sum(table_length(), padding));

        if (padding != 0) [[unlikely]] {
            move_by(padding, start);
        }

        store_offset(position + padding);
        commit((std::max)(alignment, needed));
    } catch (...) {
        truncate(saved);
        throw;
    }
}

template <std::invocable<std::size_t, TableBuilder::Item&> Fill>
void TableBuilder::set_vector(std::size_t count, std::size_t fields, Fill&& fill) {
    // The count and the items' ends, which fail before any item is written
    const auto slots = detail::vector_bytes(count, width());
    check_field(slots);
    const auto header = detail::header_length(fields, false, false, offset_type_);

    const auto saved = checkpoint();
    try {
        const auto vector = bytes_.size();
        const auto ends = vector + width();
        // Its position in the table, which its items' ends count from, with
        // the tables kept in them
        const auto position = table_length();
        // The items' ends are written after each item, so they aren't zeroed
        auto* at = bytes_.extend(static_cast<std::size_t>(slots));
        write_offset(vector);
        detail::store_slot(at, count, offset_type_);

        // Once the vector makes its table too long, its other items are
        // written and removed one by one, and only their lengths counted for
        // the error, so that it keeps no more than its table holds and an item
        bool too_long = false;
        std::uint64_t discarded = 0;
        for (std::size_t index = 0; index < count; ++index) {
            if (too_long) [[unlikely]] {
                discarded = detail::saturating_sum(discarded, discard_item(index, fields, header, fill));
                continue;
            }

            const auto item_start = bytes_.size();
            start_in_place(static_cast<std::uint32_t>(fields), header);
            Item item(*this);
            std::invoke(fill, index, item);
            check_filled();
            restore(saved);

            detail::store_slot(bytes_.data() + ends + index * width(), table_length() - position, offset_type_);
            if (index == 0 && count > 1) {
                reserve_items_like(bytes_.size() - item_start, count);
            }
            too_long = table_length() > max_value(offset_type_);
        }

        check_length(detail::saturating_sum(table_length(), discarded));
    } catch (...) {
        truncate(saved);
        throw;
    }
    commit(Alignment::one);
}

template <class Fill>
std::uint64_t TableBuilder::discard_item(std::size_t index, std::size_t fields, std::uint32_t header, Fill& fill) {
    const auto item = checkpoint();
    start_in_place(static_cast<std::uint32_t>(fields), header);
    Item writer(*this);
    std::invoke(fill, index, writer);
    check_filled();

    const auto length = table_length();
    truncate(item);
    return length;
}

inline TableBuilder::TableBuilder(TableBuilder&& other) noexcept
    : bytes_(std::move(other.bytes_)),
      kept_(std::move(other.kept_)),
      origin_(other.origin_),
      offsets_(other.offsets_),
      fields_(other.fields_),
      set_(other.set_),
      restart_fields_(other.restart_fields_),
      version_(other.version_),
      alignment_(other.alignment_),
      versioned_(other.versioned_),
      sized_(other.sized_),
      restarting_(other.restarting_),
      offset_type_(other.offset_type_) {
    other.restart();
}

inline TableBuilder& TableBuilder::operator=(TableBuilder&& other) noexcept {
    if (this != &other) {
        bytes_ = std::move(other.bytes_);
        kept_ = std::move(other.kept_);
        origin_ = other.origin_;
        offsets_ = other.offsets_;
        fields_ = other.fields_;
        set_ = other.set_;
        restart_fields_ = other.restart_fields_;
        version_ = other.version_;
        alignment_ = other.alignment_;
        versioned_ = other.versioned_;
        sized_ = other.sized_;
        restarting_ = other.restarting_;
        offset_type_ = other.offset_type_;
        other.restart();
    }
    return *this;
}

inline void TableBuilder::set_table(NestedTable table) {
    const auto alignment = table.default_alignment();
    nest(table, alignment);
}

inline void TableBuilder::set_table(NestedTable table, Alignment alignment) {
    nest(table, alignment);
}

inline void TableBuilder::nest(NestedTable& table, Alignment alignment) {
    table.check_complete();
    check_room();

    // Padded from the table's length, unlike an array, since it has no count
    const auto padding = detail::padding(table_length(), alignment);
    const auto length = table.byte_length();
    check_length(detail::saturating_sum(table_length(), detail::saturating_sum(padding, length)));

    auto* owned = table.owned_builder();
    if (owned != nullptr && keeps(*owned)) {
        const auto depth = limit_depth(*owned);
        reserve_kept(1);

        const auto start = bytes_.size() + padding;
        detail::zero(bytes_.extend(padding), padding);
        write_offset(start);
        keep(*owned, length, depth);
        commit(alignment);
        return;
    }

    const auto start = bytes_.size() + padding;
    auto* at = bytes_.extend(padding + length);
    detail::zero(at, padding);
    write_offset(start);
    table.copy_to(at + padding);
    commit(alignment);
}

inline void TableBuilder::set_vector(std::vector<NestedTable> items) {
    // The items' length, and that of those copied rather than kept, whose
    // kept tables are written first if they nest too deep
    std::uint64_t nested_bytes = 0;
    std::uint64_t copied_bytes = 0;
    std::size_t kept = 0;
    for (auto& item : items) {
        item.check_complete();
        const auto length = item.byte_length();
        nested_bytes = detail::saturating_sum(nested_bytes, length);

        auto* owned = item.owned_builder();
        if (owned != nullptr && keeps(*owned)) {
            static_cast<void>(limit_depth(*owned));
            ++kept;
        } else {
            copied_bytes = detail::saturating_sum(copied_bytes, length);
        }
    }

    const auto slots = detail::vector_bytes(items.size(), width());
    check_field(detail::saturating_sum(slots, nested_bytes));
    // Within the table's length, which `check_field()` limited, so that
    // nothing after this throws
    reserve_kept(kept);
    bytes_.reserve_more(static_cast<std::size_t>(slots + copied_bytes));

    const auto vector = bytes_.size();
    const auto ends = vector + width();
    // Its position in the table, which its items' ends count from, with the
    // tables kept
    const auto position = table_length();
    // The items' ends are written after each item, so they aren't zeroed
    auto* at = bytes_.extend(static_cast<std::size_t>(slots));
    write_offset(vector);
    detail::store_slot(at, items.size(), offset_type_);

    for (std::size_t index = 0; index < items.size(); ++index) {
        auto& item = items[index];
        auto* owned = kept == 0 ? nullptr : item.owned_builder();
        if (owned != nullptr && keeps(*owned)) {
            keep(*owned, owned->byte_length(), detail::kept_depth(owned->kept_));
        } else {
            item.copy_to(bytes_.extend(item.byte_length()));
        }
        detail::store_slot(bytes_.data() + ends + index * width(), table_length() - position, offset_type_);
    }
    commit(Alignment::one);
}

}  // namespace tafla

#endif
