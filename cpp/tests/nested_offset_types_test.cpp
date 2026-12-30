// A nested table can have an offset type of its own, as SPEC.md's "Reading
// nested tables" describes: `TableBuilder`, and `TableSizer` and
// `TableWriter` through `start_table(fields, offset_type)`, write the same
// bytes for tables of other offset types nested in one another, which read
// back their values; a vector's item of another offset type than its table's
// reads within its own bytes, whatever follows them; and each table holds up
// to what its own offset type addresses.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <variant>
#include <vector>

#include "common/build.hpp"
#include "common/read.hpp"
#include "common/strategy.hpp"
#include "common/values.hpp"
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

/// Tables without a header of `offset_type` offsets, of at most `fields` of
/// the fields that the strategy generates, which nest tables of any offset
/// type themselves, so that a table that nests them is likely to fit
rc::Gen<Table> headerless_tables(OffsetType offset_type, std::size_t fields) {
    return rc::gen::map(strategy::tables(rc::gen::just(Layout::headerless(offset_type))), [fields](Table table) {
        table.fields.resize((std::min)(table.fields.size(), fields));
        return table;
    });
}

rc::Gen<Nested> nested_tables(OffsetType offset_type, std::size_t fields) {
    return rc::gen::construct<Nested>(rc::gen::element(Source::builder, Source::bytes),
                                      headerless_tables(offset_type, fields));
}

/// A field that nests `tables`: the first alone in a table field, or all of
/// them as the items of a vector, aligned to `alignment` if it's given
Field nesting(std::vector<Nested> tables, bool in_vector, std::optional<Alignment> alignment = std::nullopt) {
    if (in_vector) {
        return {VectorField{std::move(tables), alignment}};
    }
    return {TableField{std::move(tables.front()), std::nullopt}};
}

/// No alignment, or any of them, for a vector's items
rc::Gen<std::optional<Alignment>> item_alignment() {
    return rc::gen::weightedOneOf<std::optional<Alignment>>({
        {1, rc::gen::just(std::optional<Alignment>())},
        {1, rc::gen::map(strategy::alignment(), [](Alignment value) { return std::optional<Alignment>(value); })},
    });
}

/// An offset type other than `offset_type`, narrower or wider
rc::Gen<OffsetType> another_than(OffsetType offset_type) {
    return rc::gen::suchThat(strategy::offset_type(), [offset_type](OffsetType other) { return other != offset_type; });
}

/// Adds `field` to the table at `index` of its fields, or after them
void insert_field(Table& table, std::size_t index, Field field) {
    const auto at = (std::min)(index, table.fields.size());
    table.fields.insert(table.fields.begin() + static_cast<std::ptrdiff_t>(at), std::move(field));
}

/// A table of any layout that nests tables of another offset type, as a
/// field or as a vector's items, aligned or not, each of which nests tables
/// of yet another, narrower and wider than their parents, among fields of
/// every other type
rc::Gen<Table> tables_of_mixed_offset_types() {
    return rc::gen::exec([] {
        const auto outer = *strategy::offset_type();
        const auto middle = *another_than(outer);
        const auto inner = *another_than(middle);

        auto middles =
            *rc::gen::container<std::vector<Nested>>(*rc::gen::inRange<std::size_t>(1, 4), nested_tables(middle, 2));
        for (auto& nested : middles) {
            auto inners =
                *rc::gen::container<std::vector<Nested>>(*rc::gen::inRange<std::size_t>(1, 3), nested_tables(inner, 2));
            insert_field(nested.table, *rc::gen::inRange<std::size_t>(0, 3),
                         nesting(std::move(inners), *rc::gen::arbitrary<bool>(), *item_alignment()));
        }

        auto table = *strategy::tables(strategy::layouts(rc::gen::just(outer)));
        table.fields.resize((std::min<std::size_t>)(table.fields.size(), 3));
        insert_field(table, *rc::gen::inRange<std::size_t>(0, 4),
                     nesting(std::move(middles), *rc::gen::arbitrary<bool>(), *item_alignment()));
        return table;
    });
}

