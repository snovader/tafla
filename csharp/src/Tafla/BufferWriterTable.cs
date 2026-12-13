using System;
using System.Buffers;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Tafla;

/// <summary>
/// A table that a <see cref="TableWriter"/> writes forward into the memory that an
/// <see cref="IBufferWriter{T}"/> of bytes gives, field by field, without a <see cref="TableSizer"/>,
/// as it writes one into a thread's <see cref="TableScratch"/>: the memory has room for the most bytes
/// that the table can take, so each string is encoded once, straight into it, and the table's length is
/// known once it's written. <see cref="Finish(in TableWriter, int, TableLayout)"/> then writes the
/// header and advances the buffer writer past the table, whose bytes are the buffer writer's.
/// </summary>
/// <remarks>
/// <para>
/// It's for the code that tafla-gen generates, whose <c>SerializeTo()</c> writes a message into a
/// caller's buffer writer. Its calls follow from a schema, so the table doesn't check them again: it's
/// taken with the table's room, from the lengths of its fields alone, with the <see cref="TableScratch.Room(string)"/>
/// of each string, as a scratch is. A header and offsets that the room doesn't hold, and a field that
/// ends past it, throw a <see cref="BuildException"/> of kind <see cref="BuildErrorKind.NotAsSized"/>
/// before they're written. A field index outside the table, which the writer doesn't check, as a
/// sizer's doesn't, writes an offset outside the table's header, and may write it outside the room,
/// over bytes that the buffer writer held before the table or memory after the room, though never
/// outside the array that the table is written into.
/// </para>
/// <para>
/// The room is the most that the table can take, 3 bytes for each UTF-16 code unit of its strings, so a
/// table of strings of ASCII asks the buffer writer for about 3 times its length, which a buffer writer
/// that grows, such as an <see cref="ArrayBufferWriter{T}"/>, grows by, and then advances by its length.
/// A buffer writer that can't give that much, such as one of a fixed buffer that's nearly full, throws,
/// or gives too little and the table throws an <see cref="ArgumentException"/>, even for a table that
/// its memory would hold.
/// </para>
/// <para>
/// Memory that isn't an array's, such as native memory, is written into an array of
/// <see cref="ArrayPool{T}.Shared"/>, from which <c>Finish()</c> asks the buffer writer for memory of
/// the table's length, a second time, copies the table into it, and gives the array back, whether
/// the table is finished or rejected as too long. A table that isn't finished, as when a field
/// throws, leaves the array to the collector, which the pool allows. So finish a table once, and
/// never a copy of it as well: the table is a value, and a copy finished after it advances the buffer
/// writer again, and gives the pool's array back again, for two of the pool's later renters to share.
/// </para>
/// <para>
/// The buffer writer isn't advanced until the table is finished, so a table whose field throws, or that's
/// too long for its offset type, leaves it as it was, but for its memory after what it holds. Nothing
/// else may write into the buffer writer while the table is written. The default value has no bytes
/// and no buffer writer: its writer throws for any field, and finishing it throws a
/// <see cref="NullReferenceException"/>, or an <see cref="ArgumentOutOfRangeException"/> for a layout
/// with a header, which the table doesn't check for, as code that tafla-gen generates never finishes
/// one.
/// </para>
/// </remarks>
/// <example>
/// <code>
/// // The default layout's 3 offsets, of 4 bytes each, and then the fields
/// var room = 3 * sizeof(uint) + sizeof(double) + TableScratch.Room(name) + TableScratch.Room(city);
/// var table = BufferWriterTable.Get(bufferWriter, room);
/// var writer = table.CreateWriter(3, TableLayout.Default);
/// writer.SetFloat64(0, latitude);
/// writer.SetString(1, name);
/// writer.SetString(2, city);
/// int length = table.Finish(writer, 3, TableLayout.Default);
/// </code>
/// </example>
public readonly struct BufferWriterTable
{
    /// <summary>
    /// The most room that a table asks a buffer writer for, the most bytes of an array: a table whose
    /// room is more is counted, written into new bytes and copied into the buffer writer, with
    /// <see cref="Write"/>.
    /// </summary>
    public const int MaxRoom = 0x7FFFFFC7;

    private readonly IBufferWriter<byte>? _bufferWriter;

    /// <summary>The array of the buffer writer's memory, or one of the shared pool's, which the table is copied from</summary>
    private readonly byte[]? _bytes;

    /// <summary>The table's start in the bytes</summary>
    private readonly int _start;

    /// <summary>The room that the table was taken with, from its start, which it may take</summary>
    private readonly int _room;

    /// <summary>Whether the bytes are the shared pool's, which the table is copied from into the buffer writer</summary>
    private readonly bool _pooled;

    private BufferWriterTable(IBufferWriter<byte> bufferWriter, byte[] bytes, int start, int room, bool pooled)
    {
        _bufferWriter = bufferWriter;
        _bytes = bytes;
        _start = start;
        _room = room;
        _pooled = pooled;
    }

    /// <summary>
    /// The table's bytes, as many as its room, rather than a copy, for code that lays out a table
    /// itself, at positions that it works out, and writes every byte of it before
    /// <see cref="Finish(int, TableLayout, int)"/>. They aren't zero.
    /// </summary>
    public Span<byte> Bytes => _bytes.AsSpan(_start, _room);

    /// <summary>
    /// Takes the memory that <paramref name="bufferWriter"/> gives for a table whose room is
    /// <paramref name="room"/>, at least that many bytes, without advancing it.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="bufferWriter"/> is null.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="room"/> is negative or more than <see cref="MaxRoom"/>.
    /// </exception>
    /// <exception cref="ArgumentException">The buffer writer gave memory of fewer bytes than the room.</exception>
    public static BufferWriterTable Get(IBufferWriter<byte> bufferWriter, long room)
    {
        ArgumentNullException.ThrowIfNull(bufferWriter);
        ArgumentOutOfRangeException.ThrowIfNegative(room);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(room, MaxRoom);

        var memory = bufferWriter.GetMemory((int)room);
        if (memory.Length < room)
        {
            ThrowTooLittle(memory.Length, (int)room);
        }

        if (MemoryMarshal.TryGetArray<byte>(memory, out var segment))
        {
            return new BufferWriterTable(bufferWriter, segment.Array!, segment.Offset, (int)room, pooled: false);
        }

        return new BufferWriterTable(bufferWriter, ArrayPool<byte>.Shared.Rent((int)room), 0, (int)room, pooled: true);
    }

    /// <summary>
    /// Writes <paramref name="table"/>, a table written into new bytes, into
    /// <paramref name="bufferWriter"/>, as code that tafla-gen generates writes one whose room is more
    /// than <see cref="MaxRoom"/>, and returns its length. It asks the buffer writer for memory of the
    /// table's length once, and advances it once.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="bufferWriter"/> is null.</exception>
    /// <exception cref="ArgumentException">
    /// The buffer writer gave memory of fewer bytes than the table, which leaves it as it was.
    /// </exception>
    public static int Write(IBufferWriter<byte> bufferWriter, ReadOnlySpan<byte> table)
    {
        ArgumentNullException.ThrowIfNull(bufferWriter);

        var memory = bufferWriter.GetSpan(table.Length);
        if (memory.Length < table.Length)
        {
            ThrowTooLittle(memory.Length, table.Length);
        }

        table.CopyTo(memory);
        bufferWriter.Advance(table.Length);

        return table.Length;
    }

    /// <summary>
    /// Returns a writer of a table of <paramref name="fields"/> fields in <paramref name="layout"/>,
    /// which writes it forward, as a scratch's <see cref="TableScratch.CreateWriter"/> does, within the
    /// table's room, and whose header <see cref="Finish(in TableWriter, int, TableLayout)"/> writes. The
    /// writer's <see cref="TableWriter.Bytes"/> and <see cref="TableWriter.ByteLength"/> are of the room
    /// rather than the table: they throw unless the fields fill the room to its last byte, and then
    /// they're the array that the table is written into, the buffer writer's or the shared pool's, in
    /// which the room starts where the table does, without its header, and the room's length.
    /// </summary>
    /// <exception cref="BuildException">
    /// The layout's version doesn't fit in its offset type or the header alone is too long for it, as
    /// <see cref="TableSizer"/> rejects them, or, of kind <see cref="BuildErrorKind.NotAsSized"/>, the
    /// header and offsets are longer than the room.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="fields"/> is negative.</exception>
    public TableWriter CreateWriter(int fields, TableLayout layout)
    {
        var header = TableLayout.HeaderLength(fields, layout);
        if (header > _room)
        {
            ThrowNotAsSized(_room);
        }

        return TableWriter.Forward(_bytes ?? [], _start, _room, header, layout);
    }

    /// <summary>
    /// Encodes <paramref name="value"/> at <paramref name="position"/> of the table, as it lies in a
    /// table of <paramref name="offsetType"/>, as a scratch's <see cref="TableScratch.Encode(int, string, OffsetType)"/> does, for
    /// code that lays out a table itself.
    /// </summary>
    /// <returns>Where the string ends, from the table's start.</returns>
    /// <exception cref="BuildException">
    /// The string ends past the table's room, of kind <see cref="BuildErrorKind.NotAsSized"/>, which
    /// wrote <paramref name="position"/> bytes of the room.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">The count lies outside the table's room.</exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public int Encode(int position, string value, OffsetType offsetType) =>
        TableScratch.Encode(_bytes, _start, _room, position, value, offsetType);

    /// <summary>
    /// Finishes a table that <paramref name="writer"/>, of <see cref="CreateWriter"/>, wrote, as
    /// <see cref="Finish(int, TableLayout, int)"/> does.
    /// </summary>
    /// <returns>The table's length, by which the buffer writer advanced.</returns>
    /// <exception cref="BuildException">The table is longer than its offset type addresses, which names its last field.</exception>
    public int Finish(scoped in TableWriter writer, int fields, TableLayout layout) =>
        Finish(fields, layout, writer.Position);

    /// <summary>
    /// Finishes a table of <paramref name="fields"/> fields in <paramref name="layout"/> and
    /// <paramref name="length"/> bytes, which the caller wrote into <see cref="Bytes"/>: writes its
    /// header, the layout's version included when it has one, and advances the buffer writer past it.
    /// </summary>
    /// <returns>The table's length, by which the buffer writer advanced.</returns>
    /// <exception cref="BuildException">
    /// The table is longer than its offset type addresses, which names its last field, as
    /// <see cref="TableSizer"/> rejects it, and the buffer writer isn't advanced.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="length"/> lies outside the table's room, before anything is written.
    /// </exception>
    /// <exception cref="ArgumentException">
    /// The buffer writer, whose memory isn't an array's, gave memory of fewer bytes than the table for
    /// its copy, and isn't advanced.
    /// </exception>
    public int Finish(int fields, TableLayout layout, int length)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan((uint)length, (uint)_room, nameof(length));
        if (_pooled)
        {
            return FinishPooled(fields, layout, length);
        }

        TableScratch.WriteHeader(_bytes, _start, fields, layout, length);
        _bufferWriter!.Advance(length);

        return length;
    }

    /// <summary>
    /// Finishes a table of <paramref name="length"/> bytes in the shared pool's bytes, as
    /// <see cref="Finish(int, TableLayout, int)"/> does, by copying it into memory that the buffer
    /// writer gives for it, and gives the bytes back, whether it's finished or rejected
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private int FinishPooled(int fields, TableLayout layout, int length)
    {
        var bufferWriter = _bufferWriter!;
        try
        {
            TableScratch.WriteHeader(_bytes, 0, fields, layout, length);

            var memory = bufferWriter.GetSpan(length);
            if (memory.Length < length)
            {
                ThrowTooLittle(memory.Length, length);
            }

            _bytes.AsSpan(0, length).CopyTo(memory);
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(_bytes!);
        }

        bufferWriter.Advance(length);
        return length;
    }

    /// <summary>
    /// Throws the error of a buffer writer that gave memory of <paramref name="given"/> bytes when it
    /// was asked for <paramref name="asked"/>, which names it as <paramref name="parameter"/>
    /// </summary>
    [DoesNotReturn]
    private static void ThrowTooLittle(int given, int asked, string parameter = "bufferWriter") =>
        throw new ArgumentException(
            $"The buffer writer gave {given} bytes, fewer than the {asked} that it was asked for",
            parameter
        );

    /// <summary>Throws the error of a header and offsets longer than the table's <paramref name="room"/></summary>
    [DoesNotReturn]
    private static void ThrowNotAsSized(int room) => throw BuildException.NotAsSized(0, room);
}
