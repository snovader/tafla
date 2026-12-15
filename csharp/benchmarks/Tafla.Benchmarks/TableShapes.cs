using System;
using System.Linq;
using System.Runtime.CompilerServices;

namespace Tafla.Benchmarks;

/// <summary>
/// The fields of the table that a shape of <see cref="TableShapes"/> nests in a root of one field,
/// which it sets on a <see cref="TableBuilder"/> of its own, or on the table recorded in place.
/// </summary>
internal interface ITableContents
{
    /// <summary>The table's fields</summary>
    int Fields { get; }

    /// <summary>Sets every field of the table on its own builder.</summary>
    void Fill(TableBuilder table);

    /// <summary>Sets every field of the table recorded in place.</summary>
    void Fill(TableBuilder.Item table);

    /// <summary>Whether the table at <paramref name="table"/> holds every value of the shape's.</summary>
    bool Reads(TableReader reader, int table);
}

/// <summary>
/// The fields of each table of a vector that a shape of <see cref="TableShapes"/> nests in a root of
/// one field, which it sets on a <see cref="TableBuilder"/> of each item, or on each item recorded in
/// place.
/// </summary>
internal interface IItemContents
{
    /// <summary>The fields of each item</summary>
    int Fields { get; }

    /// <summary>Sets every field of item <paramref name="index"/> on its own builder.</summary>
    void Fill(TableBuilder item, int index);

    /// <summary>Sets every field of item <paramref name="index"/>, recorded in place.</summary>
    void Fill(TableBuilder.Item item, int index);

    /// <summary>Whether <paramref name="item"/>, read at its start, holds every value of item <paramref name="index"/>.</summary>
    bool Reads(TableReader item, int index);
}

/// <summary>
/// The shapes of tables that later changes to <see cref="TableBuilder"/> must hold, the same in every
/// language: tables of arrays and strings at the sizes where a builder could switch between copying
/// and keeping a value, many short strings and scalars, vectors of many small tables, and a vector
/// too long for its table. Each nests a table, or a vector of tables, in a root, and is written in
/// the suite's two ways: from a builder of each table, nested with
/// <see cref="TableBuilder.SetTable(TableBuilder)"/> or
/// <see cref="TableBuilder.SetVector(ReadOnlySpan{NestedTable})"/>, and in place, with the overloads
/// that take a <see langword="static"/> lambda and its state.
/// </summary>
internal static class TableShapes
{
    /// <summary>The byte of each uint8 array of the tables of arrays</summary>
    public const byte ArrayByte = 9;

    /// <summary>The elements of each array of the tables of arrays of 1,000 elements</summary>
    public const int ArrayElements = 1_000;

    /// <summary>The character of each string of the tables of strings</summary>
    public const char StringCharacter = 's';

    /// <summary>The string of each table of short strings: 8 bytes of ASCII</summary>
    public static readonly string ShortString = new('h', 8);

    /// <summary>The elements of each int16 array: each its index - 500</summary>
    public static readonly short[] Int16Elements = Enumerable.Range(0, ArrayElements).Select(index => (short)(index - 500)).ToArray();

    /// <summary>The elements of each float64 array: each its index + 0.5</summary>
    public static readonly double[] Float64Elements = Enumerable.Range(0, ArrayElements).Select(index => index + 0.5).ToArray();

    /// <summary>The rows of the padded document</summary>
    public const int DocumentRows = 1_000;

    /// <summary>The uint8 array of one byte before the padded document, which leaves it unaligned</summary>
    public static readonly byte[] DocumentPrefix = [1];

    /// <summary>The padded document's int32 column: each row's index</summary>
    public static readonly int[] DocumentInts = Enumerable.Range(0, DocumentRows).ToArray();

    /// <summary>The padded document's float64 column: each row's index + 0.5</summary>
    public static readonly double[] DocumentFloats = Enumerable.Range(0, DocumentRows).Select(row => row + 0.5).ToArray();

    /// <summary>The string of each table of 32 bytes: 16 bytes of ASCII</summary>
    public static readonly string SmallTableString = new('r', 16);

    /// <summary>The float32 array of each table of 512 bytes: 124 elements, each its index + 0.25</summary>
    public static readonly float[] LargeTableElements = Enumerable.Range(0, 124).Select(index => index + 0.25f).ToArray();

    /// <summary>The layout of the vector that's rejected, whose uint16 offsets limit a table to 65,535 bytes</summary>
    public static readonly TableLayout UInt16Layout = new() { OffsetType = OffsetType.UInt16 };

    /// <summary>The bytes of the uint8 array of each item of the vector that's rejected</summary>
    public static readonly byte[] RejectedBytes = BytesOf(996);

