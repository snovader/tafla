// A vector's items can be aligned, as SPEC.md's "Alignment of nested tables"
// describes: `TableBuilder::set_vector(items, alignment)`, and `TableSizer`
// and `TableWriter` through `add_item_padding(alignment)`,
// `set_vector(index, count, alignment)` and
// `set_item_end(vector, item, alignment)`, write the same bytes, in which
// each item starts at a multiple of the alignment from the start of the
// table that holds the vector, the padding before an item lies within the
// end of the item before it, and the last item has none after it. The
// padding counts in the length of the table that holds the vector, and not
// in the items'.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <utility>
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

BuildError build_error_of(const Written& written) {
    if (!written.error) {
        throw std::logic_error("The table was written");
    }
    return *written.error;
}

/// What each writer returned for a table: `TableBuilder` from nested
/// builders, and recording in place the tables that it can, and `TableSizer`
/// with a checked and an unchecked writer
std::array<Written, 4> written_by_every_writer(const Table& table) {
    return {written_by([&] { return to_bytes(table); }), written_by([&] { return to_bytes_in_place(table); }),
            written_by([&] { return write(table); }), written_by([&] { return write_unchecked(table); })};
}

/// A table with a vector, and where the vector is among its fields
struct WithVector {
    Table table;
    std::size_t index;

    [[nodiscard]] const VectorField& vector() const {
        return std::get<VectorField>(table.fields[index].value);
    }
};

/// A table of any layout, with a few fields of any type, one of which is a
/// vector of up to 4 tables without a header, from their builders, of one
/// offset type, the table's or another, which hold arrays of any element
/// size among fields of every type, aligned vectors and tables of other
/// offset types among them. `alignment` is the vector's.
rc::Gen<WithVector> tables_with_a_vector(std::optional<Alignment> alignment) {
    return rc::gen::exec([alignment] {
        auto table = nested_in_place(*strategy::tables(strategy::layouts(strategy::offset_type())));
        table.fields.resize((std::min<std::size_t>)(table.fields.size(), 3));

        const auto layouts = rc::gen::just(Layout::headerless(*strategy::offset_type()));
        auto tables =
            *rc::gen::container<std::vector<Table>>(*rc::gen::inRange<std::size_t>(0, 5), strategy::tables(layouts));
        VectorField vector;
        vector.alignment = alignment;
        for (auto& item : tables) {
            item.fields.resize((std::min<std::size_t>)(item.fields.size(), 3));
            vector.items.push_back({Source::builder, nested_in_place(item)});
        }

        const auto index = *rc::gen::inRange<std::size_t>(0, table.fields.size() + 1);
        table.fields.insert(table.fields.begin() + static_cast<std::ptrdiff_t>(index), {std::move(vector)});
        return WithVector{std::move(table), index};
    });
}

/// The vector at root field `index` of `table`, read from `bytes`
Vector vector_of(std::span<const std::uint8_t> bytes, const Table& table, std::size_t index) {
    const auto layout = table.layout.unversioned();
    if (table.layout.versioned) {
        const TableReader reader(bytes, layout.with_version(0));
        return reader.get_vector(reader.root_offset(index));
    }

    const TableReader reader(bytes, layout);
    return reader.get_vector(reader.root_offset(index));
}

std::size_t padding_to(std::size_t position, std::size_t alignment) {
    return (alignment - position % alignment) % alignment;
}

