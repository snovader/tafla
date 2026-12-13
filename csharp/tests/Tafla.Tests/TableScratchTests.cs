using System.Text;
using CsCheck;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// A table written forward into a <see cref="TableScratch"/>, without a sizer, as the code that
/// tafla-gen generates writes a message for its <c>SerializeBorrowed()</c>, holds the bytes that a
/// <see cref="TableBuilder"/> of the same fields writes, and is rejected as a sizer rejects it.
/// </summary>
public class TableScratchTests
{
    /// <summary>
    /// Strings of any UTF-16 code units, lone surrogates among them, which are written as U+FFFD, and
    /// of characters outside the Basic Multilingual Plane, empty too
    /// </summary>
    private static readonly Gen<string> CodeUnits = Gen.Frequency(
            (4, Gen.Char['a', 'z']),
            (1, Gen.Char['\u0080', '߿']),
            (1, Gen.Char['ࠀ', '퟿']),
            (2, Gen.Char['\ud800', '\udfff']),
            (1, Gen.Char['', '￿'])
        )
        .Array[0, 12]
        .Select(units => new string(units));

    /// <summary>Tables of any layout, whose nested tables a writer writes in place</summary>
    private static readonly Gen<Table> Tables = Strategy.Tables.Select(Write.NestedInPlace);

    /// <summary>The layout of a message without attributes</summary>
    private static readonly Layout GeneratedLayout = Layout.Headerless(OffsetType.UInt32);

    /// <summary>A table too long for its offset type is rejected as a sizer rejects it, and every other is written</summary>
    [Fact]
    public void ATableWrittenInAScratchHoldsTheBytesThatTableBuilderWrites() =>
        Tables.Check(table =>
        {
            byte[] expected;
            try
            {
                expected = table.Bytes();
            }
            catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
            {
                AssertRejectedAsSized(table);
                return;
            }

            Assert.Equal(expected, table.WrittenInScratch());
        });

    /// <summary>A string of 256 code units or more makes any table of uint8 offsets too long</summary>
    [Fact]
    public void ATableTooLongForUInt8OffsetsIsRejectedAsASizerRejectsIt() =>
        Gen.Select(Tables.Where(table => table.Layout.OffsetType == OffsetType.UInt8), Gen.Int[256, 300], Gen.Char['a', '\uffff'])
            .Check(sample =>
            {
                var (table, length, unit) = sample;
                Field[] fields = [.. table.Fields, new StringField(new string(unit, length))];

                AssertRejectedAsSized(table with { Fields = fields });
            });

    /// <summary>
    /// Strings of 3 bytes a code unit end a table of uint16 offsets a byte before its limit, and 2
    /// bytes more, which fill a scratch, make it too long
    /// </summary>
    [Fact]
    public void ATableTooLongForUInt16OffsetsIsRejectedAsASizerRejectsIt()
    {
        var layout = Layout.Headerless(OffsetType.UInt16);
        Table Of(string last) => new(layout, new StringField(new string('€', 21_835)), new StringField(last));

        var longest = Of(new string('€', 7)).WrittenInScratch();
        Assert.Equal(ushort.MaxValue - 1, longest.Length);
        Assert.Equal(Of(new string('€', 7)).Bytes(), longest);
        AssertRejectedAsSized(Of(new string('€', 7) + "é"));
    }

    /// <summary>
    /// A string's room is 3 bytes a code unit, so strings of 3 bytes a code unit, which a scratch
    /// has just room for, fill it to its last byte
    /// </summary>
    [Theory]
    [InlineData('a')]
    [InlineData('€')]
    [InlineData('\ud800')]
    public void StringsThatFillAScratchAreWrittenAsTableBuilderWritesThem(char unit)
    {
        // Two strings after the table's offsets, each with a count of 4 bytes
        var length = (TableScratch.MaxRoom - 4 * sizeof(uint)) / 3;
        var table = new Table(GeneratedLayout, new StringField(new string(unit, length - 1)), new StringField(new string(unit, 1)));

        var room = 2 * sizeof(uint) + table.Fields.Sum(field => TableScratch.Room(((StringField)field).Value));
        Assert.Equal(TableScratch.MaxRoom, room);
        Assert.Equal(table.Bytes(), table.WrittenInScratch());
    }

    [Fact]
    public void RoomIsAUInt32CountAndThreeBytesForEachCodeUnit()
    {
        Assert.Equal(4, TableScratch.Room(""));
        Assert.Equal(4 + 3 * 2, TableScratch.Room("🦀"));
        Assert.Equal(4 + 3 * 5, TableScratch.Room("tafla"));
        Assert.Equal("value", Assert.Throws<ArgumentNullException>(() => TableScratch.Room((string)null!)).ParamName);
    }

