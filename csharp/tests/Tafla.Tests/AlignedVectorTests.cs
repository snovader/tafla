using System.Buffers;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// An aligned vector of tables pads its items so that each starts at a multiple of the vector's
/// alignment from the start of the table that holds the vector: before the vector's count for the
/// first item, and after each item that another follows, within that item's end. The padding counts
/// towards the table that holds the vector and not towards the items.
/// </summary>
public class AlignedVectorTests
{
    /// <summary>
    /// A table of uint8 offsets with two uint8s and a vector of items of 3, 6 and 2 bytes, with each
    /// alignment and the bytes that it's written as: three offsets and the uint8s, the padding that
    /// brings the first item to a multiple of the alignment, the count, the three ends, which count
    /// from the count, and the items, each but the last padded to the alignment.
    /// </summary>
    public static TheoryData<int?, byte[]> AlignedBytes =>
        new()
        {
            { null, [3, 4, 5, 7, 9, 3, 7, 13, 15, 1, 1, 2, 3, 4, 5, 3, 5, 6, 1, 4] },
            { 1, [3, 4, 5, 7, 9, 3, 7, 13, 15, 1, 1, 2, 3, 4, 5, 3, 5, 6, 1, 4] },
            { 2, [3, 4, 6, 7, 9, 0, 3, 8, 14, 16, 1, 1, 2, 0, 3, 4, 5, 3, 5, 6, 1, 4] },
            { 4, [3, 4, 8, 7, 9, 0, 0, 0, 3, 8, 16, 18, 1, 1, 2, 0, 3, 4, 5, 3, 5, 6, 0, 0, 1, 4] },
            {
                8,
                [3, 4, 12, 7, 9, 0, 0, 0, 0, 0, 0, 0, 3, 12, 20, 22, 1, 1, 2, 0, 0, 0, 0, 0, 3, 4, 5, 3, 5, 6, 0, 0, 1, 4]
            },
        };

    [Theory]
    [MemberData(nameof(AlignedBytes))]
    public void TheBuilderAndTheWriterPadTheItemsOfAVectorToItsAlignment(int? alignment, byte[] expected)
    {
        var table = new Table(
            Layout.Headerless(OffsetType.UInt8),
            new Scalar(ScalarType.UInt8, 7),
            new Scalar(ScalarType.UInt8, 9),
            new VectorField(
                new Seq<Nested>(
                    [
                        Item(new Scalar(ScalarType.UInt16, 0x0201)),
                        Item(new Scalar(ScalarType.UInt8, 3), new Scalar(ScalarType.UInt8, 5), new Scalar(ScalarType.UInt8, 6)),
                        Item(new Scalar(ScalarType.UInt8, 4)),
                    ]
                ),
                alignment
            )
        );

        Assert.Equal(expected, table.Bytes());
        Assert.Equal(expected, table.Written());
        Assert.Equal(table, Read.Table(expected, table));

        // The writer zeroes the padding in bytes that it's given
        var reused = new byte[expected.Length];
        reused.AsSpan().Fill(0xEE);
        var writer = table.Sized().CreateWriter(reused);
        Write.SetFields(ref writer, table, index => index);
        Assert.Equal(expected.Length, writer.ByteLength);
        Assert.Equal(expected, reused);
    }

    /// <summary>A vector without items has no padding, whatever its alignment</summary>
    [Theory]
    [InlineData(1)]
    [InlineData(2)]
    [InlineData(4)]
    [InlineData(8)]
    public void AnAlignedVectorWithoutItemsIsntPadded(int alignment)
    {
        var table = new Table(
            Layout.Headerless(OffsetType.UInt8),
            new Scalar(ScalarType.UInt8, 7),
            new Scalar(ScalarType.UInt8, 9),
            new VectorField(new Seq<Nested>([]), alignment)
        );

        Assert.Equal([3, 4, 5, 7, 9, 0], table.Bytes());
        Assert.Equal(table.Bytes(), table.Written());
    }

    /// <summary>
    /// A vector recorded in a table that's nested in place is aligned from that table's start, not
    /// from the root's: the nested table starts at byte 3 of the root, and its item at its own byte 8.
    /// </summary>
    [Fact]
    public void AnAlignedVectorIsAlignedFromTheStartOfTheTableThatHoldsIt()
    {
        var holder = new Table(
            Layout.Headerless(OffsetType.UInt8),
            new Scalar(ScalarType.UInt8, 5),
            new VectorField(new Seq<Nested>([Item(new Scalar(ScalarType.UInt8, 6))]), 8)
        );
        var table = new Table(
            Layout.Headerless(OffsetType.UInt8),
            new Scalar(ScalarType.UInt8, 7),
            new TableField(new Nested(Source.Builder, holder), 1)
        );

        byte[] expected = [2, 3, 7, 2, 6, 5, 0, 0, 0, 1, 4, 1, 6];
        Assert.Equal(expected, table.Bytes());
        Assert.Equal(expected, table.Written());
    }

