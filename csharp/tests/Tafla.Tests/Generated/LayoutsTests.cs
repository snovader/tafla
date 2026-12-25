using System.Buffers;
using CsCheck;
using Layouts;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.GeneratedDescriptions;
using static Tafla.Tests.Generated.Values;

namespace Tafla.Tests.Generated;

/// <summary>
/// The code generated from <c>schemas/layouts.tafla</c>: a message of the same fields in each layout
/// that the other example schemas lack, which <see cref="GeneratedMessageTests"/> writes and reads
/// with the others, at the limits of their offset types and versions.
/// </summary>
public class LayoutsTests
{
    private static readonly Layout Uint8Versioned = new(false, true, OffsetType.UInt8);
    private static readonly Layout Uint16Sized = new(true, false, OffsetType.UInt16);
    private static readonly Layout Uint16Versioned = new(false, true, OffsetType.UInt16);
    private static readonly Layout Uint32Sized = new(true, false, OffsetType.UInt32);

    private static readonly Layout Uint8 = Layout.Headerless(OffsetType.UInt8);
    private static readonly Gen<PageFields> Pages = Gen.Select(
        ArraysOf(Float64s, 4),
        Gen.Frequency<string?>((1, Gen.Const(default(string?))), (1, Strings.Select(value => (string?)value))),
        (values, label) => new PageFields { Values = values, Label = label }
    );

