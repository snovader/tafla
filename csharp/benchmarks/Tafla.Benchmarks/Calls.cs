using System;
using System.Buffers;
using Tafla.Benchmarks.Codecs;

namespace Tafla.Benchmarks;

/// <summary>
/// A benchmark's call: one codec's operation on one workload, which stores its result in
/// <see cref="Sink"/>, so that the JIT can't leave the work out. Calls are structs, generic over their
/// codec's struct, so that <see cref="Loops"/> runs each in a loop compiled for it alone.
/// </summary>
internal interface ICall
{
    /// <summary>The variant's name in the report: its codec's.</summary>
    string Name { get; }

    /// <summary>Does the operation once, and stores its result in <see cref="Sink"/>.</summary>
    void Call();

    /// <summary>
    /// Whether the result that <see cref="Call"/> stored is right: a value with the workload's every
    /// field, by their bits, or bytes from which the codec reads it back.
    /// </summary>
    bool Check();
}

/// <summary>
/// A call that writes into memory that it keeps between calls, as a caller that writes many messages
/// keeps a buffer writer: <see cref="Loops"/> has the harness <see cref="Prepare"/> it before each of its
/// samples, outside the time, so that a sample doesn't time the memory's growth, and
/// <see cref="Release"/> it after, so that the memory isn't on the heap while other variants are timed.
/// </summary>
internal interface IKeepsMemory
{
    /// <summary>Grows the memory to what a call takes, as a call does</summary>
    void Prepare();

    /// <summary>Lets the memory go</summary>
    void Release();
}

/// <summary>
/// Which copy of a call a loop runs: <see cref="Original"/>, or <see cref="Again"/>, its A/A copy, a
/// type of its own, so that its loop is compiled and profiled apart from the original's. Both loops
/// call the same compiled codec method, so the pair shows the harness's noise, but not the variance
/// of compiling the code a second time.
/// </summary>
internal interface ICopy
{
    static abstract string Suffix { get; }
}

internal readonly struct Original : ICopy
{
    public static string Suffix => "";
}

internal readonly struct Again : ICopy
{
    public static string Suffix => " A/A";
}

/// <summary>
/// Makes each call a variant whose loop is a generic method instantiated with the call's struct and
/// its copy's, so that the JIT compiles a loop of its own for every variant, as it does for every
/// instantiation over structs, with the codec's methods called directly, and dynamic PGO profiles
/// each loop apart from the others'.
/// </summary>
internal static class Loops
{
    public static Variant Of<TCall, TCopy>(TCall call)
        where TCall : struct, ICall
        where TCopy : struct, ICopy
    {
        var kept = call as IKeepsMemory;
        return new(call.Name + TCopy.Suffix, n => Run<TCall, TCopy>(call, n), call.Check, kept == null ? null : new(kept.Prepare, kept.Release));
    }

    /// <summary>A variant of the call and its A/A copy, in that order.</summary>
    public static Variant[] WithCopy<TCall>(TCall call)
        where TCall : struct, ICall => [Of<TCall, Original>(call), Of<TCall, Again>(call)];

    private static void Run<TCall, TCopy>(TCall call, long n)
        where TCall : struct, ICall
        where TCopy : struct, ICopy
    {
        for (long index = 0; index < n; index++)
        {
            call.Call();
        }
    }
}

/// <summary>The results of the timed calls, which the loops store so that the JIT can't leave the calls out.</summary>
internal static class Sink
{
    public static byte[]? Bytes;
    public static int Length;
    public static Record? Record;
    public static Document? Document;
    public static ItemList? List;
    public static Sample Sample;
    public static double Number;
    public static string[]? Strings;
    public static string? Text;

    /// <summary>Forgets every result, so that a check sees only what the next call stores.</summary>
    public static void Clear()
    {
        Bytes = null;
        Length = -1;
        Record = null;
        Document = null;
        List = null;
        Sample = default;
        Number = double.NaN;
        Strings = null;
        Text = null;
    }

