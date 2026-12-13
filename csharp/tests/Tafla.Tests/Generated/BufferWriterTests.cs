using System.Buffers;
using CsCheck;
using Layouts;
using Presence;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.BorrowedTests;

namespace Tafla.Tests.Generated;

/// <summary>
/// A generated message's <c>SerializeTo()</c> writes it into the memory that a caller's buffer writer
/// gives, with room for the most bytes that it can take, however many, and advances the buffer writer
/// past it. It writes the bytes that <c>Serialize()</c> writes, and throws what that throws, leaving the
/// buffer writer as it was. <see cref="GeneratedMessageTests"/> checks the same of every message, with
/// strings of characters.
/// </summary>
public class BufferWriterTests
{
    /// <summary>
    /// A buffer writer has no cap, so a message that may take more than a scratch's 64 KiB, which
    /// <c>SerializeBorrowed()</c> writes into new bytes, is written straight into its memory
    /// </summary>
    [Theory]
    [InlineData('a', 21_000)]
    [InlineData('a', 100_000)]
    [InlineData('€', 30_000)]
    [InlineData('\ud800', 30_000)]
    public void AMessageLongerThanAScratchIsWrittenAsItIsWrittenIntoNewBytes(char unit, int length)
    {
        var text = new string(unit, length);
        ushort[] values = [1, 2, 3];

        // A string before an array, one after fixed fields, which is written whole, and a vector of
        // strings
        var fields = new Uint32OffsetsFields { Id = 7, Name = text, Values = values };
        var label = new FixedFields.LabelFields { Text = text };
        var vectors = Vectors(text[..(length / 2)], "", text[(length / 2)..]);

        var bufferWriter = new ArrayBufferWriter<byte>();
        Assert.Equal(fields.Serialize().Length, fields.SerializeTo(bufferWriter));
        Assert.Equal(label.Serialize().Length, label.SerializeTo(bufferWriter));
        Assert.Equal(vectors.Serialize().Length, vectors.SerializeTo(bufferWriter));
        Assert.Equal([.. fields.Serialize(), .. label.Serialize(), .. vectors.Serialize()], bufferWriter.WrittenSpan.ToArray());
    }

    /// <summary>A message of strings of any code units is written after the buffer writer's bytes as into new bytes</summary>
    [Fact]
    public void AMessageOfStringsOfAnyCodeUnitsIsWrittenAsItIsWrittenIntoNewBytes() =>
        Gen.Select(Records, Gen.Byte.Array[0, 15])
            .Check(sample =>
            {
                var (fields, before) = sample;
                var bufferWriter = new ArrayBufferWriter<byte>();
                bufferWriter.Write<byte>(before);

                var length = fields.SerializeTo(bufferWriter);

                Assert.Equal([.. before, .. fields.Serialize()], bufferWriter.WrittenSpan.ToArray());
                Assert.Equal(before.Length + length, bufferWriter.WrittenCount);
            });

    /// <summary>
    /// A name of 21,840 code units of 3 bytes ends a table of uint16 offsets a byte before its limit,
    /// and a longer one makes it too long, which leaves the buffer writer as it was
    /// </summary>
    [Theory]
    [InlineData(21_840)]
    [InlineData(21_841)]
    [InlineData(21_845)]
    [InlineData(30_000)]
    public void AMessageTooLongForUInt16OffsetsIsRejectedAsWhenItIsWrittenIntoNewBytes(int length)
    {
        var fields = new Uint16OffsetsFields { Id = 1, Name = new string('€', length), Values = default };
        var bufferWriter = new ArrayBufferWriter<byte>();
        bufferWriter.Write<byte>([1, 2, 3]);
        if (length == 21_840)
        {
            Assert.Equal(ushort.MaxValue - 1, fields.SerializeTo(bufferWriter));
            Assert.Equal([1, 2, 3, .. fields.Serialize()], bufferWriter.WrittenSpan.ToArray());
            return;
        }

        var error = AssertThrowsAlike<BuildException>(() => fields.Serialize(), () => fields.SerializeTo(bufferWriter));
        Assert.Equal((BuildErrorKind.TooLong, 2, OffsetType.UInt16), (error.Kind, error.Index, error.OffsetType));
        Assert.Equal([1, 2, 3], bufferWriter.WrittenSpan.ToArray());
    }

