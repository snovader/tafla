using CsCheck;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// A table whose own strings are encoded once, into a <see cref="StringScratch"/>, added to its
/// <see cref="TableSizer"/> by their lengths there and copied in by its <see cref="TableWriter"/>, as
/// the code that tafla-gen generates writes a message, holds the bytes that a
/// <see cref="TableBuilder"/> of the same fields writes, and is rejected as the sizer rejects it.
/// </summary>
public class StringScratchTests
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

    /// <summary>
    /// Tables of any layout, whose nested tables a writer writes in place, with some of their own
    /// fields strings of any code units instead, which make runs of strings of every length, and
    /// some absent
    /// </summary>
    private static readonly Gen<Table> Tables = Gen.Select(
        Strategy.Tables.Select(Write.NestedHeaderless),
        Gen.Select(Gen.Int[0, 5], CodeUnits).Array[1, 8],
        WithStrings
    );

    [Fact]
    public void ATableWhoseStringsAreEncodedOnceHoldsTheBytesThatTableBuilderWrites() =>
        Tables.Check(table =>
        {
            if (Built(table) is not { } expected)
            {
                return;
            }

            Assert.Equal(expected, table.WrittenWithEncodedStrings());
            Assert.Equal(expected, table.Written());
        });

    /// <summary>A string of 256 code units or more makes any table of uint8 offsets too long</summary>
    [Fact]
    public void ATableTooLongForUInt8OffsetsIsRejectedAsWhenItsStringsAreCounted() =>
        Gen.Select(Tables.Where(table => table.Layout.OffsetType == OffsetType.UInt8), Gen.Int[256, 300], Gen.Char['a', '\uffff'])
            .Check(sample =>
            {
                var (table, length, unit) = sample;
                Field[] fields = [.. table.Fields, new StringField(new string(unit, length))];

                AssertRejectedAsCounted(table with { Fields = fields });
            });

    /// <summary>
    /// Strings of 3 bytes a code unit that fill a scratch are too long for a table of uint16 offsets,
    /// with their offsets, and those of two code units fewer end it a byte before its limit
    /// </summary>
    [Fact]
    public void ATableTooLongForUInt16OffsetsIsRejectedAsWhenItsStringsAreCounted()
    {
        var layout = Layout.Headerless(OffsetType.UInt16);
        var most = (StringScratch.MaxRoom - 2 * sizeof(ushort)) / 3;
        Table Of(int length) => new(layout, new StringField(new string('€', length - 7)), new StringField(new string('€', 7)));

        Assert.Equal(StringScratch.MaxRoom, Of(most).Fields.Sum(field => StringScratch.Room(((StringField)field).Value, OffsetType.UInt16)));
        AssertRejectedAsCounted(Of(most));
        AssertRejectedAsCounted(Of(most - 1));

        var longest = Of(most - 2).WrittenWithEncodedStrings();
        Assert.Equal(ushort.MaxValue - 1, longest.Length);
        Assert.Equal(Of(most - 2).Bytes(), longest);
    }

    /// <summary>
    /// A string before an array shifts the array's padding, by each of 0 to 7 bytes for elements of 8,
    /// in every offset type
    /// </summary>
    [Fact]
    public void AnArrayAfterEncodedStringsIsPaddedFromWhereTheyEnd() =>
        Gen.Select(Strategy.Layouts, Gen.Int[0, 8], Gen.OneOf(Scalars.All), CodeUnits)
            .Check(sample =>
            {
                var (layout, length, type, second) = sample;
                var table = new Table(
                    layout,
                    new StringField(new string('a', length)),
                    new StringField(second),
                    new ArrayField(type, new ulong[] { 1, 2 })
                );

                Assert.Equal(table.Bytes(), table.WrittenWithEncodedStrings());
            });

    /// <summary>
    /// A scratch has room for the most bytes that its strings can take, so strings of 3 bytes a code
    /// unit fill it to its last byte, and strings with more room than a scratch has are counted
    /// </summary>
    [Theory]
    [InlineData('a')]
    [InlineData('é')]
    [InlineData('€')]
    public void StringsWithRoomBelowAtAndAboveAScratchsAreWrittenAsTableBuilderWritesThem(char unit)
    {
        // Four strings of a table of uint32 offsets, each with a count of 4 bytes
        var atMost = (StringScratch.MaxRoom - 4 * sizeof(uint)) / 3;
        Assert.Equal(StringScratch.MaxRoom, 4 * sizeof(uint) + 3 * atMost);

        for (var length = atMost - 2; length <= atMost + 2; length++)
        {
            var table = new Table(
                GeneratedLayout,
                new StringField(new string(unit, length - 6)),
                new StringField(new string(unit, 5)),
                new StringField(""),
                new StringField(new string(unit, 1)),
                new ArrayField(ScalarType.Float64, new ulong[] { 1 })
            );

            Assert.Equal(table.Bytes(), table.WrittenWithEncodedStrings());
        }
    }

    [Fact]
    public void RoomIsACountAndThreeBytesForEachCodeUnit()
    {
        Assert.Equal(1, StringScratch.Room("", OffsetType.UInt8));
        Assert.Equal(2 + 3 * 2, StringScratch.Room("🦀", OffsetType.UInt16));
        Assert.Equal(4 + 3 * 5, StringScratch.Room("tafla", OffsetType.UInt32));
        Assert.Equal("value", Assert.Throws<ArgumentNullException>(() => StringScratch.Room(null!, OffsetType.UInt32)).ParamName);
    }

    [Fact]
    public void EncodeWritesEachStringsCountAndUtf8WhereTheLastEnded()
    {
        var strings = StringScratch.Rent(64);

        var first = strings.Encode(0, "é", OffsetType.UInt16);
        var second = strings.Encode(first, "\ud800", OffsetType.UInt16);
        var third = strings.Encode(second, "", OffsetType.UInt16);

        byte[] expected = [2, 0, 0xc3, 0xa9, 3, 0, 0xef, 0xbf, 0xbd, 0, 0];
        Assert.Equal((4, 9, 11), (first, second, third));
        Assert.Equal(expected, strings.Encoded(0, third).ToArray());
        Assert.Equal(expected[4..9], strings.Encoded(first, second).ToArray());
        strings.Return();
    }

    [Fact]
    public void MoreRoomThanAScratchHasThrowsArgumentOutOfRangeException()
    {
        StringScratch.Rent(StringScratch.MaxRoom).Return();

        Assert.Throws<ArgumentOutOfRangeException>(() => StringScratch.Rent(StringScratch.MaxRoom + 1L));
        Assert.Throws<ArgumentOutOfRangeException>(() => StringScratch.Rent(long.MaxValue));
    }

    /// <summary>
    /// A scratch rented while another is, as by code that writes a table while one is being written,
    /// is another's bytes, so neither's strings are written over
    /// </summary>
    [Fact]
    public void AScratchRentedWhileAnotherIsHoldsItsOwnStrings() =>
        Gen.Select(CodeUnits, CodeUnits)
            .Check(sample =>
            {
                var (outer, inner) = sample;

                var first = StringScratch.Rent(StringScratch.Room(outer, OffsetType.UInt32));
                var firstEnd = first.Encode(0, outer, OffsetType.UInt32);
                var expected = first.Encoded(0, firstEnd).ToArray();

                var second = StringScratch.Rent(StringScratch.Room(inner, OffsetType.UInt32));
                var secondEnd = second.Encode(0, inner, OffsetType.UInt32);
                second.Encoded(0, secondEnd).ToArray();
                second.Return();

                Assert.Equal(expected, first.Encoded(0, firstEnd).ToArray());
                first.Return();
            });

    /// <summary>Encoded strings that would end past the table throw before any is copied, as every field of a writer does</summary>
    [Fact]
    public void EncodedStringsLongerThanThoseSizedThrowNotAsSized()
    {
        var strings = StringScratch.Rent(64);
        var end = strings.Encode(0, "longer", OffsetType.UInt32);
        var sizer = new TableSizer(1);
        sizer.AddEncodedStrings(end - 1);

        var bytes = new byte[32];
        bytes.AsSpan().Fill(0xa5);
        var error = Assert.Throws<BuildException>(() =>
        {
            var writer = sizer.CreateWriter(bytes);
            writer.SetEncodedStrings(0, 1, strings.Encoded(0, end));
        });
        strings.Return();

        Assert.Equal(BuildErrorKind.NotAsSized, error.Kind);
        Assert.All(bytes[sizeof(uint)..], value => Assert.Equal(0xa5, value));
        Assert.Throws<ArgumentOutOfRangeException>(() => new TableSizer(1).AddEncodedStrings(-1));
    }

    /// <summary>The layout of a message without attributes</summary>
    private static readonly Layout GeneratedLayout = Layout.Headerless(OffsetType.UInt32);

    /// <summary>
    /// Returns the table with each of its own fields in turn as the next of <paramref name="values"/>
    /// says: as it is for 0 and 1, absent for 2, and otherwise a string of the value
    /// </summary>
    private static Table WithStrings(Table table, (int Kind, string Value)[] values)
    {
        var fields = table.Fields.Select(
            (field, index) =>
                values[index % values.Length] switch
                {
                    (0 or 1, _) => field,
                    (2, _) => new Absent(),
                    var (_, value) => new StringField(value),
                }
        );

        return table with { Fields = new Seq<Field>(fields) };
    }

    /// <summary>
    /// Checks that the table is rejected as too long, with the error of a sizer that counts its
    /// strings, whether they're counted or encoded once
    /// </summary>
    private static void AssertRejectedAsCounted(Table table)
    {
        var counted = Assert.Throws<BuildException>(() => table.Written());
        var encoded = Assert.Throws<BuildException>(() => table.WrittenWithEncodedStrings());

        Assert.Equal(BuildErrorKind.TooLong, counted.Kind);
        Assert.Equal(
            (counted.Kind, counted.Index, counted.Length, counted.OffsetType, counted.Message),
            (encoded.Kind, encoded.Index, encoded.Length, encoded.OffsetType, encoded.Message)
        );
    }

    /// <summary>Returns the bytes that TableBuilder writes, or null if it rejects the table as too long</summary>
    private static byte[]? Built(Table table)
    {
        try
        {
            return table.Bytes();
        }
        catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
        {
            return null;
        }
    }
}
