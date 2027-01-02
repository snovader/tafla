// Checks that every codec reads back exactly what it wrote on every workload,
// every shape of strings and every list of strings, that the nested writes
// write the bytes written in place, which read back as the input, that the
// item access ways sum the items alike, that tafla-gen's code reads back and
// sums the vectors of series, and that the generators make the
// TypeScript suites' values, which these were printed from, so that the
// languages' benchmarks time the same work

#include <gtest/gtest.h>

#include <algorithm>
#include <bit>
#include <cstdint>
#include <iterator>
#include <limits>
#include <string>
#include <string_view>
#include <type_traits>
#include <vector>

#include "lists.hpp"
#include "moved_chain.hpp"
#include "suite.hpp"

namespace tafla::benchmarks {
namespace {

/// Builds every benchmark, which checks each codec's round trip and sums,
/// and tafla-gen's writes into reused bytes, and runs each variant once.
/// Each has a variant and an A/A pair of it at least.
TEST(Benchmarks, EveryCodecReadsBackWhatItWroteAndEveryBenchmarkRuns) {
    const Inputs inputs;
    const auto all = benchmarks(inputs);
    EXPECT_EQ(all.size(), 34U);

    for (const auto& benchmark : all) {
        EXPECT_GE(benchmark.variants.size(), 2U) << benchmark.name;
        for (const auto& variant : benchmark.variants) {
            variant.loop(1);
        }
    }
}

/// The vector with narrow offsets follows the vector of nested tables, with
/// its serialize and deserialize and the two reads of its items, each through
/// tafla-gen's code and its A/A pair
TEST(NarrowOffsets, FollowTheVectorOfNestedTablesThroughTaflaGenAlone) {
    const Inputs inputs;
    const auto all = benchmarks(inputs);
    const auto first =
        std::ranges::find(all, "vector of 100 nested tables, narrow offsets: serialize", &Benchmark::name);
    ASSERT_GE(std::distance(first, all.end()), 4);
    ASSERT_NE(first, all.begin());
    EXPECT_EQ(std::prev(first)->name, "vector of 100 nested tables: deserialize");

    const std::vector<std::string> groups{first[0].name, first[1].name, first[2].name, first[3].name};
    EXPECT_EQ(groups, (std::vector<std::string>{"vector of 100 nested tables, narrow offsets: serialize",
                                                "vector of 100 nested tables, narrow offsets: deserialize",
                                                "vector of 100 nested tables, narrow offsets: read the last item",
                                                "vector of 100 nested tables, narrow offsets: sum every item"}));
    for (std::size_t index = 0; index < 4; ++index) {
        std::vector<std::string> variants;
        for (const auto& variant : first[static_cast<std::ptrdiff_t>(index)].variants) {
            variants.push_back(variant.name);
        }
        EXPECT_EQ(variants, (std::vector<std::string>{"tafla-gen", "tafla-gen A/A"})) << groups[index];
    }
}

/// tafla-gen's code reads back the vector with narrow offsets, whose items
/// take 16 bytes each after their 2-byte ends, with the bits of every float,
/// and sums its items as the list's are summed
TEST(NarrowOffsets, TaflaGenReadsBackTheItemsAndSumsThem) {
    const auto nan = std::bit_cast<float>(0x7fc0'1234U);
    const auto infinity = std::numeric_limits<float>::infinity();
    const Inputs inputs;

    for (const auto& list : {inputs.list, List{{{-0.0F, nan, infinity}, {0.0F, -0.0F, -infinity}}}}) {
        const auto bytes = TaflaGen().serialize(NarrowListShape{}, list);
        EXPECT_EQ(bytes.size(), 2 + 2 + list.items.size() * (2 + 16));
        EXPECT_TRUE(same(TaflaGen().deserialize(NarrowListShape{}, bytes.span()), list));
        EXPECT_NO_THROW(check_narrow_items(TaflaGenItems(), list, bytes));
    }

    const auto empty = TaflaGen().serialize(NarrowListShape{}, List{});
    EXPECT_TRUE(TaflaGen().deserialize(NarrowListShape{}, empty.span()).items.empty());
}

/// The vectors of series follow the vector with narrow offsets, the one
/// whose items follow one another and then the aligned one, each with its
/// serialize and deserialize and the two reads of its arrays, through
/// tafla-gen's code and its A/A pair
TEST(Series, FollowTheVectorWithNarrowOffsetsThroughTaflaGenAlone) {
    const Inputs inputs;
    const auto all = benchmarks(inputs);
    const auto first = std::ranges::find(all, "vector of 100 series: serialize", &Benchmark::name);
    ASSERT_GE(std::distance(first, all.end()), 9);
    ASSERT_NE(first, all.begin());
    EXPECT_EQ(std::prev(first)->name, "vector of 100 nested tables, narrow offsets: sum every item");
    EXPECT_EQ(first[8].name, "array of 100 structs: serialize");

    std::vector<std::string> groups;
    for (std::ptrdiff_t index = 0; index < 8; ++index) {
        groups.push_back(first[index].name);

        std::vector<std::string> variants;
        for (const auto& variant : first[index].variants) {
            variants.push_back(variant.name);
        }
        EXPECT_EQ(variants, (std::vector<std::string>{"tafla-gen", "tafla-gen A/A"})) << groups.back();
    }
    EXPECT_EQ(groups,
              (std::vector<std::string>{
                  "vector of 100 series: serialize", "vector of 100 series: deserialize",
                  "vector of 100 series: read the last item's array", "vector of 100 series: sum every item's array",
                  "vector of 100 series, aligned: serialize", "vector of 100 series, aligned: deserialize",
                  "vector of 100 series, aligned: read the last item's array",
                  "vector of 100 series, aligned: sum every item's array"}));
}

/// Whether `column`'s values lie within `bytes`
template <class T>
bool lies_within(std::span<const T> column, std::span<const std::uint8_t> bytes) {
    const auto begin = reinterpret_cast<std::uintptr_t>(column.data());
    const auto start = reinterpret_cast<std::uintptr_t>(bytes.data());
    return begin >= start && begin + column.size_bytes() <= start + bytes.size();
}

/// tafla-gen's code reads back both vectors of series, of the lengths that
/// every language's suite writes, and sums the last array and all of them to
/// the sums of the values. Every item of the aligned vector starts at a
/// multiple of 8, so that its array is a view of the bytes, where the other
/// vector's items follow one another and most of their arrays are copies.
TEST(Series, TaflaGenReadsBackTheSeriesAndSumsThem) {
    const Inputs inputs;
    const TaflaGen codec;
    ASSERT_EQ(inputs.series.series.size(), 100U);

    const auto unaligned = codec.serialize(SeriesListShape{}, inputs.series);
    const auto aligned = codec.serialize(AlignedSeriesListShape{}, inputs.series);
    EXPECT_EQ(unaligned.size(), 8'508U);
    EXPECT_EQ(aligned.size(), 9'201U);

    const auto read = codec.deserialize(SeriesListShape{}, unaligned.span());
    const auto read_aligned = codec.deserialize(AlignedSeriesListShape{}, aligned.span());
    EXPECT_TRUE(same(read, inputs.series));
    EXPECT_TRUE(same(read_aligned, inputs.series));

    EXPECT_EQ(codec.sum_last(SeriesListShape{}, unaligned.span()), 1'591.0);
    EXPECT_EQ(codec.sum_every(SeriesListShape{}, unaligned.span()), 79'900.0);
    EXPECT_EQ(codec.sum_last(AlignedSeriesListShape{}, aligned.span()), 1'591.0);
    EXPECT_EQ(codec.sum_every(AlignedSeriesListShape{}, aligned.span()), 79'900.0);
    EXPECT_NO_THROW(check_series_sums<SeriesListShape>(codec, inputs.series, unaligned.span()));
    EXPECT_NO_THROW(check_series_sums<AlignedSeriesListShape>(codec, inputs.series, aligned.span()));

    if constexpr (std::endian::native == std::endian::little) {
        std::size_t copied = 0;
        for (const auto& series : read.series) {
            copied += series.values.is_borrowed() ? 0U : 1U;
        }
        EXPECT_GT(copied, 50U);

        const auto items = ::workloads::AlignedSeriesList(aligned.span()).series().vector();
        for (std::size_t index = 0; index < read_aligned.series.size(); ++index) {
            const auto& values = read_aligned.series[index].values;
            EXPECT_TRUE(values.is_borrowed()) << index;
            EXPECT_TRUE(lies_within(values.span(), aligned.span())) << index;
            EXPECT_EQ((items.get(index).data() - aligned.data()) % 8, 0) << index;
        }
    }

    const auto empty = codec.serialize(AlignedSeriesListShape{}, SeriesList{});
    EXPECT_TRUE(codec.deserialize(AlignedSeriesListShape{}, empty.span()).series.empty());
}

/// The chain run separately from the comparison writes 2,000 parents of
/// 112 bytes and a leaf of 108, including the string at every level.
TEST(NestedWrites, TheMovedChainReadsBackAndWritesTheReportedSize) {
    EXPECT_EQ(moved_chain(std::string(100, 'c')).size(), 224'108U);
    const auto chain = moved_chain_benchmark();
    for (const auto& variant : chain.variants) {
        variant.loop(1);
    }
}

/// The nested writes come last, each group with tafla's writer in place
/// first, which the others' ratios compare with, and its A/A pair last
TEST(NestedWrites, ComeLastWithTheWriterInPlaceFirst) {
    const Inputs inputs;
    const auto all = benchmarks(inputs);
    ASSERT_GE(all.size(), 3U);

    const std::vector<std::string> groups{all[all.size() - 3].name, all[all.size() - 2].name, all.back().name};
    EXPECT_EQ(groups, (std::vector<std::string>{"nested writes: document of 100 rows",
                                                "nested writes: document of 100,000 rows",
                                                "nested writes: vector of 100 nested tables"}));
    for (std::size_t index = all.size() - 3; index < all.size(); ++index) {
        std::vector<std::string> variants;
        for (const auto& variant : all[index].variants) {
            variants.push_back(variant.name);
        }
        EXPECT_EQ(variants,
                  (std::vector<std::string>{"in place", "separate builders", "borrowed builders", "in place A/A"}))
            << all[index].name;
    }
}

/// Each way of nesting builders writes the bytes that tafla writes in place,
/// which read back as the input, with floats compared by their bits
template <class Shape>
void expect_nested_writes(const typename Shape::Value& input) {
    using enum Tafla::Nesting;

    const auto expected = Tafla().serialize(Shape{}, input);
    EXPECT_TRUE(same(Tafla().deserialize(Shape{}, expected.span()), input));
    EXPECT_EQ(Tafla().serialize_from_builders<moved>(Shape{}, input), expected);
    EXPECT_EQ(Tafla().serialize_from_builders<borrowed>(Shape{}, input), expected);
}

TEST(NestedWrites, BuildersWriteTheBytesWrittenInPlace) {
    const Inputs inputs;
    expect_nested_writes<DocumentShape>(inputs.documents[0]);
    expect_nested_writes<DocumentShape>(inputs.documents[1]);
    expect_nested_writes<ListShape>(inputs.list);
}

/// Signed zeros, infinities and a NaN's payload keep their bits through
/// every nested table, and an empty vector and columns are written alike
TEST(NestedWrites, BuildersKeepTheBitsOfEveryFloat) {
    const auto nan = std::bit_cast<float>(0x7fc0'1234U);
    const auto infinity = std::numeric_limits<float>::infinity();
    const std::vector<float> a{-0.0F, nan};
    const std::vector<float> b{0.0F, -infinity};
    const std::vector<std::uint32_t> keys{0, 0xffff'ffffU};

    const Document document{-0.0,
                            std::bit_cast<double>(0x7ff8'0000'0000'5678ULL),
                            Text::borrowed("n"),
                            -1,
                            Column<std::uint32_t>::borrowed(keys),
                            Column<float>::borrowed(a),
                            Column<float>::borrowed(b)};
    expect_nested_writes<DocumentShape>(document);
    expect_nested_writes<DocumentShape>(Document{});

    expect_nested_writes<ListShape>(List{{{-0.0F, nan, infinity}, {0.0F, -0.0F, -infinity}}});
    expect_nested_writes<ListShape>(List{});
}

std::uint64_t sum(std::span<const std::uint32_t> keys) {
    std::uint64_t total = 0;
    for (const auto key : keys) {
        total += key;
    }
    return total;
}

/// Hashes the float columns' bits, row by row, as the TypeScript script that
/// printed these did with 32-bit integers
std::uint32_t hash_columns(const Document& document) {
    std::uint32_t hash = 0;
    const auto a = document.a.span();
    const auto b = document.b.span();
    for (std::size_t row = 0; row < a.size(); ++row) {
        hash = hash * 31 + std::bit_cast<std::uint32_t>(a[row]);
        hash = hash * 31 + std::bit_cast<std::uint32_t>(b[row]);
    }
    return hash;
}

TEST(Workloads, GeneratesTheTypeScriptDocumentOf100Rows) {
    const auto doc = document(100);

    EXPECT_EQ(doc.keys.span()[0], 14'727'226U);
    EXPECT_EQ(doc.keys.span()[99], 10'335'322U);
    EXPECT_EQ(sum(doc.keys.span()), 825'833'448U);
    EXPECT_EQ(std::bit_cast<std::uint32_t>(doc.a.span()[0]), 0xc221'9b29U);
    EXPECT_EQ(std::bit_cast<std::uint32_t>(doc.b.span()[99]), 0xc163'647eU);
    EXPECT_EQ(hash_columns(doc), 1'493'961'445U);
}

TEST(Workloads, GeneratesTheTypeScriptDocumentOf100000Rows) {
    const auto doc = document(100'000);

    EXPECT_EQ(doc.keys.span()[0], 13'320'945U);
    EXPECT_EQ(doc.keys.span()[99'999], 11'621'954U);
    EXPECT_EQ(sum(doc.keys.span()), 839'050'642'924U);
    EXPECT_EQ(std::bit_cast<std::uint32_t>(doc.a.span()[0]), 0xc1d4'd7f6U);
    EXPECT_EQ(std::bit_cast<std::uint32_t>(doc.b.span()[99'999]), 0x3e8c'91f5U);
    EXPECT_EQ(hash_columns(doc), 1'138'446'770U);
}

/// Series `i` has the id `i` and the values `(8 * i + j) / 4`, as the
/// TypeScript comparison's `seriesListInput()` makes them
TEST(Workloads, GeneratesTheTypeScriptSeries) {
    const auto series = series_list(kListItems).series;
    ASSERT_EQ(series.size(), 100U);

    for (const std::size_t item : {std::size_t{0}, std::size_t{1}, std::size_t{99}}) {
        EXPECT_EQ(series[item].id, item);
        const auto values = series[item].values.span();
        ASSERT_EQ(values.size(), 8U);
        for (std::size_t index = 0; index < values.size(); ++index) {
            EXPECT_EQ(values[index], static_cast<double>(8 * item + index) / 4.0) << item;
        }
    }
    EXPECT_EQ(series[99].values.span().front(), 198.0);
    EXPECT_EQ(series[99].values.span().back(), 199.75);
}

TEST(Workloads, GeneratesTheTypeScriptVectorOfNestedTables) {
    const auto items = list(kListItems).items;
    const auto bits = [](const Item& item) {
        return std::array{std::bit_cast<std::uint32_t>(item.value), std::bit_cast<std::uint32_t>(item.first),
                          std::bit_cast<std::uint32_t>(item.second)};
    };

    ASSERT_EQ(items.size(), 100U);
    EXPECT_EQ(bits(items[0]), (std::array<std::uint32_t, 3>{0x41d2'acb6, 0xbfce'db15, 0x41e3'2e23}));
    EXPECT_EQ(bits(items[1]), (std::array<std::uint32_t, 3>{0x41c1'2b3a, 0x3ea9'43c1, 0x422e'ae51}));
    EXPECT_EQ(bits(items[99]), (std::array<std::uint32_t, 3>{0x4193'd915, 0x3f97'9e05, 0x418f'26e1}));
}

/// tafla's columns are read in place, as views of the bytes, as FlatBuffers'
/// are, where protobuf's view the message that it decoded them into, which
/// the document is kept with
TEST(Benchmarks, TaflaReadsColumnsInPlace) {
    const auto doc = document(100);
    const auto bytes = Tafla().serialize(DocumentShape{}, doc);
    const auto read = TaflaGen().deserialize(DocumentShape{}, bytes);

    EXPECT_TRUE(read.a.is_borrowed());
    EXPECT_TRUE(lies_within(read.a.span(), bytes_of(bytes)));

    const auto message = Protobuf().serialize(DocumentShape{}, doc);
    const auto decoded = Protobuf().deserialize(DocumentShape{}, bytes_of(message));
    EXPECT_TRUE(decoded.value.a.is_borrowed());
    EXPECT_FALSE(lies_within(decoded.value.a.span(), bytes_of(message)));
    EXPECT_NE(decoded.owner, nullptr);
}

/// Builds every benchmark of the strings suite, which checks each codec's
/// round trip of every shape and that tafla-gen writes the tables that
/// `TableBuilder` writes, and runs each variant once. Each has a variant of
/// every codec but `bit_cast`, and tafla's A/A pair.
TEST(Strings, EveryCodecReadsBackEveryStringAndEveryBenchmarkRuns) {
    const auto workloads = string_workloads();
    const auto all = string_benchmarks(workloads);
    EXPECT_EQ(all.size(), 2 * workloads.size());

    for (const auto& benchmark : all) {
        EXPECT_EQ(benchmark.variants.size(), 6U) << benchmark.name;
        for (const auto& variant : benchmark.variants) {
            variant.loop(1);
        }
    }
}

/// A shape of strings that the TypeScript suite's generator printed: its
/// name, the UTF-8 length of each string, and a hash of their bytes
struct PrintedShape {
    std::string_view name;
    std::size_t bytes;
    std::uint32_t hash;
};

/// Printed by the TypeScript suite's `shape()`, with the seeds of
/// `string_workloads()`
constexpr PrintedShape kTypeScriptShapes[] = {
    {"empty", 0, 0U},
    {"3 chars of ASCII", 3, 1'932'538'938U},
    {"7 chars of ASCII", 7, 761'151'393U},
    {"8 chars of ASCII", 8, 2'912'978'722U},
    {"8 chars, one of 2 bytes", 9, 1'437'720'515U},
    {"16 chars of ASCII", 16, 841'955'873U},
    {"17 chars of ASCII", 17, 1'771'383'885U},
    {"16 chars, two of 2 bytes", 18, 629'651'658U},
    {"15 chars, one of 4 bytes", 18, 210'269'755U},
    {"22 chars of ASCII", 22, 260'621'963U},
    {"23 chars of ASCII", 23, 880'775'692U},
    {"8 chars of 3 bytes", 24, 1'717'679'536U},
    {"32 chars of ASCII", 32, 2'197'417'048U},
    {"33 chars of ASCII", 33, 931'439'320U},
    {"21 chars of 3 bytes", 63, 1'063'028'247U},
    {"64 chars of ASCII", 64, 1'948'179'883U},
    {"32 chars of 2 bytes", 64, 2'385'880'485U},
    {"16 chars of 4 bytes", 64, 3'602'692'366U},
    {"32 chars of 3 bytes", 96, 2'365'967'191U},
    {"256 chars of ASCII", 256, 1'342'101'721U},
    {"255 chars, first of 2 bytes", 256, 1'158'126'873U},
    {"255 chars, last of 2 bytes", 256, 2'803'774'917U},
    {"256 chars of 3 bytes", 768, 726'450'835U},
    {"1,024 chars of ASCII", 1024, 2'674'459'570U},
    {"341 chars of 3 bytes", 1023, 1'500'662'198U},
    {"512 chars of 2 bytes", 1024, 3'629'842'196U},
    {"256 chars of 4 bytes", 1024, 2'910'146'515U},
};

/// Hashes the strings' UTF-8, byte by byte, as the TypeScript script that
/// printed these did with 32-bit integers
std::uint32_t hash_strings(const Strings& strings) {
    std::uint32_t hash = 0;
    for (const auto& string : strings) {
        for (const char byte : string.view()) {
            hash = hash * 31 + static_cast<std::uint8_t>(byte);
        }
    }
    return hash;
}

TEST(StringWorkloads, GeneratesTheTypeScriptStrings) {
    const auto workloads = string_workloads();
    ASSERT_EQ(workloads.size(), std::size(kTypeScriptShapes));

    for (std::size_t index = 0; index < workloads.size(); ++index) {
        const auto& [name, strings] = workloads[index];
        const auto& expected = kTypeScriptShapes[index];

        EXPECT_EQ(name, expected.name);
        for (const auto& string : strings) {
            EXPECT_EQ(string.view().size(), expected.bytes) << name;
        }
        EXPECT_EQ(hash_strings(strings), expected.hash) << name;
    }
    EXPECT_EQ(workloads[3].strings[0].view(), "2I8eEZQc");
}

/// tafla, FlatBuffers and msgpack read strings as views of the bytes, and
/// protobuf as copies that it owns
TEST(Strings, OnlyProtobufCopiesTheStrings) {
    const auto workloads = string_workloads();
    const auto& strings = workloads[18].strings;
    ASSERT_EQ(workloads[18].name, "32 chars of 3 bytes");

    for_each_codec([&strings](const auto& codec) {
        using Codec = std::decay_t<decltype(codec)>;
        if constexpr (Encodes<Codec, StringsShape>) {
            const auto bytes = codec.serialize(StringsShape{}, strings);
            const auto read = codec.deserialize(StringsShape{}, bytes_of(bytes));
            const bool views = Codec::name != Protobuf::name;

            for (const auto& string : read) {
                const auto view = string.view();
                EXPECT_EQ(lies_within(std::span<const char>(view.data(), view.size()), bytes_of(bytes)), views)
                    << Codec::name;
            }
        }
    });
}

/// Builds every benchmark of the suite of lists of strings, which checks that
/// each variant reads back every string and the last, and runs each once
TEST(Lists, EveryVariantReadsBackWhatItWroteAndEveryBenchmarkRuns) {
    const auto shapes = lists_of_strings();
    const auto all = list_benchmarks(shapes);
    EXPECT_EQ(all.size(), 27U);

    for (const auto& benchmark : all) {
        EXPECT_EQ(benchmark.variants.size(), 3U) << benchmark.name;
        for (const auto& variant : benchmark.variants) {
            variant.loop(1);
        }
    }
}

/// Hashes the strings' UTF-8, one after another, as the TypeScript script
/// that printed these did with 32-bit integers
std::uint32_t hash_utf8(const std::vector<std::string>& strings) {
    std::uint32_t hash = 0;
    for (const auto& string : strings) {
        for (const auto byte : string) {
            hash = hash * 31 + static_cast<std::uint8_t>(byte);
        }
    }
    return hash;
}

TEST(Lists, GeneratesTheTypeScriptListsOfStrings) {
    struct Expected {
        const char* name;
        std::size_t count;
        const char* first;
        std::uint32_t hash;
    };
    // The first 8 characters of each list's first string
    const std::vector<Expected> expected{
        {"10 × 16 chars of ASCII", 10, "2FsyeXxp", 772'871'957},
        {"10 × 256 chars of ASCII", 10, "2GYBM2rv", 112'022'847},
        {"10 × 8 chars of 3 bytes", 10, "鑡絞眙蜩榩眳矝愞", 297'373'238},
        {"100 × 16 chars of ASCII", 100, "2N45gJLJ", 4'043'576'274},
        {"100 × 256 chars of ASCII", 100, "2OC9KSUH", 1'275'637'513},
        {"100 × 8 chars of 3 bytes", 100, "鑗蝝姘徃栲鈞甕顽", 2'874'631'186},
        {"10,000 × 16 chars of ASCII", 10'000, "2VGBSOLG", 3'888'143'744},
        {"10,000 × 256 chars of ASCII", 10'000, "2WgxnHUM", 1'626'208'024},
        {"10,000 × 8 chars of 3 bytes", 10'000, "鑶鄷攴臚鷑靆畖鱯", 2'475'471'517},
    };

    const auto shapes = lists_of_strings();
    ASSERT_EQ(shapes.size(), expected.size());
    for (std::size_t index = 0; index < shapes.size(); ++index) {
        const auto& shape = shapes[index];
        const std::string first = expected[index].first;
        EXPECT_EQ(shape.name, expected[index].name);
        EXPECT_EQ(shape.strings.size(), expected[index].count) << shape.name;
        EXPECT_EQ(shape.strings.front().substr(0, first.size()), first) << shape.name;
        EXPECT_EQ(hash_utf8(shape.strings), expected[index].hash) << shape.name;
    }
}

}  // namespace
}  // namespace tafla::benchmarks
