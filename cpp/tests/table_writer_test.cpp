// A `TableSizer` counts each table as `TableBuilder` counts it, padding
// included, and its `TableWriter` writes the same bytes from the tests' calls
// as from the builder's, which writes its tables through a `TableWriter` too,
// with nested tables written in place. They fail as the builder fails: for a
// table too long for its offsets, a header too long and a version too large.
// A writer given other fields than the sizer added fails rather than writing
// past the bytes, and no calls make it crash, which the sanitizers check. The
// unchecked writer writes the same tables from the fields that were added. A
// writer into bytes that the caller gives writes the same table at their
// start, padding included, leaves the rest of them as they were, and rejects
// bytes too short before writing any.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <limits>
#include <list>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <variant>
#include <vector>

#include "common/build.hpp"
#include "common/read.hpp"
#include "common/strategy.hpp"
#include "common/write.hpp"

namespace tafla::test {
namespace {

/// What writing a table returned: its bytes or its error
struct Written {
    std::optional<std::vector<std::uint8_t>> bytes;
    std::optional<BuildError> error;
};

template <class Write>
Written written_by(Write write) {
    try {
        return {write().to_vector(), std::nullopt};
    } catch (const BuildError& error) {
        return {std::nullopt, error};
    }
}

bool same_details(const BuildError& left, const BuildError& right) {
    const auto& a = left.details();
    const auto& b = right.details();
    return a.kind == b.kind && a.offset_type == b.offset_type && a.first == b.first && a.second == b.second;
}

template <class Build>
BuildError build_error_of(Build build) {
    try {
        build();
    } catch (const BuildError& error) {
        return error;
    }
    throw std::logic_error("The build didn't fail");
}

/// Tables of the layouts that `layouts` generates whose nested tables a
/// `TableWriter` writes in place
rc::Gen<Table> in_place_tables(rc::Gen<Layout> layouts) {
    return rc::gen::map(strategy::tables(std::move(layouts)), nested_in_place);
}

rc::Gen<Layout> short_layouts() {
    return strategy::layouts(rc::gen::element(OffsetType::uint8, OffsetType::uint16));
}

RC_GTEST_PROP(TableWriter, SizesAnyTableAsTableBuilderCountsItAndWritesTheSameBytes, ()) {
    const auto table = *in_place_tables(strategy::layout());
    const auto built = written_by([&] { return to_bytes(table); });
    RC_PRE(built.bytes.has_value());

    RC_ASSERT(write(table).to_vector() == *built.bytes);
}

/// The bytes are arbitrary, so a table with padding comes out whole only if
/// the writer writes its padding too, and the table starts at any address
RC_GTEST_PROP(TableWriter, WritesAnyTableIntoTheStartOfGivenBytesAsIntoNewOnesAndLeavesTheOthers, ()) {
    const auto table = *in_place_tables(strategy::layout());
    const auto written = written_by([&] { return write(table); });
    RC_PRE(written.bytes.has_value());
    const auto& expected = *written.bytes;

    const auto before = *rc::gen::inRange<std::size_t>(0, 9);
    const auto after = *rc::gen::inRange<std::size_t>(0, 9);
    const auto given = *rc::gen::container<std::vector<std::uint8_t>>(before + expected.size() + after,
                                                                      rc::gen::arbitrary<std::uint8_t>());

    auto bytes = given;
    const auto length = write_into(table, std::span(bytes).subspan(before));

    RC_ASSERT(length == expected.size());
    RC_ASSERT(std::ranges::equal(std::span(bytes).subspan(before, length), expected));
    RC_ASSERT(std::ranges::equal(std::span(bytes).first(before), std::span(given).first(before)));
    RC_ASSERT(std::ranges::equal(std::span(bytes).last(after), std::span(given).last(after)));
}

/// The unchecked writer, which tafla-gen's code of a plain fields struct
/// writes with, writes the same table from the fields that the sizer added,
/// into new bytes and into the start of given ones, leaving the others, and
/// fails as the checked one does for a table too long for its offsets
RC_GTEST_PROP(TableWriter, AnUncheckedWriterWritesAnyTableAsTheCheckedOneDoes, ()) {
    const auto table = *in_place_tables(strategy::layout());
    const auto written = written_by([&] { return write(table); });
    const auto unchecked = written_by([&] { return write_unchecked(table); });

    RC_ASSERT(unchecked.bytes == written.bytes);
    RC_ASSERT(unchecked.error.has_value() == written.error.has_value());
    if (written.error) {
        RC_ASSERT(same_details(*unchecked.error, *written.error));
        return;
    }

    const auto& expected = *written.bytes;
    const auto before = *rc::gen::inRange<std::size_t>(0, 9);
    const auto after = *rc::gen::inRange<std::size_t>(0, 9);
    const auto given = *rc::gen::container<std::vector<std::uint8_t>>(before + expected.size() + after,
                                                                      rc::gen::arbitrary<std::uint8_t>());

    auto bytes = given;
    const auto length = write_unchecked_into(table, std::span(bytes).subspan(before));

    RC_ASSERT(length == expected.size());
    RC_ASSERT(std::ranges::equal(std::span(bytes).subspan(before, length), expected));
    RC_ASSERT(std::ranges::equal(std::span(bytes).first(before), std::span(given).first(before)));
    RC_ASSERT(std::ranges::equal(std::span(bytes).last(after), std::span(given).last(after)));
}

RC_GTEST_PROP(TableWriter, RejectsGivenBytesShorterThanTheTableBeforeWritingAny, ()) {
    const auto table = *in_place_tables(strategy::layout());
    const auto written = written_by([&] { return write(table); });
    RC_PRE(written.bytes.has_value() && !written.bytes->empty());
    const auto length = written.bytes->size();

    const auto shorter = *rc::gen::inRange<std::size_t>(0, length);
    const auto given = *rc::gen::container<std::vector<std::uint8_t>>(shorter, rc::gen::arbitrary<std::uint8_t>());

    auto bytes = given;
    try {
        static_cast<void>(write_into(table, bytes));
        RC_FAIL("Bytes shorter than the table were written");
    } catch (const std::invalid_argument& error) {
        const auto message = "The table is " + std::to_string(length) + " bytes, longer than the " +
                             std::to_string(shorter) + " bytes given";
        RC_ASSERT(std::string(error.what()) == message);
    }
    RC_ASSERT(bytes == given);
}

/// The index of the root field that `TableBuilder` fails to set, whether the
/// root or a table nested in that field is too long
std::optional<std::size_t> failing_field(const Table& table) {
    auto builder = builder_of(table);
    for (std::size_t index = 0; index < table.fields.size(); ++index) {
        try {
            set_field(table.fields[index], builder);
        } catch (const BuildError&) {
            return index;
        }
    }
    return std::nullopt;
}

/// TableBuilder reports the error of a nested table too long for its offsets,
/// which the sizer counts as part of the root, so only the errors' kinds are
/// the same, and the field of the root that fails
RC_GTEST_PROP(TableWriter, FailsAsTableBuilderFailsForAnyTableTooLongForItsOffsets, ()) {
    auto longer = *in_place_tables(short_layouts());
    const auto length = *rc::gen::inRange<std::size_t>(0, 301);
    longer.fields.push_back({std::vector<std::uint8_t>(length, 0)});

    const auto written = written_by([&] { return write(longer); });
    const auto built = written_by([&] { return to_bytes(longer); });

    RC_ASSERT(written.bytes.has_value() == built.bytes.has_value());
    if (written.bytes) {
        RC_ASSERT(*written.bytes == *built.bytes);
    } else {
        RC_ASSERT(written.error->kind() == built.error->kind());
        if (written.error->kind() == BuildError::Kind::too_long) {
            RC_ASSERT(std::optional(written.error->index()) == failing_field(longer));
        }
    }

    // Into bytes longer than any table of its offsets, it fails alike
    std::vector<std::uint8_t> bytes(max_value(longer.layout.offset_type) + 1);
    const auto into = written_by([&] { return Bytes::copy_of(std::span(bytes).first(write_into(longer, bytes))); });
    RC_ASSERT(into.bytes == written.bytes);
    if (!into.bytes) {
        RC_ASSERT(same_details(*into.error, *written.error));
    }
}

/// Fields after which a table's length doesn't depend on where they start:
/// those that aren't padded, from tables of `uint8` offsets, which hold few
/// enough values to fit after others more often than not
rc::Gen<Field> unpadded_field() {
    const auto unpadded = [](const Field& field) {
        return field.alignment() == Alignment::one && !std::holds_alternative<TableField>(field.value);
    };
    const auto tables =
        rc::gen::suchThat(strategy::tables(strategy::layouts(rc::gen::just(OffsetType::uint8))),
                          [unpadded](const Table& table) { return std::ranges::any_of(table.fields, unpadded); });

    return rc::gen::map(tables,
                        [unpadded](const Table& table) { return *std::ranges::find_if(table.fields, unpadded); });
}

/// The fields' lengths don't depend on where they start after the bytes, so
/// that the bytes can make the table exactly as long as its offsets address
RC_GTEST_PROP(TableWriter, WritesATableAsLongAsItsOffsetsAddressAndFailsForOneAByteLonger, ()) {
    const auto table = *in_place_tables(short_layouts());
    const auto last = *unpadded_field();

    const auto offset_type = table.layout.offset_type;
    const std::size_t max = max_value(offset_type);
    const auto with_bytes = [&](std::size_t length) {
        auto longer = table;
        longer.fields.push_back({std::vector<std::uint8_t>(length, 0)});
        longer.fields.push_back(last);
        return nested_in_place(longer);
    };

    const auto shortest = written_by([&] { return to_bytes(with_bytes(0)); });
    RC_PRE(shortest.bytes.has_value());
    const auto room = max - shortest.bytes->size();

    const auto longest = with_bytes(room);
    const auto bytes = write(longest);
    RC_ASSERT(bytes.size() == max);
    RC_ASSERT(bytes == to_bytes(longest));

    const auto error = BuildError::too_long(table.fields.size() + 1, max + 1, offset_type);
    const auto too_long = with_bytes(room + 1);
    RC_ASSERT(same_details(build_error_of([&] { static_cast<void>(write(too_long)); }), error));
    RC_ASSERT(same_details(build_error_of([&] { static_cast<void>(to_bytes(too_long)); }), error));
}

/// A writer given a field of another length than the sizer added fails, and
/// one given a field of the same length writes it as TableBuilder does, since
/// the bytes come from the fields written
RC_GTEST_PROP(TableWriter, AWriterOfOtherFieldsThanThoseSizedFailsOrWritesThemAsTableBuilderDoes, ()) {
    const auto table = *in_place_tables(strategy::layout());
    const auto replacements = *strategy::table();
    RC_PRE(!table.fields.empty() && !replacements.fields.empty());
    const auto built = written_by([&] { return to_bytes(table); });
    RC_PRE(built.bytes.has_value());

    const auto at = *rc::gen::inRange<std::size_t>(0, table.fields.size());
    const auto with = *rc::gen::inRange<std::size_t>(0, replacements.fields.size());

    auto replaced = table;
    replaced.fields[at] = replacements.fields[with];
    const auto written_table = nested_in_place(replaced);

    const auto written = written_by([&] { return write_as(table, written_table); });
    if (written.bytes) {
        RC_ASSERT(*written.bytes == to_bytes(written_table).to_vector());
    } else {
        RC_ASSERT(written.error->kind() == BuildError::Kind::not_as_sized);
        RC_ASSERT(written.error->length() == built.bytes->size());
    }
}

/// Writes a table of an array of `before` bytes and an array of `structs`,
/// with `set_structs()` and with `set_struct_array()`
template <std::size_t Size>
std::pair<Written, Written> write_structs(OffsetType offset_type, std::size_t before,
                                          const std::vector<std::array<std::uint8_t, Size>>& structs,
                                          Alignment alignment) {
    const auto write_with = [&](auto set) {
        return written_by([&] {
            TableSizer sizer(2, TableLayout().with_offset_type(offset_type));
            sizer.add_uint8_array(before);
            sizer.add_struct_array(structs.size(), Size, alignment);

            auto writer = sizer.writer();
            writer.set_uint8_array(0, std::vector<std::uint8_t>(before, 7));
            set(writer);
            return writer.finish();
        });
    };

    std::vector<std::uint8_t> all;
    for (const auto& item : structs) {
        all.insert(all.end(), item.begin(), item.end());
    }

    return {
        write_with([&](TableWriter& writer) {
            const auto copy = [](const std::array<std::uint8_t, Size>& item, std::uint8_t* bytes) {
                std::ranges::copy(item, bytes);
            };
            writer.set_structs<Size>(1, structs, copy, alignment);
        }),
        write_with([&](TableWriter& writer) { writer.set_struct_array(1, all, Size, alignment); }),
    };
}

bool same_written(const Written& left, const Written& right) {
    if (left.bytes || right.bytes) {
        return left.bytes == right.bytes;
    }
    return same_details(*left.error, *right.error);
}

template <std::size_t Size>
rc::Gen<std::vector<std::array<std::uint8_t, Size>>> structs_of(std::size_t max) {
    return rc::gen::mapcat(rc::gen::inRange<std::size_t>(0, max), [](std::size_t count) {
        return rc::gen::container<std::vector<std::array<std::uint8_t, Size>>>(
            count, rc::gen::container<std::array<std::uint8_t, Size>>(rc::gen::arbitrary<std::uint8_t>()));
    });
}

/// `set_structs()` writes the bytes that `set_struct_array()` writes from all
/// the structs' bytes, wherever the array starts, and fails as it fails for a
/// table too long for its offsets
RC_GTEST_PROP(TableWriter, WritesStructsFromTheirConversionAsFromAllTheirBytes, ()) {
    const auto offset_type = *strategy::offset_type();
    const auto before = *rc::gen::inRange<std::size_t>(0, 8);
    const auto alignment = *rc::gen::element(Alignment::one, Alignment::two, Alignment::four, Alignment::eight);
    const auto triples = *structs_of<3>(24);
    const auto octets = *structs_of<8>(40);

    const auto [from_triples, from_triple_bytes] = write_structs(offset_type, before, triples, alignment);
    RC_ASSERT(same_written(from_triples, from_triple_bytes));

    const auto [from_octets, from_octet_bytes] = write_structs(offset_type, before, octets, alignment);
    RC_ASSERT(same_written(from_octets, from_octet_bytes));
}

/// A nested table of a uint8 and a uint16, whose fields' sizes are fixed,
/// which it writes whole, as tafla-gen's fields structs of such tables do
struct FixedPair {
    std::uint8_t first;
    std::uint16_t second;

