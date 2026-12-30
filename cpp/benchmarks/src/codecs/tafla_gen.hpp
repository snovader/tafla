// The code that tafla-gen generates from workloads.tafla

#ifndef TAFLA_BENCHMARKS_CODECS_TAFLA_GEN_HPP
#define TAFLA_BENCHMARKS_CODECS_TAFLA_GEN_HPP

#include <array>
#include <cstddef>
#include <cstdint>
#include <ranges>
#include <span>
#include <vector>

#include "../codec.hpp"
#include "../codecs/tafla.hpp"
#include "strings/strings.hpp"
#include "tafla/workloads.hpp"

namespace tafla::benchmarks {

/// The code that tafla-gen generates from `workloads.tafla`, in
/// `generated/tafla/`. A message's `serialize()` counts the table's length
/// with a `TableSizer`, and then writes every field, nested tables included,
/// into bytes of that length with a `TableWriter`, in one allocation. The
/// record, whose fields' sizes are fixed but for a string after them, it
/// writes whole instead, each field at a constant position in bytes of its
/// length. Its readers view strings and columns, as tafla's do.
///
/// It takes the workloads' types, as the other codecs do, and writes the
/// vector's items and the array's structs from views of the workload's items
/// with the generated generic fields structs, which convert each item as they
/// write it, rather than collecting the items into the generated types first.
///
/// It alone writes and reads the vectors of series, the one whose items
/// follow one another and the one that the schema declares `(aligned)`, with
/// the same calls: a series' array is a view of the bytes where it lies
/// aligned in them, as every array of the aligned vector does in bytes that
/// are themselves aligned, and a copy otherwise.
///
/// The strings suite's table is the code that tafla-gen generates from
/// `strings.tafla`, in `generated/strings/`, which writes the 16 strings from
/// the generated fields, which view them, and reads each with its getter.
struct TaflaGen {
    static constexpr std::string_view name = "tafla-gen";

    [[nodiscard]] Bytes serialize(RecordShape, const Record& input) const {
        const ::workloads::RecordFields fields{.x = input.x, .y = input.y, .id = input.id, .name = input.name.view()};
        return fields.serialize();
    }

    [[nodiscard]] Record deserialize(RecordShape, std::span<const std::uint8_t> bytes) const {
        const ::workloads::Record record(bytes);
        return {record.x(), record.y(), record.id(), Text::borrowed(record.name())};
    }

    [[nodiscard]] Bytes serialize(DocumentShape, const Document& input) const {
        return fields_of(input).serialize();
    }

    /// Writes the document into the start of `bytes`, which the caller keeps
    /// and writes the next document into, and returns its length
    [[nodiscard]] std::size_t serialize_into(DocumentShape, const Document& input,
                                             std::span<std::uint8_t> bytes) const {
        return fields_of(input).serialize_into(bytes);
    }

    [[nodiscard]] Document deserialize(DocumentShape, std::span<const std::uint8_t> bytes) const {
        const ::workloads::Document document(bytes);
        const auto columns = document.columns();

        return {
            document.x(),
            document.y(),
            Text::borrowed(document.name()),
            columns.base(),
            Tafla::column_of(columns.keys()),
            Tafla::column_of(columns.a()),
            Tafla::column_of(columns.b()),
        };
    }

    [[nodiscard]] double sum_a(std::span<const std::uint8_t> bytes) const {
        return sum_column(::workloads::Document(bytes).columns().a());
    }

    [[nodiscard]] Bytes serialize(ListShape, const List& input) const {
        const auto items = input.items | std::views::transform(item_fields_of);
        return ::workloads::generic::ItemListFields{.items = items}.serialize();
    }

    /// Reads the items through the generated getter's view, which reads each
    /// item's end once as it iterates
    [[nodiscard]] List deserialize(ListShape, std::span<const std::uint8_t> bytes) const {
        const auto items = ::workloads::ItemList(bytes).items();

        List list{std::vector<Item>(items.size())};
        auto into = list.items.begin();
        for (const auto item : items) {
            const auto pair = item.pair();
            *into++ = {item.value(), pair.first(), pair.second()};
        }
        return list;
    }

    /// Writes the items as `NarrowItemList`'s, with the calls that write
    /// `ItemList`'s
    [[nodiscard]] Bytes serialize(NarrowListShape, const List& input) const {
        const auto items = input.items | std::views::transform(narrow_item_fields_of);
        return ::workloads::generic::NarrowItemListFields{.items = items}.serialize();
    }

    /// Reads the items as the vector of `ItemList` is read, each within its
    /// own bytes, since its offset type isn't that of the table that holds it
    [[nodiscard]] List deserialize(NarrowListShape, std::span<const std::uint8_t> bytes) const {
        const auto items = ::workloads::NarrowItemList(bytes).items();

        List list{std::vector<Item>(items.size())};
        auto into = list.items.begin();
        for (const auto item : items) {
            const auto pair = item.pair();
            *into++ = {item.value(), pair.first(), pair.second()};
        }
        return list;
    }

    [[nodiscard]] Bytes serialize(SeriesListShape, const SeriesList& input) const {
        const auto series = input.series | std::views::transform(series_fields_of);
        return ::workloads::generic::SeriesListFields{.series = series}.serialize();
    }

    [[nodiscard]] Bytes serialize(AlignedSeriesListShape, const SeriesList& input) const {
        const auto series = input.series | std::views::transform(series_fields_of);
        return ::workloads::generic::AlignedSeriesListFields{.series = series}.serialize();
    }

