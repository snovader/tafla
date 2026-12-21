using ArrayPositions;
using CsCheck;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.GeneratedDescriptions;
using static Tafla.Tests.Generated.Values;

namespace Tafla.Tests.Generated;

/// <summary>Independent arrays of different widths in the items of a vector.</summary>
public class ArrayPositionTests
{
    private static readonly Gen<SeriesFields> Series = Gen.Select(
        UInt8s,
        ArraysOf(Float64s),
        ArraysOf(Int64s),
        ArraysOf(UInt16s),
        (channel, samples, times, flags) => new SeriesFields
        {
            Channel = channel,
            Samples = samples,
            Timestamps = times,
            Flags = flags
        }
    );

    public static readonly GeneratedMessage TraceMessage = new GeneratedMessage<TraceFields>(
        "array_positions.Trace",
        Gen.Select(
            Gen.Bool,
            Strings,
            ArraysOf(Series, 4),
            (present, name, series) => new TraceFields { Name = present ? name : null, Series = series }
        ),
        fields => Describe(fields.Name, fields.Series.ToArray().Select(DescribeSeries)),
        fields => fields.Serialize(),
        (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
        (fields, bytes) => fields.SerializeInto(bytes),
        bytes => Describe(new Trace(bytes))
    );

    private static Table Describe(string? name, IEnumerable<TableField> series) =>
        Message(DefaultLayout, name is null ? new Absent() : Of(name), Vector(series));

    private static TableField DescribeSeries(SeriesFields series) =>
        Nested(Of(series.Channel), Of(series.Samples.Span), Of(series.Timestamps.Span), Of(series.Flags.Span));

    private static Table Describe(Trace trace)
    {
        var series = new List<TableField>();
        foreach (var item in trace.Series)
        {
            series.Add(Nested(Of(item.Channel), Of(item.Samples), Of(item.Timestamps), Of(item.Flags)));
        }

        return Describe(trace.Name, series);
    }

    [Fact]
    public void RepeatedArraysPastTheMaximumLengthFailBeforeWriting()
    {
        // Count 2 GiB of samples without allocating that much input.
        var item = new SeriesFields { Channel = 1, Samples = new double[65536], Timestamps = default, Flags = default };
        var trace = new TraceFields { Series = Enumerable.Repeat(item, 4096).ToArray() };
        byte[] destination = [0xAF];
        var buffer = new BoundedBufferWriter(1);

        var error = Assert.Throws<BuildException>(() => trace.Serialize());
        Assert.Equal(BuildErrorKind.TooLong, error.Kind);
        Assert.True(error.Length > Array.MaxLength);
        Assert.Equal(error.Length, Assert.Throws<BuildException>(() => trace.SerializeInto(destination)).Length);
        Assert.Equal(error.Length, Assert.Throws<BuildException>(() => trace.SerializeTo(buffer)).Length);
        Assert.Equal(0xAF, destination[0]);
        Assert.True(buffer.Written.IsEmpty);
    }
}