    static constexpr std::size_t SIZE = 11;

    void to_bytes(std::uint8_t* bytes) const noexcept {
        detail::store(bytes, std::uint32_t{8});
        detail::store(bytes + 4, std::uint32_t{9});
        detail::store(bytes + 8, first);
        detail::store(bytes + 9, second);
    }
};

static_assert(FixedTable<FixedPair>);

/// Writes a table of an array of `before` bytes and a vector of `pairs`:
/// whole, with `add_fixed_vector()` and `set_fixed_vector()`, and field by
/// field, as nested tables of the vector
std::pair<Written, Written> write_fixed_vector(std::size_t before, const std::vector<FixedPair>& pairs) {
    const auto whole = written_by([&] {
        TableSizer sizer(2, TableLayout());
        sizer.add_uint8_array(before);
        sizer.add_fixed_vector(pairs.size(), FixedPair::SIZE);

        auto writer = sizer.writer();
        writer.set_uint8_array(0, std::vector<std::uint8_t>(before, 7));
        writer.set_fixed_vector<FixedPair>(1, pairs);
        return writer.finish();
    });

    const auto by_field = written_by([&] {
        TableSizer sizer(2, TableLayout());
        sizer.add_uint8_array(before);
        sizer.add_vector(pairs.size());
        for (std::size_t item = 0; item < pairs.size(); ++item) {
            const auto parent = sizer.start_table(2);
            sizer.add_uint8();
            sizer.add_uint16();
            sizer.end_table(parent);
        }

        auto writer = sizer.writer();
        writer.set_uint8_array(0, std::vector<std::uint8_t>(before, 7));
        const auto vector = writer.set_vector(1, pairs.size());
        for (std::size_t item = 0; item < pairs.size(); ++item) {
            const auto parent = writer.start_table(2);
            writer.set_uint8(0, pairs[item].first);
            writer.set_uint16(1, pairs[item].second);
            writer.end_table(parent);
            writer.set_item_end(vector, item);
        }
        return writer.finish();
    });

    return {whole, by_field};
}

/// A vector of tables of fixed size, written whole, takes the bytes that its
/// tables take written field by field, after a field of any length
RC_GTEST_PROP(TableWriter, WritesAVectorOfFixedTablesAsItsTablesFieldByField, ()) {
    const auto before = *rc::gen::inRange<std::size_t>(0, 8);
    const auto pairs = *rc::gen::container<std::vector<FixedPair>>(
        rc::gen::construct<FixedPair>(rc::gen::arbitrary<std::uint8_t>(), rc::gen::arbitrary<std::uint16_t>()));

    const auto [whole, by_field] = write_fixed_vector(before, pairs);
    RC_ASSERT(whole.bytes.has_value());
    RC_ASSERT(whole.bytes == by_field.bytes);
}

/// A sizer of the table with every field added
TableSizer sized(const Table& table) {
    auto sizer = sizer_of(table);
    for (const auto& field : table.fields) {
        add_field(field, sizer, table.layout.offset_type);
    }
    return sizer;
}

/// Calls in any order, with any indices, counts and items, write a table or
/// fail with an error, and never write past its length
RC_GTEST_PROP(TableWriter, NoCallsMakeAWriterCrash, ()) {
    const auto table = *strategy::table();

    // Mostly small, so that they fit, and sometimes any
    const auto small = rc::gen::weightedOneOf<std::size_t>({
        {4, rc::gen::inRange<std::size_t>(0, 8)},
        {1, rc::gen::arbitrary<std::size_t>()},
    });
    const auto alignments = rc::gen::element(Alignment::one, Alignment::two, Alignment::four, Alignment::eight);
    const auto calls = *rc::gen::resize(
        rc::kNominalSize, rc::gen::mapcat(rc::gen::inRange<std::size_t>(0, 25), [=](std::size_t count) {
            return rc::gen::container<std::vector<std::tuple<int, std::size_t, std::size_t, Alignment>>>(
                count, rc::gen::tuple(rc::gen::inRange(0, 15), small, small, alignments));
        }));

    std::optional<TableSizer> sizer;
    try {
        sizer = sized(table);
        static_cast<void>(sizer->byte_length());
    } catch (const BuildError&) {
        return;
    }
    const auto length = sizer->byte_length();
    auto writer = sizer->writer();

    std::vector<WriterParent> parents;
    std::vector<VectorPosition> vectors;
    for (const auto& [kind, index, count, alignment] : calls) {
        const auto few = count % 12;
        switch (kind) {
            case 0:
                writer.set_uint8(index, 1);
                break;
            case 1:
                writer.set_float64_array(index, std::vector<double>(few, -0.0));
                break;
            case 2: {
                std::string string;
                for (std::size_t character = 0; character < few; ++character) {
                    string += "\xf0\x9f\xa6\x80";
                }
                writer.set_string(index, string);
                break;
            }
            case 3:
                writer.set_struct_array(index, std::vector<std::uint8_t>(few, 1), count % 4, Alignment::two);
                break;
            case 4: {
                const std::vector<std::int16_t> structs(few, -1);
                const auto store = [](std::int16_t value, std::uint8_t* bytes) { detail::store(bytes, value); };
                writer.set_structs<2>(index, structs, store, Alignment::two);
                break;
            }
            case 5:
                writer.set_table(index, alignment);
                break;
            case 6:
                parents.push_back(writer.start_table(index));
                break;
            case 7:
                if (!parents.empty()) {
                    writer.end_table(parents.back());
                    parents.pop_back();
                }
                break;
            case 8:
                vectors.push_back(writer.set_vector(index, count));
                break;
            case 9:
                writer.set_bool_array(index, Bools(few));
                break;
            case 10:
                writer.set_float16_array(index, std::vector<float>(few, 1.5F));
                break;
            case 11:
                writer.set_fixed_vector<FixedPair>(index, std::vector<FixedPair>(few, {1, 2}));
                break;
            case 12:
                if (!vectors.empty()) {
                    writer.set_item_end(vectors.back(), index);
                }
                break;
            case 13:
                vectors.push_back(writer.set_vector(index, count, alignment));
                break;
            default:
                if (!vectors.empty()) {
                    writer.set_item_end(vectors.back(), index, alignment);
                }
                break;
        }
    }

    try {
        RC_ASSERT(writer.finish().size() == length);
    } catch (const BuildError&) {
        // Calls other than those sized fail
    }
}

TEST(TableWriter, PadsAStructArrayANestedTableAndAVectorAsTableBuilderCountsTheirPadding) {
    // A uint8 leaves the uint32[] 3 bytes short of its alignment, the array
    // leaves the structs 2 bytes short of theirs, and the structs leave the
    // nested table of float64s 6 bytes short
    const auto nested = [](std::vector<Field> fields) {
        return Nested{Source::builder, {Layout::headerless(OffsetType::uint16), std::nullopt, std::move(fields)}};
    };
    const Table table{
        {true, true, OffsetType::uint16},
        7,
        {
            {std::uint8_t{1}},
            {std::vector<std::uint32_t>{2, 3}},
            {StructArray{{ScalarType::uint16, ScalarType::float64}, {{{std::uint16_t{4}}, {5.0}}}}},
            {TableField{nested({{std::vector<double>{6.0}}}), std::nullopt}},
            {VectorField{{nested({{std::string("\xf0\x9f\xa6\x80")}})}}},
        },
    };

    const std::vector<std::uint8_t> expected{
        // The length, the version and the offsets of the fields
        76,
        0,
        7,
        0,
        14,
        0,
        18,
        0,
        30,
        0,
        48,
        0,
        64,
        0,
        // The uint8, the padding, the count and the uint32s
        1,
        0,
        0,
        0,
        2,
        0,
        2,
        0,
        0,
        0,
        3,
        0,
        0,
        0,
        // The padding, the count and the struct of a uint16 and a float64
        0,
        0,
        1,
        0,
        4,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0x14,
        0x40,
        // The padding, and the nested table: its offset, its padding, the
        // count and the float64
        0,
        0,
        0,
        0,
        0,
        0,
        6,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0x18,
        0x40,
        // The vector's count and end, and its item: its offset, and the
        // string's length and bytes
        1,
        0,
        12,
        0,
        2,
        0,
        4,
        0,
        0xf0,
        0x9f,
        0xa6,
        0x80,
    };

    const auto bytes = write(table);
    EXPECT_EQ(bytes.to_vector(), expected);
    EXPECT_EQ(to_bytes(table).to_vector(), expected);
    EXPECT_EQ(read_table(bytes, table), table);
}

TEST(TableWriter, NamesTheRootFieldThatMakesTheTableTooLongWithTheLengthAfterIt) {
    // A vector of three items of 102 bytes, which is too long for `uint8`
    // offsets after its second item, and makes the table 314 bytes
    const Nested item{Source::builder,
                      {Layout::headerless(OffsetType::uint8), std::nullopt, {{std::vector<std::uint8_t>(100, 0)}}}};
    const Table table{
        Layout::headerless(OffsetType::uint8),
        std::nullopt,
        {{std::uint8_t{1}}, {VectorField{{item, item, item}}}, {std::uint8_t{2}}},
    };

    const auto error = BuildError::too_long(1, 314, OffsetType::uint8);
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(write(table)); }), error));
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(to_bytes(table)); }), error));
}