    /// <summary>A vector of strings has a count and an end of each string, each of 4 bytes, and 3 bytes for each code unit</summary>
    [Fact]
    public void ARoomOfAVectorOfStringsIsItsCountsAndEndsAndThreeBytesForEachCodeUnit()
    {
        Assert.Equal(4, TableScratch.Room(ReadOnlySpan<string>.Empty));
        Assert.Equal(4 * 4 + 3 * (5 + 0 + 2), TableScratch.Room(["tafla", "", "🦀"]));
        Assert.Equal("values", Assert.Throws<ArgumentNullException>(() => TableScratch.Room(["tafla", null!])).ParamName);
    }

    [Fact]
    public void EncodeWritesAStringsCountAndUtf8AtAPosition()
    {
        var table = TableScratch.Rent(64);

        var end = table.Encode(3, "é\ud800", OffsetType.UInt16);

        Assert.Equal(10, end);
        Assert.Equal([5, 0, 0xc3, 0xa9, 0xef, 0xbf, 0xbd], table.Bytes[3..10].ToArray());
        Assert.Equal(10, table.Finish(1, TableLayout.Default, end).Length);
    }

    /// <summary>
    /// A string whose UTF-8 ends past the room that the scratch was rented with throws, rather than
    /// being cut short, as when the room counted another string
    /// </summary>
    [Theory]
    [InlineData("tafla", OffsetType.UInt32)]
    [InlineData("taflé", OffsetType.UInt32)]
    [InlineData("€€€", OffsetType.UInt16)]
    [InlineData("🦀🦀", OffsetType.UInt8)]
    public void AStringThatEndsPastTheRoomThrowsNotAsSized(string value, OffsetType offsetType)
    {
        var room = 4 + offsetType.Size + Encoding.UTF8.GetByteCount(value) - 1;
        var table = TableScratch.Rent(room);

        var error = Assert.Throws<BuildException>(() => table.Encode(4, value, offsetType));

        Assert.Equal((BuildErrorKind.NotAsSized, 4, room), (error.Kind, error.Written, error.Length));
        Assert.Equal(room + 1, TableScratch.Rent(room + 1).Encode(4, value, offsetType));
    }

    /// <summary>
    /// A length past the room that the scratch was rented with, even within the thread's scratch,
    /// throws rather than lending bytes that the table didn't write
    /// </summary>
    [Fact]
    public void ALengthPastTheRoomThrowsArgumentOutOfRangeException()
    {
        TableScratch.Rent(TableScratch.MaxRoom).Finish(0, TableLayout.Default, 0);

        Assert.Throws<ArgumentOutOfRangeException>(() => TableScratch.Rent(12).Finish(1, TableLayout.Default, 5000));
        Assert.Throws<ArgumentOutOfRangeException>(() => TableScratch.Rent(12).Finish(1, TableLayout.Default, 13));
        Assert.Throws<ArgumentOutOfRangeException>(() => TableScratch.Rent(12).Finish(1, TableLayout.Default, -1));
        Assert.Equal(12, TableScratch.Rent(12).Finish(1, TableLayout.Default, 12).Length);
    }

    /// <summary>
    /// A table that <c>Finish()</c> rejects as too long for its offset type gives the scratch back, so
    /// the thread's next table is written into the same bytes, rather than into new ones
    /// </summary>
    [Fact]
    public void ATableRejectedAsTooLongGivesItsScratchBack()
    {
        var layout = new TableLayout { OffsetType = OffsetType.UInt8 };
        var rejected = TableScratch.Rent(TableScratch.MaxRoom);

        var error = Assert.Throws<BuildException>(() => rejected.Finish(1, layout, 300));

        Assert.Equal(BuildErrorKind.TooLong, error.Kind);
        Assert.True(TableScratch.Rent(TableScratch.MaxRoom).Bytes.Overlaps(rejected.Bytes));
    }

    /// <summary>
    /// The header is written last, by <c>Finish()</c>, so code that lays out a table itself writes its
    /// fields and offsets, and finishes it with its length
    /// </summary>
    [Fact]
    public void ATableLaidOutInAScratchIsFinishedWithItsHeader()
    {
        var layout = new TableLayout { Sized = true, Version = 3, OffsetType = OffsetType.UInt16 };
        var table = TableScratch.Rent(64);
        var bytes = table.Bytes;
        bytes[4] = 6;
        bytes[5] = 0;
        var end = table.Encode(6, "tafla", OffsetType.UInt16);

        var builder = new TableBuilder(1, layout);
        builder.SetString("tafla");

        Assert.Equal(builder.ToArray(), table.Finish(1, layout, end).ToArray());
    }

