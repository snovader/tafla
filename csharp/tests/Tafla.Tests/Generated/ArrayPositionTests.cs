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

    private static readonly Gen<FrameFields> Frames = Gen.Select(
        UInt8s,
        ArraysOf(Float64s),
        ArraysOf(UInt8s),
        (tag, samples, marks) => new FrameFields { Tag = tag, Samples = samples, Marks = marks }
    );

    /// <summary>Tables of uint8 and uint16 offsets in a message of uint32 offsets, as fields and as items.</summary>
    public static readonly GeneratedMessage CaptureMessage = new GeneratedMessage<CaptureFields>(
        "array_positions.Capture",
        Gen.Select(
            Packets,
            Frames,
            ArraysOf(Packets, 4),
            ArraysOf(Frames, 4),
            (packet, frame, packets, frames) =>
                new CaptureFields { Packet = packet, Frame = frame, Packets = packets, Frames = frames }
        ),
        Describe,
        fields => fields.Serialize(),
        (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
        (fields, bytes) => fields.SerializeInto(bytes),
        bytes =>
        {
            var message = new Capture(bytes);
            var packets = new List<Nested>();
            foreach (var packet in message.Packets)
            {
                packets.Add(DescribePacket(packet.Channel, packet.Samples, packet.Flags));
            }

            var frames = new List<Nested>();
            foreach (var frame in message.Frames)
            {
                frames.Add(DescribeFrame(frame.Tag, frame.Samples, frame.Marks));
            }

            return Message(
                DefaultLayout,
                new TableField(DescribePacket(message.Packet.Channel, message.Packet.Samples, message.Packet.Flags), null),
                new TableField(DescribeFrame(message.Frame.Tag, message.Frame.Samples, message.Frame.Marks), null),
                new VectorField(new Seq<Nested>(packets)),
                new VectorField(new Seq<Nested>(frames), 8)
            );
        }
    );

    private static Table Describe(CaptureFields fields) =>
        Message(
            DefaultLayout,
            new TableField(DescribePacket(fields.Packet.Channel, fields.Packet.Samples.Span, fields.Packet.Flags.Span), null),
            new TableField(DescribeFrame(fields.Frame), null),
            new VectorField(new Seq<Nested>(fields.Packets.ToArray().Select(packet =>
                DescribePacket(packet.Channel, packet.Samples.Span, packet.Flags.Span)))),
            new VectorField(new Seq<Nested>(fields.Frames.ToArray().Select(DescribeFrame)), 8)
        );

    private static Nested DescribeFrame(FrameFields frame) => DescribeFrame(frame.Tag, frame.Samples.Span, frame.Marks.Span);

    private static Nested DescribeFrame(byte tag, ReadOnlySpan<double> samples, ReadOnlySpan<byte> marks) =>
        new(Source.Builder, new Table(Layout.Headerless(OffsetType.UInt16), Of(tag), Of(samples), Of(marks)));

    private static readonly Gen<WideFields> Wides = Gen.Select(
        UInt16s,
        ArraysOf(UInt32s),
        (id, values) => new WideFields { Id = id, Values = values }
    );

    private static readonly Gen<BurstFields> BurstTables = Gen.Select(
        UInt32s,
        ArraysOf(Float32s),
        ArraysOf(Int8s),
        (id, samples, marks) => new BurstFields { Id = id, Samples = samples, Marks = marks }
    );

    private static readonly Layout Uint16 = Layout.Headerless(OffsetType.UInt16);

    /// <summary>Tables of the uint16 offsets of their message, and tables of uint32 offsets in it.</summary>
    public static readonly GeneratedMessage BurstsMessage = new GeneratedMessage<BurstsFields>(
        "array_positions.Bursts",
        Gen.Select(
            Wides,
            ArraysOf(Wides, 4),
            BurstTables,
            ArraysOf(BurstTables, 4),
            (wide, wides, first, bursts) => new BurstsFields { Wide = wide, Wides = wides, First = first, Others = bursts }
        ),
        Describe,
        fields => fields.Serialize(),
        (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
        (fields, bytes) => fields.SerializeInto(bytes),
        bytes =>
        {
            var message = new Bursts(bytes);
            var wides = new List<Nested>();
            foreach (var wide in message.Wides)
            {
                wides.Add(DescribeWide(wide.Id, wide.Values));
            }

            var bursts = new List<Nested>();
            foreach (var burst in message.Others)
            {
                bursts.Add(DescribeBurst(burst.Id, burst.Samples, burst.Marks));
            }

            return Message(
                Uint16,
                new TableField(DescribeWide(message.Wide.Id, message.Wide.Values), null),
                new VectorField(new Seq<Nested>(wides), 4),
                new TableField(DescribeBurst(message.First.Id, message.First.Samples, message.First.Marks), null),
                new VectorField(new Seq<Nested>(bursts))
            );
        }
    );

    private static Table Describe(BurstsFields fields) =>
        Message(
            Uint16,
            new TableField(DescribeWide(fields.Wide.Id, fields.Wide.Values.Span), null),
            new VectorField(new Seq<Nested>(fields.Wides.ToArray().Select(wide => DescribeWide(wide.Id, wide.Values.Span))), 4),
            new TableField(DescribeBurst(fields.First.Id, fields.First.Samples.Span, fields.First.Marks.Span), null),
            new VectorField(new Seq<Nested>(fields.Others.ToArray().Select(burst =>
                DescribeBurst(burst.Id, burst.Samples.Span, burst.Marks.Span))))
        );

    private static Nested DescribeWide(ushort id, ReadOnlySpan<uint> values) =>
        new(Source.Builder, new Table(DefaultLayout, Of(id), Of(values)));

    private static Nested DescribeBurst(uint id, ReadOnlySpan<float> samples, ReadOnlySpan<sbyte> marks) =>
        new(Source.Builder, new Table(Uint16, Of(id), Of(samples), Of(marks)));

    /// <summary>Chips of few elements, so that a message of several stays within its uint8 offsets.</summary>
    private static readonly Gen<ChipFields> ChipTables = Gen.Select(
        ArraysOf(Int16s, 6),
        ArraysOf(UInt8s, 6),
        (levels, flags) => new ChipFields { Levels = levels, Flags = flags }
    );

    private static readonly Layout Uint8 = Layout.Headerless(OffsetType.UInt8);

    /// <summary>Tables of the uint8 offsets of their message, without fixed fields before their arrays.</summary>
    public static readonly GeneratedMessage ChipsMessage = new GeneratedMessage<ChipsFields>(
        "array_positions.Chips",
        Gen.Select(ChipTables, ArraysOf(ChipTables, 4), (chip, chips) => new ChipsFields { Chip = chip, Others = chips }),
        Describe,
        fields => fields.Serialize(),
        (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
        (fields, bytes) => fields.SerializeInto(bytes),
        bytes =>
        {
            var message = new Chips(bytes);
            var chips = new List<Nested>();
            foreach (var chip in message.Others)
            {
                chips.Add(DescribeChip(chip.Levels, chip.Flags));
            }

            return Message(
                Uint8,
                new TableField(DescribeChip(message.Chip.Levels, message.Chip.Flags), null),
                new VectorField(new Seq<Nested>(chips), 2)
            );
        }
    );

    private static Table Describe(ChipsFields fields) =>
        Message(
            Uint8,
            new TableField(DescribeChip(fields.Chip.Levels.Span, fields.Chip.Flags.Span), null),
            new VectorField(new Seq<Nested>(fields.Others.ToArray().Select(chip => DescribeChip(chip.Levels.Span, chip.Flags.Span))), 2)
        );

    private static Nested DescribeChip(ReadOnlySpan<short> levels, ReadOnlySpan<byte> flags) =>
        new(Source.Builder, new Table(Uint8, Of(levels), Of(flags)));

    /// <summary>
    /// Tables whose arrays are all empty are their offsets, fixed fields, padding and counts alone,
    /// as fields and as items, in each offset type, and so are messages of no items.
    /// </summary>
    [Fact]
    public void WritesTablesOfEmptyArraysInEveryOffsetType()
    {
        var packet = new PacketFields { Channel = 1, Samples = default, Flags = default };
        var frame = new FrameFields { Tag = 2, Samples = default, Marks = default };
        var capture = new CaptureFields { Packet = packet, Frame = frame, Packets = new[] { packet, packet }, Frames = new[] { frame, frame } };
        AssertWrittenAsDescribed(Describe(capture), capture.Serialize(), capture.SerializeTo, capture.SerializeInto);
        Assert.Equal(0, new Capture(capture.Serialize()).Frames[1].Samples.Length);
        Assert.Equal(2, new Capture(capture.Serialize()).Frames[1].Tag);
        Assert.Equal(0, new Capture(capture.Serialize()).Packets[1].Flags.Length);

        var none = capture with { Packets = default, Frames = default };
        AssertWrittenAsDescribed(Describe(none), none.Serialize(), none.SerializeTo, none.SerializeInto);

        var wide = new WideFields { Id = 3, Values = default };
        var burst = new BurstFields { Id = 4, Samples = default, Marks = default };
        var bursts = new BurstsFields { Wide = wide, Wides = new[] { wide, wide }, First = burst, Others = new[] { burst, burst } };
        AssertWrittenAsDescribed(Describe(bursts), bursts.Serialize(), bursts.SerializeTo, bursts.SerializeInto);
        Assert.Equal(4u, new Bursts(bursts.Serialize()).Others[1].Id);
        Assert.Equal(0, new Bursts(bursts.Serialize()).Others[1].Marks.Length);
        Assert.Equal(0, new Bursts(bursts.Serialize()).Wides[1].Values.Length);

        var chip = new ChipFields { Levels = default, Flags = default };
        var chips = new ChipsFields { Chip = chip, Others = new[] { chip, chip, chip } };
        AssertWrittenAsDescribed(Describe(chips), chips.Serialize(), chips.SerializeTo, chips.SerializeInto);
        Assert.Equal(0, new Chips(chips.Serialize()).Others[2].Levels.Length);
    }

    /// <summary>
    /// A frame's sample starts at its byte 16, after three two-byte offsets, the tag, padding and a
    /// count, and the marks' count follows it, which leaves 65,509 marks of the 65,535 bytes that its
    /// uint16 offsets address, whether the frame is a field or an item, wherever it lies in a message
    /// of uint32 offsets. The message's own length isn't limited by it.
    /// </summary>
    [Fact]
    public void AFrameIsAsLongAsItsUint16OffsetsAddressAndNoLonger()
    {
        var packet = new PacketFields { Channel = 1, Samples = default, Flags = default };
        var longest = new FrameFields { Tag = 9, Samples = new double[] { -0.0 }, Marks = Marks(65_509) };
        FrameFields[] frames = [longest, longest];
        var fields = new CaptureFields { Packet = packet, Frame = longest, Packets = default, Frames = frames };
        var bytes = fields.Serialize();
        Assert.True(bytes.Length > 3 * 65_535);
        AssertWrittenAsDescribed(Describe(fields), bytes, fields.SerializeTo, fields.SerializeInto);

        var message = new Capture(bytes);
        Assert.Equal(BitConverter.DoubleToInt64Bits(-0.0), BitConverter.DoubleToInt64Bits(message.Frame.Samples[0]));
        Assert.Equal(longest.Marks.ToArray(), message.Frame.Marks.ToArray());
        Assert.Equal(longest.Marks.ToArray(), message.Frames[1].Marks.ToArray());

        var tooLong = longest with { Marks = Marks(65_510) };
        AssertTooLong(fields with { Frame = tooLong }, OffsetType.UInt16, 65_536);
        frames[1] = tooLong;
        AssertTooLong(fields, OffsetType.UInt16, 65_536);
    }

    /// <summary>
    /// A packet of uint8 offsets is limited to 255 bytes as a field and as an item of a packed vector
    /// of a message of uint32 offsets, as it is as an item of an aligned one of uint16 offsets.
    /// </summary>
    [Fact]
    public void APacketIsAsLongAsItsUint8OffsetsAddressInAMessageOfUint32Offsets()
    {
        var frame = new FrameFields { Tag = 0, Samples = default, Marks = default };
        var longest = new PacketFields { Channel = 3, Samples = new double[] { 1.5 }, Flags = Marks(238) };
        PacketFields[] packets = [longest, longest];
        var fields = new CaptureFields { Packet = longest, Frame = frame, Packets = packets, Frames = default };
        var bytes = fields.Serialize();
        AssertWrittenAsDescribed(Describe(fields), bytes, fields.SerializeTo, fields.SerializeInto);
        Assert.Equal(longest.Flags.ToArray(), new Capture(bytes).Packet.Flags.ToArray());
        Assert.Equal(longest.Flags.ToArray(), new Capture(bytes).Packets[1].Flags.ToArray());
        Assert.Equal(1.5, new Capture(bytes).Packets[1].Samples[0]);

        var tooLong = longest with { Flags = Marks(239) };
        AssertTooLong(fields with { Packet = tooLong }, OffsetType.UInt8, 256);
        packets[1] = tooLong;
        AssertTooLong(fields, OffsetType.UInt8, 256);
    }

    /// <summary>
    /// Bursts have the uint16 offsets of their message, whose sizer alone checks their length, as part
    /// of its own: the last burst's marks end the message, at 65,535 bytes and one past it. A table of
    /// uint32 offsets in the message is limited by the message's length too.
    /// </summary>
    [Fact]
    public void BurstsAreLimitedByTheLengthOfTheirMessage()
    {
        var wide = new WideFields { Id = 1, Values = new uint[] { 2, 3 } };
        var burst = new BurstFields { Id = 4, Samples = new[] { 0.5f }, Marks = default };
        BurstFields[] bursts = [burst, burst];
        var fields = new BurstsFields { Wide = wide, Wides = new[] { wide }, First = burst, Others = bursts };
        var room = 65_535 - fields.Serialize().Length;

        bursts[1] = burst with { Marks = SignedMarks(room) };
        var bytes = fields.Serialize();
        Assert.Equal(65_535, bytes.Length);
        AssertWrittenAsDescribed(Describe(fields), bytes, fields.SerializeTo, fields.SerializeInto);
        Assert.Equal(bursts[1].Marks.ToArray(), new Bursts(bytes).Others[1].Marks.ToArray());
        Assert.Equal(0.5f, new Bursts(bytes).Others[1].Samples[0]);

        bursts[1] = burst with { Marks = SignedMarks(room + 1) };
        AssertTooLong(fields, OffsetType.UInt16, 65_536);

        // The same bytes, and one more, in the first burst, a field, and in a table of uint32 offsets
        bursts[1] = burst;
        var first = fields with { First = burst with { Marks = SignedMarks(room) } };
        AssertWrittenAsDescribed(Describe(first), first.Serialize(), first.SerializeTo, first.SerializeInto);
        Assert.Equal(65_535, first.Serialize().Length);
        AssertTooLong(fields with { First = burst with { Marks = SignedMarks(room + 1) } }, OffsetType.UInt16, 65_536);

        var values = new uint[2 + room / 4];
        var widest = fields with { Wide = wide with { Values = values } };
        Assert.Equal(65_535 - room % 4, widest.Serialize().Length);
        AssertWrittenAsDescribed(Describe(widest), widest.Serialize(), widest.SerializeTo, widest.SerializeInto);
        AssertTooLong(fields with { Wide = wide with { Values = new uint[values.Length + 1] } }, OffsetType.UInt16, 65_539 - room % 4);
    }

    /// <summary>
    /// Chips have the uint8 offsets of their message: the last chip's flags end the message, at 255
    /// bytes and one past it.
    /// </summary>
    [Fact]
    public void ChipsAreLimitedByTheLengthOfTheirMessage()
    {
        var chip = new ChipFields { Levels = new short[] { -1, 2 }, Flags = default };
        ChipFields[] chips = [chip, chip];
        var fields = new ChipsFields { Chip = chip, Others = chips };
        var room = 255 - fields.Serialize().Length;

        chips[1] = chip with { Flags = Marks(room) };
        var bytes = fields.Serialize();
        Assert.Equal(255, bytes.Length);
        AssertWrittenAsDescribed(Describe(fields), bytes, fields.SerializeTo, fields.SerializeInto);
        Assert.Equal(chips[1].Flags.ToArray(), new Chips(bytes).Others[1].Flags.ToArray());
        Assert.Equal(new short[] { -1, 2 }, new Chips(bytes).Others[1].Levels.ToArray());

        chips[1] = chip with { Flags = Marks(room + 1) };
        AssertTooLong(fields, OffsetType.UInt8, 256);

        chips[1] = chip;
        var first = fields with { Chip = chip with { Flags = Marks(room) } };
        Assert.Equal(255, first.Serialize().Length);
        AssertWrittenAsDescribed(Describe(first), first.Serialize(), first.SerializeTo, first.SerializeInto);

        // One more flag in the first chip, and the byte that then pads the items after it to 2
        AssertTooLong(fields with { Chip = chip with { Flags = Marks(room + 1) } }, OffsetType.UInt8, 257);
    }

    /// <summary>Bytes that differ from one to the next, so that a copy from the wrong position shows.</summary>
    private static byte[] Marks(int count) => [.. Enumerable.Range(0, count).Select(index => (byte)(index * 7 + 1))];

    private static sbyte[] SignedMarks(int count) => [.. Marks(count).Select(mark => (sbyte)mark)];

    /// <summary>The three serializers write the bytes that <see cref="TableBuilder"/> writes of the description.</summary>
    private static void AssertWrittenAsDescribed(
        Table description,
        byte[] bytes,
        Func<System.Buffers.IBufferWriter<byte>, int> serializeTo,
        Func<byte[], int> serializeInto
    )
    {
        Assert.Equal(description.Bytes(), bytes);

        var bufferWriter = new System.Buffers.ArrayBufferWriter<byte>();
        Assert.Equal(bytes.Length, serializeTo(bufferWriter));
        Assert.Equal(bytes, bufferWriter.WrittenSpan.ToArray());

        var destination = new byte[bytes.Length + 1];
        destination.AsSpan().Fill(0xAF);
        Assert.Equal(bytes.Length, serializeInto(destination));
        Assert.Equal([.. bytes, 0xAF], destination);
    }

    /// <summary>A table past its own offset type is rejected before the buffer writer is asked for memory.</summary>
    private static void AssertTooLong(CaptureFields fields, OffsetType offsetType, long length)
    {
        var buffer = new BoundedBufferWriter(1);
        AssertTooLong(() => fields.Serialize(), () => fields.SerializeTo(buffer), fields.SerializeInto, offsetType, length);
        Assert.True(buffer.Written.IsEmpty);
    }

    private static void AssertTooLong(BurstsFields fields, OffsetType offsetType, long length)
    {
        var buffer = new System.Buffers.ArrayBufferWriter<byte>();
        AssertTooLong(() => fields.Serialize(), () => fields.SerializeTo(buffer), fields.SerializeInto, offsetType, length);
        Assert.Equal(0, buffer.WrittenCount);
    }

    private static void AssertTooLong(ChipsFields fields, OffsetType offsetType, long length)
    {
        var buffer = new System.Buffers.ArrayBufferWriter<byte>();
        AssertTooLong(() => fields.Serialize(), () => fields.SerializeTo(buffer), fields.SerializeInto, offsetType, length);
        Assert.Equal(0, buffer.WrittenCount);
    }

    /// <summary>
    /// Every serializer rejects the table with the documented <see cref="BuildException"/>, of the
    /// offset type whose limit it's past and the length that it would have, and
    /// <c>SerializeInto()</c> before writing a byte.
    /// </summary>
    private static void AssertTooLong(
        Func<byte[]> serialize,
        Func<int> serializeTo,
        Func<byte[], int> serializeInto,
        OffsetType offsetType,
        long length
    )
    {
        byte[] destination = [0xAF];

        foreach (var write in new Func<object>[] { serialize, () => serializeTo(), () => serializeInto(destination) })
        {
            var error = Assert.Throws<BuildException>(write);
            Assert.Equal(BuildErrorKind.TooLong, error.Kind);
            Assert.Equal(offsetType, error.OffsetType);
            Assert.Equal(length, error.Length);
        }

        Assert.Equal(0xAF, destination[0]);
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