TEST(TableWriter, RejectsATableOfUint32OffsetsPast4GiBBeforeAllocatingIt) {
    // The table would hold its offset, its count and 2^30 uint32s
    TableSizer sizer(1, TableLayout());
    sizer.add_uint32_array(std::size_t{1} << 30);

    const auto error = BuildError::too_long(0, 4'294'967'304, OffsetType::uint32);
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(sizer.byte_length()); }), error));
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(sizer.writer()); }), error));
    EXPECT_STREQ(error.what(), "Field 1 makes the table 4294967304 bytes, too long for uint32 offsets");
}

TEST(TableWriter, CountsLengthsPastAnySizeWithoutOverflowing) {
    TableSizer sizer(3, TableLayout());
    sizer.add_uint8();
    sizer.add_float64_array(SIZE_MAX);
    sizer.add_vector(SIZE_MAX);
    for (int item = 0; item < 3; ++item) {
        const auto parent = sizer.start_table(SIZE_MAX);
        sizer.add_struct_array(SIZE_MAX, SIZE_MAX, Alignment::eight);
        sizer.add_table(Alignment::eight);
        sizer.end_table(parent);
    }

    const auto error = build_error_of([&] { static_cast<void>(sizer.writer()); });
    EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
    EXPECT_EQ(error.index(), 1U);
    EXPECT_EQ(error.offset_type(), OffsetType::uint32);
}