/// A table with an aligned vector reads back its values, and every writer
/// writes it as the same bytes, or fails as the others do. In them, each
/// item starts at a multiple of the vector's alignment from the table's
/// start, an item that another follows ends after zeros that bring that one
/// there, and fewer of them than the alignment, and the last item ends with
/// its own last byte.
RC_GTEST_PROP(AlignedVectors, ItemsStartAtMultiplesOfTheAlignmentAndTheLastEndsWithoutPadding, ()) {
    const auto alignment = *strategy::alignment();
    const auto [table, index] = *tables_with_a_vector(alignment);

    const auto [built, recorded, written, unchecked] = written_by_every_writer(table);
    RC_CLASSIFY(built.bytes.has_value(), "written");
    RC_ASSERT(recorded.bytes == built.bytes);
    RC_ASSERT(written.bytes == built.bytes);
    RC_ASSERT(unchecked.bytes == built.bytes);

    if (!built.bytes) {
        for (const auto* failed : {&built, &recorded, &written, &unchecked}) {
            RC_ASSERT(failed->error.has_value());
            RC_ASSERT(failed->error->kind() == BuildError::Kind::too_long);
        }
        return;
    }

    const auto& bytes = *built.bytes;
    RC_ASSERT(read_table(bytes, table) == table);

    const auto& items = std::get<VectorField>(table.fields[index].value).items;
    const auto vector = vector_of(bytes, table, index);
    RC_ASSERT(vector.size() == items.size());

    const auto width = alignment_bytes(alignment);
    for (std::size_t item = 0; item < items.size(); ++item) {
        const auto item_bytes = vector.get(item);
        const auto start = static_cast<std::size_t>(item_bytes.data() - bytes.data());
        RC_ASSERT(start % width == 0);

        // The item's own bytes, as its builder writes them alone
        const auto own = to_bytes(items[item].table);
        RC_ASSERT(item_bytes.size() >= own.size());
        RC_ASSERT(std::ranges::equal(item_bytes.first(own.size()), own.span()));

        const auto padding = item_bytes.subspan(own.size());
        const auto expected = item + 1 < items.size() ? padding_to(start + own.size(), width) : 0;
        RC_ASSERT(padding.size() == expected);
        RC_ASSERT(std::ranges::all_of(padding, [](std::uint8_t byte) { return byte == 0; }));
    }

    // Nested from its builder with its default alignment, the table starts
    // at a multiple of the vector's alignment, so that its items stay
    // aligned from the start of the bytes
    Table parent{Layout::headerless(OffsetType::uint32), std::nullopt, {{std::uint8_t{1}}}};
    parent.fields.push_back({TableField{{Source::builder, table}, std::nullopt}});
    const auto nesting = to_bytes(parent);
    const TableReader reader(nesting, TableLayout());
    RC_ASSERT(reader.root_offset(1) % width == 0);
}

/// A vector aligned to 1 is written as the same vector without an alignment
/// is, by every writer
RC_GTEST_PROP(AlignedVectors, AnAlignmentOfOneWritesWhatNoAlignmentWrites, ()) {
    const auto [table, index] = *tables_with_a_vector(std::nullopt);
    auto aligned = table;
    std::get<VectorField>(aligned.fields[index].value).alignment = Alignment::one;

    const auto unaligned = written_by([&] { return to_bytes(table); });
    RC_CLASSIFY(unaligned.bytes.has_value(), "written");
    for (const auto& written : written_by_every_writer(aligned)) {
        RC_ASSERT(written.bytes == unaligned.bytes);
        RC_ASSERT(written.error.has_value() == unaligned.error.has_value());
    }
}

/// A table of one field, an array of bytes, as long as `length` bytes in all:
/// its offset, the array's count, and the bytes
Table table_of_length(OffsetType offset_type, std::size_t length) {
    const auto width = offset_size(offset_type);
    return {Layout::headerless(offset_type), std::nullopt, {{std::vector<std::uint8_t>(length - 2 * width, 7)}}};
}

/// Writes `table` with every writer, each of which must write `bytes` bytes
/// that read back the table
void expect_written(const Table& table, std::size_t bytes) {
    const auto built = to_bytes(table);
    EXPECT_EQ(built.size(), bytes);
    EXPECT_EQ(to_bytes_in_place(table), built);
    EXPECT_EQ(write(table), built);
    EXPECT_EQ(write_unchecked(table), built);
    EXPECT_EQ(read_table(built, table), table);
}

/// Writes `table` with every writer, each of which must fail for a table of
/// `offset_type` offsets too long for them
void expect_too_long(const Table& table, OffsetType offset_type) {
    for (const auto& written : written_by_every_writer(table)) {
        const auto error = build_error_of(written);
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.offset_type(), offset_type);
    }
}