    public static readonly GeneratedMessage[] Messages =
    [
        Message(
            "layouts.Uint8OffsetsVersioned",
            Uint8Versioned,
            Uint8OffsetsVersioned.FormatVersion,
            (id, name, values) => new Uint8OffsetsVersionedFields { Id = id, Name = name, Values = values },
            fields => (fields.Id, fields.Name, fields.Values),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new Uint8OffsetsVersioned(bytes);
                return Describe(Uint8Versioned, Uint8OffsetsVersioned.FormatVersion, message.Id, message.Name, message.Values);
            }
        ),
        Message(
            "layouts.Uint16OffsetsSized",
            Uint16Sized,
            0,
            (id, name, values) => new Uint16OffsetsSizedFields { Id = id, Name = name, Values = values },
            fields => (fields.Id, fields.Name, fields.Values),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new Uint16OffsetsSized(bytes);
                return Describe(Uint16Sized, 0, message.Id, message.Name, message.Values);
            }
        ),
        Message(
            "layouts.Uint16OffsetsVersioned",
            Uint16Versioned,
            Uint16OffsetsVersioned.FormatVersion,
            (id, name, values) => new Uint16OffsetsVersionedFields { Id = id, Name = name, Values = values },
            fields => (fields.Id, fields.Name, fields.Values),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new Uint16OffsetsVersioned(bytes);
                return Describe(Uint16Versioned, Uint16OffsetsVersioned.FormatVersion, message.Id, message.Name, message.Values);
            }
        ),
        Message(
            "layouts.Uint32OffsetsSized",
            Uint32Sized,
            0,
            (id, name, values) => new Uint32OffsetsSizedFields { Id = id, Name = name, Values = values },
            fields => (fields.Id, fields.Name, fields.Values),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new Uint32OffsetsSized(bytes);
                return Describe(Uint32Sized, 0, message.Id, message.Name, message.Values);
            }
        ),
        new GeneratedMessage<BatchFields>(
            "layouts.Batch",
            Gen.Select(UInt8s, ArraysOf(Pages, 5), UInt8s, (tag, pages, tail) => new BatchFields { Tag = tag, Pages = pages, Tail = tail }),
            fields => new Table(Uint16Sized, Of(fields.Tag), DescribePages(fields.Pages, 8), Of(fields.Tail)),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new Batch(bytes);
                return new Table(Uint16Sized, Of(message.Tag), ReadPages(message.Pages, 8), Of(message.Tail));
            }
        ),
        new GeneratedMessage<SmallBatchFields>(
            "layouts.SmallBatch",
            Gen.Select(Pages, ArraysOf(Pages, 1), (first, pages) => new SmallBatchFields { First = first, Pages = pages }),
            fields => new Table(Uint8, new TableField(DescribePage(fields.First), 8), DescribePages(fields.Pages, 1)),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new SmallBatch(bytes);
                return new Table(Uint8, new TableField(ReadPage(message.First), 8), ReadPages(message.Pages, 1));
            }
        ),
    ];

    private static Nested DescribePage(PageFields page) =>
        new(Source.Builder, new Table(Uint8, Of(page.Values.Span), page.Label is null ? new Absent() : Of(page.Label),
            page.Children is { } children ? DescribePages(children, 8) : new Absent()));

    private static VectorField DescribePages(ReadOnlyMemory<PageFields> pages, int alignment) =>
        new(new Seq<Nested>(pages.ToArray().Select(DescribePage)), alignment);

    private static Nested ReadPage(Page page) =>
        new(Source.Builder, new Table(Uint8, Of(page.Values), page.Label is null ? new Absent() : Of(page.Label),
            page.HasChildren ? ReadPages(page.Children, 8) : new Absent()));

    private static VectorField ReadPages(PageVector pages, int alignment)
    {
        var items = new List<Nested>();
        foreach (var page in pages)
        {
            items.Add(ReadPage(page));
        }
        return new VectorField(items, alignment);
    }

    [Fact]
    public void AlignsRecursivePagesAndBoundsOnlyItemsWithOtherOffsets()
    {
        PageFields[] children = [new PageFields { Values = new double[] { -2 }, Label = "bc", Children = Array.Empty<PageFields>() }];
        PageFields[] pages =
        [
            new PageFields { Values = new double[] { 1.5 }, Label = "a", Children = Array.Empty<PageFields>() },
            new PageFields { Values = default, Label = "", Children = children },
        ];
        var fields = new BatchFields { Tag = 7, Pages = pages, Tail = 9 };
        var bytes = fields.Serialize();
        Assert.Equal(Suite.Instance.Valid.Single(item => item.Name == "aligned-pages").Bytes, bytes);
        Assert.Equal(30, bytes[12]);
        Assert.Equal(-2, new Batch(bytes).Pages[1].Children[0].Values[0]);
        Assert.Equal(new Table(Uint16Sized, Of(fields.Tag), DescribePages(fields.Pages, 8), Of(fields.Tail)).Bytes(), bytes);

        bytes[12] = 14;
        Assert.Throws<DecodeException>(() => new Batch(bytes).Pages[0].Values.Length);
        Assert.Throws<DecodeException>(() => ReadPages(new Batch(bytes).Pages, 8));

        var small = new SmallBatchFields { First = new PageFields { Values = default }, Pages = pages.AsMemory(0, 1) };
        var packed = small.Serialize();
        packed[packed[1] + 1] = 10;
        Assert.Equal(1.5, new SmallBatch(packed).Pages[0].Values[0]);
        foreach (var page in new SmallBatch(packed).Pages)
        {
            Assert.Equal(1.5, page.Values[0]);
        }
    }

    [Fact]
    public void TheParentPaysForPaddingAfterAPageAtItsLimit()
    {
        var page = new PageFields { Values = default, Label = new string('a', 246) };
        PageFields[] pages = [page, new PageFields { Values = default }];
        var fields = new BatchFields { Tag = 0, Pages = pages, Tail = 0 };
        var buffer = new ArrayBufferWriter<byte>();
        Assert.Equal(281, fields.SerializeTo(buffer));
        Assert.Equal(fields.Serialize(), buffer.WrittenSpan.ToArray());
        var small = new SmallBatchFields { First = pages[1], Pages = pages };
        Assert.Throws<BuildException>(() => small.Serialize());

        pages[0] = page with { Label = new string('a', 247) };
        var error = Assert.Throws<BuildException>(() => fields.Serialize());
        Assert.Equal(OffsetType.UInt8, error.OffsetType);
        Assert.Throws<BuildException>(() => fields.SerializeInto(new byte[512]));
        Assert.Throws<BuildException>(() => fields.SerializeTo(buffer));
        Assert.Equal(281, buffer.WrittenCount);
    }

    [Fact]
    public void VersionsAreTheLimitsOfTheirOffsetTypes()
    {
        Assert.Equal(255u, Uint8OffsetsVersioned.FormatVersion);
        Assert.Equal(65_535u, Uint16OffsetsVersioned.FormatVersion);
    }

    /// <summary>
    /// A name of 150 bytes puts the values after it past 127 in uint8 offsets, and one of 33,000 bytes
    /// past 32,767 in uint16 offsets, so that offsets with the top bit set read as unsigned
    /// </summary>
    [Fact]
    public void Uint8AndUint16OffsetsReadBackFieldsAtOffsetsWithTheTopBitSet()
    {
        ushort[] values = [1, 2];

        var uint8 = new Uint8OffsetsVersionedFields { Id = 7, Name = new string('a', 150), Values = values }.Serialize();
        Assert.True(new TableReader(uint8, Uint8Versioned.ToTableLayout(Uint8OffsetsVersioned.FormatVersion)).RootOffset(2) > sbyte.MaxValue);
        Assert.Equal(values, new Uint8OffsetsVersioned(uint8).Values.ToArray());

        var uint16 = new Uint16OffsetsSizedFields { Id = 7, Name = new string('b', 33_000), Values = values }.Serialize();
        Assert.True(new TableReader(uint16, Uint16Sized.ToTableLayout()).RootOffset(2) > short.MaxValue);
        Assert.Equal(values, new Uint16OffsetsSized(uint16).Values.ToArray());
    }

    /// <summary>
    /// The version, three offsets, the id, the name's count and the values' count take 10 bytes in
    /// uint8 offsets, and the values start at an even offset, so a name of 244 ASCII bytes ends the
    /// table at 254, the longest that it can be, and one of 245 at 256
    /// </summary>
    [Fact]
    public void Uint8OffsetsWriteTablesAsLongAsTheyAddressAndThrowBuildExceptionPastThem()
    {
        var longest = new Uint8OffsetsVersionedFields { Id = 1, Name = new string('a', 244), Values = default };
        Assert.Equal(254, longest.Serialize().Length);
        Assert.Equal(longest.Name, new Uint8OffsetsVersioned(longest.Serialize()).Name);

        var tooLong = longest with { Name = new string('a', 245) };
        var exception = Assert.Throws<BuildException>(() => tooLong.Serialize());
        Assert.Equal(BuildErrorKind.TooLong, exception.Kind);
        Assert.Equal(OffsetType.UInt8, exception.OffsetType);
        Assert.Throws<BuildException>(() => tooLong.SerializeInto(new byte[1024]));
    }

    [Fact]
    public void Uint16OffsetsThrowBuildExceptionPastTheirLongestTable()
    {
        var fields = new Uint16OffsetsSizedFields { Id = 1, Name = new string('a', 65_535), Values = default };

        var exception = Assert.Throws<BuildException>(() => fields.Serialize());
        Assert.Equal(BuildErrorKind.TooLong, exception.Kind);
        Assert.Equal(OffsetType.UInt16, exception.OffsetType);
    }

    [Fact]
    public void AVersionedLayoutThrowsDecodeExceptionReadingATableOfAnotherVersion() =>
        Gen.Select(UInt32s, Strings, ArraysOf(UInt16s), Gen.UInt[0, 65_535]).Check(sample =>
        {
            var (id, name, values, version) = sample;
            var fields = new Uint16OffsetsVersionedFields { Id = id, Name = name, Values = values };
            var bytes = (Describe(Uint16Versioned, version, id, name, values.Span)).Bytes();

            Assert.Equal(version, Uint16OffsetsVersioned.VersionOf(bytes));
            if (version == Uint16OffsetsVersioned.FormatVersion)
            {
                Assert.Equal(fields.Serialize(), bytes);
                Assert.Equal(id, new Uint16OffsetsVersioned(bytes).Id);
            }
            else
            {
                var exception = Assert.Throws<DecodeException>(() => new Uint16OffsetsVersioned(bytes));
                Assert.Equal(DecodeErrorKind.UnsupportedVersion, exception.Kind);
            }
        });

    /// <summary>A message of the layout, from its fields' id, name and values, written and read as the generated code does</summary>
    private static GeneratedMessage<TFields> Message<TFields>(
        string name,
        Layout layout,
        uint version,
        Func<uint, string, ReadOnlyMemory<ushort>, TFields> create,
        Func<TFields, (uint Id, string Name, ReadOnlyMemory<ushort> Values)> values,
        Func<TFields, byte[]> serialize,
        Func<TFields, IBufferWriter<byte>, int> serializeTo,
        Func<TFields, byte[], int> serializeInto,
        Func<ReadOnlySpan<byte>, Table> read
    )
    {
        // Few enough values and characters that a table of uint8 offsets holds them
        var fields = Gen.Select(UInt32s, Strings, ArraysOf(UInt16s, 16), create);

        Table Describe(TFields value)
        {
            var (id, text, elements) = values(value);
            return LayoutsTests.Describe(layout, version, id, text, elements.Span);
        }

        return new GeneratedMessage<TFields>(name, fields, Describe, serialize, serializeTo, serializeInto, read);
    }

    private static Table Describe(Layout layout, uint version, uint id, string name, ReadOnlySpan<ushort> values) =>
        layout.Versioned
            ? GeneratedDescriptions.Message(layout, version, Of(id), Of(name), Of(values))
            : GeneratedDescriptions.Message(layout, Of(id), Of(name), Of(values));
}
