using System.Buffers;
using System.Runtime.ExceptionServices;
using CsCheck;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.EncodedStringsTests;
using static Tafla.Tests.Generated.Values;

namespace Tafla.Tests.Generated;

/// <summary>
/// A generated message's <c>Serialize()</c> encodes its vectors of strings, its own and those of its
/// nested tables and vectors' items, into the thread's <see cref="StringScratch"/> with a
/// <see cref="StringCursor"/>, as it sizes the message, while the most that they take fits there, and
/// counts the first that doesn't and every vector after it. Either way it writes the bytes that
/// <see cref="TableBuilder"/> writes of the same fields, which <c>SerializeInto()</c> writes too,
/// after counting every string, and throws what that throws.
/// </summary>
public class NestedStringsTests
{
    /// <summary>The most room that the cursor's vectors have when the message has no strings of its own</summary>
    private const int MaxRoom = StringScratch.MaxRoom;

    private static readonly string[] Alias = ["alias"];
    private static readonly string[] Label = ["label"];

    private static readonly Gen<ReadOnlyMemory<string>> CodeUnitLists = ArraysOf(CodeUnits, 6);

    private static readonly Gen<AllTypes.EntryFields> Entries = Gen.Select(
        CodeUnits,
        CodeUnitLists,
        (key, aliases) => new AllTypes.EntryFields { Key = key, Aliases = aliases }
    );

    /// <summary>A vector of strings, a nested table of one, and a vector of tables of a string and a vector of strings, of any code units</summary>
    private static readonly Gen<AllTypes.StringVectorsFields> StringVectors = Gen.Select(
        UInt32s,
        CodeUnitLists,
        CodeUnitLists,
        ArraysOf(Entries, 4),
        (id, tags, labels, entries) => new AllTypes.StringVectorsFields
        {
            Id = id,
            Tags = tags,
            Labels = new() { Values = labels },
            Entries = entries,
        }
    );

    [Fact]
    public void VectorsOfStringsAndTablesOfStringsOfAnyCodeUnitsAreWrittenAsTableBuilderWritesThem() =>
        StringVectors.Check(fields =>
        {
            var expected = StringVectorsTests.Describe(fields).Bytes();

            Assert.Equal(expected, fields.Serialize());
            Assert.Equal(expected, SerializedInto(fields.SerializeInto));
        });

    /// <summary>A vector of strings in a message of uint16 offsets, whose count and ends are of 2 bytes</summary>
    [Fact]
    public void AVectorOfStringsOfUInt16OffsetsIsWrittenAsTableBuilderWritesIt() =>
        Gen.Select(CodeUnitLists, UInt8s)
            .Check(sample =>
            {
                var (names, count) = sample;
                var fields = new AllTypes.NarrowStringVectorsFields { Names = names, Count = count };
                var expected = StringVectorsTests.Describe(fields).Bytes();

                Assert.Equal(expected, fields.Serialize());
                Assert.Equal(expected, SerializedInto(fields.SerializeInto));
            });

    /// <summary>
    /// Vectors of strings whose room, 3 bytes a code unit, lies around what a scratch has left after
    /// two vectors before them, which are encoded when it fits and counted when it doesn't, and those
    /// whose UTF-8 does, which are counted, though their UTF-8 would fit
    /// </summary>
    [Theory]
    [InlineData('a')]
    [InlineData('é')]
    [InlineData('€')]
    [InlineData('\ud800')]
    public void VectorsOfStringsAroundAScratchsRoomAreWrittenAsWhenTheyAreCounted(char unit)
    {
        var bytes = Utf8Bytes(unit);
        string[] labels = [.. Enumerable.Range(0, 8).Select(index => new string(unit, index))];

        // The tag "first" and its count and end, and the labels' 28 code units, their count and 8 ends,
        // before the aliases: the entry's key is counted
        var before = 2 * sizeof(uint) + 5 + 9 * sizeof(uint) + 28 * bytes;
        foreach (var strings in new[] { 1, 4 })
        {
            var left = MaxRoom - before - (strings + 1) * sizeof(uint);
            foreach (var units in new[] { left / 3, left / bytes, left })
            {
                for (var total = units - 2; total <= units + 2; total++)
                {
                    var tags = Enumerable.Range(0, strings)
                        .Select(index => new string(unit, total / strings + (index < total % strings ? 1 : 0)))
                        .ToArray();
                    var fields = new AllTypes.StringVectorsFields
                    {
                        Id = 1,
                        Tags = new[] { "first" },
                        Labels = new() { Values = labels },
                        Entries = new[] { new AllTypes.EntryFields { Key = "key", Aliases = tags } },
                    };

                    var expected = StringVectorsTests.Describe(fields).Bytes();
                    Assert.Equal(expected, fields.Serialize());
                    Assert.Equal(expected, SerializedInto(fields.SerializeInto));
                }
            }
        }
    }