    /// <summary>The items of the vector that's rejected, which make it about 2 MB</summary>
    public const int RejectedItems = 2_000;

    /// <summary>
    /// The length that the vector that's rejected makes its root: the offset of the root's one field,
    /// the vector's count and the end of each item, and the items, each of an offset, its array's
    /// count and the array of 996 bytes
    /// </summary>
    public const long RejectedLength = 2 + 2 + (RejectedItems * (2 + 2 + 2 + 996));

    /// <summary>A string of <paramref name="length"/> bytes of ASCII, for the tables of strings</summary>
    public static string StringOf(int length) => new(StringCharacter, length);

    /// <summary><paramref name="length"/> bytes of <see cref="ArrayByte"/>, for the tables of uint8 arrays</summary>
    public static byte[] BytesOf(int length) => Enumerable.Repeat(ArrayByte, length).ToArray();

    /// <summary>
    /// Whether <paramref name="bytes"/> hold a root of a uint8 array of one byte, 1, and the padded
    /// document, at a multiple of 8 bytes, with its float64 column aligned and every value
    /// </summary>
    public static bool ReadsPaddedDocument(byte[] bytes)
    {
        var reader = new TableReader(bytes);
        var document = reader.RootOffset(1);
        if (!reader.GetUInt8Array(reader.RootOffset(0)).SequenceEqual(DocumentPrefix) || document % sizeof(double) != 0)
        {
            return false;
        }

        var column = reader.FieldOffset(document, 2);

        return reader.GetUInt32(reader.FieldOffset(document, 0)) == DocumentRows
            && reader.GetInt32Array(reader.FieldOffset(document, 1)).SequenceEqual(DocumentInts)
            && (column + sizeof(uint)) % sizeof(double) == 0
            && Bits.Same(reader.GetFloat64Array(column), DocumentFloats);
    }

    /// <summary>
    /// Returns no bytes once <paramref name="set"/> throws the builder's error for a root too long for
    /// uint16 offsets, for its one field and <see cref="RejectedLength"/>, and throws otherwise, with
    /// whatever else it throws, such as an item's own error.
    /// </summary>
    public static byte[] Rejected<TState>(TState state, Action<TState> set)
    {
        try
        {
            set(state);
        }
        catch (BuildException error) when (IsRejection(error))
        {
            return [];
        }

        throw new InvalidOperationException("The builder wrote a vector too long for uint16 offsets");
    }

    /// <summary>Whether <paramref name="error"/> is the builder's error for the rejected vector's root</summary>
    private static bool IsRejection(BuildException error) =>
        error.Kind == BuildErrorKind.TooLong
        && error.OffsetType == OffsetType.UInt16
        && error.Index == 0
        && error.Length == RejectedLength;
}