/// Counts or sizes of any magnitude: small ones, which a builder can hold,
/// and ones near each power of two up to SIZE_MAX, whose products wrap 32 or
/// 64 bits
rc::Gen<std::size_t> magnitudes(std::size_t smallest) {
    const auto near_power = rc::gen::apply(
        [smallest](int shift, int delta) {
            const auto power = SIZE_MAX >> shift;
            return (std::max)(power - (std::min)(power, static_cast<std::size_t>(delta)), smallest);
        },
        rc::gen::inRange(0, std::numeric_limits<std::size_t>::digits), rc::gen::inRange(0, 9));
    return rc::gen::oneOf(rc::gen::inRange<std::size_t>(smallest, 64), near_power);
}

/// The lengths of a table of `fields` `uint8`s, an array of `count` structs
/// of `size` bytes and a last `uint8`, after its array and after its last
/// field, counted from SPEC.md's layout: exactly, or UINT64_MAX past it
struct ArrayTableLengths {
    std::uint64_t after_array;
    std::uint64_t after_last;
};

ArrayTableLengths array_table_lengths(OffsetType offset_type, std::size_t fields, std::uint64_t count,
                                      std::uint64_t size, Alignment alignment) {
    const std::uint64_t width = offset_size(offset_type);
    const std::uint64_t elements = width * (fields + 2) + fields + width;
    const std::uint64_t align = alignment_bytes(alignment);
    const std::uint64_t start = (elements + align - 1) / align * align;

    const bool saturated = count != 0 && size > (UINT64_MAX - start) / count;
    const auto after_array = saturated ? UINT64_MAX : start + count * size;
    return {after_array, after_array == UINT64_MAX ? UINT64_MAX : after_array + 1};
}

/// The sizer counts an array of any count and size exactly, past 4 GiB in a
/// 32-bit size_t too, saturating only past 64 bits, and names the field that
/// makes the table too long with the length after it, as TableBuilder
/// counts the arrays that it can hold
RC_GTEST_PROP(TableWriter, CountsAnArrayOfAnyCountAndSizeExactlyOrSaturated, ()) {
    const auto offset_type = *rc::gen::element(OffsetType::uint8, OffsetType::uint16, OffsetType::uint32);
    const auto fields = *rc::gen::inRange<std::size_t>(0, 8);
    const auto count = *magnitudes(0);
    const auto size = *magnitudes(1);
    const auto alignment = *rc::gen::element(Alignment::one, Alignment::two, Alignment::four, Alignment::eight);

    const auto layout = TableLayout().with_offset_type(offset_type);
    const auto lengths = array_table_lengths(offset_type, fields, count, size, alignment);
    const std::uint64_t max = max_value(offset_type);

    TableSizer sizer(fields + 2, layout);
    for (std::size_t field = 0; field < fields; ++field) {
        sizer.add_uint8();
    }
    sizer.add_struct_array(count, size, alignment);
    sizer.add_uint8();

    std::optional<BuildError> expected;
    if (lengths.after_array > max) {
        expected = BuildError::too_long(fields, lengths.after_array, offset_type);
    } else if (lengths.after_last > max) {
        expected = BuildError::too_long(fields + 1, lengths.after_last, offset_type);
    }

    if (expected) {
        RC_ASSERT(same_details(build_error_of([&] { static_cast<void>(sizer.byte_length()); }), *expected));
    } else {
        RC_ASSERT(sizer.byte_length() == lengths.after_last);
    }

    // Arrays short enough for a builder to hold
    if (lengths.after_array <= 4096) {
        const std::vector<std::uint8_t> bytes(static_cast<std::size_t>(count * size), 0);
        TableBuilder builder(fields + 2, layout);
        for (std::size_t field = 0; field < fields; ++field) {
            builder.set_uint8(0);
        }

        const auto built = written_by([&] {
            builder.set_struct_array(bytes, static_cast<std::size_t>(size), alignment);
            builder.set_uint8(0);
            return builder.to_bytes();
        });
        if (expected) {
            RC_ASSERT(built.error.has_value());
            RC_ASSERT(same_details(*built.error, *expected));
        } else {
            RC_ASSERT(built.bytes->size() == lengths.after_last);
        }
    }
}