    /// <summary>Keeps the last results alive to the end of the run.</summary>
    public static void KeepAlive()
    {
        GC.KeepAlive(Bytes);
        GC.KeepAlive(Length);
        GC.KeepAlive(Record);
        GC.KeepAlive(Document);
        GC.KeepAlive(List);
        GC.KeepAlive(Sample);
        GC.KeepAlive(Number);
        GC.KeepAlive(Strings);
        GC.KeepAlive(Text);
    }
}

internal readonly struct SerializeRecord<TCodec>(Record record) : ICall
    where TCodec : struct, IRecordCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Bytes = default(TCodec).SerializeRecord(record);

    public bool Check() => Sink.Bytes is { } bytes && default(TCodec).DeserializeRecord(bytes).Same(record);
}

internal readonly struct DeserializeRecord<TCodec>(byte[] bytes, Record record) : ICall
    where TCodec : struct, IRecordCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Record = default(TCodec).DeserializeRecord(bytes);

    public bool Check() => Sink.Record?.Same(record) == true;
}

internal readonly struct SerializeDocument<TCodec>(Document document) : ICall
    where TCodec : struct, IDocumentCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Bytes = default(TCodec).SerializeDocument(document);

    public bool Check() => Sink.Bytes is { } bytes && default(TCodec).DeserializeDocument(bytes).Same(document);
}

/// <summary>
/// Writes the document into the start of bytes that the call keeps, which start as <c>0xff</c>, so
/// that its check sees every byte that it writes: the bytes that it writes into new ones.
/// </summary>
internal readonly struct SerializeDocumentInto<TCodec>(Document document, byte[] reused, byte[] expected) : ICall
    where TCodec : struct, IDocumentIntoCodec
{
    public string Name => default(TCodec).Name;

    public void Call()
    {
        Sink.Length = default(TCodec).SerializeDocumentInto(document, reused);
        Sink.Bytes = reused;
    }

    public bool Check() =>
        Sink.Bytes == reused && Sink.Length == expected.Length && reused.AsSpan(0, Sink.Length).SequenceEqual(expected);
}

/// <summary>
/// Writes the record into bytes that the thread keeps, which must be <paramref name="expected"/>, those
/// of the codec's write into new bytes. The call keeps their length, since the thread keeps the bytes.
/// </summary>
internal readonly struct SerializeRecordBorrowed<TCodec>(Record record, byte[] expected) : ICall
    where TCodec : struct, IBorrowedCodec
{
    public string Name => default(TCodec).Name + " borrowed";

    public void Call() => Sink.Length = default(TCodec).SerializeRecordBorrowed(record).Length;

    public bool Check() => default(TCodec).SerializeRecordBorrowed(record).SequenceEqual(expected);
}

/// <summary>Writes the document into bytes that the thread keeps, as <see cref="SerializeRecordBorrowed{TCodec}"/> writes the record.</summary>
internal readonly struct SerializeDocumentBorrowed<TCodec>(Document document, byte[] expected) : ICall
    where TCodec : struct, IBorrowedCodec
{
    public string Name => default(TCodec).Name + " borrowed";

    public void Call() => Sink.Length = default(TCodec).SerializeDocumentBorrowed(document).Length;

    public bool Check() => default(TCodec).SerializeDocumentBorrowed(document).SequenceEqual(expected);
}

/// <summary>Writes the 16 strings into bytes that the thread keeps, as <see cref="SerializeRecordBorrowed{TCodec}"/> writes the record.</summary>
internal readonly struct SerializeStringsBorrowed<TCodec>(string[] strings, byte[] expected) : ICall
    where TCodec : struct, IBorrowedCodec
{
    public string Name => default(TCodec).Name + " borrowed";

    public void Call() => Sink.Length = default(TCodec).SerializeStringsBorrowed(strings).Length;

    public bool Check() => default(TCodec).SerializeStringsBorrowed(strings).SequenceEqual(expected);
}