    /// <summary>
    /// A table that's at its offset type's limit with an unpadded vector is pushed over it by the
    /// padding of the same items alone, before the count of a vector of one item and between two
    /// items, and is rejected for its own offset type by the builder and by the sizer. With items
    /// shorter by that padding, the aligned vector fits exactly.
    /// </summary>
    [Theory]
    [InlineData(OffsetType.UInt8, 1)]
    [InlineData(OffsetType.UInt8, 2)]
    [InlineData(OffsetType.UInt16, 1)]
    [InlineData(OffsetType.UInt16, 2)]
    public void PaddingAlonePushesATableOverItsOffsetTypesLimit(OffsetType offsetType, int count)
    {
        var limit = (int)offsetType.MaxValue;
        int width = offsetType.Size;

        // Two offsets, a uint8, the count and the ends, and then the first item of 9 bytes
        var itemsStart = 2 * width + 1 + (count + 1) * width;
        var first = count == 1 ? 0 : 9;
        var last = limit - itemsStart - first;
        int[] lengths = count == 1 ? [last] : [first, last];

        var unpadded = Parent(offsetType, null, lengths);
        Assert.Equal(limit, unpadded.Bytes().Length);
        Assert.Equal(unpadded.Bytes(), unpadded.Written());

        foreach (var alignment in new[] { 2, 4, 8 })
        {
            var padding = Padding(itemsStart, alignment) + (count == 1 ? 0 : Padding(first, alignment));
            Assert.NotEqual(0, padding);

            var tooLong = Parent(offsetType, alignment, lengths);
            AssertTooLong(tooLong.Bytes, offsetType, limit + padding);
            AssertTooLong(() => tooLong.Sized().GetByteLength(), offsetType, limit + padding);
            AssertTooLong(() => tooLong.Written(), offsetType, limit + padding);

            lengths[^1] -= padding;
            var fits = Parent(offsetType, alignment, lengths);
            lengths[^1] += padding;

            var bytes = fits.Bytes();
            Assert.Equal(limit, bytes.Length);
            Assert.Equal(bytes, fits.Written());
            Assert.Equal(fits, Read.Table(bytes, fits));
        }
    }

    [Theory]
    [InlineData(2)]
    [InlineData(4)]
    [InlineData(8)]
    public void PaddingCanMakeAnItemLongerThanIntMaxValue(int alignment)
    {
        using var memory = new LargeItem();
        var item = NestedTable.FromBytes(memory.Memory);
        var builder = new TableBuilder(1);

        var error = Assert.Throws<BuildException>(() => builder.SetVector([item, item], alignment));

        // One offset, the count, two ends and two items, with one byte of padding between them
        Assert.Equal(BuildErrorKind.TooLong, error.Kind);
        Assert.Equal(4 * sizeof(uint) + 2L * int.MaxValue + 1, error.Length);

        builder.SetVector([], alignment);
        Assert.Equal([4, 0, 0, 0, 0, 0, 0, 0], builder.ToArray());
    }

    /// <summary>
    /// An item whose own length is exactly what its offset type addresses, 255 or 65,535 bytes, isn't
    /// charged for the padding after it, which lies within its end in a parent of a wider offset
    /// type: the builder and the sizer accept it, and the item is read within its end, padding
    /// included. A byte longer, the item is rejected for its own offset type.
    /// </summary>
    [Theory]
    [InlineData(OffsetType.UInt8, OffsetType.UInt16)]
    [InlineData(OffsetType.UInt8, OffsetType.UInt32)]
    [InlineData(OffsetType.UInt16, OffsetType.UInt32)]
    public void AnItemAtItsOffsetTypesLimitIsntChargedForThePaddingAfterIt(OffsetType item, OffsetType parent)
    {
        var limit = (int)item.MaxValue;
        foreach (var alignment in new[] { 2, 4, 8 })
        {
            var table = Parent(parent, alignment, [limit, limit], item);
            var bytes = table.Bytes();
            Assert.Equal(bytes, table.Written());
            Assert.Equal(table, Read.Table(bytes, table));

            // 255 and 65,535 are odd, so every alignment pads the first item, by a byte for 2
            var reader = new TableReader(bytes, table.Layout.ToTableLayout());
            var vector = reader.GetVector(reader.RootOffset(1));
            Assert.Equal(limit + Padding(limit, alignment), vector.Get(0).Length);
            Assert.Equal(limit, vector.Get(1).Length);

            var tooLong = Parent(parent, alignment, [limit + 1, limit], item);
            AssertTooLong(tooLong.Bytes, item, limit + 1, index: 0);
            AssertTooLong(() => tooLong.Sized().GetByteLength(), item, limit + 1, index: 0);
        }
    }

