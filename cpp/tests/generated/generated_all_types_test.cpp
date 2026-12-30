// The code generated from `schemas/all_types.tafla`, of every type of field,
// takes the properties of every message and struct, which
// `message_properties.hpp` and `struct_properties.hpp` check. An array of
// bools and of float16s is read in place, a float16 is rounded, a generic
// fields struct writes arrays of structs and enums from views of the
// caller's own items, an enum is the integer that the schema names, and any
// integer of its type reads as one of its values.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <bit>
#include <cstdint>
#include <limits>
#include <ranges>
#include <span>
#include <stdexcept>
#include <type_traits>
#include <utility>
#include <vector>

#include "all_types_messages.hpp"
#include "common/given_bytes.hpp"
#include "message_properties.hpp"
#include "struct_properties.hpp"

namespace tafla::test {
namespace {

INSTANTIATE_TYPED_TEST_SUITE_P(AllTypes, GeneratedMessage, AllTypesMessages::Types, EntryNames);
INSTANTIATE_TYPED_TEST_SUITE_P(AllTypes, GeneratedStruct, AllTypesStructs::Types, EntryNames);

// The schema has no versioned message, and GoogleTest can't instantiate
// tests with no types
static_assert(VersionedMessages<AllTypesMessages>::kSize == 0, "Instantiate GeneratedVersionedMessage");
GTEST_ALLOW_UNINSTANTIATED_PARAMETERIZED_TEST(GeneratedVersionedMessage);

TEST(GeneratedAllTypes, ListsEveryMessageAndStruct) {
    expect_lists_every_message_and_struct<AllTypesMessages, AllTypesStructs>("all_types");
}

/// A nested struct with scalars of every width, including an unaligned -0
TEST(GeneratedAllTypes, AStructHasTheSameBytesAtCompileTimeAndAtRunTime) {
    constexpr all_types::Mark mark{.level = all_types::Level::medium,
                                   .change = all_types::Change::least,
                                   .weight = -0.0F,
                                   .extent = all_types::Extent::least,
                                   .turn = {all_types::Direction::backward, all_types::Mask::beyond_float64}};
    constexpr std::array<std::uint8_t, 24> bytes{
        1,                                      // level
        0,    0x80,                             // change
        0,    0,    0, 0x80,                    // weight
        0,    0,    0, 0,    0, 0, 0,    0x80,  // extent
        0xff,                                   // turn.direction
        1,    0,    0, 0,    0, 0, 0x20, 0,     // turn.mask
    };

    static_assert(std::ranges::equal(all_types::Mark::array_to_bytes(std::array{mark}), bytes));
    constexpr auto read = all_types::Mark::read(bytes);
    static_assert(read == mark);
    static_assert(std::bit_cast<std::uint32_t>(read.weight) == 0x8000'0000U);

    std::array<std::uint8_t, all_types::Mark::SIZE> written;
    mark.to_bytes(written.data());
    EXPECT_EQ(written, bytes);
}

/// The getter of an array of bools returns its bytes in place, 1 or 0 for
/// each bool written, which read as true where they aren't 0
TEST(GeneratedAllTypes, ArraysOfBoolsAreReadAsTheirBytesInPlace) {
    const bool values[] = {true, false, true};
    auto bytes = all_types::ArraysFields{.bool_ = values}.serialize().to_vector();

    const auto in_place = all_types::Arrays(bytes).bool_();
    EXPECT_GE(in_place.data(), bytes.data());
    EXPECT_LE(in_place.data() + in_place.size(), bytes.data() + bytes.size());
    EXPECT_EQ(vector_of(in_place), (std::vector<std::uint8_t>{1, 0, 1}));

    bytes[static_cast<std::size_t>(in_place.data() - bytes.data())] = 0x80;
    EXPECT_EQ(Bools::from_bytes(all_types::Arrays(bytes).bool_()), (Bools{true, false, true}));
}

/// A float16 is written rounded from its float, in a table and in a struct,
/// where a NaN loses its payload, and read as the float16 that it rounds to,
/// and the getter of an array of them returns their bits in place
TEST(GeneratedAllTypes, Float16sAreRoundedAndTheirArraysReadInPlace) {
    const auto scalars = all_types::ScalarsFields{.float16 = 0.1F}.serialize().to_vector();
    EXPECT_EQ(all_types::Scalars(scalars).float16(), 0.0999755859375F);

    std::vector<std::uint8_t> packed(all_types::Packed::SIZE);
    all_types::Packed{.float16 = 65520.0F}.to_bytes(packed.data());
    EXPECT_EQ(all_types::Packed::read(packed).float16, std::numeric_limits<float>::infinity());
    all_types::Packed{.float16 = Float16::from_bits(0xfd01).to_float()}.to_bytes(packed.data());
    EXPECT_EQ(std::bit_cast<std::uint32_t>(all_types::Packed::read(packed).float16), 0xffc0'0000U);

    const std::vector<Float16> values{Float16::from_bits(0x7d01), Float16(-0.0F)};
    const auto arrays = all_types::ArraysFields{.float16 = values}.serialize().to_vector();
    const auto in_place = all_types::Arrays(arrays).float16();
    ASSERT_EQ(in_place.size(), 2U);
    EXPECT_GE(in_place.bytes().data(), arrays.data());
    EXPECT_LE(in_place.bytes().data() + in_place.bytes().size(), arrays.data() + arrays.size());
    EXPECT_EQ(in_place[0].bits(), 0x7d01);
    EXPECT_EQ(in_place[1].bits(), 0x8000);
}

/// A documented struct of the caller's own, which converts into the generated
/// struct
struct OwnDocumented {
    std::uint8_t one;
    std::uint16_t two;
    std::uint32_t undocumented;

    operator all_types::Documented() const {
        return {.one = one, .two = two, .undocumented = undocumented};
    }
};

/// The generic fields struct writes views of the caller's own items, which it
/// converts into the structs as it writes them, as `StructsFields` writes
/// spans of the structs: through the items' own conversion, through
/// `std::views::transform()`, and with a view's default, a span of the
/// structs, for an array that it isn't given
RC_GTEST_PROP(GeneratedAllTypes, ArraysOfStructsAreWrittenFromViewsOfOtherItemsAsFromTheStructs, ()) {
    const auto owned = *all_types_messages::Structs::values();
    std::vector<OwnDocumented> documented;
    for (const auto& item : owned.documented) {
        documented.push_back({.one = item.one, .two = item.two, .undocumented = item.undocumented});
    }
    std::vector<std::pair<all_types::Point, all_types::Point>> segments;
    for (const auto& segment : owned.segments) {
        segments.emplace_back(segment.start, segment.end);
    }
    const auto segment_of = [](const auto& pair) {
        return all_types::Segment{.start = pair.first, .end = pair.second};
    };

    const all_types::generic::StructsFields fields{
        .packed = owned.packed,
        .documented = std::span<const OwnDocumented>(documented),
        .segment = owned.segment,
        .segments = segments | std::views::transform(segment_of),
        .path = {.start = owned.start, .points = owned.points},
    };
    const auto bytes = fields.serialize();
    RC_ASSERT(bytes == owned.fields().serialize());
    RC_ASSERT(written_into_any_bytes(fields, bytes.span()));

    const all_types::generic::StructsFields defaulted{.segments = segments | std::views::transform(segment_of),
                                                      .path = {}};
    const auto from_spans = all_types::StructsFields{.segments = owned.segments, .path = {}}.serialize();
    RC_ASSERT(defaulted.serialize() == from_spans);
}

/// Each enum's values are constants of its integer type, the integers that
/// the schema gives them, at the limits of each type too, and those named
/// after keywords take a `_`
TEST(GeneratedAllTypes, EnumValuesAreTheIntegersThatTheSchemaNames) {
    static_assert(std::is_same_v<std::underlying_type_t<all_types::Level>, std::uint8_t>);
    static_assert(std::to_underlying(all_types::Level::low) == 0);
    static_assert(std::to_underlying(all_types::Level::medium) == 1);
    static_assert(std::to_underlying(all_types::Level::high) == 2);

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Direction>, std::int8_t>);
    static_assert(std::to_underlying(all_types::Direction::backward) == -1);
    static_assert(std::to_underlying(all_types::Direction::none) == 0);
    static_assert(std::to_underlying(all_types::Direction::forward) == 1);
    static_assert(std::to_underlying(all_types::Direction::furthest_back) == std::numeric_limits<std::int8_t>::min());

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Unit>, std::uint16_t>);
    static_assert(std::to_underlying(all_types::Unit::last) == std::numeric_limits<std::uint16_t>::max());
    static_assert(std::to_underlying(all_types::Unit::first) == 0);
    static_assert(std::to_underlying(all_types::Unit::v_2) == 2);

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Change>, std::int16_t>);
    static_assert(std::to_underlying(all_types::Change::least) == std::numeric_limits<std::int16_t>::min());
    static_assert(std::to_underlying(all_types::Change::greatest) == std::numeric_limits<std::int16_t>::max());

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Status>, std::uint32_t>);
    static_assert(std::to_underlying(all_types::Status::ok) == 0U);
    static_assert(std::to_underlying(all_types::Status::not_found) == 404U);
    static_assert(std::to_underlying(all_types::Status::greatest) == std::numeric_limits<std::uint32_t>::max());

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Sign>, std::int32_t>);
    static_assert(std::to_underlying(all_types::Sign::least) == std::numeric_limits<std::int32_t>::min());
    static_assert(std::to_underlying(all_types::Sign::greatest) == std::numeric_limits<std::int32_t>::max());

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Mask>, std::uint64_t>);
    static_assert(std::to_underlying(all_types::Mask::none) == 0U);
    static_assert(std::to_underlying(all_types::Mask::one) == 1U);
    static_assert(std::to_underlying(all_types::Mask::beyond_float64) == 9'007'199'254'740'993U);
    static_assert(std::to_underlying(all_types::Mask::all) == std::numeric_limits<std::uint64_t>::max());

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Extent>, std::int64_t>);
    static_assert(std::to_underlying(all_types::Extent::least) == std::numeric_limits<std::int64_t>::min());
    static_assert(std::to_underlying(all_types::Extent::zero) == 0);
    static_assert(std::to_underlying(all_types::Extent::greatest) == std::numeric_limits<std::int64_t>::max());

    static_assert(std::is_same_v<std::underlying_type_t<all_types::Word>, std::uint8_t>);
    static_assert(std::to_underlying(all_types::Word::class_) == 0);
    static_assert(std::to_underlying(all_types::Word::default_) == 1);
    static_assert(std::to_underlying(all_types::Word::in) == 2);
    static_assert(std::to_underlying(all_types::Word::match) == 3);
    static_assert(std::to_underlying(all_types::Word::self) == 4);
    static_assert(std::to_underlying(all_types::Word::type) == 5);
    static_assert(std::to_underlying(all_types::Word::true_) == 6);
    static_assert(std::to_underlying(all_types::Word::null) == 7);
    static_assert(std::to_underlying(all_types::Word::none) == 8);
    static_assert(std::to_underlying(all_types::Word::init) == 9);
    static_assert(std::to_underlying(all_types::Word::new_) == 10);
    static_assert(std::to_underlying(all_types::Word::name) == 11);
    static_assert(std::to_underlying(all_types::Word::value) == 12);
}

