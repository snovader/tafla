// Reads arbitrary bytes with every getter of `TableReader` at a position, in an
// offset type and header, and reads the arrays, struct arrays, vector and
// vector of strings that it finds there.
//
// A crash, a sanitizer's report or a failed check is a finding: each read
// returns the bytes or value that lie where the format puts them, viewed in
// the input, exactly when they lie within it, and the decode error otherwise.
//
// Unlike Rust's target, which reads at every position of every input, this
// one reads where the input's first four bytes say: the offset type and
// header, a position within the rest or far past it, and a field's index.
// Most reads of arbitrary bytes fail, and a C++ exception takes about 4.5 µs
// to unwind on macOS, so reading at every position ran 6 inputs a second.

#include <algorithm>
#include <array>
#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <optional>
#include <span>
#include <stdexcept>
#include <string_view>
#include <vector>

#include <tafla/tafla.hpp>

namespace {

using tafla::DecodeError;
using tafla::OffsetType;
using tafla::TableLayout;
using tafla::TableReader;
using Bytes = std::span<const std::uint8_t>;

/// The elements of an array, and items of a vector, at its start and end that
/// are read and compared with the bytes
constexpr std::size_t kChecked = 8;

constexpr std::array kOffsetTypes = {OffsetType::uint8, OffsetType::uint16, OffsetType::uint32};

/// Positions past any bytes, where a position plus a length overflows
constexpr std::array<std::size_t, 5> kFarPositions = {SIZE_MAX, SIZE_MAX - 1, SIZE_MAX - 3, SIZE_MAX - 7, SIZE_MAX / 2};

void check(bool condition, const char* what) {
    if (!condition) {
        std::fprintf(stderr, "Check failed: %s\n", what);
        std::abort();
    }
}

#define CHECK(condition) check(condition, #condition)

std::uint64_t plus(std::uint64_t left, std::uint64_t right) {
    return right > UINT64_MAX - left ? UINT64_MAX : left + right;
}

std::uint64_t times(std::uint64_t left, std::uint64_t right) {
    return left != 0 && right > UINT64_MAX / left ? UINT64_MAX : left * right;
}

/// The `byte_length` bytes at `position`, or nothing when they don't lie
/// within the bytes
std::optional<Bytes> range(Bytes bytes, std::uint64_t position, std::uint64_t byte_length) {
    if (position > bytes.size() || byte_length > bytes.size() - position) {
        return std::nullopt;
    }
    // Within the bytes, so within a size_t
    return bytes.subspan(static_cast<std::size_t>(position), static_cast<std::size_t>(byte_length));
}

/// The value of the slot as wide as `offset_type` at `position`, read a byte at
/// a time
std::optional<std::uint64_t> slot(Bytes bytes, std::uint64_t position, OffsetType offset_type) {
    const auto found = range(bytes, position, tafla::offset_size(offset_type));
    if (!found) {
        return std::nullopt;
    }

    std::uint64_t value = 0;
    for (std::size_t byte = found->size(); byte > 0; --byte) {
        value = value << 8 | (*found)[byte - 1];
    }
    return value;
}

/// The bytes of the elements of `element_size` bytes after the count at
/// `position`
std::optional<Bytes> array(Bytes bytes, OffsetType offset_type, std::size_t position, std::size_t element_size) {
    const auto count = slot(bytes, position, offset_type);
    if (!count) {
        return std::nullopt;
    }
    return range(bytes, plus(position, tafla::offset_size(offset_type)), times(*count, element_size));
}

/// Checks that a read failed where it should have, with an error that
/// describes the bytes
void check_error(Bytes bytes, const DecodeError& error, bool expected) {
    CHECK(expected);
    CHECK(std::strlen(error.what()) > 0);

    switch (error.kind()) {
        case DecodeError::Kind::out_of_range:
            CHECK(error.available() == bytes.size());
            break;
        case DecodeError::Kind::invalid_utf8:
            CHECK(error.position() < bytes.size());
            break;
        case DecodeError::Kind::item_ends_before_start:
            CHECK(error.end() < error.position());
            break;
        case DecodeError::Kind::unsupported_version:
            CHECK(false);
            break;
    }
}

/// Checks that a read returns the expected value, or fails with the decode
/// error when there's none
template <class Read, class T>
void check_result(Bytes bytes, Read read, const std::optional<T>& expected) {
    try {
        const auto value = read();
        CHECK(expected.has_value());
        CHECK(static_cast<std::uint64_t>(value) == static_cast<std::uint64_t>(*expected));
    } catch (const DecodeError& error) {
        check_error(bytes, error, !expected.has_value());
    }
}

/// Checks that a read returns the expected bytes, viewed in the input, or
/// fails with the decode error when there are none
template <class Read>
void check_view(Bytes bytes, Read read, const std::optional<Bytes>& expected) {
    try {
        const Bytes view = read();
        CHECK(expected.has_value());
        CHECK(view.data() == expected->data() && view.size() == expected->size());
    } catch (const DecodeError& error) {
        check_error(bytes, error, !expected.has_value());
    }
}

/// Reads the table's size and the offsets of its root fields 0, 1 and
/// `index`
template <class Reader>
void check_header(const Reader& reader, std::size_t index) {
    const auto bytes = reader.bytes();
    const auto layout = reader.layout();
    const auto width = layout.offset_size();

    if (layout.is_sized()) {
        check_result(bytes, [&] { return reader.size(); }, slot(bytes, 0, layout.offset_type()));
    } else {
        CHECK(reader.size() == bytes.size());
    }

    for (const auto at : {std::size_t{0}, std::size_t{1}, index}) {
        const auto position = plus(times(at, width), layout.header_size());
        check_result(bytes, [&] { return reader.root_offset(at); }, slot(bytes, position, layout.offset_type()));
    }
}

void check_version(const TableReader<true>& reader, std::size_t index) {
    const auto layout = reader.layout();
    const std::size_t position = layout.is_sized() ? layout.offset_size() : 0;
    check_result(
        reader.bytes(), [&] { return reader.version(); }, slot(reader.bytes(), position, layout.offset_type()));
    check_header(reader, index);
}

template <class T, class Get>
void check_scalar(Bytes bytes, std::size_t position, Get get) {
    const auto expected = range(bytes, position, sizeof(T));
    try {
        const T value = get(position);
        CHECK(expected.has_value());

        // Compared by their bytes, which are the bits of floats
        std::array<std::uint8_t, sizeof(T)> read{};
        tafla::detail::store(read.data(), value);
        CHECK(std::ranges::equal(read, *expected));
    } catch (const DecodeError& error) {
        check_error(bytes, error, !expected.has_value());
    }
}

/// Checks that a float16 reads as the float that it equals, with
/// `std::ldexp()` rather than `Float16`'s conversion, and a NaN with its sign
/// and payload at the top of the float's
template <class Get>
void check_float16(Bytes bytes, std::size_t position, Get get) {
    const auto expected = range(bytes, position, 2);
    try {
        const float value = get(position);
        CHECK(expected.has_value());

        const auto bits = static_cast<unsigned>((*expected)[0] | (*expected)[1] << 8);
        const int exponent = (bits >> 10) & 0x1f;
        const int fraction = bits & 0x3ff;
        const std::uint32_t sign = (bits & 0x8000U) << 16;

        std::uint32_t widened = sign | 0x7f80'0000U | static_cast<std::uint32_t>(fraction) << 13;
        if (exponent != 0x1f) {
            const float magnitude = exponent == 0 ? std::ldexp(static_cast<float>(fraction), -24)
                                                  : std::ldexp(static_cast<float>(fraction + 0x400), exponent - 25);
            widened = sign | std::bit_cast<std::uint32_t>(magnitude);
        }
        CHECK(std::bit_cast<std::uint32_t>(value) == widened);
    } catch (const DecodeError& error) {
        check_error(bytes, error, !expected.has_value());
    }
}

/// Checks that every way of reading an array's elements reads the elements of
/// its bytes, comparing the first and last `kChecked` by their little-endian
/// bytes
template <class T, class Get>
void check_array(Bytes bytes, OffsetType offset_type, std::size_t position, Get get) {
    const auto expected = array(bytes, offset_type, position, sizeof(T));
    try {
        const auto view = get(position);
        CHECK(expected.has_value());
        CHECK(view.bytes().data() == expected->data() && view.bytes().size() == expected->size());

        const auto size = view.size();
        CHECK(size * sizeof(T) == expected->size());
        CHECK(view.empty() == (size == 0));

        const auto element_bytes = [&](std::size_t index) { return expected->subspan(index * sizeof(T), sizeof(T)); };
        const auto same = [&](T value, std::size_t index) {
            std::array<std::uint8_t, sizeof(T)> read{};
            tafla::detail::store(read.data(), value);
            return std::ranges::equal(read, element_bytes(index));
        };

        auto it = view.begin();
        for (std::size_t index = 0; index < std::min(size, kChecked); ++index, ++it) {
            CHECK(same(*it, index));
            CHECK(same(view[index], index));
        }
        auto back = view.end();
        for (std::size_t index = size; index > size - std::min(size, kChecked); --index) {
            CHECK(same(*--back, index - 1));
        }
        if (size != 0) {
            CHECK(same(view.at(size / 2), size / 2));
        }

        bool past_the_end = false;
        try {
            static_cast<void>(view.at(size));
        } catch (const std::out_of_range&) {
            past_the_end = true;
        }
        CHECK(past_the_end);

        if (size <= kChecked) {
            const auto copy = view.to_vector();
            for (std::size_t index = 0; index < size; ++index) {
                CHECK(same(copy[index], index));
            }
        }

        if (const auto span = view.as_span()) {
            CHECK(static_cast<const void*>(span->data()) == static_cast<const void*>(expected->data()));
            CHECK(span->size() == size);
        }
    } catch (const DecodeError& error) {
        check_error(bytes, error, !expected.has_value());
    }
}

/// Reads the first `kChecked` items of the vector at `position`, by iterating,
/// by index and in place, and the last by index
void check_vector(const TableReader<false>& reader, std::size_t position) {
    const auto bytes = reader.bytes();
    const auto offset_type = reader.layout().offset_type();
    const std::uint64_t width = tafla::offset_size(offset_type);

    // A count, and an end for each item after it, within the bytes
    const auto count = slot(bytes, position, offset_type);
    std::optional<std::uint64_t> ends;
    if (count && range(bytes, plus(position, width), times(*count, width))) {
        ends = count;
    }

    std::optional<tafla::Vector> read;
    try {
        read = reader.get_vector(position);
    } catch (const DecodeError& error) {
        check_error(bytes, error, !ends.has_value());
        return;
    }
    CHECK(ends.has_value() && read->size() == *ends);

    const auto& vector = *read;
    const auto end_of = [&](std::size_t index) { return *slot(bytes, position + (index + 1) * width, offset_type); };
    const auto check_item = [&](std::size_t index, auto get, auto get_in_place) {
        const auto start = index == 0 ? (*count + 1) * width : end_of(index - 1);
        const auto end = end_of(index);
        const auto rest = bytes.subspan(position);
        std::optional<Bytes> expected;
        if (start <= end) {
            expected = range(rest, start, end - start);
        }

        try {
            const Bytes item = get();
            CHECK(expected.has_value());
            CHECK(item.data() == expected->data() && item.size() == expected->size());
        } catch (const DecodeError& error) {
            if (error.kind() == DecodeError::Kind::item_ends_before_start) {
                CHECK(start > end);
            } else {
                check_error(bytes, error, !expected.has_value());
            }
        }

        try {
            const Bytes item = get_in_place();
            CHECK(expected.has_value());
            CHECK(item.data() == rest.data() + start && item.data() + item.size() == bytes.data() + bytes.size());
        } catch (const DecodeError&) {
            CHECK(!expected.has_value());
        }
    };

    std::size_t index = 0;
    auto in_place = vector.items_in_place().begin();
    for (auto it = vector.items().begin(); it != vector.items().end() && index < kChecked; ++it, ++in_place) {
        check_item(index, [&] { return *it; }, [&] { return *in_place; });
        check_item(index, [&] { return vector.get(index); }, [&] { return vector.get_in_place(index); });
        ++index;
    }

    if (vector.size() != 0) {
        const auto last = vector.size() - 1;
        check_item(last, [&] { return vector.get(last); }, [&] { return vector.get_in_place(last); });
    }

    for (const auto past : {vector.size(), SIZE_MAX}) {
        bool thrown = false;
        try {
            static_cast<void>(vector.get(past));
        } catch (const std::out_of_range&) {
            thrown = true;
        }
        CHECK(thrown);
    }
}

/// Reads the first `kChecked` strings of the vector of strings at `position`,
/// by iterating and by index, and the last by index, each of which must view
/// the bytes between its ends exactly when they lie within the input and are
/// valid UTF-8, and then every string, which must read what reading each in
/// turn reads, or fail with the error of the first that fails
void check_string_vector(const TableReader<false>& reader, std::size_t position) {
    const auto bytes = reader.bytes();
    const auto offset_type = reader.layout().offset_type();
    const std::uint64_t width = tafla::offset_size(offset_type);

    // A count, and an end for each string after it, within the bytes, as a
    // vector of tables has
    const auto count = slot(bytes, position, offset_type);
    std::optional<std::uint64_t> ends;
    if (count && range(bytes, plus(position, width), times(*count, width))) {
        ends = count;
    }

    std::optional<tafla::StringVector> read;
    try {
        read = reader.get_string_vector(position);
    } catch (const DecodeError& error) {
        check_error(bytes, error, !ends.has_value());
        return;
    }
    CHECK(ends.has_value() && read->size() == *ends);

    const auto& strings = *read;
    const auto end_of = [&](std::size_t index) { return *slot(bytes, position + (index + 1) * width, offset_type); };
    const auto expected_of = [&](std::size_t index) -> std::optional<Bytes> {
        const auto start = index == 0 ? (*count + 1) * width : end_of(index - 1);
        const auto end = end_of(index);
        if (start > end) {
            return std::nullopt;
        }

        const auto found = range(bytes.subspan(position), start, end - start);
        if (!found || !tafla::detail::valid_utf8(found->data(), found->size())) {
            return std::nullopt;
        }
        return found;
    };
    const auto check_string = [&](std::size_t index, auto get) {
        const auto expected = expected_of(index);
        try {
            const std::string_view string = get();
            CHECK(expected.has_value());
            CHECK(static_cast<const void*>(string.data()) == static_cast<const void*>(expected->data()));
            CHECK(string.size() == expected->size());
        } catch (const DecodeError& error) {
            check_error(bytes, error, !expected.has_value());
        }
    };

    std::size_t index = 0;
    for (auto it = strings.begin(); it != strings.end() && index < kChecked; ++it) {
        check_string(index, [&] { return *it; });
        check_string(index, [&] { return strings.get(index); });
        ++index;
    }
    if (!strings.empty()) {
        const auto last = strings.size() - 1;
        check_string(last, [&] { return strings.get(last); });
    }

    std::vector<std::string_view> each;
    std::optional<DecodeError> first;
    for (std::size_t at = 0; at < strings.size(); ++at) {
        try {
            each.push_back(strings.get(at));
        } catch (const DecodeError& error) {
            first = error;
            break;
        }
    }
    try {
        const auto all = strings.to_vector();
        CHECK(!first.has_value() && all.size() == each.size());
        for (std::size_t at = 0; at < all.size(); ++at) {
            CHECK(all[at].data() == each[at].data() && all[at].size() == each[at].size());
        }
    } catch (const DecodeError& error) {
        CHECK(first.has_value() && error.kind() == first->kind() && error.position() == first->position());
    }

    for (const auto past : {strings.size(), SIZE_MAX}) {
        bool thrown = false;
        try {
            static_cast<void>(strings.get(past));
        } catch (const std::out_of_range&) {
            thrown = true;
        }
        CHECK(thrown);
    }
}

/// Reads every type at `position`, a field of a table there at `index`, and
/// structs of `struct_size` bytes and others
void check_position(const TableReader<false>& reader, std::size_t position, std::size_t index,
                    std::size_t struct_size) {
    const auto bytes = reader.bytes();
    const auto offset_type = reader.layout().offset_type();

    check_scalar<std::int8_t>(bytes, position, [&](std::size_t at) { return reader.get_int8(at); });
    check_scalar<std::uint8_t>(bytes, position, [&](std::size_t at) { return reader.get_uint8(at); });
    check_scalar<std::int16_t>(bytes, position, [&](std::size_t at) { return reader.get_int16(at); });
    check_scalar<std::uint16_t>(bytes, position, [&](std::size_t at) { return reader.get_uint16(at); });
    check_scalar<std::int32_t>(bytes, position, [&](std::size_t at) { return reader.get_int32(at); });
    check_scalar<std::uint32_t>(bytes, position, [&](std::size_t at) { return reader.get_uint32(at); });
    check_scalar<std::int64_t>(bytes, position, [&](std::size_t at) { return reader.get_int64(at); });
    check_scalar<std::uint64_t>(bytes, position, [&](std::size_t at) { return reader.get_uint64(at); });
    check_float16(bytes, position, [&](std::size_t at) { return reader.get_float16(at); });
    check_scalar<float>(bytes, position, [&](std::size_t at) { return reader.get_float32(at); });
    check_scalar<double>(bytes, position, [&](std::size_t at) { return reader.get_float64(at); });

    const auto at = [&](auto get) { return [&reader, get](std::size_t where) { return (reader.*get)(where); }; };
    check_array<std::int8_t>(bytes, offset_type, position, at(&TableReader<false>::get_int8_array));
    check_array<std::int16_t>(bytes, offset_type, position, at(&TableReader<false>::get_int16_array));
    check_array<std::uint16_t>(bytes, offset_type, position, at(&TableReader<false>::get_uint16_array));
    check_array<std::int32_t>(bytes, offset_type, position, at(&TableReader<false>::get_int32_array));
    check_array<std::uint32_t>(bytes, offset_type, position, at(&TableReader<false>::get_uint32_array));
    check_array<std::int64_t>(bytes, offset_type, position, at(&TableReader<false>::get_int64_array));
    check_array<std::uint64_t>(bytes, offset_type, position, at(&TableReader<false>::get_uint64_array));
    check_array<tafla::Float16>(bytes, offset_type, position, at(&TableReader<false>::get_float16_array));
    check_array<float>(bytes, offset_type, position, at(&TableReader<false>::get_float32_array));
    check_array<double>(bytes, offset_type, position, at(&TableReader<false>::get_float64_array));

    const auto string_bytes = array(bytes, offset_type, position, 1);
    check_view(bytes, [&] { return reader.get_uint8_array(position); }, string_bytes);

    // The same bytes as bools, each true where it isn't 0
    try {
        const auto bools = reader.get_bool_array(position);
        CHECK(string_bytes.has_value());
        CHECK(bools.size() == string_bytes->size());
        for (std::size_t element = 0; element < bools.size(); ++element) {
            CHECK(bools[element] == ((*string_bytes)[element] != 0));
        }
    } catch (const DecodeError& error) {
        check_error(bytes, error, !string_bytes.has_value());
    }

    try {
        const auto string = reader.get_string(position);
        CHECK(string_bytes.has_value());
        CHECK(static_cast<const void*>(string.data()) == static_cast<const void*>(string_bytes->data()));
        CHECK(tafla::detail::valid_utf8(string_bytes->data(), string_bytes->size()));
    } catch (const DecodeError& error) {
        CHECK(!string_bytes || !tafla::detail::valid_utf8(string_bytes->data(), string_bytes->size()));
        check_error(bytes, error, true);
    }

    const std::size_t remaining = bytes.size() > position ? bytes.size() - position : 0;
    check_view(bytes, [&] { return reader.get_table(position); }, range(bytes, position, remaining));
    for (const std::size_t size : {std::size_t{0}, std::size_t{1}, struct_size, remaining, remaining + 1, SIZE_MAX}) {
        check_view(bytes, [&] { return reader.get_struct(position, size); }, range(bytes, position, size));
        check_view(
            bytes, [&] { return reader.get_struct_array(position, size); }, array(bytes, offset_type, position, size));
    }

    for (const std::size_t field : {std::size_t{0}, index, SIZE_MAX}) {
        const auto slot_position = plus(position, times(field, tafla::offset_size(offset_type)));
        auto expected = slot(bytes, slot_position, offset_type);
        if (expected) {
            expected = plus(position, *expected);
        }
        check_result(bytes, [&] { return reader.field_offset(position, field); }, expected);
    }

    check_vector(reader, position);
    check_string_vector(reader, position);
}

}  // namespace

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data, std::size_t size) {
    if (size < 4) {
        return 0;
    }

    // The first bytes choose what to read, and the rest are the table
    const auto offset_type = kOffsetTypes[data[0] % kOffsetTypes.size()];
    const bool sized = (data[0] & 0x10) != 0;
    const bool far = (data[0] & 0x20) != 0;
    const Bytes bytes(data + 4, size - 4);
    const std::size_t position = far ? kFarPositions[data[1] % kFarPositions.size()] : data[1];
    const std::size_t index = data[2] == 0xff ? SIZE_MAX : data[2];

    auto layout = TableLayout().with_offset_type(offset_type);
    if (sized) {
        layout = layout.sized();
    }

    check_header(TableReader(bytes, layout), index);
    check_version(TableReader(bytes, layout.with_version(0)), index);
    check_position(TableReader(bytes, layout), position, index, data[3]);

    return 0;
}