/// A table that nests tables of other offset types, from their builders and
/// from their bytes, reads back its values, and every writer writes it with
/// its tables nested in place as the same bytes, or fails as the others do:
/// `TableBuilder` from nested builders, and recording tables in place, and
/// `TableSizer` with a checked and an unchecked writer, which start each
/// table with its own offset type
RC_GTEST_PROP(NestedOffsetTypes, TablesOfMixedOffsetTypesReadBackAndEveryWriterWritesTheSameBytes, ()) {
    const auto table = *tables_of_mixed_offset_types();

    // A table nested from its bytes is padded as its bytes may need, so it's
    // read back, and not compared with the writers' bytes
    if (const auto built = written_by([&] { return to_bytes(table); }); built.bytes) {
        RC_ASSERT(read_table(*built.bytes, table) == table);
    }

    const auto in_place = nested_in_place(table);
    const auto built = written_by([&] { return to_bytes(in_place); });
    RC_CLASSIFY(built.bytes.has_value(), "written");

    const auto recorded = written_by([&] { return to_bytes_in_place(in_place); });
    const auto written = written_by([&] { return write(in_place); });
    const auto unchecked = written_by([&] { return write_unchecked(in_place); });

    RC_ASSERT(recorded.bytes == built.bytes);
    RC_ASSERT(written.bytes == built.bytes);
    RC_ASSERT(unchecked.bytes == built.bytes);

    if (!built.bytes) {
        // A table too long for its own offset type, or one that it's nested
        // in for its
        for (const auto* failed : {&built, &recorded, &written, &unchecked}) {
            RC_ASSERT(failed->error.has_value());
            RC_ASSERT(failed->error->kind() == BuildError::Kind::too_long);
        }
        return;
    }

    RC_ASSERT(read_table(*built.bytes, in_place) == in_place);

    std::vector<std::uint8_t> given(built.bytes->size());
    RC_ASSERT(write_into(in_place, given) == given.size());
    RC_ASSERT(given == *built.bytes);
}

/// What reading a field returned: its value, or the message of its error,
/// which holds the error's numbers
using Outcome = std::variant<Field, std::string>;

bool same(const std::vector<Outcome>& left, const std::vector<Outcome>& right) {
    return std::ranges::equal(left, right, [](const Outcome& a, const Outcome& b) {
        if (a.index() != b.index()) {
            return false;
        }
        if (const auto* field = std::get_if<Field>(&a)) {
            return *field == std::get<Field>(b);
        }
        return std::get<std::string>(a) == std::get<std::string>(b);
    });
}