/// The getters of enums return them, and fields structs and structs hold
/// them, where an array of enums is one of their integers
TEST(GeneratedAllTypes, FieldsOfEnumsAreTheEnumsAndArraysOfThemTheirIntegers) {
    using Enums = all_types::Enums;
    static_assert(std::is_same_v<decltype(std::declval<Enums>().level()), all_types::Level>);
    static_assert(std::is_same_v<decltype(std::declval<Enums>().extent()), all_types::Extent>);
    static_assert(std::is_same_v<decltype(std::declval<Enums>().levels()), std::span<const std::uint8_t>>);
    static_assert(std::is_same_v<decltype(std::declval<Enums>().units()), ArrayView<std::uint16_t>>);
    static_assert(std::is_same_v<decltype(std::declval<all_types::Step>().level()), all_types::Level>);

    static_assert(std::is_same_v<decltype(all_types::EnumsFields::mask), all_types::Mask>);
    static_assert(std::is_same_v<decltype(all_types::EnumsFields::masks), std::span<const std::uint64_t>>);
    static_assert(std::is_same_v<decltype(all_types::StepFields::level), all_types::Level>);
    static_assert(std::is_same_v<decltype(all_types::Mark::change), all_types::Change>);
    static_assert(std::is_same_v<decltype(all_types::Turn::direction), all_types::Direction>);
}

