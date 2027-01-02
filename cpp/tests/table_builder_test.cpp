// Builders write any table that fits in its offset type, and reject what they
// can't write with a `BuildError` from the setter, leaving the builder as it
// was. The examples document the errors.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

#include "common/build.hpp"
#include "common/read.hpp"
#include "common/strategy.hpp"
#include "common/write.hpp"

namespace tafla::test {
namespace {

/// Throws the build error of `build`
template <class Build>
BuildError build_error_of(Build build) {
    try {
        build();
    } catch (const BuildError& error) {
        return error;
    }
    throw std::logic_error("The build didn't fail");
}

bool same_error(const BuildError& error, BuildError::Kind kind, OffsetType offset_type, std::uint64_t first,
                std::uint64_t second) {
    const auto& details = error.details();
    return details.kind == kind && details.offset_type == offset_type && details.first == first &&
           details.second == second;
}

/// Tables of `uint8` and `uint16` offsets, whose limits a test can reach
rc::Gen<Table> tables_of_short_offsets() {
    return strategy::tables(strategy::layouts(rc::gen::element(OffsetType::uint8, OffsetType::uint16)));
}

Table with_field(const Table& table, Field field) {
    auto result = table;
    result.fields.push_back(std::move(field));
    return result;
}

/// A table of `fields` with no header and `uint32` offsets, which fits in any
/// parent
Nested nested(Source from, std::vector<Field> fields) {
    return {from, {Layout::headerless(OffsetType::uint32), std::nullopt, std::move(fields)}};
}

/// The bytes of a parent that nests `nested` from its builder after a byte,
/// padded to the nested table's alignment
Bytes nested_after_a_byte(const TableBuilder& nested) {
    TableBuilder parent(2, TableLayout());
    parent.set_uint8(1);
    parent.set_table(nested);
    return parent.to_bytes();
}

/// A field whose byte length grows by a unit with each of its units
enum class LongField : std::uint8_t {
    bytes,
    floats,
    string,
    /// An array of structs of a uint16 and a uint8, of 3 bytes aligned to 2
    structs,
    /// A vector of empty tables, each an end of its own
    empty_items,
    /// A vector of a table of bytes, from its builder
    item,
    /// A table of bytes, nested from its bytes
    nested_bytes,
    /// A table of bytes, nested from its builder
    nested_builder,
    /// A vector of one string
    string_vector,
    /// A vector of empty strings, each an end of its own
    empty_strings,
};

rc::Gen<LongField> long_field() {
    return rc::gen::element(LongField::bytes, LongField::floats, LongField::string, LongField::structs,
                            LongField::empty_items, LongField::item, LongField::nested_bytes, LongField::nested_builder,
                            LongField::string_vector, LongField::empty_strings);
}

Field long_field_of(LongField kind, std::size_t units) {
    const auto bytes = [units] { return std::vector<Field>{{std::vector<std::uint8_t>(units, 0)}}; };

    switch (kind) {
        case LongField::bytes:
            return {std::vector<std::uint8_t>(units, 0)};
        case LongField::floats:
            return {std::vector<double>(units, 0.0)};
        case LongField::string:
            return {std::string(units, 'a')};
        case LongField::structs:
            return {StructArray{{ScalarType::uint16, ScalarType::uint8},
                                std::vector<std::vector<Field>>(units, {{std::uint16_t{1}}, {std::uint8_t{2}}})}};
        case LongField::empty_items:
            return {VectorField{std::vector<Nested>(units, nested(Source::bytes, {}))}};
        case LongField::item:
            return {VectorField{{nested(Source::builder, bytes())}}};
        case LongField::nested_bytes:
            return {TableField{nested(Source::bytes, bytes()), std::nullopt}};
        case LongField::nested_builder:
            break;
        case LongField::string_vector:
            return {StringVectorField{{std::string(units, 'a')}}};
        case LongField::empty_strings:
            return {StringVectorField{std::vector<std::string>(units)}};
    }
    return {TableField{nested(Source::builder, bytes()), std::nullopt}};
}

/// The bytes that each unit adds in a table of `width`-byte offsets
std::size_t unit_of(LongField kind, std::size_t width) {
    switch (kind) {
        case LongField::floats:
            return 8;
        case LongField::structs:
            return 3;
        case LongField::empty_items:
        case LongField::empty_strings:
            return width;
        default:
            return 1;
    }
}

/// After any fields, a field as long as fits is written and reads back, and a
/// unit longer is rejected with the length that it would make the table
RC_GTEST_PROP(TableBuilder, TheLongestFieldThatFitsIsWrittenAndAUnitMoreIsRejected, ()) {
    const auto table = *tables_of_short_offsets();
    const auto kind = *long_field();

    const auto offset_type = table.layout.offset_type;
    const std::size_t max = max_value(offset_type);
    const auto unit = unit_of(kind, offset_size(offset_type));

    // The fields can leave no room for even the empty field
    const auto empty = with_field(table, long_field_of(kind, 0));
    std::optional<Bytes> empty_bytes;
    try {
        empty_bytes = to_bytes(empty);
    } catch (const BuildError&) {
        RC_DISCARD("No room for the empty field");
    }

    const auto units = (max - empty_bytes->size()) / unit;
    const auto longest = with_field(table, long_field_of(kind, units));
    const auto bytes = to_bytes(longest);
    RC_ASSERT(max - unit < bytes.size());
    RC_ASSERT(bytes.size() <= max);
    RC_ASSERT(read_table(bytes, longest) == longest);

    const auto too_long = long_field_of(kind, units + 1);
    auto builder = builder_of(empty);
    for (const auto& field : table.fields) {
        set_field(field, builder);
    }

    const auto length = empty_bytes->size() + (units + 1) * unit;
    const auto error = build_error_of([&] { set_field(too_long, builder); });
    RC_ASSERT(same_error(error, BuildError::Kind::too_long, offset_type, table.fields.size(), length));

    set_field(empty.fields.back(), builder);
    RC_ASSERT(builder.to_bytes() == *empty_bytes);
}

/// A field longer than the offsets address on its own, set after any of the
/// fields, is rejected, and the builder writes the same table once the other
/// fields are set
RC_GTEST_PROP(TableBuilder, AFieldTooLongForTheOffsetTypeIsRejectedAndLeavesTheBuilderAsItWas, ()) {
    const auto table = *tables_of_short_offsets();
    const auto kind = *long_field();
    RC_PRE(!table.fields.empty());
    const auto at = *rc::gen::inRange<std::size_t>(0, table.fields.size());

    const auto offset_type = table.layout.offset_type;
    const std::size_t max = max_value(offset_type);
    const auto too_long = long_field_of(kind, max / unit_of(kind, offset_size(offset_type)) + 1);

    auto builder = builder_of(table);
    for (std::size_t index = 0; index < at; ++index) {
        set_field(table.fields[index], builder);
    }

    const auto error = build_error_of([&] { set_field(too_long, builder); });
    RC_ASSERT(error.kind() == BuildError::Kind::too_long);
    RC_ASSERT(error.index() == at);
    RC_ASSERT(error.length() > max);
    RC_ASSERT(error.offset_type() == offset_type);

    for (std::size_t index = at; index < table.fields.size(); ++index) {
        set_field(table.fields[index], builder);
    }
    RC_ASSERT(builder.to_bytes() == to_bytes(table));
}

/// The most bytes that `parent_of()` writes for a table of `length` bytes,
/// with `offset_type` offsets
std::size_t longest_parent(OffsetType offset_type, std::size_t before, std::size_t length) {
    const auto width = offset_size(offset_type);
    return 3 * width + (width + before) + (8 - 1 + length) + (3 * width + 2 * length);
}

/// A parent of `before` bytes in a `uint8[]`, the table at alignment 8, and a
/// vector of the table twice
template <class Nest>
Bytes parent_of(Nest nest, std::size_t before, TableLayout<false> layout) {
    TableBuilder parent(3, layout);
    parent.set_uint8_array(std::vector<std::uint8_t>(before, 0));
    parent.set_table(nest(), Alignment::eight);

    std::vector<NestedTable> items;
    items.push_back(nest());
    items.push_back(nest());
    parent.set_vector(std::move(items));

    return parent.to_bytes();
}

/// A table nested from its builder, borrowed or owned, writes the same parent
/// as from its bytes: the builder is written in place when it has the parent's
/// offset type and no header, and copied otherwise. The table starts at the
/// alignment it's set with and holds its bytes, and the vector's items read
/// back as its bytes.
RC_GTEST_PROP(TableBuilder, ATableNestedFromItsBuilderWritesTheSameParentAsFromItsBytes, ()) {
    const auto table = *strategy::table();
    const auto before = *rc::gen::inRange<std::size_t>(0, 8);
    const auto bytes = to_bytes(table);

    // Of the table's offset type when the parent fits in it, so that a builder
    // without a header is written in place whatever its offset type, and
    // otherwise of uint32 offsets
    auto offset_type = table.layout.offset_type;
    if (longest_parent(offset_type, before, bytes.size()) > max_value(offset_type)) {
        offset_type = OffsetType::uint32;
    }
    const auto layout = TableLayout().with_offset_type(offset_type);

    const auto borrowed = build(table);
    const auto from_borrowed = parent_of([&] { return NestedTable(borrowed); }, before, layout);
    const auto from_owned = parent_of([&] { return NestedTable(build(table)); }, before, layout);
    const auto from_bytes = parent_of([&] { return NestedTable(bytes.span()); }, before, layout);
    RC_ASSERT(from_borrowed == from_bytes);
    RC_ASSERT(from_owned == from_bytes);

    const TableReader reader(from_bytes, layout);
    const auto position = reader.root_offset(1);
    RC_ASSERT(position % 8 == 0U);
    RC_ASSERT(std::ranges::equal(from_bytes.span().subspan(position, bytes.size()), bytes.span()));

    for (auto item : reader.get_vector(reader.root_offset(2)).items()) {
        RC_ASSERT(std::ranges::equal(item, bytes.span()));
    }
}

/// A vector of owned strings lets even a short chain move a large child.
/// Grow the chain two ways, moving the child and nesting its bytes, with
/// the same generated fields on either side of it at each level.
RC_GTEST_PROP(TableBuilder, MovingEachChildInAChainWritesTheSameParentAsNestingItsBytes, ()) {
    const auto offset_type = *rc::gen::element(OffsetType::uint16, OffsetType::uint32);
    const auto count = *rc::gen::inRange<std::size_t>(0, 41);
    const auto depth = *rc::gen::inRange<std::size_t>(2, 13);
    const auto levels = *rc::gen::container<std::vector<Table>>(depth, strategy::table());

    TableBuilder child(1, TableLayout().with_offset_type(offset_type));
    child.set_vector(count, 1,
                     [](std::size_t index, TableBuilder::Item& item) { item.set_string(std::string(index + 1, 's')); });

    auto bytes = child.to_bytes();
    for (const auto& level : levels) {
        const std::span fields(level.fields);
        const auto at = *rc::gen::inRange<std::size_t>(0, fields.size() + 1);
        TableBuilder moved(fields.size() + 1, TableLayout());
        TableBuilder serialized(fields.size() + 1, TableLayout());
        const auto set_fields = [&](std::span<const Field> values) {
            for (const auto& field : values) {
                set_field(field, moved);
                set_field(field, serialized);
            }
        };

        set_fields(fields.first(at));
        serialized.set_table(std::move(bytes), child.alignment());
        moved.set_table(std::move(child));
        set_fields(fields.subspan(at));

        bytes = serialized.to_bytes();
        RC_ASSERT(moved.alignment() == serialized.alignment());
        RC_ASSERT(moved.byte_length() == bytes.size());
        RC_ASSERT(moved.to_bytes() == bytes);
        child = std::move(moved);
    }
}

/// What building a table returned: its bytes, or its error
struct Built {
    std::optional<std::vector<std::uint8_t>> bytes;
    std::optional<BuildError> error;
};

Built built_by(const std::function<Bytes()>& build) {
    try {
        return {build().to_vector(), std::nullopt};
    } catch (const BuildError& error) {
        return {std::nullopt, error};
    }
}

bool same_built(const Built& left, const Built& right) {
    if (left.bytes || right.bytes) {
        return left.bytes == right.bytes;
    }
    const auto& details = right.error->details();
    return same_error(*left.error, details.kind, details.offset_type, details.first, details.second);
}

/// Whether a table recorded in place failed for a vector that makes its
/// table too long before all its items are recorded: with the length of its
/// count and items' ends alone, or up to the item that makes it too long,
/// where its builders failed for the vector with all its items, which is
/// longer, or for an item of it first
bool fails_as_too_long_earlier(const Built& in_place, const Built& from_builders) {
    if (!in_place.error || !from_builders.error) {
        return false;
    }
    const auto& early = in_place.error->details();
    const auto& late = from_builders.error->details();
    if (early.kind != BuildError::Kind::too_long || late.kind != BuildError::Kind::too_long) {
        return false;
    }

    const bool same_field = early.first == late.first && early.offset_type == late.offset_type;
    return !same_field || early.second < late.second;
}

/// Tables nested from builders and recorded in place, with
/// `set_table(fields, fill)` and `set_vector(count, fields, fill)`, write the
/// bytes that their builders write, and fail as they fail, for tables of any
/// offset type. The strategy's tables fit in their offset types, so the
/// property seldom sees a table recorded in place fail for its length, which
/// the property after it does. A vector whose count and items' ends alone make
/// its table too long fails before its items, and one whose items do fails at
/// the item that makes it so, where its builders fail for them or count them
/// all.
RC_GTEST_PROP(TableBuilder, TablesRecordedInPlaceWriteWhatTheirBuildersWrite, ()) {
    const auto table = nested_in_place(*rc::gen::oneOf(strategy::table(), tables_of_short_offsets()));

    const auto in_place = built_by([&] { return to_bytes_in_place(table); });
    const auto from_builders = built_by([&] { return to_bytes(table); });
    RC_ASSERT(same_built(in_place, from_builders) || fails_as_too_long_earlier(in_place, from_builders));
}

/// A table to record in place in a table of `offset_type` offsets: `array`,
/// which gives it its alignment, and an array of `bytes` bytes, each of which
/// makes it a byte longer
Table table_of_bytes_after(const Field& array, std::size_t bytes, OffsetType offset_type) {
    return {Layout::headerless(offset_type), std::nullopt, {array, {std::vector<std::uint8_t>(bytes, 0)}}};
}

/// After any of the fields of a table of uint8 or uint16 offsets, a table
/// recorded in place, or a vector of them, whose tables each fit in the
/// offset type but make their parent too long for it, is rejected as their
/// builders are, with the length that it would make the parent, or for a
/// vector, up to the item that makes it too long. Its fields are of any
/// alignment, and it leaves the builder as it was: of the same
/// length and alignment, and once the other fields are set, writing what a
/// builder that never recorded it writes, alone and nested after a byte.
RC_GTEST_PROP(TableBuilder, TablesRecordedInPlaceThatMakeTheirParentTooLongLeaveTheBuilderAsItWas, ()) {
    const auto table = *tables_of_short_offsets();
    RC_PRE(!table.fields.empty());
    const auto at = *rc::gen::inRange<std::size_t>(0, table.fields.size());
    const auto array = *rc::gen::element(Field{std::vector<std::uint8_t>{1}}, Field{std::vector<std::uint16_t>{1}},
                                         Field{std::vector<float>{1.0F}}, Field{std::vector<double>{1.0}});
    // No items for a table, set with `set_table(fields, fill)`
    const auto items = *rc::gen::inRange<std::size_t>(0, 4);

    const auto offset_type = table.layout.offset_type;
    const std::size_t max = max_value(offset_type);

    auto builder = builder_of(table);
    auto of_builders = builder_of(table);
    for (std::size_t index = 0; index < at; ++index) {
        set_field(table.fields[index], builder);
        set_field(table.fields[index], of_builders);
    }
    const auto length = builder.byte_length();
    const auto alignment = builder.alignment();

    // Tables that each fit in the offset type, and together are longer than
    // the bytes that the parent has left
    const auto shortest = to_bytes(table_of_bytes_after(array, 0, offset_type)).size();
    const auto least = (std::max)(shortest, (max - length) / (std::max)(items, std::size_t{1}) + 1);
    const auto nested_length = *rc::gen::inRange(least, max + 1);
    const Nested nested{Source::builder, table_of_bytes_after(array, nested_length - shortest, offset_type)};
    const auto too_long =
        items == 0 ? Field{TableField{nested, std::nullopt}} : Field{VectorField{std::vector<Nested>(items, nested)}};

    const Built in_place{std::nullopt, build_error_of([&] { set_field_on(too_long, builder, offset_type); })};
    const Built from_builders{std::nullopt, build_error_of([&] { set_field(too_long, of_builders); })};
    RC_ASSERT(in_place.error->kind() == BuildError::Kind::too_long);
    RC_ASSERT(in_place.error->index() == at);
    RC_ASSERT(in_place.error->length() > max);
    RC_ASSERT(in_place.error->offset_type() == offset_type);
    RC_ASSERT(same_built(in_place, from_builders) || fails_as_too_long_earlier(in_place, from_builders));

    RC_ASSERT(builder.byte_length() == length);
    RC_ASSERT(builder.alignment() == alignment);

    for (std::size_t index = at; index < table.fields.size(); ++index) {
        set_field(table.fields[index], builder);
    }
    const auto unfailed = build(table);
    RC_ASSERT(builder.to_bytes() == unfailed.to_bytes());
    RC_ASSERT(builder.alignment() == unfailed.alignment());
    RC_ASSERT(nested_after_a_byte(builder) == nested_after_a_byte(unfailed));
}

/// The two tables of the vector of nested tables that the benchmarks write:
/// an item of a float32 and a pair of float32s
void set_items(std::span<const float> values, TableBuilder& builder) {
    builder.set_vector(values.size(), 2, [&](std::size_t index, TableBuilder::Item& item) {
        item.set_float32(values[index]);
        item.set_table(2, [&](TableBuilder::Item& pair) {
            pair.set_float32(values[index] + 1);
            pair.set_float32(values[index] + 2);
        });
    });
}

std::vector<std::uint8_t> items_from_builders(std::span<const float> values) {
    std::vector<NestedTable> items;
    for (const auto value : values) {
        TableBuilder pair(2, TableLayout());
        pair.set_float32(value + 1);
        pair.set_float32(value + 2);

        TableBuilder item(2, TableLayout());
        item.set_float32(value);
        item.set_table(std::move(pair));
        items.emplace_back(std::move(item));
    }

    TableBuilder builder(1, TableLayout());
    builder.set_vector(std::move(items));
    return builder.to_bytes().to_vector();
}

/// Whatever throws while items are recorded leaves the builder as it was,
/// with none of their fields nor the alignment of their arrays, so that the
/// vector can be set again, and then writes what a builder that never failed
/// writes, alone and nested after a byte
TEST(TableBuilder, AnItemThatFailsLeavesTheBuilderAsItWas) {
    constexpr std::array<float, 3> values{1, 2, 3};
    const std::vector<double> doubles{1.5};
    const auto expected = items_from_builders(values);

    TableBuilder unfailed(1, TableLayout());
    set_items(values, unfailed);
    const auto expect_as_unfailed = [&](TableBuilder& failed) {
        EXPECT_EQ(failed.alignment(), Alignment::one);
        set_items(values, failed);
        EXPECT_EQ(failed.to_bytes().to_vector(), expected);
        EXPECT_EQ(failed.alignment(), unfailed.alignment());
        EXPECT_EQ(nested_after_a_byte(failed), nested_after_a_byte(unfailed));
    };

    TableBuilder thrown(1, TableLayout());
    EXPECT_THROW(thrown.set_vector(3, 2,
                                   [&](std::size_t index, TableBuilder::Item& item) {
                                       item.set_float64_array(doubles);
                                       if (index == 2) {
                                           throw std::runtime_error("The caller's");
                                       }
                                       item.set_float32(2);
                                   }),
                 std::runtime_error);
    expect_as_unfailed(thrown);

    TableBuilder incomplete(1, TableLayout());
    const auto error = build_error_of([&] {
        incomplete.set_vector(3, 2, [&](std::size_t index, TableBuilder::Item& item) {
            item.set_float64_array(doubles);
            if (index != 1) {
                item.set_float32(2);
            }
        });
    });
    EXPECT_TRUE(same_error(error, BuildError::Kind::incomplete, OffsetType::uint32, 1, 2));
    expect_as_unfailed(incomplete);

    TableBuilder nested_incomplete(1, TableLayout());
    EXPECT_THROW(nested_incomplete.set_vector(3, 2,
                                              [&](std::size_t, TableBuilder::Item& item) {
                                                  item.set_float32(1);
                                                  item.set_table(2, [&](TableBuilder::Item& pair) {
                                                      pair.set_float64_array(doubles);
                                                  });
                                              }),
                 BuildError);
    expect_as_unfailed(nested_incomplete);
}

/// A failed fill must release the moved table's values and keep the
/// parent's. Nest another such table, then keep recording past it.
TEST(TableBuilder, AFailedFillThatMovesInALargeTableKeepsTheParentsValues) {
    const auto nested = [] {
        TableBuilder table(2, TableLayout().with_offset_type(OffsetType::uint16));
        table.set_float64_array(std::vector<double>{1.5, -0.0});
        table.set_vector(
            31, 1, [](std::size_t index, TableBuilder::Item& item) { item.set_string(std::string(index + 1, 's')); });
        return table;
    };
    const auto start = [] {
        TableBuilder parent(3, TableLayout().sized());
        parent.set_string(std::string(41, 'p'));
        return parent;
    };
    const auto finish = [](TableBuilder& parent) {
        parent.set_vector(100, 1, [](std::size_t index, TableBuilder::Item& item) {
            item.set_uint32(static_cast<std::uint32_t>(index));
        });
        return parent.to_bytes();
    };

    auto expected = start();
    expected.set_table(nested().to_bytes(), Alignment::eight);
    auto parent = start();
    struct CallerError {};
    EXPECT_THROW(parent.set_table(1,
                                  [&](TableBuilder::Item& item) {
                                      item.set_table(nested());
                                      throw CallerError();
                                  }),
                 CallerError);
    parent.set_table(nested());
    EXPECT_EQ(finish(parent), finish(expected));
}

/// A vector recorded in place whose count and items' ends alone make its
/// table too long reports that length, since its items aren't recorded, where
/// a vector of their builders reports the length with its items
TEST(TableBuilder, AVectorTooLongBeforeItsItemsReportsItsLengthWithoutThem) {
    const auto layout = TableLayout().with_offset_type(OffsetType::uint8);
    const std::vector<std::uint8_t> bytes(249, 0);
    TableBuilder builder(2, layout);
    builder.set_uint8_array(bytes);
    TableBuilder item(1, layout);
    item.set_uint8(1);

    // 2 offsets, a count and 249 bytes, and a vector of a count and 3 ends,
    // and of 3 items of an offset and a byte
    const auto in_place = build_error_of(
        [&] { builder.set_vector(3, 1, [](std::size_t, TableBuilder::Item& recorded) { recorded.set_uint8(1); }); });
    EXPECT_TRUE(same_error(in_place, BuildError::Kind::too_long, OffsetType::uint8, 1, 256));

    const auto from_builders = build_error_of([&] {
        std::vector<NestedTable> items;
        for (int index = 0; index < 3; ++index) {
            items.emplace_back(item);
        }
        builder.set_vector(std::move(items));
    });
    EXPECT_TRUE(same_error(from_builders, BuildError::Kind::too_long, OffsetType::uint8, 1, 262));
}

/// The table that failed held an array of doubles, whose alignment the
/// builder doesn't keep, nor the array
TEST(TableBuilder, RejectsAnItemFieldBeyondItsCount) {
    const std::vector<double> doubles{1.5};
    TableBuilder builder(1, TableLayout());
    const auto error = build_error_of([&] {
        builder.set_table(1, [&](TableBuilder::Item& item) {
            item.set_float64_array(doubles);
            item.set_uint8(2);
        });
    });
    EXPECT_EQ(error.kind(), BuildError::Kind::too_many_fields);
    EXPECT_EQ(builder.alignment(), Alignment::one);

    TableBuilder unfailed(1, TableLayout());
    for (auto* table : {&builder, &unfailed}) {
        table->set_table(1, [](TableBuilder::Item& item) { item.set_uint8(1); });
    }
    EXPECT_EQ(builder.to_bytes().to_vector(), (std::vector<std::uint8_t>{4, 0, 0, 0, 4, 0, 0, 0, 1}));
    EXPECT_EQ(builder.alignment(), unfailed.alignment());
    EXPECT_EQ(nested_after_a_byte(builder), nested_after_a_byte(unfailed));
}

/// Sets the fields of a table `depth` deep: its depth, and the table nested
/// in it, in a field or as a vector's one item, or 0 for the deepest
void nest_in_place(TableBuilder::Item& table, std::uint32_t depth, bool in_vector) {
    table.set_uint32(depth);
    if (depth == 0) {
        table.set_uint32(0);
    } else if (in_vector) {
        table.set_vector(1, 2, [&](std::size_t, TableBuilder::Item& item) { nest_in_place(item, depth - 1, true); });
    } else {
        table.set_table(2, [&](TableBuilder::Item& nested) { nest_in_place(nested, depth - 1, false); });
    }
}

/// The table that `nest_in_place()` records, with each nested table written
/// into bytes of its own first
Bytes nest_as_bytes(std::uint32_t depth, bool in_vector) {
    TableBuilder table(2, TableLayout());
    table.set_uint32(depth);
    if (depth == 0) {
        table.set_uint32(0);
    } else if (in_vector) {
        std::vector<NestedTable> items;
        items.emplace_back(nest_as_bytes(depth - 1, true));
        table.set_vector(std::move(items));
    } else {
        table.set_table(nest_as_bytes(depth - 1, false), Alignment::one);
    }
    return table.to_bytes();
}

/// Each level writes two item ends and a scalar in its own offset type after
/// returning from an item of another, deeper than the levels that the walk
/// holds without allocating
TEST(TableBuilder, RestoresTheParentsOffsetTypeAfterEachItemAtAnyDepth) {
    const auto layout = [](std::uint32_t level) {
        if (level == 0) {
            return TableLayout().with_offset_type(OffsetType::uint8);
        }
        return TableLayout().with_offset_type(level % 2 == 0 ? OffsetType::uint32 : OffsetType::uint16);
    };

    constexpr std::uint32_t depth = 40;
    TableBuilder child(1, layout(0));
    child.set_uint8(7);
    for (std::uint32_t level = 1; level <= depth; ++level) {
        TableBuilder last(1, layout(level - 1));
        last.set_uint8(9);
        std::vector<NestedTable> items;
        items.emplace_back(std::move(child));
        items.emplace_back(last);

        TableBuilder parent(2, layout(level));
        parent.set_vector(std::move(items));
        parent.set_uint32(level);
        child = std::move(parent);
    }

    const auto bytes = child.to_bytes();
    auto current = bytes.span();
    for (std::uint32_t level = depth; level > 0; --level) {
        const TableReader reader(current, layout(level));
        EXPECT_EQ(reader.get_uint32(reader.root_offset(1)), level);
        const auto items = reader.get_vector(reader.root_offset(0));
        ASSERT_EQ(items.size(), 2U);

        const TableReader last(items.get(1), layout(level - 1));
        EXPECT_EQ(last.get_uint8(last.root_offset(0)), 9);
        current = items.get(0);
    }
    const TableReader first(current, layout(0));
    EXPECT_EQ(first.get_uint8(first.root_offset(0)), 7);
}

/// Tables nested in place, however deep, write what they write as bytes
TEST(TableBuilder, WritesTablesNestedInPlaceAtAnyDepth) {
    constexpr std::uint32_t depth = 40;
    for (const bool in_vector : {false, true}) {
        TableBuilder in_place(1, TableLayout());
        in_place.set_table(2, [&](TableBuilder::Item& table) { nest_in_place(table, depth, in_vector); });

        TableBuilder as_bytes(1, TableLayout());
        as_bytes.set_table(nest_as_bytes(depth, in_vector), Alignment::one);

        EXPECT_EQ(in_place.to_bytes(), as_bytes.to_bytes()) << "in a vector: " << in_vector;
    }
}

/// Fields of every kind that a builder records, in any order and number, up
/// to and past those that it holds within itself, write what a `TableWriter`
/// writes and read back: alone, nested from their builder after a field of
/// the parent, and recorded in place, as a table and as each item of a vector
TEST(TableBuilder, WritesFieldsOfEveryKindInAnyOrderAndNumber) {
    const std::vector<Field> kinds{
        {std::uint8_t{0xa1}},
        {std::int16_t{-2}},
        {std::uint32_t{0xd4e5f607}},
        {std::uint64_t{0x0123456789abcdef}},
        {-0.0},
        {std::string("ab")},
        {StructArray{{ScalarType::uint16, ScalarType::uint8}, {{{std::uint16_t{1}}, {std::uint8_t{2}}}}}},
        {std::vector<std::uint16_t>{3, 4}},
        {Absent{}},
        {Struct{{{std::uint32_t{5}}, {std::uint8_t{6}}}}},
        {StringVectorField{{"c", ""}}},
        {TableField{Nested{Source::bytes, Table{Layout{}, std::nullopt, {{std::uint8_t{7}}}}}, std::nullopt}},
    };

    for (std::size_t count = 0; count <= 40; ++count) {
        for (std::size_t first = 0; first < kinds.size(); ++first) {
            Table table{Layout{}, std::nullopt, {}};
            for (std::size_t field = 0; field < count; ++field) {
                table.fields.push_back(kinds[(first + field) % kinds.size()]);
            }

            const Nested nested{Source::builder, table};
            const Table parent{Layout{}, std::nullopt, {kinds[first], {TableField{nested, std::nullopt}}}};
            const Table vector{Layout{}, std::nullopt, {{VectorField{{nested, nested, nested}}}}};
            for (const auto& written : {table, parent, vector}) {
                const auto bytes = to_bytes(written);
                EXPECT_EQ(bytes, write(written)) << count << " fields from kind " << first;
                EXPECT_EQ(bytes, to_bytes_in_place(written)) << count << " fields from kind " << first;
                EXPECT_EQ(read_table(bytes, written), written) << count << " fields from kind " << first;
            }
        }
    }
}

/// The conformance suite's rejections give each error's kind and numbers,
/// and these its messages
TEST(TableBuilder, DescribesBuildErrors) {
    const std::vector<std::pair<BuildError, const char*>> cases{
        {BuildError::version_too_large(256, OffsetType::uint8), "Version 256 doesn't fit in a uint8 slot"},
        {BuildError::header_too_long(256, OffsetType::uint8), "A header of 256 fields doesn't fit in uint8 offsets"},
        {BuildError::too_many_fields(1), "Can't add field 2 to a table of 1"},
        {BuildError::too_long(1, 256, OffsetType::uint8),
         "Field 2 makes the table 256 bytes, too long for uint8 offsets"},
        {BuildError::incomplete(2, 3), "Only 2 of the table's 3 fields were set"},
        {BuildError::not_whole_structs(5, 2), "5 bytes aren't a whole number of 2-byte structs"},
        {BuildError::not_whole_structs(4, 0), "A struct can't be 0 bytes"},
        {BuildError::not_as_sized(9, 10), "The fields wrote 9 of the table's 10 bytes"},
        // Every offset type's name
        {BuildError::version_too_large(70'000, OffsetType::uint16), "Version 70000 doesn't fit in a uint16 slot"},
        {BuildError::header_too_long(70'000, OffsetType::uint16),
         "A header of 70000 fields doesn't fit in uint16 offsets"},
        {BuildError::too_long(0, 1ULL << 32, OffsetType::uint32),
         "Field 1 makes the table 4294967296 bytes, too long for uint32 offsets"},
        // The smallest number, and the largest, which a size_t of 32 bits
        // can't hold
        {BuildError({BuildError::Kind::incomplete, OffsetType::uint32, 0, UINT64_MAX}),
         "Only 0 of the table's 18446744073709551615 fields were set"},
        {BuildError({BuildError::Kind::not_whole_structs, OffsetType::uint32, UINT64_MAX, 10}),
         "18446744073709551615 bytes aren't a whole number of 10-byte structs"},
        {BuildError({BuildError::Kind::not_whole_structs, OffsetType::uint32, UINT64_MAX, 0}),
         "A struct can't be 0 bytes"},
    };

    for (const auto& [error, message] : cases) {
        EXPECT_STREQ(error.what(), message);
    }
}

/// A field that a builder rejects leaves it as it was, whatever the error
TEST(TableBuilder, ARejectedFieldLeavesTheBuilderAsItWas) {
    TableBuilder full(1, TableLayout());
    full.set_uint8(1);
    const auto bytes = full.to_bytes();
    EXPECT_EQ(build_error_of([&] { full.set_uint8(2); }).kind(), BuildError::Kind::too_many_fields);
    EXPECT_EQ(full.to_bytes(), bytes);

    TableBuilder structs(1, TableLayout());
    EXPECT_EQ(
        build_error_of([&] { structs.set_struct_array(std::vector<std::uint8_t>(5, 0), 2, Alignment::one); }).kind(),
        BuildError::Kind::not_whole_structs);
    // A size of 0, which no bytes are whole structs of, is rejected before anything is recorded too
    EXPECT_EQ(
        build_error_of([&] { structs.set_struct_array(std::vector<std::uint8_t>(4, 0), 0, Alignment::one); }).kind(),
        BuildError::Kind::not_whole_structs);
    const std::vector<std::uint8_t> struct_bytes{1, 2, 3, 4};
    structs.set_struct_array(struct_bytes, 2, Alignment::two);
    EXPECT_EQ(structs.to_bytes().to_vector(), (std::vector<std::uint8_t>{4, 0, 0, 0, 2, 0, 0, 0, 1, 2, 3, 4}));

    TableBuilder incomplete(2, TableLayout());
    incomplete.set_uint8(1);
    TableBuilder complete(2, TableLayout());
    complete.set_uint8(1);
    complete.set_uint8(2);

    TableBuilder parent(2, TableLayout());
    EXPECT_EQ(build_error_of([&] { parent.set_table(incomplete); }).kind(), BuildError::Kind::incomplete);
    const std::vector<std::uint8_t> byte{0};
    std::vector<NestedTable> items;
    items.emplace_back(byte);
    items.emplace_back(incomplete);
    EXPECT_EQ(build_error_of([&] { parent.set_vector(std::move(items)); }).kind(), BuildError::Kind::incomplete);
    parent.set_table(complete);
    std::vector<NestedTable> complete_items;
    complete_items.emplace_back(complete);
    parent.set_vector(std::move(complete_items));

    const auto table = parent.to_bytes();
    const TableReader reader(table, TableLayout());
    const auto position = reader.root_offset(0);
    EXPECT_EQ(position, 8U);
    EXPECT_EQ(reader.get_uint8(reader.field_offset(position, 1)), 2);
    const auto vector = reader.get_vector(reader.root_offset(1));
    ASSERT_EQ(vector.size(), 1U);
    EXPECT_TRUE(std::ranges::equal(vector.get(0), complete.to_bytes().span()));
}

// Counts are size_t, which the suite's can't reach
TEST(TableBuilder, RejectsAHeaderOfSizeMaxFields) {
    EXPECT_EQ(build_error_of([] { TableBuilder(SIZE_MAX, TableLayout()); }).kind(), BuildError::Kind::header_too_long);
}

/// Six fields of strings, more than a builder records within itself, which
/// the builder owns
TableBuilder six_strings(std::string_view value) {
    TableBuilder builder(6, TableLayout().sized().with_offset_type(OffsetType::uint16));
    for (std::size_t field = 0; field < 6; ++field) {
        builder.set_string(std::string(value));
    }
    return builder;
}

/// A builder that's moved from is left as it was started, with its layout
/// and number of fields but no fields, whether it's moved into a new
/// builder or assigned to another
TEST(TableBuilder, AMovedFromBuilderIsLeftWithoutFields) {
    const auto expected = six_strings("moved").to_bytes();

    auto from = six_strings("moved");
    const TableBuilder constructed(std::move(from));
    auto assigned = six_strings("replaced");
    auto assigned_from = six_strings("moved");
    assigned = std::move(assigned_from);

    EXPECT_EQ(constructed.to_bytes(), expected);
    EXPECT_EQ(assigned.to_bytes(), expected);
    for (auto* moved : {&from, &assigned_from}) {
        // NOLINTNEXTLINE(bugprone-use-after-move): the state after it is the point
        const auto error = build_error_of([&] { static_cast<void>(moved->to_bytes()); });
        EXPECT_EQ(error.kind(), BuildError::Kind::incomplete);
        EXPECT_EQ(error.set(), 0U);
        EXPECT_EQ(error.fields(), 6U);

        for (std::size_t field = 0; field < 6; ++field) {
            moved->set_string("again");
        }
        EXPECT_EQ(moved->to_bytes(), six_strings("again").to_bytes());
    }
}

/// A builder that was moved from, after any of its fields were set, is a
/// builder just started, of the same length and alignment as a new one, and
/// writes the table that a new builder writes once its fields are set again,
/// from the first, whether or not the move took them, nested or not
RC_GTEST_PROP(TableBuilder, ABuilderMovedFromWritesWhatANewOneWrites, ()) {
    const auto table = *strategy::table();
    const auto set = *rc::gen::inRange<std::size_t>(0, table.fields.size() + 1);

    auto from = builder_of(table);
    for (std::size_t index = 0; index < set; ++index) {
        set_field(table.fields[index], from);
    }
    const TableBuilder moved(std::move(from));

    // NOLINTBEGIN(bugprone-use-after-move): the state after it is the point
    const auto started = builder_of(table);
    RC_ASSERT(from.byte_length() == started.byte_length());
    RC_ASSERT(from.alignment() == started.alignment());

    for (const auto& field : table.fields) {
        set_field(field, from);
    }
    const auto built = build(table);
    RC_ASSERT(from.to_bytes() == built.to_bytes());
    RC_ASSERT(from.alignment() == built.alignment());
    RC_ASSERT(nested_after_a_byte(from) == nested_after_a_byte(built));
    // NOLINTEND(bugprone-use-after-move)
}

/// A builder moved into another, constructed or assigned, rejects a field
/// too long for its own offset type, rather than for that of the builder
/// that it replaced
TEST(TableBuilder, ABuilderMovedIntoAnotherKeepsItsOffsetTypesLimit) {
    const auto layout = TableLayout().with_offset_type(OffsetType::uint8);
    const std::size_t max = max_value(OffsetType::uint8);
    // Two offsets, the array's length prefix and bytes, to the longest table
    const std::vector<std::uint8_t> filling(max - 3, 0);

    TableBuilder from(2, layout);
    TableBuilder constructed(std::move(from));
    TableBuilder assigned(2, TableLayout());
    TableBuilder assigned_from(2, layout);
    assigned = std::move(assigned_from);

    for (auto* moved : {&constructed, &assigned}) {
        moved->set_uint8_array(filling);
        const auto error = build_error_of([&] { moved->set_uint8(7); });
        EXPECT_TRUE(same_error(error, BuildError::Kind::too_long, OffsetType::uint8, 1, max + 1));
    }
}

// Tables recorded in place whose borrowed arrays add up past 4 GiB, more than
// a 32-bit host addresses, are rejected as too long for their parent, which
// a 32-bit host checks in 64 bits too: a vector's 65 items of 64 MiB each,
// and a table of a vector of 63 such items, which fits in its own 4 GiB,
// after a table of 2. Each also holds an array of a uint64, of alignment 8.
// Either leaves its builder as it was, of the alignment 1 of its other
// fields, so that it then writes what a builder that never recorded it
// writes: a vector of 2 items of a byte, and the table of 134 MB with one.
TEST(TableBuilder, RejectsTablesRecordedInPlaceThatMakeTheirParentLongerThan4GiB) {
    const std::vector<std::uint8_t> bytes(std::size_t{1} << 26, 0);
    const std::vector<std::uint8_t> byte{7};
    const std::vector<std::uint64_t> word{7};
    const auto items_of = [](const std::vector<std::uint8_t>& item_bytes, std::size_t count) {
        return [&item_bytes, count](TableBuilder::Item& table) {
            table.set_vector(
                count, 1, [&item_bytes](std::size_t, TableBuilder::Item& item) { item.set_uint8_array(item_bytes); });
        };
    };

    TableBuilder vector(1, TableLayout());
    const auto in_vector = build_error_of([&] {
        vector.set_vector(65, 2, [&](std::size_t, TableBuilder::Item& item) {
            item.set_uint64_array(word);
            item.set_uint8_array(bytes);
        });
    });
    EXPECT_EQ(in_vector.kind(), BuildError::Kind::too_long);
    EXPECT_EQ(in_vector.index(), 0U);
    EXPECT_GT(in_vector.length(), std::uint64_t{1} << 32);

    TableBuilder vector_unfailed(1, TableLayout());
    for (auto* builder : {&vector, &vector_unfailed}) {
        builder->set_vector(2, 1, [&byte](std::size_t, TableBuilder::Item& item) { item.set_uint8_array(byte); });
    }
    EXPECT_EQ(vector.to_bytes(), vector_unfailed.to_bytes());
    EXPECT_EQ(vector.alignment(), vector_unfailed.alignment());

    TableBuilder table(2, TableLayout());
    table.set_table(1, items_of(bytes, 2));
    const auto in_table = build_error_of([&] {
        table.set_table(2, [&](TableBuilder::Item& nested) {
            nested.set_uint64_array(word);
            items_of(bytes, 63)(nested);
        });
    });
    EXPECT_EQ(in_table.kind(), BuildError::Kind::too_long);
    EXPECT_EQ(in_table.index(), 1U);
    EXPECT_GT(in_table.length(), std::uint64_t{1} << 32);

    TableBuilder table_unfailed(2, TableLayout());
    table_unfailed.set_table(1, items_of(bytes, 2));
    for (auto* builder : {&table, &table_unfailed}) {
        builder->set_table(1, items_of(byte, 2));
    }
    EXPECT_EQ(table.to_bytes(), table_unfailed.to_bytes());
    EXPECT_EQ(table.alignment(), table_unfailed.alignment());
}

TEST(TableBuilder, OwnsStringsAndArraysGivenAsRvalues) {
    TableBuilder builder(3, TableLayout());
    {
        // Short strings lie within the string itself, which the builder
        // moves to where it keeps it
        std::string string = "short";
        builder.set_string(std::move(string));
        builder.set_uint16_array(std::vector<std::uint16_t>{1, 2, 3});
        builder.set_struct(std::vector<std::uint8_t>{9, 8, 7});
    }

    const auto bytes = builder.to_bytes();
    const TableReader reader(bytes, TableLayout());
    EXPECT_EQ(reader.get_string(reader.root_offset(0)), "short");
    EXPECT_EQ(reader.get_uint16_array(reader.root_offset(1)).to_vector(), (std::vector<std::uint16_t>{1, 2, 3}));
    EXPECT_TRUE(std::ranges::equal(reader.get_struct(reader.root_offset(2), 3), std::vector<std::uint8_t>{9, 8, 7}));
}

TEST(TableBuilder, LeavesAnRvalueItRejectsWithTheCaller) {
    TableBuilder builder(1, TableLayout().with_offset_type(OffsetType::uint8));
    std::vector<std::uint8_t> values(300, 1);
    Bools bools(300);

    EXPECT_THROW(builder.set_uint8_array(std::move(values)), BuildError);
    EXPECT_EQ(values.size(), 300U);  // NOLINT(bugprone-use-after-move): rejected, so not moved
    EXPECT_THROW(builder.set_bool_array(std::move(bools)), BuildError);
    EXPECT_EQ(bools.size(), 300U);  // NOLINT(bugprone-use-after-move): rejected, so not moved
    std::vector<Float16> float16s(300);
    EXPECT_THROW(builder.set_float16_array(std::move(float16s)), BuildError);
    EXPECT_EQ(float16s.size(), 300U);  // NOLINT(bugprone-use-after-move): rejected, so not moved

    std::vector<std::string> strings(300);
    EXPECT_THROW(builder.set_string_vector(std::move(strings)), BuildError);
    EXPECT_EQ(strings.size(), 300U);  // NOLINT(bugprone-use-after-move): rejected, so not moved
}

/// A byte of 1 or 0 for each bool, as a `uint8` array of those bytes, from
/// bools that the builder borrows or owns, and in a table recorded in place
TEST(TableBuilder, WritesArraysOfBoolsAsBytesOf1And0) {
    const std::array<bool, 3> borrowed{true, false, true};
    const std::vector<std::uint8_t> bytes{1, 0, 1};

    TableBuilder expected(3, TableLayout());
    expected.set_uint8_array(bytes);
    expected.set_uint8_array(bytes);
    expected.set_table(1, [&](TableBuilder::Item& item) { item.set_uint8_array(bytes); });

    TableBuilder builder(3, TableLayout());
    builder.set_bool_array(borrowed);
    builder.set_bool_array(Bools(borrowed));
    builder.set_table(1, [&](TableBuilder::Item& item) { item.set_bool_array(Bools{true, false, true}); });
    EXPECT_EQ(builder.to_bytes(), expected.to_bytes());
}

/// A float16 is rounded from a float, and an array of them from floats, or
/// copied from `Float16`s as their bits, borrowed or owned, and in a table
/// recorded in place
TEST(TableBuilder, WritesFloat16sRoundedFromFloatsOrAsTheirBits) {
    const std::vector<std::uint16_t> rounded{0x3c00, 0x3c02, 0x7c00, 0xfe00};
    const std::vector<std::uint16_t> bits{0x7d01, 0x8000, 0x0001};

    TableBuilder expected(6, TableLayout());
    expected.set_uint16(0x2e66);
    expected.set_uint16_array(rounded);
    expected.set_uint16_array(bits);
    expected.set_uint16_array(bits);
    expected.set_uint16_array(std::span<const std::uint16_t>());
    expected.set_table(1, [&](TableBuilder::Item& item) { item.set_uint16_array(rounded); });

    // Ties to even, 65,520 to infinity and a NaN to the quiet NaN of its sign
    const std::array floats{1.0F + 0x1p-11F, 1.0F + 0x3p-11F, 65520.0F, -std::numeric_limits<float>::quiet_NaN()};
    std::vector<Float16> float16s;
    for (const auto value : bits) {
        float16s.push_back(Float16::from_bits(value));
    }

    TableBuilder builder(6, TableLayout());
    builder.set_float16(0.1F);
    builder.set_float16_array(std::vector<float>(floats.begin(), floats.end()));
    builder.set_float16_array(float16s);
    builder.set_float16_array(std::vector<Float16>(float16s));
    builder.set_float16_array(std::span<const Float16>());
    builder.set_table(1, [&](TableBuilder::Item& item) { item.set_float16_array(floats); });
    EXPECT_EQ(builder.to_bytes(), expected.to_bytes());
}

/// A field of float16s that the table can't hold is rejected before the
/// floats are rounded
TEST(TableBuilder, RejectsFloat16sTooLongForTheTable) {
    TableBuilder builder(1, TableLayout().with_offset_type(OffsetType::uint8));
    const auto error = build_error_of([&] { builder.set_float16_array(std::vector<float>(200)); });
    EXPECT_TRUE(same_error(error, BuildError::Kind::too_long, OffsetType::uint8, 0, 402));
}

/// Long structs, borrowed or owned, read back as they were set
TEST(TableBuilder, WritesLongStructs) {
    std::vector<std::uint8_t> borrowed(300);
    for (std::size_t index = 0; index < borrowed.size(); ++index) {
        borrowed[index] = static_cast<std::uint8_t>(index);
    }
    const std::vector<std::uint8_t> reversed(borrowed.rbegin(), borrowed.rend());

    TableBuilder builder(3, TableLayout());
    builder.set_struct(borrowed);
    builder.set_struct(std::vector<std::uint8_t>(reversed));
    builder.set_uint8(7);

    const auto bytes = builder.to_bytes();
    const TableReader buffer(bytes, TableLayout());
    EXPECT_TRUE(std::ranges::equal(buffer.get_struct(buffer.root_offset(0), 300), borrowed));
    EXPECT_TRUE(std::ranges::equal(buffer.get_struct(buffer.root_offset(1), 300), reversed));
    EXPECT_EQ(buffer.get_uint8(buffer.root_offset(2)), 7);
}

TEST(TableBuilder, WritesAnEmptyArrayOfStructsOfAnySize) {
    TableBuilder expected(1, TableLayout());
    expected.set_struct_array(std::span<const std::uint8_t>(), 4, Alignment::four);

    // Past 32 bits where a size_t has them
    for (const std::uint64_t size : {std::uint64_t{UINT32_MAX} + 1, std::uint64_t{SIZE_MAX}}) {
        if (size > SIZE_MAX) {
            continue;
        }

        TableBuilder builder(1, TableLayout());
        builder.set_struct_array(std::span<const std::uint8_t>(), static_cast<std::size_t>(size), Alignment::four);
        EXPECT_EQ(builder.to_bytes(), expected.to_bytes());
    }
}

/// A builder of the most fields that a header of `uint32` offsets holds,
/// which it doesn't allocate room for before they're set
TEST(TableBuilder, StartsATableOfTheMostFieldsWithoutAllocatingForThem) {
    const std::size_t fields = max_value(OffsetType::uint32) / 4;
    TableBuilder builder(fields, TableLayout());
    builder.set_uint8(1);

    const auto error = build_error_of([&] { static_cast<void>(builder.to_bytes()); });
    EXPECT_EQ(error.kind(), BuildError::Kind::incomplete);
    EXPECT_EQ(error.fields(), fields);
}

// A setter that borrows its value takes a view, or a container that outlives
// the call, and rejects a temporary that it would view after it's destroyed,
// unless it owns it

template <class Value>
concept SetsInt32Array =
    requires(TableBuilder& builder, Value&& value) { builder.set_int32_array(std::forward<Value>(value)); };

template <class Value>
concept SetsBoolArray =
    requires(TableBuilder& builder, Value&& value) { builder.set_bool_array(std::forward<Value>(value)); };

template <class Value>
concept SetsFloat16Array =
    requires(TableBuilder& builder, Value&& value) { builder.set_float16_array(std::forward<Value>(value)); };

template <class Value>
concept SetsString = requires(TableBuilder& builder, Value&& value) { builder.set_string(std::forward<Value>(value)); };

template <class Value>
concept SetsStruct = requires(TableBuilder& builder, Value&& value) { builder.set_struct(std::forward<Value>(value)); };

template <class Value>
concept SetsStructArray = requires(TableBuilder& builder, Value&& value) {
    builder.set_struct_array(std::forward<Value>(value), 1, Alignment::one);
};

/// Whether a `NestedTable`, which `set_table()` and `set_vector()` take,
/// can be made of a `Value`
template <class Value>
concept Nests = std::constructible_from<NestedTable, Value>;

using Int32s = std::array<std::int32_t, 3>;
using Bytes4 = std::array<std::uint8_t, 4>;

static_assert(SetsInt32Array<Int32s&>);
static_assert(SetsInt32Array<const Int32s&>);
static_assert(SetsInt32Array<std::vector<std::int32_t>&>);
static_assert(SetsInt32Array<std::vector<std::int32_t>>);
static_assert(SetsInt32Array<std::span<const std::int32_t>>);
static_assert(!SetsInt32Array<Int32s>);
static_assert(!SetsInt32Array<const Int32s>);
static_assert(!SetsInt32Array<const std::vector<std::int32_t>>);

// Bools that `TableReader::get_bool_array()` reads are owned or borrowed as
// another array's vector is. A `std::vector<bool>` packs its bools into bits,
// which no span of bools views.
static_assert(SetsBoolArray<std::array<bool, 3>&>);
static_assert(SetsBoolArray<Bools&>);
static_assert(SetsBoolArray<const Bools&>);
static_assert(SetsBoolArray<Bools>);
static_assert(SetsBoolArray<std::span<const bool>>);
static_assert(!SetsBoolArray<std::array<bool, 3>>);
static_assert(!SetsBoolArray<const Bools>);
static_assert(!SetsBoolArray<std::vector<bool>&>);

// Float16s are owned or borrowed as another array's elements are, and floats
// are rounded into float16s that the builder owns, so they may be temporary
static_assert(SetsFloat16Array<std::array<Float16, 3>&>);
static_assert(SetsFloat16Array<std::vector<Float16>&>);
static_assert(SetsFloat16Array<std::vector<Float16>>);
static_assert(SetsFloat16Array<std::span<const Float16>>);
static_assert(!SetsFloat16Array<std::array<Float16, 3>>);
static_assert(!SetsFloat16Array<const std::vector<Float16>>);
static_assert(SetsFloat16Array<std::array<float, 3>>);
static_assert(SetsFloat16Array<std::vector<float>>);
static_assert(SetsFloat16Array<const std::vector<float>&>);
static_assert(SetsFloat16Array<std::span<const float>>);
static_assert(!SetsFloat16Array<std::vector<double>&>);

static_assert(SetsString<std::string&>);
static_assert(SetsString<std::string>);
static_assert(SetsString<std::string_view>);
static_assert(SetsString<const char*>);
static_assert(SetsString<const char (&)[4]>);
static_assert(!SetsString<const std::string>);

static_assert(SetsStruct<Bytes4&>);
static_assert(SetsStruct<std::vector<std::uint8_t>>);
static_assert(SetsStruct<std::span<const std::uint8_t>>);
static_assert(!SetsStruct<Bytes4>);
static_assert(!SetsStruct<const std::vector<std::uint8_t>>);

static_assert(SetsStructArray<Bytes4&>);
static_assert(SetsStructArray<std::vector<std::uint8_t>>);
static_assert(!SetsStructArray<Bytes4>);

static_assert(Nests<TableBuilder&>);
static_assert(Nests<TableBuilder>);
static_assert(Nests<Bytes&>);
static_assert(Nests<Bytes>);
static_assert(Nests<std::vector<std::uint8_t>&>);
static_assert(Nests<std::vector<std::uint8_t>>);
static_assert(Nests<Bytes4&>);
static_assert(!Nests<const TableBuilder>);
static_assert(!Nests<const Bytes>);
static_assert(!Nests<const std::vector<std::uint8_t>>);
static_assert(!Nests<Bytes4>);

// The `Item` that `fill` is given sets fields as the builder does, but can't
// be made, copied, moved, written, nested or turned into the builder that
// records it

using Item = TableBuilder::Item;

template <class Table>
concept Writes = requires(const Table& table) { table.to_bytes(); };

template <class Table>
concept CastsToBuilder = requires(Table& table) { static_cast<TableBuilder&>(table); };

template <class Value>
concept ItemSetsInt32Array = requires(Item& item, Value&& value) { item.set_int32_array(std::forward<Value>(value)); };

static_assert(!std::is_constructible_v<Item, TableBuilder&>);
static_assert(!std::is_copy_constructible_v<Item>);
static_assert(!std::is_move_constructible_v<Item>);
static_assert(!std::is_copy_assignable_v<Item>);
static_assert(!std::is_move_assignable_v<Item>);
static_assert(!std::is_convertible_v<TableBuilder&, Item&>);
static_assert(Writes<TableBuilder>);
static_assert(!Writes<Item>);
static_assert(!CastsToBuilder<Item>);
static_assert(!Nests<Item&>);
static_assert(ItemSetsInt32Array<Int32s&>);
static_assert(ItemSetsInt32Array<std::vector<std::int32_t>>);
static_assert(!ItemSetsInt32Array<Int32s>);

/// A builder of a table without a header, which owns its string and array,
/// and borrows `borrowed`
TableBuilder owning(std::span<const std::uint16_t> borrowed) {
    TableBuilder builder(3, TableLayout());
    builder.set_string(std::string(40, 's'));
    builder.set_float64_array(std::vector<double>{1.5, -0.0});
    builder.set_uint16_array(borrowed);
    return builder;
}

/// A parent of a builder nested in place and in a vector, from `nest()`
template <class Nest>
Bytes parent_of(Nest nest) {
    TableBuilder parent(2, TableLayout());
    parent.set_table(nest());
    std::vector<NestedTable> items;
    items.emplace_back(nest());
    items.emplace_back(nest());
    parent.set_vector(std::move(items));
    return parent.to_bytes();
}

/// A builder nested from a `const` reference shares what it owns with its
/// parent, so it may be destroyed or reused before the parent is written,
/// whatever its layout. What it borrows must outlive the parent's writing.
TEST(TableBuilder, ABuilderNestedByReferenceMayBeDestroyedBeforeItsParentIsWritten) {
    const std::vector<std::uint16_t> borrowed{7, 8, 9};
    const auto expected = parent_of([&] { return owning(borrowed); });

    TableBuilder destroyed(2, TableLayout());
    TableBuilder reused(2, TableLayout());
    {
        auto nested = std::make_unique<TableBuilder>(owning(borrowed));
        destroyed.set_table(*nested);
        reused.set_table(*nested);

        std::vector<NestedTable> items;
        items.emplace_back(*nested);
        items.emplace_back(*nested);
        destroyed.set_vector(std::move(items));
        nested.reset();
    }

    auto nested = owning(borrowed);
    std::vector<NestedTable> items;
    items.emplace_back(nested);
    items.emplace_back(nested);
    reused.set_vector(std::move(items));
    nested = TableBuilder(3, TableLayout());

    EXPECT_EQ(destroyed.to_bytes(), expected);
    EXPECT_EQ(reused.to_bytes(), expected);
}

/// So does a builder with a header, whose own bytes are nested
TEST(TableBuilder, ABuilderWithAHeaderNestedByReferenceMayBeDestroyedBeforeItsParentIsWritten) {
    const auto sized = [] {
        TableBuilder builder(1, TableLayout().sized());
        builder.set_string(std::string(40, 's'));
        return builder;
    };
    const auto expected = parent_of(sized);

    TableBuilder parent(2, TableLayout());
    {
        const auto nested = sized();
        parent.set_table(nested);
        std::vector<NestedTable> items;
        items.emplace_back(nested);
        items.emplace_back(nested);
        parent.set_vector(std::move(items));
    }
    EXPECT_EQ(parent.to_bytes(), expected);
}

}  // namespace
}  // namespace tafla::test
