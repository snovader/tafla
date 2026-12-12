using System.Buffers;
using CsCheck;
using Layouts;
using Presence;
using Tafla.Tests.Tables;

namespace Tafla.Tests.Generated;

/// <summary>
/// A generated message's <c>SerializeBorrowed()</c> writes it into the thread's
/// <see cref="TableScratch"/> and lends those bytes, until the thread's next one, and writes one that
/// may take more room than a scratch has into new bytes. Either way it lends the bytes that
/// <c>Serialize()</c> writes, and throws what that throws. <see cref="GeneratedMessageTests"/> checks
/// the same of every message, with strings of characters.
/// </summary>
public class BorrowedTests
{
    /// <summary>
    /// Strings of any UTF-16 code units, lone surrogates among them, which are written as U+FFFD, and
    /// of characters outside the Basic Multilingual Plane, empty too
    /// </summary>
    private static readonly Gen<string> CodeUnits = Gen.Frequency(
            (4, Gen.Char['a', 'z']),
            (1, Gen.Char['\u0080', '߿']),
            (1, Gen.Char['ࠀ', '퟿']),
            (2, Gen.Char['\ud800', '\udfff']),
            (1, Gen.Char['', '￿'])
        )
        .Array[0, 16]
        .Select(units => new string(units));

    /// <summary>A record's fields, each optional one null as often as not, with strings of any code units</summary>
    private static readonly Gen<RecordFields> Records = Gen.Select(
        PresenceTests.Records,
        Gen.Bool,
        CodeUnits,
        CodeUnits,
        (record, named, name, label) => record with { Name = named ? name : null, Label = label }
    );

    /// <summary>An optional string before an array of float64s, which it shifts, a nested table and a vector, and a string after them</summary>
    [Fact]
    public void AMessageOfStringsOfAnyCodeUnitsIsLentAsItIsWrittenIntoNewBytes() =>
        Records.Check(fields => Assert.Equal(fields.Serialize(), fields.SerializeBorrowed().ToArray()));

    /// <summary>
    /// A string's room in a scratch is a count of 4 bytes and 3 bytes a code unit, so strings of
    /// about 21,840 code units take all of a scratch's 64 KiB, and fill them when each takes 3 bytes,
    /// and longer ones are written into new bytes
    /// </summary>
    [Theory]
    [InlineData('a')]
    [InlineData('é')]
    [InlineData('€')]
    [InlineData('\ud800')]
    public void MessagesWithRoomBelowAtAndAboveAScratchsAreLentAsTheyAreWrittenIntoNewBytes(char unit)
    {
        var atMost = (TableScratch.MaxRoom - sizeof(uint)) / 3;
        for (var length = atMost - 12; length <= atMost + 2; length++)
        {
            var text = new string(unit, length);
            ushort[] values = [1, 2, 3];

            // A string before an array, one after fixed fields, which is written whole, and a vector
            // of strings
            var fields = new Uint32OffsetsFields { Id = 7, Name = text, Values = values };
            var label = new FixedFields.LabelFields { Text = text };
            var vectors = Vectors(text[..(length / 2)], "", text[(length / 2)..]);

            Assert.Equal(fields.Serialize(), fields.SerializeBorrowed().ToArray());
            Assert.Equal(label.Serialize(), label.SerializeBorrowed().ToArray());
            Assert.Equal(vectors.Serialize(), vectors.SerializeBorrowed().ToArray());
        }
    }

    /// <summary>
    /// A name of 21,840 code units of 3 bytes ends a table of uint16 offsets a byte before its limit,
    /// and a longer one makes it too long, with room for more than a scratch has
    /// </summary>
    [Theory]
    [InlineData(21_840)]
    [InlineData(21_841)]
    [InlineData(21_843)]
    [InlineData(21_845)]
    [InlineData(30_000)]
    public void AMessageTooLongForUInt16OffsetsIsRejectedAsWhenItIsWrittenIntoNewBytes(int length)
    {
        var fields = new Uint16OffsetsFields { Id = 1, Name = new string('€', length), Values = default };
        if (length == 21_840)
        {
            Assert.Equal(ushort.MaxValue - 1, fields.SerializeBorrowed().Length);
            Assert.Equal(fields.Serialize(), fields.SerializeBorrowed().ToArray());
            return;
        }

        var error = AssertThrowsAlike<BuildException>(() => fields.Serialize(), () => fields.SerializeBorrowed());
        Assert.Equal((BuildErrorKind.TooLong, 2, OffsetType.UInt16), (error.Kind, error.Index, error.OffsetType));
    }

    /// <summary>Messages of uint8 offsets, written whole and field by field</summary>
    [Fact]
    public void AMessageTooLongForUInt8OffsetsIsRejectedAsWhenItIsWrittenIntoNewBytes() =>
        Gen.Select(CodeUnits.Where(name => name.Length > 0), Gen.Int[256, 300])
            .Check(sample =>
            {
                var (name, repeats) = sample;
                var text = string.Concat(Enumerable.Repeat(name, repeats));
                var fields = new Uint8OffsetsSizedVersionedFields { Id = 1, Name = text, Values = default };
                var tagged = new FixedFields.TaggedFields { Id = 1, Position = default, Label = text };

                var error = AssertThrowsAlike<BuildException>(() => fields.Serialize(), () => fields.SerializeBorrowed());
                Assert.Equal(BuildErrorKind.TooLong, error.Kind);
                AssertThrowsAlike<BuildException>(() => tagged.Serialize(), () => tagged.SerializeBorrowed());
            });