    /// <summary>
    /// A vector of tables whose vectors of strings take more than a scratch has: those before the first
    /// that doesn't fit are copied from the scratch, and the others are encoded into the table, after
    /// vectors of every length that lead to the first in a different item
    /// </summary>
    [Fact]
    public void TablesWhoseStringsOverflowAScratchAreWrittenAsTableBuilderWritesThem() =>
        Gen.Select(Gen.Int[1, 3_000], Gen.Int[0, 3], Gen.Char['a', 'ɏ'])
            .Sample(sample =>
            {
                var (length, extra, unit) = sample;
                var count = MaxRoom / (3 * length) + extra + 1;
                var entries = Enumerable.Range(0, Math.Min(count, 2_000))
                    .Select(index => new AllTypes.EntryFields
                    {
                        Key = "key",
                        Aliases = index % 5 == 0 ? Alias : new[] { new string(unit, length + index % 3) },
                    })
                    .ToArray();
                var fields = new AllTypes.StringVectorsFields
                {
                    Id = 2,
                    Tags = ReadOnlyMemory<string>.Empty,
                    Labels = new() { Values = Label },
                    Entries = entries,
                };

                Assert.Equal(StringVectorsTests.Describe(fields).Bytes(), fields.Serialize());
            }, iter: 40);

    /// <summary>
    /// On a thread of its own, which has no scratch yet, a message whose vectors of strings double a
    /// scratch several times keeps the vectors encoded before each doubling
    /// </summary>
    [Fact]
    public void VectorsEncodedBeforeTheScratchIsDoubledAreKept()
    {
        var vectors = new AllTypes.StringVectorsFields
        {
            Id = 3,
            Tags = new[] { new string('b', 700), new string('é', 900) },
            Labels = new() { Values = new[] { new string('c', 2_000) } },
            Entries = new[] { new AllTypes.EntryFields { Key = new string('d', 4_000), Aliases = new[] { new string('€', 3_000) } } },
        };

        Assert.Equal(StringVectorsTests.Describe(vectors).Bytes(), OnAThreadOfItsOwn(() => vectors.Serialize()));
    }

    /// <summary>
    /// A cursor that continues the scratch after a message's own strings, as tafla-gen's code of a
    /// message that has both continues it, writes what counting every string writes, on a thread of
    /// its own, whose scratch it doubles and keeps the strings before each doubling, and on this one
    /// </summary>
    [Fact]
    public void ACursorContinuesTheScratchAfterAMessagesOwnStrings()
    {
        string title = new('€', 300);
        string[] tags = [new string('b', 700), new string('é', 900)];
        string[] more = [new string('c', 2_000), new string('€', 3_000)];

        Assert.Equal(Counted(title, tags, more), OnAThreadOfItsOwn(() => Continued(title, tags, more)));

        Gen.Select(CodeUnits, CodeUnitLists, CodeUnitLists)
            .Check(sample =>
            {
                var (sampleTitle, sampleTags, sampleMore) = sample;
                Assert.Equal(
                    Counted(sampleTitle, sampleTags.Span, sampleMore.Span),
                    Continued(sampleTitle, sampleTags.Span, sampleMore.Span)
                );
            });
    }