/// Reads each field of `table` from `bytes`, its own bytes
std::vector<Outcome> read_fields(std::span<const std::uint8_t> bytes, const Table& table) {
    std::vector<Outcome> outcomes;
    for (std::size_t index = 0; index < table.fields.size(); ++index) {
        try {
            outcomes.emplace_back(read_root_field(bytes, table.layout, index, table.fields[index]));
        } catch (const DecodeError& error) {
            outcomes.emplace_back(std::string(error.what()));
        } catch (const ReadMismatch& mismatch) {
            outcomes.emplace_back(std::string(mismatch.what()));
        }
    }
    return outcomes;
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

/// Reads the fields of item `item` of the vector at root field `index`,
/// which has another offset type than `table`, found from its ends alone and
/// by iterating
std::pair<std::vector<Outcome>, std::vector<Outcome>> read_item(std::span<const std::uint8_t> bytes, const Table& table,
                                                                std::size_t index, std::size_t item) {
    const auto& description = std::get<VectorField>(table.fields[index].value).items[item].table;
    const auto vector = vector_of(bytes, table, index);
    const auto items = vector.items();

    return {read_fields(vector.get(item), description),
            read_fields(*std::next(items.begin(), static_cast<std::ptrdiff_t>(item)), description)};
}

/// An item of another offset type than its vector's table is read within its
/// own bytes: with any of them overwritten, every field of it, and of the
/// tables nested in it, reads as the same value or fails with the same
/// decode error whatever bytes follow the item, or none
RC_GTEST_PROP(NestedOffsetTypes, AnItemOfAnotherOffsetTypeReadsTheSameWhateverFollowsIt, ()) {
    const auto outer = *strategy::offset_type();
    auto table = *strategy::tables(strategy::layouts(rc::gen::just(outer)));
    table.fields.resize((std::min<std::size_t>)(table.fields.size(), 2));

    // Items from builders and from bytes, of the fields of every type that
    // the strategy generates, tables of any offset type among them
    auto items = *rc::gen::container<std::vector<Nested>>(*rc::gen::inRange<std::size_t>(1, 4),
                                                          nested_tables(*another_than(outer), 4));
    const auto item = *rc::gen::inRange<std::size_t>(0, items.size());
    const auto index = *rc::gen::inRange<std::size_t>(0, table.fields.size() + 1);
    insert_field(table, index, {VectorField{std::move(items), *item_alignment()}});

    const auto built = written_by([&] { return to_bytes(table); });
    RC_PRE(built.bytes.has_value());
    const auto& bytes = *built.bytes;

    // Where the item lies
    const auto item_bytes = vector_of(bytes, table, index).get(item);
    RC_PRE(!item_bytes.empty());
    const auto start = static_cast<std::size_t>(item_bytes.data() - bytes.data());
    const auto end = start + item_bytes.size();

    // Overwritten within the item, mostly with small bytes, which as offsets,
    // counts and ends often lead just past it
    auto corrupted = bytes;
    const auto overwrites = *values::arrays(rc::gen::pair(rc::gen::inRange(start, end), values::small_byte()), 4);
    for (const auto& [position, byte] : overwrites) {
        corrupted[position] = byte;
    }

    // And then with other bytes after it, of the same length or any other
    auto followed = std::vector<std::uint8_t>(corrupted.begin(), corrupted.begin() + static_cast<std::ptrdiff_t>(end));
    const auto after = *rc::gen::oneOf(
        rc::gen::container<std::vector<std::uint8_t>>(bytes.size() - end, rc::gen::arbitrary<std::uint8_t>()),
        rc::gen::arbitrary<std::vector<std::uint8_t>>());
    followed.insert(followed.end(), after.begin(), after.end());
    const auto alone = std::span(corrupted).first(end);

    const auto [by_ends, iterated] = read_item(corrupted, table, index, item);
    RC_ASSERT(same(by_ends, iterated));

    for (const auto other : {std::span<const std::uint8_t>(followed), std::span<const std::uint8_t>(alone)}) {
        const auto [other_by_ends, other_iterated] = read_item(other, table, index, item);
        RC_ASSERT(same(other_by_ends, by_ends));
        RC_ASSERT(same(other_iterated, by_ends));
    }
}

/// A table of one field, an array of bytes, as long as `length` bytes in all:
/// its offset, the array's count, and the bytes
Table table_of_length(OffsetType offset_type, std::size_t length) {
    const auto width = offset_size(offset_type);
    return {Layout::headerless(offset_type), std::nullopt, {{std::vector<std::uint8_t>(length - 2 * width, 7)}}};
}

BuildError build_error_of(const Written& written) {
    if (!written.error) {
        throw std::logic_error("The table was written");
    }
    return *written.error;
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
    for (const auto& written :
         {written_by([&] { return to_bytes(table); }), written_by([&] { return to_bytes_in_place(table); }),
          written_by([&] { return write(table); }), written_by([&] { return write_unchecked(table); })}) {
        const auto error = build_error_of(written);
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.offset_type(), offset_type);
    }
}

/// A nested table holds exactly the 255 or 65,535 bytes that its own offset
/// type addresses, as a field and as a vector's items, in a table of
/// `uint32` offsets, and fails with one more
TEST(NestedOffsetTypes, ANestedTableIsWrittenUpToTheLimitOfItsOwnOffsetTypeAndFailsPastIt) {
    for (const auto offset_type : {OffsetType::uint8, OffsetType::uint16}) {
        SCOPED_TRACE(static_cast<int>(offset_type));
        const std::size_t max = max_value(offset_type);
        const auto parent_of = [&](std::size_t length, bool in_vector) {
            const Nested nested{Source::builder, table_of_length(offset_type, length)};
            Table parent{Layout::headerless(OffsetType::uint32), std::nullopt, {{std::uint8_t{1}}}};
            parent.fields.push_back(nesting({nested, nested}, in_vector));
            parent.fields.push_back({std::uint8_t{2}});
            return parent;
        };

        // Three offsets and two bytes, and the table, or a count, two ends
        // and two tables
        expect_written(parent_of(max, false), 3 * 4 + 2 + max);
        expect_written(parent_of(max, true), 3 * 4 + 2 + 3 * 4 + 2 * max);
        expect_too_long(parent_of(max + 1, false), offset_type);
        expect_too_long(parent_of(max + 1, true), offset_type);
    }
}