/// <summary>
/// The buffer writer that a call writes into, which it resets before each write, so that each writes
/// over the last. The call is an <see cref="IKeepsMemory"/>: the harness grows the buffer writer before
/// each of the call's samples, and lets it go after, so that the memory that it grows to, more than a
/// megabyte for the document of 100,000 rows, isn't on the large object heap while other variants, or
/// other benchmarks, are timed.
/// </summary>
internal sealed class KeptBufferWriter
{
    private ArrayBufferWriter<byte>? _bufferWriter;

    /// <summary>Returns the buffer writer, reset, or a new one after <see cref="Release"/></summary>
    public ArrayBufferWriter<byte> Reset()
    {
        var bufferWriter = _bufferWriter ??= new ArrayBufferWriter<byte>();
        bufferWriter.ResetWrittenCount();

        return bufferWriter;
    }

    /// <summary>Whether the buffer writer holds <paramref name="expected"/>, which the last call wrote</summary>
    public bool Holds(byte[] expected) => _bufferWriter != null && _bufferWriter.WrittenSpan.SequenceEqual(expected);

    /// <summary>Lets the buffer writer go</summary>
    public void Release() => _bufferWriter = null;
}

/// <summary>
/// Writes the record into the memory of a buffer writer that the call keeps, as a caller that writes
/// many records keeps one. Its bytes must be <paramref name="expected"/>, those of the codec's write into
/// new bytes.
/// </summary>
internal readonly struct SerializeRecordTo<TCodec>(Record record, KeptBufferWriter bufferWriter, byte[] expected) : ICall, IKeepsMemory
    where TCodec : struct, IBufferWriterCodec
{
    public string Name => default(TCodec).Name + " buffer writer";

    public void Call()
    {
        Sink.Length = default(TCodec).SerializeRecordTo(record, bufferWriter.Reset());
    }

    public bool Check() => bufferWriter.Holds(expected);

    public void Prepare() => Call();

    public void Release() => bufferWriter.Release();
}

/// <summary>Writes the document into the memory of a buffer writer, as <see cref="SerializeRecordTo{TCodec}"/> writes the record.</summary>
internal readonly struct SerializeDocumentTo<TCodec>(Document document, KeptBufferWriter bufferWriter, byte[] expected) : ICall, IKeepsMemory
    where TCodec : struct, IBufferWriterCodec
{
    public string Name => default(TCodec).Name + " buffer writer";

    public void Call()
    {
        Sink.Length = default(TCodec).SerializeDocumentTo(document, bufferWriter.Reset());
    }

    public bool Check() => bufferWriter.Holds(expected);

    public void Prepare() => Call();

    public void Release() => bufferWriter.Release();
}

/// <summary>Writes the 16 strings into the memory of a buffer writer, as <see cref="SerializeRecordTo{TCodec}"/> writes the record.</summary>
internal readonly struct SerializeStringsTo<TCodec>(string[] strings, KeptBufferWriter bufferWriter, byte[] expected) : ICall, IKeepsMemory
    where TCodec : struct, IBufferWriterCodec
{
    public string Name => default(TCodec).Name + " buffer writer";

    public void Call()
    {
        Sink.Length = default(TCodec).SerializeStringsTo(strings, bufferWriter.Reset());
    }

    public bool Check() => bufferWriter.Holds(expected);

    public void Prepare() => Call();

    public void Release() => bufferWriter.Release();
}

internal readonly struct DeserializeDocument<TCodec>(byte[] bytes, Document document) : ICall
    where TCodec : struct, IDocumentCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Document = default(TCodec).DeserializeDocument(bytes);

    public bool Check() => Sink.Document?.Same(document) == true;
}

