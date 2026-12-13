using System;
using System.Buffers;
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
/// of each string, as a scratch is. A field that ends past that room throws a
/// <see cref="BuildException"/> of kind <see cref="BuildErrorKind.NotAsSized"/>, and never writes past it.
/// </para>
/// <para>
/// The room is the most that the table can take, 3 bytes for each UTF-16 code unit of its strings, so a
/// table of strings of ASCII asks the buffer writer for about 3 times its length, which a buffer writer
/// that grows, such as an <see cref="ArrayBufferWriter{T}"/>, grows by, and then advances by its length.
/// Memory that isn't an array's, such as native memory, is written into an array of
/// <see cref="ArrayPool{T}.Shared"/>, from which the table is copied into the buffer writer.
/// </para>
/// <para>
/// The buffer writer isn't advanced until the table is finished, so a table whose field throws, or that's
/// too long for its offset type, leaves it as it was, but for its memory after what it holds. Nothing
/// else may write into the buffer writer while the table is written. The default value has no bytes,
/// and finishing it throws.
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
            throw new ArgumentException(
                $"The buffer writer gave {memory.Length} bytes, fewer than the room of {room} that it was asked for",
                nameof(bufferWriter)
            );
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
    /// than <see cref="MaxRoom"/>, and returns its length.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="bufferWriter"/> is null.</exception>
    public static int Write(IBufferWriter<byte> bufferWriter, ReadOnlySpan<byte> table)
    {
        ArgumentNullException.ThrowIfNull(bufferWriter);
        bufferWriter.Write(table);

        return table.Length;
    }

    /// <summary>
    /// Returns a writer of a table of <paramref name="fields"/> fields in <paramref name="layout"/>,
    /// which writes it forward, as a scratch's <see cref="TableScratch.CreateWriter"/> does, within the
    /// table's room, and whose header <see cref="Finish(in TableWriter, int, TableLayout)"/> writes. Its
    /// <see cref="TableWriter.Bytes"/> and <see cref="TableWriter.ByteLength"/> aren't of the table, and
    /// throw.
    /// </summary>
    /// <exception cref="BuildException">
    /// The layout's version doesn't fit in its offset type or the header alone is too long for it, as
    /// <see cref="TableSizer"/> rejects them.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="fields"/> is negative.</exception>
    public TableWriter CreateWriter(int fields, TableLayout layout)
    {
        var header = TableLayout.HeaderLength(fields, layout);
        return TableWriter.Forward(_bytes ?? [], _start, _room, header, layout);
    }

    /// <summary>
    /// Encodes <paramref name="value"/> at <paramref name="position"/> of the table, as it lies in a
    /// table of <paramref name="offsetType"/>, as a scratch's <see cref="TableScratch.Encode(int, string, OffsetType)"/> does, for
    /// code that lays out a table itself.
    /// </summary>
    /// <returns>Where the string ends, from the table's start.</returns>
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
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="length"/> lies outside the table's room.</exception>
    public int Finish(int fields, TableLayout layout, int length)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan((uint)length, (uint)_room, nameof(length));
        TableScratch.WriteHeader(_bytes, _start, fields, layout, length);

        var bufferWriter = _bufferWriter!;
        if (_pooled)
        {
            CopyPooled(bufferWriter, length);
        }

        bufferWriter.Advance(length);
        return length;
    }

    /// <summary>Copies the table of <paramref name="length"/> bytes from the pool's bytes into memory of the buffer writer, and gives the bytes back</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private void CopyPooled(IBufferWriter<byte> bufferWriter, int length)
    {
        _bytes.AsSpan(0, length).CopyTo(bufferWriter.GetSpan(length));
        ArrayPool<byte>.Shared.Return(_bytes!);
    }
}
