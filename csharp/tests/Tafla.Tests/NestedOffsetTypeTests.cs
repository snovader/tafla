using CsCheck;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// A nested table has an offset type of its own, its parent's or another. A table of another offset
/// type is limited by its own, is written where a writer is told its offset type, and is read within
/// its bounds: a vector's item within its end, and a field's table within its parent's bytes.
/// </summary>
public class NestedOffsetTypeTests
{
    private static readonly OffsetType[] NarrowTypes = [OffsetType.UInt8, OffsetType.UInt16];

    /// <summary>A narrow offset type for a nested table, a parent's offset type, and whether the table is a vector's item rather than a field's</summary>
    public static TheoryData<OffsetType, OffsetType, bool> NestedInParents
    {
        get
        {
            var data = new TheoryData<OffsetType, OffsetType, bool>();
            foreach (var nested in NarrowTypes)
            {
                foreach (var parent in Strategy.OffsetTypes)
                {
                    data.Add(nested, parent, false);
                    data.Add(nested, parent, true);
                }
            }

            return data;
        }
    }

    /// <summary>
    /// A nested table of exactly the bytes that its offset type addresses, 255 or 65,535, is built,
    /// written and read back in a parent whose offset type addresses more. A byte longer, it's
    /// rejected for its own offset type, by the builder and by the sizer, whatever its parent's. In a
    /// parent of its own offset type or a narrower one, the table fits and its parent doesn't, which
    /// is rejected for the parent's offset type.
    /// </summary>
    [Theory]
    [MemberData(nameof(NestedInParents))]
    public void ANestedTableIsLimitedByItsOwnOffsetTypeAndItsParentByItsOwn(OffsetType nested, OffsetType parent, bool item)
    {
        var longest = (int)nested.MaxValue;
        var fits = Parent(parent, Nested(nested, longest), item);

        if (parent.MaxValue > nested.MaxValue)
        {
            var bytes = fits.Bytes();
            Assert.Equal(bytes, fits.Written());
            Assert.Equal(fits, Read.Table(bytes, fits));
            Assert.Equal(longest, NestedBytes(bytes, fits, item).Length);
        }
        else
        {
            // The parent's two offsets, its uint8 and at least a count or an end come before the table
            AssertTooLong(fits.Bytes, parent, index: 1);
            AssertTooLong(() => fits.Sized().GetByteLength(), parent, index: 1);
            AssertTooLong(() => fits.Written(), parent, index: 1);
        }

        var tooLong = Parent(parent, Nested(nested, longest + 1), item);
        AssertTooLong(tooLong.Bytes, nested, index: 0, length: longest + 1);
        if (parent == nested)
        {
            // A sizer counts a table of its parent's offset type as its parent's bytes
            AssertTooLong(() => tooLong.Sized().GetByteLength(), parent, index: 1);
            return;
        }

        AssertTooLong(() => tooLong.Sized().GetByteLength(), nested, index: 0, length: longest + 1);
        AssertTooLong(() => tooLong.Sized().CreateWriter(), nested, index: 0, length: longest + 1);
        AssertTooLong(() => tooLong.Sized().CreateWriter(new byte[2 * longest + 64]), nested, index: 0, length: longest + 1);
    }

    /// <summary>
    /// A table of uint16 offsets that's too long for a parent of uint8 offsets, though not for its
    /// own, is rejected for its parent's
    /// </summary>
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AWiderTableThanItsNarrowParentAddressesIsRejectedForTheParent(bool item)
    {
        var fits = Parent(OffsetType.UInt8, Nested(OffsetType.UInt16, 200), item);
        Assert.Equal(fits.Bytes(), fits.Written());
        Assert.Equal(fits, Read.Table(fits.Bytes(), fits));

        var tooLong = Parent(OffsetType.UInt8, Nested(OffsetType.UInt16, 300), item);
        AssertTooLong(tooLong.Bytes, OffsetType.UInt8, index: 1);
        AssertTooLong(() => tooLong.Sized().GetByteLength(), OffsetType.UInt8, index: 1);
    }

    /// <summary>A headerless table of <paramref name="length"/> bytes: its offset, and a count and bytes that fill it</summary>
    private static Table Nested(OffsetType offsetType, int length) =>
        new(Layout.Headerless(offsetType), new ArrayField(ScalarType.UInt8, new ulong[length - 2 * offsetType.Size]));