    /// <summary>A message that's rejected leaves its scratch to the collector, and the thread's next message is written into another</summary>
    [Fact]
    public void AMessageIsLentAfterOneThatWasRejected()
    {
        var fields = new Uint8OffsetsFields { Id = 1, Name = "tafla", Values = default };
        var expected = fields.Serialize();

        for (var round = 0; round < 3; round++)
        {
            Assert.Throws<BuildException>(() => (fields with { Name = new string('a', 300) }).SerializeBorrowed());
            Assert.Throws<ArgumentNullException>(() => (fields with { Name = null! }).SerializeBorrowed());
            Assert.Equal(expected, fields.SerializeBorrowed().ToArray());
        }
    }

    [Fact]
    public void ANullStringThrowsArgumentNullExceptionAsWhenItIsWrittenIntoNewBytes()
    {
        var record = new RecordFields { Id = 1, Name = "name", Label = null! };
        var label = new FixedFields.LabelFields { Text = null! };
        var vectors = Vectors("name", null!);

        AssertThrowsAlike<ArgumentNullException>(() => record.Serialize(), () => record.SerializeBorrowed());
        AssertThrowsAlike<ArgumentNullException>(() => label.Serialize(), () => label.SerializeBorrowed());
        AssertThrowsAlike<ArgumentNullException>(() => vectors.Serialize(), () => vectors.SerializeBorrowed());
    }

    /// <summary>
    /// A record whose values' memory lends another record when its span is taken, which
    /// <c>SerializeBorrowed()</c> takes while it writes the record: each is written whole, into a
    /// scratch of its own
    /// </summary>
    [Fact]
    public void AMessageLentWhileAnotherIsBeingWrittenLeavesIt() =>
        Gen.Select(Records, Records)
            .Check(sample =>
            {
                var (outer, inner) = sample;
                byte[]? innerBytes = null;
                var values = new WritingMemory([1, 2, 3], () => innerBytes = inner.SerializeBorrowed().ToArray());
                outer = outer with { Values = values.Memory };

                var expected = (outer with { Values = new double[] { 1, 2, 3 } }).Serialize();
                Assert.Equal(expected, outer.SerializeBorrowed().ToArray());
                Assert.Equal(inner.Serialize(), innerBytes);

                // And the next message of the thread, with whichever scratch it kept
                Assert.Equal(inner.Serialize(), inner.SerializeBorrowed().ToArray());
            });

    /// <summary>
    /// The thread's scratch is its own, so messages written into new bytes, with the strings that they
    /// encode into the thread's string scratch, leave the message that it lent as it was
    /// </summary>
    [Fact]
    public void AMessageLentIsLeftAsItWasByMessagesWrittenIntoNewBytes() =>
        Gen.Select(Records, Records)
            .Check(sample =>
            {
                var (lent, other) = sample;
                var expected = lent.Serialize();

                var bytes = lent.SerializeBorrowed();
                other.Serialize();
                other.SerializeInto(new byte[64 * 1024]);

                Assert.Equal(expected, bytes.ToArray());
            });

    /// <summary>Each thread writes its messages into a scratch of its own</summary>
    [Fact]
    public void MessagesLentOnTwoThreadsAtOnceHoldTheirOwnFields()
    {
        const int Rounds = 20_000;
        RecordFields[] fields =
        [
            new() { Id = 1, Name = new string('a', 40), Label = new string('€', 90) },
            new() { Id = 2, Name = new string('é', 70), Label = new string('b', 30) },
        ];
        var expected = fields.Select(value => value.Serialize()).ToArray();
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
                            if (!value.SerializeBorrowed().SequenceEqual(expected[index]))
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

    /// <summary>A message of the vector of strings <paramref name="tags"/>, whose other vectors are empty</summary>
    private static AllTypes.StringVectorsFields Vectors(params string[] tags) =>
        new()
        {
            Id = 7,
            Tags = tags,
            Labels = new AllTypes.LabelsFields { Values = ReadOnlyMemory<string>.Empty },
            Entries = ReadOnlyMemory<AllTypes.EntryFields>.Empty,
        };

    /// <summary>
    /// Checks that both throw a <typeparamref name="TException"/> with the same message, and for a
    /// <see cref="BuildException"/>, the same kind, field, length and offset type, and returns the
    /// second's
    /// </summary>
    private static TException AssertThrowsAlike<TException>(Action owned, Action borrowed)
        where TException : Exception
    {
        var expected = Assert.Throws<TException>(owned);
        var actual = Assert.Throws<TException>(borrowed);

        Assert.Equal(expected.Message, actual.Message);
        if (expected is BuildException build && actual is BuildException other)
        {
            Assert.Equal((build.Kind, build.Index, build.Length, build.OffsetType), (other.Kind, other.Index, other.Length, other.OffsetType));
        }

        return actual;
    }

    /// <summary>Memory of <paramref name="values"/> that calls <paramref name="write"/> each time its span is taken</summary>
    private sealed class WritingMemory(double[] values, Action write) : MemoryManager<double>
    {
        public override Memory<double> Memory => CreateMemory(values.Length);

        public override Span<double> GetSpan()
        {
            write();
            return values;
        }

        public override MemoryHandle Pin(int elementIndex = 0) => throw new NotSupportedException();

        public override void Unpin() { }

        protected override void Dispose(bool disposing) { }
    }
}
