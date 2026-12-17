using System.Buffers;

namespace Tafla.Tests;

/// <summary>
/// A buffer writer of <paramref name="capacity"/> bytes, as one over a fixed buffer is, which gives as
/// many bytes as it's asked for, all that it has left when it's asked for none, and fewer only when it
/// has no more. Its memory is its array's, or, when <paramref name="opaque"/>, memory that doesn't tell
/// its array, as native memory doesn't. It counts its calls, and its array has <see cref="Guard"/>
/// bytes after its capacity, which it never gives, so that a test can check that nothing is written past
/// what it gave.
/// </summary>
internal sealed class BoundedBufferWriter(int capacity, bool opaque = false) : IBufferWriter<byte>
{
    /// <summary>The value of the bytes after the capacity</summary>
    public const byte Guard = 0xEE;

    /// <summary>The number of bytes after the capacity</summary>
    private const int GuardLength = 16;

    private readonly byte[] _bytes = Enumerable.Repeat(Guard, capacity + GuardLength).ToArray();

    private int _written;

    /// <summary>The bytes written so far</summary>
    public ReadOnlySpan<byte> Written => _bytes.AsSpan(0, _written);

    /// <summary>The bytes after the capacity, which are each <see cref="Guard"/> unless something wrote past it</summary>
    public ReadOnlySpan<byte> PastCapacity => _bytes.AsSpan(capacity);

    /// <summary>The calls of <see cref="GetMemory"/> and <see cref="GetSpan"/></summary>
    public int Requests { get; private set; }

    /// <summary>The calls of <see cref="Advance"/></summary>
    public int Advances { get; private set; }

    /// <summary>How many fewer bytes than it's asked for it gives, as a buffer writer that breaks its contract does</summary>
    public int ShortBy { get; set; }

    public void Advance(int count)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(count, capacity - _written);
        Advances++;
        _written += count;
    }

    public Memory<byte> GetMemory(int sizeHint = 0)
    {
        Requests++;
        var left = capacity - _written;
        var length = Math.Clamp((sizeHint == 0 ? left : sizeHint) - ShortBy, 0, left);

        return opaque ? new Manager(_bytes, _written, length).Memory : _bytes.AsMemory(_written, length);
    }

    public Span<byte> GetSpan(int sizeHint = 0) => GetMemory(sizeHint).Span;

    /// <summary>Memory of <paramref name="length"/> of <paramref name="bytes"/> from <paramref name="start"/>, which doesn't tell its array</summary>
    private sealed class Manager(byte[] bytes, int start, int length) : MemoryManager<byte>
    {
        public override Span<byte> GetSpan() => bytes.AsSpan(start, length);

        public override MemoryHandle Pin(int elementIndex = 0) => throw new NotSupportedException();

        public override void Unpin() { }

        protected override void Dispose(bool disposing) { }
    }
}
