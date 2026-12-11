using System.Buffers.Binary;
using System.Text;

namespace Tafla.Benchmarks.Tests;

// The builders suite's rows are those of the other languages' suites of nested builders. Each way of
// writing a shape writes the same bytes, which read back as the shape, as RoundTripTests checks with
// the benchmarks' checks, which share the static Sink.
public class BuildersTests
{
    /// <summary>Every row of the other languages' suites, in their order</summary>
    private static readonly string[] Rows =
    [
        "chain of 10 builders",
        "chain of 10 tables in place",
        "chain of 200 builders",
        "chain of 200 tables in place",
        "chain of 400 builders",
        "chain of 400 tables in place",
        "deep tree (depth 12, fanout 2) of builders",
        "deep tree (depth 12, fanout 2) in place",
        "wide tree (depth 4, fanout 10) of builders",
        "wide tree (depth 4, fanout 10) in place",
        "vector of 100,000 builders of a uint32",
        "vector of 100,000 tables of a uint32 in place",
        "vector of 5,000 builders of a string",
        "vector of 5,000 tables of a string in place",
        "padded nesting of depth 1 from builders",
        "padded nesting of depth 1 in place",
        "padded nesting of depth 10 from builders",
        "padded nesting of depth 10 in place",
        "padded nesting of depth 100 from builders",
        "padded nesting of depth 100 in place",
        "padded nesting of depth 400 from builders",
        "padded nesting of depth 400 in place",
        "table of 1,000 uint8 arrays of 63 B from builders",
        "table of 1,000 uint8 arrays of 63 B in place",
        "table of 1,000 uint8 arrays of 255 B from builders",
        "table of 1,000 uint8 arrays of 255 B in place",
        "table of 100 int16 arrays of 1,000 from builders",
        "table of 100 int16 arrays of 1,000 in place",
        "table of 100 float64 arrays of 1,000 from builders",
        "table of 100 float64 arrays of 1,000 in place",
        "table of 2,000 strings of 63 B from builders",
        "table of 2,000 strings of 63 B in place",
        "table of 2,000 strings of 64 B from builders",
        "table of 2,000 strings of 64 B in place",
        "table of 2,000 strings of 255 B from builders",
        "table of 2,000 strings of 255 B in place",
        "table of 2,000 strings of 256 B from builders",
        "table of 2,000 strings of 256 B in place",
        "padded document of 1,000 rows from builders",
        "padded document of 1,000 rows in place",
        "table of 16 strings of 8 B from builders",
        "table of 16 strings of 8 B in place",
        "table of 100 strings of 8 B from builders",
        "table of 100 strings of 8 B in place",
        "table of 20,000 strings of 8 B from builders",
        "table of 20,000 strings of 8 B in place",
        "vector of 5,000 tables of 32 B from builders",
        "vector of 5,000 tables of 32 B in place",
        "vector of 1,000 tables of 512 B from builders",
        "vector of 1,000 tables of 512 B in place",
        "table of 20,000 uint32s from builders",
        "table of 20,000 uint32s in place",
        "rejected vector of 2,000 tables of 1,000 B from builders",
        "rejected vector of 2,000 tables of 1,000 B in place",
    ];

    /// <summary>The rows that run only with <c>--long</c></summary>
    private static readonly string[] LongRows =
    [
        "vector of 100,000 builders of a uint32",
        "vector of 100,000 tables of a uint32 in place",
    ];

    [Fact]
    public void HasTheOtherLanguagesRows()
    {
        Assert.Equal(Rows, Builders.All(includeLong: true).Select(benchmark => benchmark.Name));
        Assert.Equal(Rows.Except(LongRows), Builders.All(includeLong: false).Select(benchmark => benchmark.Name));
    }