/// A table of `uint8` or `uint16` offsets holds a byte and two items back to
/// back in exactly the bytes that its offset type addresses, and fails for
/// the same items aligned to 2, 4 or 8, which the padding before the
/// vector's count and between the items makes longer. With the second item
/// shorter by that padding, the aligned vector fits exactly.
TEST(AlignedVectors, PaddingAloneMakesATableTooLongForItsOffsetType) {
    for (const auto offset_type : {OffsetType::uint8, OffsetType::uint16}) {
        for (const auto alignment : {Alignment::two, Alignment::four, Alignment::eight}) {
            SCOPED_TRACE(static_cast<int>(offset_type));
            SCOPED_TRACE(alignment_bytes(alignment));
            const std::size_t max = max_value(offset_type);
            const auto width = offset_size(offset_type);
            const auto bytes = alignment_bytes(alignment);

            const auto table_of = [&](std::size_t first, std::size_t second, std::optional<Alignment> aligned) {
                VectorField vector;
                vector.alignment = aligned;
                vector.items.push_back({Source::builder, table_of_length(offset_type, first)});
                vector.items.push_back({Source::builder, table_of_length(offset_type, second)});
                return Table{Layout::headerless(offset_type), std::nullopt, {{std::uint8_t{1}}, {std::move(vector)}}};
            };

            // Two offsets and the byte, and then the count and two ends
            const auto before = 2 * width + 1;
            const auto items = before + 3 * width;
            const auto first = bytes + 3;
            const auto second = max - items - first;
            expect_written(table_of(first, second, std::nullopt), max);

            const auto leading = padding_to(items, bytes);
            const auto between = padding_to(first, bytes);
            ASSERT_GT(between, 0U);
            const auto aligned = table_of(first, second, alignment);
            expect_too_long(aligned, offset_type);
            for (const auto& written :
                 {written_by([&] { return to_bytes(aligned); }), written_by([&] { return write(aligned); })}) {
                const auto error = build_error_of(written);
                EXPECT_EQ(error.index(), 1U);
                EXPECT_EQ(error.length(), max + leading + between);
            }

            expect_written(table_of(first, second - leading - between, alignment), max);
        }
    }
}

/// An item holds exactly the 255 or 65,535 bytes that its own offset type
/// addresses before another item of an aligned vector, whose padding lies
/// within the item's end but counts in the length of the table that holds
/// the vector alone, and fails with one more
TEST(AlignedVectors, AnItemAtTheLimitOfItsOwnOffsetTypeIsNotChargedForThePaddingAfterIt) {
    const std::pair<OffsetType, OffsetType> types[] = {{OffsetType::uint8, OffsetType::uint16},
                                                       {OffsetType::uint8, OffsetType::uint32},
                                                       {OffsetType::uint16, OffsetType::uint32}};
    for (const auto& [narrow, wide] : types) {
        SCOPED_TRACE(static_cast<int>(narrow));
        SCOPED_TRACE(static_cast<int>(wide));
        const std::size_t max = max_value(narrow);
        const auto width = offset_size(wide);

        const auto holder_of = [&](std::size_t length) {
            VectorField vector;
            vector.alignment = Alignment::eight;
            vector.items.push_back({Source::builder, table_of_length(narrow, length)});
            vector.items.push_back({Source::builder, table_of_length(narrow, 2 * offset_size(narrow))});
            return Table{Layout::headerless(wide), std::nullopt, {{std::move(vector)}}};
        };

        // An offset, a count and two ends, padded to 8, and then the first
        // item, which is odd, the padding, and the second
        const auto items = 4 * width + padding_to(4 * width, 8);
        const auto padding = padding_to(max, 8);
        ASSERT_GT(padding, 0U);
        const auto holder = holder_of(max);
        expect_written(holder, items + max + padding + 2 * offset_size(narrow));

        const auto bytes = to_bytes(holder);
        EXPECT_EQ(vector_of(bytes, holder, 0).get(0).size(), max + padding);

        expect_too_long(holder_of(max + 1), narrow);
    }
}

