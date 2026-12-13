using System.Buffers;
using CsCheck;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// A table written forward into the memory that a buffer writer gives, without a sizer, as the code
/// that tafla-gen generates writes a message for its <c>SerializeTo()</c>, holds the bytes that a
/// <see cref="TableBuilder"/> of the same fields writes, after any bytes that the buffer writer held,
/// and is rejected as a sizer rejects it, leaving the buffer writer as it was.
/// </summary>
public class BufferWriterTableTests
{
    /// <summary>Tables of any layout, whose nested tables a writer writes in place</summary>
    private static readonly Gen<Table> Tables = Strategy.Tables.Select(Write.NestedInPlace);

    /// <summary>
    /// The bytes that a buffer writer holds already, of any length, so that the table starts at any
    /// byte offset in its array, from which its arrays and nested tables are aligned
    /// </summary>
    private static readonly Gen<byte[]> Before = Gen.Byte.Array[0, 15];

    [Fact]
    public void ATableWrittenAfterABufferWritersBytesHoldsTheBytesThatTableBuilderWrites() =>
        Gen.Select(Tables, Before)
            .Check(sample =>
            {
                var (table, before) = sample;
                var bufferWriter = new ArrayBufferWriter<byte>();
                bufferWriter.Write<byte>(before);

                AssertWrittenAfter(table, before, bufferWriter, () => bufferWriter.WrittenSpan.ToArray());
            });

    /// <summary>The table is written into an array of the shared pool, and copied into memory that isn't an array's</summary>
    [Fact]
    public void ATableWrittenIntoMemoryThatIsntAnArraysHoldsTheBytesThatTableBuilderWrites() =>
        Gen.Select(Tables, Before)
            .Check(sample =>
            {
                var (table, before) = sample;
                var bufferWriter = new OpaqueBufferWriter();
                bufferWriter.Write<byte>(before);

                AssertWrittenAfter(table, before, bufferWriter, () => bufferWriter.Written.ToArray());
            });

    [Fact]
    public void MaxRoomIsTheMostBytesOfAnArray()
    {
        Assert.Equal(BufferWriterTable.MaxRoom, Array.MaxLength);

        var bufferWriter = new ArrayBufferWriter<byte>();
        Assert.Throws<ArgumentOutOfRangeException>(() => BufferWriterTable.Get(bufferWriter, BufferWriterTable.MaxRoom + 1L));
        Assert.Throws<ArgumentOutOfRangeException>(() => BufferWriterTable.Get(bufferWriter, -1));
        Assert.Throws<ArgumentNullException>(() => BufferWriterTable.Get(null!, 16));
        Assert.Equal(0, bufferWriter.WrittenCount);
    }

    /// <summary>A buffer writer that gives fewer bytes than it was asked for breaks its contract, and is rejected before any is written</summary>
    [Fact]
    public void ABufferWriterThatGivesFewerBytesThanTheRoomThrowsArgumentException()
    {
        var bufferWriter = new OpaqueBufferWriter(shortBy: 1);

        var error = Assert.Throws<ArgumentException>(() => BufferWriterTable.Get(bufferWriter, 32));

        Assert.Equal("bufferWriter", error.ParamName);
        Assert.Equal(0, bufferWriter.Written.Length);
    }

    /// <summary>
    /// A field that ends past the room throws before it's written, with the lengths of the table rather
    /// than of the buffer writer's array, whatever it held before
    /// </summary>
    [Fact]
    public void AFieldThatEndsPastTheRoomThrowsNotAsSizedWithTheTablesLengths()
    {
        var bufferWriter = new ArrayBufferWriter<byte>();
        bufferWriter.Write<byte>([1, 2, 3, 4, 5]);

        // A table of a string takes 4 + 4 + 5 bytes
        var error = Assert.Throws<BuildException>(() =>
        {
            var writer = BufferWriterTable.Get(bufferWriter, 12).CreateWriter(1, TableLayout.Default);
            writer.SetString(0, "tafla");
        });

        Assert.Equal((BuildErrorKind.NotAsSized, 4, 12L), (error.Kind, error.Written, error.Length));
        Assert.Equal([1, 2, 3, 4, 5], bufferWriter.WrittenSpan.ToArray());
    }

    /// <summary>
    /// The header is written last, by <c>Finish()</c>, so code that lays out a table itself writes its
    /// fields and offsets, from the table's start, and finishes it with its length
    /// </summary>
    [Fact]
    public void ATableLaidOutInABufferWritersMemoryIsFinishedWithItsHeader()
    {
        var layout = new TableLayout { Sized = true, Version = 3, OffsetType = OffsetType.UInt16 };
        var bufferWriter = new ArrayBufferWriter<byte>();
        bufferWriter.Write<byte>([9, 9, 9]);

        var table = BufferWriterTable.Get(bufferWriter, 64);
        var bytes = table.Bytes;
        bytes[4] = 6;
        bytes[5] = 0;
        var end = table.Encode(6, "é\ud800", OffsetType.UInt16);
        var length = table.Finish(1, layout, end);

        var builder = new TableBuilder(1, layout);
        builder.SetString("é\ud800");
        Assert.Equal(13, length);
        Assert.Equal([9, 9, 9, .. builder.ToArray()], bufferWriter.WrittenSpan.ToArray());
    }

    [Fact]
    public void ALengthOutsideTheRoomThrowsArgumentOutOfRangeException()
    {
        var bufferWriter = new ArrayBufferWriter<byte>();
        var table = BufferWriterTable.Get(bufferWriter, 16);

        Assert.Throws<ArgumentOutOfRangeException>(() => table.Finish(0, TableLayout.Default, 17));
        Assert.Throws<ArgumentOutOfRangeException>(() => table.Finish(0, TableLayout.Default, -1));
        Assert.Equal(0, bufferWriter.WrittenCount);
    }

    /// <summary>A table whose room is more than an array's is written into new bytes, and copied</summary>
    [Fact]
    public void WriteCopiesATableIntoABufferWriter()
    {
        var bufferWriter = new ArrayBufferWriter<byte>();
        bufferWriter.Write<byte>([7]);
        var table = new Table(Layout.Headerless(OffsetType.UInt32), new StringField("tafla")).Bytes();

        Assert.Equal(table.Length, BufferWriterTable.Write(bufferWriter, table));
        Assert.Equal([7, .. table], bufferWriter.WrittenSpan.ToArray());
    }

    /// <summary>
    /// Checks that the table is written after <paramref name="before"/>, as <see cref="TableBuilder"/>
    /// writes it, or rejected as a sizer rejects it, leaving the buffer writer's
    /// <paramref name="written"/> bytes as they were
    /// </summary>
    private static void AssertWrittenAfter(Table table, byte[] before, IBufferWriter<byte> bufferWriter, Func<byte[]> written)
    {
        byte[] expected;
        try
        {
            expected = table.Bytes();
        }
        catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
        {
            var sized = Assert.Throws<BuildException>(() => table.Written());
            var actual = Assert.Throws<BuildException>(() => table.WrittenInBufferWriter(bufferWriter));
            Assert.Equal(
                (sized.Kind, sized.Index, sized.Length, sized.OffsetType, sized.Message),
                (actual.Kind, actual.Index, actual.Length, actual.OffsetType, actual.Message)
            );
            Assert.Equal(before, written());
            return;
        }

        Assert.Equal(expected.Length, table.WrittenInBufferWriter(bufferWriter));
        Assert.Equal([.. before, .. expected], written());
    }
}