    [Fact]
    public void WritesEachShapeInItsSize()
    {
        Assert.Equal(1_228, new ChainOfBuilders(10).Write().Length);
        Assert.Equal(22_508, new ChainOfBuilders(200).Write().Length);
        Assert.Equal(44_908, new ChainOfBuilders(400).Write().Length);
        Assert.Equal(294_888, new TreeOfBuilders(12, 2).Write().Length);
        Assert.Equal(542_216, new TreeOfBuilders(4, 10).Write().Length);
        Assert.Equal(1_200_008, new UInt32Builders(100_000).Write().Length);
        Assert.Equal(1_600_008, new StringBuilders(5_000).Write().Length);
        Assert.Equal(104_080, new PaddedFromBuilders(1).Write().Length);
        Assert.Equal(104_224, new PaddedFromBuilders(10).Write().Length);
        Assert.Equal(105_664, new PaddedFromBuilders(100).Write().Length);
        Assert.Equal(110_464, new PaddedFromBuilders(400).Write().Length);

        Assert.Equal(71_004, new TableFromBuilder<UInt8Arrays>(new(1_000, TableShapes.BytesOf(63))).Write().Length);
        Assert.Equal(263_004, new TableFromBuilder<UInt8Arrays>(new(1_000, TableShapes.BytesOf(255))).Write().Length);
        Assert.Equal(200_804, new TableFromBuilder<Int16Arrays>(new(100)).Write().Length);
        Assert.Equal(801_216, new TableFromBuilder<Float64Arrays>(new(100)).Write().Length);
        Assert.Equal(142_004, new TableFromBuilder<Strings>(new(2_000, TableShapes.StringOf(63))).Write().Length);
        Assert.Equal(144_004, new TableFromBuilder<Strings>(new(2_000, TableShapes.StringOf(64))).Write().Length);
        Assert.Equal(526_004, new TableFromBuilder<Strings>(new(2_000, TableShapes.StringOf(255))).Write().Length);
        Assert.Equal(528_004, new TableFromBuilder<Strings>(new(2_000, TableShapes.StringOf(256))).Write().Length);
        Assert.Equal(12_040, new PaddedDocumentFromBuilder().Write().Length);
        Assert.Equal(260, new TableFromBuilder<Strings>(new(16, TableShapes.ShortString)).Write().Length);
        Assert.Equal(1_604, new TableFromBuilder<Strings>(new(100, TableShapes.ShortString)).Write().Length);
        Assert.Equal(320_004, new TableFromBuilder<Strings>(new(20_000, TableShapes.ShortString)).Write().Length);
        Assert.Equal(180_008, new VectorFromBuilders<SmallTables>(5_000, default).Write().Length);
        Assert.Equal(516_008, new VectorFromBuilders<LargeTables>(1_000, default).Write().Length);
        Assert.Equal(160_004, new TableFromBuilder<UInt32s>(new(20_000)).Write().Length);
    }

    [Fact]
    public void RejectsTheVectorTooLongForUInt16Offsets()
    {
        // Each way checks that the builder threw its error for a table too long for uint16 offsets
        Assert.Empty(new RejectedVectorFromBuilders().Write());
        Assert.Empty(new RejectedVectorInPlace().Write());
    }

    [Fact]
    public void RejectionChecksFailForOtherErrors()
    {
        var tooManyFields = new TableBuilder(0, TableShapes.UInt16Layout);
        Assert.Throws<BuildException>(() => TableShapes.Rejected(tooManyFields, static table => table.SetUInt8(1)));

        // Too long for uint16 offsets too, but at a length that isn't the rejected vector's
        var tooLong = new TableBuilder(1, TableShapes.UInt16Layout);
        var array = new byte[70_000];
        Assert.Throws<BuildException>(() => TableShapes.Rejected((tooLong, array), static state => state.tooLong.SetUInt8Array(state.array)));

        var written = new TableBuilder(1, TableShapes.UInt16Layout);
        Assert.Throws<InvalidOperationException>(() => TableShapes.Rejected(written, static table => table.SetUInt8(1)));
    }

    [Fact]
    public void ChecksReadEveryNodeOfTheTree()
    {
        var tree = new TreeInPlace(4, 10);
        Assert.True(tree.Reads(tree.Write()));

        // The string of the last of the 10,000 leaves, which the check reads last
        var lastLeaf = tree.Write();
        var leaf = LastNode(lastLeaf, 4);
        var text = leaf + lastLeaf.AsSpan(leaf).IndexOf(Encoding.UTF8.GetBytes(NestedShapes.LeafString));
        lastLeaf[text + NestedShapes.LeafString.Length - 1] = (byte)'x';
        Assert.False(tree.Reads(lastLeaf));

        // The level of the last node of level 1, below the root's children and theirs
        var interior = tree.Write();
        var node = LastNode(interior, 3);
        var level = node + new TableReader(interior.AsSpan(node)).FieldOffset(0, 0);
        Assert.Equal(1u, BinaryPrimitives.ReadUInt32LittleEndian(interior.AsSpan(level)));
        BinaryPrimitives.WriteUInt32LittleEndian(interior.AsSpan(level), 2);
        Assert.False(tree.Reads(interior));
    }

    /// <summary>
    /// The position in the bytes of a tree written in place of its last node <paramref name="levels"/>
    /// below the root: the last item of the vector of the last item of the root's vector, and so on
    /// </summary>
    private static int LastNode(byte[] bytes, int levels)
    {
        ReadOnlySpan<byte> node = bytes;
        for (var level = 0; level < levels; level++)
        {
            var reader = new TableReader(node);
            var vector = reader.GetVector(reader.FieldOffset(0, 1));
            node = vector.GetInPlace(vector.Count - 1);
        }

        // An item read in place spans the bytes from its start to their end
        return bytes.Length - node.Length;
    }
}