/// The bytes of the conformance suite's `aligned-narrow-arrays`: a table of
/// `uint8` offsets with a byte, a vector aligned to 2 of two tables of a
/// `uint16` array and a byte, and a vector aligned to 4 of two tables of a
/// `float32` array and a byte
constexpr std::array<std::uint8_t, 53> kNarrowArrays{
    // The offsets of the three fields, the byte, and a byte of padding
    0x03, 0x05, 0x19, 0x07, 0x00,
    // The first vector's count and ends, and its items at 8 and 18, with a
    // byte of padding within the first's end
    0x02, 0x0d, 0x12,                                      //
    0x03, 0x08, 0x00, 0x02, 0x01, 0x00, 0xff, 0xff, 0x02,  //
    0x00,                                                  //
    0x03, 0x04, 0x00, 0x00, 0x03,
    // Two bytes of padding, the second vector's count and ends, and its
    // items at 28 and 40, with three bytes of padding within the first's end
    0x00, 0x00,                                            //
    0x02, 0x0f, 0x1c,                                      //
    0x03, 0x08, 0x00, 0x01, 0x00, 0x00, 0xc0, 0x3f, 0x04,  //
    0x00, 0x00, 0x00,                                      //
    0x03, 0x0c, 0x00, 0x02, 0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x80, 0x3e, 0x05};

constexpr TableLayout kUint8Offsets = TableLayout().with_offset_type(OffsetType::uint8);

TEST(AlignedVectors, TableBuilderAlignsItemsTo2AndTo4) {
    const std::array<std::uint16_t, 2> shorts{1, 65535};
    const std::array<float, 1> one_float{1.5F};
    const std::array<float, 2> two_floats{-2.0F, 0.25F};

    const auto shorts_item = [](std::span<const std::uint16_t> values, std::uint8_t byte) {
        TableBuilder item(2, kUint8Offsets);
        item.set_uint16_array(values);
        item.set_uint8(byte);
        return item;
    };
    const auto floats_item = [](std::span<const float> values, std::uint8_t byte) {
        TableBuilder item(2, kUint8Offsets);
        item.set_float32_array(values);
        item.set_uint8(byte);
        return item;
    };

    std::vector<NestedTable> short_items;
    short_items.emplace_back(shorts_item(shorts, 2));
    short_items.emplace_back(shorts_item({}, 3));
    std::vector<NestedTable> float_items;
    float_items.emplace_back(floats_item(one_float, 4));
    float_items.emplace_back(floats_item(two_floats, 5));

    TableBuilder builder(3, kUint8Offsets);
    builder.set_uint8(7);
    builder.set_vector(std::move(short_items), Alignment::two);
    builder.set_vector(std::move(float_items), Alignment::four);

    const auto bytes = builder.to_bytes();
    EXPECT_TRUE(std::ranges::equal(bytes.span(), kNarrowArrays));
}

