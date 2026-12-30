using ArrayPositions;
using CsCheck;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.GeneratedDescriptions;
using static Tafla.Tests.Generated.Values;

namespace Tafla.Tests.Generated;

/// <summary>Independent arrays of different widths in the items of a vector and in a field's table.</summary>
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

    private static readonly Gen<SummaryFields> Summaries = Gen.Select(
        ArraysOf(Int64s),
        ArraysOf(UInt32s),
        ArraysOf(Float16s),
        ArraysOf(Int8s),
        (totals, counts, ratios, levels) => new SummaryFields
        {
            Totals = totals,
            Counts = counts,
            Ratios = ratios,
            Levels = levels
        }
    );

    public static readonly GeneratedMessage TraceMessage = new GeneratedMessage<TraceFields>(
        "array_positions.Trace",
        Gen.Select(
            Gen.Bool,
            Strings,
            ArraysOf(Series, 4),
            Summaries,
            (present, name, series, summary) =>
                new TraceFields
                {
                    Name = present ? name : null,
                    Series = series,
                    Summary = summary
                }
        ),
        fields => Describe(fields.Name, fields.Series.ToArray().Select(DescribeSeries), DescribeSummary(fields.Summary)),
        fields => fields.Serialize(),
        (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
        (fields, bytes) => fields.SerializeInto(bytes),
        bytes => Describe(new Trace(bytes))
    );

    private static Table Describe(string? name, IEnumerable<TableField> series, TableField summary) =>
        Message(DefaultLayout, name is null ? new Absent() : Of(name), Vector(series), summary);

    private static TableField DescribeSeries(SeriesFields series) =>
        Nested(Of(series.Channel), Of(series.Samples.Span), Of(series.Timestamps.Span), Of(series.Flags.Span));

    private static TableField DescribeSummary(SummaryFields summary) =>
        Nested(Of(summary.Totals.Span), Of(summary.Counts.Span), Of(summary.Ratios.Span), Of(summary.Levels.Span));

    private static Table Describe(Trace trace)
    {
        var series = new List<TableField>();
        foreach (var item in trace.Series)
        {
            series.Add(Nested(Of(item.Channel), Of(item.Samples), Of(item.Timestamps), Of(item.Flags)));
        }

        var summary = trace.Summary;
        return Describe(
            trace.Name,
            series,
            Nested(Of(summary.Totals), Of(summary.Counts), Of(summary.Ratios), Of(summary.Levels))
        );
    }

    private static readonly Gen<PacketFields> Packets = Gen.Select(
        UInt8s,
        ArraysOf(Float64s),
        ArraysOf(UInt8s),
        (channel, samples, flags) => new PacketFields { Channel = channel, Samples = samples, Flags = flags }
    );

    public static readonly GeneratedMessage PacketListMessage = new GeneratedMessage<PacketListFields>(
        "array_positions.PacketList",
        Gen.Select(
            UInt8s,
            UInt16s,
            ArraysOf(Packets, 5),
            (tag, source, packets) => new PacketListFields { Tag = tag, Source = source, Packets = packets }
        ),
        fields => Describe(fields.Tag, fields.Source, fields.Packets.ToArray().Select(packet =>
            DescribePacket(packet.Channel, packet.Samples.Span, packet.Flags.Span))),
        fields => fields.Serialize(),
        (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
        (fields, bytes) => fields.SerializeInto(bytes),
        bytes =>
        {
            var message = new PacketList(bytes);
            var packets = new List<Nested>();
            foreach (var packet in message.Packets)
            {
                packets.Add(DescribePacket(packet.Channel, packet.Samples, packet.Flags));
            }
            return Describe(message.Tag, message.Source, packets);
        }
    );

    private static Nested DescribePacket(byte channel, ReadOnlySpan<double> samples, ReadOnlySpan<byte> flags) =>
        new(Source.Builder, new Table(Layout.Headerless(OffsetType.UInt8), Of(channel), Of(samples), Of(flags)));

    private static Table Describe(byte tag, ushort source, IEnumerable<Nested> packets) =>
        Message(new Layout(true, false, OffsetType.UInt16), Of(tag), Of(source), new VectorField(new Seq<Nested>(packets), 8));

    /// <summary>
    /// A packet's sample is aligned to 8 from the packet's own start, wherever the packet lies in the
    /// list, so it starts at the packet's byte 8, and it and the flags' count leave 238 bytes of the
    /// 255 that the packet's uint8 offsets address. The list aligns its packets to 8 from its own
    /// start: its 17 bytes of header, offsets, tag, source, count and ends are padded to 24, before
    /// the count, and the first packet to 256, which the list pays for and not the packet, whose own
    /// length is checked before that padding. The last packet has none after it.
    /// </summary>
    [Fact]
    public void ChecksEachPacketAfterArrayPaddingAndBeforeVectorPadding()
    {
        var packet = new PacketFields { Channel = 3, Samples = new double[] { 1.5 }, Flags = new byte[238] };
        PacketFields[] packets = [packet, packet];
        var fields = new PacketListFields { Tag = 1, Source = 2, Packets = packets };
        var bytes = fields.Serialize();
        Assert.Equal(24 + 256 + 255, bytes.Length);
        Assert.Equal(Describe(fields.Tag, fields.Source, packets.Select(item => DescribePacket(item.Channel, item.Samples.Span, item.Flags.Span))).Bytes(), bytes);
        Assert.Equal(1.5, new PacketList(bytes).Packets[0].Samples[0]);
        Assert.Equal(1.5, new PacketList(bytes).Packets[1].Samples[0]);
        Assert.Equal(238, new PacketList(bytes).Packets[1].Flags.Length);

        packets[1] = packet with { Flags = new byte[239] };
        byte[] destination = [0xAF];
        var buffer = new BoundedBufferWriter(1);
        var error = Assert.Throws<BuildException>(() => fields.Serialize());
        Assert.Equal(BuildErrorKind.TooLong, error.Kind);
        Assert.Equal(OffsetType.UInt8, error.OffsetType);
        Assert.Equal(256, error.Length);
        Assert.Equal(error.Length, Assert.Throws<BuildException>(() => fields.SerializeInto(destination)).Length);
        Assert.Equal(error.Length, Assert.Throws<BuildException>(() => fields.SerializeTo(buffer)).Length);
        Assert.Equal(0xAF, destination[0]);
        Assert.True(buffer.Written.IsEmpty);
    }

    [Fact]
    public void RepeatedArraysPastTheMaximumLengthFailBeforeWriting()
    {
        // Count 2 GiB of samples without allocating that much input.
        var item = new SeriesFields { Channel = 1, Samples = new double[65536], Timestamps = default, Flags = default };
        var trace = new TraceFields { Series = Enumerable.Repeat(item, 4096).ToArray(), Summary = default };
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
