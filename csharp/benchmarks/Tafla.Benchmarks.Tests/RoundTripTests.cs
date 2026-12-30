using Tafla.Benchmarks.Codecs;

namespace Tafla.Benchmarks.Tests;

// Every codec reads back exactly what it wrote, with floats compared by their bits, on every
// workload, and sums column a to the same bits, as the benchmarks check before they time a codec.
[Collection(nameof(Sink))]
public class RoundTripTests
{
    public static TheoryData<string> CodecNames() => [.. EncodingReport.Codecs.Select(codec => codec.Name)];

    [Theory]
    [MemberData(nameof(CodecNames))]
    public void ReadsBackTheRecord(string name)
    {
        if (Codec(name) is not IRecordCodec codec)
        {
            return;
        }

        var record = Workloads.TheRecord;
        Assert.True(codec.DeserializeRecord(codec.SerializeRecord(record)).Same(record));
    }

    [Theory]
    [MemberData(nameof(CodecNames))]
    public void ReadsBackTheDocuments(string name)
    {
        if (Codec(name) is not IDocumentCodec codec)
        {
            return;
        }

        foreach (var rows in Workloads.DocumentRows)
        {
            var document = Workloads.NewDocument(rows);
            var bytes = codec.SerializeDocument(document);

            Assert.True(codec.DeserializeDocument(bytes).Same(document));
            Assert.Equal(Bits(Workloads.SumColumn(document.A)), Bits(codec.SumA(bytes)));
        }
    }

    [Theory]
    [MemberData(nameof(CodecNames))]
    public void ReadsBackTheVectorOfNestedTables(string name)
    {
        if (Codec(name) is not IListCodec codec)
        {
            return;
        }

        var list = Workloads.NewList(Workloads.ListItems);
        Assert.True(codec.DeserializeList(codec.SerializeList(list)).Same(list));
    }

    [Theory]
    [MemberData(nameof(CodecNames))]
    public void ReadsBackTheArrayOfStructs(string name)
    {
        if (Codec(name) is not IStructsCodec codec)
        {
            return;
        }

        var list = Workloads.NewList(Workloads.ListItems);
        Assert.True(codec.DeserializeStructs(codec.SerializeStructs(list)).Same(list));
    }

    [Theory]
    [MemberData(nameof(CodecNames))]
    public void ReadsBackTheFixedSizeRecord(string name)
    {
        if (Codec(name) is not ISampleCodec codec)
        {
            return;
        }

        var sample = Workloads.TheSample;
        Assert.True(codec.DeserializeSample(codec.SerializeSample(sample)).Same(sample));
    }

    [Fact]
    public void TaflaGenWritesTheBuildersBytes()
    {
        var record = Workloads.TheRecord;
        var list = Workloads.NewList(Workloads.ListItems);
        var sample = Workloads.TheSample;
        TaflaCodec builder = default;
        TaflaGenCodec generated = default;

        Assert.Equal(builder.SerializeRecord(record), generated.SerializeRecord(record));
        Assert.Equal(builder.SerializeList(list), generated.SerializeList(list));
        Assert.Equal(builder.SerializeStructs(list), generated.SerializeStructs(list));
        Assert.Equal(builder.SerializeSample(sample), generated.SerializeSample(sample));
        foreach (var rows in Workloads.DocumentRows)
        {
            var document = Workloads.NewDocument(rows);
            Assert.Equal(builder.SerializeDocument(document), generated.SerializeDocument(document));
        }
    }

    /// <summary>
    /// The vector in narrow offset types, which tafla-gen's code alone writes: a table of uint16
    /// offsets, whose items and their pairs have uint8 offsets, of the bytes that builders of those
    /// layouts write, shorter than the vector's in uint32 offsets
    /// </summary>
    [Fact]
    public void TaflaGenReadsBackTheVectorOfNarrowOffsetsAndWritesTheBuildersBytes()
    {
        var list = Workloads.NewList(Workloads.ListItems);
        TaflaGenNarrowCodec generated = default;
        var bytes = generated.SerializeList(list);

        Assert.True(generated.DeserializeList(bytes).Same(list));
        Assert.Equal(Bits(TaflaReads.LastTable.Expected(list)), Bits(TaflaGenReads.NarrowLastTable.Read(bytes)));
        Assert.Equal(Bits(TaflaReads.EveryTable.Expected(list)), Bits(TaflaGenReads.NarrowEveryTable.Read(bytes)));

        var narrow = new TableLayout { OffsetType = OffsetType.UInt8 };
        var items = new NestedTable[list.Items.Length];
        for (var index = 0; index < items.Length; index++)
        {
            var pair = new TableBuilder(2, narrow);
            pair.SetFloat32(list.Items[index].First);
            pair.SetFloat32(list.Items[index].Second);
            var item = new TableBuilder(2, narrow);
            item.SetFloat32(list.Items[index].Value);
            item.SetTable(pair);
            items[index] = item;
        }

        var builder = new TableBuilder(1, new TableLayout { OffsetType = OffsetType.UInt16 });
        builder.SetVector(items);

        Assert.Equal(builder.ToArray(), bytes);
        Assert.True(bytes.Length < default(TaflaGenCodec).SerializeList(list).Length);
    }