    /// <summary>
    /// Names of the most code units of 3 bytes that a table of uint16 offsets holds, 21,842 in one name
    /// and 21,840 in three, and one more, which make it too long, as when they're counted, though their
    /// room fits in a scratch and they're encoded there, and names of 30,000, which are counted
    /// </summary>
    [Theory]
    [InlineData(1, 21_842, false)]
    [InlineData(1, 21_843, true)]
    [InlineData(3, 21_840, false)]
    [InlineData(3, 21_841, true)]
    [InlineData(2, 30_000, true)]
    public void AVectorTooLongForUInt16OffsetsIsRejectedAsWhenItIsCounted(int strings, int units, bool tooLong)
    {
        var names = Enumerable.Range(0, strings)
            .Select(index => new string('€', units / strings + (index < units % strings ? 1 : 0)))
            .ToArray();
        var fields = new AllTypes.NarrowStringVectorsFields { Names = names, Count = 1 };
        if (!tooLong)
        {
            Assert.Equal(SerializedInto(fields.SerializeInto), fields.Serialize());
            return;
        }

        var error = AssertThrowsAlike<BuildException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
        Assert.Equal((BuildErrorKind.TooLong, OffsetType.UInt16), (error.Kind, error.OffsetType));
    }

    [Fact]
    public void ANullStringThrowsArgumentNullExceptionAsWhenItIsCounted()
    {
        AllTypes.StringVectorsFields[] messages =
        [
            Vectors(tags: ["a", null!], labels: [], key: "key"),
            Vectors(tags: [], labels: [null!], key: "key"),
            Vectors(tags: [], labels: [], key: null!),
        ];

        foreach (var fields in messages)
        {
            AssertThrowsAlike<ArgumentNullException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
            Assert.Equal(StringVectorsTests.Describe(Vectors(["a"], [], "key")).Bytes(), Vectors(["a"], [], "key").Serialize());
        }

        static AllTypes.StringVectorsFields Vectors(string[] tags, string[] labels, string key) => new()
        {
            Id = 4,
            Tags = tags,
            Labels = new() { Values = labels },
            Entries = new[] { new AllTypes.EntryFields { Key = key, Aliases = ReadOnlyMemory<string>.Empty } },
        };
    }

    /// <summary>
    /// A message whose tags' memory writes another message each time its span is taken, as the sizer
    /// adds them and as the writer writes them, between the strings that the cursor encodes and those
    /// that it copies: each message holds its own strings
    /// </summary>
    [Fact]
    public void AMessageWrittenWhileAnotherIsBeingWrittenLeavesItsStrings() =>
        Gen.Select(StringVectors, StringVectors)
            .Check(sample =>
            {
                var (outer, inner) = sample;
                var innerWrites = new List<byte[]>();
                var tags = outer.Tags.ToArray();
                var writing = new WritingMemory<string>(tags, () => innerWrites.Add(inner.Serialize()));

                var expected = StringVectorsTests.Describe(outer).Bytes();
                Assert.Equal(expected, (outer with { Tags = writing.Memory }).Serialize());

                var innerExpected = StringVectorsTests.Describe(inner).Bytes();
                Assert.NotEmpty(innerWrites);
                Assert.All(innerWrites, written => Assert.Equal(innerExpected, written));
                Assert.Equal(innerExpected, inner.Serialize());
            });

    /// <summary>Each thread encodes its strings into a scratch of its own</summary>
    [Fact]
    public void MessagesWrittenOnTwoThreadsAtOnceHoldTheirOwnStrings()
    {
        const int Rounds = 5_000;
        AllTypes.StringVectorsFields[] fields =
        [
            new()
            {
                Id = 1,
                Tags = new[] { new string('a', 40), new string('€', 90) },
                Labels = new() { Values = new[] { "one" } },
                Entries = new[] { new AllTypes.EntryFields { Key = new string('é', 70), Aliases = new[] { "x" } } },
            },
            new()
            {
                Id = 2,
                Tags = new[] { new string('b', 30) },
                Labels = new() { Values = new[] { new string('c', 300), "two" } },
                Entries = new[] { new AllTypes.EntryFields { Key = "key", Aliases = new[] { new string('d', 50), "y" } } },
            },
        ];
        var expected = fields.Select(value => StringVectorsTests.Describe(value).Bytes()).ToArray();
        var differing = new int[fields.Length];

        using var start = new Barrier(fields.Length);
        var threads = fields
            .Select(
                (value, index) =>
                    new Thread(() =>
                    {
                        start.SignalAndWait();
                        for (var round = 0; round < Rounds; round++)
                        {
                            if (!value.Serialize().AsSpan().SequenceEqual(expected[index]))
                            {
                                differing[index]++;
                            }
                        }
                    })
            )
            .ToArray();

        foreach (var thread in threads)
        {
            thread.Start();
        }

        foreach (var thread in threads)
        {
            thread.Join();
        }

        Assert.All(differing, count => Assert.Equal(0, count));
    }