    /// Reads every series' array through its getter, in place where it's
    /// aligned and as a copy otherwise, and its id
    template <SeriesShape Shape>
    [[nodiscard]] SeriesList deserialize(Shape shape, std::span<const std::uint8_t> bytes) const {
        const auto series = series_of(shape, bytes);

        SeriesList list{std::vector<Series>(series.size())};
        auto into = list.series.begin();
        for (const auto item : series) {
            *into++ = {Tafla::column_of(item.values()), item.id()};
        }
        return list;
    }

    /// Reads the array of the last series alone, and sums its values
    template <SeriesShape Shape>
    [[nodiscard]] double sum_last(Shape shape, std::span<const std::uint8_t> bytes) const {
        const auto series = series_of(shape, bytes);
        return sum_values(series.get(series.size() - 1).values());
    }

    /// Reads the array of every series, and sums the values of them all
    template <SeriesShape Shape>
    [[nodiscard]] double sum_every(Shape shape, std::span<const std::uint8_t> bytes) const {
        double sum = 0;
        for (const auto item : series_of(shape, bytes)) {
            sum += sum_values(item.values());
        }
        return sum;
    }

    [[nodiscard]] Bytes serialize(StructsShape, const List& input) const {
        const auto items = input.items | std::views::transform(triple_of);
        return ::workloads::generic::TriplesFields{.items = items}.serialize();
    }

    [[nodiscard]] List deserialize(StructsShape, std::span<const std::uint8_t> bytes) const {
        const auto triples = ::workloads::Triples(bytes).items();

        List list{std::vector<Item>(triples.size())};
        for (std::size_t index = 0; index < triples.size(); ++index) {
            const auto triple = triples[index];
            list.items[index] = {triple.value, triple.first, triple.second};
        }
        return list;
    }

    [[nodiscard]] std::array<std::uint8_t, 12> serialize(SampleShape, const Sample& input) const {
        std::array<std::uint8_t, ::workloads::Sample::SIZE> bytes{};
        ::workloads::Sample{.key = input.key, .a = input.a, .b = input.b}.to_bytes(bytes.data());
        return bytes;
    }

    [[nodiscard]] Sample deserialize(SampleShape, std::span<const std::uint8_t> bytes) const {
        const auto sample = ::workloads::Sample::read(bytes);
        return {sample.key, sample.a, sample.b};
    }

    [[nodiscard]] Bytes serialize(StringsShape, const Strings& input) const {
        const ::strings::StringsFields fields{
            .s0 = input[0].view(),
            .s1 = input[1].view(),
            .s2 = input[2].view(),
            .s3 = input[3].view(),
            .s4 = input[4].view(),
            .s5 = input[5].view(),
            .s6 = input[6].view(),
            .s7 = input[7].view(),
            .s8 = input[8].view(),
            .s9 = input[9].view(),
            .s10 = input[10].view(),
            .s11 = input[11].view(),
            .s12 = input[12].view(),
            .s13 = input[13].view(),
            .s14 = input[14].view(),
            .s15 = input[15].view(),
        };
        return fields.serialize();
    }

    [[nodiscard]] Strings deserialize(StringsShape, std::span<const std::uint8_t> bytes) const {
        const ::strings::Strings table(bytes);
        return {
            Text::borrowed(table.s0()),  Text::borrowed(table.s1()),  Text::borrowed(table.s2()),
            Text::borrowed(table.s3()),  Text::borrowed(table.s4()),  Text::borrowed(table.s5()),
            Text::borrowed(table.s6()),  Text::borrowed(table.s7()),  Text::borrowed(table.s8()),
            Text::borrowed(table.s9()),  Text::borrowed(table.s10()), Text::borrowed(table.s11()),
            Text::borrowed(table.s12()), Text::borrowed(table.s13()), Text::borrowed(table.s14()),
            Text::borrowed(table.s15()),
        };
    }

private:
    /// The generated fields of an item of the vector
    static constexpr auto item_fields_of = [](const Item& item) noexcept -> ::workloads::ItemFields {
        return {.value = item.value, .pair = {.first = item.first, .second = item.second}};
    };

    /// The generated fields of an item of the vector with narrow offsets
    static constexpr auto narrow_item_fields_of = [](const Item& item) noexcept -> ::workloads::NarrowItemFields {
        return {.value = item.value, .pair = {.first = item.first, .second = item.second}};
    };

    /// The generated fields of a series, which view its values
    static constexpr auto series_fields_of = [](const Series& series) noexcept -> ::workloads::SeriesFields {
        return {.values = series.values.span(), .id = series.id};
    };

    /// The series of a message of either vector, which the same view reads
    static ::workloads::SeriesVector series_of(SeriesListShape, std::span<const std::uint8_t> bytes) {
        return ::workloads::SeriesList(bytes).series();
    }

    static ::workloads::SeriesVector series_of(AlignedSeriesListShape, std::span<const std::uint8_t> bytes) {
        return ::workloads::AlignedSeriesList(bytes).series();
    }

    /// The generated struct of an item of the array
    static constexpr auto triple_of = [](const Item& item) noexcept -> ::workloads::Triple {
        return {.value = item.value, .first = item.first, .second = item.second};
    };

    /// The generated fields of a document, which view its name and columns
    static ::workloads::DocumentFields fields_of(const Document& input) {
        return {
            .x = input.x,
            .y = input.y,
            .name = input.name.view(),
            .columns = {.base = input.base, .keys = input.keys.span(), .a = input.a.span(), .b = input.b.span()},
        };
    }
};

}  // namespace tafla::benchmarks

#endif
