using System.Buffers;
using System.Buffers.Binary;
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
    private static readonly Gen<Table> Tables = Strategy.Tables.Select(Write.NestedHeaderless);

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

    /// <summary>A string that ends past the room is rejected rather than cut short, with the table's lengths</summary>
    [Fact]
    public void AStringEncodedPastTheRoomThrowsNotAsSized()
    {
        var bufferWriter = new ArrayBufferWriter<byte>();
        bufferWriter.Write<byte>([1, 2, 3]);
        var table = BufferWriterTable.Get(bufferWriter, 12);

        var error = Assert.Throws<BuildException>(() => table.Encode(4, "tafla", OffsetType.UInt32));

        Assert.Equal((BuildErrorKind.NotAsSized, 4, 12L), (error.Kind, error.Written, error.Length));
        Assert.Equal([1, 2, 3], bufferWriter.WrittenSpan.ToArray());
    }

    /// <summary>
    /// A string's count outside the room, as at a negative position, is rejected before anything is
    /// written, so the bytes that the buffer writer held before the table stay as they were
    /// </summary>
    [Theory]
    [InlineData(-4)]
    [InlineData(-1)]
    [InlineData(9)]
    [InlineData(int.MaxValue)]
    [InlineData(int.MinValue)]
    public void ACountOutsideTheRoomThrowsArgumentOutOfRangeExceptionBeforeItIsWritten(int position)
    {
        var bufferWriter = new BoundedBufferWriter(16);
        bufferWriter.Write<byte>([0xAA, 0xBB, 0xCC, 0xDD]);
        var table = BufferWriterTable.Get(bufferWriter, 12);

        var error = Assert.Throws<ArgumentOutOfRangeException>(() => table.Encode(position, "x", OffsetType.UInt32));

        Assert.Equal("position", error.ParamName);
        Assert.Equal([0xAA, 0xBB, 0xCC, 0xDD], bufferWriter.Written.ToArray());
        Assert.All(bufferWriter.PastCapacity.ToArray(), value => Assert.Equal(BoundedBufferWriter.Guard, value));
        Assert.Equal(12, table.Encode(8, "", OffsetType.UInt32));
    }

    /// <summary>
    /// A value that isn't one of the offset types, whose width would be 0, is rejected before anything
    /// is written, so nothing is written past the memory that the buffer writer gave
    /// </summary>
    [Theory]
    [InlineData(3)]
    [InlineData(8)]
    [InlineData(255)]
    public void AnOffsetTypeThatIsntOneThrowsArgumentOutOfRangeExceptionBeforeTheStringIsWritten(byte offsetType)
    {
        var bufferWriter = new BoundedBufferWriter(1);
        var table = BufferWriterTable.Get(bufferWriter, 1);

        var error = Assert.Throws<ArgumentOutOfRangeException>(() => table.Encode(0, "x", (OffsetType)offsetType));

        Assert.Equal("offsetType", error.ParamName);
        Assert.Equal(offsetType, error.ActualValue);
        Assert.EndsWith($"Actual value was {offsetType}.", error.Message, StringComparison.Ordinal);
        Assert.All(bufferWriter.PastCapacity.ToArray(), value => Assert.Equal(BoundedBufferWriter.Guard, value));
        Assert.Equal(0, bufferWriter.Advances);
    }

    /// <summary>
    /// A layout laid out by hand whose version doesn't fit in its offset type is rejected, as
    /// <c>CreateWriter()</c> rejects it, rather than written cut short, and leaves the buffer writer as
    /// it was, in memory that's an array's or not
    /// </summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AVersionThatDoesntFitInItsOffsetTypeThrowsVersionTooLargeBeforeItIsWritten(bool opaque)
    {
        var layout = new TableLayout { OffsetType = OffsetType.UInt8, Version = 256 };
        var bufferWriter = new BoundedBufferWriter(8, opaque);
        var table = BufferWriterTable.Get(bufferWriter, 8);

        var error = Assert.Throws<BuildException>(() => table.Finish(0, layout, 1));

        Assert.Equal(BuildErrorKind.VersionTooLarge, error.Kind);
        Assert.Equal(BuildErrorKind.VersionTooLarge, Assert.Throws<BuildException>(() => table.CreateWriter(0, layout)).Kind);
        Assert.Equal((0, 0), (bufferWriter.Written.Length, bufferWriter.Advances));
    }

    /// <summary>
    /// A length shorter than the table's header and offsets, or a negative number of fields, is rejected
    /// before the header is written, so nothing is written past the memory that the buffer writer gave
    /// </summary>
    [Theory]
    [InlineData(0, 1)]
    [InlineData(0, 3)]
    [InlineData(1, 7)]
    [InlineData(-1, 1)]
    public void ALengthShorterThanTheHeaderThrowsArgumentOutOfRangeExceptionBeforeItIsWritten(int fields, int length)
    {
        var layout = new TableLayout { Sized = true };
        var bufferWriter = new BoundedBufferWriter(length);
        var table = BufferWriterTable.Get(bufferWriter, length);

        Assert.Throws<ArgumentOutOfRangeException>(() => table.Finish(fields, layout, length));

        Assert.Equal(0, bufferWriter.Advances);
        Assert.All(bufferWriter.PastCapacity.ToArray(), value => Assert.Equal(BoundedBufferWriter.Guard, value));
    }

    /// <summary>A table of just its header and offsets is finished, at the shortest length that holds them</summary>
    [Fact]
    public void ATableOfItsHeaderAndOffsetsAloneIsFinished()
    {
        var layout = new TableLayout { Sized = true };
        var bufferWriter = new BoundedBufferWriter(8);
        var table = BufferWriterTable.Get(bufferWriter, 8);
        BinaryPrimitives.WriteUInt32LittleEndian(table.Bytes[4..], 0);

        Assert.Equal(8, table.Finish(1, layout, 8));
        Assert.Equal([8, 0, 0, 0, 0, 0, 0, 0], bufferWriter.Written.ToArray());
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
    /// A table taken with exactly its length as its room, after any bytes, in memory of the buffer
    /// writer's array or not, is written into that memory alone, and the buffer writer advances once, by
    /// its length
    /// </summary>
    [Fact]
    public void ATableWhoseRoomIsItsLengthIsWrittenIntoTheMemoryGivenAndAdvancesTheBufferWriterOnce() =>
        Gen.Select(Tables, Before, Gen.Bool)
            .Check(sample =>
            {
                var (table, before, opaque) = sample;
                byte[] expected;
                try
                {
                    expected = table.Bytes();
                }
                catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
                {
                    return;
                }

                var bufferWriter = new BoundedBufferWriter(before.Length + expected.Length, opaque);
                bufferWriter.Write<byte>(before);
                var advances = bufferWriter.Advances;

                Assert.Equal(expected.Length, table.WrittenInBufferWriter(bufferWriter, expected.Length));
                Assert.Equal([.. before, .. expected], bufferWriter.Written.ToArray());
                Assert.Equal(advances + 1, bufferWriter.Advances);
                Assert.All(bufferWriter.PastCapacity.ToArray(), value => Assert.Equal(BoundedBufferWriter.Guard, value));
            });

    /// <summary>
    /// A table of no fields and no header takes no bytes, and a room of 0, and advances the buffer
    /// writer by 0
    /// </summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ATableOfNoBytesTakesARoomOf0(bool opaque)
    {
        var bufferWriter = new BoundedBufferWriter(3, opaque);
        bufferWriter.Write<byte>([1, 2, 3]);

        var table = BufferWriterTable.Get(bufferWriter, 0);
        var writer = table.CreateWriter(0, TableLayout.Default);

        Assert.Equal(0, writer.ByteLength);
        Assert.Equal(0, table.Finish(in writer, 0, TableLayout.Default));
        Assert.Equal([1, 2, 3], bufferWriter.Written.ToArray());
        Assert.Equal(2, bufferWriter.Advances);
    }

    /// <summary>
    /// A writer that fills its room has written the table: its length is the room's, wherever in the
    /// buffer writer's memory the table starts
    /// </summary>
    [Fact]
    public void AWritersByteLengthIsTheRoomsWhenItsFieldsFillIt()
    {
        var bufferWriter = new ArrayBufferWriter<byte>();
        bufferWriter.Write<byte>([1, 2, 3, 4, 5]);

        // An offset of 4 bytes and a field of 4
        var table = BufferWriterTable.Get(bufferWriter, 8);
        var writer = table.CreateWriter(1, TableLayout.Default);
        writer.SetUInt32(0, 7);

        Assert.Equal(8, writer.ByteLength);
        Assert.Equal(8, table.Finish(in writer, 1, TableLayout.Default));
        Assert.Equal([1, 2, 3, 4, 5, 4, 0, 0, 0, 7, 0, 0, 0], bufferWriter.WrittenSpan.ToArray());
    }

    /// <summary>
    /// A table's header and offsets that the room doesn't hold are rejected before the writer writes any,
    /// so that no offset lies past the memory that the buffer writer gave
    /// </summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AHeaderLongerThanTheRoomThrowsNotAsSized(bool opaque)
    {
        var bufferWriter = new BoundedBufferWriter(4, opaque);
        var table = BufferWriterTable.Get(bufferWriter, 4);

        var error = Assert.Throws<BuildException>(() =>
        {
            var writer = table.CreateWriter(3, TableLayout.Default);
            writer.SetAbsent(2);
        });

        Assert.Equal((BuildErrorKind.NotAsSized, 0, 4L), (error.Kind, error.Written, error.Length));
        Assert.Equal(0, bufferWriter.Written.Length);
        Assert.All(bufferWriter.PastCapacity.ToArray(), value => Assert.Equal(BoundedBufferWriter.Guard, value));
    }

    /// <summary>
    /// A field that throws leaves a buffer writer of memory that isn't an array's as it was, and the
    /// next table is written after its bytes
    /// </summary>
    [Fact]
    public void AFieldThatThrowsLeavesABufferWriterOfMemoryThatIsntAnArraysAsItWas()
    {
        var bufferWriter = new BoundedBufferWriter(64, opaque: true);
        bufferWriter.Write<byte>([1, 2, 3]);

        Assert.Throws<BuildException>(() =>
        {
            var writer = BufferWriterTable.Get(bufferWriter, 12).CreateWriter(1, TableLayout.Default);
            writer.SetString(0, "tafla");
        });
        Assert.Equal([1, 2, 3], bufferWriter.Written.ToArray());

        var table = BufferWriterTable.Get(bufferWriter, 13);
        var written = table.CreateWriter(1, TableLayout.Default);
        written.SetString(0, "tafla");
        Assert.Equal(13, table.Finish(in written, 1, TableLayout.Default));
        Assert.Equal([1, 2, 3, 4, 0, 0, 0, 5, 0, 0, 0, .. "tafla"u8], bufferWriter.Written.ToArray());
    }

    /// <summary>
    /// A table that's too long for its offset type, in memory that isn't an array's, is rejected as it
    /// is in an array's, and leaves the buffer writer as it was
    /// </summary>
    [Fact]
    public void ATableTooLongForItsOffsetTypeInMemoryThatIsntAnArraysLeavesTheBufferWriterAsItWas()
    {
        var layout = new TableLayout { OffsetType = OffsetType.UInt8 };
        var bufferWriter = new BoundedBufferWriter(1024, opaque: true);
        var table = BufferWriterTable.Get(bufferWriter, 300);
        var writer = table.CreateWriter(1, layout);
        writer.SetString(0, new string('a', 254));

        var error = Assert.Throws<BuildException>(() => table.Finish(in writer, 1, layout));

        Assert.Equal(BuildErrorKind.TooLong, error.Kind);
        Assert.Equal((0, 0), (bufferWriter.Written.Length, bufferWriter.Advances));
    }

    /// <summary>
    /// A buffer writer of memory that isn't an array's, whose memory for the copy is shorter than the
    /// table, is rejected as it is when it gives too little for the room, and isn't advanced
    /// </summary>
    [Fact]
    public void ABufferWriterThatGivesTooLittleForTheCopyThrowsArgumentException()
    {
        var bufferWriter = new BoundedBufferWriter(64, opaque: true);
        var table = BufferWriterTable.Get(bufferWriter, 16);
        var writer = table.CreateWriter(1, TableLayout.Default);
        writer.SetUInt32(0, 7);
        bufferWriter.ShortBy = 1;

        var error = Assert.Throws<ArgumentException>(() => table.Finish(in writer, 1, TableLayout.Default));

        Assert.Equal("bufferWriter", error.ParamName);
        Assert.Equal((0, 0), (bufferWriter.Written.Length, bufferWriter.Advances));
    }

    /// <summary>
    /// A table in memory that isn't an array's gives the shared pool's bytes back once: finishing it
    /// again, or a copy of it, whether it was finished or rejected, throws, and leaves the buffer writer
    /// and the pool as they were, so that no two of the pool's renters share the bytes
    /// </summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void FinishingATableInMemoryThatIsntAnArraysAgainThrowsInvalidOperationException(bool tooLong)
    {
        var layout = new TableLayout { OffsetType = OffsetType.UInt8 };
        var bufferWriter = new BoundedBufferWriter(1024, opaque: true);
        var table = BufferWriterTable.Get(bufferWriter, 300);
        var copy = table;
        var writer = table.CreateWriter(1, layout);
        writer.SetString(0, new string('a', tooLong ? 254 : 4));

        if (tooLong)
        {
            Assert.Equal(BuildErrorKind.TooLong, Assert.Throws<BuildException>(() => table.Finish(in writer, 1, layout)).Kind);
        }
        else
        {
            Assert.Equal(6, table.Finish(in writer, 1, layout));
        }

        var written = bufferWriter.Written.ToArray();
        var requests = bufferWriter.Requests;
        Assert.Throws<InvalidOperationException>(() => table.Finish(in writer, 1, layout));
        Assert.Throws<InvalidOperationException>(() => copy.Finish(in writer, 1, layout));
        Assert.Equal(written, bufferWriter.Written.ToArray());
        Assert.Equal(requests, bufferWriter.Requests);

        var first = ArrayPool<byte>.Shared.Rent(300);
        var second = ArrayPool<byte>.Shared.Rent(300);
        try
        {
            Assert.NotSame(first, second);
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(second);
            ArrayPool<byte>.Shared.Return(first);
        }
    }

    /// <summary>
    /// A buffer writer of memory that isn't an array's is asked for memory twice: for the room, which
    /// tells that it isn't an array's, and for the table's length, which it's copied into
    /// </summary>
    [Fact]
    public void ABufferWriterOfMemoryThatIsntAnArraysIsAskedForTheRoomAndThenTheLength()
    {
        var array = new BoundedBufferWriter(64);
        var opaque = new BoundedBufferWriter(64, opaque: true);

        foreach (var bufferWriter in new[] { array, opaque })
        {
            var table = BufferWriterTable.Get(bufferWriter, 16);
            var writer = table.CreateWriter(1, TableLayout.Default);
            writer.SetUInt32(0, 7);
            table.Finish(in writer, 1, TableLayout.Default);
        }

        Assert.Equal((1, 1), (array.Requests, array.Advances));
        Assert.Equal((2, 1), (opaque.Requests, opaque.Advances));
    }

    /// <summary>
    /// The default value has no bytes and no buffer writer: its writer writes no field, and finishing it
    /// throws
    /// </summary>
    [Fact]
    public void FinishingTheDefaultValueThrows()
    {
        var table = default(BufferWriterTable);
        var sized = new TableLayout { Sized = true };

        Assert.Equal(0, table.Bytes.Length);
        Assert.Throws<NullReferenceException>(() => table.Finish(0, TableLayout.Default, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => table.Finish(0, sized, 0));
        Assert.Throws<BuildException>(() =>
        {
            var writer = table.CreateWriter(0, TableLayout.Default);
            writer.SetUInt32(0, 7);
        });
    }

    /// <summary>
    /// <c>Write()</c> asks the buffer writer for memory of the table's length once, and advances it
    /// once, so a buffer writer that has less leaves it as it was
    /// </summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void WriteIntoABufferWriterThatHasTooLittleThrowsArgumentExceptionAndLeavesItAsItWas(bool opaque)
    {
        var bufferWriter = new BoundedBufferWriter(12, opaque);
        bufferWriter.Write<byte>([7]);
        var table = new Table(Layout.Headerless(OffsetType.UInt32), new StringField("tafla")).Bytes();

        var error = Assert.Throws<ArgumentException>(() => BufferWriterTable.Write(bufferWriter, table));

        Assert.Equal("bufferWriter", error.ParamName);
        Assert.Equal([7], bufferWriter.Written.ToArray());

        var fits = new BoundedBufferWriter(table.Length, opaque);
        Assert.Equal(table.Length, BufferWriterTable.Write(fits, table));
        Assert.Equal(table, fits.Written.ToArray());
        Assert.Equal((1, 1), (fits.Requests, fits.Advances));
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