TEST(TableWriter, RejectsAHeaderTooLongForItsOffsetsAsTableBuilderDoes) {
    for (const auto offset_type : {OffsetType::uint8, OffsetType::uint16}) {
        const std::size_t max = max_value(offset_type);
        const auto width = offset_size(offset_type);

        for (const bool sized : {false, true}) {
            auto layout = TableLayout().with_offset_type(offset_type);
            if (sized) {
                layout = layout.sized();
            }
            const auto fields = max / width - (sized ? 1 : 0);

            EXPECT_NO_THROW(TableSizer(fields, layout));
            EXPECT_TRUE(same_details(build_error_of([&] { TableSizer(fields + 1, layout); }),
                                     build_error_of([&] { TableBuilder(fields + 1, layout); })));

            const auto versioned = layout.with_version(0);
            EXPECT_NO_THROW(TableSizer(fields - 1, versioned));
            EXPECT_TRUE(same_details(build_error_of([&] { TableSizer(fields, versioned); }),
                                     build_error_of([&] { TableBuilder(fields, versioned); })));
        }
    }

    EXPECT_TRUE(same_details(build_error_of([] { TableSizer(SIZE_MAX, TableLayout()); }),
                             build_error_of([] { TableBuilder(SIZE_MAX, TableLayout()); })));
}

TEST(TableWriter, RejectsAVersionTooLargeForItsSlotAsTableBuilderDoes) {
    for (const auto& [offset_type, version] :
         {std::pair{OffsetType::uint8, 0x100U}, std::pair{OffsetType::uint16, 0x1'0000U}}) {
        const auto layout = TableLayout().with_offset_type(offset_type);
        const auto error = BuildError::version_too_large(version, offset_type);

        EXPECT_TRUE(same_details(build_error_of([&] { TableSizer(1, layout.with_version(version)); }), error));
        EXPECT_TRUE(same_details(build_error_of([&] { TableBuilder(1, layout.with_version(version)); }), error));
        EXPECT_NO_THROW(TableSizer(1, layout.with_version(version - 1)));
    }
}

TEST(TableWriter, FailsForAStringLongerThanTheOneSized) {
    TableSizer sizer(1, TableLayout());
    sizer.add_string("a");
    auto writer = sizer.writer();
    writer.set_string(0, "ab");

    // The offset and length were written before the string didn't fit
    EXPECT_TRUE(
        same_details(build_error_of([&] { static_cast<void>(writer.finish()); }), BuildError::not_as_sized(8, 9)));
}

TEST(TableWriter, WritesAnArrayOfBoolsAsTableBuilderDoes) {
    const bool values[] = {false, true, true};

    TableSizer sizer(2, TableLayout());
    sizer.add_bool_array(3);
    sizer.add_bool_array(0);
    auto writer = sizer.writer();
    writer.set_bool_array(0, values);
    writer.set_bool_array(1, {});

    TableBuilder builder(2, TableLayout());
    builder.set_uint8_array(std::vector<std::uint8_t>{0, 1, 1});
    builder.set_uint8_array(std::vector<std::uint8_t>());
    EXPECT_EQ(writer.finish(), builder.to_bytes());
}

/// Float16s are written rounded from floats, as `TableBuilder` rounds them,
/// or as their bits
TEST(TableWriter, WritesFloat16sAsTableBuilderDoes) {
    const std::vector<float> floats{1.5F, 65520.0F, -std::numeric_limits<float>::quiet_NaN()};
    const std::vector<Float16> float16s{Float16::from_bits(0x7d01), Float16::from_bits(0x8000)};

    TableSizer sizer(4, TableLayout());
    sizer.add_float16();
    sizer.add_float16_array(floats.size());
    sizer.add_float16_array(float16s.size());
    sizer.add_float16_array(0);
    auto writer = sizer.writer();
    writer.set_float16(0, 0.1F);
    writer.set_float16_array(1, floats);
    writer.set_float16_array(2, float16s);
    writer.set_float16_array(3, std::span<const Float16>());

    TableBuilder builder(4, TableLayout());
    builder.set_uint16(0x2e66);
    builder.set_uint16_array(std::vector<std::uint16_t>{0x3e00, 0x7c00, 0xfe00});
    builder.set_uint16_array(std::vector<std::uint16_t>{0x7d01, 0x8000});
    builder.set_uint16_array(std::vector<std::uint16_t>());
    EXPECT_EQ(writer.finish(), builder.to_bytes());
}

TEST(TableWriter, FailsForMoreFloat16sThanThoseSized) {
    for (const auto count : {2U, 16U, 33U}) {
        SCOPED_TRACE(count);
        TableSizer sizer(1, TableLayout());
        sizer.add_float16_array(count - 1);
        auto writer = sizer.writer();
        writer.set_float16_array(0, std::vector<float>(count, 1.5F));

        // The offset and count were written before the float16s didn't fit
        const auto error = build_error_of([&] { static_cast<void>(writer.finish()); });
        EXPECT_TRUE(same_details(error, BuildError::not_as_sized(8, sizer.byte_length())));
    }
}

TEST(TableWriter, FailsForMoreBoolsThanThoseSized) {
    TableSizer sizer(1, TableLayout());
    sizer.add_bool_array(1);
    auto writer = sizer.writer();
    writer.set_bool_array(0, Bools{true, false});

    // The offset and count were written before the bools didn't fit
    EXPECT_TRUE(
        same_details(build_error_of([&] { static_cast<void>(writer.finish()); }), BuildError::not_as_sized(8, 9)));
}

TEST(TableWriter, FailsForFieldsShorterThanThoseSized) {
    TableSizer sizer(1, TableLayout());
    sizer.add_string("ab");
    auto writer = sizer.writer();
    writer.set_string(0, "a");

    const auto error = build_error_of([&] { static_cast<void>(writer.finish()); });
    EXPECT_TRUE(same_details(error, BuildError::not_as_sized(9, 10)));
    EXPECT_EQ(error.written(), 9U);
    EXPECT_EQ(error.length(), 10U);
    EXPECT_STREQ(error.what(), "The fields wrote 9 of the table's 10 bytes");
}

TEST(TableWriter, FailsForStringsOfAVectorLongerOrShorterThanThoseSized) {
    const std::vector<std::string_view> sized{"a", "b"};
    const auto writer_of = [&sized] {
        TableSizer sizer(1, TableLayout());
        sizer.add_string_vector(sized);
        return sizer.writer();
    };
    const auto finish = [](TableWriter& writer) { static_cast<void>(writer.finish()); };

    // The table's offset, the count, two ends and "a" were written before
    // "bc" didn't fit
    const std::vector<std::string_view> longer{"a", "bc"};
    auto longer_writer = writer_of();
    longer_writer.set_string_vector(0, longer);
    EXPECT_TRUE(same_details(build_error_of([&] { finish(longer_writer); }), BuildError::not_as_sized(17, 18)));

    // Without room for a third end, after the table's offset
    const std::vector<std::string_view> more{"a", "b", ""};
    auto more_writer = writer_of();
    more_writer.set_string_vector(0, more);
    EXPECT_TRUE(same_details(build_error_of([&] { finish(more_writer); }), BuildError::not_as_sized(4, 18)));

    const std::vector<std::string_view> shorter{"a", ""};
    auto shorter_writer = writer_of();
    shorter_writer.set_string_vector(0, shorter);
    EXPECT_TRUE(same_details(build_error_of([&] { finish(shorter_writer); }), BuildError::not_as_sized(17, 18)));

    auto writer = writer_of();
    writer.set_string_vector(0, sized);
    TableBuilder builder(1, TableLayout());
    builder.set_string_vector(sized);
    EXPECT_EQ(writer.finish(), builder.to_bytes());
}

TEST(TableWriter, FailsForAFieldPastItsTablesFields) {
    TableSizer sizer(2, TableLayout());
    sizer.add_uint8();
    sizer.add_table(Alignment::one);
    const auto sizer_parent = sizer.start_table(1);
    sizer.add_uint8();
    sizer.end_table(sizer_parent);

    auto writer = sizer.writer();
    writer.set_uint8(0, 1);
    writer.set_table(1, Alignment::one);
    const auto parent = writer.start_table(1);
    writer.set_uint8(1, 2);
    writer.end_table(parent);

    EXPECT_TRUE(
        same_details(build_error_of([&] { static_cast<void>(writer.finish()); }), BuildError::too_many_fields(1)));
}

TEST(TableWriter, FailsForAnItemPastItsVectorsItems) {
    TableSizer sizer(1, TableLayout());
    sizer.add_vector(1);
    const auto sizer_parent = sizer.start_table(0);
    sizer.end_table(sizer_parent);

    auto writer = sizer.writer();
    const auto vector = writer.set_vector(0, 1);
    const auto parent = writer.start_table(0);
    writer.end_table(parent);
    writer.set_item_end(vector, 1);

    EXPECT_TRUE(
        same_details(build_error_of([&] { static_cast<void>(writer.finish()); }), BuildError::not_as_sized(12, 12)));
}

TEST(TableWriter, RejectsAnArrayOf0ByteStructsFromTheSizerAsTableBuilderDoes) {
    TableSizer sizer(1, TableLayout());
    sizer.add_struct_array(2, 0, Alignment::one);

    TableBuilder builder(1, TableLayout());
    const auto error =
        build_error_of([&] { builder.set_struct_array(std::vector<std::uint8_t>(), 0, Alignment::one); });
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(sizer.byte_length()); }), error));
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(sizer.writer()); }), error));
}

