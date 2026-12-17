using System;
using System.Buffers;
using System.Collections.Generic;
using System.IO.Pipelines;
using System.Linq;
using Tafla.Benchmarks.Codecs;

namespace Tafla.Benchmarks;

/// <summary>
/// The buffer writers suite: tafla-gen's writes of the record, the documents and tables of 16 strings
/// into new bytes, with <c>Serialize()</c> and its A/A pair, into the start of bytes that the call
/// keeps, with <c>SerializeInto()</c>, and into the memory of a buffer writer, with
/// <c>SerializeTo()</c>: an <see cref="ArrayBufferWriter{T}"/> that the call keeps and resets, as a
/// caller that writes many messages keeps one, and a <see cref="PipeWriter"/> of a
/// <see cref="Pipe"/> that the call keeps writing into, whose reader takes what it holds once it holds
/// 64 KiB, so that its segments are rented as messages fill them, and given back and rented again.
/// Beside them, <c>SerializeTo()</c>'s alternative that counts the strings first and asks for the
/// message's exact length, and the bytes of <c>Serialize()</c>, and of <c>SerializeInto()</c> into
/// bytes that the call keeps, copied into the pipe.
/// </summary>
internal static class BufferWriters
{
    /// <summary>The report's table of the writes</summary>
    public const string Group = "buffer writers";

    /// <summary>The strings suite's shapes that it writes</summary>
    private static readonly string[] Shapes = ["16 chars of ASCII", "1,024 chars of ASCII", "342 chars of 3 bytes"];

    public static List<Benchmark> All()
    {
        var all = new List<Benchmark> { Of<RecordWrites, Record>("record", Workloads.TheRecord) };
        foreach (var rows in Workloads.DocumentRows)
        {
            all.Add(Of<DocumentWrites, Document>($"document of {rows:N0} rows", Workloads.NewDocument(rows)));
        }

        foreach (var shape in StringShapes.All.Where(shape => Shapes.Contains(shape.Name)))
        {
            all.Add(Of<StringsWrites, string[]>($"16 × {shape.Name}", shape.Strings));
        }

        return all;
    }

    private static Benchmark Of<TWrites, TValue>(string name, TValue value)
        where TWrites : struct, IMessageWrites<TValue>
    {
        var expected = TWrites.Serialize(value);
        Variant[] variants =
        [
            .. Loops.WithCopy(new WriteNew<TWrites, TValue>(value, expected)),
            Loops.Of<WriteInto<TWrites, TValue>, Original>(new(value, new byte[expected.Length], expected)),
            Loops.Of<WriteToArray<TWrites, TValue>, Original>(new(value, new KeptArrayBufferWriter(), expected)),
            Loops.Of<WriteToPipe<TWrites, TValue>, Original>(new(value, new KeptPipe(), expected)),
            Loops.Of<WriteToArrayExact<TWrites, TValue>, Original>(new(value, new KeptArrayBufferWriter(), expected)),
            Loops.Of<CopyToPipe<TWrites, TValue>, Original>(new(value, new KeptPipe(), expected)),
            Loops.Of<CopyIntoToPipe<TWrites, TValue>, Original>(new(value, new byte[expected.Length], new KeptPipe(), expected)),
        ];

        return new Benchmark(Group, name, variants, Batch: Group);
    }
}

/// <summary>Writes the message into new bytes, with <c>Serialize()</c>.</summary>
internal readonly struct WriteNew<TWrites, TValue>(TValue value, byte[] expected) : ICall
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "Serialize";

    public void Call() => Sink.Bytes = TWrites.Serialize(value);

    public bool Check() => Sink.Bytes is { } bytes && bytes.AsSpan().SequenceEqual(expected);
}

/// <summary>Writes the message into the start of bytes that the call keeps, of its length, with <c>SerializeInto()</c>.</summary>
internal readonly struct WriteInto<TWrites, TValue>(TValue value, byte[] kept, byte[] expected) : ICall
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "SerializeInto";

    public void Call() => Sink.Length = TWrites.SerializeInto(value, kept);

    public bool Check() => Sink.Length == expected.Length && kept.AsSpan().SequenceEqual(expected);
}

/// <summary>Writes the message into an <see cref="ArrayBufferWriter{T}"/> that the call keeps and resets, with <c>SerializeTo()</c>.</summary>
internal readonly struct WriteToArray<TWrites, TValue>(TValue value, KeptArrayBufferWriter bufferWriter, byte[] expected) : ICall, IKeepsMemory
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "SerializeTo array";

    public void Call() => Sink.Length = TWrites.SerializeTo(value, bufferWriter.Reset());

    public bool Check() => bufferWriter.Holds(expected);

    public void Prepare() => Call();

    public void Release() => bufferWriter.Release();
}

/// <summary>
/// Writes the message into an <see cref="ArrayBufferWriter{T}"/> that the call keeps and resets, as
/// <see cref="WriteToArray{TWrites, TValue}"/> does, after counting its strings, so that it asks for the
/// message's exact length.
/// </summary>
internal readonly struct WriteToArrayExact<TWrites, TValue>(TValue value, KeptArrayBufferWriter bufferWriter, byte[] expected)
    : ICall,
        IKeepsMemory
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "counted, exact array";

    public void Call() => Sink.Length = TWrites.SerializeToExact(value, bufferWriter.Reset());

    public bool Check() => bufferWriter.Holds(expected);

    public void Prepare() => Call();

    public void Release() => bufferWriter.Release();
}