/// The sizer names the last field of the nested table that is too long for
/// its own offset type, and the table's own length
TEST(NestedOffsetTypes, TheSizerReportsANestedTableTooLongForItsOwnOffsetTypeWithItsLength) {
    TableSizer sizer(2, TableLayout());
    sizer.add_uint8();
    sizer.add_table(Alignment::one);
    const auto parent = sizer.start_table(2, OffsetType::uint8);
    sizer.add_uint8();
    sizer.add_uint8_array(252);
    sizer.end_table(parent);

    try {
        static_cast<void>(sizer.byte_length());
        ADD_FAILURE() << "A table of 256 bytes was sized with uint8 offsets";
    } catch (const BuildError& error) {
        EXPECT_EQ(error.kind(), BuildError::Kind::too_long);
        EXPECT_EQ(error.offset_type(), OffsetType::uint8);
        EXPECT_EQ(error.index(), 1U);
        EXPECT_EQ(error.length(), 256U);
    }
    EXPECT_THROW(static_cast<void>(sizer.writer()), BuildError);
    EXPECT_THROW(static_cast<void>(sizer.unchecked_writer()), BuildError);
}

/// A nested table that fits its own, wider offset type is written up to the
/// end of the table that holds it, whose narrower offset type addresses 255
/// or 65,535 bytes, and fails with one more: as the root, and nested in turn
TEST(NestedOffsetTypes, ATableOfWiderOffsetsFailsWhereTheTableThatHoldsItIsTooLong) {
    const std::pair<OffsetType, OffsetType> types[] = {{OffsetType::uint8, OffsetType::uint16},
                                                       {OffsetType::uint8, OffsetType::uint32},
                                                       {OffsetType::uint16, OffsetType::uint32}};
    for (const auto& [narrow, wide] : types) {
        SCOPED_TRACE(static_cast<int>(narrow));
        const std::size_t max = max_value(narrow);
        const auto width = offset_size(narrow);

        for (const bool in_vector : {false, true}) {
            SCOPED_TRACE(in_vector);
            // The holder's offset, and a count and an end around a vector's
            // item
            const auto before = in_vector ? 3 * width : width;
            const auto holder_of = [&](std::size_t length) {
                const Nested nested{Source::builder, table_of_length(wide, length - before)};
                return Table{Layout::headerless(narrow), std::nullopt, {nesting({nested}, in_vector)}};
            };

            // As the root
            expect_written(holder_of(max), max);
            expect_too_long(holder_of(max + 1), narrow);

            // And between two bytes of a root of `uint32` offsets
            const auto root_of = [&](std::size_t length) {
                Table root{Layout::headerless(OffsetType::uint32), std::nullopt, {{std::uint8_t{1}}}};
                root.fields.push_back({TableField{{Source::builder, holder_of(length)}, std::nullopt}});
                root.fields.push_back({std::uint8_t{2}});
                return root;
            };
            expect_written(root_of(max), 3 * 4 + 2 + max);
            expect_too_long(root_of(max + 1), narrow);
        }
    }
}

/// A reader of a table of one string, of `uint8` offsets, as tafla-gen
/// generates them
class Note {
public:
    Note() = default;

    Note(std::span<const std::uint8_t> bytes, std::size_t position) : bytes_(bytes.subspan(position)) {}

    [[nodiscard]] std::string_view text() const {
        const TableReader reader(bytes_, TableLayout().with_offset_type(OffsetType::uint8));
        return reader.get_string(reader.root_offset(0));
    }

private:
    std::span<const std::uint8_t> bytes_;
};

/// The bytes of a table of `offset_type` offsets that holds a vector of two
/// notes, the first of whose ends cuts its text short by a byte
std::vector<std::uint8_t> notes_cut_short(OffsetType offset_type) {
    const auto note = [](std::string_view text) {
        TableBuilder builder(1, TableLayout().with_offset_type(OffsetType::uint8));
        builder.set_string(text);
        return builder;
    };
    std::vector<NestedTable> notes;
    notes.emplace_back(note("first"));
    notes.emplace_back(note("second"));

    TableBuilder builder(1, TableLayout().with_offset_type(offset_type));
    builder.set_vector(std::move(notes));
    auto bytes = builder.to_bytes().to_vector();

    // The first end follows the table's one offset and the vector's count
    bytes[2 * offset_size(offset_type)] -= 1;
    return bytes;
}

