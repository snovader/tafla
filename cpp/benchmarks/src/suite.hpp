// The comparison's benchmarks: each workload's serialize and deserialize, and
// a document's column summed per element, through every codec that encodes
// it, the large document written by tafla-gen into reused bytes, the vector
// of nested tables with narrow offsets and the vectors of series through
// tafla-gen, the ways to read tafla's items, and tafla's nested writes, and
// the strings suite's, each
// shape's serialize and deserialize. Every codec is checked to read back exactly what
// it wrote before anything is timed.

#ifndef TAFLA_BENCHMARKS_SUITE_HPP
#define TAFLA_BENCHMARKS_SUITE_HPP

#include <algorithm>
#include <array>
#include <bit>
#include <cstdint>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <vector>

#include "codec.hpp"
#include "codecs/bit_cast.hpp"
#include "codecs/flatbuffers.hpp"
#include "codecs/msgpack.hpp"
#include "codecs/protobuf.hpp"
#include "codecs/tafla.hpp"
#include "codecs/tafla_gen.hpp"
#include "harness.hpp"
#include "item_access.hpp"
#include "string_workloads.hpp"
#include "workloads.hpp"

namespace tafla::benchmarks {

/// The codecs, in the order that results list them, tafla's first, which the
/// others' ratios compare with. `bit_cast` writes the format's bytes only on a
/// little-endian host.
using Codecs = std::conditional_t<std::endian::native == std::endian::little,
                                  std::tuple<Tafla, TaflaGen, FlatBuffers, Protobuf, Msgpack, BitCast>,
                                  std::tuple<Tafla, TaflaGen, FlatBuffers, Protobuf, Msgpack>>;

/// The name of tafla's codec again, timed beside itself, an A/A pair whose
/// ratio shows the harness's noise
inline constexpr std::string_view kTaflaAgain = "tafla A/A";

/// The name of tafla-gen's code again, the A/A pair of the benchmarks that
/// only it runs
inline constexpr std::string_view kTaflaGenAgain = "tafla-gen A/A";

/// The vector of nested tables with narrow offsets
inline constexpr std::string_view kNarrowVector = "vector of 100 nested tables, narrow offsets";

/// The vectors of series: the one whose items follow one another, and the
/// one that the schema declares `(aligned)`
inline constexpr std::string_view kSeriesVector = "vector of 100 series";
inline constexpr std::string_view kAlignedSeriesVector = "vector of 100 series, aligned";

/// The values that the codecs write and read, which outlive the benchmarks
struct Inputs {
    Record record = benchmarks::record();
    std::array<Document, 2> documents = {document(kDocumentRows[0]), document(kDocumentRows[1])};
    List list = benchmarks::list(kListItems);
    SeriesList series = benchmarks::series_list(kListItems);
    Sample sample = kSample;
};

template <class Function>
void for_each_codec(Function function) {
    std::apply([&](const auto&... codec) { (function(codec), ...); }, Codecs{});
}

/// Checks that a codec reads back exactly what it wrote
template <class Shape, class Codec>
void check_round_trip(const Codec& codec, const typename Shape::Value& input) {
    const auto bytes = codec.serialize(Shape{}, input);
    if (!same(value_of(codec.deserialize(Shape{}, bytes_of(bytes))), input)) {
        throw std::logic_error(std::string(Codec::name) + " didn't read back its " + std::string(Shape::name));
    }
}

/// Adds a codec's variants, named `name`, to a workload's serialize and
/// deserialize benchmarks, after checking that it reads back what it wrote
template <class Shape, class Codec>
void add_variants(std::array<Benchmark, 2>& benchmarks, const Codec& codec, std::string_view name,
                  const typename Shape::Value& input) {
    check_round_trip<Shape>(codec, input);

    const auto* value = &input;
    benchmarks[0].variants.push_back(
        variant(std::string(name), [codec, value] { return codec.serialize(Shape{}, *opaque(value)); }));

    using Bytes = decltype(codec.serialize(Shape{}, input));
    const auto bytes = std::make_shared<const Bytes>(codec.serialize(Shape{}, input));
    benchmarks[1].variants.push_back(variant(
        std::string(name), [codec, bytes] { return codec.deserialize(Shape{}, bytes_of(*opaque(bytes.get()))); }));
}

/// The serialize and deserialize benchmarks of a workload, with a variant for
/// each codec that encodes its shape, and tafla's A/A pair
template <class Shape>
std::array<Benchmark, 2> workload(const std::string& name, const typename Shape::Value& input) {
    std::array<Benchmark, 2> benchmarks{Benchmark{name + ": serialize", {}}, Benchmark{name + ": deserialize", {}}};

    for_each_codec([&](const auto& codec) {
        using Codec = std::decay_t<decltype(codec)>;
        if constexpr (Encodes<Codec, Shape>) {
            add_variants<Shape>(benchmarks, codec, Codec::name, input);
        }
    });
    add_variants<Shape>(benchmarks, Tafla(), kTaflaAgain, input);

    return benchmarks;
}

/// Sums a document's column `a` through each codec's per-element accessor
inline Benchmark sum_column_benchmark(const std::string& name, const Document& input) {
    Benchmark sum{name + ": sum a column per element", {}};
    const auto expected = sum_column(input.a.span());

    for_each_codec([&](const auto& codec) {
        using Codec = std::decay_t<decltype(codec)>;
        if constexpr (SumsColumns<Codec>) {
            using Bytes = decltype(codec.serialize(DocumentShape{}, input));
            const auto bytes = std::make_shared<const Bytes>(codec.serialize(DocumentShape{}, input));
            if (!same_bits(codec.sum_a(bytes_of(*bytes)), expected)) {
                throw std::logic_error(std::string(Codec::name) + " summed the column otherwise");
            }

            sum.variants.push_back(variant(std::string(Codec::name),
                                           [codec, bytes] { return codec.sum_a(bytes_of(*opaque(bytes.get()))); }));
        }
    });

    const auto bytes = std::make_shared<const Bytes>(Tafla().serialize(DocumentShape{}, input));
    sum.variants.push_back(
        variant(std::string(kTaflaAgain), [bytes] { return Tafla().sum_a(bytes_of(*opaque(bytes.get()))); }));
    return sum;
}

/// Writes a document through tafla-gen's `serialize_into()` into bytes that
/// every call reuses, as a caller that sends each document before writing
/// the next does, and again as an A/A pair, after checking that it writes the
/// bytes that `serialize()` writes. Each variant keeps bytes of its own,
/// which are allocated once, as long as the document.
inline Benchmark serialize_into_benchmark(const std::string& name, const Document& input) {
    Benchmark into{name + ": serialize into reused bytes", {}};
    const auto expected = TaflaGen().serialize(DocumentShape{}, input);

    for (const std::string_view variant_name : {TaflaGen::name, kTaflaGenAgain}) {
        const auto bytes = std::make_shared<std::vector<std::uint8_t>>(expected.size());
        const auto length = TaflaGen().serialize_into(DocumentShape{}, input, *bytes);
        if (length != expected.size() || !std::equal(bytes->begin(), bytes->end(), expected.data())) {
            throw std::logic_error("tafla-gen wrote other bytes into reused bytes than into new ones");
        }

        const auto* value = &input;
        into.variants.push_back(variant(std::string(variant_name), [bytes, value] {
            return TaflaGen().serialize_into(DocumentShape{}, *opaque(value), *opaque(bytes.get()));
        }));
    }
    return into;
}

/// The groups that read tafla's items: the last item and every item of the
/// vector of nested tables and of the array of structs, by hand and through
/// the generated getters twice, an A/A pair that shows the harness's noise
inline std::array<Benchmark, 4> item_access(const List& list) {
    const auto tables = std::make_shared<const Bytes>(Tafla().serialize(ListShape{}, list));
    const auto structs = std::make_shared<const Bytes>(Tafla().serialize(StructsShape{}, list));

    std::array<Benchmark, 4> groups{
        Benchmark{"vector of 100 nested tables: read the last item", {}},
        Benchmark{"vector of 100 nested tables: sum every item", {}},
        Benchmark{"array of 100 structs: read the last item", {}},
        Benchmark{"array of 100 structs: sum every item", {}},
    };

    const auto add = [&](const auto& access, const std::string& name) {
        check_items(access, list, *tables, *structs);
        groups[0].variants.push_back(
            variant(name, [access, tables] { return access.last_table(opaque(tables.get())->span()); }));
        groups[1].variants.push_back(
            variant(name, [access, tables] { return access.every_table(opaque(tables.get())->span()); }));
        groups[2].variants.push_back(
            variant(name, [access, structs] { return access.last_struct(opaque(structs.get())->span()); }));
        groups[3].variants.push_back(
            variant(name, [access, structs] { return access.every_struct(opaque(structs.get())->span()); }));
    };
    add(TaflaItems(), std::string(TaflaItems::name));
    add(TaflaGenItems(), std::string(TaflaGenItems::name));
    add(TaflaGenItems(), std::string(kTaflaGenAgain));

    return groups;
}

/// The vector of nested tables with narrow offsets, written and read by
/// tafla-gen's code alone, and again as its A/A pair: the values of the
/// vector before it, in items of `uint8` offsets in a table of `uint16`
/// offsets. Its serialize and deserialize, and then the two reads of its
/// items that `item_access()` times of the vector before it.
inline std::array<Benchmark, 4> narrow_list(const List& list) {
    const std::string name(kNarrowVector);
    std::array<Benchmark, 2> workload{Benchmark{name + ": serialize", {}}, Benchmark{name + ": deserialize", {}}};
    std::array<Benchmark, 2> reads{Benchmark{name + ": read the last item", {}},
                                   Benchmark{name + ": sum every item", {}}};

    const TaflaGenItems access;
    const auto tables = std::make_shared<const Bytes>(TaflaGen().serialize(NarrowListShape{}, list));
    check_narrow_items(access, list, *tables);

    for (const std::string_view variant_name : {TaflaGen::name, kTaflaGenAgain}) {
        add_variants<NarrowListShape>(workload, TaflaGen(), variant_name, list);
        reads[0].variants.push_back(variant(std::string(variant_name), [access, tables] {
            return access.last_narrow_table(opaque(tables.get())->span());
        }));
        reads[1].variants.push_back(variant(std::string(variant_name), [access, tables] {
            return access.every_narrow_table(opaque(tables.get())->span());
        }));
    }

    return {std::move(workload[0]), std::move(workload[1]), std::move(reads[0]), std::move(reads[1])};
}

/// Checks that `codec` sums the array of the last series of `bytes`, and the
/// arrays of them all, to the sums of `input`'s values, with the same bits
template <SeriesShape Shape, class Codec>
void check_series_sums(const Codec& codec, const SeriesList& input, std::span<const std::uint8_t> bytes) {
    const auto last = sum_values(input.series.back().values.span());
    double every = 0;
    for (const auto& series : input.series) {
        every += sum_values(series.values.span());
    }

    if (!same_bits(codec.sum_last(Shape{}, bytes), last) || !same_bits(codec.sum_every(Shape{}, bytes), every)) {
        throw std::logic_error(std::string(Codec::name) + " didn't sum the " + std::string(Shape::name));
    }
}

/// A vector of series, named `vector`, written and read by tafla-gen's code
/// alone, and again as its A/A pair: its serialize and deserialize, which
/// reads every field of every series, and then the array of the last series
/// and the arrays of them all, each summed. Before anything is timed, the
/// code must read back what it wrote, and sum the arrays to the sums of the
/// input's values, which are exact. The bytes are new, so they're aligned in
/// memory, as the aligned vector's arrays then are.
template <SeriesShape Shape>
std::array<Benchmark, 4> series_list(std::string_view vector, const SeriesList& input) {
    const std::string name(vector);
    std::array<Benchmark, 2> workload{Benchmark{name + ": serialize", {}}, Benchmark{name + ": deserialize", {}}};
    std::array<Benchmark, 2> reads{Benchmark{name + ": read the last item's array", {}},
                                   Benchmark{name + ": sum every item's array", {}}};

    const TaflaGen codec;
    const auto bytes = std::make_shared<const Bytes>(codec.serialize(Shape{}, input));
    check_series_sums<Shape>(codec, input, bytes->span());

    for (const std::string_view variant_name : {TaflaGen::name, kTaflaGenAgain}) {
        add_variants<Shape>(workload, codec, variant_name, input);
        reads[0].variants.push_back(variant(std::string(variant_name), [codec, bytes] {
            return codec.sum_last(Shape{}, opaque(bytes.get())->span());
        }));
        reads[1].variants.push_back(variant(std::string(variant_name), [codec, bytes] {
            return codec.sum_every(Shape{}, opaque(bytes.get())->span());
        }));
    }

    return {std::move(workload[0]), std::move(workload[1]), std::move(reads[0]), std::move(reads[1])};
}

/// A group of the nested writes: tafla's writer of `input`, which records
/// every nested table in place, the reference that the others' ratios
/// compare with, then a builder of each nested table, moved into its parent,
/// and borrowed by `const` reference, and the writer's A/A pair. Before
/// anything is timed, each variant must write the writer's bytes, which must
/// read back as `input`, with floats compared by their bits.
template <class Shape>
Benchmark nested_writes(const std::string& name, const typename Shape::Value& input) {
    using Value = typename Shape::Value;
    using enum Tafla::Nesting;

    const auto expected = Tafla().serialize(Shape{}, input);
    if (!same(Tafla().deserialize(Shape{}, expected.span()), input)) {
        throw std::logic_error("tafla didn't read back the nested writes' " + name);
    }

    Benchmark group{"nested writes: " + name, {}};
    const auto add = [&](std::string variant_name, auto write) {
        if (write(input) != expected) {
            throw std::logic_error(variant_name + " didn't write the bytes of in place for " + name);
        }

        const auto* value = &input;
        group.variants.push_back(variant(std::move(variant_name), [write, value] { return write(*opaque(value)); }));
    };

    // The A/A pair runs the reference's compiled loop, as tafla A/A does
    const auto in_place = [](const Value& value) { return Tafla().serialize(Shape{}, value); };
    add("in place", in_place);
    add("separate builders", [](const Value& value) { return Tafla().serialize_from_builders<moved>(Shape{}, value); });
    add("borrowed builders",
        [](const Value& value) { return Tafla().serialize_from_builders<borrowed>(Shape{}, value); });
    add("in place A/A", in_place);
    return group;
}

/// Every benchmark, in the order that results list them
inline std::vector<Benchmark> benchmarks(const Inputs& inputs) {
    std::vector<Benchmark> all;
    const auto append = [&all](auto group) {
        for (auto& benchmark : group) {
            all.push_back(std::move(benchmark));
        }
    };

    append(workload<RecordShape>("record", inputs.record));
    for (std::size_t index = 0; index < inputs.documents.size(); ++index) {
        const auto name = index == 0 ? std::string("document of 100 rows") : std::string("document of 100,000 rows");
        append(workload<DocumentShape>(name, inputs.documents[index]));
        all.push_back(sum_column_benchmark(name, inputs.documents[index]));
        if (index == 1) {
            all.push_back(serialize_into_benchmark(name, inputs.documents[index]));
        }
    }
    append(workload<ListShape>("vector of 100 nested tables", inputs.list));
    append(narrow_list(inputs.list));
    append(series_list<SeriesListShape>(kSeriesVector, inputs.series));
    append(series_list<AlignedSeriesListShape>(kAlignedSeriesVector, inputs.series));
    append(workload<StructsShape>("array of 100 structs", inputs.list));
    append(workload<SampleShape>("fixed-size record", inputs.sample));
    append(item_access(inputs.list));

    all.push_back(nested_writes<DocumentShape>("document of 100 rows", inputs.documents[0]));
    all.push_back(nested_writes<DocumentShape>("document of 100,000 rows", inputs.documents[1]));
    all.push_back(nested_writes<ListShape>("vector of 100 nested tables", inputs.list));
    return all;
}

/// Checks that tafla-gen's code writes the strings that `TableBuilder` writes
/// by hand, byte for byte
inline void check_same_tables(const StringsWorkload& workload) {
    const auto built = Tafla().serialize(StringsShape{}, workload.strings);
    const auto generated = TaflaGen().serialize(StringsShape{}, workload.strings);
    if (!std::ranges::equal(bytes_of(built), bytes_of(generated))) {
        throw std::logic_error("tafla-gen didn't write TableBuilder's " + workload.name);
    }
}

/// The strings suite's benchmarks, in the order that results list them: each
/// shape's serialize and deserialize, with a variant for each codec and
/// tafla's A/A pair. The workloads must outlive them.
inline std::vector<Benchmark> string_benchmarks(const std::vector<StringsWorkload>& workloads) {
    std::vector<Benchmark> all;
    for (const auto& shape : workloads) {
        check_same_tables(shape);
        for (auto& benchmark : workload<StringsShape>("16 × " + shape.name, shape.strings)) {
            all.push_back(std::move(benchmark));
        }
    }
    return all;
}

}  // namespace tafla::benchmarks

#endif
