using System.Buffers.Binary;
using System.Text;
using CsCheck;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// The builder writes a string, and each string of a vector of strings, in one pass: it encodes the
/// string into room for the most bytes that its UTF-8 can take, 3 for each UTF-16 code unit, and
/// writes the count once it's known. These are the cases at the edges of that room: empty strings,
/// lone surrogates, which take 3 bytes as U+FFFD, characters of 3 bytes, which fill it, those of 4,
/// which take 2 a code unit, and strings at the offset type's limit, where the room would pass it.
/// A string is laid out as an array of uint8s, its count and then its bytes, so its UTF-8 is read
/// back as one, as written, without decoding it.
/// </summary>
public class StringFieldTests
{
    /// <summary>Strings of any UTF-16 code units, of up to 300, lone surrogates too</summary>
    private static readonly Gen<string> AnyUtf16 =
        Gen.Frequency<char>(
                (4, Gen.Char['a', 'z']),
                (1, Gen.Char['\u0080', '\u07ff']),
                (1, Gen.Char['\u0800', '\uffff']),
                (1, Gen.Char['\ud800', '\udfff'])
            )
            .Array[0, 300]
            .Select(characters => new string(characters));

    /// <summary>Tables of the offset types whose limits a string reaches within a test</summary>
    private static readonly Gen<Table> ShortTables =
        Strategy.TablesOf(Strategy.LayoutsOf(Gen.OneOf(OffsetType.UInt8, OffsetType.UInt16)));

    /// <summary>Strings at the edges of the room for them, and lone surrogates at each end</summary>
    public static readonly TheoryData<string> Edges =
    [
        "",
        "\ud800",
        "\udfff",
        "\udc00\ud800",
        "a\ud800",
        "\udbffa",
        "東",
        "東京都",
        "😀",
        "a😀",
        "😀\ud83d",
        new string('東', 100),
        string.Concat(Enumerable.Repeat("😀", 50)),
        new string('a', 100) + "\ud800",
    ];

    /// <summary>
    /// A string of any UTF-16, after a field of any length, which moves it within the bytes that the
    /// builder has grown to, and before an aligned array, whose padding must be zero, is its
    /// <see cref="Encoding.UTF8"/> bytes, and the table those that a sizer's writer writes
    /// </summary>
    [Fact]
    public void WritesTheUtf8OfAnyStringAsAWriterDoes() =>
        Gen.Select(Gen.Byte.Array[0, 200], AnyUtf16, Gen.OneOf(OffsetType.UInt16, OffsetType.UInt32)).Check(sample =>
        {
            var (before, value, offsetType) = sample;
            var layout = new TableLayout { OffsetType = offsetType };

            var builder = new TableBuilder(3, layout);
            builder.SetUInt8Array(before);
            builder.SetString(value);
            builder.SetInt64Array([-1]);
            var bytes = builder.ToArray();

            var sizer = new TableSizer(3, layout);
            sizer.AddUInt8Array(before.Length);
            sizer.AddString(value);
            sizer.AddInt64Array(1);
            var writer = sizer.CreateWriter();
            writer.SetUInt8Array(0, before);
            writer.SetString(1, value);
            writer.SetInt64Array(2, [-1]);

            Assert.Equal(writer.Bytes, bytes);
            var reader = new TableReader(bytes, layout);
            Assert.Equal(Encoding.UTF8.GetBytes(value), reader.GetUInt8Array(reader.RootOffset(1)).ToArray());
        });

    /// <summary>A vector of strings of any UTF-16 holds each one's <see cref="Encoding.UTF8"/> bytes, as a writer writes it</summary>
    [Fact]
    public void WritesTheUtf8OfAnyVectorOfStringsAsAWriterDoes() =>
        Gen.Select(Gen.Byte.Array[0, 200], AnyUtf16.Array[0, 8], Gen.OneOf(OffsetType.UInt16, OffsetType.UInt32)).Check(sample =>
        {
            var (before, values, offsetType) = sample;
            var layout = new TableLayout { OffsetType = offsetType };

            var builder = new TableBuilder(3, layout);
            builder.SetUInt8Array(before);
            builder.SetStringVector(values);
            builder.SetInt64Array([-1]);
            var bytes = builder.ToArray();

            var sizer = new TableSizer(3, layout);
            sizer.AddUInt8Array(before.Length);
            sizer.AddStringVector(values);
            sizer.AddInt64Array(1);
            var writer = sizer.CreateWriter();
            writer.SetUInt8Array(0, before);
            writer.SetStringVector(1, values);
            writer.SetInt64Array(2, [-1]);

            Assert.Equal(writer.Bytes, bytes);
        });

