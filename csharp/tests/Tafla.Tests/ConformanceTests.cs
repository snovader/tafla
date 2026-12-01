using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// Reads and rebuilds the tables of tafla's conformance suite, which the TypeScript runtime writes,
/// and its cases of presence, in conformance/presence/: tables with absent fields, and tables that a
/// reader of a later revision of their format reads, finding the fields that it knows after theirs
/// missing. See conformance/README.md at the root of the repository for the format of their
/// descriptions in cases.json.
/// </summary>
public class ConformanceTests
{
    private static Suite Suite => Suite.Instance;

    private static Suite Presence => Suite.Presence;

    public static TheoryData<string> ValidCases => [.. Suite.Valid.Select(valid => valid.Name)];

    public static TheoryData<string> EquivalentCases => [.. Suite.Equivalent.Select(equivalent => equivalent.Name)];

    public static TheoryData<string> InvalidCases => [.. Suite.Invalid.Select(invalid => invalid.Name)];

    public static TheoryData<string> Conversions => [.. Suite.Conversions.Select(conversion => conversion.Name)];

    public static TheoryData<string> ValidCasesOfPresence => [.. Presence.Valid.Select(valid => valid.Name)];

    public static TheoryData<string> InvalidCasesOfPresence => [.. Presence.Invalid.Select(invalid => invalid.Name)];

    [Theory]
    [MemberData(nameof(ValidCases))]
    public void ReadsEveryValidTable(string name) => ReadsValidTable(Suite, name);

    [Theory]
    [MemberData(nameof(ValidCases))]
    public void RebuildsEveryValidTableByteForByte(string name) => RebuildsValidTable(Suite, name);

    /// <summary>
    /// Rebuilds every valid table with the tables nested in it that a builder writes in place,
    /// without a header and with their parent's offset type, recorded in place, byte for byte
    /// </summary>
    [Theory]
    [MemberData(nameof(ValidCases))]
    public void RebuildsEveryValidTableRecordedInPlaceByteForByte(string name) => RebuildsValidTableInPlace(Suite, name);

    /// <summary>
    /// Writes every valid table whose nested tables a writer writes in place, without a header and
    /// with their parent's offset type, with a sizer and a writer, byte for byte
    /// </summary>
    [Theory]
    [MemberData(nameof(ValidCases))]
    public void RewritesEveryValidTableNestedInPlaceByteForByte(string name) => RewritesValidTable(Suite, name);

    /// <summary>
    /// Reads every equivalent table, whose bytes differ from its valid case's, as the valid case's
    /// description, header included
    /// </summary>
    [Theory]
    [MemberData(nameof(EquivalentCases))]
    public void ReadsEquivalentTablesAsTheirValidCase(string name)
    {
        var equivalent = Suite.Equivalent.Single(equivalent => equivalent.Name == name);
        var table = Suite.TableOf(equivalent.Case);

        Assert.Equal(table, Read.Table(equivalent.Bytes, table));
    }

    /// <summary>
    /// Reads the root fields before the invalid case's field, which must hold their described values,
    /// and then the field, which must fail with a decode error
    /// </summary>
    [Theory]
    [MemberData(nameof(InvalidCases))]
    public void ReadsInvalidTablesUpToTheFieldThatFails(string name) => ReadsInvalidTable(Suite, name);

    /// <summary>
    /// Writes each conversion's value, a float, with the setters of float16 that round a float, as a
    /// field of a builder and of a writer, and as an array's element, as the conversion's bytes
    /// </summary>
    [Theory]
    [MemberData(nameof(Conversions))]
    public void WritesEveryConversionAsItsBytes(string name)
    {
        var conversion = Suite.Conversions.Single(conversion => conversion.Name == name);
        Assert.Equal(ScalarType.Float16, conversion.Type);

        // Exact, as the suite's values are as float32s
        var value = (float)conversion.Value;
        byte[] field = [4, 0, 0, 0, .. conversion.Bytes];
        byte[] array = [4, 0, 0, 0, 1, 0, 0, 0, .. conversion.Bytes];

        var builder = new TableBuilder(1);
        builder.SetFloat16(value);
        Assert.Equal(field, builder.ToArray());

        var sizer = new TableSizer(1);
        sizer.AddFloat16();
        var writer = sizer.CreateWriter();
        writer.SetFloat16(0, value);
        Assert.Equal(field, writer.Bytes);

        var arrayBuilder = new TableBuilder(1);
        arrayBuilder.SetFloat16Array([value]);
        Assert.Equal(array, arrayBuilder.ToArray());

        var arraySizer = new TableSizer(1);
        arraySizer.AddFloat16Array(1);
        var arrayWriter = arraySizer.CreateWriter();
        arrayWriter.SetFloat16Array(0, [value]);
        Assert.Equal(array, arrayWriter.Bytes);
    }

