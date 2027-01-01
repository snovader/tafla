#include "common/strategy.hpp"

#include <algorithm>
#include <array>
#include <bit>
#include <iterator>
#include <limits>
#include <string>
#include <utility>
#include <vector>

namespace tafla::test::strategy {

namespace {

/// How deeply tables nest: the root's fields can hold tables whose fields
/// hold tables
constexpr unsigned kDepth = 2;

constexpr std::array kOffsetTypes = {OffsetType::uint8, OffsetType::uint16, OffsetType::uint32};

/// The fewest and the most bytes of a long value, far longer than the others,
/// as tables hold in ordinary use
constexpr std::size_t kLongValueMin = 128;
constexpr std::size_t kLongValueMax = 1024;

/// The most fields, array elements, characters, structs in an array, vector
/// items and strings in a vector of strings that a table holds, and whether
/// it holds long values. A table of `uint8` offsets, or nested in one, holds
/// few enough to fit in its 255 bytes more often than not, and others hold
/// enough for `uint16` lengths and offsets past 255.
struct Limits {
    std::size_t fields;
    std::size_t elements;
    std::size_t characters;
    std::size_t structs;
    std::size_t items;
    std::size_t strings;
    bool long_values;

    static Limits of(bool small) {
        if (small) {
            return {5, 6, 6, 2, 2, 3, false};
        }
        return {8, 24, 16, 6, 4, 6, true};
    }
};

/// Vectors of `min..=max` values of `values`
template <class T>
rc::Gen<std::vector<T>> vectors(std::size_t min, std::size_t max, rc::Gen<T> values) {
    return rc::gen::mapcat(rc::gen::inRange<std::size_t>(min, max + 1),
                           [values](std::size_t count) { return rc::gen::container<std::vector<T>>(count, values); });
}

/// Vectors of `0..=max` values of `values`
template <class T>
rc::Gen<std::vector<T>> vectors(std::size_t max, rc::Gen<T> values) {
    return vectors(0, max, std::move(values));
}

/// Integers across their range, and their limits and 0 more often than chance
template <class T>
rc::Gen<T> integers() {
    using Numbers = std::numeric_limits<T>;
    return rc::gen::weightedOneOf<T>({
        {1, rc::gen::element<T>(Numbers::min(), T{0}, Numbers::max())},
        {3, rc::gen::arbitrary<T>()},
    });
}

template <class T>
rc::Gen<T> floats() {
    using Bits = detail::BitsOf<T>;
    using Numbers = std::numeric_limits<T>;
    constexpr Bits sign = Bits{1} << (sizeof(T) * 8 - 1);

    const std::vector<T> special = {
        -T{0},
        Numbers::quiet_NaN(),
        std::bit_cast<T>(static_cast<Bits>(std::bit_cast<Bits>(Numbers::quiet_NaN()) | sign)),
        Numbers::infinity(),
        -Numbers::infinity(),
        Numbers::lowest(),
        Numbers::max(),
        Numbers::min(),
        Numbers::denorm_min(),
    };

    // Any bits make a float of every class, signaling NaNs among them
    return rc::gen::weightedOneOf<T>({
        {1, rc::gen::elementOf(special)},
        {3, rc::gen::map(rc::gen::arbitrary<Bits>(), [](Bits bits) { return std::bit_cast<T>(bits); })},
    });
}

/// Float16s like `float16()`'s, with every NaN the quiet NaN of its sign,
/// which a float16 set as a float is written as
rc::Gen<Float16> quiet_float16s() {
    return rc::gen::map(float16(), [](Float16 value) { return Float16(value.to_float()); });
}

template <class T>
rc::Gen<Field> fields_of(rc::Gen<T> values) {
    return rc::gen::map(std::move(values), [](T value) { return Field{std::move(value)}; });
}

/// Arrays of up to `max` bools, empty too
rc::Gen<Field> bool_arrays(std::size_t max) {
    return rc::gen::map(vectors(max, rc::gen::arbitrary<bool>()), [](const std::vector<bool>& values) {
        Bools bools(values.size());
        std::ranges::copy(values, bools.begin());
        return Field{std::move(bools)};
    });
}

/// Scalar fields of a type
rc::Gen<Field> scalar(ScalarType type) {
    switch (type) {
        case ScalarType::int8:
            return fields_of(integers<std::int8_t>());
        case ScalarType::uint8:
            return fields_of(integers<std::uint8_t>());
        case ScalarType::int16:
            return fields_of(integers<std::int16_t>());
        case ScalarType::uint16:
            return fields_of(integers<std::uint16_t>());
        case ScalarType::int32:
            return fields_of(integers<std::int32_t>());
        case ScalarType::uint32:
            return fields_of(integers<std::uint32_t>());
        case ScalarType::int64:
            return fields_of(integers<std::int64_t>());
        case ScalarType::uint64:
            return fields_of(integers<std::uint64_t>());
        case ScalarType::float16:
            return fields_of(quiet_float16s());
        case ScalarType::float32:
            return fields_of(float32());
        case ScalarType::float64:
            break;
    }
    return fields_of(float64());
}

void append_utf8(std::string& string, char32_t character) {
    const auto code = static_cast<std::uint32_t>(character);
    if (code < 0x80) {
        string += static_cast<char>(code);
    } else if (code < 0x800) {
        string += static_cast<char>(0xc0 | (code >> 6));
        string += static_cast<char>(0x80 | (code & 0x3f));
    } else if (code < 0x10000) {
        string += static_cast<char>(0xe0 | (code >> 12));
        string += static_cast<char>(0x80 | ((code >> 6) & 0x3f));
        string += static_cast<char>(0x80 | (code & 0x3f));
    } else {
        string += static_cast<char>(0xf0 | (code >> 18));
        string += static_cast<char>(0x80 | ((code >> 12) & 0x3f));
        string += static_cast<char>(0x80 | ((code >> 6) & 0x3f));
        string += static_cast<char>(0x80 | (code & 0x3f));
    }
}

/// Characters of ASCII, of two, three and four bytes in UTF-8, and U+FEFF
rc::Gen<char32_t> character() {
    // Three bytes, skipping the surrogates, which aren't characters
    const auto three_bytes = rc::gen::map(rc::gen::inRange<char32_t>(0x800, 0x10000 - 0x800), [](char32_t code) {
        return code >= 0xd800 ? static_cast<char32_t>(code + 0x800) : code;
    });
    return rc::gen::weightedOneOf<char32_t>({
        {3, rc::gen::inRange<char32_t>(U'a', U'z' + 1)},
        {1, rc::gen::just(U'﻿')},
        {1, rc::gen::inRange<char32_t>(0x80, 0x800)},
        {1, three_bytes},
        {1, rc::gen::inRange<char32_t>(0x10000, 0x110000)},
    });
}

/// Strings of `min` to `max` characters
rc::Gen<std::string> strings_of(std::size_t min, std::size_t max) {
    return rc::gen::map(vectors(min, max, character()), [](const std::vector<char32_t>& codes) {
        std::string string;
        for (auto code : codes) {
            append_utf8(string, code);
        }
        return string;
    });
}

}  // namespace

rc::Gen<std::string> strings(std::size_t characters) {
    return strings_of(0, characters);
}

namespace {

/// The types of the scalars of a struct, of `min` to `max`
rc::Gen<std::vector<ScalarType>> struct_scalar_types(std::size_t min = 1, std::size_t max = 4) {
    return rc::gen::mapcat(rc::gen::inRange<std::size_t>(min, max + 1), [](std::size_t count) {
        const std::vector<ScalarType> types(std::begin(kScalarTypes), std::end(kScalarTypes));
        return rc::gen::container<std::vector<ScalarType>>(count, rc::gen::elementOf(types));
    });
}

/// The scalars of a struct of `types`
rc::Gen<std::vector<Field>> struct_scalars(const std::vector<ScalarType>& types) {
    return rc::gen::exec([types] {
        std::vector<Field> scalars;
        for (auto type : types) {
            scalars.push_back(*scalar(type));
        }
        return scalars;
    });
}

/// Structs of the scalars of the types that `types` generates
rc::Gen<Field> structs_of(rc::Gen<std::vector<ScalarType>> types) {
    return rc::gen::mapcat(std::move(types), [](const std::vector<ScalarType>& scalar_types) {
        return rc::gen::map(struct_scalars(scalar_types),
                            [](std::vector<Field> scalars) { return Field{Struct{std::move(scalars)}}; });
    });
}

/// Structs of one to four scalars of any types
rc::Gen<Field> struct_field() {
    return structs_of(struct_scalar_types());
}

/// Arrays of `min` to `max` structs of `types`
rc::Gen<Field> struct_array_of(const std::vector<ScalarType>& types, std::size_t min, std::size_t max) {
    return rc::gen::map(vectors(min, max, struct_scalars(types)), [types](std::vector<std::vector<Field>> items) {
        return Field{StructArray{types, std::move(items)}};
    });
}

/// Arrays of up to `structs` structs of the same scalars, empty too
rc::Gen<Field> struct_array(std::size_t structs) {
    return rc::gen::mapcat(struct_scalar_types(), [structs](const std::vector<ScalarType>& types) {
        return struct_array_of(types, 0, structs);
    });
}

/// Arrays of `values` of a long value's bytes
template <class T>
rc::Gen<Field> long_array(rc::Gen<T> values) {
    return fields_of(vectors(kLongValueMin / sizeof(T), kLongValueMax / sizeof(T), std::move(values)));
}

/// Arrays of structs of the same one to four scalars, of a long value's bytes
rc::Gen<Field> long_struct_array() {
    return rc::gen::mapcat(struct_scalar_types(), [](const std::vector<ScalarType>& types) {
        const auto size = struct_size(types);
        return struct_array_of(types, (kLongValueMin + size - 1) / size, kLongValueMax / size);
    });
}

/// Structs of 64 to 160 scalars and of a long value's bytes: of 4.2 bytes on
/// average, they're about 270 to 670 bytes, so that next to none are
/// discarded
rc::Gen<Field> long_struct() {
    return structs_of(rc::gen::suchThat(struct_scalar_types(64, 160), [](const std::vector<ScalarType>& types) {
        const auto size = struct_size(types);
        return size >= kLongValueMin && size <= kLongValueMax;
    }));
}

/// Values of 128 to 1,024 bytes, arrays, strings, structs and arrays of
/// structs, and vectors of one to four such strings. A string of 128 to 256
/// characters, of one to four bytes each, is that long.
rc::Gen<Field> long_value() {
    const auto long_strings = strings_of(kLongValueMin, kLongValueMax / 4);
    const auto string_vectors = rc::gen::map(vectors(1, 4, long_strings), [](std::vector<std::string> strings) {
        return Field{StringVectorField{std::move(strings)}};
    });

    return rc::gen::oneOf(long_array(integers<std::int8_t>()), long_array(integers<std::uint8_t>()),
                          long_array(integers<std::int16_t>()), long_array(integers<std::uint16_t>()),
                          long_array(integers<std::int32_t>()), long_array(integers<std::uint32_t>()),
                          long_array(integers<std::int64_t>()), long_array(integers<std::uint64_t>()),
                          long_array(float16()), long_array(float32()), long_array(float64()), fields_of(long_strings),
                          long_struct(), long_struct_array(), string_vectors);
}

/// Scalars, arrays, strings and structs, which hold values rather than tables
rc::Gen<Field> value(Limits limits) {
    const auto elements = limits.elements;
    const auto scalars = rc::gen::oneOf(
        scalar(ScalarType::int8), scalar(ScalarType::uint8), scalar(ScalarType::int16), scalar(ScalarType::uint16),
        scalar(ScalarType::int32), scalar(ScalarType::uint32), scalar(ScalarType::int64), scalar(ScalarType::uint64),
        scalar(ScalarType::float16), scalar(ScalarType::float32), scalar(ScalarType::float64));
    const auto arrays = rc::gen::oneOf(
        fields_of(vectors(elements, integers<std::int8_t>())), fields_of(vectors(elements, integers<std::uint8_t>())),
        fields_of(vectors(elements, integers<std::int16_t>())), fields_of(vectors(elements, integers<std::uint16_t>())),
        fields_of(vectors(elements, integers<std::int32_t>())), fields_of(vectors(elements, integers<std::uint32_t>())),
        fields_of(vectors(elements, integers<std::int64_t>())), fields_of(vectors(elements, integers<std::uint64_t>())),
        fields_of(vectors(elements, float16())), fields_of(vectors(elements, float32())),
        fields_of(vectors(elements, float64())), bool_arrays(elements));

    // Vectors of strings, empty too, and of empty strings
    const auto string_vectors =
        rc::gen::map(vectors(limits.strings, strings(limits.characters)),
                     [](std::vector<std::string> strings) { return Field{StringVectorField{std::move(strings)}}; });

    // Each type of scalar and of array, bools among them, as likely as any
    // other, and strings, vectors of strings, structs and arrays of structs
    // each as likely as three of them
    auto values = rc::gen::weightedOneOf<Field>({
        {11, scalars},
        {12, arrays},
        {3, fields_of(strings(limits.characters))},
        {3, struct_field()},
        {3, struct_array(limits.structs)},
        {3, string_vectors},
    });
    if (!limits.long_values) {
        return values;
    }

    // And long values as likely as strings
    return rc::gen::weightedOneOf<Field>({{35, std::move(values)}, {3, long_value()}});
}

/// The generators of scalars, arrays, strings and structs, which a generator
/// of tables creates once for all its fields
struct Values {
    rc::Gen<Field> large = value(Limits::of(false));
    rc::Gen<Field> small = value(Limits::of(true));