/// <summary>A table of <paramref name="count"/> uint8 arrays, each <paramref name="bytes"/>, one array shared.</summary>
internal readonly struct UInt8Arrays(int count, byte[] bytes) : ITableContents
{
    public int Fields => count;

    public void Fill(TableBuilder table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetUInt8Array(bytes);
        }
    }

    public void Fill(TableBuilder.Item table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetUInt8Array(bytes);
        }
    }

    public bool Reads(TableReader reader, int table)
    {
        for (var index = 0; index < count; index++)
        {
            if (!reader.GetUInt8Array(reader.FieldOffset(table, index)).SequenceEqual(bytes))
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>A table of <paramref name="count"/> int16 arrays of 1,000 elements, each its index - 500.</summary>
internal readonly struct Int16Arrays(int count) : ITableContents
{
    public int Fields => count;

    public void Fill(TableBuilder table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetInt16Array(TableShapes.Int16Elements);
        }
    }

    public void Fill(TableBuilder.Item table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetInt16Array(TableShapes.Int16Elements);
        }
    }

    public bool Reads(TableReader reader, int table)
    {
        for (var index = 0; index < count; index++)
        {
            if (!reader.GetInt16Array(reader.FieldOffset(table, index)).SequenceEqual(TableShapes.Int16Elements))
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>
/// A table of a uint8, 1, and <paramref name="count"/> float64 arrays of 1,000 elements, each its
/// index + 0.5, so that the first array is padded. Each array's elements are aligned to 8 bytes from
/// the start of the root.
/// </summary>
internal readonly struct Float64Arrays(int count) : ITableContents
{
    public int Fields => 1 + count;

    public void Fill(TableBuilder table)
    {
        table.SetUInt8(1);
        for (var index = 0; index < count; index++)
        {
            table.SetFloat64Array(TableShapes.Float64Elements);
        }
    }

    public void Fill(TableBuilder.Item table)
    {
        table.SetUInt8(1);
        for (var index = 0; index < count; index++)
        {
            table.SetFloat64Array(TableShapes.Float64Elements);
        }
    }

    public bool Reads(TableReader reader, int table)
    {
        if (reader.GetUInt8(reader.FieldOffset(table, 0)) != 1)
        {
            return false;
        }

        for (var field = 1; field <= count; field++)
        {
            // The elements follow the array's uint32 count
            var array = reader.FieldOffset(table, field);
            if ((array + sizeof(uint)) % sizeof(double) != 0 || !Bits.Same(reader.GetFloat64Array(array), TableShapes.Float64Elements))
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>A table of <paramref name="count"/> strings, each <paramref name="value"/>.</summary>
internal readonly struct Strings(int count, string value) : ITableContents
{
    public int Fields => count;

    public void Fill(TableBuilder table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetString(value);
        }
    }

    public void Fill(TableBuilder.Item table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetString(value);
        }
    }

    public bool Reads(TableReader reader, int table)
    {
        for (var index = 0; index < count; index++)
        {
            if (reader.GetString(reader.FieldOffset(table, index)) != value)
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>A table of <paramref name="count"/> uint32s, each its index.</summary>
internal readonly struct UInt32s(int count) : ITableContents
{
    public int Fields => count;

    public void Fill(TableBuilder table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetUInt32((uint)index);
        }
    }

    public void Fill(TableBuilder.Item table)
    {
        for (var index = 0; index < count; index++)
        {
            table.SetUInt32((uint)index);
        }
    }

    public bool Reads(TableReader reader, int table)
    {
        for (var index = 0; index < count; index++)
        {
            if (reader.GetUInt32(reader.FieldOffset(table, index)) != (uint)index)
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>Each table of 32 bytes of a vector: a uint32, its index, and a string of 16 bytes.</summary>
internal readonly struct SmallTables : IItemContents
{
    public int Fields => 2;

    public void Fill(TableBuilder item, int index)
    {
        item.SetUInt32((uint)index);
        item.SetString(TableShapes.SmallTableString);
    }

    public void Fill(TableBuilder.Item item, int index)
    {
        item.SetUInt32((uint)index);
        item.SetString(TableShapes.SmallTableString);
    }

    public bool Reads(TableReader item, int index) =>
        item.GetUInt32(item.FieldOffset(0, 0)) == (uint)index && item.GetString(item.FieldOffset(0, 1)) == TableShapes.SmallTableString;
}

/// <summary>
/// Each table of 512 bytes of a vector: a uint32, its index, and a float32 array of 124 elements,
/// each its index + 0.25.
/// </summary>
internal readonly struct LargeTables : IItemContents
{
    public int Fields => 2;

    public void Fill(TableBuilder item, int index)
    {
        item.SetUInt32((uint)index);
        item.SetFloat32Array(TableShapes.LargeTableElements);
    }

    public void Fill(TableBuilder.Item item, int index)
    {
        item.SetUInt32((uint)index);
        item.SetFloat32Array(TableShapes.LargeTableElements);
    }

    public bool Reads(TableReader item, int index) =>
        item.GetUInt32(item.FieldOffset(0, 0)) == (uint)index
        && Bits.Same(item.GetFloat32Array(item.FieldOffset(0, 1)), TableShapes.LargeTableElements);
}

/// <summary>A root of one field, the table of <paramref name="contents"/>, from a builder of its own.</summary>
internal readonly struct TableFromBuilder<TContents>(TContents contents) : INestedWrite
    where TContents : struct, ITableContents
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var table = new TableBuilder(contents.Fields);
        contents.Fill(table);

        var root = new TableBuilder(1);
        root.SetTable(table);

        return root.ToArray();
    }

    public bool Reads(byte[] bytes)
    {
        var reader = new TableReader(bytes);

        return contents.Reads(reader, reader.RootOffset(0));
    }
}

/// <summary>The root of <see cref="TableFromBuilder{TContents}"/>, its table recorded in place.</summary>
internal readonly struct TableInPlace<TContents>(TContents contents) : INestedWrite
    where TContents : struct, ITableContents
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var root = new TableBuilder(1);
        root.SetTable(contents.Fields, contents, static (table, contents) => contents.Fill(table));

        return root.ToArray();
    }

    public bool Reads(byte[] bytes)
    {
        var reader = new TableReader(bytes);

        return contents.Reads(reader, reader.RootOffset(0));
    }
}

/// <summary>A root of one field, a vector of <paramref name="count"/> tables of <paramref name="contents"/>, from a builder of each.</summary>
internal readonly struct VectorFromBuilders<TContents>(int count, TContents contents) : INestedWrite
    where TContents : struct, IItemContents
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var items = new NestedTable[count];
        for (var index = 0; index < items.Length; index++)
        {
            var item = new TableBuilder(contents.Fields);
            contents.Fill(item, index);
            items[index] = item;
        }

        var root = new TableBuilder(1);
        root.SetVector(items);

        return root.ToArray();
    }

    public bool Reads(byte[] bytes) => ReadsVector(bytes, count, contents);

    /// <summary>
    /// Whether <paramref name="bytes"/> hold a root of a vector of <paramref name="count"/> tables of
    /// <paramref name="contents"/>
    /// </summary>
    internal static bool ReadsVector(byte[] bytes, int count, TContents contents)
    {
        var reader = new TableReader(bytes);
        var vector = reader.GetVector(reader.RootOffset(0));
        if (vector.Count != count)
        {
            return false;
        }

        var index = 0;
        foreach (var item in vector.ItemsInPlace())
        {
            if (!contents.Reads(new TableReader(item), index++))
            {
                return false;
            }
        }

        return true;
    }
}

/// <summary>The root of <see cref="VectorFromBuilders{TContents}"/>, its items recorded in place.</summary>
internal readonly struct VectorInPlace<TContents>(int count, TContents contents) : INestedWrite
    where TContents : struct, IItemContents
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var root = new TableBuilder(1);
        root.SetVector(count, contents.Fields, contents, static (item, index, contents) => contents.Fill(item, index));

        return root.ToArray();
    }

    public bool Reads(byte[] bytes) => VectorFromBuilders<TContents>.ReadsVector(bytes, count, contents);
}

/// <summary>
/// A root of a uint8 array of one byte, 1, and a document from a builder of its own: a uint32, its
/// count of rows, an int32 column, each row's index, and a float64 column, each row's index + 0.5.
/// The float64 column makes the document need 8-byte alignment, which the array before it doesn't
/// leave, so it's padded.
/// </summary>
internal readonly struct PaddedDocumentFromBuilder : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var document = new TableBuilder(3);
        document.SetUInt32(TableShapes.DocumentRows);
        document.SetInt32Array(TableShapes.DocumentInts);
        document.SetFloat64Array(TableShapes.DocumentFloats);

        var root = new TableBuilder(2);
        root.SetUInt8Array(TableShapes.DocumentPrefix);
        root.SetTable(document);

        return root.ToArray();
    }

    public bool Reads(byte[] bytes) => TableShapes.ReadsPaddedDocument(bytes);
}