    /// <summary>Reads each conversion's bytes as the float16 that its value rounds to, by their bits</summary>
    [Theory]
    [MemberData(nameof(Conversions))]
    public void ReadsEveryConversionsBytesAsTheValueRounded(string name)
    {
        var conversion = Suite.Conversions.Single(conversion => conversion.Name == name);
        var reader = new TableReader([4, 0, 0, 0, .. conversion.Bytes]);

        var read = reader.GetFloat16(reader.RootOffset(0));

        // .NET rounds a double to a Half once, as the format does, and keeps a NaN's sign and the top
        // of its payload, which the quiet NaN has none of
        Assert.Equal(BitConverter.HalfToUInt16Bits((Half)conversion.Value), BitConverter.HalfToUInt16Bits(read));
    }

    [Fact]
    public void LoadsEveryCase()
    {
        Assert.NotEmpty(Suite.Valid);
        Assert.NotEmpty(Suite.Equivalent);
        Assert.NotEmpty(Suite.Invalid);
        Assert.NotEmpty(Suite.Conversions);
    }

    // The cases of presence. Their absent fields must have the offset 0, and a table's count of
    // missing fields must be what its description gives.

    [Theory]
    [MemberData(nameof(ValidCasesOfPresence))]
    public void ReadsEveryValidTableOfPresence(string name) => ReadsValidTable(Presence, name);

    [Theory]
    [MemberData(nameof(ValidCasesOfPresence))]
    public void RebuildsEveryValidTableOfPresenceByteForByte(string name) => RebuildsValidTable(Presence, name);

    [Theory]
    [MemberData(nameof(ValidCasesOfPresence))]
    public void RebuildsEveryValidTableOfPresenceRecordedInPlaceByteForByte(string name) =>
        RebuildsValidTableInPlace(Presence, name);

    [Theory]
    [MemberData(nameof(ValidCasesOfPresence))]
    public void RewritesEveryValidTableOfPresenceNestedInPlaceByteForByte(string name) => RewritesValidTable(Presence, name);

    [Theory]
    [MemberData(nameof(InvalidCasesOfPresence))]
    public void ReadsInvalidTablesOfPresenceUpToTheFieldThatFails(string name) => ReadsInvalidTable(Presence, name);

    [Fact]
    public void LoadsEveryCaseOfPresence()
    {
        Assert.NotEmpty(Presence.Valid);
        Assert.Empty(Presence.Equivalent);
        Assert.NotEmpty(Presence.Invalid);
        Assert.Empty(Presence.Conversions);
    }

    private static void ReadsValidTable(Suite suite, string name)
    {
        var valid = suite.Valid.Single(valid => valid.Name == name);

        Assert.Equal(valid.Table, Read.Table(valid.Bytes, valid.Table));
    }

    private static void RebuildsValidTable(Suite suite, string name)
    {
        var valid = suite.Valid.Single(valid => valid.Name == name);

        Assert.Equal(valid.Bytes, valid.Table.Bytes());
    }

    private static void RebuildsValidTableInPlace(Suite suite, string name)
    {
        var valid = suite.Valid.Single(valid => valid.Name == name);

        Assert.Equal(valid.Bytes, valid.Table.BuiltInPlace().ToArray());
    }

    private static void RewritesValidTable(Suite suite, string name)
    {
        var valid = suite.Valid.Single(valid => valid.Name == name);
        if (valid.Table.NestedInPlace() != valid.Table)
        {
            return;
        }

        Assert.Equal(valid.Bytes, valid.Table.Written());
    }

    private static void ReadsInvalidTable(Suite suite, string name)
    {
        var invalid = suite.Invalid.Single(invalid => invalid.Name == name);
        var table = suite.TableOf(invalid.Case);

        for (var index = 0; index < invalid.Field; index++)
        {
            var expected = table.Fields[index];
            Assert.Equal(expected, Read.RootField(invalid.Bytes, table.Layout, index, expected));
        }

        var field = table.Fields[invalid.Field];
        Assert.Throws<DecodeException>(() => Read.RootField(invalid.Bytes, table.Layout, invalid.Field, field));
    }
}
