using System.Buffers;
using System.Buffers.Binary;
using FixedVectors;

namespace Tafla.Tests.Generated;

/// <summary>
/// The 32-, 33-, 128- and 129-byte items of rust/gen/tests/fixed_vectors.tafla, on either side of the size
/// limit, which each table takes from the start of the same rows. Optional vectors hold the rows in the other
/// order than required ones, so that a writer of one vector's items in another's place fails.
/// </summary>
public class FixedVectorTests
{
    private static readonly byte[][] Rows =
    [
        Enumerable.Range(0, 125).Select(i => (byte)i).ToArray(),
        Enumerable.Range(0, 125).Select(i => (byte)(255 - i)).ToArray()
    ];

    private static readonly byte[][] Reversed = [Rows[1], Rows[0]];

    [Theory]
    [InlineData(null, 0)]
    [InlineData(0, 2)]
    [InlineData(2, null)]
    public void AllThreeSerializersWriteTheBuildersBytes(int? optional32Count, int? optional128Count)
    {
        var optional32 = Rows.Select(ToAt32).ToArray();
        var optional128 = Rows.Select(ToAt128).ToArray();
        var fields = new BatchFields
        {
            Optional32 = optional32Count is int count32
                ? optional32.AsMemory(0, count32)
                : (ReadOnlyMemory<At32Fields>?)null,
            At32 = Reversed.Select(ToAt32).ToArray(),
            Past32 = Reversed.Select(ToPast32).ToArray(),
            Optional128 = optional128Count is int count128
                ? optional128.AsMemory(0, count128)
                : (ReadOnlyMemory<At128Fields>?)null,
            At128 = Reversed.Select(ToAt128).ToArray(),
            Past128 = Reversed.Select(row => new Past128ByteItemLimitFields { Value = new TaggedBlock(row) }).ToArray()
        };

        var builder = new TableBuilder(6);
        SetRows(builder, Rows, optional32Count, 3, SetAt32);
        SetRows(builder, Reversed, Reversed.Length, 3, SetAt32);
        SetRows(builder, Reversed, Reversed.Length, 3, SetPast32);
        SetRows(builder, Rows, optional128Count, 1, SetAt128);
        SetRows(builder, Reversed, Reversed.Length, 1, SetAt128);
        SetRows(builder, Reversed, Reversed.Length, 1, (item, row) => item.SetStruct(row));

        var batch = new Batch(AssertWrites(builder.ToArray(), fields.Serialize, fields.SerializeInto, fields.SerializeTo));
        Assert.Equal(optional32Count.HasValue, batch.HasOptional32);
        Assert.Equal(optional32Count ?? 0, batch.Optional32.Count);
        Assert.Equal(optional128Count.HasValue, batch.HasOptional128);
        Assert.Equal(optional128Count ?? 0, batch.Optional128.Count);
        Assert.Equal(Reversed.Length, batch.At32.Count);
        Assert.Equal(Reversed.Length, batch.Past32.Count);
        Assert.Equal(Reversed.Length, batch.At128.Count);
        Assert.Equal(Reversed.Length, batch.Past128.Count);
        for (var i = 0; i < batch.Optional32.Count; i++)
        {
            Assert.Equal(optional32[i], Read(batch.Optional32[i]));
        }

        for (var i = 0; i < batch.Optional128.Count; i++)
        {
            Assert.Equal(new Block(Rows[i]), batch.Optional128[i].Value);
        }

        for (var i = 0; i < Reversed.Length; i++)
        {
            Assert.Equal(ToAt32(Reversed[i]), Read(batch.At32[i]));
            Assert.Equal(ToPast32(Reversed[i]), Read(batch.Past32[i]));
            Assert.Equal(new Block(Reversed[i]), batch.At128[i].Value);
            Assert.Equal(new TaggedBlock(Reversed[i]), batch.Past128[i].Value);
        }
    }

