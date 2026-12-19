using System;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;

namespace Tafla.Benchmarks.Codecs;

/// <summary>
/// tafla's tables, written with <see cref="TableBuilder"/>s and read with <see cref="TableReader"/>'s
/// getters, as the runtime's README shows. Nested tables and vector items are recorded in place among
/// their parent's fields, with <see cref="TableBuilder.SetTable(int, System.Action{TableBuilder.Item})"/>
/// and <see cref="TableBuilder.SetVector(int, int, System.Action{TableBuilder.Item, int})"/>, whose
/// lambdas capture what they set, as Go's and Java's codecs record them. The comparison's nested
/// writes compare these writers of the document and the vector with ones that nest a builder of each
/// table, and the vector's with one that passes the lambdas their state. Columns are read in place and
/// copied into the document's arrays, and vector items are read in place, each with a reader of its
/// bytes. The structs and the fixed-size
/// record are written with <see cref="BinaryPrimitives"/>, and read from
/// <see cref="TableReader.GetStructArray"/>'s bytes and with the getters. The strings suite's
/// strings are a table of string fields, set with <see cref="TableBuilder.SetString"/> and read with
/// <see cref="TableReader.GetString"/>.
/// </summary>
internal readonly struct TaflaCodec
    : IRecordCodec,
        IDocumentCodec,
        IListCodec,
        IStructsCodec,
        ISampleCodec,
        IStringsCodec
{
    /// <summary>The document's header: its length and version</summary>
    public const uint DocumentVersion = 1;

    /// <summary>The document's header: its length and version</summary>
    public static readonly TableLayout DocumentLayout = new() { Sized = true, Version = DocumentVersion };

    /// <summary>An item as a struct: its three float32s, aligned to 4 in an array</summary>
    public const int TripleSize = 3 * sizeof(float);

    public const int TripleAlignment = sizeof(float);

    /// <summary>The fixed-size record: a uint32 and two float32s</summary>
    public const int SampleSize = sizeof(uint) + 2 * sizeof(float);

    public string Name => "tafla";

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeRecord(Record record)
    {
        var builder = new TableBuilder(4);
        builder.SetFloat64(record.X);
        builder.SetFloat64(record.Y);
        builder.SetInt64(record.Id);
        builder.SetString(record.Name);

        return builder.ToArray();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public Record DeserializeRecord(byte[] bytes)
    {
        var reader = new TableReader(bytes);

        return new Record(
            reader.GetFloat64(reader.RootOffset(0)),
            reader.GetFloat64(reader.RootOffset(1)),
            reader.GetInt64(reader.RootOffset(2)),
            reader.GetString(reader.RootOffset(3))
        );
    }

    // The base and three counts take 20 bytes, then four bytes per element.
    private static int ColumnsCapacity(Document document) =>
        (int)Math.Min(20 + 4 * (document.Keys.LongLength + document.A.Length + document.B.Length), Array.MaxLength);

    // Allow 40 bytes for the coordinates, string count, padding and columns' offsets,
    // and up to three bytes per UTF-16 code unit without scanning the name.
    private static int DocumentCapacity(Document document) =>
        (int)Math.Min(40 + 3L * document.Name.Length + ColumnsCapacity(document), Array.MaxLength);

    // One count, then an end and a 28-byte table with its nested pair for each item.
    private static int ListCapacity(int count) => (int)Math.Min(4 + 32L * count, Array.MaxLength);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeDocument(Document document)
    {
        var builder = new TableBuilder(4, DocumentLayout, payloadCapacity: DocumentCapacity(document));
        builder.SetFloat64(document.X);
        builder.SetFloat64(document.Y);
        builder.SetString(document.Name);
        builder.SetTable(
            4,
            columns =>
            {
                columns.SetInt64(document.Base);
                columns.SetUInt32Array(document.Keys);
                columns.SetFloat32Array(document.A);
                columns.SetFloat32Array(document.B);
            }
        );

        return builder.ToArray();
    }

    /// <summary>
    /// Writes the bytes of <see cref="SerializeDocument"/> with a builder of the columns' own, which
    /// <see cref="TableBuilder.SetTable(TableBuilder)"/> copies into the document's.
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static byte[] SerializeDocumentFromBuilders(Document document)
    {
        var builder = new TableBuilder(4, DocumentLayout, payloadCapacity: DocumentCapacity(document));
        builder.SetFloat64(document.X);
        builder.SetFloat64(document.Y);
        builder.SetString(document.Name);

        var columns = new TableBuilder(4, payloadCapacity: ColumnsCapacity(document));
        columns.SetInt64(document.Base);
        columns.SetUInt32Array(document.Keys);
        columns.SetFloat32Array(document.A);
        columns.SetFloat32Array(document.B);
        builder.SetTable(columns);

        return builder.ToArray();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public Document DeserializeDocument(byte[] bytes)
    {
        var reader = OpenDocument(bytes);
        var columns = reader.RootOffset(3);

        return new Document(
            reader.GetFloat64(reader.RootOffset(0)),
            reader.GetFloat64(reader.RootOffset(1)),
            reader.GetString(reader.RootOffset(2)),
            reader.GetInt64(reader.FieldOffset(columns, 0)),
            reader.GetUInt32Array(reader.FieldOffset(columns, 1)).ToArray(),
            reader.GetFloat32Array(reader.FieldOffset(columns, 2)).ToArray(),
            reader.GetFloat32Array(reader.FieldOffset(columns, 3)).ToArray()
        );
    }

    /// <summary>Sums column a from its span, in place.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public double SumA(byte[] bytes)
    {
        var reader = OpenDocument(bytes);
        var a = reader.GetFloat32Array(reader.FieldOffset(reader.RootOffset(3), 2));

        return Workloads.SumColumn(a);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeList(ItemList list)
    {
        var items = list.Items;

        var builder = new TableBuilder(1, payloadCapacity: ListCapacity(items.Length));
        builder.SetVector(items.Length, 2, (item, index) => SetItem(item, items[index]));

        return builder.ToArray();
    }

    /// <summary>
    /// Writes the bytes of <see cref="SerializeList"/> with a builder of each item's own, and of its
    /// pair's, which <see cref="TableBuilder.SetVector(ReadOnlySpan{NestedTable})"/> and
    /// <see cref="TableBuilder.SetTable(TableBuilder)"/> copy into their parents.
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static byte[] SerializeListFromBuilders(ItemList list)
    {
        var items = list.Items;

        var tables = new NestedTable[items.Length];
        for (var index = 0; index < items.Length; index++)
        {
            var input = items[index];

            var pair = new TableBuilder(2);
            pair.SetFloat32(input.First);
            pair.SetFloat32(input.Second);

            var item = new TableBuilder(2);
            item.SetFloat32(input.Value);
            item.SetTable(pair);
            tables[index] = NestedTable.FromBuilder(item);
        }

        var builder = new TableBuilder(1, payloadCapacity: ListCapacity(items.Length));
        builder.SetVector(tables);

        return builder.ToArray();
    }

    /// <summary>
    /// Records the items and their pairs in place, as <see cref="SerializeList"/> does, with the
    /// overloads that pass their state to <see langword="static"/> lambdas, which allocate no closures.
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static byte[] SerializeListWithState(ItemList list)
    {
        var items = list.Items;

        var builder = new TableBuilder(1, payloadCapacity: ListCapacity(items.Length));
        builder.SetVector(items.Length, 2, items, static (item, index, inputs) => SetItemWithState(item, inputs[index]));

        return builder.ToArray();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public ItemList DeserializeList(byte[] bytes)
    {
        var reader = new TableReader(bytes);
        var vector = reader.GetVector(reader.RootOffset(0));

        var items = new Item[vector.Count];
        var index = 0;
        foreach (var inPlace in vector.ItemsInPlace())
        {
            items[index++] = ReadItem(inPlace);
        }

        return new ItemList(items);
    }

    /// <summary>Records an item of the vector, and its pair, in place.</summary>
    private static void SetItem(TableBuilder.Item item, Item input)
    {
        item.SetFloat32(input.Value);
        item.SetTable(
            2,
            pair =>
            {
                pair.SetFloat32(input.First);
                pair.SetFloat32(input.Second);
            }
        );
    }

    /// <summary>Records an item of the vector, and its pair, in place, from the pair's state.</summary>
    private static void SetItemWithState(TableBuilder.Item item, Item input)
    {
        item.SetFloat32(input.Value);
        item.SetTable(
            2,
            input,
            static (pair, values) =>
            {
                pair.SetFloat32(values.First);
                pair.SetFloat32(values.Second);
            }
        );
    }

    /// <summary>Writes the items' structs with <see cref="BinaryPrimitives"/>, into bytes that the builder copies.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeStructs(ItemList list)
    {
        var structs = new byte[list.Items.Length * TripleSize];
        for (var index = 0; index < list.Items.Length; index++)
        {
            WriteTriple(structs.AsSpan(index * TripleSize, TripleSize), list.Items[index]);
        }

        var builder = new TableBuilder(1);
        builder.SetStructArray(structs, TripleSize, TripleAlignment);

        return builder.ToArray();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public ItemList DeserializeStructs(byte[] bytes)
    {
        var structs = GetStructs(bytes);

        var items = new Item[structs.Length / TripleSize];
        for (var index = 0; index < items.Length; index++)
        {
            items[index] = ReadTriple(structs.Slice(index * TripleSize, TripleSize));
        }

        return new ItemList(items);
    }

    /// <summary>
    /// Writes the fixed-size record with <see cref="BinaryPrimitives"/>, since it has no header or
    /// offsets, as Go's README recommends for such records.
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeSample(Sample sample) => BinaryPrimitivesCodec.Write(sample);

    /// <summary>Reads the fixed-size record with the getters, which check each read's range.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public Sample DeserializeSample(byte[] bytes)
    {
        var reader = new TableReader(bytes);

        return new Sample(reader.GetUInt32(0), reader.GetFloat32(4), reader.GetFloat32(8));
    }

    /// <summary>Reads a document's reader, after checking its version.</summary>
    public static TableReader OpenDocument(byte[] bytes)
    {
        var reader = new TableReader(bytes, DocumentLayout);
        var version = reader.GetVersion();
        if (version != DocumentVersion)
        {
            throw DecodeException.UnsupportedVersion(version, DocumentVersion);
        }

        return reader;
    }

    /// <summary>
    /// Reads an item of the vector, in place: its table starts at 0, and its reader has its parent's
    /// offset type.
    /// </summary>
    public static Item ReadItem(ReadOnlySpan<byte> inPlace)
    {
        var reader = new TableReader(inPlace);
        var pair = reader.FieldOffset(0, 1);

        return new Item(
            reader.GetFloat32(reader.FieldOffset(0, 0)),
            reader.GetFloat32(reader.FieldOffset(pair, 0)),
            reader.GetFloat32(reader.FieldOffset(pair, 1))
        );
    }

    /// <summary>A table of the strings, each a string field, rather than a vector of strings.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeStrings(string[] strings)
    {
        var builder = new TableBuilder(strings.Length);
        foreach (var value in strings)
        {
            builder.SetString(value);
        }

        return builder.ToArray();
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public string[] DeserializeStrings(byte[] bytes)
    {
        var reader = new TableReader(bytes);

        var strings = new string[StringShapes.Count];
        for (var index = 0; index < strings.Length; index++)
        {
            strings[index] = reader.GetString(reader.RootOffset(index));
        }

        return strings;
    }

    /// <summary>Returns the bytes of the structs, in place.</summary>
    public static ReadOnlySpan<byte> GetStructs(byte[] bytes)
    {
        var reader = new TableReader(bytes);

        return reader.GetStructArray(reader.RootOffset(0), TripleSize);
    }

    /// <summary>Writes an item's three float32s into a struct's bytes, little-endian.</summary>
    public static void WriteTriple(Span<byte> triple, Item item)
    {
        BinaryPrimitives.WriteSingleLittleEndian(triple, item.Value);
        BinaryPrimitives.WriteSingleLittleEndian(triple[4..], item.First);
        BinaryPrimitives.WriteSingleLittleEndian(triple[8..], item.Second);
    }

    /// <summary>Reads an item from a struct's bytes.</summary>
    public static Item ReadTriple(ReadOnlySpan<byte> triple) =>
        new(
            BinaryPrimitives.ReadSingleLittleEndian(triple),
            BinaryPrimitives.ReadSingleLittleEndian(triple[4..]),
            BinaryPrimitives.ReadSingleLittleEndian(triple[8..])
        );
}