    [Fact]
    public void TheVectorOfNarrowOffsetsFollowsTheVectorInEachGroup()
    {
        var names = Comparison.All().Select(benchmark => (benchmark.Group, benchmark.Name)).ToList();

        foreach (var (group, operations) in new[]
        {
            (Comparison.Codecs, new[] { "serialize", "deserialize" }),
            (Comparison.Reads, ["read the last item", "sum every item"]),
        })
        {
            var last = names.IndexOf((group, $"vector of 100 nested tables: {operations[^1]}"));
            Assert.Equal(
                operations.Select(operation => (group, $"vector of 100 nested tables, narrow offsets: {operation}")),
                names.Skip(last + 1).Take(operations.Length)
            );
        }

        var rows = Comparison.All().Where(benchmark => benchmark.Name.StartsWith("vector of 100 nested tables, narrow offsets", StringComparison.Ordinal));
        Assert.All(rows, row => Assert.Equal(["tafla-gen", "tafla-gen A/A"], row.Variants.Select(variant => variant.Name)));
    }

    /// <summary>
    /// The vectors of series, which tafla-gen's code alone writes: 100 tables of 81 bytes, which
    /// follow one another in 8,508 bytes, and are each padded to a multiple of 8 from the table's
    /// start in the aligned vector's 9,201, the last one excepted. Both read back the series and sum
    /// their arrays to 79,900 and the last one's to 1,591, and hold the bytes that a builder writes.
    /// </summary>
    [Fact]
    public void TaflaGenReadsBackTheVectorsOfSeriesAndWritesTheBuildersBytes()
    {
        var list = Workloads.NewSeriesList(Workloads.ListItems);
        var bytes = default(TaflaGenSeriesCodec).SerializeSeries(list);
        var aligned = default(TaflaGenAlignedSeriesCodec).SerializeSeries(list);

        Assert.Equal((8_508, 9_201), (bytes.Length, aligned.Length));
        Assert.True(default(TaflaGenSeriesCodec).DeserializeSeries(bytes).Same(list));
        Assert.True(default(TaflaGenAlignedSeriesCodec).DeserializeSeries(aligned).Same(list));

        Assert.Equal(Bits(1_591), Bits(TaflaGenReads.LastSeries.Expected(list)));
        Assert.Equal(Bits(79_900), Bits(TaflaGenReads.EverySeries.Expected(list)));
        Assert.Equal(Bits(1_591), Bits(TaflaGenReads.LastSeries.Read(bytes)));
        Assert.Equal(Bits(79_900), Bits(TaflaGenReads.EverySeries.Read(bytes)));
        Assert.Equal(Bits(1_591), Bits(TaflaGenReads.AlignedLastSeries.Read(aligned)));
        Assert.Equal(Bits(79_900), Bits(TaflaGenReads.AlignedEverySeries.Read(aligned)));

        var items = new NestedTable[list.Series.Length];
        for (var index = 0; index < items.Length; index++)
        {
            var item = new TableBuilder(2);
            item.SetFloat64Array(list.Series[index].Values);
            item.SetUInt8(list.Series[index].Id);
            items[index] = item;
        }

        var builder = new TableBuilder(1);
        builder.SetVector(items);
        Assert.Equal(builder.ToArray(), bytes);

        var alignedBuilder = new TableBuilder(1);
        alignedBuilder.SetVector(items, alignment: 8);
        Assert.Equal(alignedBuilder.ToArray(), aligned);

        // Every item of the aligned vector starts at a multiple of 8 from the table's start
        var reader = new TableReader(aligned);
        var vector = reader.GetVector(reader.RootOffset(0));
        for (var index = 0; index < vector.Count; index++)
        {
            Assert.True(aligned.AsSpan().Overlaps(vector.Get(index), out var start));
            Assert.Equal(0, start % 8);
        }
    }