    /// <summary>A headerless table of a uint8 and the nested table, as a field's table without padding or as a vector's only item</summary>
    private static Table Parent(OffsetType offsetType, Table nested, bool item)
    {
        var table = new Nested(Source.Builder, nested);
        Field field = item ? new VectorField(new Seq<Nested>([table])) : new TableField(table, 1);

        return new Table(Layout.Headerless(offsetType), new Scalar(ScalarType.UInt8, 7), field);
    }

    /// <summary>The nested table's bytes in its parent's: the vector's item, or the bytes from the field's position, which end the parent</summary>
    private static ReadOnlySpan<byte> NestedBytes(ReadOnlySpan<byte> bytes, Table parent, bool item)
    {
        var reader = new TableReader(bytes, parent.Layout.ToTableLayout());
        return item ? reader.GetVector(reader.RootOffset(1)).Get(0) : bytes[reader.RootOffset(1)..];
    }

    private static void AssertTooLong(Func<object> build, OffsetType offsetType, int index, long? length = null)
    {
        var error = Assert.Throws<BuildException>(build);
        Assert.Equal((BuildErrorKind.TooLong, index, offsetType), (error.Kind, error.Index, error.OffsetType));
        Assert.True(error.Length > offsetType.MaxValue);
        if (length is { } expected)
        {
            Assert.Equal(expected, error.Length);
        }
    }

    /// <summary>
    /// The writer returns to each parent's offset type after a table that was started with another:
    /// the fields after an item of uint8 offsets, which holds a table of uint32 offsets and one of its
    /// own, have the uint16 offsets and counts of the root, and those after the inner tables the
    /// item's.
    /// </summary>
    [Fact]
    public void TheFieldsAfterATableOfAnotherOffsetTypeHaveTheirOwnTablesOffsetType()
    {
        var wide = new TableBuilder(1);
        wide.SetString("wide");
        var same = new TableBuilder(1, new TableLayout { OffsetType = OffsetType.UInt8 });
        same.SetString("same");
        var item = new TableBuilder(4, new TableLayout { OffsetType = OffsetType.UInt8 });
        item.SetTable(wide, 1);
        item.SetString("item");
        item.SetTable(same);
        item.SetUInt16Array([1, 2]);
        var builder = new TableBuilder(3, new TableLayout { OffsetType = OffsetType.UInt16 });
        builder.SetVector(item, item);
        builder.SetString("root");
        builder.SetUInt32Array([3]);

        var sizer = new TableSizer(3, new TableLayout { OffsetType = OffsetType.UInt16 });
        sizer.AddVector(2);
        for (var index = 0; index < 2; index++)
        {
            var itemSizer = new TableSizer(4, new TableLayout { OffsetType = OffsetType.UInt8 });
            itemSizer.AddTable(1);
            var wideSizer = new TableSizer(1);
            wideSizer.AddString("wide");
            itemSizer.AddTableBytes(1, wideSizer.GetByteLength());
            itemSizer.AddString("item");
            itemSizer.AddTable(1);
            var sameParent = itemSizer.StartTable(1);
            itemSizer.AddString("same");
            itemSizer.EndTable(sameParent);
            itemSizer.AddUInt16Array(2);
            sizer.AddTableBytes(1, itemSizer.GetByteLength());
        }

        sizer.AddString("root");
        sizer.AddUInt32Array(1);

        var writer = sizer.CreateWriter();
        var vector = writer.SetVector(0, 2);
        for (var index = 0; index < 2; index++)
        {
            var root = writer.StartTable(4, OffsetType.UInt8);
            writer.SetTable(0, 1);
            var itemParent = writer.StartTable(1, OffsetType.UInt32);
            writer.SetString(0, "wide");
            writer.EndTable(itemParent);
            writer.SetString(1, "item");
            writer.SetTable(2, 1);

            // Started with the offset type that the item has, or without one, a table has the item's
            var sameParent = index == 0 ? writer.StartTable(1) : writer.StartTable(1, OffsetType.UInt8);
            writer.SetString(0, "same");
            writer.EndTable(sameParent);
            writer.SetUInt16Array(3, [1, 2]);
            writer.EndTable(root);
            writer.SetItemEnd(vector, index);
        }

        writer.SetString(1, "root");
        writer.SetUInt32Array(2, [3]);

        Assert.Equal(builder.ToArray(), writer.Bytes);
    }