TEST(AlignedVectors, TableSizerAndTableWriterAlignItemsTo2AndTo4) {
    const std::array<std::uint16_t, 2> shorts{1, 65535};
    const std::array<float, 1> one_float{1.5F};
    const std::array<float, 2> two_floats{-2.0F, 0.25F};
    const std::array<std::span<const std::uint16_t>, 2> short_items{shorts, std::span<const std::uint16_t>()};
    const std::array<std::span<const float>, 2> float_items{one_float, two_floats};

    // The padding of each item follows `add_vector()`, the first included
    TableSizer sizer(3, kUint8Offsets);
    sizer.add_uint8();
    sizer.add_vector(short_items.size());
    for (const auto values : short_items) {
        sizer.add_item_padding(Alignment::two);
        const auto parent = sizer.start_table(2);
        sizer.add_uint16_array(values.size());
        sizer.add_uint8();
        sizer.end_table(parent);
    }
    sizer.add_vector(float_items.size());
    for (const auto values : float_items) {
        sizer.add_item_padding(Alignment::four);
        const auto parent = sizer.start_table(2);
        sizer.add_float32_array(values.size());
        sizer.add_uint8();
        sizer.end_table(parent);
    }
    EXPECT_EQ(sizer.byte_length(), kNarrowArrays.size());

    for (const bool checked : {true, false}) {
        const auto write = [&](auto writer) {
            writer.set_uint8(0, 7);
            const auto first = writer.set_vector(1, short_items.size(), Alignment::two);
            for (std::size_t item = 0; item < short_items.size(); ++item) {
                const auto parent = writer.start_table(2);
                writer.set_uint16_array(0, short_items[item]);
                writer.set_uint8(1, static_cast<std::uint8_t>(2 + item));
                writer.end_table(parent);
                writer.set_item_end(first, item, Alignment::two);
            }
            const auto second = writer.set_vector(2, float_items.size(), Alignment::four);
            for (std::size_t item = 0; item < float_items.size(); ++item) {
                const auto parent = writer.start_table(2);
                writer.set_float32_array(0, float_items[item]);
                writer.set_uint8(1, static_cast<std::uint8_t>(4 + item));
                writer.end_table(parent);
                writer.set_item_end(second, item, Alignment::four);
            }
            return writer.finish();
        };

        const auto bytes = checked ? write(sizer.writer()) : write(sizer.unchecked_writer());
        EXPECT_TRUE(std::ranges::equal(bytes.span(), kNarrowArrays)) << checked;
    }
}

/// A vector of no items is its count alone, without padding, between its
/// neighbors, though its table takes the vector's alignment
TEST(AlignedVectors, AnEmptyAlignedVectorIsNotPadded) {
    VectorField vector;
    vector.alignment = Alignment::eight;
    const Table table{Layout::headerless(OffsetType::uint8),
                      std::nullopt,
                      {{std::uint8_t{7}}, {std::move(vector)}, {std::uint8_t{9}}}};

    const std::vector<std::uint8_t> expected{3, 4, 5, 7, 0, 9};
    for (const auto& written : written_by_every_writer(table)) {
        EXPECT_EQ(written.bytes, expected);
    }

    // After two offsets and a byte, the table of the empty vector is padded
    // to 8
    TableBuilder empty(1, kUint8Offsets);
    empty.set_vector({}, Alignment::eight);
    TableBuilder parent(2, kUint8Offsets);
    parent.set_uint8(1);
    parent.set_table(empty);

    const auto bytes = parent.to_bytes();
    EXPECT_EQ(TableReader(bytes, kUint8Offsets).root_offset(1), 8U);
}

/// The sizer names the root field that makes a table too long, and the
/// table's length after it, as `TableBuilder` does, after a vector of
/// aligned items in the root, whose items aren't fields of the root, and for
/// that vector itself
TEST(AlignedVectors, TheSizerNamesTheRootFieldThatMakesATableTooLongAfterAnAlignedVectorInTheRoot) {
    const std::array<double, 1> values{1.5};
    const std::string text(200, 'a');

    for (const std::size_t count : {std::size_t{3}, std::size_t{40}}) {
        SCOPED_TRACE(count);

        TableSizer sizer(4, kUint8Offsets);
        sizer.add_uint8();
        sizer.add_vector(count);
        for (std::size_t item = 0; item < count; ++item) {
            sizer.add_item_padding(Alignment::eight);
            const auto parent = sizer.start_table(1);
            sizer.add_float64_array(values.size());
            sizer.end_table(parent);
        }
        sizer.add_uint8();
        sizer.add_string(text);

        std::vector<NestedTable> items;
        for (std::size_t item = 0; item < count; ++item) {
            TableBuilder table(1, kUint8Offsets);
            table.set_float64_array(values);
            items.emplace_back(std::move(table));
        }
        TableBuilder builder(4, kUint8Offsets);
        builder.set_uint8(1);

        // Three items fit, and the string after the byte that follows them
        // doesn't. Forty items don't fit.
        std::optional<BuildError> expected;
        try {
            builder.set_vector(std::move(items), Alignment::eight);
            builder.set_uint8(2);
            builder.set_string(text);
        } catch (const BuildError& error) {
            expected = error;
        }
        ASSERT_TRUE(expected.has_value());
        EXPECT_EQ(expected->index(), count == 3 ? 3U : 1U);

        try {
            static_cast<void>(sizer.byte_length());
            ADD_FAILURE() << "A table too long for uint8 offsets was sized";
        } catch (const BuildError& error) {
            EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
            EXPECT_EQ(error.offset_type(), OffsetType::uint8);
            EXPECT_EQ(error.index(), expected->index());
            EXPECT_EQ(error.length(), expected->length());
        }
        EXPECT_THROW(static_cast<void>(sizer.writer()), BuildError);
        EXPECT_THROW(static_cast<void>(sizer.unchecked_writer()), BuildError);
    }
}