    [Theory]
    [MemberData(nameof(Edges))]
    public void WritesAStringAtTheEdgesOfItsRoomAsItsUtf8(string value)
    {
        var utf8 = Encoding.UTF8.GetBytes(value);

        var builder = new TableBuilder(2);
        builder.SetString(value);
        builder.SetStringVector(value, value);
        var bytes = builder.ToArray();

        // The offsets, then the string's count and UTF-8, and the vector's count, ends and strings
        var expected = new List<byte>();
        expected.AddRange(Slot(8u));
        expected.AddRange(Slot(12u + (uint)utf8.Length));
        expected.AddRange(Slot((uint)utf8.Length));
        expected.AddRange(utf8);
        expected.AddRange(Slot(2u));
        expected.AddRange(Slot(12u + (uint)utf8.Length));
        expected.AddRange(Slot(12u + 2 * (uint)utf8.Length));
        expected.AddRange(utf8);
        expected.AddRange(utf8);
        Assert.Equal(expected, bytes);
    }

    /// <summary>
    /// After a uint8, a string as long as fits fills a table of uint8 or uint16 offsets, whether its
    /// room of 3 bytes a code unit fits too or would pass the limit, and a string of a byte more is
    /// rejected with the length that it would make the table, leaving the builder as it was. A
    /// character of 4 bytes, or 3, that would end past the limit is rejected whole.
    /// </summary>
    [Theory]
    [InlineData(OffsetType.UInt8, "a")]
    [InlineData(OffsetType.UInt8, "é")]
    [InlineData(OffsetType.UInt8, "東")]
    [InlineData(OffsetType.UInt8, "😀")]
    [InlineData(OffsetType.UInt8, "\ud800")]
    [InlineData(OffsetType.UInt16, "a")]
    [InlineData(OffsetType.UInt16, "東")]
    [InlineData(OffsetType.UInt16, "😀")]
    public void AStringFillsATableOfNarrowOffsetsAndAByteMoreIsRejected(OffsetType offsetType, string character)
    {
        var layout = new TableLayout { OffsetType = offsetType };
        var most = (int)offsetType.MaxValue;
        // Two offsets, the uint8, and the string's count
        var room = most - 3 * offsetType.Size - 1;
        var longest = Filling(character, room);
        var oneMore = Filling(character, room + 1);
        var widest = Filling(character, room - room % Encoding.UTF8.GetByteCount(character)) + character;

        var builder = new TableBuilder(2, layout);
        builder.SetUInt8(7);
        foreach (var tooLong in new[] { oneMore, widest })
        {
            var error = Assert.Throws<BuildException>(() => builder.SetString(tooLong));
            var length = most - room + Encoding.UTF8.GetByteCount(tooLong);
            Assert.Equal((BuildErrorKind.TooLong, 1, (long)length, offsetType), (error.Kind, error.Index, error.Length, error.OffsetType));
        }

        builder.SetString(longest);
        var bytes = builder.ToArray();

        var reader = new TableReader(bytes, layout);
        Assert.Equal(most, bytes.Length);
        Assert.Equal(7, reader.GetUInt8(reader.RootOffset(0)));
        Assert.Equal(Encoding.UTF8.GetBytes(longest), reader.GetUInt8Array(reader.RootOffset(1)).ToArray());
    }

    /// <summary>
    /// After a uint8, a vector of strings as long as fits fills a table of uint8 or uint16 offsets,
    /// and one of a byte more is rejected with the length that it would make the table, leaving the
    /// builder as it was
    /// </summary>
    [Theory]
    [InlineData(OffsetType.UInt8, "a")]
    [InlineData(OffsetType.UInt8, "東")]
    [InlineData(OffsetType.UInt8, "😀")]
    [InlineData(OffsetType.UInt16, "a")]
    [InlineData(OffsetType.UInt16, "東")]
    [InlineData(OffsetType.UInt16, "\udc00")]
    public void AVectorOfStringsFillsATableOfNarrowOffsetsAndAByteMoreIsRejected(OffsetType offsetType, string character)
    {
        var layout = new TableLayout { OffsetType = offsetType };
        var most = (int)offsetType.MaxValue;
        // Two offsets, the uint8, and the vector's count and its two ends
        var room = most - 5 * offsetType.Size - 1;
        var first = Filling(character, room / 2);
        var longest = Filling(character, room - room / 2);
        var oneMore = Filling(character, room - room / 2 + 1);

        var builder = new TableBuilder(2, layout);
        builder.SetUInt8(7);
        var error = Assert.Throws<BuildException>(() => builder.SetStringVector(first, oneMore));
        Assert.Equal((BuildErrorKind.TooLong, 1, most + 1L, offsetType), (error.Kind, error.Index, error.Length, error.OffsetType));

        builder.SetStringVector(first, longest);
        var bytes = builder.ToArray();

        var reader = new TableReader(bytes, layout);
        Assert.Equal(most, bytes.Length);
        Assert.Equal(7, reader.GetUInt8(reader.RootOffset(0)));
        Assert.Equal([AsWritten(first), AsWritten(longest)], reader.GetStringVector(reader.RootOffset(1)).ToArray());
    }

