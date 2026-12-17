using System;
using System.Buffers;
using System.Runtime.CompilerServices;
using Gen = global::Workloads;
using GenStrings = global::Strings;

namespace Tafla.Benchmarks.Codecs;

/// <summary>
/// The writes of one workload's message by tafla-gen's code, into new bytes with <c>Serialize()</c>,
/// into the start of bytes that the caller keeps with <c>SerializeInto()</c>, and into a buffer
/// writer's memory with <c>SerializeTo()</c>, which asks for the most bytes that the message can take,
/// 3 for each UTF-16 code unit of a string. <see cref="SerializeToExact"/> is the alternative that
/// counts each string's UTF-8 first and asks for the message's exact length, written by hand with the
/// runtime's API as <c>SerializeTo()</c> would write it.
/// </summary>
/// <typeparam name="TValue">The workload's value</typeparam>
internal interface IMessageWrites<in TValue>
{
    static abstract byte[] Serialize(TValue value);

    static abstract int SerializeInto(TValue value, byte[] bytes);

    static abstract int SerializeTo(TValue value, IBufferWriter<byte> bufferWriter);

    static abstract int SerializeToExact(TValue value, IBufferWriter<byte> bufferWriter);
}

/// <summary>The record's writes, a message written whole, its string after its fixed fields.</summary>
internal readonly struct RecordWrites : IMessageWrites<Record>
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static byte[] Serialize(Record value) => Fields(value).Serialize();

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeInto(Record value, byte[] bytes) => Fields(value).SerializeInto(bytes);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeTo(Record value, IBufferWriter<byte> bufferWriter) => Fields(value).SerializeTo(bufferWriter);

    /// <summary>The record's string counted, and the record written whole into memory of its length</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeToExact(Record value, IBufferWriter<byte> bufferWriter)
    {
        var name = value.Name;
        var length = TableSizer.Utf8Length(name);
        var table = BufferWriterTable.Get(bufferWriter, 44 + length);
        Span<byte> bytes = table.Bytes;

        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(bytes, 16);
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(bytes[4..], 24);
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(bytes[8..], 32);
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(bytes[12..], 40);
        System.Buffers.Binary.BinaryPrimitives.WriteDoubleLittleEndian(bytes[16..], value.X);
        System.Buffers.Binary.BinaryPrimitives.WriteDoubleLittleEndian(bytes[24..], value.Y);
        System.Buffers.Binary.BinaryPrimitives.WriteInt64LittleEndian(bytes[32..], value.Id);
        var end = table.Encode(40, name, OffsetType.UInt32);

        return table.Finish(4, Gen.Record.TableLayout, end);
    }

    private static Gen.RecordFields Fields(Record record) =>
        new()
        {
            X = record.X,
            Y = record.Y,
            Id = record.Id,
            Name = record.Name,
        };
}

/// <summary>The document's writes, a string and a nested table of columns.</summary>
internal readonly struct DocumentWrites : IMessageWrites<Document>
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static byte[] Serialize(Document value) => Fields(value).Serialize();

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeInto(Document value, byte[] bytes) => Fields(value).SerializeInto(bytes);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeTo(Document value, IBufferWriter<byte> bufferWriter) => Fields(value).SerializeTo(bufferWriter);

    /// <summary>The document's string counted by a sizer, and the document written forward into memory of its length</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeToExact(Document value, IBufferWriter<byte> bufferWriter)
    {
        var fields = Fields(value);
        var sizer = new TableSizer(4, Gen.Document.TableLayout);
        sizer.AddFloat64();
        sizer.AddFloat64();
        sizer.AddString(fields.Name);
        sizer.AddTable(alignment: 4);
        fields.Columns.AddTo(ref sizer);

        var table = BufferWriterTable.Get(bufferWriter, sizer.GetByteLength());
        var writer = table.CreateWriter(4, Gen.Document.TableLayout);
        writer.SetFloat64(0, fields.X);
        writer.SetFloat64(1, fields.Y);
        writer.SetString(2, fields.Name);
        writer.SetTable(3, alignment: 4);
        fields.Columns.WriteTo(ref writer);

        return table.Finish(in writer, 4, Gen.Document.TableLayout);
    }

    private static Gen.DocumentFields Fields(Document document) =>
        new()
        {
            X = document.X,
            Y = document.Y,
            Name = document.Name,
            Columns = new Gen.ColumnsFields
            {
                Base = document.Base,
                Keys = document.Keys,
                A = document.A,
                B = document.B,
            },
        };
}

/// <summary>The writes of the strings suite's table of 16 strings.</summary>
internal readonly struct StringsWrites : IMessageWrites<string[]>
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static byte[] Serialize(string[] value) => Fields(value).Serialize();

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeInto(string[] value, byte[] bytes) => Fields(value).SerializeInto(bytes);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeTo(string[] value, IBufferWriter<byte> bufferWriter) => Fields(value).SerializeTo(bufferWriter);

    /// <summary>The 16 strings counted by a sizer, and written forward into memory of the table's length</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static int SerializeToExact(string[] value, IBufferWriter<byte> bufferWriter)
    {
        var layout = GenStrings.Strings.TableLayout;
        var sizer = new TableSizer(value.Length, layout);
        foreach (var text in value)
        {
            sizer.AddString(text);
        }

        var table = BufferWriterTable.Get(bufferWriter, sizer.GetByteLength());
        var writer = table.CreateWriter(value.Length, layout);
        for (var index = 0; index < value.Length; index++)
        {
            writer.SetString(index, value[index]);
        }

        return table.Finish(in writer, value.Length, layout);
    }

    private static GenStrings.StringsFields Fields(string[] strings) =>
        new()
        {
            S0 = strings[0],
            S1 = strings[1],
            S2 = strings[2],
            S3 = strings[3],
            S4 = strings[4],
            S5 = strings[5],
            S6 = strings[6],
            S7 = strings[7],
            S8 = strings[8],
            S9 = strings[9],
            S10 = strings[10],
            S11 = strings[11],
            S12 = strings[12],
            S13 = strings[13],
            S14 = strings[14],
            S15 = strings[15],
        };
}
