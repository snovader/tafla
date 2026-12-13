using System.Buffers;
using Tafla.Benchmarks.Codecs;

namespace Tafla.Benchmarks.Tests;

// Every codec reads back exactly what it wrote, with floats compared by their bits, on every
// workload, and sums column a to the same bits, as the benchmarks check before they time a codec.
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

    /// <summary>
    /// tafla-gen lends the record and the documents from the thread's scratch, as it writes them into
    /// new bytes, and writes the document of 100,000 rows, which may take more than a scratch's room,
    /// into new bytes
    /// </summary>
    [Fact]
    public void TaflaGenLendsTheBytesThatItWritesIntoNewBytes()
    {
        var codec = default(TaflaGenCodec);
        var record = Workloads.TheRecord;
        Assert.Equal(codec.SerializeRecord(record), codec.SerializeRecordBorrowed(record).ToArray());

        foreach (var rows in Workloads.DocumentRows)
        {
            var document = Workloads.NewDocument(rows);
            Assert.Equal(codec.SerializeDocument(document), codec.SerializeDocumentBorrowed(document).ToArray());
        }
    }

    /// <summary>
    /// tafla-gen writes the record and the documents into a buffer writer's memory as it writes them
    /// into new bytes, the document of 100,000 rows too, after what the buffer writer holds
    /// </summary>
    [Fact]
    public void TaflaGenWritesIntoABufferWriterTheBytesThatItWritesIntoNewBytes()
    {
        var codec = default(TaflaGenCodec);
        var bufferWriter = new ArrayBufferWriter<byte>();
        var record = Workloads.TheRecord;
        List<byte> expected = [.. codec.SerializeRecord(record)];
        Assert.Equal(expected.Count, codec.SerializeRecordTo(record, bufferWriter));

        foreach (var rows in Workloads.DocumentRows)
        {
            var document = codec.SerializeDocument(Workloads.NewDocument(rows));
            Assert.Equal(document.Length, codec.SerializeDocumentTo(Workloads.NewDocument(rows), bufferWriter));
            expected.AddRange(document);
        }

        Assert.Equal(expected, bufferWriter.WrittenSpan.ToArray());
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
        // before timing, of the comparison, of the strings, of the lists of strings and of the nested
        // builders, whose every way of writing a shape must write the bytes of its builders
        var suites = Comparison.All().Concat(StringTables.All()).Concat(StringLists.All()).Concat(Builders.All(includeLong: true));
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

    /// <summary>
    /// A variant that writes into a buffer writer that it keeps checks it as often as it's asked, and
    /// keeps it only between the harness's preparing and releasing it, so that the check fails once it's
    /// let go
    /// </summary>
    [Fact]
    public void ChecksOfABufferWriterAreRepeatableUntilItIsLetGo()
    {
        var benchmark = Comparison.All().First(benchmark => benchmark.Name == "record: borrowed");
        var variant = benchmark.Variants.Single(variant => variant.Name.EndsWith(" buffer writer", StringComparison.Ordinal));
        Assert.All(benchmark.Variants.Where(other => other != variant), other => Assert.Null(other.Memory));

        variant.Loop(1);
        Assert.True(variant.Check());
        Assert.True(variant.Check());

        variant.Memory!.Release();
        Assert.False(variant.Check());

        variant.Memory.Prepare();
        Assert.True(variant.Check());
        variant.Memory.Release();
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

    [Fact]
    public void ChecksOfNestedBuildersFailForOtherBytes()
    {
        var benchmark = Builders.All(includeLong: false).First(benchmark => benchmark.Name == "chain of 10 tables in place");
        var variant = benchmark.Variants[0];

        Sink.Clear();
        variant.Loop(1);
        Sink.Bytes![^1] ^= 1;

        Assert.False(variant.Check());
    }

    private static ICodec Codec(string name) => EncodingReport.Codecs.Single(codec => codec.Name == name);

    private static ulong Bits(double value) => BitConverter.DoubleToUInt64Bits(value);
}
