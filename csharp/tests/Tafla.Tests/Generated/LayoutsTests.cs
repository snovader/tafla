using System.Buffers;
using CsCheck;
using Layouts;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.EncodedStringsTests;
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
            fields => new Table(Uint8, new TableField(DescribePage(fields.First), 8), DescribePages(fields.Pages)),
            fields => fields.Serialize(),
            (fields, bufferWriter) => fields.SerializeTo(bufferWriter),
            (fields, bytes) => fields.SerializeInto(bytes),
            bytes =>
            {
                var message = new SmallBatch(bytes);
                return new Table(Uint8, new TableField(ReadPage(message.First), 8), ReadPages(message.Pages));
            }
        ),
    ];

    private static Nested DescribePage(PageFields page) =>
        new(Source.Builder, new Table(Uint8, Of(page.Values.Span), page.Label is null ? new Absent() : Of(page.Label),
            page.Children is { } children ? DescribePages(children, 8) : new Absent()));

    /// <summary>The pages as a vector: aligned to <paramref name="alignment"/>, or unpadded without one, as a small batch's are</summary>
    private static VectorField DescribePages(ReadOnlyMemory<PageFields> pages, int? alignment = null) =>
        new(new Seq<Nested>(pages.ToArray().Select(DescribePage)), alignment);

    private static Nested ReadPage(Page page) =>
        new(Source.Builder, new Table(Uint8, Of(page.Values), page.Label is null ? new Absent() : Of(page.Label),
            page.HasChildren ? ReadPages(page.Children, 8) : new Absent()));

    private static VectorField ReadPages(PageVector pages, int? alignment = null)
    {
        var items = new List<Nested>();
        foreach (var page in pages)
        {
            items.Add(ReadPage(page));
        }

        return new VectorField(items, alignment);
    }

    /// <summary>
    /// A batch aligns its pages to 8 from its start, and a page its own pages from its own, so the
    /// batch holds the bytes of the conformance suite's aligned pages. A batch's pages have another
    /// offset type than the batch, so each is read within its end, which lies after the padding that
    /// aligns the next page. A small batch's have its own, and are read in place, on to the end of
    /// the batch.
    /// </summary>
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
        Assert.Equal(Suite.Instance.Valid.Single(valid => valid.Name == "aligned-pages").Bytes, bytes);
        Assert.Equal(new Table(Uint16Sized, Of(fields.Tag), DescribePages(fields.Pages, 8), Of(fields.Tail)).Bytes(), bytes);
        Assert.Equal(-2, new Batch(bytes).Pages[1].Children[0].Values[0]);

        // The header's length, three offsets and the tag come before a byte of padding, which brings
        // the first page to byte 16, and then the vector's count and its two ends. The first page's 19
        // bytes are padded to 24, within its end
        const int FirstEnd = 2 + 3 * 2 + 1 + 1 + 2;
        Assert.Equal(6 + 24, bytes[FirstEnd]);
        bytes[FirstEnd] = 6 + 15;
        Assert.Throws<DecodeException>(() => new Batch(bytes).Pages[0].Values.Length);
        Assert.Throws<DecodeException>(() => ReadPages(new Batch(bytes).Pages, 8));

        var small = new SmallBatchFields { First = new PageFields { Values = default }, Pages = pages.AsMemory(0, 1) };
        var packed = small.Serialize();
        var end = packed[1] + 1;
        Assert.Equal(2 + 19, packed[end]);
        packed[end] = 2 + 15;
        Assert.Equal(1.5, new SmallBatch(packed).Pages[0].Values[0]);
        foreach (var page in new SmallBatch(packed).Pages)
        {
            Assert.Equal(1.5, page.Values[0]);
        }
    }

    /// <summary>
    /// A page's three offsets, its values' count after the padding that aligns their elements to 8,
    /// and its label's count take 9 bytes, so a label of 246 bytes makes it 255 bytes, the most that
    /// its uint8 offsets address. Its batch is longer, within its own uint16 offsets, and a small
    /// batch of the same page is too long for its uint8 offsets though the page isn't. The batch
    /// aligns its pages, with a byte before the vector's count and one after the first page.
    /// </summary>
    [Fact]
    public void APageIsLimitedByItsOwnOffsetTypeAndNotItsParents()
    {
        var page = new PageFields { Values = default, Label = new string('a', 246) };
        PageFields[] pages = [page, new PageFields { Values = default }];
        var fields = new BatchFields { Tag = 0, Pages = pages, Tail = 0 };
        var buffer = new ArrayBufferWriter<byte>();
        Assert.Equal(16 + 256 + 8 + 1, fields.SerializeTo(buffer));
        Assert.Equal(fields.Serialize(), buffer.WrittenSpan.ToArray());
        Assert.Equal(page.Label, new Batch(buffer.WrittenSpan).Pages[0].Label);

        var small = new SmallBatchFields { First = pages[1], Pages = pages };
        var parent = Assert.Throws<BuildException>(() => small.Serialize());
        Assert.Equal(BuildErrorKind.TooLong, parent.Kind);
        Assert.Equal(OffsetType.UInt8, parent.OffsetType);
        Assert.True(parent.Length > 256);

        pages[0] = page with { Label = new string('a', 247) };
        var error = Assert.Throws<BuildException>(() => fields.Serialize());
        Assert.Equal(BuildErrorKind.TooLong, error.Kind);
        Assert.Equal(OffsetType.UInt8, error.OffsetType);
        Assert.Equal(256, error.Length);
        Assert.Equal(256, Assert.Throws<BuildException>(() => fields.SerializeInto(new byte[512])).Length);
        Assert.Equal(256, Assert.Throws<BuildException>(() => fields.SerializeTo(buffer)).Length);
        Assert.Equal(16 + 256 + 8 + 1, buffer.WrittenCount);
    }

    /// <summary>
    /// A page of 255 bytes, the most that its uint8 offsets address, isn't charged for the padding
    /// that aligns the page after it: that byte lies within the page's end, in the batch, which pays
    /// for it. The same page last in the batch, or alone, has no padding after it.
    /// </summary>
    [Fact]
    public void TheParentPaysForPaddingAfterAPageAtItsLimit()
    {
        var page = new PageFields { Values = default, Label = new string('a', 246) };
        var last = new PageFields { Values = default };

        PageFields[] followed = [page, last];
        var bytes = new BatchFields { Tag = 0, Pages = followed, Tail = 0 }.Serialize();
        Assert.Equal(16 + 256 + 8 + 1, bytes.Length);
        Assert.Equal(new Table(Uint16Sized, Of((byte)0), DescribePages(followed, 8), Of((byte)0)).Bytes(), bytes);

        // The first page's end, after the count, counts from the count: two ends, the page and a byte
        var reader = new TableReader(bytes, Uint16Sized.ToTableLayout());
        var vector = reader.GetVector(reader.RootOffset(1));
        Assert.Equal(256, vector.Get(0).Length);
        Assert.Equal(0, vector.Get(0)[255]);
        Assert.Equal(8, vector.Get(1).Length);
        Assert.Equal(page.Label, new Batch(bytes).Pages[0].Label);

        PageFields[] ending = [last, page];
        Assert.Equal(16 + 8 + 255 + 1, new BatchFields { Tag = 0, Pages = ending, Tail = 0 }.Serialize().Length);

        PageFields[] alone = [page];
        var buffer = new ArrayBufferWriter<byte>();
        Assert.Equal(16 + 255 + 1, new BatchFields { Tag = 0, Pages = alone, Tail = 0 }.SerializeTo(buffer));

        // A page of 255 bytes within a page: the outer page is charged for the padding after it
        PageFields[] nested = [new PageFields { Values = default, Children = followed }];
        var error = Assert.Throws<BuildException>(() => new BatchFields { Tag = 0, Pages = nested, Tail = 0 }.Serialize());
        Assert.Equal((BuildErrorKind.TooLong, OffsetType.UInt8), (error.Kind, error.OffsetType));
    }

    /// <summary>
    /// <c>SerializeTo()</c> asks its buffer writer for the most bytes that a batch can take, 3 for
    /// each UTF-16 code unit of a label and 7 of padding before each page, while that's within each
    /// page's 255 bytes: a page of one value and a label of 78 code units may take exactly 255. A page that may take more, such as
    /// one of a label of 81 code units, at most 256 bytes, may still fit, which only counting its
    /// strings tells. Its batch is written by <c>Serialize()</c> and copied, so the buffer writer is
    /// asked for the batch's length alone, and one with just that much room holds it.
    /// </summary>
    [Fact]
    public void ABatchWhosePagesRoomPassesTheirOffsetTypeIsCountedAndCopiedIntoABufferWriter()
    {
        double[] values = [1.5];
        var within = Batch(new PageFields { Values = values, Label = new string('a', 78) });
        var bytes = within.Serialize();
        const int Room = 12 + 2 + 7 + 255;

        var exact = new BoundedBufferWriter(Room);
        Assert.Equal(bytes.Length, within.SerializeTo(exact));
        Assert.Equal(bytes, exact.Written.ToArray());

        foreach (var capacity in new[] { bytes.Length, Room - 1 })
        {
            var tooSmall = new BoundedBufferWriter(capacity);
            Assert.Throws<ArgumentException>(() => within.SerializeTo(tooSmall));
            Assert.Equal(0, tooSmall.Written.Length);
        }

        foreach (var unit in new[] { 'a', '\u00e9', '\u20ac' })
        {
            var past = Batch(new PageFields { Values = default, Label = new string(unit, 81) });
            var counted = past.Serialize();
            Assert.Equal(new string(unit, 81), new Batch(counted).Pages[0].Label);

            var filled = new BoundedBufferWriter(counted.Length);
            Assert.Equal(counted.Length, past.SerializeTo(filled));
            Assert.Equal(counted, filled.Written.ToArray());
            Assert.Equal(1, filled.Requests);
            Assert.All(filled.PastCapacity.ToArray(), value => Assert.Equal(BoundedBufferWriter.Guard, value));
        }

        // 3 offsets, the values' count after 4 bytes of padding, and the label's count, before 83 code
        // units of 3 bytes: 258 bytes, which the count rejects, and leaves the buffer writer as it was
        var tooLong = Batch(new PageFields { Values = default, Label = new string('\u20ac', 83) });
        var untouched = new BoundedBufferWriter(1024);
        var error = AssertThrowsAlike<BuildException>(() => tooLong.Serialize(), () => tooLong.SerializeTo(untouched));
        Assert.Equal((BuildErrorKind.TooLong, OffsetType.UInt8, 258L), (error.Kind, error.OffsetType, error.Length));
        Assert.Equal(0, untouched.Written.Length);

        static BatchFields Batch(PageFields page)
        {
            PageFields[] pages = [page];
            return new() { Tag = 1, Pages = pages, Tail = 2 };
        }
    }

    /// <summary>Batches of one to four pages that fit their offset types, some with pages of their own, and the index of one</summary>
    private static readonly Gen<(BatchFields Fields, int Page)> BatchesAndAPage = Gen.Select(
            UInt8s,
            Gen.Select(Pages, Gen.Bool, ArraysOf(Pages, 2), (page, parent, children) => parent ? page with { Children = children } : page).Array[1, 4],
            UInt8s,
            Gen.Int[0, 3],
            (tag, pages, tail, page) => (new BatchFields { Tag = tag, Pages = pages, Tail = tail }, page % pages.Length)
        )
        .Where(sample => Fits(sample.Item1));

    private static bool Fits(BatchFields fields)
    {
        try
        {
            _ = fields.Serialize();
            return true;
        }
        catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
        {
            return false;
        }
    }

    /// <summary>
    /// A batch's page, of another offset type than the batch, never reads outside itself through the
    /// generated reader: with any of its bytes overwritten, each of its getters, and those of its
    /// own pages, returns the same value or throws the same decode error whatever bytes follow the
    /// page, which hold the pages after it and the batch's tail. The page is found by its index or by
    /// reading the pages in order.
    /// </summary>
    [Fact]
    public void APageOfABatchReadsTheSameWhateverFollowsIt() =>
        BatchesAndAPage
            .SelectMany(sample =>
                Gen.Select(Gen.Select(Gen.Int[0, int.MaxValue], Gen.Byte).Array[0, 4], Gen.Byte.Array[1, 48], Gen.Bool)
                    .Select(drawn => (sample.Fields, sample.Page, Overwrites: drawn.Item1, After: drawn.Item2, InOrder: drawn.Item3))
            )
            .Check(sample =>
            {
                var (fields, index, overwrites, after, inOrder) = sample;
                var bytes = fields.Serialize();

                // Where the vector's ends say that the page lies
                var reader = new TableReader(bytes, Uint16Sized.ToTableLayout());
                var whole = reader.GetVector(reader.RootOffset(1)).Get(index);
                Assert.True(bytes.AsSpan().Overlaps(whole, out var start));
                var end = start + whole.Length;
                foreach (var (at, value) in overwrites)
                {
                    bytes[start + at % (end - start)] = value;
                }

                var reads = ReadsOfPage(bytes, index, inOrder);
                if (overwrites.Length == 0)
                {
                    var page = DescribePage(fields.Pages.Span[index]).Table;
                    Assert.Equal([page.Fields[0], page.Fields[1], page.Fields[2] is not Absent, page.Fields[2]], reads);
                }

                var followed = bytes.ToArray();
                for (var position = end; position < followed.Length; position++)
                {
                    followed[position] = after[(position - end) % after.Length];
                }

                Assert.Equal(reads, ReadsOfPage(followed, index, inOrder));
            });

    /// <summary>
    /// Reads each getter of page <paramref name="index"/> of the batch in the bytes, which is found
    /// by its index or by reading the pages in order, and returns what each returned, described, or
    /// its decode error. Any other exception fails the test.
    /// </summary>
    private static List<object> ReadsOfPage(ReadOnlySpan<byte> bytes, int index, bool inOrder)
    {
        var reads = new List<object>();
        for (var getter = 0; getter < 4; getter++)
        {
            try
            {
                var page = PageOf(bytes, index, inOrder);
                reads.Add(getter switch
                {
                    0 => Of(page.Values),
                    1 => page.Label is { } label ? Of(label) : new Absent(),
                    2 => page.HasChildren,
                    _ => page.HasChildren ? ReadPages(page.Children, 8) : new Absent(),
                });
            }
            catch (DecodeException error)
            {
                reads.Add((error.Kind, error.Position, error.ByteLength, error.Available, error.End));
            }
        }

        return reads;
    }

    private static Page PageOf(ReadOnlySpan<byte> bytes, int index, bool inOrder)
    {
        var pages = new Batch(bytes).Pages;
        if (!inOrder)
        {
            return pages[index];
        }

        var enumerator = pages.GetEnumerator();
        for (var page = 0; page <= index; page++)
        {
            Assert.True(enumerator.MoveNext());
        }

        return enumerator.Current;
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
