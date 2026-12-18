using System.Buffers;
using CsCheck;
using Layouts;
using Presence;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.GeneratedDescriptions;
using static Tafla.Tests.Generated.Values;

namespace Tafla.Tests.Generated;

/// <summary>
/// A generated message's <c>Serialize()</c> encodes its own strings once, into the thread's
/// <see cref="StringScratch"/>, and counts those that may take more room than a scratch has. Either
/// way it writes the bytes that <see cref="TableBuilder"/> writes of the same fields, which
/// <c>SerializeInto()</c> writes too, after counting every string, and throws what that throws.
/// <see cref="GeneratedMessageTests"/> checks the same of every message, with strings of characters.
/// </summary>
public class EncodedStringsTests
{
    private static readonly Layout RecordLayout = new(Sized: true, Versioned: true, OffsetType.UInt32);
    private static readonly Layout TaggedLayout = new(Sized: true, Versioned: true, OffsetType.UInt8);
    private static readonly Layout Uint16Layout = new(Sized: true, Versioned: false, OffsetType.UInt16);

    /// <summary>
    /// Strings of any UTF-16 code units, lone surrogates among them, which are written as U+FFFD, and
    /// of characters outside the Basic Multilingual Plane, empty too
    /// </summary>
    internal static readonly Gen<string> CodeUnits = Gen.Frequency(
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
    public void AMessageOfStringsOfAnyCodeUnitsIsWrittenAsTableBuilderWritesIt() =>
        Records.Check(fields =>
        {
            var expected = PresenceTests.Describe(fields).Bytes();

            Assert.Equal(expected, fields.Serialize());
            Assert.Equal(expected, SerializedInto(fields.SerializeInto));
        });

    /// <summary>uint16 offsets after the table's length, whose strings' counts are of 2 bytes, before an array of uint16s</summary>
    [Fact]
    public void AMessageOfUInt16OffsetsIsWrittenAsTableBuilderWritesIt() =>
        Gen.Select(UInt32s, CodeUnits, ArraysOf(UInt16s, 4))
            .Check(sample =>
            {
                var (id, name, values) = sample;
                var fields = new Uint16OffsetsSizedFields { Id = id, Name = name, Values = values };
                var expected = Message(Uint16Layout, Of(id), Of(name), Of(values.Span)).Bytes();

                Assert.Equal(expected, fields.Serialize());
                Assert.Equal(expected, SerializedInto(fields.SerializeInto));
            });

    /// <summary>
    /// A message of fixed fields and a string after them, which is written whole, in uint8 offsets
    /// after its length and version: within its 255 bytes it's what TableBuilder writes, and past
    /// them it's rejected as its <c>SerializeInto()</c> rejects it
    /// </summary>
    [Fact]
    public void AMessageWrittenWholeIsWrittenAsTableBuilderWritesItOrRejectedAsWhenItsStringIsCounted() =>
        Gen.Select(UInt32s, Float32s, CodeUnits, Gen.Int[0, 20])
            .Check(sample =>
            {
                var (id, x, label, repeats) = sample;
                var position = new FixedFields.Vec2 { X = x, Y = -x };
                var fields = new FixedFields.TaggedFields { Id = id, Position = position, Label = string.Concat(Enumerable.Repeat(label, repeats)) };
                var description = Message(
                    TaggedLayout,
                    FixedFields.Tagged.FormatVersion,
                    Of(id),
                    Struct(Of(position.X), Of(position.Y)),
                    Of(fields.Label)
                );

                byte[] expected;
                try
                {
                    expected = description.Bytes();
                }
                catch (BuildException)
                {
                    AssertThrowsAlike<BuildException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
                    return;
                }

                Assert.Equal(expected, fields.Serialize());
                Assert.Equal(expected, SerializedInto(fields.SerializeInto));
            });

    /// <summary>
    /// A name of each length from 0 to 8 shifts the padding of the float64s after it by every number
    /// of bytes from 0 to 7
    /// </summary>
    [Fact]
    public void AStringShiftsThePaddingOfTheArrayAfterIt()
    {
        var paddings = new HashSet<int>();
        for (var length = 0; length <= 8; length++)
        {
            double[] values = [1.5, -2.5];
            var fields = new RecordFields { Id = 1, Name = new string('n', length), Values = values, Label = "label" };
            var bytes = fields.Serialize();

            Assert.Equal(PresenceTests.Describe(fields).Bytes(), bytes);
            Assert.Equal(values, new Presence.Record(bytes).Values.ToArray());

            // The values' count follows the name's bytes and the padding
            var reader = new TableReader(bytes, RecordLayout.ToTableLayout());
            paddings.Add(reader.RootOffset(2) - (reader.RootOffset(1) + sizeof(uint) + length));
        }

        Assert.Equal(Enumerable.Range(0, 8), paddings.Order());
    }

    /// <summary>
    /// A name's room in a scratch is its count's 4 bytes and 3 bytes a code unit, so one of 21,844
    /// code units takes all of a scratch's 64 KiB, and fills them when each takes 3 bytes, and a
    /// longer one is counted
    /// </summary>
    [Theory]
    [InlineData('a')]
    [InlineData('é')]
    [InlineData('€')]
    [InlineData('\ud800')]
    public void StringsWithRoomBelowAtAndAboveAScratchsAreWrittenAsWhenTheyAreCounted(char unit)
    {
        var atMost = (StringScratch.MaxRoom - sizeof(uint)) / 3;
        Assert.Equal(StringScratch.MaxRoom, StringScratch.Room(new string(unit, atMost), OffsetType.UInt32));

        for (var length = atMost - 2; length <= atMost + 2; length++)
        {
            var text = new string(unit, length);
            ushort[] values = [1, 2, 3];

            // A string before an array, and one after fixed fields, which is written whole
            var fields = new Uint32OffsetsSizedFields { Id = 7, Name = text, Values = values };
            var label = new FixedFields.LabelFields { Text = text };

            Assert.Equal(SerializedInto(fields.SerializeInto), fields.Serialize());
            Assert.Equal(SerializedInto(label.SerializeInto), label.Serialize());
            Assert.Equal(unit == '\ud800' ? new string('�', length) : text, new Uint32OffsetsSized(fields.Serialize()).Name);
        }
    }

    /// <summary>
    /// A name of 21,839 code units of 3 bytes ends a table of uint16 offsets after its length a byte
    /// before its limit, and a longer one makes it too long: one of up to 21,844, which a scratch has
    /// room for, as one with more room than a scratch has, which is counted
    /// </summary>
    [Theory]
    [InlineData(21_839, false)]
    [InlineData(21_840, true)]
    [InlineData(21_844, true)]
    [InlineData(21_845, true)]
    [InlineData(30_000, true)]
    public void AMessageTooLongForUInt16OffsetsIsRejectedAsWhenItsStringsAreCounted(int length, bool tooLong)
    {
        var fields = new Uint16OffsetsSizedFields { Id = 1, Name = new string('€', length), Values = default };
        Assert.Equal(length <= 21_844, StringScratch.Room(fields.Name, OffsetType.UInt16) <= StringScratch.MaxRoom);
        if (!tooLong)
        {
            Assert.Equal(ushort.MaxValue - 1, fields.Serialize().Length);
            Assert.Equal(SerializedInto(fields.SerializeInto), fields.Serialize());
            return;
        }

        var error = AssertThrowsAlike<BuildException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
        Assert.Equal((BuildErrorKind.TooLong, 2, OffsetType.UInt16), (error.Kind, error.Index, error.OffsetType));
        Assert.True(error.Length > ushort.MaxValue);
    }

    [Fact]
    public void AMessageTooLongForUInt8OffsetsIsRejectedAsWhenItsStringsAreCounted() =>
        Gen.Select(CodeUnits.Where(name => name.Length > 0), Gen.Int[256, 300])
            .Check(sample =>
            {
                var (name, repeats) = sample;
                var fields = new Uint8OffsetsVersionedFields { Id = 1, Name = string.Concat(Enumerable.Repeat(name, repeats)), Values = default };

                var error = AssertThrowsAlike<BuildException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
                Assert.Equal(BuildErrorKind.TooLong, error.Kind);
            });

    /// <summary>A message that's rejected leaves its scratch to the collector, and the thread's next message is written with another</summary>
    [Fact]
    public void AMessageIsWrittenAfterOneThatWasRejected()
    {
        var fields = new Uint8OffsetsVersionedFields { Id = 1, Name = "tafla", Values = default };
        var expected = SerializedInto(fields.SerializeInto);

        for (var round = 0; round < 3; round++)
        {
            Assert.Throws<BuildException>(() => (fields with { Name = new string('a', 300) }).Serialize());
            Assert.Throws<ArgumentNullException>(() => (fields with { Name = null! }).Serialize());
            Assert.Equal(expected, fields.Serialize());
        }
    }

    [Fact]
    public void ANullStringThrowsArgumentNullExceptionAsWhenItIsCounted()
    {
        var record = new RecordFields { Id = 1, Name = "name", Label = null! };
        var label = new FixedFields.LabelFields { Text = null! };

        var error = AssertThrowsAlike<ArgumentNullException>(() => SerializedInto(record.SerializeInto), () => record.Serialize());
        Assert.Equal("value", error.ParamName);
        AssertThrowsAlike<ArgumentNullException>(() => SerializedInto(label.SerializeInto), () => label.Serialize());
    }

    /// <summary>
    /// A record whose values' memory writes another record when its span is taken, which
    /// <c>Serialize()</c> takes after it encoded the record's strings and before it copies its label:
    /// each record holds its own strings
    /// </summary>
    [Fact]
    public void AMessageWrittenWhileAnotherIsBeingWrittenLeavesItsStrings() =>
        Gen.Select(Records, Records)
            .Check(sample =>
            {
                var (outer, inner) = sample;
                byte[]? innerBytes = null;
                var values = new WritingMemory([1, 2, 3], () => innerBytes = inner.Serialize());
                outer = outer with { Values = values.Memory };

                var expected = PresenceTests.Describe(outer with { Values = new double[] { 1, 2, 3 } }).Bytes();
                Assert.Equal(expected, outer.Serialize());
                Assert.Equal(PresenceTests.Describe(inner).Bytes(), innerBytes);

                // And the next message of the thread, with whichever scratch it kept
                Assert.Equal(PresenceTests.Describe(inner).Bytes(), inner.Serialize());
            });

    /// <summary>Each thread encodes its strings into a scratch of its own</summary>
    [Fact]
    public void MessagesWrittenOnTwoThreadsAtOnceHoldTheirOwnStrings()
    {
        const int Rounds = 20_000;
        RecordFields[] fields =
        [
            new() { Id = 1, Name = new string('a', 40), Label = new string('€', 90) },
            new() { Id = 2, Name = new string('é', 70), Label = new string('b', 30) },
        ];
        var expected = fields.Select(value => PresenceTests.Describe(value).Bytes()).ToArray();

        AssertConcurrentWrites(fields, expected, Rounds, static value => value.Serialize());
    }

    /// <summary>
    /// Writes each of <paramref name="fields"/> <paramref name="rounds"/> times on a thread of its own,
    /// with every thread started at once, and checks that each write is the message at its index in
    /// <paramref name="expected"/>
    /// </summary>
    internal static void AssertConcurrentWrites<T>(T[] fields, byte[][] expected, int rounds, Func<T, byte[]> serialize)
    {
        Assert.Equal(fields.Length, expected.Length);
        var differing = new int[fields.Length];

        using var start = new Barrier(fields.Length);
        var threads = fields.Select((value, index) => new Thread(() => WriteRounds(value, index))).ToArray();

        foreach (var thread in threads)
        {
            thread.Start();
        }

        foreach (var thread in threads)
        {
            thread.Join();
        }

        Assert.All(differing, count => Assert.Equal(0, count));

        void WriteRounds(T value, int index)
        {
            start.SignalAndWait();
            for (var round = 0; round < rounds; round++)
            {
                if (!serialize(value).AsSpan().SequenceEqual(expected[index]))
                {
                    differing[index]++;
                }
            }
        }
    }

    /// <summary>Returns the message that <paramref name="serializeInto"/> writes into bytes longer than any that the tests write</summary>
    internal static byte[] SerializedInto(Func<byte[], int> serializeInto)
    {
        var bytes = new byte[256 * 1024];
        return bytes[..serializeInto(bytes)];
    }

    /// <summary>
    /// Checks that both throw a <typeparamref name="TException"/> with the same message, and for a
    /// <see cref="BuildException"/>, the same kind, field, length and offset type, and returns the
    /// second's
    /// </summary>
    internal static TException AssertThrowsAlike<TException>(Action counted, Action encoded)
        where TException : Exception
    {
        var expected = Assert.Throws<TException>(counted);
        var actual = Assert.Throws<TException>(encoded);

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
