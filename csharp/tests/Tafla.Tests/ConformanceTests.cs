using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Text.Json;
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

    public static TheoryData<string> Reads => [.. Suite.Reads.Select(read => read.Name)];

    public static TheoryData<string> Rejections => [.. Suite.Rejections.Select(rejection => rejection.Name)];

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
    /// and then the field, which must fail with a decode error, and with its error when the case
    /// describes one
    /// </summary>
    [Theory]
    [MemberData(nameof(InvalidCases))]
    public void ReadsInvalidTablesUpToTheFieldThatFails(string name) => ReadsInvalidTable(Suite, name);

    /// <summary>
    /// Writes each conversion's value, a float, with the setters of float16 that round a float, as a
    /// field of a builder, of a writer and of a table recorded in place, and as an array's element, as
    /// the conversion's bytes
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

        var outer = new TableBuilder(1);
        outer.SetTable(2, value, static (item, value) =>
        {
            item.SetFloat16(value);
            item.SetFloat16Array([value]);
        });
        var reader = new TableReader(outer.ToArray());
        var table = reader.RootOffset(0);
        Assert.Equal(conversion.Bytes, reader.GetStruct(reader.FieldOffset(table, 0), 2).ToArray());

        // The array reads in the host's byte order, so it's compared by its element's bits
        ushort[] bits = [BinaryPrimitives.ReadUInt16LittleEndian(conversion.Bytes)];
        var read = reader.GetFloat16Array(reader.FieldOffset(table, 1));
        Assert.Equal(bits, MemoryMarshal.Cast<Half, ushort>(read).ToArray());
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

    /// <summary>Performs each read of bytes that aren't a table's, which returns its value or fails with its error</summary>
    [Theory]
    [MemberData(nameof(Reads))]
    public void ReadsReturnTheirValuesOrErrors(string name)
    {
        var read = Suite.Reads.Single(read => read.Name == name);

        var (value, error) = Perform(read);

        if (read.Error is { } expected)
        {
            Assert.Equal(expected, error);
        }
        else
        {
            Assert.Null(error);
            Assert.Equal(JsonSerializer.Serialize(read.Value), value);
        }
    }

    /// <summary>
    /// Builds each rejection up to its step, which must fail with its error, and its neighbour, which
    /// must succeed at that step, and when it has a length, finish as that many bytes. A .NET array
    /// holds a table of up to <see cref="Array.MaxLength"/> bytes, so a neighbour without a length may
    /// be longer than one, which its builder rejects as too long.
    /// </summary>
    [Theory]
    [MemberData(nameof(Rejections))]
    public void BuildersRejectEachRejectionAndBuildItsNeighbour(string name)
    {
        var rejection = Suite.Rejections.Single(rejection => rejection.Name == name);

        var error = Assert.Throws<BuildException>(() => rejection.Table.BuildTo(rejection.Fails, finish: false));
        Assert.Equal(rejection.Error, BuildError.Of(error));

        if (rejection.Neighbour is { } neighbour)
        {
            if (rejection.NeighbourLength is null)
            {
                try
                {
                    neighbour.BuildTo(rejection.Fails, finish: false);
                }
                catch (BuildException tooLong) when (tooLong.Kind == BuildErrorKind.TooLong)
                {
                    Assert.True(tooLong.Length > Array.MaxLength, tooLong.Message);
                }
            }
            else
            {
                var built = neighbour.BuildTo(rejection.Fails, finish: true);
                Assert.Equal(rejection.NeighbourLength, built?.LongLength);
            }
        }
    }

    [Fact]
    public void LoadsEveryCase()
    {
        Assert.NotEmpty(Suite.Valid);
        Assert.NotEmpty(Suite.Equivalent);
        Assert.NotEmpty(Suite.Invalid);
        Assert.NotEmpty(Suite.Conversions);
        Assert.NotEmpty(Suite.Reads);
        Assert.NotEmpty(Suite.Rejections);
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
        Assert.Empty(Presence.Reads);
        Assert.Empty(Presence.Rejections);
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
        var error = Assert.Throws<DecodeException>(() => Read.RootField(invalid.Bytes, table.Layout, invalid.Field, field));
        if (invalid.Error is { } described)
        {
            Assert.Equal(described, DecodeError.Of(error));
        }
    }

    /// <summary>Performs a read, and returns its value as JSON, as the suite describes values, or its error</summary>
    private static (string? Value, DecodeError? Error) Perform(ReadCase read)
    {
        var reader = new TableReader(read.Bytes, read.Layout.ToTableLayout());
        var position = read.Position;

        try
        {
            if (read.Read == "vector" && read.Index is { } item)
            {
                return VectorItem(reader.GetVector(position), item);
            }

            if (read.Read == "string[]" && read.Index is { } text)
            {
                return StringItem(reader.GetStringVector(position), text);
            }

            var value = read.Read switch
            {
                "field-offset" => JsonSerializer.Serialize(reader.FieldOffset(position, read.Index!.Value)),
                "struct" => BytesJson(reader.GetStruct(position, read.Size!.Value)),
                "struct[]" => BytesJson(reader.GetStructArray(position, read.Size!.Value)),
                "vector" => JsonSerializer.Serialize(reader.GetVector(position).Count),
                _ => ReadAsField(reader, read),
            };

            return (value, null);
        }
        catch (DecodeException error)
        {
            return (null, DecodeError.Of(error));
        }
    }

    /// <summary>
    /// Returns the bytes of item <paramref name="index"/> of a vector as JSON, which finding it from its
    /// ends and iterating to it must both find, and finding and iterating to it in place must fail as
    /// they do
    /// </summary>
    private static (string? Value, DecodeError? Error) VectorItem(Vector vector, int index)
    {
        var (item, error) = Attempt(vector, index, VectorWay.Get);
        Assert.Equal((item, error), Attempt(vector, index, VectorWay.Iterate));
        Assert.Equal(error, Attempt(vector, index, VectorWay.GetInPlace).Error);
        Assert.Equal(error, Attempt(vector, index, VectorWay.IterateInPlace).Error);

        return (error is null ? BytesJson(Convert.FromHexString(item!)) : null, error);
    }

    /// <summary>
    /// Returns string <paramref name="index"/> of a vector of strings as JSON, which finding it from its
    /// ends and enumerating to it, past any string before it that fails, must both find, or fail at
    /// </summary>
    private static (string? Value, DecodeError? Error) StringItem(StringVector view, int index)
    {
        (string? Value, DecodeError? Error) found;
        try
        {
            found = (view[index], null);
        }
        catch (DecodeException error)
        {
            found = (null, DecodeError.Of(error));
        }

        Assert.Equal(found, Enumerated(view, index));
        return (found.Value is { } value ? JsonSerializer.Serialize(value) : null, found.Error);
    }

    /// <summary>String <paramref name="index"/> of a vector of strings, found by its enumerator, which moves on past a string that fails</summary>
    private static (string? Value, DecodeError? Error) Enumerated(StringVector view, int index)
    {
        var enumerator = view.GetEnumerator();
        for (var position = 0; ; position++)
        {
            try
            {
                if (!enumerator.MoveNext())
                {
                    throw new ArgumentOutOfRangeException(nameof(index));
                }

                if (position == index)
                {
                    return (enumerator.Current, null);
                }
            }
            catch (DecodeException error) when (position == index)
            {
                return (null, DecodeError.Of(error));
            }
            catch (DecodeException)
            {
                // A string before it that fails
            }
        }
    }

    private enum VectorWay
    {
        Get,
        GetInPlace,
        Iterate,
        IterateInPlace,
    }

    /// <summary>
    /// Finds item <paramref name="index"/> of a vector in one way, and returns its bytes, which an item
    /// read in place has to the end of its parent's, or the error of finding it
    /// </summary>
    private static (string? Item, DecodeError? Error) Attempt(Vector vector, int index, VectorWay way)
    {
        try
        {
            var item = way switch
            {
                VectorWay.Get => vector.Get(index),
                VectorWay.GetInPlace => vector.GetInPlace(index),
                VectorWay.Iterate => Nth(vector.Items(), index),
                _ => Nth(vector.ItemsInPlace(), index),
            };

            return (Convert.ToHexString(item), null);
        }
        catch (DecodeException error)
        {
            return (null, DecodeError.Of(error));
        }
    }

    private static ReadOnlySpan<byte> Nth(VectorItems items, int index)
    {
        var position = 0;
        foreach (var item in items)
        {
            if (position == index)
            {
                return item;
            }

            position++;
        }

        throw new ArgumentOutOfRangeException(nameof(index));
    }

    /// <summary>
    /// Reads a value of a field's type, as reading a field of a table reads it, and returns it as JSON,
    /// as the suite describes it
    /// </summary>
    private static string ReadAsField(TableReader reader, ReadCase read)
    {
        // A field of the type, whose value a read that fails doesn't need
        var value = read.Value ?? JsonSerializer.SerializeToElement<object>(
            read.Read.EndsWith("[]", StringComparison.Ordinal) ? Array.Empty<int>() : read.Read == "string" ? "" : 0
        );
        var description = new Dictionary<string, object> { ["type"] = read.Read, ["value"] = value };
        var field = Suite.ParseField(JsonSerializer.SerializeToElement(description));

        Assert.Equal(field, Read.Field(reader, read.Position, field));
        return JsonSerializer.Serialize(value);
    }

    private static string BytesJson(ReadOnlySpan<byte> bytes) => JsonSerializer.Serialize(bytes.ToArray().Select(value => (int)value));
}
