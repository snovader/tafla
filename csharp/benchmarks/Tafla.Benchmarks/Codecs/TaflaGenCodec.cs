using System;
using System.Buffers;
using System.Runtime.CompilerServices;
using Gen = global::Workloads;
using GenStrings = global::Strings;

namespace Tafla.Benchmarks.Codecs;

/// <summary>
/// tafla's tables, written and read by the code that tafla-gen generates from <c>workloads.tafla</c>, in
/// <c>Generated/TaflaGen/</c>. A message's <c>…Fields</c> writes it with <c>Serialize()</c>, which counts
/// its length and writes it into bytes of that length, laying out itself the tables whose sizes the
/// schema fixes: the record whole, and each of the vector's items. Its readers read each field with a
/// getter, columns as spans in place, and the vector and the array of structs through views, which read
/// each item when it's asked for. It takes the workloads' types, as the other codecs do, so it creates the
/// generated fields from them in each call, the vector's items and the structs as arrays, as the protobuf
/// codec builds its messages, and creates the workloads' types from the readers. The bytes are those that
/// <see cref="TaflaCodec"/>'s builders write. The strings suite's table is <c>strings.tafla</c>'s, in
/// <c>Generated/Strings/</c>, of 16 string fields, which it counts with a <see cref="TableSizer"/> and
/// encodes straight into the table with a <see cref="TableWriter"/>, and reads with their getters.
/// The borrowed writes are a message's <c>SerializeBorrowed()</c>, which writes it into the thread's
/// <see cref="TableScratch"/> and lends those bytes, and the writes into a buffer writer its
/// <c>SerializeTo()</c>, which writes it into the buffer writer's memory with a <see cref="BufferWriterTable"/>.
/// </summary>
internal readonly struct TaflaGenCodec
    : IRecordCodec,
        IDocumentCodec,
        IDocumentIntoCodec,
        IBorrowedCodec,
        IBufferWriterCodec,
        IListCodec,
        IStructsCodec,
        ISampleCodec,
        IStringsCodec
{
    public string Name => "tafla-gen";

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeRecord(Record record) => RecordFields(record).Serialize();

    /// <summary>Writes the record into the thread's scratch, and lends its bytes.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public ReadOnlySpan<byte> SerializeRecordBorrowed(Record record) => RecordFields(record).SerializeBorrowed();

    /// <summary>Writes the record into the buffer writer's memory, and advances it past the record.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public int SerializeRecordTo(Record record, IBufferWriter<byte> bufferWriter) => RecordFields(record).SerializeTo(bufferWriter);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public Record DeserializeRecord(byte[] bytes)
    {
        var record = new Gen.Record(bytes);

        return new Record(record.X, record.Y, record.Id, record.Name);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeDocument(Document document) => DocumentFields(document).Serialize();

    /// <summary>Writes the document into the thread's scratch, and lends its bytes, or into new bytes when it's longer than a scratch's room.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public ReadOnlySpan<byte> SerializeDocumentBorrowed(Document document) => DocumentFields(document).SerializeBorrowed();

    /// <summary>Writes the document into the buffer writer's memory, however long it is, and advances it past the document.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public int SerializeDocumentTo(Document document, IBufferWriter<byte> bufferWriter) =>
        DocumentFields(document).SerializeTo(bufferWriter);

    /// <summary>Writes the document into the start of <paramref name="bytes"/>, and returns its length.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public int SerializeDocumentInto(Document document, byte[] bytes) =>
        DocumentFields(document).SerializeInto(bytes);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public Document DeserializeDocument(byte[] bytes)
    {
        var document = new Gen.Document(bytes);
        var columns = document.Columns;

        return new Document(
            document.X,
            document.Y,
            document.Name,
            columns.Base,
            columns.Keys.ToArray(),
            columns.A.ToArray(),
            columns.B.ToArray()
        );
    }

    /// <summary>Sums column a from its span, in place.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public double SumA(byte[] bytes) => Workloads.SumColumn(new Gen.Document(bytes).Columns.A);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeList(ItemList list)
    {
        var items = new Gen.ItemFields[list.Items.Length];
        for (var index = 0; index < items.Length; index++)
        {
            var item = list.Items[index];
            items[index] = new Gen.ItemFields
            {
                Value = item.Value,
                Pair = new Gen.PairFields { First = item.First, Second = item.Second },
            };
        }

        return new Gen.ItemListFields { Items = items }.Serialize();
    }

    /// <summary>Reads every item through the vector's view, each in place.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public ItemList DeserializeList(byte[] bytes)
    {
        var view = new Gen.ItemList(bytes).Items;

        var items = new Item[view.Count];
        var index = 0;
        foreach (var item in view)
        {
            var pair = item.Pair;
            items[index++] = new Item(item.Value, pair.First, pair.Second);
        }

        return new ItemList(items);
    }

    /// <summary>Writes the structs straight into the table, from an array of the generated struct.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeStructs(ItemList list)
    {
        var triples = new Gen.Triple[list.Items.Length];
        for (var index = 0; index < triples.Length; index++)
        {
            var item = list.Items[index];
            triples[index] = new Gen.Triple
            {
                Value = item.Value,
                First = item.First,
                Second = item.Second,
            };
        }

        return new Gen.TriplesFields { Items = triples }.Serialize();
    }

    /// <summary>Reads every struct through the array's view, from the bytes in place.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public ItemList DeserializeStructs(byte[] bytes)
    {
        var view = new Gen.Triples(bytes).Items;

        var items = new Item[view.Count];
        var index = 0;
        foreach (var triple in view)
        {
            items[index++] = new Item(triple.Value, triple.First, triple.Second);
        }

        return new ItemList(items);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeSample(Sample sample) =>
        new Gen.Sample
        {
            Key = sample.Key,
            A = sample.A,
            B = sample.B,
        }.Serialize();

    [MethodImpl(MethodImplOptions.NoInlining)]
    public Sample DeserializeSample(byte[] bytes)
    {
        var sample = new Gen.Sample(bytes);

        return new Sample(sample.Key, sample.A, sample.B);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] SerializeStrings(string[] strings) => StringsFields(strings).Serialize();

    /// <summary>Writes the strings into the thread's scratch, and lends its bytes, or into new bytes when they may take more than a scratch's room.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public ReadOnlySpan<byte> SerializeStringsBorrowed(string[] strings) => StringsFields(strings).SerializeBorrowed();

    /// <summary>Writes the strings into the buffer writer's memory, and advances it past them.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    public int SerializeStringsTo(string[] strings, IBufferWriter<byte> bufferWriter) => StringsFields(strings).SerializeTo(bufferWriter);

    [MethodImpl(MethodImplOptions.NoInlining)]
    public string[] DeserializeStrings(byte[] bytes)
    {
        var table = new GenStrings.Strings(bytes);

        return
        [
            table.S0,
            table.S1,
            table.S2,
            table.S3,
            table.S4,
            table.S5,
            table.S6,
            table.S7,
            table.S8,
            table.S9,
            table.S10,
            table.S11,
            table.S12,
            table.S13,
            table.S14,
            table.S15,
        ];
    }

    /// <summary>The record's generated fields.</summary>
    private static Gen.RecordFields RecordFields(Record record) =>
        new()
        {
            X = record.X,
            Y = record.Y,
            Id = record.Id,
            Name = record.Name,
        };

    /// <summary>The generated fields of the 16 strings.</summary>
    private static GenStrings.StringsFields StringsFields(string[] strings) =>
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

    /// <summary>The document's generated fields, which share its columns.</summary>
    private static Gen.DocumentFields DocumentFields(Document document) =>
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