    [Fact]
    public void StartingATableWithANegativeNumberOfFieldsOrAnotherByteThanAnOffsetTypeThrowsAndLeavesTheWriter()
    {
        var sizer = new TableSizer(1, new TableLayout { OffsetType = OffsetType.UInt16 });
        sizer.AddTable(1);
        sizer.AddTableBytes(1, 2);

        var writer = sizer.CreateWriter();
        writer.SetTable(0, 1);
        Assert.Throws<ArgumentOutOfRangeException>(() => writer.StartTable(-1, OffsetType.UInt8));
        Assert.Throws<ArgumentOutOfRangeException>(() => writer.StartTable(1, (OffsetType)3));

        var parent = writer.StartTable(1, OffsetType.UInt8);
        writer.SetUInt8(0, 9);
        writer.EndTable(parent);

        Assert.Equal([2, 0, 1, 9], writer.Bytes);
    }

    /// <summary>
    /// A vector of two items of uint8 offsets, each an offset and a string of 3 bytes, in a table of
    /// uint16 offsets, with a uint8 after it
    /// </summary>
    private static byte[] VectorOfNarrowItems()
    {
        var first = new TableBuilder(1, new TableLayout { OffsetType = OffsetType.UInt8 });
        first.SetString("abc");
        var second = new TableBuilder(1, new TableLayout { OffsetType = OffsetType.UInt8 });
        second.SetString("def");
        var builder = new TableBuilder(2, new TableLayout { OffsetType = OffsetType.UInt16 });
        builder.SetVector(first, second);
        builder.SetUInt8(0xee);

        return builder.ToArray();
    }

    private static Vector VectorIn(ReadOnlySpan<byte> bytes)
    {
        var reader = new TableReader(bytes, new TableLayout { OffsetType = OffsetType.UInt16 });
        return reader.GetVector(reader.RootOffset(0));
    }

    /// <summary>The 4 bytes of the root's offsets, and the 6 of the vector's count and ends, come before the items of 5 bytes each</summary>
    [Fact]
    public void GetTableReturnsATableOfTheVectorsOffsetTypeInPlaceAndOfAnotherWithinItsEnd()
    {
        var bytes = VectorOfNarrowItems();
        var vector = VectorIn(bytes);

        for (var index = 0; index < 2; index++)
        {
            var start = 10 + 5 * index;

            var bounded = vector.GetTable(index, OffsetType.UInt8);
            Assert.True(bounded.SequenceEqual(vector.Get(index)));
            Assert.True(bounded.SequenceEqual(bytes.AsSpan(start, 5)));
            Assert.True(vector.GetTable(index, OffsetType.UInt32).SequenceEqual(bounded));

            var inPlace = vector.GetTable(index, OffsetType.UInt16);
            Assert.True(inPlace.SequenceEqual(vector.GetInPlace(index)));
            Assert.True(inPlace.SequenceEqual(bytes.AsSpan(start)));
        }

        var item = new TableReader(vector.GetTable(1, OffsetType.UInt8), new TableLayout { OffsetType = OffsetType.UInt8 });
        Assert.Equal("def", item.GetString(item.RootOffset(0)));
    }

    [Fact]
    public void TablesReturnsEachTableAsGetTableDoes()
    {
        var bytes = VectorOfNarrowItems();
        var vector = VectorIn(bytes);

        foreach (var offsetType in Strategy.OffsetTypes)
        {
            var index = 0;
            foreach (var table in vector.Tables(offsetType))
            {
                var found = vector.GetTable(index++, offsetType);
                Assert.True(table.SequenceEqual(found));
                Assert.True(bytes.AsSpan().Overlaps(table, out var at) && bytes.AsSpan().Overlaps(found, out var foundAt) && at == foundAt);
            }

            Assert.Equal(2, index);
        }
    }