    [[nodiscard]] rc::Gen<Field> of(bool is_small) const {
        return is_small ? small : large;
    }
};

const Values& values() {
    static const Values values;
    return values;
}

rc::Gen<Table> tables_of(rc::Gen<Layout> layouts, unsigned depth, bool small);

rc::Gen<Nested> nested(rc::Gen<Layout> layouts, unsigned depth, bool small) {
    const auto sources = rc::gen::element(Source::builder, Source::bytes);
    return rc::gen::map(
        rc::gen::tuple(sources, tables_of(std::move(layouts), depth, small)),
        [](std::tuple<Source, Table> nested) { return Nested{std::get<0>(nested), std::move(std::get<1>(nested))}; });
}

/// Tables nested with `set_table()`, which have no header, from their
/// builders or bytes, aligned by default or explicitly. They're read in place
/// when their offsets are as wide as their parent's, as they are more often
/// than not.
rc::Gen<Field> nested_table(OffsetType parent, unsigned depth, bool small) {
    const auto offset_types = rc::gen::weightedOneOf<OffsetType>({{2, rc::gen::just(parent)}, {1, offset_type()}});
    const auto layouts = rc::gen::map(offset_types, Layout::headerless);
    const auto alignments = rc::gen::weightedOneOf<std::optional<Alignment>>({
        {1, rc::gen::just(std::optional<Alignment>())},
        {1, rc::gen::map(alignment(), [](Alignment value) { return std::optional<Alignment>(value); })},
    });

    return rc::gen::map(rc::gen::tuple(nested(layouts, depth, small), alignments),
                        [](std::tuple<Nested, std::optional<Alignment>> table) {
                            return Field{TableField{std::move(std::get<0>(table)), std::get<1>(table)}};
                        });
}

/// Vectors of tables of any layout, from their builders or bytes, whose
/// items are aligned as often as not, to 1 byte among the alignments
rc::Gen<Field> vector(unsigned depth, bool small) {
    const auto alignments = rc::gen::weightedOneOf<std::optional<Alignment>>({
        {1, rc::gen::just(std::optional<Alignment>())},
        {1, rc::gen::map(alignment(), [](Alignment value) { return std::optional<Alignment>(value); })},
    });

    return rc::gen::map(rc::gen::tuple(vectors(Limits::of(small).items, nested(layout(), depth, small)), alignments),
                        [](std::tuple<std::vector<Nested>, std::optional<Alignment>> vector) {
                            return Field{VectorField{std::move(std::get<0>(vector)), std::get<1>(vector)}};
                        });
}

/// Fields of every type, and tables nested `depth` deep
rc::Gen<Field> field(OffsetType offset_type, unsigned depth, bool small) {
    if (depth == 0) {
        return values().of(small);
    }

    return rc::gen::weightedOneOf<Field>({
        {8, values().of(small)},
        {1, nested_table(offset_type, depth - 1, small)},
        {1, vector(depth - 1, small)},
    });
}

/// Versions that fit in the layout's slot, from 0 to its limit, for a
/// versioned layout
rc::Gen<std::optional<std::uint32_t>> version(const Layout& layout) {
    if (!layout.versioned) {
        return rc::gen::just(std::optional<std::uint32_t>());
    }

    const auto max = max_value(layout.offset_type);
    const auto versions = rc::gen::weightedOneOf<std::uint32_t>({
        {1, rc::gen::element<std::uint32_t>(0, max)},
        {1, rc::gen::map(rc::gen::arbitrary<std::uint32_t>(),
                         [max](std::uint32_t version) { return max == UINT32_MAX ? version : version % (max + 1); })},
    });
    return rc::gen::map(versions, [](std::uint32_t value) { return std::optional<std::uint32_t>(value); });
}

/// The longest that a field can be in a table of `width`-byte offsets, with
/// the most padding that it can need
std::uint64_t longest(const Field& field, std::uint64_t width);

std::uint64_t longest_table(const Table& table) {
    const std::uint64_t width = offset_size(table.layout.offset_type);
    std::uint64_t length = table.layout.header_size();
    for (const auto& field : table.fields) {
        length += width + longest(field, width);
    }
    return length;
}

std::uint64_t longest(const Field& field, std::uint64_t width) {
    return std::visit(
        [width](const auto& value) -> std::uint64_t {
            using T = std::decay_t<decltype(value)>;
            if constexpr (kScalar<T>) {
                return sizeof(T);
            } else if constexpr (std::is_same_v<T, Bool>) {
                return 1;
            } else if constexpr (std::is_same_v<T, Absent>) {
                return 0;
            } else if constexpr (std::is_same_v<T, std::string>) {
                return width + value.size();
            } else if constexpr (std::is_same_v<T, Struct>) {
                return struct_size(struct_types(value.scalars));
            } else if constexpr (std::is_same_v<T, StructArray>) {
                const std::uint64_t size = struct_size(value.types);
                const std::uint64_t alignment = alignment_bytes(struct_alignment(value.types));
                return alignment - 1 + width + value.items.size() * size;
            } else if constexpr (std::is_same_v<T, TableField>) {
                return 7 + longest_table(value.nested.table);
            } else if constexpr (std::is_same_v<T, VectorField>) {
                std::uint64_t length = width;
                for (const auto& item : value.items) {
                    length += width + 7 + longest_table(item.table);
                }
                return length;
            } else if constexpr (std::is_same_v<T, StringVectorField>) {
                std::uint64_t length = width;
                for (const auto& string : value.strings) {
                    length += width + string.size();
                }
                return length;
            } else {
                const std::uint64_t size = sizeof(typename T::value_type);
                return size - 1 + width + value.size() * size;
            }
        },
        field.value);
}

/// Keeps the table's first fields that surely fit in its offset type, as many
/// as its header and their longest lengths leave room for. The tables nested
/// in it were fitted to theirs.
Table fitted(Table table) {
    const std::uint64_t width = offset_size(table.layout.offset_type);
    const std::uint64_t max = max_value(table.layout.offset_type);

    std::uint64_t length = table.layout.header_size();
    std::size_t fits = 0;
    for (const auto& field : table.fields) {
        length += width + longest(field, width);
        if (length > max) {
            break;
        }
        ++fits;
    }

    table.fields.resize(fits);
    return table;
}

/// Tables of `layouts` whose fields hold tables `depth` deep, and hold few
/// values when `small`
rc::Gen<Table> tables_of(rc::Gen<Layout> layouts, unsigned depth, bool small) {
    // The fields of each offset type, created once rather than for each table
    std::vector<rc::Gen<std::vector<Field>>> fields_of_type;
    for (auto type : kOffsetTypes) {
        const bool is_small = small || type == OffsetType::uint8;
        fields_of_type.push_back(vectors(Limits::of(is_small).fields, field(type, depth, is_small)));
    }

    return rc::gen::mapcat(std::move(layouts), [fields_of_type](const Layout& layout) {
        const auto index = static_cast<std::size_t>(layout.offset_type);
        return rc::gen::map(rc::gen::tuple(version(layout), fields_of_type[index]),
                            [layout](std::tuple<std::optional<std::uint32_t>, std::vector<Field>> parts) {
                                return fitted(Table{layout, std::get<0>(parts), std::move(std::get<1>(parts))});
                            });
    });
}

}  // namespace

rc::Gen<Table> table() {
    return tables(layout());
}

rc::Gen<Table> tables(rc::Gen<Layout> layouts) {
    // At RapidCheck's nominal size, which its counts and numbers would
    // otherwise scale down in early tests, so that every test draws from the
    // whole of each range, as proptest does
    return rc::gen::resize(rc::kNominalSize, tables_of(std::move(layouts), kDepth, false));
}

rc::Gen<Layout> layout() {
    return layouts(offset_type());
}

rc::Gen<Layout> layouts(rc::Gen<OffsetType> offset_types) {
    return rc::gen::map(rc::gen::tuple(rc::gen::arbitrary<bool>(), rc::gen::arbitrary<bool>(), offset_types),
                        [](std::tuple<bool, bool, OffsetType> parts) {
                            return Layout{std::get<0>(parts), std::get<1>(parts), std::get<2>(parts)};
                        });
}

rc::Gen<Alignment> alignment() {
    return rc::gen::element(Alignment::one, Alignment::two, Alignment::four, Alignment::eight);
}

rc::Gen<OffsetType> offset_type() {
    return rc::gen::elementOf(kOffsetTypes);
}

rc::Gen<float> float32() {
    return rc::gen::resize(rc::kNominalSize, floats<float>());
}

rc::Gen<double> float64() {
    return rc::gen::resize(rc::kNominalSize, floats<double>());
}

rc::Gen<Float16> float16() {
    const std::vector<Float16> special = {
        Float16(-0.0F),
        Float16::from_bits(0x7e00),
        Float16::from_bits(0xfe00),
        Float16::from_bits(0x7c00),
        Float16::from_bits(0xfc00),
        Float16(65504.0F),
        Float16(-65504.0F),
        Float16(0x1p-14F),
        Float16::from_bits(1),
    };

    // Any bits make a float16 of every class, signalling NaNs among them
    return rc::gen::resize(rc::kNominalSize,
                           rc::gen::weightedOneOf<Float16>({
                               {1, rc::gen::elementOf(special)},
                               {3, rc::gen::map(rc::gen::arbitrary<std::uint16_t>(), Float16::from_bits)},
                           }));
}

}  // namespace tafla::test::strategy