    [Fact]
    public void MoreRoomThanAScratchHasThrowsArgumentOutOfRangeException()
    {
        var table = TableScratch.Rent(TableScratch.MaxRoom);
        table.Finish(0, TableLayout.Default, 0);

        Assert.Throws<ArgumentOutOfRangeException>(() => TableScratch.Rent(TableScratch.MaxRoom + 1L));
        Assert.Throws<ArgumentOutOfRangeException>(() => TableScratch.Rent(long.MaxValue));
    }

    /// <summary>A layout that a sizer rejects is rejected with its writer, before any field is written</summary>
    [Fact]
    public void AWriterOfALayoutThatASizerRejectsThrowsItsError()
    {
        var layout = new TableLayout { Version = 256, OffsetType = OffsetType.UInt8 };
        var sized = Assert.Throws<BuildException>(() => new TableSizer(1, layout));
        var scratch = Assert.Throws<BuildException>(() => TableScratch.Rent(64).CreateWriter(1, layout));

        Assert.Equal((sized.Kind, sized.Message), (scratch.Kind, scratch.Message));
        Assert.Throws<ArgumentOutOfRangeException>(() => TableScratch.Rent(64).CreateWriter(-1, TableLayout.Default));
    }

    /// <summary>A field that ends past the room that the scratch was rented with throws before it's written</summary>
    [Fact]
    public void AFieldThatEndsPastTheRoomThrowsNotAsSized()
    {
        var table = TableScratch.Rent(TableScratch.MaxRoom);
        table.Finish(0, TableLayout.Default, 0);

        // The thread's scratch is 64 KiB, of which a table of a string takes 4 + 4 + 5 bytes
        var error = Assert.Throws<BuildException>(() =>
        {
            var writer = TableScratch.Rent(12).CreateWriter(1, TableLayout.Default);
            writer.SetString(0, "tafla");
        });

        Assert.Equal(BuildErrorKind.NotAsSized, error.Kind);
        Assert.Equal(12, TableScratch.Rent(12).Bytes.Length);
    }

    /// <summary>
    /// A scratch rented while another is, as by code that writes a table while one is being written,
    /// is another's bytes, so neither table is written over, and each is finished whole
    /// </summary>
    [Fact]
    public void AScratchRentedWhileAnotherIsHoldsItsOwnTable() =>
        Gen.Select(CodeUnits, CodeUnits)
            .Check(sample =>
            {
                var (outer, inner) = sample;
                var layout = GeneratedLayout.ToTableLayout();

                var first = TableScratch.Rent(TableScratch.MaxRoom);
                var firstWriter = first.CreateWriter(2, layout);
                firstWriter.SetString(0, outer);

                var second = TableScratch.Rent(TableScratch.MaxRoom);
                var secondWriter = second.CreateWriter(1, layout);
                secondWriter.SetString(0, inner);
                var innerBytes = second.Finish(in secondWriter, 1, layout).ToArray();

                firstWriter.SetInt32(1, 7);
                var outerBytes = first.Finish(in firstWriter, 2, layout).ToArray();

                Assert.Equal(new Table(GeneratedLayout, new StringField(inner)).Bytes(), innerBytes);
                Assert.Equal(new Table(GeneratedLayout, new StringField(outer), new Scalar(ScalarType.Int32, 7)).Bytes(), outerBytes);
            });

    /// <summary>
    /// A scratch is the thread's own, separate from its <see cref="StringScratch"/>, so tables written
    /// into new bytes, as with encoded strings, leave the table that it holds as it was
    /// </summary>
    [Fact]
    public void ATableInAScratchIsLeftAsItWasByTablesWrittenIntoNewBytes() =>
        Gen.Select(CodeUnits, Tables)
            .Check(sample =>
            {
                var (text, other) = sample;
                var layout = GeneratedLayout.ToTableLayout();
                var expected = new Table(GeneratedLayout, new StringField(text)).Bytes();

                var scratch = TableScratch.Rent(TableScratch.MaxRoom);
                var writer = scratch.CreateWriter(1, layout);
                writer.SetString(0, text);
                var table = scratch.Finish(in writer, 1, layout);

                try
                {
                    other.Written();
                    other.WrittenWithEncodedStrings();
                }
                catch (BuildException) { }

                Assert.Equal(expected, table.ToArray());
            });

    /// <summary>
    /// Checks that writing the table into a scratch rejects it as too long, with the error of a sizer,
    /// which names its last field
    /// </summary>
    private static void AssertRejectedAsSized(Table table)
    {
        var sized = Assert.Throws<BuildException>(() => table.Written());
        var scratch = Assert.Throws<BuildException>(() => table.WrittenInScratch());

        Assert.Equal(BuildErrorKind.TooLong, sized.Kind);
        Assert.Equal(
            (sized.Kind, sized.Index, sized.Length, sized.OffsetType, sized.Message),
            (scratch.Kind, scratch.Index, scratch.Length, scratch.OffsetType, scratch.Message)
        );
    }
}