    /// <summary>
    /// Pair's two vectors of 128-byte items take 264 bytes with their offsets, just past the 256 from which the
    /// serializers share one loop per item type.
    /// </summary>
    [Theory]
    [InlineData(null)]
    [InlineData(0)]
    [InlineData(2)]
    public void SerializersOfTablesJustPastTheSharedLoopsWriteTheBuildersBytes(int? optionalCount)
    {
        var optional = Rows.Select(ToAt128).ToArray();
        var fields = new PairFields
        {
            OptionalItems = optionalCount is int count ? optional.AsMemory(0, count) : (ReadOnlyMemory<At128Fields>?)null,
            RequiredItems = Reversed.Select(ToAt128).ToArray()
        };

        var builder = new TableBuilder(2);
        SetRows(builder, Rows, optionalCount, 1, SetAt128);
        SetRows(builder, Reversed, Reversed.Length, 1, SetAt128);

        var pair = new Pair(AssertWrites(builder.ToArray(), fields.Serialize, fields.SerializeInto, fields.SerializeTo));
        Assert.Equal(optionalCount.HasValue, pair.HasOptionalItems);
        Assert.Equal(optionalCount ?? 0, pair.OptionalItems.Count);
        Assert.Equal(Reversed.Length, pair.RequiredItems.Count);
        for (var i = 0; i < pair.OptionalItems.Count; i++)
        {
            Assert.Equal(new Block(Rows[i]), pair.OptionalItems[i].Value);
        }

        for (var i = 0; i < Reversed.Length; i++)
        {
            Assert.Equal(new Block(Reversed[i]), pair.RequiredItems[i].Value);
        }
    }

    /// <summary>
    /// Asserts that each serializer writes <paramref name="expected"/>, <c>SerializeInto()</c> over bytes of
    /// 0xff, and returns the bytes that it wrote.
    /// </summary>
    private static byte[] AssertWrites(
        byte[] expected,
        Func<byte[]> serialize,
        Func<byte[], int> serializeInto,
        Func<IBufferWriter<byte>, int> serializeTo)
    {
        Assert.Equal(expected, serialize());

        var target = new byte[expected.Length];
        Array.Fill(target, (byte)0xff);
        Assert.Equal(expected.Length, serializeInto(target));
        Assert.Equal(expected, target);

        var buffer = new ArrayBufferWriter<byte>();
        Assert.Equal(expected.Length, serializeTo(buffer));
        Assert.True(buffer.WrittenSpan.SequenceEqual(expected));

        return target;
    }

    private static At32Fields ToAt32(byte[] row) => new()
    {
        X = BinaryPrimitives.ReadUInt64LittleEndian(row),
        Y = BinaryPrimitives.ReadUInt64LittleEndian(row.AsSpan(8)),
        Z = BinaryPrimitives.ReadUInt32LittleEndian(row.AsSpan(16))
    };

    private static At128Fields ToAt128(byte[] row) => new() { Value = new Block(row) };

    private static Past32Fields ToPast32(byte[] row) => new()
    {
        X = BinaryPrimitives.ReadUInt64LittleEndian(row),
        Y = BinaryPrimitives.ReadUInt64LittleEndian(row.AsSpan(8)),
        Z = new Tagged(row.AsSpan(16))
    };

    private static At32Fields Read(At32 item) => new() { X = item.X, Y = item.Y, Z = item.Z };

    private static Past32Fields Read(Past32 item) => new() { X = item.X, Y = item.Y, Z = item.Z };

    private static void SetAt32(TableBuilder.Item item, byte[] row)
    {
        var fields = ToAt32(row);
        item.SetUInt64(fields.X);
        item.SetUInt64(fields.Y);
        item.SetUInt32(fields.Z);
    }

    private static void SetPast32(TableBuilder.Item item, byte[] row)
    {
        var fields = ToPast32(row);
        item.SetUInt64(fields.X);
        item.SetUInt64(fields.Y);
        item.SetStruct(row.AsSpan(16, 5));
    }

    private static void SetAt128(TableBuilder.Item item, byte[] row) => item.SetStruct(row.AsSpan(0, 124));

    /// <summary>
    /// Sets a vector of the tables of the first <paramref name="count"/> of <paramref name="rows"/>, or leaves
    /// it absent.
    /// </summary>
    private static void SetRows(
        TableBuilder builder,
        byte[][] rows,
        int? count,
        int fields,
        Action<TableBuilder.Item, byte[]> set)
    {
        if (count is int length)
        {
            builder.SetVector(length, fields, (item, i) => set(item, rows[i]));
        }
        else
        {
            builder.SetAbsent();
        }
    }
}
