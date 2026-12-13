using System;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Text.Unicode;

namespace Tafla;

/// <summary>
/// The vectors of strings of a message, its own and those of its nested tables and vectors' items,
/// which it encodes into a <see cref="StringScratch"/> as a <see cref="TableSizer"/> adds them, and
/// copies from there as the sizer's <see cref="TableWriter"/> writes them, in the same order, so that
/// each string is read once. Each vector lies in the scratch as it lies in the table, with its count
/// and its ends, so that one copy writes it. Its default value has no scratch: it counts every
/// vector, and encodes it into the table.
/// </summary>
/// <remarks>
/// <para>
/// It's for the code that tafla-gen generates, whose nested tables that hold vectors of strings take
/// it by <c>ref</c> beside their sizer and their writer. Its calls follow from a schema, so it doesn't
/// check them again: the writer's vectors are those that the sizer added, in the same order, from
/// <see cref="Rewind"/> on, until <see cref="Return"/>. Hand-written tables use
/// <see cref="TableBuilder"/>, which encodes each string once too.
/// </para>
/// <para>
/// Calls that break that order write a wrong table, but never read or write outside the scratch or
/// the table. A vector written in place of another that the cursor encoded is copied from the
/// scratch as the count and ends at its position give it, which may be another vector's bytes, or
/// throws <see cref="ArgumentOutOfRangeException"/> where they'd end past the scratch, or
/// <see cref="BuildException"/> where they'd end past the table. A vector written after those that
/// the cursor encoded is encoded by the writer, as without a cursor. A cursor used after
/// <see cref="Return"/> copies from the scratch that the thread may have rented again.
/// </para>
/// <para>
/// A vector is encoded when the most that it can take, 3 bytes of UTF-8 for each UTF-16 code unit,
/// fits in what's left of <see cref="StringScratch.MaxRoom"/> bytes, by doubling the scratch, so
/// that no vector is encoded and then dropped. Its strings' lengths are read only until they're
/// known not to fit. The first vector that doesn't fit, and every one after it, is counted, and
/// encoded into the table, as <see cref="TableSizer.AddStringVector"/> and
/// <see cref="TableWriter.SetStringVector"/> write it, so the writer copies the vectors up to that
/// one. A string of a nested table is counted and encoded into the table, as it is without a cursor:
/// encoding it into the scratch and copying it took longer than counting it.
/// </para>
/// <para>
/// A cursor from <see cref="Lazy"/> rents the thread's scratch only once a vector fits, so a message
/// whose vectors don't takes none. Renting it at the start of every message made the lists suite's
/// messages of 10,000 strings, whose vectors are too long for a scratch, take 1.06-1.12 times as
/// long. It holds the scratch until <see cref="Return"/>, which gives it back to the thread, or the
/// longer one that it doubled to. A cursor that isn't returned, as when its message is too long for
/// its offset type and writing it throws, leaves its scratch to the collector. A copy of a cursor
/// moves on its own, so it's passed by <c>ref</c>.
/// </para>
/// </remarks>
/// <example>
/// <code>
/// var strings = StringCursor.Lazy();
/// var sizer = new TableSizer(2);
/// sizer.AddFloat64();
/// sizer.AddTable(alignment: 1);
/// var parent = sizer.StartTable(1);
/// strings.AddStringVector(ref sizer, tags);
/// sizer.EndTable(parent);
///
/// var writer = sizer.CreateWriter();
/// strings.Rewind();
/// writer.SetFloat64(0, latitude);
/// writer.SetTable(1, alignment: 1);
/// var table = writer.StartTable(1);
/// strings.SetStringVector(ref writer, 0, tags);
/// writer.EndTable(table);
/// strings.Return();
/// byte[] bytes = writer.Bytes;
/// </code>
/// </example>
public ref struct StringCursor
{
    /// <summary>The scratch, or null for a cursor that counts every vector, or hasn't rented one yet</summary>
    private byte[]? _bytes;

    /// <summary>Where the next vector goes in the scratch, or, once rewound, where it's copied from</summary>
    private int _position;

    /// <summary>
    /// The end of the scratch's room, its length, while the sizer adds vectors, and once rewound, the
    /// end of the vectors that the cursor encoded
    /// </summary>
    private int _end;

    /// <summary>
    /// The end of the room that the scratch can double to, while the sizer adds vectors:
    /// <see cref="StringScratch.MaxRoom"/>, or, once a vector doesn't fit, where the cursor stopped,
    /// and 0 for the default value and once rewound
    /// </summary>
    private int _limit;

    /// <summary>Where the cursor's first vector goes, after the message's own strings</summary>
    private readonly int _start;

    /// <summary>
    /// Continues <paramref name="scratch"/> from <paramref name="position"/>, where the message's own
    /// strings end. The message copies those from <paramref name="scratch"/>, so a scratch that the
    /// cursor doubles to keeps only its own vectors, and the cursor returns that one.
    /// </summary>
    public StringCursor(StringScratch scratch, int position)
    {
        _bytes = scratch.Bytes;
        _position = position;
        _start = position;
        _end = _bytes?.Length ?? 0;
        _limit = _bytes == null ? 0 : StringScratch.MaxRoom;
    }

    /// <summary>A cursor that rents a scratch once a vector fits in <paramref name="limit"/> bytes</summary>
    private StringCursor(int limit)
    {
        _limit = limit;
    }

    /// <summary>
    /// Returns a cursor for a message without strings of its own, which rents the thread's scratch,
    /// with <see cref="StringScratch.Rent"/>, once a vector fits, and encodes from its start.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static StringCursor Lazy() => new(StringScratch.MaxRoom);

    /// <summary>
    /// Adds a vector of strings, whose count and ends are of the sizer's offset type, as
    /// <see cref="TableSizer.AddStringVector"/> adds it: encoded into the scratch, when the most that
    /// it can take fits there.
    /// </summary>
    /// <exception cref="ArgumentNullException">A string is null.</exception>
    public void AddStringVector(ref TableSizer sizer, ReadOnlySpan<string> values)
    {
        // The strings' lengths are read only until the most that they take passes what's left
        var position = _position;
        var offsetType = sizer.Layout.OffsetType;
        var width = offsetType.Size;
        long header = (values.Length + 1L) * width;
        long left = _limit - position - header;
        long room = 0;
        foreach (var value in values)
        {
            ArgumentNullException.ThrowIfNull(value, nameof(values));
            room += 3L * value.Length;
            if (room > left)
            {
                break;
            }
        }

        if (room > left)
        {
            Stop();
            sizer.AddStringVector(values);
            return;
        }

        MakeRoom(header + room);
        var bytes = _bytes!;
        var end = position + (int)header;
        for (var item = 0; item < values.Length; item++)
        {
            // The scratch has room for 3 bytes a code unit, so the encoder never stops for room
            Utf8.FromUtf16(values[item], bytes.AsSpan(end), out _, out var count);
            end += count;
            WriteSlot(bytes, position + (item + 1) * width, (uint)(end - position), offsetType);
        }

        WriteSlot(bytes, position, (uint)values.Length, offsetType);
        _position = end;
        sizer.AddEncodedStrings(end - position);
    }

    /// <summary>
    /// Moves back to the first vector that the cursor encoded, once the sizer has added every vector
    /// and made the writer, which takes them in the same order.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public void Rewind()
    {
        _end = _position;
        _position = _start;
        _limit = 0;
    }

    /// <summary>
    /// Writes field <paramref name="index"/>, a vector of strings whose count and ends are of the
    /// writer's offset type, as <see cref="TableWriter.SetStringVector"/> writes it: copied from the
    /// scratch, where the sizer's cursor encoded it.
    /// </summary>
    /// <exception cref="ArgumentNullException">A string is null, where they're encoded.</exception>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// The vector isn't the one that the sizer's cursor added here, and the count and ends at its
    /// position end past the scratch.
    /// </exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public void SetStringVector(ref TableWriter writer, int index, ReadOnlySpan<string> values)
    {
        var position = _position;
        if (position < _end)
        {
            // The vector's last end is its length, from its count
            var offsetType = writer.OffsetType;
            var width = offsetType.Size;
            var length = values.Length == 0
                ? width
                : (int)ReadSlot(_bytes!, position + values.Length * width, offsetType);
            writer.SetEncoded(index, _bytes.AsSpan(position, length));
            _position = position + length;
            return;
        }

        writer.SetStringVector(index, values);
    }

    /// <summary>
    /// Gives the scratch back to the thread, which keeps it for the next
    /// <see cref="StringScratch.Rent"/>, once the writer has written every vector. A cursor that
    /// rented none gives none back.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public readonly void Return()
    {
        if (_bytes != null)
        {
            new StringScratch(_bytes).Return();
        }
    }

    /// <summary>
    /// Gives the scratch <paramref name="room"/> bytes after the cursor's position, within its limit:
    /// it rents the thread's scratch, if it has none yet, or doubles its own, keeping the vectors
    /// that it encoded, from its start to its position. The message's own strings before the start
    /// are copied from the scratch that it rented, so they're left behind.
    /// </summary>
    private void MakeRoom(long room)
    {
        var position = _position;
        if (room <= _end - position)
        {
            return;
        }

        var length = position + room;
        if (_bytes == null)
        {
            _bytes = StringScratch.Rent(length).Bytes!;
            _end = _bytes.Length;
            return;
        }

        var doubled = GC.AllocateUninitializedArray<byte>((int)Math.Min(Math.Max(2L * _bytes.Length, length), _limit));
        _bytes.AsSpan(_start, position - _start).CopyTo(doubled.AsSpan(_start));
        _bytes = doubled;
        _end = doubled.Length;
    }

    /// <summary>
    /// Stops encoding vectors, once one doesn't fit, so that the vectors that the writer copies are
    /// those before the cursor's position
    /// </summary>
    private void Stop()
    {
        _end = _position;
        _limit = _position;
    }

    /// <summary>Writes a count or an end of <paramref name="offsetType"/> at <paramref name="position"/></summary>
    private static void WriteSlot(byte[] bytes, int position, uint value, OffsetType offsetType)
    {
        switch (offsetType)
        {
            case OffsetType.UInt8:
                bytes.AsSpan(position, sizeof(byte))[0] = (byte)value;
                break;

            case OffsetType.UInt16:
                BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(position), (ushort)value);
                break;

            default:
                BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(position), value);
                break;
        }
    }

    /// <summary>Reads a count or an end of <paramref name="offsetType"/> at <paramref name="position"/></summary>
    private static uint ReadSlot(byte[] bytes, int position, OffsetType offsetType) =>
        offsetType switch
        {
            OffsetType.UInt8 => bytes.AsSpan(position, sizeof(byte))[0],
            OffsetType.UInt16 => BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(position)),
            _ => BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(position)),
        };
}