template <class Notes>
Notes notes_of(std::span<const std::uint8_t> bytes, OffsetType offset_type) {
    const TableReader reader(bytes, TableLayout().with_offset_type(offset_type));
    return Notes(reader.get_vector(reader.root_offset(0)));
}

/// `TableVector` compares its items' offset size with that of the table that
/// holds the vector: items of another are read up to their ends, and items of
/// the same in place, past them, as those that `kItemsInPlace` names are
/// without comparing
TEST(NestedOffsetTypes, ATableVectorBoundsItsItemsOnlyInATableOfAnotherOffsetType) {
    using Notes = TableVector<Note, 1>;
    using NotesInPlace = TableVector<Note>;

    for (const auto offset_type : {OffsetType::uint16, OffsetType::uint32}) {
        const auto bytes = notes_cut_short(offset_type);
        const auto notes = notes_of<Notes>(bytes, offset_type);

        EXPECT_EQ(notes.size(), 2U);
        EXPECT_THROW(static_cast<void>(notes.get(0).text()), DecodeError);
        EXPECT_THROW(static_cast<void>((*notes.begin()).text()), DecodeError);
        EXPECT_THROW(static_cast<void>(notes.to_vector().front().text()), DecodeError);
    }

    const auto bytes = notes_cut_short(OffsetType::uint8);
    const auto notes = notes_of<Notes>(bytes, OffsetType::uint8);
    EXPECT_EQ(notes.get(0).text(), "first");
    EXPECT_EQ((*notes.begin()).text(), "first");
    EXPECT_EQ(notes.to_vector().front().text(), "first");

    const auto in_place = notes_of<NotesInPlace>(bytes, OffsetType::uint8);
    EXPECT_EQ(in_place.get(0).text(), "first");
    EXPECT_EQ((*in_place.begin()).text(), "first");
    EXPECT_EQ(in_place.to_vector().front().text(), "first");
}

/// A builder that nested a table of another offset type writes tables of
/// its own alone again once it's moved into, and a table that nests it by
/// reference writes it with its tables' own offset types
TEST(NestedOffsetTypes, ABuilderWritesTablesOfOneOffsetTypeAgainAfterNestingAnother) {
    const auto narrow = TableLayout().with_offset_type(OffsetType::uint8);
    const auto pair = [](TableLayout<false> layout) {
        TableBuilder inner(1, layout);
        inner.set_uint8(5);
        TableBuilder outer(2, TableLayout());
        outer.set_table(std::move(inner));
        outer.set_uint16(6);
        return outer;
    };
    const auto read = [](std::span<const std::uint8_t> bytes, TableLayout<false> layout) {
        const TableReader reader(bytes, TableLayout());
        EXPECT_EQ(reader.get_uint16(reader.root_offset(1)), 6);
        const TableReader inner(reader.get_table(reader.root_offset(0)), layout);
        return inner.get_uint8(inner.root_offset(0));
    };

    // Its only offset, of one byte, and its value, rather than an offset of
    // four bytes
    auto mixed = pair(narrow);
    EXPECT_EQ(mixed.to_bytes().size(), 2 * 4 + 2 + 2U);
    EXPECT_EQ(read(mixed.to_bytes(), narrow), 5);

    // Nested by reference, two levels down
    TableBuilder root(1, TableLayout());
    root.set_table(mixed);
    const auto bytes = root.to_bytes();
    EXPECT_EQ(bytes.size(), 4 + 2 * 4 + 2 + 2U);
    EXPECT_EQ(read(TableReader(bytes, TableLayout()).get_table(4), narrow), 5);

    // Moved into, it writes what a new builder of tables of its own offset
    // type writes
    mixed = pair(TableLayout());
    EXPECT_EQ(mixed.to_bytes(), pair(TableLayout()).to_bytes());
    EXPECT_EQ(read(mixed.to_bytes(), TableLayout()), 5);

    // And moved from, what a new builder writes
    auto moved = pair(narrow);
    const auto taken = std::move(moved);
    EXPECT_EQ(taken.to_bytes(), pair(narrow).to_bytes());
}

}  // namespace
}  // namespace tafla::test