/// The generic fields struct writes the enums of the caller's own items, which
/// it converts as it writes them, as `EnumsFields` writes those of their
/// fields
RC_GTEST_PROP(GeneratedAllTypes, EnumsAreWrittenFromViewsOfOtherItemsAsFromTheirFields, ()) {
    using Enums = all_types_messages::Enums;
    const auto owned = *Enums::values();
    std::vector<all_types::StepFields> steps;
    for (const auto& step : owned.steps) {
        steps.push_back(Enums::step_fields(step));
    }
    auto view = owned.steps | std::views::transform(Enums::step_fields);
    using GenericFields = all_types::generic::EnumsFields<std::span<const all_types::Mark>, decltype(view)>;

    const auto expected = owned.fields(steps).serialize();
    const auto fields = owned.fields<GenericFields>(view);
    RC_ASSERT(fields.serialize() == expected);
    RC_ASSERT(written_into_any_bytes(fields, expected.span()));
}

/// The values that an enum names are written as the integers that the schema
/// gives them
TEST(GeneratedAllTypes, TheValuesThatAnEnumNamesAreWrittenAsTheirIntegers) {
    const all_types::Mark mark{
        .level = all_types::Level::high,
        .change = all_types::Change::least,
        .weight = 0.5F,
        .extent = all_types::Extent::greatest,
        .turn = {.direction = all_types::Direction::backward, .mask = all_types::Mask::beyond_float64},
    };
    std::vector<std::uint8_t> bytes(all_types::Mark::SIZE);
    mark.to_bytes(bytes.data());

    const std::vector<Field> scalars{
        {std::uint8_t{2}},
        {std::int16_t{-32'768}},
        {0.5F},
        {std::numeric_limits<std::int64_t>::max()},
        {std::int8_t{-1}},
        {std::uint64_t{9'007'199'254'740'993U}},
    };
    EXPECT_EQ(bytes, struct_bytes(scalars));
    EXPECT_EQ(all_types::Mark::read(bytes), mark);

    const auto word = all_types::EnumsFields{.word = all_types::Word::true_}.serialize();
    EXPECT_EQ(std::to_underlying(all_types::Enums(word).word()), 6);
}

/// Any integer in the bytes of an enum, which the schema may give no name,
/// reads as a value of the enum, as the integer type reads it, in a struct
/// too
RC_GTEST_PROP(GeneratedAllTypes, AnyIntegerInTheBytesOfAnEnumReadsAsItsValue, ()) {
    const auto level = *rc::gen::arbitrary<std::uint8_t>();
    const auto mask = *rc::gen::arbitrary<std::uint64_t>();
    const auto direction = *rc::gen::arbitrary<std::int8_t>();
    auto bytes = all_types::EnumsFields{}.serialize().to_vector();

    // The direction of the mark's turn, at the turn's start, 15 bytes into
    // the mark. `at()` checks that the bytes hold each, so that GCC sees no
    // path that writes through the null data of empty bytes.
    const TableReader reader(bytes, all_types::Enums::LAYOUT);
    store_le(&bytes.at(reader.root_offset(0)), level);
    store_le(&bytes.at(reader.root_offset(12)), mask);
    store_le(&bytes.at(reader.root_offset(17) + 15), direction);

    const all_types::Enums enums(bytes);
    RC_ASSERT(enums.level() == static_cast<all_types::Level>(level));
    RC_ASSERT(enums.mask() == static_cast<all_types::Mask>(mask));
    RC_ASSERT(enums.mark().turn.direction == static_cast<all_types::Direction>(direction));
}

TEST(GeneratedAllTypes, ViewsOfEmptyVectorsAndArraysOfStructsHoldNoItems) {
    const auto nested_bytes = all_types::NestedFields{}.serialize();
    const auto structs_bytes = all_types::StructsFields{}.serialize();

    EXPECT_TRUE(all_types::Nested(nested_bytes).trees().empty());
    EXPECT_TRUE(all_types::Nested(nested_bytes).trees().to_vector().empty());
    EXPECT_TRUE(all_types::Structs(structs_bytes).segments().empty());
    EXPECT_TRUE(all_types::Structs(structs_bytes).documented().to_vector().empty());
    EXPECT_THROW(static_cast<void>(all_types::Structs(structs_bytes).segments().at(0)), std::out_of_range);
}

/// Each nested table is aligned to its arrays' and nested tables' largest
/// alignment, which its fields struct names
TEST(GeneratedAllTypes, TablesAreAlignedToTheirArraysAndNestedTables) {
    EXPECT_EQ(all_types::InnerFields::ALIGNMENT, Alignment::eight);
    EXPECT_EQ(all_types::OuterFields::ALIGNMENT, Alignment::eight);
    EXPECT_EQ(all_types::TreeFields::ALIGNMENT, Alignment::one);
    EXPECT_EQ(all_types::KeywordsFields::ALIGNMENT, Alignment::one);
    EXPECT_EQ(all_types::PathFields::ALIGNMENT, Alignment::four);

    const std::vector<double> values{1.5};
    const auto bytes = all_types::NestedFields{.outer = {.inner = {.name = "a", .values = values}}}.serialize();
    const all_types::Nested nested_table(bytes);
    EXPECT_EQ(nested_table.outer().inner().values().to_vector(), values);
}

}  // namespace
}  // namespace tafla::test
