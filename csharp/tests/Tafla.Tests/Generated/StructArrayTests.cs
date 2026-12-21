using System.Buffers;
using CsCheck;
using StructArrays;
using Tafla.Tests.Tables;

namespace Tafla.Tests.Generated;

/// <summary>
/// Each struct reads from the start of the same 16 bytes. Compare arrays with the bytes of their
/// elements written individually, so that the comparison includes the bits of zeros and NaNs.
/// </summary>
public class StructArrayTests
{
    [Fact]
    public void AllThreeWritersAndTheViewsPreserveEveryBit() =>
        Gen.Select(Gen.Byte.Array[16, 16].Array[0, 32], Gen.Int[0, 7]).Check(sample =>
            CheckArrays(sample.Item1, sample.Item2)
        );

    [Fact]
    public void EmptyAndShortArraysRoundTripAtEveryAlignment()
    {
        // A float32 negative zero and NaN, then a float64 NaN with a payload or negative zero.
        byte[][] rows =
        [
            Convert.FromHexString("000000803412C07F341200000000F87F"),
            Convert.FromHexString("80FFFF7F000000800000000000000080")
        ];

        for (var count = 0; count <= rows.Length; count++)
        {
            for (var offset = 0; offset < 8; offset++)
            {
                CheckArrays(rows[..count], offset);
            }
        }
    }

    private static void CheckArrays(byte[][] rows, int offset)
    {
        var pairs = rows.Select(row => new BytePair(row)).ToArray();
        var shorts = rows.Select(row => new ShortTriple(row)).ToArray();
        var words = rows.Select(row => new Word(row)).ToArray();
        var points = rows.Select(row => new Point(row)).ToArray();
        var measurements = rows.Select(row => new Measurement(row)).ToArray();
        var fields = new SamplesFields
        {
            Pairs = pairs,
            Shorts = shorts,
            Words = words,
            Points = points,
            Measurements = measurements,
        };

        var pairsBytes = pairs.SelectMany(item => item.Serialize()).ToArray();
        var shortsBytes = shorts.SelectMany(item => item.Serialize()).ToArray();
        var wordsBytes = words.SelectMany(item => item.Serialize()).ToArray();
        var pointsBytes = points.SelectMany(item => item.Serialize()).ToArray();
        var measurementsBytes = measurements.SelectMany(item => item.Serialize()).ToArray();

        Assert.Equal(pairsBytes, BytePair.SerializeArray(pairs));
        Assert.Equal(shortsBytes, ShortTriple.SerializeArray(shorts));
        Assert.Equal(wordsBytes, Word.SerializeArray(words));
        Assert.Equal(pointsBytes, Point.SerializeArray(points));
        Assert.Equal(measurementsBytes, Measurement.SerializeArray(measurements));

        var builder = new TableBuilder(5);
        builder.SetStructArray(pairsBytes, BytePair.Size, BytePair.Alignment);
        builder.SetStructArray(shortsBytes, ShortTriple.Size, ShortTriple.Alignment);
        builder.SetStructArray(wordsBytes, Word.Size, Word.Alignment);
        builder.SetStructArray(pointsBytes, Point.Size, Point.Alignment);
        builder.SetStructArray(measurementsBytes, Measurement.Size, Measurement.Alignment);

        var expected = builder.ToArray();
        Assert.Equal(expected, fields.Serialize());
        var buffer = new ArrayBufferWriter<byte>();
        Assert.Equal(expected.Length, fields.SerializeTo(buffer));
        Assert.Equal(expected, buffer.WrittenSpan.ToArray());

        var bytes = new byte[expected.Length + offset];
        bytes.AsSpan().Fill(0xA5);
        Assert.Equal(expected.Length, fields.SerializeInto(bytes));
        Assert.Equal(expected, bytes[..expected.Length]);

        // A view reads unaligned bytes. Its ToArray() result must survive reuse of those bytes.
        bytes.AsSpan(0, expected.Length).CopyTo(bytes.AsSpan(offset));
        var samples = new Samples(bytes.AsSpan(offset));
        var readPairs = samples.Pairs.ToArray();
        var readShorts = samples.Shorts.ToArray();
        var readWords = samples.Words.ToArray();
        var readPoints = samples.Points.ToArray();
        var readMeasurements = samples.Measurements.ToArray();
        bytes.AsSpan().Clear();

        Assert.Equal(pairsBytes, readPairs.SelectMany(item => item.Serialize()).ToArray());
        Assert.Equal(shortsBytes, readShorts.SelectMany(item => item.Serialize()).ToArray());
        Assert.Equal(wordsBytes, readWords.SelectMany(item => item.Serialize()).ToArray());
        Assert.Equal(pointsBytes, readPoints.SelectMany(item => item.Serialize()).ToArray());
        Assert.Equal(measurementsBytes, readMeasurements.SelectMany(item => item.Serialize()).ToArray());
    }
}