    /// <summary>
    /// A writer whose sizer didn't count an aligned vector's padding, as one that added the vector
    /// without <c>AddTable()</c> before each item, throws for the padding that ends past the table
    /// and writes nothing, so the calls of an unpadded vector then write the table that was sized.
    /// The items here have no fields and so no bytes, which leaves no room after the vector's ends.
    /// </summary>
    [Fact]
    public void AnAlignedVectorThatWasntSizedThrowsBeforeWritingAnything()
    {
        var table = new Table(
            Layout.Headerless(OffsetType.UInt8),
            new Scalar(ScalarType.UInt8, 7),
            new VectorField(new Seq<Nested>([Item(), Item()]))
        );
        byte[] expected = [2, 3, 7, 2, 3, 3];
        Assert.Equal(expected, table.Bytes());

        var bytes = new byte[expected.Length];
        bytes.AsSpan().Fill(0xEE);
        var writer = table.Sized().CreateWriter(bytes);
        writer.SetUInt8(0, 7);
        var written = bytes.ToArray();

        // The items would start at byte 6, so the count is padded by 2 bytes, which weren't sized
        var start = Assert.Throws<BuildException>(() => writer.SetVectorAligned(1, 2, 8));
        Assert.Equal(BuildErrorKind.NotAsSized, start.Kind);
        Assert.Equal(written, bytes);

        var vector = writer.SetVector(1, 2);
        writer.EndTable(writer.StartTable(0));
        written = bytes.ToArray();

        // The first item ends at byte 6, so 2 bytes of padding would follow it
        var end = Assert.Throws<BuildException>(() => writer.SetItemEndAligned(vector, 0, 2, 8));
        Assert.Equal(BuildErrorKind.NotAsSized, end.Kind);
        Assert.Equal(written, bytes);

        writer.SetItemEnd(vector, 0);
        writer.EndTable(writer.StartTable(0));

        // The last item isn't padded, so its end is the one that SetItemEnd() writes
        writer.SetItemEndAligned(vector, 1, 2, 8);
        Assert.Equal(expected, writer.Bytes);
    }

    /// <summary>
    /// External memory can be longer than a .NET array. Give its length without allocating
    /// 2 GiB of bytes that the oversized vector cannot use.
    /// </summary>
    private sealed class LargeItem : MemoryManager<byte>
    {
        public override Memory<byte> Memory => CreateMemory(int.MaxValue);

        public override Span<byte> GetSpan() => throw new NotSupportedException();

        public override MemoryHandle Pin(int elementIndex = 0) => throw new NotSupportedException();

        public override void Unpin() { }

        protected override void Dispose(bool disposing) { }
    }

    /// <summary>A headerless item of uint8 offsets with the fields, nested from its builder</summary>
    private static Nested Item(params Field[] fields) => new(Source.Builder, new Table(Layout.Headerless(OffsetType.UInt8), fields));

    /// <summary>
    /// A headerless table of a uint8 and a vector with the alignment, if any, whose items have the
    /// lengths in bytes and the offset type, the table's own unless it's given
    /// </summary>
    private static Table Parent(OffsetType offsetType, int? alignment, int[] lengths, OffsetType? item = null)
    {
        var items = lengths.Select(length => new Nested(Source.Builder, Filled(item ?? offsetType, length)));

        return new Table(
            Layout.Headerless(offsetType),
            new Scalar(ScalarType.UInt8, 7),
            new VectorField(new Seq<Nested>(items), alignment)
        );
    }

    /// <summary>A headerless table of <paramref name="length"/> bytes: its offset, and a count and bytes that fill it</summary>
    private static Table Filled(OffsetType offsetType, int length) =>
        new(Layout.Headerless(offsetType), new ArrayField(ScalarType.UInt8, new ulong[length - 2 * offsetType.Size]));

    private static int Padding(int offset, int alignment) => (alignment - offset % alignment) % alignment;

    /// <summary>Asserts that the table is rejected as too long for the offset type, at the vector, its field 1, unless another index is given</summary>
    private static void AssertTooLong(Func<object> build, OffsetType offsetType, long length, int index = 1)
    {
        var error = Assert.Throws<BuildException>(build);
        Assert.Equal((BuildErrorKind.TooLong, index, offsetType, length), (error.Kind, error.Index, error.OffsetType, error.Length));
    }
}
