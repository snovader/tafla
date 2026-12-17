using System;
using System.Buffers;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text.Unicode;

namespace Tafla;

/// <summary>
/// A table that a <see cref="TableWriter"/> writes forward into the memory that an
/// <see cref="IBufferWriter{T}"/> of bytes gives, field by field, without a <see cref="TableSizer"/>:
/// the memory has room for the most bytes that the table can take, so each string is encoded once,
/// straight into it, and the table's length is known once it's written. <see cref="Finish(in TableWriter, int, TableLayout)"/> then writes the
/// header and advances the buffer writer past the table, whose bytes are the buffer writer's.
/// </summary>
/// <remarks>
/// <para>
/// It's for the code that tafla-gen generates, whose <c>SerializeTo()</c> writes a message into a
/// caller's buffer writer. Its calls follow from a schema, so the table doesn't check them again: it's
/// taken with the table's room, the most bytes that the table can take, from the lengths of its fields
/// alone: its header and offsets, the padding of its arrays and nested tables, and the
/// <see cref="StringScratch.Room(string, OffsetType)"/> of each string, its count and 3 bytes for each
/// UTF-16 code unit. A header and offsets that the room doesn't hold, and a field that
/// ends past it, throw a <see cref="BuildException"/> of kind <see cref="BuildErrorKind.NotAsSized"/>
/// before they're written. A field index outside the table, which the writer doesn't check, as a
/// sizer's doesn't, writes an offset outside the table's header, and may write it outside the room,
/// over bytes that the buffer writer held before the table or memory after the room, though never
/// outside the array that the table is written into.
/// </para>
/// <para>
/// The room is the most that the table can take, 3 bytes for each UTF-16 code unit of its strings, so a
/// table of strings of ASCII asks the buffer writer for about 3 times its length, in one block, which a
/// buffer writer that grows, such as an <see cref="ArrayBufferWriter{T}"/>, grows by, and then advances
/// by its length. A <c>PipeWriter</c> of the default options gives it from the block that it's
/// writing into only when the block has that many bytes left, and otherwise rents a block of the room
/// of <see cref="MemoryPool{T}.Shared"/>, rounded up to a power of 2, so that each table of 16 strings of
/// 1,024 chars of ASCII, of 16,512 bytes, takes a block of 64 KiB until the pipe's reader takes it. The
/// C# README compares the memory that buffer writers hold.
/// </para>
/// <para>
/// A buffer writer that can't give the room, such as one of a fixed buffer that's nearly full, throws as
/// its <see cref="IBufferWriter{T}.GetMemory"/> does when it can't give the size asked for, an
/// <see cref="OutOfMemoryException"/> for a <c>PipeWriter</c> or an exception of its own, even
/// for a table that its memory would hold. The table throws an <see cref="ArgumentException"/> only for a
/// buffer writer that returns fewer bytes than it was asked for, which <see cref="IBufferWriter{T}"/>
/// doesn't allow.
/// </para>
/// <para>
/// Memory that isn't an array's, such as native memory, is written into an array of
/// <see cref="ArrayPool{T}.Shared"/>, from which <c>Finish()</c> asks the buffer writer for memory of
/// the table's length, a second time, copies the table into it, and gives the array back, whether
/// the table is finished or rejected as too long. A table that isn't finished, as when a field
/// throws, leaves the array to the collector, which the pool allows. The table is a value, and its
/// copies share the array: finishing it again, or a copy of it, throws an
/// <see cref="InvalidOperationException"/>, so that the array is given back once. Finish a table once
/// in any memory: in an array's, a table finished again would advance the buffer writer again.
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
/// var room =
///     3 * sizeof(uint)
///     + sizeof(double)
///     + StringScratch.Room(name, OffsetType.UInt32)
///     + StringScratch.Room(city, OffsetType.UInt32);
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

    /// <summary>
    /// The shared pool's bytes, until they're given back, when the table is copied from them into the
    /// buffer writer, or null when they're the buffer writer's
    /// </summary>
    private readonly Rented? _rented;

    private BufferWriterTable(IBufferWriter<byte> bufferWriter, byte[] bytes, int start, int room, Rented? rented)
    {
        _bufferWriter = bufferWriter;
        _bytes = bytes;
        _start = start;
        _room = room;
        _rented = rented;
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
    /// <exception cref="ArgumentException">
    /// The buffer writer returned memory of fewer bytes than the room, which <see cref="IBufferWriter{T}"/>
    /// doesn't allow. A buffer writer that can't give the room throws an exception of its own.
    /// </exception>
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
            return new BufferWriterTable(bufferWriter, segment.Array!, segment.Offset, (int)room, rented: null);
        }

        return Pooled(bufferWriter, (int)room);
    }

    /// <summary>
    /// Writes <paramref name="table"/>, a table written into new bytes, into
    /// <paramref name="bufferWriter"/>, as code that tafla-gen generates writes one whose room is more
    /// than <see cref="MaxRoom"/>, and returns its length. It asks the buffer writer for memory of the
    /// table's length once, and advances it once.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="bufferWriter"/> is null.</exception>
    /// <exception cref="ArgumentException">
    /// The buffer writer returned memory of fewer bytes than the table, which
    /// <see cref="IBufferWriter{T}"/> doesn't allow, and which leaves it as it was. A buffer writer that
    /// can't give that many throws an exception of its own.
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
    /// which writes it forward, as a sizer's writer does, within the table's room rather than its
    /// length, which is known once its fields are written, and whose header <see cref="Finish(in TableWriter, int, TableLayout)"/> writes. The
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
            ThrowNotAsSized(0, _room);
        }

        return TableWriter.Forward(_bytes ?? [], _start, _room, header, layout);
    }

    /// <summary>
    /// Encodes <paramref name="value"/> at <paramref name="position"/> of the table, as it lies in a
    /// table of <paramref name="offsetType"/>: its count and then its UTF-8, with each lone surrogate as
    /// U+FFFD, as <see cref="TableBuilder.SetString"/> writes it, for code that lays out a table itself.
    /// </summary>
    /// <returns>Where the string ends, from the table's start.</returns>
    /// <exception cref="BuildException">
    /// The string ends past the table's room, of kind <see cref="BuildErrorKind.NotAsSized"/>, as when
    /// the room counted another string or none, which wrote <paramref name="position"/> bytes of the room.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="offsetType"/> isn't one of the offset types, or the count lies outside the
    /// table's room, as at a negative position, before anything is written.
    /// </exception>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public int Encode(int position, string value, OffsetType offsetType)
    {
        // Another byte would have a width of 0, which the check of the count's position passes, and
        // a slot of 4 bytes, which would lie past the room
        if (!OffsetTypeExtensions.IsDefined(offsetType))
        {
            ThrowNotAnOffsetType(offsetType);
        }

        var width = offsetType.Size;

        // A count outside the room would write over bytes that the buffer writer held before the table,
        // or past the memory that it gave
        if ((uint)position > (long)_room - width)
        {
            ThrowOutsideRoom(position, nameof(position));
        }

        // A room of 3 bytes a code unit, as StringScratch.Room() counts it, holds the UTF-8 of any
        // string of its length. A count that its slot can't hold is of a string too long for the
        // table, which Finish() rejects.
        var status = Utf8.FromUtf16(value, Bytes[(position + width)..], out _, out int count);
        if (status != OperationStatus.Done)
        {
            ThrowNotAsSized(position, _room);
        }

        TableWriter.WriteSlot(_bytes, _start + position, (uint)count, offsetType);

        return position + width + count;
    }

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
    /// The layout's version doesn't fit in its offset type, as <see cref="CreateWriter"/> rejects it,
    /// before anything is written, or the table is longer than its offset type addresses, which names
    /// its last field, as <see cref="TableSizer"/> rejects it, and the buffer writer isn't advanced.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="length"/> lies outside the table's room, or is shorter than the header and
    /// offsets of <paramref name="fields"/> fields in <paramref name="layout"/>, or
    /// <paramref name="fields"/> is negative, before anything is written.
    /// </exception>
    /// <exception cref="ArgumentException">
    /// The buffer writer, whose memory isn't an array's, returned memory of fewer bytes than the table
    /// for its copy, which <see cref="IBufferWriter{T}"/> doesn't allow, and isn't advanced.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The buffer writer's memory isn't an array's, and the table, or a copy of it, was finished
    /// already, or rejected, which gave the shared pool's bytes back.
    /// </exception>
    public int Finish(int fields, TableLayout layout, int length)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan((uint)length, (uint)_room, nameof(length));
        ArgumentOutOfRangeException.ThrowIfNegative(fields);
        TableLayout.CheckVersion(layout);

        // The header is written within the length, so that it never lies past the memory that the
        // buffer writer gave. TableLayout.HeaderLength() would check it too, but as a call that the
        // JIT doesn't inline here, where a static readonly layout folds the check to constants.
        // A header too long for its offset type needs a length too long for it, which Check() rejects.
        if (((long)layout.HeaderSlots + fields) * layout.OffsetSize > length)
        {
            ThrowShorterThanHeader(length, nameof(length));
        }
        if (_rented != null)
        {
            return FinishPooled(fields, layout, length);
        }

        Check(fields, layout, length);
        TableWriter.WriteHeader(_bytes, _start, length, layout);
        _bufferWriter!.Advance(length);

        return length;
    }

    /// <summary>
    /// Finishes a table of <paramref name="length"/> bytes in the shared pool's bytes, as
    /// <see cref="Finish(int, TableLayout, int)"/> does, by copying it into memory that the buffer
    /// writer gives for it, and gives the bytes back, whether it's finished or rejected, once
    /// </summary>
    /// <exception cref="InvalidOperationException">The table, or a copy of it, was finished already.</exception>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private int FinishPooled(int fields, TableLayout layout, int length)
    {
        var bytes = _rented!.Bytes ?? throw new InvalidOperationException("The table was finished already, as it or a copy of it");
        _rented.Bytes = null;

        var bufferWriter = _bufferWriter!;
        try
        {
            Check(fields, layout, length);
            TableWriter.WriteHeader(bytes, 0, length, layout);

            var memory = bufferWriter.GetSpan(length);
            if (memory.Length < length)
            {
                ThrowTooLittle(memory.Length, length);
            }

            bytes.AsSpan(0, length).CopyTo(memory);
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(bytes);
        }

        bufferWriter.Advance(length);
        return length;
    }

    /// <summary>
    /// Rejects a table of <paramref name="fields"/> fields in <paramref name="layout"/> and
    /// <paramref name="length"/> bytes if it's too long for its offset type, as <see cref="TableSizer"/>
    /// does, which names its last field
    /// </summary>
    private static void Check(int fields, TableLayout layout, int length)
    {
        if (length > layout.MaxLength)
        {
            throw BuildException.TooLong(Math.Max(fields - 1, 0), length, layout.OffsetType);
        }
    }

    /// <summary>
    /// Returns a table that's written into an array of the shared pool of <paramref name="room"/> bytes
    /// or more, for a buffer writer whose memory isn't an array's
    /// </summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static BufferWriterTable Pooled(IBufferWriter<byte> bufferWriter, int room)
    {
        var bytes = ArrayPool<byte>.Shared.Rent(room);
        return new BufferWriterTable(bufferWriter, bytes, 0, room, new Rented { Bytes = bytes });
    }

    /// <summary>
    /// The shared pool's bytes that a table is written into, which every copy of the table shares, so
    /// that it gives them back once
    /// </summary>
    private sealed class Rented
    {
        /// <summary>The bytes, until a table finishes and gives them back</summary>
        public byte[]? Bytes { get; set; }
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

    /// <summary>Throws the error of a string's count at <paramref name="position"/>, outside the table's room</summary>
    [DoesNotReturn]
    private static void ThrowOutsideRoom(int position, string parameter) =>
        throw new ArgumentOutOfRangeException(parameter, position, "The string's count lies outside the table's room");

    /// <summary>Throws the error of a value that isn't one of the offset types</summary>
    [DoesNotReturn]
    private static void ThrowNotAnOffsetType(OffsetType offsetType) =>
        throw new ArgumentOutOfRangeException(nameof(offsetType), offsetType, "Not an offset type");

    /// <summary>Throws the error of a table's <paramref name="length"/> that's shorter than its header and offsets</summary>
    [DoesNotReturn]
    private static void ThrowShorterThanHeader(int length, string parameter) =>
        throw new ArgumentOutOfRangeException(parameter, length, "The table's length is shorter than its header and offsets");

    /// <summary>Throws the error of a field that ends past the table's <paramref name="room"/>, after <paramref name="written"/> bytes</summary>
    [DoesNotReturn]
    private static void ThrowNotAsSized(int written, int room) => throw BuildException.NotAsSized(written, room);
}
