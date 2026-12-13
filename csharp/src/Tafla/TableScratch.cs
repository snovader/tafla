using System;
using System.Buffers;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Text.Unicode;

namespace Tafla;

/// <summary>
/// A thread's scratch bytes for a whole table, which a <see cref="TableWriter"/> writes forward into
/// them, field by field, without a <see cref="TableSizer"/>: the scratch has room for the most bytes
/// that the table can take, so each string is encoded once, straight into it, and the table's length
/// is known once it's written. <see cref="Finish(in TableWriter, int, TableLayout)"/> then writes the
/// header and returns the table, as bytes that the thread keeps rather than new ones.
/// </summary>
/// <remarks>
/// <para>
/// It's for the code that tafla-gen generates, whose <c>SerializeBorrowed()</c> writes a message
/// into the thread's scratch and lends its bytes to the caller, until the thread's next one. Its
/// calls follow from a schema, so the scratch doesn't check them again: it's rented with the table's
/// room, the most bytes that the table can take, from the lengths of its fields alone: its header
/// and offsets, the padding of its arrays and nested tables, and the <see cref="Room(string)"/> of
/// each string. A field that ends past that room throws a <see cref="BuildException"/> of kind
/// <see cref="BuildErrorKind.NotAsSized"/>, as a sizer's writer throws past the table, and never
/// writes past it.
/// </para>
/// <para>
/// Each thread keeps one scratch, of 1 KiB at first, which doubles when a table needs more room, up
/// to <see cref="MaxRoom"/> bytes, and is never shortened. It's separate from the thread's
/// <see cref="StringScratch"/>, so that a table written into new bytes, as tafla-gen's
/// <c>Serialize()</c> writes one, leaves the last table of the scratch as it was. <see cref="Rent"/>
/// takes the scratch from the thread, and <see cref="Finish(int, TableLayout, int)"/> gives it back,
/// so code that runs on the thread while a scratch is rented, such as the
/// <see cref="System.Buffers.MemoryManager{T}"/> of a field's memory, and writes a table of its own,
/// rents another, which is allocated for it: both tables are written whole, and the scratch finished
/// last is the one that the thread keeps. A table that <c>Finish()</c> rejects as too long gives its
/// scratch back all the same, and a scratch that isn't finished, as when a field is null and writing
/// it throws, is left to the collector.
/// </para>
/// <para>
/// A scratch is a reference to its bytes, so a copy of it is the same scratch. The default value has
/// no bytes.
/// </para>
/// </remarks>
/// <example>
/// <code>
/// // The default layout's 3 offsets, of 4 bytes each, and then the fields
/// var room = 3 * sizeof(uint) + sizeof(double) + TableScratch.Room(name) + TableScratch.Room(city);
/// if (room &gt; TableScratch.MaxRoom)
/// {
///     return Serialize(latitude, name, city); // into new bytes, with TableSizer and TableWriter
/// }
///
/// var table = TableScratch.Rent(room);
/// var writer = table.CreateWriter(3, TableLayout.Default);
/// writer.SetFloat64(0, latitude);
/// writer.SetString(1, name);
/// writer.SetString(2, city);
/// ReadOnlySpan&lt;byte&gt; bytes = table.Finish(writer, 3, TableLayout.Default);
/// </code>
/// </example>
public readonly struct TableScratch
{
    /// <summary>
    /// The most room that a scratch has, and the most bytes that a thread keeps for one: 64 KiB. A
    /// table that may take more is written into new bytes, of its length, which a
    /// <see cref="TableSizer"/> counts.
    /// </summary>
    public const int MaxRoom = 64 * 1024;

    /// <summary>The length of a thread's first scratch</summary>
    private const int FirstLength = 1024;

    /// <summary>The widest count, of a <see cref="OffsetType.UInt32"/> table, which a string's room holds whatever its table's offset type</summary>
    private const int CountRoom = sizeof(uint);

    /// <summary>The scratch that the thread keeps, which is null before its first and while it's rented</summary>
    [ThreadStatic]
    private static byte[]? Kept;

    private readonly byte[]? _bytes;

    /// <summary>The room that the scratch was rented with, from the start of its bytes, which a table may take</summary>
    private readonly int _room;

    private TableScratch(byte[] bytes, int room)
    {
        _bytes = bytes;
        _room = room;
    }

    /// <summary>
    /// The scratch's bytes, as many as its room, rather than a copy, for code that lays out a table
    /// itself, at positions that it works out, and writes every byte of it before
    /// <see cref="Finish(int, TableLayout, int)"/>. They aren't zero.
    /// </summary>
    public Span<byte> Bytes => _bytes.AsSpan(0, _room);

    /// <summary>
    /// Returns the room that a string field of <paramref name="value"/> takes in a scratch, from its
    /// length alone, whatever its table's offset type: a <c>uint32</c> count, and the most bytes that its
    /// UTF-8 can take, 3 for each UTF-16 code unit.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="value"/> is null.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static long Room(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return CountRoom + 3L * value.Length;
    }

    /// <summary>
    /// Returns the room that a vector of strings of <paramref name="values"/> takes in a scratch, from
    /// their lengths alone, whatever its table's offset type: a <c>uint32</c> count and an end of each
    /// string, and the most bytes that their UTF-8 can take, 3 for each UTF-16 code unit.
    /// </summary>
    /// <exception cref="ArgumentNullException">A string is null.</exception>
    public static long Room(ReadOnlySpan<string> values)
    {
        var room = (values.Length + 1L) * CountRoom;
        foreach (var value in values)
        {
            ArgumentNullException.ThrowIfNull(value, nameof(values));
            room += 3L * value.Length;
        }

        return room;
    }

    /// <summary>
    /// Takes the thread's scratch, or a new one where it has none or one of less than
    /// <paramref name="room"/> bytes, for a table whose room is <paramref name="room"/>. Its bytes
    /// aren't zero.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="room"/> is more than <see cref="MaxRoom"/>.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static TableScratch Rent(long room)
    {
        var kept = Kept;
        if (kept == null || kept.Length < room)
        {
            return new TableScratch(Allocate(room, kept), (int)room);
        }

        // A kept scratch is at most MaxRoom bytes, so it holds the room
        Kept = null;
        return new TableScratch(kept, (int)room);
    }

    /// <summary>
    /// Returns a writer of a table of <paramref name="fields"/> fields in <paramref name="layout"/>
    /// into the start of the scratch, which writes it forward, as a sizer's writer does, within the
    /// scratch's room rather than the table's length, which is known once its fields are written, and
    /// whose header
    /// <see cref="Finish(in TableWriter, int, TableLayout)"/> writes, and which it returns. The writer's
    /// <see cref="TableWriter.Bytes"/> and <see cref="TableWriter.ByteLength"/> are of the room rather
    /// than the table: they throw unless the fields fill the room to its last byte, and then they're
    /// all of the scratch's bytes, without the header, and the room.
    /// </summary>
    /// <exception cref="BuildException">
    /// The layout's version doesn't fit in its offset type or the header alone is too long for it, as
    /// <see cref="TableSizer"/> rejects them.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="fields"/> is negative.</exception>
    public TableWriter CreateWriter(int fields, TableLayout layout)
    {
        var header = TableLayout.HeaderLength(fields, layout);
        return TableWriter.Forward(_bytes ?? [], 0, _room, header, layout);
    }

    /// <summary>
    /// Encodes <paramref name="value"/> at <paramref name="position"/> of the scratch, as it lies in a
    /// table of <paramref name="offsetType"/>: its count and then its UTF-8, with each lone surrogate as
    /// U+FFFD, as <see cref="TableBuilder.SetString"/> writes it, for code that lays out a table itself.
    /// </summary>
    /// <returns>Where the string ends.</returns>
    /// <exception cref="BuildException">
    /// The string ends past the scratch's room, of kind <see cref="BuildErrorKind.NotAsSized"/>, as when
    /// the room counted another string or none, which wrote <paramref name="position"/> bytes of the room.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">The count lies outside the scratch's room.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public int Encode(int position, string value, OffsetType offsetType) =>
        Encode(_bytes, 0, _room, position, value, offsetType);

    /// <summary>
    /// Finishes a table that <paramref name="writer"/>, of <see cref="CreateWriter"/>, wrote: writes
    /// its header, as <see cref="Finish(int, TableLayout, int)"/> does, and returns the table.
    /// </summary>
    /// <exception cref="BuildException">The table is longer than its offset type addresses, which names its last field.</exception>
    public ReadOnlySpan<byte> Finish(scoped in TableWriter writer, int fields, TableLayout layout) =>
        Finish(fields, layout, writer.Position);

    /// <summary>
    /// Finishes a table of <paramref name="fields"/> fields in <paramref name="layout"/> and
    /// <paramref name="length"/> bytes, which the caller wrote into the start of the scratch: writes its
    /// header, the layout's version included when it has one, gives the scratch back to the thread,
    /// and returns the table, of the scratch rather than a copy. Its bytes are the thread's next
    /// table's once a scratch is rented again, and the caller copies them to keep them.
    /// </summary>
    /// <exception cref="BuildException">
    /// The table is longer than its offset type addresses, which names its last field, as
    /// <see cref="TableSizer"/> rejects it. The scratch is given back all the same.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="length"/> lies outside the scratch's room, and the scratch isn't given back.
    /// </exception>
    public ReadOnlySpan<byte> Finish(int fields, TableLayout layout, int length)
    {
        var table = _bytes.AsSpan(0, _room)[..length];
        Kept = _bytes;

        WriteHeader(_bytes, 0, fields, layout, length);
        return table;
    }

    /// <summary>
    /// Encodes <paramref name="value"/> at <paramref name="position"/> of a table that lies in
    /// <paramref name="bytes"/> from <paramref name="start"/>, with <paramref name="room"/> bytes, as
    /// <see cref="Encode(int, string, OffsetType)"/> encodes it, and returns where it ends, from the
    /// table's start
    /// </summary>
    /// <exception cref="BuildException">
    /// The string ends past the room, of kind <see cref="BuildErrorKind.NotAsSized"/>, which wrote
    /// <paramref name="position"/> bytes of the room.
    /// </exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int Encode(byte[]? bytes, int start, int room, int position, string value, OffsetType offsetType)
    {
        var width = offsetType.Size;

        // A room of 3 bytes a code unit, as Room() counts it, holds the UTF-8 of any string of its
        // length. A count that its slot can't hold is of a string too long for the table, which
        // Finish() rejects.
        var status = Utf8.FromUtf16(value, bytes.AsSpan(start, room)[(position + width)..], out _, out int count);
        if (status != OperationStatus.Done)
        {
            ThrowNotAsSized(position, room);
        }

        TableWriter.WriteSlot(bytes, start + position, (uint)count, offsetType);

        return position + width + count;
    }

    /// <summary>
    /// Writes the header of a table of <paramref name="fields"/> fields in <paramref name="layout"/> and
    /// <paramref name="length"/> bytes, which lies in <paramref name="bytes"/> from
    /// <paramref name="start"/>, written forward, as <see cref="Finish(int, TableLayout, int)"/> does
    /// </summary>
    /// <exception cref="BuildException">The table is longer than its offset type addresses, which names its last field.</exception>
    internal static void WriteHeader(byte[]? bytes, int start, int fields, TableLayout layout, int length)
    {
        if (length > layout.MaxLength)
        {
            throw BuildException.TooLong(Math.Max(fields - 1, 0), length, layout.OffsetType);
        }

        TableWriter.WriteHeader(bytes, start, length, layout);
    }

    /// <summary>
    /// Throws the error of a string that ends past the scratch's <paramref name="room"/>, after the
    /// <paramref name="written"/> bytes before it
    /// </summary>
    [DoesNotReturn]
    private static void ThrowNotAsSized(int written, int room) => throw BuildException.NotAsSized(written, room);

    /// <summary>
    /// Returns a new scratch of at least <paramref name="room"/> bytes, and at least twice the length
    /// of the one that the thread <paramref name="kept"/>, which it replaces once it's finished
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static byte[] Allocate(long room, byte[]? kept)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(room, MaxRoom);

        long doubled = kept == null ? FirstLength : 2L * kept.Length;
        return GC.AllocateUninitializedArray<byte>((int)Math.Min(Math.Max(doubled, room), MaxRoom));
    }
}