/// <summary>The root of <see cref="PaddedDocumentFromBuilder"/>, its document recorded in place.</summary>
internal readonly struct PaddedDocumentInPlace : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var root = new TableBuilder(2);
        root.SetUInt8Array(TableShapes.DocumentPrefix);
        root.SetTable(3, static document => SetDocument(document));

        return root.ToArray();
    }

    public bool Reads(byte[] bytes) => TableShapes.ReadsPaddedDocument(bytes);

    private static void SetDocument(TableBuilder.Item document)
    {
        document.SetUInt32(TableShapes.DocumentRows);
        document.SetInt32Array(TableShapes.DocumentInts);
        document.SetFloat64Array(TableShapes.DocumentFloats);
    }
}

/// <summary>
/// A root of uint16 offsets of a vector of 2,000 builders of uint16 offsets, each of a uint8 array of
/// 996 bytes of 9, which the builder rejects as too long. It writes no bytes, once it has checked that
/// the builder threw its error for that.
/// </summary>
internal readonly struct RejectedVectorFromBuilders : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var items = new NestedTable[TableShapes.RejectedItems];
        for (var index = 0; index < items.Length; index++)
        {
            var item = new TableBuilder(1, TableShapes.UInt16Layout);
            item.SetUInt8Array(TableShapes.RejectedBytes);
            items[index] = item;
        }

        var root = new TableBuilder(1, TableShapes.UInt16Layout);

        return TableShapes.Rejected((root, items), static state => state.root.SetVector(state.items));
    }

    public bool Reads(byte[] bytes) => bytes.Length == 0;
}

/// <summary>
/// The vector of <see cref="RejectedVectorFromBuilders"/>, its items recorded in place, each of which
/// the builder writes before it rejects the vector.
/// </summary>
internal readonly struct RejectedVectorInPlace : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var root = new TableBuilder(1, TableShapes.UInt16Layout);

        return TableShapes.Rejected(root, static root => SetVector(root));
    }

    public bool Reads(byte[] bytes) => bytes.Length == 0;

    private static void SetVector(TableBuilder root) =>
        root.SetVector(TableShapes.RejectedItems, 1, static (item, _) => item.SetUInt8Array(TableShapes.RejectedBytes));
}
