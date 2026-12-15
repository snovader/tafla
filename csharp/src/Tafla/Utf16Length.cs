using System;
using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

namespace Tafla;

/// <summary>
/// Counts the UTF-16 chars of UTF-8, without decoding or validating it, so that a string can be
/// allocated at its length and decoded into in one pass.
/// </summary>
internal static class Utf16Length
{
    /// <summary>The vectors whose counts a lane of an <see cref="sbyte"/> holds, at most 1 each</summary>
    private const int Block = 127;

    /// <summary>The high bit of each byte of a word</summary>
    private const ulong HighBits = 0x8080_8080_8080_8080;

    /// <summary>
    /// Returns the UTF-16 length of <paramref name="utf8"/>, if it's valid UTF-8: a char for each byte
    /// that isn't a continuation byte, <c>10xxxxxx</c>, and another for each lead byte of a sequence
    /// of 4, <c>11110xxx</c>, whose character is a surrogate pair. For valid UTF-8 that isn't empty,
    /// it's from 1 to the length of the bytes. For invalid UTF-8 it may be any number from 0 to twice
    /// that length, which the decode into the string rejects.
    /// </summary>
    /// <remarks>
    /// It counts 16 bytes at a time where the host compares vectors, and the rest 8 bytes at a time,
    /// in a word, the last of which overlaps the bytes before it.
    /// </remarks>
    public static int Of(ReadOnlySpan<byte> utf8)
    {
        var count = utf8.Length;
        var rest = utf8;

        if (Vector128.IsHardwareAccelerated && utf8.Length >= Vector128<byte>.Count)
        {
            var vectors = MemoryMarshal.Cast<byte, Vector128<sbyte>>(utf8);
            for (var start = 0; start < vectors.Length; start += Block)
            {
                count += Adjustment(vectors.Slice(start, Math.Min(Block, vectors.Length - start)));
            }

            rest = utf8[(vectors.Length * Vector128<byte>.Count)..];
        }

        while (rest.Length >= sizeof(ulong))
        {
            count += Adjustment(BinaryPrimitives.ReadUInt64LittleEndian(rest));
            rest = rest[sizeof(ulong)..];
        }

        if (rest.IsEmpty)
        {
            return count;
        }

        if (utf8.Length >= sizeof(ulong))
        {
            // The last 8 bytes, of which the first, the least significant, were counted already
            var last = BinaryPrimitives.ReadUInt64LittleEndian(utf8[^sizeof(ulong)..]);
            return count + Adjustment(last >> (8 * (sizeof(ulong) - rest.Length)));
        }

        foreach (var value in rest)
        {
            count -= (sbyte)value < -64 ? 1 : 0;
            count += value >= 0xf0 ? 1 : 0;
        }

        return count;
    }

    /// <summary>
    /// The lead bytes of 4 less the continuation bytes of up to <see cref="Block"/> vectors, which
    /// each lane counts, less 1 for a continuation byte, -128 to -65 as an <see cref="sbyte"/>, and
    /// plus 1 for a lead byte of 4, -16 to -1.
    /// </summary>
    private static int Adjustment(ReadOnlySpan<Vector128<sbyte>> vectors)
    {
        var continuation = Vector128.Create((sbyte)-64);
        var lead = Vector128.Create((sbyte)-17);

        var lanes = Vector128<sbyte>.Zero;
        foreach (var vector in vectors)
        {
            // Each comparison is -1 in a lane where it holds, and the shift is -1 where the lane is
            // both above -17 and negative
            lanes += Vector128.LessThan(vector, continuation) - ((Vector128.GreaterThan(vector, lead) & vector) >> 7);
        }

        // Summed as ints: Mono on s390x returns Vector128.Sum() of sbytes or shorts zero-extended,
        // so a negative sum of shorts came back 65,536 too high
        var (lower, upper) = Vector128.Widen(lanes);
        var (lowerInts, upperInts) = Vector128.Widen(lower + upper);

        return Vector128.Sum(lowerInts + upperInts);
    }

    /// <summary>
    /// The lead bytes of 4 less the continuation bytes of a word of 8 bytes: those whose high bit is
    /// set and the next clear, and those whose four high bits are set
    /// </summary>
    private static int Adjustment(ulong word)
    {
        var continuations = word & ~(word << 1) & HighBits;
        var leads = word & (word << 1) & (word << 2) & (word << 3) & HighBits;

        return BitOperations.PopCount(leads) - BitOperations.PopCount(continuations);
    }
}