TEST(TableWriter, SizesAndWritesAStructOf0BytesAtTheNextFieldsOffset) {
    TableSizer sizer(2, TableLayout());
    sizer.add_struct(0);
    sizer.add_uint8();
    auto writer = sizer.writer();
    writer.set_struct(0, {});
    writer.set_uint8(1, 7);

    TableBuilder builder(2, TableLayout());
    builder.set_struct(std::span<const std::uint8_t>());
    builder.set_uint8(7);

    // Both fields' offsets are 8, after the two offsets
    const std::vector<std::uint8_t> expected{8, 0, 0, 0, 8, 0, 0, 0, 7};
    EXPECT_EQ(writer.finish().to_vector(), expected);
    EXPECT_EQ(builder.to_bytes().to_vector(), expected);
}

TEST(TableWriter, FailsForStructsOf0BytesAsForTheirBytes) {
    TableSizer sizer(1, TableLayout());
    sizer.add_struct_array(2, 2, Alignment::one);

    auto from_structs = sizer.writer();
    const std::vector<int> items{1, 2};
    from_structs.set_structs<0>(0, items, [](int, std::uint8_t*) {}, Alignment::one);
    auto from_bytes = sizer.writer();
    from_bytes.set_struct_array(0, {}, 0, Alignment::one);

    const auto error = BuildError::not_whole_structs(0, 0);
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(from_structs.finish()); }), error));
    EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(from_bytes.finish()); }), error));
}

/// `set_structs()` takes each item by reference, so the items can be any type,
/// such as one that holds a string, that converts into the structs
TEST(TableWriter, WritesStructsFromItemsOfAnyType) {
    const std::vector<std::pair<std::string, std::uint16_t>> items{{"a", 1}, {"b", 2}};
    TableSizer sizer(1, TableLayout());
    sizer.add_struct_array(items.size(), 2, Alignment::two);

    auto from_items = sizer.writer();
    const auto store = [](const std::pair<std::string, std::uint16_t>& item, std::uint8_t* bytes) {
        detail::store(bytes, item.second);
    };
    from_items.set_structs<2>(0, items, store, Alignment::two);
    auto from_bytes = sizer.writer();
    from_bytes.set_struct_array(0, std::vector<std::uint8_t>{1, 0, 2, 0}, 2, Alignment::two);

    EXPECT_EQ(from_items.finish(), from_bytes.finish());
}

TEST(TableWriter, FailsForBytesThatArentWholeStructsAsTableBuilderDoes) {
    for (const auto& [length, size] : {std::pair<std::size_t, std::size_t>{5, 2}, {4, 0}, {0, 0}}) {
        TableSizer sizer(1, TableLayout());
        sizer.add_struct_array(2, 2, Alignment::one);
        auto writer = sizer.writer();
        writer.set_struct_array(0, std::vector<std::uint8_t>(length, 0), size, Alignment::one);

        TableBuilder builder(1, TableLayout());
        const auto error = build_error_of(
            [&] { builder.set_struct_array(std::vector<std::uint8_t>(length, 0), size, Alignment::one); });
        EXPECT_TRUE(same_details(build_error_of([&] { static_cast<void>(writer.finish()); }), error));
    }
}

TEST(TableWriter, WritesAnEmptyTableWithoutBytes) {
    TableSizer sizer(0, TableLayout());
    auto writer = sizer.writer();
    const auto bytes = writer.finish();
    EXPECT_TRUE(bytes.empty());

    auto into = sizer.writer(std::span<std::uint8_t>());
    EXPECT_EQ(into.finish_into(), 0U);
}

/// Each writer is finished as the writer of its bytes, and finishing it as
/// the other throws, without changing it
TEST(TableWriter, FinishesAWriterIntoGivenBytesWithFinishIntoAndOneIntoNewBytesWithFinish) {
    TableSizer sizer(1, TableLayout());
    sizer.add_uint8();
    std::array<std::uint8_t, 6> bytes{};
    bytes.fill(0xee);

    auto given = sizer.writer(bytes);
    given.set_uint8(0, 7);
    EXPECT_THROW(static_cast<void>(given.finish()), std::logic_error);
    EXPECT_EQ(given.finish_into(), 5U);
    EXPECT_EQ(bytes, (std::array<std::uint8_t, 6>{4, 0, 0, 0, 7, 0xee}));

    auto fresh = sizer.writer();
    fresh.set_uint8(0, 7);
    EXPECT_THROW(static_cast<void>(fresh.finish_into()), std::logic_error);
    EXPECT_EQ(fresh.finish().to_vector(), (std::vector<std::uint8_t>{4, 0, 0, 0, 7}));
}