    /// <summary>
    /// Returns what <paramref name="write"/> returns on a new thread, which has no scratch yet, and
    /// throws what it throws there
    /// </summary>
    private static byte[] OnAThreadOfItsOwn(Func<byte[]> write)
    {
        byte[]? written = null;
        ExceptionDispatchInfo? error = null;
        var thread = new Thread(() =>
        {
            try
            {
                written = write();
            }
            catch (Exception exception)
            {
                error = ExceptionDispatchInfo.Capture(exception);
            }
        });
        thread.Start();
        thread.Join();

        error?.Throw();
        return written!;
    }

    /// <summary>
    /// A table of <paramref name="title"/>, encoded into the scratch, then <paramref name="tags"/> and a
    /// nested table of <paramref name="more"/>, which a cursor encodes after it
    /// </summary>
    private static byte[] Continued(string title, ReadOnlySpan<string> tags, ReadOnlySpan<string> more)
    {
        var scratch = StringScratch.Rent(StringScratch.Room(title, OffsetType.UInt32));
        var end = scratch.Encode(0, title, OffsetType.UInt32);
        var strings = new StringCursor(scratch, end);

        var sizer = new TableSizer(3);
        sizer.AddEncodedStrings(end);
        strings.AddStringVector(ref sizer, tags, OffsetType.UInt32);
        sizer.AddTable(alignment: 1);
        var parent = sizer.StartTable(1);
        strings.AddStringVector(ref sizer, more, OffsetType.UInt32);
        sizer.EndTable(parent);

        var writer = sizer.CreateWriter();
        strings.Rewind();
        writer.SetEncodedStrings(0, count: 1, scratch.Encoded(0, end));
        strings.SetStringVector(ref writer, 1, tags, OffsetType.UInt32);
        writer.SetTable(2, alignment: 1);
        var table = writer.StartTable(1);
        strings.SetStringVector(ref writer, 0, more, OffsetType.UInt32);
        writer.EndTable(table);
        strings.Return();

        return writer.Bytes;
    }

    /// <summary>The table of <see cref="Continued"/>, with every string counted</summary>
    private static byte[] Counted(string title, ReadOnlySpan<string> tags, ReadOnlySpan<string> more)
    {
        var sizer = new TableSizer(3);
        sizer.AddString(title);
        sizer.AddStringVector(tags);
        sizer.AddTable(alignment: 1);
        var parent = sizer.StartTable(1);
        sizer.AddStringVector(more);
        sizer.EndTable(parent);

        var writer = sizer.CreateWriter();
        writer.SetString(0, title);
        writer.SetStringVector(1, tags);
        writer.SetTable(2, alignment: 1);
        var table = writer.StartTable(1);
        writer.SetStringVector(0, more);
        writer.EndTable(table);

        return writer.Bytes;
    }

    /// <summary>The bytes of <paramref name="unit"/>'s UTF-8, of U+FFFD for a lone surrogate</summary>
    private static int Utf8Bytes(char unit) => unit < 0x80 ? 1 : unit < 0x800 ? 2 : 3;

    /// <summary>Memory of <paramref name="values"/> that calls <paramref name="write"/> each time its span is taken</summary>
    private sealed class WritingMemory<T>(T[] values, Action write) : MemoryManager<T>
    {
        public override Memory<T> Memory => CreateMemory(values.Length);

        public override Span<T> GetSpan()
        {
            write();
            return values;
        }

        public override MemoryHandle Pin(int elementIndex = 0) => throw new NotSupportedException();

        public override void Unpin() { }

        protected override void Dispose(bool disposing) { }
    }
}