    [Theory]
    [InlineData(-1)]
    [InlineData(2)]
    [InlineData(int.MaxValue)]
    public void GetTableThrowsArgumentOutOfRangeExceptionForAnIndexThatIsntAnItems(int index)
    {
        var bytes = VectorOfNarrowItems();

        foreach (var offsetType in Strategy.OffsetTypes)
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => VectorIn(bytes).GetTable(index, offsetType));
        }

        Assert.Throws<ArgumentOutOfRangeException>(() => default(Vector).GetTable(0, OffsetType.UInt8));
    }

    /// <summary>
    /// The first item's end, a byte early, leaves the last byte of its string to the second item. A
    /// table of another offset type than the vector's is read within its end, so its string fails. A
    /// table of the vector's offset type is read in place, on to the end of the bytes, as any table
    /// in place is.
    /// </summary>
    [Fact]
    public void AnEndThatCutsATableOfAnotherOffsetTypeShortFailsTheReadsPastIt()
    {
        var bytes = VectorOfNarrowItems();
        const int FirstEnd = 4 + 2;
        Assert.Equal(6 + 5, bytes[FirstEnd]);
        bytes[FirstEnd]--;

        var layout = new TableLayout { OffsetType = OffsetType.UInt8 };
        var error = Assert.Throws<DecodeException>(() =>
        {
            var item = new TableReader(VectorIn(bytes).GetTable(0, OffsetType.UInt8), layout);
            return item.GetString(item.RootOffset(0));
        });
        Assert.Equal((DecodeErrorKind.OutOfRange, 2L, 3L, 4), (error.Kind, error.Position, error.ByteLength, error.Available));

        Assert.Equal(4, VectorIn(bytes).GetTable(0, OffsetType.UInt8).Length);
        Assert.Equal(6, VectorIn(bytes).GetTable(1, OffsetType.UInt8).Length);

        var enumerator = VectorIn(bytes).Tables(OffsetType.UInt8).GetEnumerator();
        Assert.True(enumerator.MoveNext());
        Assert.Equal(4, enumerator.Current.Length);

        var inPlace = new TableReader(VectorIn(bytes).GetTable(0, OffsetType.UInt16), layout);
        Assert.Equal("abc", inPlace.GetString(inPlace.RootOffset(0)));
    }

    [Fact]
    public void GetTableThrowsDecodeExceptionForATableThatEndsBeforeItStartsOrPastTheBytes()
    {
        const int SecondEnd = 4 + 4;

        foreach (var offsetType in Strategy.OffsetTypes)
        {
            var bytes = VectorOfNarrowItems();
            bytes[SecondEnd] = 6 + 4;
            var before = Assert.Throws<DecodeException>(() => VectorIn(bytes).GetTable(1, offsetType));
            Assert.Equal(DecodeErrorKind.ItemEndsBeforeStart, before.Kind);

            bytes[SecondEnd] = (byte)(bytes.Length - 4 + 1);
            var past = Assert.Throws<DecodeException>(() => VectorIn(bytes).GetTable(1, offsetType));
            Assert.Equal(DecodeErrorKind.OutOfRange, past.Kind);
            Assert.Equal(5, VectorIn(bytes).GetTable(0, OffsetType.UInt8).Length);

            var inOrder = Assert.Throws<DecodeException>(() =>
            {
                var enumerator = VectorIn(bytes).Tables(offsetType).GetEnumerator();
                Assert.True(enumerator.MoveNext());
                return enumerator.MoveNext();
            });
            Assert.Equal(DecodeErrorKind.OutOfRange, inOrder.Kind);
        }
    }

    /// <summary>
    /// Tables whose vector's items have another offset type than the vector's table, so that each is
    /// read within its end: the offset types, the vector's items, of any fields and nested tables of
    /// their own, and the index of one of them
    /// </summary>
    private static readonly Gen<(Table Table, int Item)> TablesOfBoundedItems = Gen.Select(Gen.OneOf(Strategy.OffsetTypes), Gen.Int[1, 2])
        .SelectMany(types =>
        {
            var (parent, shift) = types;
            var nested = Strategy.OffsetTypes[(Array.IndexOf(Strategy.OffsetTypes, parent) + shift) % Strategy.OffsetTypes.Length];
            var items = Strategy.TablesOf(Gen.Const(Layout.Headerless(nested))).Where(item => item.Fields.Count > 0).Array[1, 3];

            return Gen.Select(Strategy.LayoutsOf(Gen.Const(parent)), items, Strategy.String(8), Gen.Int[0, 2], WithItems);
        })
        .Where(sample => Fits(sample.Table));

    private static (Table Table, int Item) WithItems(Layout layout, Table[] items, string tail, int item)
    {
        var vector = new VectorField(new Seq<Nested>(items.Select(table => new Nested(Source.Builder, table))));
        var table = new Table(layout, new Scalar(ScalarType.UInt8, 1), vector, new StringField(tail));

        return (table, item % items.Length);
    }

    private static bool Fits(Table table)
    {
        try
        {
            _ = table.Bytes();
            return true;
        }
        catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
        {
            return false;
        }
    }

    /// <summary>
    /// An item of another offset type than its vector's table never reads outside itself: with any
    /// of its bytes overwritten, each of its fields, the tables nested in it too, of its own offset
    /// type and of others, reads as the same value or fails with the same decode error whatever
    /// bytes follow the item, and when none do. The bytes hold further items and a string after it,
    /// which a read in place would reach.
    /// </summary>
    [Fact]
    public void AnItemOfAnotherOffsetTypeReadsTheSameWhateverFollowsIt() =>
        TablesOfBoundedItems
            .SelectMany(sample =>
                Gen.Select(Gen.Select(Gen.Int[0, int.MaxValue], Gen.Byte).Array[0, 4], Gen.Byte.Array[1, 48], Gen.Bool)
                    .Select(drawn => (sample.Table, sample.Item, Overwrites: drawn.Item1, After: drawn.Item2, InOrder: drawn.Item3))
            )
            .Check(sample =>
            {
                var (table, index, overwrites, after, inOrder) = sample;
                var described = ((VectorField)table.Fields[1]).Items[index].Table;
                var bytes = table.Bytes();

                // Where the item's ends say that it lies, which is where its builder's bytes were copied
                var reader = new TableReader(bytes, table.Layout.ToTableLayout());
                var whole = reader.GetVector(reader.RootOffset(1)).Get(index);
                Assert.True(whole.SequenceEqual(described.Bytes()));
                Assert.True(bytes.AsSpan().Overlaps(whole, out var start));
                var end = start + whole.Length;
                foreach (var (at, value) in overwrites)
                {
                    bytes[start + at % (end - start)] = value;
                }

                var reads = ReadsOf(ItemOf(bytes, table, index, inOrder), described);
                if (overwrites.Length == 0)
                {
                    Assert.Equal(described.Fields.Select(field => (object)field), reads);
                }

                var followed = bytes.ToArray();
                for (var position = end; position < followed.Length; position++)
                {
                    followed[position] = after[(position - end) % after.Length];
                }

                Assert.Equal(reads, ReadsOf(ItemOf(followed, table, index, inOrder), described));
                Assert.Equal(reads, ReadsOf(ItemOf(bytes.AsSpan(0, end), table, index, inOrder), described));
            });

    /// <summary>
    /// The bytes of item <paramref name="index"/> of the table's vector, as a table of the item's
    /// offset type: found from its ends, or by reading the items in order
    /// </summary>
    private static ReadOnlySpan<byte> ItemOf(ReadOnlySpan<byte> bytes, Table table, int index, bool inOrder)
    {
        var offsetType = ((VectorField)table.Fields[1]).Items[index].Table.Layout.OffsetType;
        var reader = new TableReader(bytes, table.Layout.ToTableLayout());
        var vector = reader.GetVector(reader.RootOffset(1));
        if (!inOrder)
        {
            return vector.GetTable(index, offsetType);
        }

        var enumerator = vector.Tables(offsetType).GetEnumerator();
        for (var item = 0; item <= index; item++)
        {
            Assert.True(enumerator.MoveNext());
        }

        return enumerator.Current;
    }

    /// <summary>
    /// Reads each field of the item as its description sets it out, and returns the field read, its
    /// decode error, or how it differs from the description. Any other exception fails the test.
    /// </summary>
    private static List<object> ReadsOf(ReadOnlySpan<byte> item, Table described)
    {
        var reads = new List<object>();
        for (var index = 0; index < described.Fields.Count; index++)
        {
            try
            {
                reads.Add(Read.RootField(item, described.Layout, index, described.Fields[index]));
            }
            catch (DecodeException error)
            {
                reads.Add((error.Kind, error.Position, error.ByteLength, error.Available, error.End));
            }
            catch (MismatchException error)
            {
                reads.Add(error.Message);
            }
        }

        return reads;
    }
}