internal readonly struct SumA<TCodec>(byte[] bytes, double sum) : ICall
    where TCodec : struct, IDocumentCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Number = default(TCodec).SumA(bytes);

    public bool Check() => Bits.Same(Sink.Number, sum);
}

internal readonly struct SerializeList<TCodec>(ItemList list) : ICall
    where TCodec : struct, IListCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Bytes = default(TCodec).SerializeList(list);

    public bool Check() => Sink.Bytes is { } bytes && default(TCodec).DeserializeList(bytes).Same(list);
}

internal readonly struct DeserializeList<TCodec>(byte[] bytes, ItemList list) : ICall
    where TCodec : struct, IListCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.List = default(TCodec).DeserializeList(bytes);

    public bool Check() => Sink.List?.Same(list) == true;
}

internal readonly struct SerializeStructs<TCodec>(ItemList list) : ICall
    where TCodec : struct, IStructsCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Bytes = default(TCodec).SerializeStructs(list);

    public bool Check() => Sink.Bytes is { } bytes && default(TCodec).DeserializeStructs(bytes).Same(list);
}

internal readonly struct DeserializeStructs<TCodec>(byte[] bytes, ItemList list) : ICall
    where TCodec : struct, IStructsCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.List = default(TCodec).DeserializeStructs(bytes);

    public bool Check() => Sink.List?.Same(list) == true;
}

internal readonly struct SerializeSample<TCodec>(Sample sample) : ICall
    where TCodec : struct, ISampleCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Bytes = default(TCodec).SerializeSample(sample);

    public bool Check() => Sink.Bytes is { } bytes && default(TCodec).DeserializeSample(bytes).Same(sample);
}

internal readonly struct DeserializeSample<TCodec>(byte[] bytes, Sample sample) : ICall
    where TCodec : struct, ISampleCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Sample = default(TCodec).DeserializeSample(bytes);

    public bool Check() => Sink.Sample.Same(sample);
}

internal readonly struct SerializeStrings<TCodec>(string[] strings) : ICall
    where TCodec : struct, IStringsCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Bytes = default(TCodec).SerializeStrings(strings);

    public bool Check() =>
        Sink.Bytes is { } bytes && default(TCodec).DeserializeStrings(bytes).AsSpan().SequenceEqual(strings);
}

internal readonly struct DeserializeStrings<TCodec>(byte[] bytes, string[] strings) : ICall
    where TCodec : struct, IStringsCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Strings = default(TCodec).DeserializeStrings(bytes);

    public bool Check() => Sink.Strings is { } read && read.AsSpan().SequenceEqual(strings);
}

internal readonly struct ReadLastString<TCodec>(byte[] bytes, string last) : ICall
    where TCodec : struct, IStringListCodec
{
    public string Name => default(TCodec).Name;

    public void Call() => Sink.Text = default(TCodec).ReadLastString(bytes);

    public bool Check() => Sink.Text == last;
}

/// <summary>One of tafla's reads of <see cref="TaflaReads"/> or <see cref="TaflaGenReads"/>, which sums what it reads.</summary>
internal readonly struct Read<TRead>(byte[] bytes, double sum) : ICall
    where TRead : struct, ITaflaRead
{
    public string Name => TRead.Name;

    public void Call() => Sink.Number = TRead.Read(bytes);

    public bool Check() => Bits.Same(Sink.Number, sum);
}

/// <summary>
/// One way of writing one of the <see cref="NestedShapes"/>, whose result must be the bytes of the
/// shape's first way, <paramref name="expected"/>, and read back as the shape.
/// </summary>
internal readonly struct WriteNested<TWrite>(TWrite write, byte[] expected) : ICall
    where TWrite : struct, INestedWrite
{
    public string Name => "tafla";

    public void Call() => Sink.Bytes = write.Write();

    public bool Check() => Sink.Bytes is { } bytes && bytes.AsSpan().SequenceEqual(expected) && write.Reads(bytes);
}
