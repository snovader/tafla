using System;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Text.Unicode;

namespace Tafla;

/// <summary>
/// A thread's scratch bytes for the strings of a table, which are encoded into them once, each as it
/// lies in the table: its count, of the table's offset type, and then its UTF-8. A string's UTF-8
/// length is known once it's encoded, so a <see cref="TableSizer"/> takes it from the scratch, with
/// <see cref="TableSizer.AddEncodedStrings"/>, rather than counting the string, and the sizer's
/// <see cref="TableWriter"/> copies the encoded strings into the table, with
/// <see cref="TableWriter.SetEncodedStrings"/>, rather than encoding them again. Strings of adjacent
/// fields lie one after another in the scratch, as they do in the table, so one copy writes them all.
/// </summary>
/// <remarks>
/// <para>
/// It's for the code that tafla-gen generates, whose calls follow from a schema, so it doesn't check
/// them again: the scratch is rented with the sum of its strings' <see cref="Room"/>, and each string
/// is encoded where the one before it ended, from 0. Strings encoded past that room are cut short
/// or throw an <see cref="ArgumentOutOfRangeException"/>, and never write outside the scratch.
/// Hand-written tables use <see cref="TableBuilder"/>, which encodes each string once too.
/// </para>
/// <para>
/// Each thread keeps one scratch, of 1 KiB at first, which doubles when strings need more room, up to
/// <see cref="MaxRoom"/> bytes, and is never shortened. <see cref="Rent"/> takes it from the thread,
/// and <see cref="Return"/> gives it back, so its contents are the renter's alone in between, and
/// are undefined after <see cref="Return"/>. Code that runs on the thread while a scratch is rented,
/// such as the <see cref="System.Buffers.MemoryManager{T}"/> of a field's memory, and writes a
/// table of its own, rents another, which is allocated for it, and the scratch returned last is
/// the one that the thread keeps. A scratch that isn't returned, as when a table is too long for
/// its offset type and writing it throws, is left to the collector.
/// </para>
/// <para>
/// A scratch is a reference to its bytes, so a copy of it is the same scratch. The default value
/// has no bytes: it holds no string, and the thread keeps none once it's returned.
/// </para>
/// </remarks>
/// <example>
/// <code>
/// var room = StringScratch.Room(name, OffsetType.UInt32) + StringScratch.Room(city, OffsetType.UInt32);
/// if (room &gt; StringScratch.MaxRoom)
/// {
///     // Count the strings with TableSizer.AddString(), and write them with TableWriter.SetString()
///     return WriteCounted(latitude, name, city);
/// }
///
/// var strings = StringScratch.Rent(room);
/// var end = strings.Encode(0, name, OffsetType.UInt32);
/// end = strings.Encode(end, city, OffsetType.UInt32);
///
/// var sizer = new TableSizer(3);
/// sizer.AddFloat64();
/// sizer.AddEncodedStrings(end);
///
/// var writer = sizer.CreateWriter();
/// writer.SetFloat64(0, latitude);
/// writer.SetEncodedStrings(1, count: 2, strings.Encoded(0, end));
/// strings.Return();
/// byte[] bytes = writer.Bytes;
/// </code>
/// </example>
public readonly struct StringScratch
{
    /// <summary>
    /// The most room that a scratch has, and the most bytes that a thread keeps for one: 64 KiB.
    /// Strings that may take more are counted and then encoded into their table, by
    /// <see cref="TableSizer.AddString"/> and <see cref="TableWriter.SetString"/>.
    /// </summary>
    public const int MaxRoom = 64 * 1024;

    /// <summary>The length of a thread's first scratch</summary>
    private const int FirstLength = 1024;

    /// <summary>The scratch that the thread keeps, which is null before its first and while it's rented</summary>
    [ThreadStatic]
    private static byte[]? Kept;

    private readonly byte[]? _bytes;

    /// <summary>The scratch's bytes, which a <see cref="StringCursor"/> continues, or null for the default value</summary>
    internal byte[]? Bytes => _bytes;

    /// <summary>A scratch of <paramref name="bytes"/>, which a <see cref="StringCursor"/> doubled to, for it to return</summary>
    internal StringScratch(byte[] bytes)
    {
        _bytes = bytes;
    }

    /// <summary>
    /// Returns the room that <paramref name="value"/> takes in a scratch for a table of
    /// <paramref name="offsetType"/>, from its length alone: its count, and the most bytes that its
    /// UTF-8 can take, 3 for each UTF-16 code unit.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="value"/> is null.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static long Room(string value, OffsetType offsetType)
    {
        ArgumentNullException.ThrowIfNull(value);
        return offsetType.Size + 3L * value.Length;
    }

    /// <summary>
    /// Returns the room that a vector of strings of <paramref name="values"/> takes in a table of
    /// <paramref name="offsetType"/>, from their lengths alone: its count, the end of each string, and
    /// the most bytes that their UTF-8 can take, 3 for each UTF-16 code unit, as a
    /// <see cref="BufferWriterTable"/> is taken with it.
    /// </summary>
    /// <exception cref="ArgumentNullException">A string is null.</exception>
    public static long VectorRoom(ReadOnlySpan<string> values, OffsetType offsetType)
    {
        var room = (values.Length + 1L) * offsetType.Size;
        foreach (var value in values)
        {
            ArgumentNullException.ThrowIfNull(value, nameof(values));
            room += 3L * value.Length;
        }

        return room;
    }

    /// <summary>
    /// Takes the thread's scratch, or a new one where it has none or one of less than
    /// <paramref name="room"/> bytes, for strings whose <see cref="Room"/> is <paramref name="room"/>
    /// in all. Its bytes aren't zero.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="room"/> is more than <see cref="MaxRoom"/>.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static StringScratch Rent(long room)
    {
        var kept = Kept;
        if (kept == null || kept.Length < room)
        {
            return new StringScratch(Allocate(room, kept));
        }

        Kept = null;
        return new StringScratch(kept);
    }

    /// <summary>
    /// Gives the scratch back to the thread, which keeps it for the next <see cref="Rent"/>. Its
    /// contents, and the spans that <see cref="Encoded"/> returned, are undefined from then on.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public void Return() => Kept = _bytes;

    /// <summary>
    /// Encodes <paramref name="value"/> at <paramref name="position"/>, as it lies in a table of
    /// <paramref name="offsetType"/>: its count and then its UTF-8, with each lone surrogate as
    /// U+FFFD, as <see cref="TableBuilder.SetString"/> writes it.
    /// </summary>
    /// <returns>
    /// Where the string ends, which is where the next string goes, and from
    /// <paramref name="position"/>, the length of the string in the table.
    /// </returns>
    /// <exception cref="ArgumentOutOfRangeException">The count lies outside the scratch.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public int Encode(int position, string value, OffsetType offsetType)
    {
        var width = offsetType.Size;

        // The scratch has room for 3 bytes a code unit, so the encoder never stops for room
        Utf8.FromUtf16(value, _bytes.AsSpan(position + width), out _, out int count);

        // A count that its slot can't hold is of a string too long for the table, which the sizer
        // rejects with the lengths that Encode() returns
        var slot = _bytes.AsSpan(position, width);
        switch (offsetType)
        {
            case OffsetType.UInt8:
                slot[0] = (byte)count;
                break;

            case OffsetType.UInt16:
                BinaryPrimitives.WriteUInt16LittleEndian(slot, (ushort)count);
                break;

            default:
                BinaryPrimitives.WriteUInt32LittleEndian(slot, (uint)count);
                break;
        }

        return position + width + count;
    }

    /// <summary>
    /// Returns the strings encoded from <paramref name="start"/> to <paramref name="end"/>, each of
    /// which <see cref="Encode"/> returned or is 0, for <see cref="TableWriter.SetEncodedStrings"/>
    /// to copy. The span is of the scratch, rather than a copy, until <see cref="Return"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The positions lie outside the scratch, or out of order.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public ReadOnlySpan<byte> Encoded(int start, int end) => _bytes.AsSpan(start, end - start);

    /// <summary>
    /// Returns a new scratch of at least <paramref name="room"/> bytes, and at least twice the length
    /// of the one that the thread <paramref name="kept"/>, which it replaces once it's returned
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static byte[] Allocate(long room, byte[]? kept)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(room, MaxRoom);

        long doubled = kept == null ? FirstLength : 2L * kept.Length;
        return GC.AllocateUninitializedArray<byte>((int)Math.Min(Math.Max(doubled, room), MaxRoom));
    }
}