/// <summary>Writes the message into the <see cref="PipeWriter"/> of a pipe that the call keeps, with <c>SerializeTo()</c>.</summary>
internal readonly struct WriteToPipe<TWrites, TValue>(TValue value, KeptPipe pipe, byte[] expected) : ICall, IKeepsMemory
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "SerializeTo pipe";

    public void Call() => pipe.Wrote(TWrites.SerializeTo(value, pipe.Writer));

    public bool Check() => pipe.Holds(expected);

    public void Prepare() => Call();

    public void Release() => pipe.Release();
}

/// <summary>Writes the message into new bytes, with <c>Serialize()</c>, and copies them into the pipe that the call keeps.</summary>
internal readonly struct CopyToPipe<TWrites, TValue>(TValue value, KeptPipe pipe, byte[] expected) : ICall, IKeepsMemory
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "Serialize, copied to pipe";

    public void Call()
    {
        var bytes = TWrites.Serialize(value);
        pipe.Writer.Write(bytes);
        pipe.Wrote(bytes.Length);
    }

    public bool Check() => pipe.Holds(expected);

    public void Prepare() => Call();

    public void Release() => pipe.Release();
}

/// <summary>
/// Writes the message into the start of bytes that the call keeps, of its length, with
/// <c>SerializeInto()</c>, and copies them into the pipe that the call keeps, as code that writes
/// messages into reused bytes already would without <c>SerializeTo()</c>.
/// </summary>
internal readonly struct CopyIntoToPipe<TWrites, TValue>(TValue value, byte[] kept, KeptPipe pipe, byte[] expected)
    : ICall,
        IKeepsMemory
    where TWrites : struct, IMessageWrites<TValue>
{
    public string Name => "SerializeInto, copied to pipe";

    public void Call()
    {
        var length = TWrites.SerializeInto(value, kept);
        pipe.Writer.Write(kept.AsSpan(0, length));
        pipe.Wrote(length);
    }

    public bool Check() => pipe.Holds(expected);

    public void Prepare() => Call();

    public void Release() => pipe.Release();
}

/// <summary>
/// A call that writes into memory that it keeps between calls, as a caller that writes many messages
/// keeps a buffer writer: the harness has it <see cref="Prepare"/> the memory before each of its
/// samples, outside the time, so that a sample doesn't time its first growth, and
/// <see cref="Release"/> it after, so that memory that it grew to, more than a megabyte for the
/// document of 100,000 rows, isn't on the large object heap while other variants are timed.
/// </summary>
internal interface IKeepsMemory
{
    /// <summary>Grows the memory to what a call takes, as a call does</summary>
    void Prepare();

    /// <summary>Lets the memory go</summary>
    void Release();
}

/// <summary>The buffer writer that a call writes into, which it resets before each write, so that each writes over the last.</summary>
internal sealed class KeptArrayBufferWriter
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
/// The pipe that a call writes into, without pausing its writer. Once it holds
/// <see cref="ReadLength"/> bytes, the next call's writer flushes them and its reader takes them all,
/// which gives its segments back to its pool, as a pipe whose reader keeps up with its writer does.
/// </summary>
internal sealed class KeptPipe
{
    /// <summary>The bytes that the pipe holds before its reader takes them</summary>
    private const int ReadLength = 64 * 1024;

    private Pipe? _pipe;

    /// <summary>The bytes written since the reader last took them</summary>
    private long _written;

    /// <summary>
    /// The pipe's writer, of a new pipe after <see cref="Release"/>, once the reader has taken what the
    /// pipe holds, if that's enough
    /// </summary>
    public PipeWriter Writer
    {
        get
        {
            if (_written >= ReadLength)
            {
                Read(_ => { });
            }

            return (_pipe ??= NewPipe()).Writer;
        }
    }

    /// <summary>Counts <paramref name="length"/> bytes that a call wrote</summary>
    public void Wrote(int length) => _written += length;

    /// <summary>Whether the pipe holds only copies of <paramref name="expected"/>, which every call wrote, after reading them</summary>
    public bool Holds(byte[] expected)
    {
        var holds = false;
        Read(written =>
        {
            var bytes = written.ToArray();
            holds =
                bytes.Length > 0
                && bytes.Length % expected.Length == 0
                && bytes.Chunk(expected.Length).All(message => message.AsSpan().SequenceEqual(expected));
        });

        return holds;
    }

    /// <summary>Lets the pipe go</summary>
    public void Release()
    {
        if (_pipe is { } pipe)
        {
            pipe.Writer.Complete();
            pipe.Reader.Complete();
        }

        _pipe = null;
        _written = 0;
    }

    /// <summary>Flushes what the writer wrote, and has the reader take all of it, after <paramref name="look"/></summary>
    private void Read(Action<ReadOnlySequence<byte>> look)
    {
        // A writer that never pauses flushes synchronously
        var pipe = _pipe!;
        var flush = pipe.Writer.FlushAsync();
        if (!flush.IsCompleted)
        {
            throw new InvalidOperationException("The pipe's writer paused");
        }

        _ = flush.Result;
        if (pipe.Reader.TryRead(out var result))
        {
            look(result.Buffer);
            pipe.Reader.AdvanceTo(result.Buffer.End);
        }

        _written = 0;
    }

    private static Pipe NewPipe() => new(new PipeOptions(pauseWriterThreshold: 0, useSynchronizationContext: false));
}