/// A checked writer fails, rather than writing past its vector's ends, for
/// the end of an item past the count of an aligned vector
TEST(AlignedVectors, ACheckedWriterFailsForAnItemPastTheCountOfAnAlignedVector) {
    TableSizer sizer(1, TableLayout());
    sizer.add_vector(1);
    sizer.add_item_padding(Alignment::eight);
    const auto sizer_parent = sizer.start_table(0);
    sizer.end_table(sizer_parent);

    auto writer = sizer.writer();
    const auto vector = writer.set_vector(0, 1, Alignment::eight);
    const auto parent = writer.start_table(0);
    writer.end_table(parent);
    writer.set_item_end(vector, 1, Alignment::eight);

    EXPECT_THROW(static_cast<void>(writer.finish()), BuildError);
}

/// After writing an inner vector, the outer vector resumes with its own
/// alignment and item count. Both mix builders and bytes. Each leaf
/// ends in an empty vector, which has no items to descend into.
TEST(AlignedVectors, NestedVectorsKeepTheirOwnAlignmentAndCount) {
    const auto narrow = Layout::headerless(OffsetType::uint8);
    const Table leaf{narrow, std::nullopt, {{std::vector<std::uint16_t>{7}}, {VectorField{}}}};
    const VectorField inner{{{Source::builder, leaf}, {Source::bytes, leaf}, {Source::builder, leaf}}, Alignment::two};

    const Table item{narrow, std::nullopt, {{std::vector<double>{3.5}}, {inner}}};
    const VectorField outer{{{Source::builder, item}, {Source::bytes, item}}, Alignment::eight};
    const Table table{Layout::headerless(OffsetType::uint16), std::nullopt, {{outer}}};

    // Each outer item holds 16 bytes through its array, 4 for the count
    // and ends, and three 7-byte leaves with a byte between them. Only
    // the first of the two 43-byte items is padded to 48.
    expect_written(table, 8 + 48 + 43);
}

/// Each level holds a vector aligned to 8 of two items of another offset
/// type, and a scalar after it, deeper than the levels that `TableBuilder`'s
/// walk holds without allocating: both items of every level start at a
/// multiple of 8 from their table's start, and from the start of the bytes
TEST(AlignedVectors, TableBuilderAlignsTheItemsOfVectorsNestedAtAnyDepth) {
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
        parent.set_vector(std::move(items), Alignment::eight);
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
        for (const std::size_t item : {std::size_t{0}, std::size_t{1}}) {
            EXPECT_EQ((items.get(item).data() - current.data()) % 8, 0) << level;
            EXPECT_EQ((items.get(item).data() - bytes.data()) % 8, 0) << level;
        }

        const TableReader last(items.get(1), layout(level - 1));
        EXPECT_EQ(last.get_uint8(last.root_offset(0)), 9);
        current = items.get(0);
    }
    const TableReader first(current, layout(0));
    EXPECT_EQ(first.get_uint8(first.root_offset(0)), 7);
}

}  // namespace
}  // namespace tafla::test