    [Fact]
    public void TheVectorsOfSeriesFollowTheVectorOfNarrowOffsetsInEachGroup()
    {
        var names = Comparison.All().Select(benchmark => (benchmark.Group, benchmark.Name)).ToList();

        foreach (var (group, after, operations) in new[]
        {
            (Comparison.Codecs, "deserialize", new[] { "serialize", "deserialize" }),
            (Comparison.Reads, "sum every item", ["read the last item's array", "sum every item's array"]),
        })
        {
            var last = names.IndexOf((group, $"vector of 100 nested tables, narrow offsets: {after}"));
            string[] vectors = ["vector of 100 series", "vector of 100 series, aligned"];
            Assert.Equal(
                vectors.SelectMany(vector => operations.Select(operation => (group, $"{vector}: {operation}"))),
                names.Skip(last + 1).Take(2 * operations.Length)
            );
        }

        var rows = Comparison.All().Where(benchmark => benchmark.Name.StartsWith("vector of 100 series", StringComparison.Ordinal));
        Assert.All(rows, row => Assert.Equal(["tafla-gen", "tafla-gen A/A"], row.Variants.Select(variant => variant.Name)));
    }

    [Fact]
    public void TaflaGenWritesIntoReusedBytes()
    {
        var document = Workloads.NewDocument(100);
        var expected = default(TaflaCodec).SerializeDocument(document);

        // Longer than the document, and not zeroed, so that the write must cover every byte it owns
        var reused = new byte[expected.Length + 8];
        reused.AsSpan().Fill(0xff);
        var length = default(TaflaGenCodec).SerializeDocumentInto(document, reused);

        Assert.Equal(expected.Length, length);
        Assert.Equal(expected, reused.AsSpan(0, length).ToArray());
        Assert.All(reused.AsSpan(length).ToArray(), value => Assert.Equal(0xff, value));
    }

    [Fact]
    public void EveryBenchmarkChecksWhatItsVariantsStore()
    {
        // Each variant's call once, and its check of what the call stored, as the program runs them
        // before timing, of the comparison, of the strings and of the lists of strings
        var suites = Comparison.All().Concat(StringTables.All()).Concat(StringLists.All());
        foreach (var benchmark in suites)
        {
            Comparison.Check(benchmark);
        }
    }

    [Fact]
    public void ChecksFailForWrongResults()
    {
        var benchmark = Comparison.All().First(benchmark => benchmark.Name == "record: deserialize");
        var variant = benchmark.Variants[0];

        Sink.Clear();
        variant.Loop(1);
        Sink.Record = Sink.Record! with { X = -Sink.Record.X };

        Assert.False(variant.Check());
    }

    [Fact]
    public void NestedWritesEndTheComparisonWithInPlaceFirst()
    {
        var all = Comparison.All();
        var writes = all.Where(benchmark => benchmark.Group == Comparison.Writes);

        Assert.Equal(
            [
                ("nested writes: document of 100 rows", "in place, in place A/A, separate builders"),
                ("nested writes: document of 100,000 rows", "in place, in place A/A, separate builders"),
                ("nested writes: vector of 100 nested tables", "in place, in place A/A, separate builders, in place with state"),
            ],
            writes.Select(benchmark => (benchmark.Name, string.Join(", ", benchmark.Variants.Select(variant => variant.Name))))
        );
        Assert.Equal(Comparison.Writes, all[^1].Group);
    }

    [Fact]
    public void ChecksOfNestedWritesFailForOtherBytes()
    {
        var benchmark = Comparison.All().First(benchmark => benchmark.Name == "nested writes: vector of 100 nested tables");
        foreach (var variant in benchmark.Variants)
        {
            Sink.Clear();
            variant.Loop(1);
            Sink.Bytes![^1] ^= 1;

            Assert.False(variant.Check());
        }
    }

    [Fact]
    public void ChecksOfListsOfStringsFailForWrongResults()
    {
        var benchmark = StringLists.All().First(benchmark => benchmark.Name == "10 × 16 chars of ASCII: deserialize");
        var variant = benchmark.Variants[0];

        Sink.Clear();
        variant.Loop(1);
        Sink.Strings![^1] = "";

        Assert.False(variant.Check());
    }

    private static ICodec Codec(string name) => EncodingReport.Codecs.Single(codec => codec.Name == name);

    private static ulong Bits(double value) => BitConverter.DoubleToUInt64Bits(value);
}
