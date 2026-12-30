// The tables of the messages and structs of the example schemas, which
// `message_properties.hpp` and `struct_properties.hpp` check every property
// of, and the pieces that their entries are written with.
//
// C++20 can't list a type's members, so an entry writes by hand what it takes
// to compare the generated code with the tests' descriptions of tables. Each
// schema's entries lie in `<schema>_messages.hpp`:
//
//     struct Tiny : FixedFieldsMessage<fixed_fields::Tiny, fixed_fields::TinyFields> {
//         static constexpr std::string_view kName = "Tiny";
//
//         // Values of every field
//         static rc::Gen<Fields> values();
//         // Each field as the description of what `TableBuilder` writes for it
//         static std::vector<Field> describe(const Fields& fields);
//         // Each field as its getter reads it, with the items of vectors,
//         // of vectors of strings and of arrays of structs read `way`
//         static std::vector<Field> read(const Reader& tiny, Items way);
//     };
//
// A fields struct views its strings, arrays and vectors, so the entry of a
// message that has them generates values of its own, which own them, and
// calls `use` with fields that view them, while the values live:
//
//         static rc::Gen<Values> values();
//         template <class Use>
//         static void with_fields(const Values& values, Use use);
//
// The layout and version of a message's table are the generated `LAYOUT` and
// `FORMAT_VERSION`, which a test compares with the schema's attributes once.

#ifndef TAFLA_TEST_GENERATED_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_MESSAGES_HPP

#include <gtest/gtest.h>
#include <rapidcheck.h>

#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

#include "common/description.hpp"
#include "common/read_bits.hpp"

namespace tafla::test {

/// What the entry of every message holds: its generated reader and fields
/// struct. Each schema's base adds `kSchema`, the schema's name.
template <class ReaderType, class FieldsType>
struct Message {
    using Reader = ReaderType;
    using Fields = FieldsType;
};

/// What the entry of every struct holds: the generated struct. An entry adds
/// `kName`, `values()`, and `push_scalars()`, which appends the struct's
/// scalars to a description's, one after another, with a bool as its uint8,
/// an enum as its integer and a struct within the struct in its place.
template <class StructType>
struct StructEntry {
    using Struct = StructType;
};

/// The values that an entry generates: its fields struct, or values of its
/// own that the fields view
template <class M>
using ValuesOf = typename decltype(M::values())::ValueType;

/// Calls `use` with the fields of `values`: the values themselves where the
/// entry generates its fields struct, and otherwise the fields that the
/// entry's `with_fields()` makes of them
template <class M, class Use>
void with_fields(const ValuesOf<M>& values, Use use) {
    if constexpr (std::is_same_v<ValuesOf<M>, typename M::Fields>) {
        use(values);
    } else {
        M::with_fields(values, std::move(use));
    }
}

template <class Reader>
concept Versioned = requires { Reader::FORMAT_VERSION; };

/// The entries of a schema's messages or structs, in the order that it
/// declares them
template <class... Entries>
struct List {
    /// The entries, as GoogleTest instantiates typed tests with them
    using Types = ::testing::Types<Entries...>;

    static constexpr std::size_t kSize = sizeof...(Entries);

    static std::vector<std::string> names() {
        return {std::string(Entries::kName)...};
    }