/// Strings and structs of up to 16 bytes are copied by their first and last
/// bytes, which overlap, and longer ones whole: each length, from any
/// address to any, writes exactly its bytes, as the builder writes them, and
/// none past the table, which ends with them
TEST(TableWriter, CopiesStringsAndStructsOfAnyLengthFromAndToAnyAddressWithoutWritingPastThem) {
    std::string characters;
    std::vector<std::uint8_t> bytes;
    for (std::size_t index = 0; index < 48; ++index) {
        characters.push_back(static_cast<char>('A' + index));
        bytes.push_back(static_cast<std::uint8_t>(0x80 + index));
    }

    for (std::size_t length = 0; length <= 40; ++length) {
        for (std::size_t from = 0; from < 8; ++from) {
            // Bytes before the string and the struct move them to any
            // address
            for (std::size_t before = 0; before < 8; ++before) {
                const std::string_view string(characters.data() + from, length);
                const std::span<const std::uint8_t> structure(bytes.data() + from, length);
                const std::vector<std::uint8_t> padding(before, 0x11);

                TableSizer sizer(3, TableLayout());
                sizer.add_uint8_array(before);
                sizer.add_string(string);
                sizer.add_struct(length);
                const auto table_length = sizer.byte_length();

                std::vector<std::uint8_t> given(table_length + 32, 0xee);
                auto writer = sizer.writer(given);
                writer.set_uint8_array(0, padding);
                writer.set_string(1, string);
                writer.set_struct(2, structure);
                ASSERT_EQ(writer.finish_into(), table_length);

                const std::span<const std::uint8_t> table(given.data(), table_length);
                const TableReader reader(table, TableLayout());
                EXPECT_EQ(reader.get_string(reader.root_offset(1)), string) << length << ", " << from << ", " << before;
                const auto read = reader.get_struct(reader.root_offset(2), length);
                EXPECT_TRUE(std::ranges::equal(read, structure)) << length << ", " << from << ", " << before;
                EXPECT_TRUE(std::ranges::all_of(given.begin() + static_cast<std::ptrdiff_t>(table_length), given.end(),
                                                [](std::uint8_t byte) { return byte == 0xee; }))
                    << length << ", " << from << ", " << before;

                TableBuilder builder(3, TableLayout());
                builder.set_uint8_array(padding);
                builder.set_string(string);
                builder.set_struct(structure);
                EXPECT_TRUE(std::ranges::equal(builder.to_bytes().span(), table))
                    << length << ", " << from << ", " << before;
            }
        }
    }
}

/// Fields that differ from those sized fail as they do into new bytes, and
/// leave the given bytes with what was written of the table
TEST(TableWriter, AWriterIntoGivenBytesFailsForFieldsShorterThanThoseSized) {
    TableSizer sizer(2, TableLayout());
    sizer.add_uint8();
    sizer.add_uint16();
    std::array<std::uint8_t, 11> bytes{};

    auto writer = sizer.writer(bytes);
    writer.set_uint8(0, 7);
    writer.set_uint8(1, 8);
    const auto error = build_error_of([&] { static_cast<void>(writer.finish_into()); });
    EXPECT_EQ(error.kind(), BuildError::Kind::not_as_sized);
    EXPECT_EQ(error.length(), 11U);
}

/// A writer moved from, by construction or assignment, writes nothing into
/// the bytes of the writer it was moved to, and fails
TEST(TableWriter, AWriterMovedFromWritesNothingIntoTheWriterMovedTo) {
    TableSizer sizer(2, TableLayout());
    sizer.add_uint8();
    sizer.add_uint8();
    const std::vector<std::uint8_t> expected{8, 0, 0, 0, 9, 0, 0, 0, 1, 2};

    auto from = sizer.writer();
    from.set_uint8(0, 1);
    auto constructed = std::move(from);
    constructed.set_uint8(1, 2);

    auto assigned_from = sizer.writer();
    assigned_from.set_uint8(0, 1);
    auto assigned = sizer.writer();
    assigned = std::move(assigned_from);
    assigned.set_uint8(1, 2);

    for (auto* moved : {&from, &assigned_from}) {
        // NOLINTNEXTLINE(bugprone-use-after-move): the state after it is the point
        moved->set_uint8(1, 3);
        EXPECT_EQ(build_error_of([&] { static_cast<void>(moved->finish()); }).kind(), BuildError::Kind::not_as_sized);
    }
    EXPECT_EQ(constructed.finish().to_vector(), expected);
    EXPECT_EQ(assigned.finish().to_vector(), expected);
}

/// A writer of given bytes moved from writes nothing more into them, and
/// fails, and the writer moved to finishes the table
TEST(TableWriter, AWriterIntoGivenBytesMovedFromWritesNothingIntoThem) {
    TableSizer sizer(2, TableLayout());
    sizer.add_uint8();
    sizer.add_uint8();
    std::array<std::uint8_t, 10> bytes{};

    auto from = sizer.writer(bytes);
    from.set_uint8(0, 1);
    auto to = std::move(from);
    // NOLINTNEXTLINE(bugprone-use-after-move): the state after it is the point
    from.set_uint8(1, 3);
    to.set_uint8(1, 2);

    EXPECT_EQ(build_error_of([&] { static_cast<void>(from.finish_into()); }).kind(), BuildError::Kind::not_as_sized);
    EXPECT_EQ(to.finish_into(), 10U);
    EXPECT_EQ(bytes, (std::array<std::uint8_t, 10>{8, 0, 0, 0, 9, 0, 0, 0, 1, 2}));
}

TEST(TableWriter, BytesMovedToThemselvesAreUnchanged) {
    TableSizer sizer(1, TableLayout());
    sizer.add_uint8();
    auto writer = sizer.writer();
    writer.set_uint8(0, 7);
    auto bytes = writer.finish();

    auto& same = bytes;
    bytes = std::move(same);
    EXPECT_EQ(bytes.to_vector(), (std::vector<std::uint8_t>{4, 0, 0, 0, 7}));
}

/// A struct whose conversion to bytes throws
struct Throwing {
    static constexpr std::size_t SIZE = 1;
    static constexpr Alignment ALIGNMENT = Alignment::one;

    static Throwing from_bytes(const std::uint8_t* /*bytes*/) noexcept {
        return {};
    }

    void to_bytes(std::uint8_t* /*bytes*/) const {
        throw std::runtime_error("Can't convert");
    }
};

/// A struct whose conversion to bytes doesn't throw, as tafla-gen's don't
struct Noexcept {
    static constexpr std::size_t SIZE = 1;
    static constexpr Alignment ALIGNMENT = Alignment::one;

    static Noexcept from_bytes(const std::uint8_t* /*bytes*/) noexcept {
        return {};
    }

    void to_bytes(std::uint8_t* bytes) const noexcept {
        *bytes = 1;
    }
};

/// A type that would be a struct but for its 0 bytes, whose arrays have no
/// length to count their structs by
struct Empty {
    static constexpr std::size_t SIZE = 0;
    static constexpr Alignment ALIGNMENT = Alignment::one;

    static Empty from_bytes(const std::uint8_t* /*bytes*/) noexcept {
        return {};
    }

    void to_bytes(std::uint8_t* /*bytes*/) const noexcept {}
};

static_assert(tafla::Struct<Throwing>);
static_assert(tafla::Struct<Noexcept>);
static_assert(!tafla::Struct<Empty>);