    /// <summary>
    /// Strings and vectors of strings too long for a table of uint8 or uint16 offsets, rejected
    /// before any of its fields, leave no bytes behind, though the builder may have encoded part of
    /// them before they passed the limit: it then writes the table that a fresh builder does, whose
    /// fields that follow them are padded with zeros, up to an aligned array last.
    /// </summary>
    [Fact]
    public void StringsTooLongLeaveNoBytesBehind() =>
        ShortTables.Select(WithAlignedArray)
            .Where(table => Fits(table))
            .SelectMany(table =>
                Gen.Select(Gen.Int[0, table.Fields.Count - 1], TooLongStrings(table.Layout.OffsetType))
                    .Array[1, 4]
                    .Select(rejected => (table, rejected))
            )
            .Check(sample =>
            {
                var (table, rejected) = sample;
                var offsetType = table.Layout.OffsetType;
                var builder = table.Builder();

                for (var index = 0; index < table.Fields.Count; index++)
                {
                    foreach (var (at, tooLong) in rejected)
                    {
                        if (at == index)
                        {
                            var error = Assert.Throws<BuildException>(() => tooLong.Set(builder));
                            Assert.Equal((BuildErrorKind.TooLong, index, offsetType), (error.Kind, error.Index, error.OffsetType));
                        }
                    }

                    Build.Set(builder, table.Fields[index]);
                }

                Assert.Equal(table.Bytes(), builder.ToArray());
            });

    /// <summary>A string, or a vector of strings, too long for a table</summary>
    private sealed record TooLong(bool IsVector, Seq<string> Strings)
    {
        public void Set(TableBuilder builder)
        {
            if (IsVector)
            {
                builder.SetStringVector([.. Strings]);
            }
            else
            {
                builder.SetString(Strings[0]);
            }
        }
    }

    /// <summary>
    /// Strings too long for any table of <paramref name="offsetType"/>, alone or among strings of any
    /// UTF-16 in a vector: any UTF-16, then as many of a character of 1 to 4 bytes, or of a lone
    /// surrogate, as take its UTF-8 past the limit. Those of fewer code units than the room left in
    /// the table are encoded in part before they pass it.
    /// </summary>
    private static Gen<TooLong> TooLongStrings(OffsetType offsetType)
    {
        var tooLong = Gen.Select(
            AnyUtf16,
            Gen.OneOf("a", "é", "東", "😀", "\ud800"),
            Gen.Int[1, 4],
            (start, character, more) =>
            {
                var missing = Math.Max(0, (int)offsetType.MaxValue - Encoding.UTF8.GetByteCount(start));
                var count = missing / Encoding.UTF8.GetByteCount(character) + more;

                return start + string.Concat(Enumerable.Repeat(character, count));
            }
        );

        return Gen.OneOf(
            tooLong.Select(value => new TooLong(false, new Seq<string>([value]))),
            Gen.Select(
                AnyUtf16.Array[0, 3],
                tooLong,
                AnyUtf16.Array[0, 3],
                (before, value, after) => new TooLong(true, new Seq<string>([.. before, value, .. after]))
            )
        );
    }

    /// <summary>The table with an array of an int64 after its fields, aligned to 8 bytes, which may need padding</summary>
    private static Table WithAlignedArray(Table table) =>
        table with { Fields = new Seq<Field>([.. table.Fields, new ArrayField(ScalarType.Int64, new ulong[] { ulong.MaxValue })]) };

    /// <summary>Whether the table fits its offset type</summary>
    private static bool Fits(Table table)
    {
        try
        {
            table.Bytes();
            return true;
        }
        catch (BuildException error) when (error.Kind == BuildErrorKind.TooLong)
        {
            return false;
        }
    }

    /// <summary>A count, offset or end as a table of uint32 offsets holds it, little-endian on any host</summary>
    private static byte[] Slot(uint value)
    {
        var slot = new byte[sizeof(uint)];
        BinaryPrimitives.WriteUInt32LittleEndian(slot, value);

        return slot;
    }

    /// <summary>The string that reads back from a string written as <paramref name="value"/>, with each lone surrogate as U+FFFD</summary>
    private static string AsWritten(string value) => Encoding.UTF8.GetString(Encoding.UTF8.GetBytes(value));

    /// <summary>
    /// A string of <paramref name="byteLength"/> bytes of UTF-8: as many of <paramref name="character"/>
    /// as fit, and ASCII after them for the rest
    /// </summary>
    private static string Filling(string character, int byteLength)
    {
        var width = Encoding.UTF8.GetByteCount(character);

        return string.Concat(Enumerable.Repeat(character, byteLength / width)) + new string('a', byteLength % width);
    }
}