    /// <summary>Messages of uint8 offsets, written whole and field by field</summary>
    [Fact]
    public void AMessageTooLongForUInt8OffsetsIsRejectedAsWhenItIsWrittenIntoNewBytes() =>
        Gen.Int[256, 300]
            .Check(length =>
            {
                var text = new string('é', length);
                var fields = new Uint8OffsetsSizedVersionedFields { Id = 1, Name = text, Values = default };
                var tagged = new FixedFields.TaggedFields { Id = 1, Position = default, Label = text };
                var bufferWriter = new ArrayBufferWriter<byte>();

                var error = AssertThrowsAlike<BuildException>(() => fields.Serialize(), () => fields.SerializeTo(bufferWriter));
                Assert.Equal(BuildErrorKind.TooLong, error.Kind);
                AssertThrowsAlike<BuildException>(() => tagged.Serialize(), () => tagged.SerializeTo(bufferWriter));
                Assert.Equal(0, bufferWriter.WrittenCount);
            });

    [Fact]
    public void ANullStringThrowsArgumentNullExceptionAsWhenItIsWrittenIntoNewBytes()
    {
        var record = new RecordFields { Id = 1, Name = "name", Label = null! };
        var label = new FixedFields.LabelFields { Text = null! };
        var vectors = Vectors("name", null!);
        var bufferWriter = new ArrayBufferWriter<byte>();

        AssertThrowsAlike<ArgumentNullException>(() => record.Serialize(), () => record.SerializeTo(bufferWriter));
        AssertThrowsAlike<ArgumentNullException>(() => label.Serialize(), () => label.SerializeTo(bufferWriter));
        AssertThrowsAlike<ArgumentNullException>(() => vectors.Serialize(), () => vectors.SerializeTo(bufferWriter));
        Assert.Equal(0, bufferWriter.WrittenCount);
    }

    /// <summary>
    /// The room counts 3 bytes for each code unit of a string, so a buffer writer of a fixed buffer
    /// that holds the message, but not its room, rejects it, and is left as it was
    /// </summary>
    [Fact]
    public void ABufferWriterThatHoldsTheMessageButNotItsRoomThrowsArgumentException()
    {
        var record = new RecordFields { Id = 1, Name = "name", Label = "label" };
        var length = record.Serialize().Length;
        var bufferWriter = new BoundedBufferWriter(length);

        var error = Assert.Throws<ArgumentException>(() => record.SerializeTo(bufferWriter));

        Assert.Equal("bufferWriter", error.ParamName);
        Assert.Equal(0, bufferWriter.Written.Length);
        Assert.Equal(length, BufferWriterTable.Write(bufferWriter, record.Serialize()));
    }

    [Fact]
    public void ANullBufferWriterThrowsArgumentNullException()
    {
        var record = new RecordFields { Id = 1, Name = "name", Label = "label" };
        var label = new FixedFields.LabelFields { Text = "label" };

        Assert.Equal("bufferWriter", Assert.Throws<ArgumentNullException>(() => record.SerializeTo(null!)).ParamName);
        Assert.Equal("bufferWriter", Assert.Throws<ArgumentNullException>(() => label.SerializeTo(null!)).ParamName);
    }

    /// <summary>
    /// A buffer writer's memory is the caller's, so a message lent from the thread's scratch, and one
    /// written into new bytes, leave it as it was, and it leaves the bytes lent as they were
    /// </summary>
    [Fact]
    public void AMessageWrittenIntoABufferWriterAndOneLentLeaveEachOtherAsTheyWere() =>
        Gen.Select(Records, Records)
            .Check(sample =>
            {
                var (first, second) = sample;
                var bufferWriter = new ArrayBufferWriter<byte>();

                var lent = second.SerializeBorrowed();
                first.SerializeTo(bufferWriter);
                second.Serialize();

                Assert.Equal(first.Serialize(), bufferWriter.WrittenSpan.ToArray());
                Assert.Equal(second.Serialize(), lent.ToArray());
            });
}