/// The writer passes on what a struct's conversion throws, rather than
/// terminating, and doesn't throw for a struct whose conversion doesn't
TEST(TableWriter, PassesOnTheExceptionsOfAStructsConversion) {
    TableSizer sizer(2, TableLayout());
    sizer.add_struct(1);
    sizer.add_struct_array(1, 1, Alignment::one);
    auto writer = sizer.writer();

    const std::array<Throwing, 1> throwing{};
    EXPECT_THROW(writer.set_struct(0, throwing[0]), std::runtime_error);
    EXPECT_THROW(writer.set_structs(1, std::span<const Throwing>(throwing)), std::runtime_error);

    const std::array<Noexcept, 1> structs{};
    static_assert(noexcept(writer.set_struct(0, structs[0])));
    static_assert(noexcept(writer.set_structs(1, std::span<const Noexcept>(structs))));
}

/// The first `yielded` of `items`, which a view yields, whose count it gives
/// as `count`, which may differ from theirs, as no view that keeps
/// `std::ranges::sized_range`'s promise does. The writer counts the items of
/// a `std::vector` by their iterators' distance, and those of a `std::list`
/// one by one.
template <class Items>
struct Miscounted {
    typename Items::const_iterator first;
    typename Items::const_iterator last;
    std::size_t count;

    Miscounted(const Items& items, std::size_t yielded, std::size_t given)
        : first(items.begin()), last(std::next(items.begin(), static_cast<std::ptrdiff_t>(yielded))), count(given) {}

    [[nodiscard]] auto begin() const {
        return first;
    }

    [[nodiscard]] auto end() const {
        return last;
    }

    [[nodiscard]] std::size_t size() const {
        return count;
    }
};

/// A vector of fixed tables of another count than the sizer added, or that
/// yields another count than it gives, fails rather than writing past the
/// table or leaving the ends of tables unwritten
TEST(TableWriter, FailsForAVectorOfFixedTablesOfAnotherCountThanSizedOrGiven) {
    const auto check = [](const auto& pairs) {
        const auto written = [&](std::size_t sized, std::size_t count, std::size_t yielded) {
            TableSizer sizer(1, TableLayout());
            sizer.add_fixed_vector(sized, FixedPair::SIZE);
            auto writer = sizer.writer();
            writer.set_fixed_vector<FixedPair>(0, Miscounted(pairs, yielded, count));
            return written_by([&] { return writer.finish(); });
        };
        const auto error_of = [&](std::size_t sized, std::size_t count, std::size_t yielded) {
            return written(sized, count, yielded).error.value();
        };

        // The offset, then the count, two ends and two tables of 11 bytes: 38
        // bytes. Without room for three, only the offset is written.
        EXPECT_TRUE(same_details(error_of(2, 3, 3), BuildError::not_as_sized(4, 38)));
        // The count and two ends, but one table
        EXPECT_TRUE(same_details(error_of(2, 2, 1), BuildError::not_as_sized(27, 38)));
        // Two of three tables that the view yields, though it gives two
        EXPECT_TRUE(same_details(error_of(2, 2, 3), BuildError::not_as_sized(38, 38)));
        // One of the two that it gives
        EXPECT_TRUE(same_details(error_of(1, 2, 1), BuildError::not_as_sized(4, 23)));

        EXPECT_EQ(written(2, 2, 2).bytes.value().size(), 38U);
    };

    const std::vector<FixedPair> pairs{{1, 2}, {3, 4}, {5, 6}};
    check(pairs);
    check(std::list<FixedPair>(pairs.begin(), pairs.end()));
}

// GCC for s390x unrolls the loop over the three structs below, and its
// -Wstringop-overflow reports the third at byte 12 of a table of 10 or 12
// bytes, before it folds the check of the room for the count, which leaves
// at most two to write. It's off for this test alone, where
// AddressSanitizer finds no such write. The test stores each struct's bytes
// itself, since GCC reports a write where its code lies, which a
// `detail::store()` here would leave outside these lines.
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wstringop-overflow"
#endif

/// An array of structs of another count than the sizer added, or that yields
/// another count than it gives, fails rather than writing past the table
TEST(TableWriter, FailsForStructsOfAnotherCountThanSizedOrGiven) {
    const auto check = [](const auto& items) {
        const auto written = [&](std::size_t sized, std::size_t count, std::size_t yielded) {
            TableSizer sizer(1, TableLayout());
            sizer.add_struct_array(sized, 2, Alignment::two);
            auto writer = sizer.writer();
            const auto store = [](std::uint16_t item, std::uint8_t* bytes) {
                bytes[0] = static_cast<std::uint8_t>(item);
                bytes[1] = static_cast<std::uint8_t>(item >> 8U);
            };
            writer.set_structs<2>(0, Miscounted(items, yielded, count), store, Alignment::two);
            return written_by([&] { return writer.finish(); });
        };
        const auto error_of = [&](std::size_t sized, std::size_t count, std::size_t yielded) {
            return written(sized, count, yielded).error.value();
        };

        // The offset, then the count and two structs of 2 bytes: 12 bytes.
        // Without room for three, only the offset and the count are written.
        EXPECT_TRUE(same_details(error_of(2, 3, 3), BuildError::not_as_sized(8, 12)));
        // The count, but one struct
        EXPECT_TRUE(same_details(error_of(2, 2, 1), BuildError::not_as_sized(10, 12)));
        // Two of three structs that the view yields, though it gives two
        EXPECT_TRUE(same_details(error_of(2, 2, 3), BuildError::not_as_sized(12, 12)));
        // One of the two that it gives
        EXPECT_TRUE(same_details(error_of(1, 2, 1), BuildError::not_as_sized(8, 10)));

        EXPECT_EQ(written(2, 2, 2).bytes, (std::vector<std::uint8_t>{4, 0, 0, 0, 2, 0, 0, 0, 1, 0, 2, 0}));
    };

    const std::vector<std::uint16_t> items{1, 2, 3};
    check(items);
    check(std::list<std::uint16_t>(items.begin(), items.end()));
}

#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic pop
#endif

/// The sizer counts a vector of fixed tables in any offset type, of any count
/// and size, and names it when it makes the table too long, as it does a
/// vector of tables added field by field
TEST(TableWriter, SizesAVectorOfFixedTablesOfAnyCountInEachOffsetType) {
    for (const auto offset_type : {OffsetType::uint8, OffsetType::uint16, OffsetType::uint32}) {
        const std::uint64_t width = offset_size(offset_type);
        for (const std::size_t count : {std::size_t{0}, std::size_t{1}, std::size_t{20}, std::size_t{21},
                                        std::size_t{5000}, std::size_t{6000}, SIZE_MAX / 2, SIZE_MAX}) {
            TableSizer sizer(2, TableLayout().with_offset_type(offset_type));
            sizer.add_uint8();
            sizer.add_fixed_vector(count, FixedPair::SIZE);

            // The offsets and the uint8, then the count, the ends and tables
            const auto exact = (std::uint64_t{count} + 1) * width + std::uint64_t{count} * FixedPair::SIZE;
            const bool past = count > UINT64_MAX / (width + FixedPair::SIZE);
            const std::uint64_t length = past ? UINT64_MAX : 2 * width + 1 + exact;
            if (!past && length <= max_value(offset_type)) {
                EXPECT_EQ(sizer.byte_length(), length);
                continue;
            }

            const auto error = build_error_of([&] { static_cast<void>(sizer.byte_length()); });
            EXPECT_TRUE(same_details(error, BuildError::too_long(1, length, offset_type)));
        }
    }
}

}  // namespace
}  // namespace tafla::test
