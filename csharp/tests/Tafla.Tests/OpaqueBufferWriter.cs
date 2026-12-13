using System.Buffers;

namespace Tafla.Tests;

/// <summary>
/// A buffer writer whose memory isn't an array's, as native memory isn't, so that
/// <see cref="System.Runtime.InteropServices.MemoryMarshal.TryGetArray{T}"/> finds no array in it. It
/// gives as many bytes as it's asked for, or <paramref name="shortBy"/> fewer, as a buffer writer that
/// breaks its contract would.
/// </summary>
internal sealed class OpaqueBufferWriter(int shortBy = 0) : IBufferWriter<byte>
{
    private byte[] _bytes = new byte[16];

    private int _written;

    /// <summary>The bytes written so far</summary>
    public ReadOnlySpan<byte> Written => _bytes.AsSpan(0, _written);

    public void Advance(int count)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(count, _bytes.Length - _written);
        _written += count;
    }

    public Memory<byte> GetMemory(int sizeHint = 0)
    {
        var length = Math.Max(sizeHint, 1);
        if (_bytes.Length - _written < length)
        {
            Array.Resize(ref _bytes, Math.Max(2 * _bytes.Length, _written + length));
        }

        return new Manager(_bytes, _written, length - shortBy).Memory;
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
