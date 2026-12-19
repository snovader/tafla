using System.Buffers;
using FixedVectors;

namespace Tafla.Tests.Generated;

/// <summary>The 128- and 129-byte items of tests/vectors.tafla, on either side of the size limit.</summary>
public class FixedVectorTests
{
    [Theory]
    [InlineData(null)]
    [InlineData(0)]
    [InlineData(2)]
    public void AllThreeSerializersWriteTheBuildersBytes(int? optionalCount)
    {
        var values = new[]
        {
            Enumerable.Range(0, 125).Select(i => (byte)i).ToArray(),
            Enumerable.Range(0, 125).Select(i => (byte)(255 - i)).ToArray()
        };
        var small = values.Select(bytes => new SmallFields { Value = new Block(bytes) }).ToArray();
        var fields = new BatchFields
        {
            Optional = optionalCount is int count ? small.AsMemory(0, count) : (ReadOnlyMemory<SmallFields>?)null,
            Small = small,
            Large = values.Select(bytes => new LargeFields { Value = new Tagged(bytes) }).ToArray()
        };

        var builder = new TableBuilder(3);
        if (optionalCount is int length)
        {
            builder.SetVector(length, 1, (item, i) => item.SetStruct(values[i].AsSpan(0, 124)));
        }
        else
        {
            builder.SetAbsent();
        }

        builder.SetVector(values.Length, 1, (item, i) => item.SetStruct(values[i].AsSpan(0, 124)));
        builder.SetVector(values.Length, 1, (item, i) => item.SetStruct(values[i]));
        var expected = builder.ToArray();

        Assert.Equal(expected, fields.Serialize());

        var target = new byte[expected.Length];
        Array.Fill(target, (byte)0xff);
        Assert.Equal(expected.Length, fields.SerializeInto(target));
        Assert.Equal(expected, target);

        var buffer = new ArrayBufferWriter<byte>();
        Assert.Equal(expected.Length, fields.SerializeTo(buffer));
        Assert.True(buffer.WrittenSpan.SequenceEqual(expected));

        var batch = new Batch(target);
        Assert.Equal(optionalCount.HasValue, batch.HasOptional);
        Assert.Equal(optionalCount ?? 0, batch.Optional.Count);
        Assert.Equal(values.Length, batch.Small.Count);
        Assert.Equal(values.Length, batch.Large.Count);
        for (var i = 0; i < batch.Optional.Count; i++)
        {
            Assert.Equal(new Block(values[i]), batch.Optional[i].Value);
        }

        for (var i = 0; i < values.Length; i++)
        {
            Assert.Equal(new Block(values[i]), batch.Small[i].Value);
            Assert.Equal(new Tagged(values[i]), batch.Large[i].Value);
        }
    }
}