    /// Calls `function.template operator()<Entry>()` with each entry
    template <class Function>
    static void for_each(Function function) {
        (function.template operator()<Entries>(), ...);
    }
};

namespace lists {

template <class Tuple>
struct ListOf;

template <class... Entries>
struct ListOf<std::tuple<Entries...>> {
    using type = List<Entries...>;
};

template <class Messages>
struct VersionedOf;

template <class... Entries>
struct VersionedOf<List<Entries...>> {
    using type = typename ListOf<decltype(std::tuple_cat(
        std::declval<
            std::conditional_t<Versioned<typename Entries::Reader>, std::tuple<Entries>, std::tuple<>>>()...))>::type;
};

}  // namespace lists

/// The entries of `Messages`, a `List`, whose messages are versioned
template <class Messages>
using VersionedMessages = typename lists::VersionedOf<Messages>::type;

/// The names of a list's entries, which name their tests
struct EntryNames {
    template <class Entry>
    static std::string GetName(int /*index*/) {
        return std::string(Entry::kName);
    }
};

// The layout and the versions of a message's table, as the generated code
// declares them

template <class Reader>
constexpr Layout layout_of() {
    return {Reader::LAYOUT.is_sized(), Reader::LAYOUT.is_versioned(), Reader::LAYOUT.offset_type()};
}

/// The version that the message's writer writes, if its layout has one
template <class Reader>
constexpr std::optional<std::uint32_t> version_of() {
    if constexpr (Versioned<Reader>) {
        return Reader::FORMAT_VERSION;
    } else {
        return std::nullopt;
    }
}

/// The first version that the message's reader reads, which is its own
/// unless the schema gives the message a `since`
template <class Reader>
constexpr std::optional<std::uint32_t> first_version_of() {
    if constexpr (requires { Reader::FIRST_VERSION; }) {
        return Reader::FIRST_VERSION;
    } else {
        return version_of<Reader>();
    }
}

/// How a test reads the items of a vector, of a vector of strings or of an
/// array of structs from the view that the getter returns: at once with
/// `to_vector()`, one at a time by index, or by iterating the view
enum class Items : std::uint8_t { collected, by_index, iterated };

inline constexpr Items kWays[] = {Items::collected, Items::by_index, Items::iterated};

constexpr std::string_view name_of(Items way) {
    switch (way) {
        case Items::collected:
            return "collected";
        case Items::by_index:
            return "by index";
        case Items::iterated:
            break;
    }
    return "iterated";
}

/// The item of a view at `index`: of an array of structs with `at()`, and of
/// a vector with `get()`
template <class View>
typename View::value_type item_at(const View& view, std::size_t index) {
    if constexpr (requires { view.at(index); }) {
        return view.at(index);
    } else {
        return view.get(index);
    }
}

template <class View>
std::vector<typename View::value_type> items_of(const View& view, Items way) {
    switch (way) {
        case Items::collected:
            return view.to_vector();
        case Items::by_index: {
            std::vector<typename View::value_type> items;
            for (std::size_t index = 0; index < view.size(); ++index) {
                items.push_back(item_at(view, index));
            }
            return items;
        }
        case Items::iterated:
            break;
    }
    return std::vector<typename View::value_type>(view.begin(), view.end());
}

/// The table that the message writes from `fields`, in its layout and
/// version
template <class M>
Table expected_table(const typename M::Fields& fields) {
    return {layout_of<typename M::Reader>(), version_of<typename M::Reader>(), M::describe(fields)};
}

/// The table that the message's reader reads from `bytes` through every
/// getter, with the version that their header holds
template <class M>
Table read_message(std::span<const std::uint8_t> bytes, Items way) {
    using Reader = typename M::Reader;
    const Reader reader(bytes);

    std::optional<std::uint32_t> version;
    if constexpr (Versioned<Reader>) {
        version = Reader::version_of(bytes);
    }
    return {layout_of<Reader>(), version, M::read(reader, way)};
}

/// What reading returned, or nothing for a decode error
template <class Read>
auto try_read(Read read) -> std::optional<decltype(read())> {
    try {
        return read();
    } catch (const DecodeError&) {
        return std::nullopt;
    }
}

// The pieces of the descriptions

/// A table nested with `set_table()` or in a vector, which has no header,
/// and the offset type that its schema declares
inline Nested item(std::vector<Field> fields, OffsetType offset_type = OffsetType::uint32) {
    return {Source::builder, {Layout::headerless(offset_type), std::nullopt, std::move(fields)}};
}

inline Field nested(std::vector<Field> fields) {
    return {TableField{item(std::move(fields)), std::nullopt}};
}

/// A vector of the tables that `describe` describes each of `items` as, of
/// `offset_type` offsets, aligned to `alignment` where its schema declares
/// it `(aligned)`
template <class Range, class Describe>
Field vector_field(const Range& items, Describe describe, OffsetType offset_type = OffsetType::uint32,
                   std::optional<Alignment> alignment = std::nullopt) {
    VectorField vector;
    vector.alignment = alignment;
    for (const auto& value : items) {
        vector.items.push_back(item(describe(value), offset_type));
    }
    return {std::move(vector)};
}

template <class T>
std::vector<T> vector_of(std::span<const T> values) {
    return {values.begin(), values.end()};
}

inline std::vector<std::string_view> views_of(const std::vector<std::string>& strings) {
    return {strings.begin(), strings.end()};
}

inline Field string_field(std::string_view string) {
    return {std::string(string)};
}

inline Field strings_field(std::span<const std::string_view> strings) {
    return {StringVectorField{{strings.begin(), strings.end()}}};
}

/// The strings of a vector of strings, read `way`
inline Field strings_read(const StringVector& view, Items way) {
    return strings_field(items_of(view, way));
}

inline Field absent() {
    return {Absent{}};
}

/// The description of a value that may be left out, or of an absent field
template <class T, class Describe>
Field described(const std::optional<T>& value, Describe describe) {
    return value ? describe(*value) : absent();
}

/// A scalar that a table may lack, as its getter and `has_<field>()` read it:
/// its value when the table holds it, and otherwise absent, when the getter
/// must return its default
inline Field scalar_read(Field value, bool held, const Field& default_value) {
    if (held) {
        return value;
    }
    if (!(value == default_value)) {
        throw std::logic_error("A scalar that the table doesn't hold read as other than its default");
    }
    return absent();
}

/// A float written as a float16: rounded to the nearest, and a NaN to the
/// quiet NaN of its sign
inline Field float16_field(float value) {
    return {Float16(value)};
}

/// A float16 as a getter or a struct reads it, the float that it widens to,
/// which must be one: its bits are a float16's, which a NaN keeps as its
/// payload. Its bits are compared, rather than rounded, which would hide a
/// float read wrong.
inline Field float16_read(float value) {
    const auto bits = std::bit_cast<std::uint32_t>(value);
    const auto float16 = std::isnan(value) ? Float16::from_bits(static_cast<std::uint16_t>(
                                                 ((bits >> 16) & 0x8000U) | 0x7c00U | ((bits >> 13) & 0x3ffU)))
                                           : Float16(value);
    if (widened_float16(float16.bits()) != bits) {
        throw std::logic_error("A float16 read as a float that no float16 widens to");
    }
    return {float16};
}

/// The integer that stores an enum's value, as C++23's `std::to_underlying()`
/// gives it
template <class E>
constexpr std::underlying_type_t<E> integer(E value) {
    return static_cast<std::underlying_type_t<E>>(value);
}

/// The scalars of a struct, as its entry `S` gives them
template <class S>
std::vector<Field> scalars_of(const typename S::Struct& value) {
    std::vector<Field> scalars;
    S::push_scalars(value, scalars);
    return scalars;
}

template <class S>
Field struct_field(const typename S::Struct& value) {
    return {Struct{scalars_of<S>(value)}};
}

/// An array of structs, each as the scalars that its entry `S` gives
template <class S, class Range>
Field struct_array_field(const Range& values) {
    StructArray array{struct_types(scalars_of<S>({})), {}};
    for (const auto& value : values) {
        array.items.push_back(scalars_of<S>(value));
    }
    return {std::move(array)};
}

}  // namespace tafla::test

#endif
