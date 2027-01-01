using System;
using System.Buffers.Binary;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Text;

namespace Tafla;

/// <summary>
/// Writes a table forward, field by field, into new bytes of exactly its length, which a
/// <see cref="TableSizer"/> counted, or into the start of bytes that the caller gives
/// <see cref="TableSizer.CreateWriter(byte[])"/>. It comes from the sizer, and takes the fields that
/// the sizer added, in the same order, each with its index in its table. A writer of a
/// <see cref="BufferWriterTable"/>, from <see cref="BufferWriterTable.CreateWriter"/>, writes the
/// fields within the table's room instead, without a sizer.
/// </summary>
/// <remarks>
/// <para>
/// Each field's offset is written as the writer reaches the field. A nested table follows its
/// parent's <see cref="SetTable"/>, between <see cref="StartTable(int)"/> and <see cref="EndTable"/>; the
/// items of a vector follow its <see cref="SetVector"/> the same way, each followed by
/// <see cref="SetItemEnd"/>, which writes where it ends, or for an aligned vector, its
/// <see cref="SetVectorAligned"/> and <see cref="SetItemEndAligned"/>. Arrays and nested tables are padded as the
/// sizer and <see cref="TableBuilder"/> pad them, so that each field lands where they counted it, and
/// the table's bytes are those that a builder of the same fields writes. The writer writes every
/// byte of the table, its padding's zeros too, so the bytes that it's given needn't be zero. Values
/// convert to their field's type as <see cref="TableBuilder"/>'s do.
/// </para>
/// <para>
/// It's the target of code whose calls follow from a schema, such as the code that tafla-gen
/// generates, so it doesn't check them again: fields are set in index order, each once, as the sizer
/// added them, and each vector item is followed by its <see cref="SetItemEnd"/> unless the whole
/// vector was reserved with <see cref="ReserveFixedVector"/>. A field index
/// outside its table, or an item outside its vector, writes an offset or end over another slot or
/// field, so the table's bytes are undefined, though never outside the writer's bytes. Hand-written
/// tables use <see cref="TableBuilder"/>, which checks every field.
/// </para>
/// <para>
/// Fields that differ from those that the sizer added, in their lengths or number, such as values
/// that changed in between, never write past the table, even in bytes longer than it: a field that
/// would end past it throws a <see cref="BuildException"/> of kind
/// <see cref="BuildErrorKind.NotAsSized"/>, after which the writer mustn't be used, and
/// <see cref="Bytes"/> and <see cref="ByteLength"/> throw the same for fields that didn't fill it.
/// </para>
/// <para>
/// A writer is a mutable struct, so that writing a table allocates only its bytes. Use it as a local,
/// or pass it by <c>ref</c>: a copy writes on its own.
/// </para>
/// </remarks>
public struct TableWriter
{
    private readonly byte[]? _bytes;

    /// <summary>The table's length, from the start of the bytes</summary>
    private readonly int _length;

    private OffsetType _offsetType;

    /// <summary>The root's start in the bytes: 0, but for a table written forward into bytes that hold others before it</summary>
    private readonly int _start;

    /// <summary>The position of the root's first offset, after its header slots</summary>
    private readonly int _rootSlots;

    /// <summary>Where the next field goes</summary>
    private int _position;

    /// <summary>The start of the table being written, which its offsets count from: the root's start, for the root</summary>
    private int _table;

    /// <summary>The position of that table's first offset</summary>
    private int _slots;

    /// <summary>
    /// Writes the header of a table of <paramref name="fields"/> fields and <paramref name="length"/>
    /// bytes into the start of <paramref name="bytes"/>, which are at least that long, as the sizer
    /// checked them and the header
    /// </summary>
    internal TableWriter(byte[] bytes, int length, int fields, TableLayout layout)
        : this(bytes, layout, start: 0, length, header: layout.HeaderSize + fields * layout.OffsetSize)
    {
        WriteHeader(bytes, 0, length, layout);
    }

    /// <summary>
    /// A writer of a table of <paramref name="length"/> bytes in <paramref name="layout"/> into
    /// <paramref name="bytes"/> from <paramref name="start"/>, whose first field goes
    /// <paramref name="header"/> bytes after it, after the header and the offsets
    /// </summary>
    private TableWriter(byte[] bytes, TableLayout layout, int start, int length, int header)
    {
        _bytes = bytes;
        _start = start;
        _length = start + length;
        _offsetType = layout.OffsetType;
        _table = start;
        _rootSlots = start + layout.HeaderSize;
        _slots = _rootSlots;
        _position = start + header;
    }

    /// <summary>
    /// Returns a writer of a table whose header and offsets, <paramref name="header"/> bytes in
    /// <paramref name="layout"/>, lie in <paramref name="bytes"/> from <paramref name="start"/>, after
    /// which it writes the fields forward within the <paramref name="room"/> bytes from
    /// <paramref name="start"/>, leaving the header to the <see cref="BufferWriterTable"/> that
    /// finishes the table
    /// </summary>
    internal static TableWriter Forward(byte[] bytes, int start, int room, int header, TableLayout layout) =>
        new(bytes, layout, start, room, header);

    /// <summary>The bytes written from the root's start, which are the table's length once every field is written</summary>
    internal readonly int Position => _position - _start;

    /// <summary>
    /// Returns new bytes for a table of <paramref name="fields"/> fields in <paramref name="layout"/>,
    /// of <paramref name="length"/> bytes, with its header written, the layout's version included when
    /// it has one, for the caller to write every other byte itself, each field's offset and the field,
    /// at positions that it works out, without a sizer and a writer.
    /// </summary>
    /// <remarks>
    /// It's for the code that tafla-gen generates, as Rust's <c>table_bytes()</c> and Go's
    /// <c>AppendTable()</c> are, which writes a message this way when its fields' sizes are all fixed
    /// but for a string after them, so that only the string can make it too long, in two thirds of the
    /// time that a sizer and a writer take.
    /// </remarks>
    /// <exception cref="BuildException">
    /// The layout's version doesn't fit in its offset type or the header alone is too long for it, as
    /// <see cref="TableSizer"/> rejects them, or the table is, which names its last field, before
    /// anything is allocated.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="fields"/> is negative, or <paramref name="length"/> is shorter than the header
    /// and the offsets.
    /// </exception>
    public static byte[] CreateTableBytes(int fields, TableLayout layout, long length)
    {
        var header = TableLayout.HeaderLength(fields, layout);
        ArgumentOutOfRangeException.ThrowIfLessThan(length, header);
        if (length > layout.MaxLength)
        {
            throw BuildException.TooLong(Math.Max(fields - 1, 0), length, layout.OffsetType);
        }

        var bytes = new byte[length];
        WriteHeader(bytes, 0, (int)length, layout);

        return bytes;
    }

    /// <summary>Writes the header of a table of <paramref name="length"/> bytes in <paramref name="layout"/> at <paramref name="start"/>: its length when it's sized, and then its version when it's versioned</summary>
    internal static void WriteHeader(byte[]? bytes, int start, int length, TableLayout layout)
    {
        var slot = start;
        if (layout.Sized)
        {
            WriteSlot(bytes, slot, (uint)length, layout.OffsetType);
            slot += layout.OffsetSize;
        }

        if (layout.Version is { } version)
        {
            WriteSlot(bytes, slot, version, layout.OffsetType);
        }
    }

    /// <summary>
    /// The bytes that the table is written into, rather than a copy: the new bytes of
    /// <see cref="TableSizer.CreateWriter()"/>, which hold exactly the table, or those given to
    /// <see cref="TableSizer.CreateWriter(byte[])"/>, whose first <see cref="ByteLength"/> bytes hold it.
    /// </summary>
    /// <exception cref="BuildException">
    /// The fields didn't fill the table, as when they differ from those that the sizer counted.
    /// </exception>
    public readonly byte[] Bytes
    {
        get
        {
            CheckFilled();
            return _bytes ?? [];
        }
    }

    /// <summary>
    /// The table's length, the number of bytes from the start of <see cref="Bytes"/> that hold it, or
    /// of a writer of a <see cref="BufferWriterTable"/>, the length of its room.
    /// </summary>
    /// <exception cref="BuildException">
    /// The fields didn't fill the table, as when they differ from those that the sizer counted.
    /// </exception>
    public readonly int ByteLength
    {
        get
        {
            CheckFilled();
            return _length - _start;
        }
    }

    /// <summary>The offset size, the width of offsets, counts, item ends and header slots</summary>
    private readonly int Width => _offsetType.Size;

    /// <summary>The offset type of the table's offsets, counts, item ends and header slots, which a <see cref="StringCursor"/> reads its vectors' by</summary>
    internal readonly OffsetType OffsetType => _offsetType;

    /// <summary>
    /// Starts the fields of a nested table or vector item of <paramref name="fields"/> fields, after
    /// its parent's <see cref="SetTable"/> or <see cref="SetVector"/>. The table has the offset type
    /// of its parent.
    /// </summary>
    /// <returns>The parent table, which <see cref="EndTable"/> takes back.</returns>
    /// <exception cref="BuildException">The nested table's offsets end past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="fields"/> is negative.</exception>
    public WriterParent StartTable(int fields)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(fields);

        var parent = new WriterParent(_table);
        var start = _position;
        Reserve(0, (long)fields * Width);
        _table = start;
        _slots = start;

        return parent;
    }

    /// <summary>
    /// Starts the fields of a nested table or vector item as <see cref="StartTable(int)"/> does, for a
    /// table with an offset type of its own: its offsets, counts, lengths and item ends are of
    /// <paramref name="offsetType"/> until <see cref="EndTable"/>, which returns to its parent's.
    /// The parent's <see cref="SetTable"/>, <see cref="SetVector"/> and <see cref="SetItemEnd"/>
    /// around it write in the parent's offset type.
    /// </summary>
    /// <remarks>
    /// The writer doesn't check the table's length against <paramref name="offsetType"/>: its sizer
    /// does. That's a <see cref="TableSizer"/> of the table's own, in a headerless layout of that
    /// offset type, whose <see cref="TableSizer.GetByteLength"/> throws for a table that's too long,
    /// and which the parent's sizer adds with <see cref="TableSizer.AddTableBytes"/>. A writer of a
    /// <see cref="BufferWriterTable"/> has no sizer, so its caller keeps the table's room within what
    /// the offset type addresses.
    /// </remarks>
    /// <returns>The parent table, which <see cref="EndTable"/> takes back.</returns>
    /// <exception cref="BuildException">The nested table's offsets end past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="fields"/> is negative, or <paramref name="offsetType"/> isn't one of the offset types.
    /// </exception>
    public WriterParent StartTable(int fields, OffsetType offsetType)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(fields);
        if (!OffsetTypeExtensions.IsDefined(offsetType))
        {
            OffsetTypeExtensions.ThrowNotDefined(offsetType, nameof(offsetType));
        }

        var parent = new WriterParent(_table, _offsetType);
        var start = _position;
        Reserve(0, (long)fields * offsetType.Size);
        _table = start;
        _slots = start;
        _offsetType = offsetType;

        return parent;
    }

    /// <summary>
    /// Ends the fields of the table that <see cref="StartTable(int)"/> or
    /// <see cref="StartTable(int, OffsetType)"/> started, and returns to its parent's offset type.
    /// </summary>
    public void EndTable(WriterParent parent)
    {
        var table = parent.Table;
        _table = table;

        // Only the root starts at _start, and only its offsets follow a header
        _slots = table == _start ? _rootSlots : table;

        // Only a table that was started with an offset type returns to its parent's. Storing the
        // offset type after every table, though it's the same, would keep the JIT from taking it as
        // the constant that it is in a loop that writes the items of a vector, where it then chooses
        // the width of every offset, count and end as it writes them
        if (parent.ChangesOffsetType)
        {
            _offsetType = parent.OffsetType;
        }
    }

    // Scalars aren't aligned, so they need no padding

    /// <summary>Writes field <paramref name="index"/>, an <c>int8</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt8(int index, sbyte value) => StartField(index, 0, sizeof(sbyte))[0] = (byte)value;

    /// <summary>Writes field <paramref name="index"/>, a <c>uint8</c>, which is also how a <c>bool</c> is written, as 0 or 1.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt8(int index, byte value) => StartField(index, 0, sizeof(byte))[0] = value;

    /// <summary>Writes field <paramref name="index"/>, an <c>int16</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt16(int index, short value) =>
        BinaryPrimitives.WriteInt16LittleEndian(StartField(index, 0, sizeof(short)), value);

    /// <summary>Writes field <paramref name="index"/>, a <c>uint16</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt16(int index, ushort value) =>
        BinaryPrimitives.WriteUInt16LittleEndian(StartField(index, 0, sizeof(ushort)), value);

    /// <summary>Writes field <paramref name="index"/>, an <c>int32</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt32(int index, int value) =>
        BinaryPrimitives.WriteInt32LittleEndian(StartField(index, 0, sizeof(int)), value);

    /// <summary>Writes field <paramref name="index"/>, a <c>uint32</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt32(int index, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(StartField(index, 0, sizeof(uint)), value);

    /// <summary>Writes field <paramref name="index"/>, an <c>int64</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt64(int index, long value) =>
        BinaryPrimitives.WriteInt64LittleEndian(StartField(index, 0, sizeof(long)), value);

    /// <summary>Writes field <paramref name="index"/>, a <c>uint64</c>.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt64(int index, ulong value) =>
        BinaryPrimitives.WriteUInt64LittleEndian(StartField(index, 0, sizeof(ulong)), value);

    /// <summary>
    /// Writes field <paramref name="index"/>, a <c>float16</c>, as the bits of <paramref name="value"/>,
    /// a NaN's payload too.
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetFloat16(int index, Half value) =>
        BinaryPrimitives.WriteHalfLittleEndian(StartField(index, 0, sizeof(ushort)), value);

    /// <summary>
    /// Writes field <paramref name="index"/>, a <c>float16</c>, of <paramref name="value"/> rounded to
    /// one as <see cref="TableBuilder.SetFloat16(float)"/> rounds it, with a NaN as the quiet NaN.
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    // Preferred over the Half overload for an argument that converts to both, such as an integer or
    // an empty collection expression, which C# would otherwise find ambiguous
    [OverloadResolutionPriority(1)]
    public void SetFloat16(int index, float value) => SetFloat16(index, Float16.Round(value));

    /// <summary>Writes field <paramref name="index"/>, a <c>float32</c>, with all its bits, a NaN's payload too.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetFloat32(int index, float value) =>
        BinaryPrimitives.WriteSingleLittleEndian(StartField(index, 0, sizeof(float)), value);

    /// <summary>Writes field <paramref name="index"/>, a <c>float64</c>, with all its bits, a NaN's payload too.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetFloat64(int index, double value) =>
        BinaryPrimitives.WriteDoubleLittleEndian(StartField(index, 0, sizeof(double)), value);

    // The array setters write the count and then the elements, padded so that the elements start at
    // a multiple of their size from the start of the table, and copied in bulk

    /// <summary>Writes field <paramref name="index"/>, an array of <c>int8</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt8Array(int index, ReadOnlySpan<sbyte> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>uint8</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt8Array(int index, ReadOnlySpan<byte> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>int16</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt16Array(int index, ReadOnlySpan<short> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>uint16</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt16Array(int index, ReadOnlySpan<ushort> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>int32</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt32Array(int index, ReadOnlySpan<int> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>uint32</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt32Array(int index, ReadOnlySpan<uint> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>int64</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetInt64Array(int index, ReadOnlySpan<long> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>uint64</c>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetUInt64Array(int index, ReadOnlySpan<ulong> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>float16</c>s, of the bits of the <see cref="Half"/>s.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetFloat16Array(int index, ReadOnlySpan<Half> values) => SetArray(index, values);

    /// <summary>
    /// Writes field <paramref name="index"/>, an array of <c>float16</c>s, of the floats rounded to
    /// float16s as <see cref="TableBuilder.SetFloat16(float)"/> rounds a value.
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    // Preferred over the Half overload for an argument that converts to both, such as an integer or
    // an empty collection expression, which C# would otherwise find ambiguous
    [OverloadResolutionPriority(1)]
    public void SetFloat16Array(int index, ReadOnlySpan<float> values) =>
        Elements.WriteFloat16s(values, StartCounted(index, values.Length, sizeof(ushort), sizeof(ushort)));

    /// <summary>Writes field <paramref name="index"/>, an array of <c>float32</c>s, with all their bits.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetFloat32Array(int index, ReadOnlySpan<float> values) => SetArray(index, values);

    /// <summary>Writes field <paramref name="index"/>, an array of <c>float64</c>s, with all their bits.</summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetFloat64Array(int index, ReadOnlySpan<double> values) => SetArray(index, values);

    /// <summary>
    /// Writes field <paramref name="index"/>, an array of bools, as a <c>uint8</c> array, 1 for each
    /// true value and 0 for each false one.
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetBoolArray(int index, ReadOnlySpan<bool> values) =>
        Elements.WriteBools(values, StartCounted(index, values.Length, sizeof(byte), sizeof(byte)));

    /// <summary>
    /// Writes field <paramref name="index"/>, a string, of the string's UTF-8, encoded straight into
    /// the table, with each lone surrogate as U+FFFD, as <see cref="TableBuilder.SetString"/> writes it.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="value"/> is null.</exception>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetString(int index, string value)
    {
        ArgumentNullException.ThrowIfNull(value);

        var width = Width;
        var start = _position;

        // The string is encoded into the rest of the table, rather than of the bytes, and its count, as
        // well as its bytes, may end past it. Compared unsigned, as the slice compares it, so that the
        // JIT drops the slice's check.
        var table = _bytes.AsSpan(0, _length);
        if ((uint)(start + width) > (uint)table.Length)
        {
            ThrowNotAsSized(start - _start, _length - _start);
        }

        if (!Encoding.UTF8.TryGetBytes(value, table[(start + width)..], out var count))
        {
            ThrowNotAsSized(start - _start, _length - _start);
        }

        WriteOffset(index, start);
        WriteSlot(start, (uint)count);
        _position = start + width + count;
    }

    /// <summary>
    /// Writes fields <paramref name="index"/> to <paramref name="index"/> + <paramref name="count"/>
    /// - 1, strings that follow one another, from <paramref name="strings"/>, which a
    /// <see cref="StringScratch"/> encoded as they lie in the table, each string's count and then its
    /// UTF-8: one copy of them all, and then each field's offset, which the count of the string
    /// before it leads to. The sizer added them with <see cref="TableSizer.AddEncodedStrings"/>.
    /// </summary>
    /// <remarks>
    /// It's for the code that tafla-gen generates, which encodes a message's strings once, and it
    /// doesn't check the strings: bytes that aren't <paramref name="count"/> strings of the table's
    /// offset type, such as those of fewer strings, write offsets that lead elsewhere in the table,
    /// so the table's bytes are undefined, though never outside the writer's bytes.
    /// </remarks>
    /// <exception cref="BuildException">The strings end past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException">An offset or a string's count lies outside the bytes.</exception>
    public void SetEncodedStrings(int index, int count, ReadOnlySpan<byte> strings)
    {
        var position = _position;
        strings.CopyTo(Reserve(0, strings.Length));

        var width = Width;
        var slot = _slots + index * width;
        if (_offsetType == OffsetType.UInt32)
        {
            // The offset type of most tables, whose slots are written and read without a switch.
            // Tables of uint8 and uint16 offsets share the loop after it, which chooses the width at
            // each slot: a loop for each of them would add its IL to this method, which tables of
            // uint32 offsets call too, to save a predicted branch a string
            var bytes = _bytes.AsSpan();
            for (var field = 0; field < count; field++)
            {
                BinaryPrimitives.WriteUInt32LittleEndian(bytes[slot..], (uint)(position - _table));
                slot += sizeof(uint);
                position += sizeof(uint) + (int)BinaryPrimitives.ReadUInt32LittleEndian(bytes[position..]);
            }

            return;
        }

        for (var field = 0; field < count; field++)
        {
            WriteSlot(slot, (uint)(position - _table));
            slot += width;
            position += width + ReadSlot(position);
        }
    }

    /// <summary>
    /// Writes field <paramref name="index"/>, a vector of strings: its count, the end of each string,
    /// counted from the vector's position, and then each string's UTF-8, encoded straight into the
    /// table, one after another, with each lone surrogate as U+FFFD, as
    /// <see cref="TableBuilder.SetStringVector"/> writes it.
    /// </summary>
    /// <remarks>
    /// A string's UTF-8 length is known once it's written, so strings longer than those sized throw
    /// once the first that doesn't fit is reached, having written those before it, and their ends,
    /// after the writer's position, but not the field's offset.
    /// </remarks>
    /// <exception cref="ArgumentNullException">A string is null.</exception>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetStringVector(int index, ReadOnlySpan<string> values)
    {
        var width = Width;
        var vector = _position;

        // The strings are encoded into the rest of the table, after the count and the ends
        var table = _bytes.AsSpan(0, _length);
        long stringsStart = vector + (values.Length + 1L) * width;
        if (stringsStart > table.Length)
        {
            ThrowNotAsSized(vector - _start, _length - _start);
        }

        var end = (int)stringsStart;
        for (var item = 0; item < values.Length; item++)
        {
            var value = values[item];
            ArgumentNullException.ThrowIfNull(value, nameof(values));
            if (!Encoding.UTF8.TryGetBytes(value, table[end..], out var count))
            {
                ThrowNotAsSized(vector - _start, _length - _start);
            }

            end += count;
            WriteSlot(vector + (item + 1) * width, (uint)(end - vector));
        }

        WriteOffset(index, vector);
        WriteSlot(vector, (uint)values.Length);
        _position = end;
    }

    /// <summary>
    /// Writes field <paramref name="index"/> as absent: an offset of 0 and no value, which a reader finds
    /// by comparing the field's offset, from <see cref="TableReader.RootOffset"/>, with 0, or one from
    /// <see cref="TableReader.FieldOffset"/> with the nested table's position, before it reads the
    /// field. The sizer adds nothing for it. Only a format whose readers make that check for the field,
    /// such as code generated from a schema that declares it optional, can leave it out.
    /// </summary>
    /// <remarks>It writes the 0, so the bytes that the writer was given needn't be zero there.</remarks>
    /// <exception cref="ArgumentOutOfRangeException">The field's offset lies outside the bytes.</exception>
    public readonly void SetAbsent(int index) => WriteSlot(_slots + index * Width, 0);

    /// <summary>
    /// Writes field <paramref name="index"/>, a struct, from its bytes: its scalars, little-endian, one
    /// after another, which are written as they are, without padding.
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    public void SetStruct(int index, ReadOnlySpan<byte> bytes) => bytes.CopyTo(StartField(index, 0, bytes.Length));

    /// <summary>
    /// Writes field <paramref name="index"/>, a string or a vector of strings that a
    /// <see cref="StringCursor"/> encoded, from its bytes as they lie in the table, without padding.
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    internal void SetEncoded(int index, ReadOnlySpan<byte> bytes) => bytes.CopyTo(StartField(index, 0, bytes.Length));

    /// <summary>
    /// Returns the <paramref name="size"/> bytes of field <paramref name="index"/>, a struct, for the
    /// caller to write every one of them: its scalars, little-endian, one after another.
    /// </summary>
    /// <remarks>The bytes aren't zero in bytes that the writer was given, or that it allocated without zeroing.</remarks>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="size"/> is negative.</exception>
    public Span<byte> ReserveStruct(int index, int size)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(size);
        return StartField(index, 0, size);
    }

    /// <summary>
    /// Writes field <paramref name="index"/>, an array of structs of <paramref name="size"/> bytes
    /// each, from their bytes, one after another, after their count, padded so that they start at a
    /// multiple of <paramref name="alignment"/> from the start of the table, as
    /// <see cref="TableBuilder.SetStructArray"/> writes them.
    /// </summary>
    /// <exception cref="BuildException">
    /// <paramref name="size"/> is 0, the bytes aren't a whole number of structs, or the field ends
    /// past the table.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="size"/> is negative, or <paramref name="alignment"/> isn't 1, 2, 4 or 8.
    /// </exception>
    public void SetStructArray(int index, ReadOnlySpan<byte> bytes, int size, int alignment) =>
        bytes.CopyTo(ReserveStructArray(index, StructCount(bytes.Length, size), size, alignment));

    /// <summary>
    /// Returns the number of structs of <paramref name="size"/> bytes in <paramref name="length"/>
    /// bytes. A size of 0 is a <see cref="BuildException"/>, as bytes that aren't a whole number of
    /// structs are, since no number of empty structs makes up the bytes; a negative size is a
    /// mistake of the caller.
    /// </summary>
    internal static int StructCount(int length, int size)
    {
        if (size < 1 || length % size != 0)
        {
            ThrowStructsError(length, size);
        }

        return length / size;
    }

    [DoesNotReturn]
    private static void ThrowStructsError(int length, int size)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(size);
        throw BuildException.NotWholeStructs(length, size);
    }

    /// <summary>
    /// Returns the bytes of field <paramref name="index"/>, an array of <paramref name="count"/>
    /// structs of <paramref name="size"/> bytes each, after writing their count, padded so that they
    /// start at a multiple of <paramref name="alignment"/> from the start of the table, for the caller
    /// to write every byte of each struct, one after another, as <see cref="SetStructArray"/> copies
    /// them, without collecting them first.
    /// </summary>
    /// <remarks>The bytes aren't zero in bytes that the writer was given, or that it allocated without zeroing.</remarks>
    /// <exception cref="BuildException">The field ends past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="count"/> is negative, <paramref name="size"/> is less than 1, or
    /// <paramref name="alignment"/> isn't 1, 2, 4 or 8.
    /// </exception>
    public Span<byte> ReserveStructArray(int index, int count, int size, int alignment)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(size);
        TableLayout.CheckAlignment(alignment);

        return StartCounted(index, count, size, alignment);
    }

    /// <summary>
    /// Writes the offset of field <paramref name="index"/>, a nested table, padded to start at a
    /// multiple of <paramref name="alignment"/>, as the sizer's <see cref="TableSizer.AddTable"/> padded
    /// it. Its fields then follow between <see cref="StartTable(int)"/> and <see cref="EndTable"/>.
    /// </summary>
    /// <exception cref="BuildException">The padding ends past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="alignment"/> isn't 1, 2, 4 or 8.</exception>
    public void SetTable(int index, int alignment)
    {
        TableLayout.CheckAlignment(alignment);
        StartField(index, TableLayout.Padding(_position - _table, alignment), 0);
    }

    /// <summary>
    /// Writes the offset and count of field <paramref name="index"/>, a vector of
    /// <paramref name="count"/> tables, whose items then follow, each between <see cref="StartTable(int)"/>
    /// and <see cref="EndTable"/>, and then <see cref="SetItemEnd"/>.
    /// </summary>
    /// <returns>The vector's position, which <see cref="SetItemEnd"/> takes.</returns>
    /// <exception cref="BuildException">The vector's count and ends end past the table.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="count"/> is negative.</exception>
    public VectorPosition SetVector(int index, int count)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(count);

        var position = _position;
        StartField(index, 0, (count + 1L) * Width);
        WriteSlot(position, (uint)count);

        return new VectorPosition(position);
    }

    /// <summary>
    /// Writes the offset and count of field <paramref name="index"/>, a vector of
    /// <paramref name="count"/> tables, as <see cref="SetVector"/> does, for an aligned vector: one
    /// whose items each start at a multiple of <paramref name="alignment"/> from the start of the table
    /// that holds the vector, so that a reader takes the arrays of every item in place. The padding
    /// that aligns the first item goes before the count, and an empty vector has none. The items then
    /// follow as <see cref="SetVector"/>'s do, each ended by <see cref="SetItemEndAligned"/> in place of
    /// <see cref="SetItemEnd"/>, with the same <paramref name="count"/> and <paramref name="alignment"/>.
    /// An alignment of 1 writes the bytes that <see cref="SetVector"/> and <see cref="SetItemEnd"/> write.
    /// </summary>
    /// <remarks>
    /// The sizer has no call of its own for an aligned vector: it adds one with
    /// <see cref="TableSizer.AddVector"/> and then <see cref="TableSizer.AddTable"/> with
    /// <paramref name="alignment"/> before each item, the first included. The sizer so pads after the
    /// count and the ends, where the writer pads before the count, and the two paddings are equal, as
    /// are those between items.
    /// </remarks>
    /// <returns>The vector's position, which <see cref="SetItemEndAligned"/> takes.</returns>
    /// <exception cref="BuildException">
    /// The padding, the vector's count and its ends end past the table, before anything is written.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="count"/> is negative, or <paramref name="alignment"/> isn't 1, 2, 4 or 8.
    /// </exception>
    public VectorPosition SetVectorAligned(int index, int count, int alignment)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        TableLayout.CheckAlignment(alignment);

        var header = (count + 1L) * Width;
        var padding = count == 0 ? 0 : TableLayout.Padding(_position - _table + header, alignment);
        var position = _position + padding;
        StartField(index, padding, header);
        WriteSlot(position, (uint)count);

        return new VectorPosition(position);
    }

    /// <summary>
    /// Returns the <paramref name="size"/> bytes of a nested table to write whole,
    /// as <see cref="TableSizer.AddTableBytes"/> added it, for the caller to write every one of them:
    /// its offsets, from its own start, and its fields, little-endian. It's a field's table, after
    /// <see cref="SetTable"/>, or a vector's item, before its <see cref="SetItemEnd"/>, and takes the
    /// place of the table's <see cref="StartTable(int)"/>, setters and <see cref="EndTable"/>.
    /// </summary>
    /// <remarks>
    /// It's for the code that tafla-gen generates, as Go's <c>ReserveTableBytes()</c> is. The bytes
    /// aren't zero in bytes that the writer was given, or that it allocated without zeroing.
    /// </remarks>
    /// <exception cref="BuildException">The table ends past the table being written.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="size"/> is negative.</exception>
    public Span<byte> ReserveTableBytes(int size)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(size);
        return Reserve(0, size);
    }

    /// <summary>
    /// Reserves the first fields of a table, through <paramref name="length"/> bytes from the
    /// start of the table, including the header and offsets. Call before any fields, as tafla-gen
    /// does. Write the fixed fields and their offsets, leaving any header and other offsets alone.
    /// </summary>
    /// <exception cref="BuildException">The prefix ends past the table being written.</exception>
    /// <exception cref="ArgumentOutOfRangeException">The prefix ends before the writer's position.</exception>
    public Span<byte> ReservePrefix(int length)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(length, _position - _table);
        Reserve(0, length - (_position - _table));
        return _bytes.AsSpan(_table, length);
    }

    /// <summary>
    /// Writes a numeric array at <paramref name="position"/> in a nested table reserved with
    /// <see cref="ReserveTableBytes"/>. Writes the padding before the count, the offset of that
    /// count in the slot at <paramref name="slot"/>, and the count and elements little-endian.
    /// </summary>
    /// <remarks>
    /// For tafla-gen, which computes the padding and reserves the whole table before writing
    /// it. The table must have 32-bit offsets: the overload that takes an <see cref="OffsetType"/>
    /// writes the arrays of any other table. Each element must be a scalar of the array's wire
    /// type, other than a bool. It has only the table's bytes, not a writer, so an array that they
    /// don't hold throws an <see cref="ArgumentOutOfRangeException"/> rather than a
    /// <see cref="BuildException"/>, and its padding, offset and count may already be written.
    /// </remarks>
    /// <returns>The position after the last element, from the table's start.</returns>
    /// <exception cref="ArgumentOutOfRangeException">
    /// The slot, padding, count or elements lie outside <paramref name="table"/>.
    /// </exception>
    /// <exception cref="OverflowException">The elements take more bytes than an <see cref="int"/> counts.</exception>
    public static int WriteArray<T>(Span<byte> table, int slot, int position, ReadOnlySpan<T> values, int padding = 0)
        where T : unmanaged
    {
        if (padding != 0)
        {
            table.Slice(position, padding).Clear();
            position += padding;
        }

        BinaryPrimitives.WriteInt32LittleEndian(table[slot..], position);
        BinaryPrimitives.WriteInt32LittleEndian(table[position..], values.Length);
        position += sizeof(int);
        var length = checked(values.Length * Unsafe.SizeOf<T>());
        Elements.Write(values, table.Slice(position, length));
        return position + length;
    }

    /// <summary>
    /// Writes a numeric array as <see cref="WriteArray{T}(Span{byte}, int, int, ReadOnlySpan{T}, int)"/>
    /// does, in a nested table whose offsets and counts are of <paramref name="offsetType"/>: a table
    /// of <c>uint8</c> or <c>uint16</c> offsets, whether or not its parent has the same.
    /// </summary>
    /// <remarks>
    /// For tafla-gen, as the other overload is, which tables of <c>uint32</c> offsets keep calling. It
    /// doesn't check the table's length against <paramref name="offsetType"/>, as
    /// <see cref="StartTable(int, OffsetType)"/> doesn't: the table's sizer does, or its parent's when
    /// that has the same offset type, before the table is reserved. An offset or a count that the
    /// offset type doesn't hold is written without its high bytes, within <paramref name="table"/>.
    /// A value that isn't one of the offset types writes as <see cref="OffsetType.UInt32"/> does.
    /// </remarks>
    /// <returns>The position after the last element, from the table's start.</returns>
    /// <exception cref="ArgumentOutOfRangeException">
    /// The slot, padding, count or elements lie outside <paramref name="table"/>.
    /// </exception>
    /// <exception cref="OverflowException">The elements take more bytes than an <see cref="int"/> counts.</exception>
    // A method of its own, rather than an offset type that the other overload takes: tables of uint32
    // offsets then call what they called before, whose IL counts against the inlining budget of the
    // generated WriteTo() that inlines it, also where the JIT folds the choice of the width away.
    // Inlined, since its IL is past what the JIT inlines unasked, as it does the other overload:
    // generated code names the offset type, so only its case is left, where a call would choose the
    // width for each array. A WriteTo() of three arrays so compiled to 800 bytes of code rather than
    // 644 and a 480 to 508-byte copy for each element type, on .NET 10.0 on arm64, without tiering.
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static int WriteArray<T>(
        Span<byte> table,
        OffsetType offsetType,
        int slot,
        int position,
        ReadOnlySpan<T> values,
        int padding = 0
    )
        where T : unmanaged
    {
        if (padding != 0)
        {
            table.Slice(position, padding).Clear();
            position += padding;
        }

        switch (offsetType)
        {
            case OffsetType.UInt8:
                // Slices, as the wider offsets are written into, so that a slot or a count outside the
                // table throws what they throw
                table.Slice(slot, sizeof(byte))[0] = (byte)position;
                table.Slice(position, sizeof(byte))[0] = (byte)values.Length;
                position += sizeof(byte);
                break;

            case OffsetType.UInt16:
                BinaryPrimitives.WriteUInt16LittleEndian(table[slot..], (ushort)position);
                BinaryPrimitives.WriteUInt16LittleEndian(table[position..], (ushort)values.Length);
                position += sizeof(ushort);
                break;

            default:
                BinaryPrimitives.WriteInt32LittleEndian(table[slot..], position);
                BinaryPrimitives.WriteInt32LittleEndian(table[position..], values.Length);
                position += sizeof(int);
                break;
        }

        var length = checked(values.Length * Unsafe.SizeOf<T>());
        Elements.Write(values, table.Slice(position, length));
        return position + length;
    }

    /// <summary>
    /// Writes a vector's count and returns the bytes of its <paramref name="count"/> tables of
    /// <paramref name="size"/> bytes each, with their end slots in <paramref name="ends"/>.
    /// </summary>
    /// <remarks>
    /// Used by generated code when the schema fixes every table's size. Write every byte of both
    /// spans. Each end is relative to the vector's count, little-endian, in the layout's offset type.
    /// This takes the place of <see cref="SetVector"/> and the calls to <see cref="SetItemEnd"/>.
    /// </remarks>
    /// <exception cref="BuildException">The vector ends past the table being written.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="count"/> or <paramref name="size"/> is negative.
    /// </exception>
    public Span<byte> ReserveFixedVector(int index, int count, int size, out Span<byte> ends)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        ArgumentOutOfRangeException.ThrowIfNegative(size);

        var position = _position;
        var first = (count + 1L) * Width;
        var vector = StartField(index, 0, first + (long)size * count);
        WriteSlot(position, (uint)count);

        // StartField checked the whole vector against the destination, so the index fits.
        ends = vector[Width..(int)first];
        return vector[(int)first..];
    }

    /// <summary>Writes the end of item <paramref name="item"/> of <paramref name="vector"/>, which was just written.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The item's end lies outside the bytes.</exception>
    public readonly void SetItemEnd(VectorPosition vector, int item) =>
        WriteSlot(vector.Position + (item + 1) * Width, (uint)(_position - vector.Position));

    /// <summary>
    /// Writes the end of item <paramref name="item"/>, which was just written, of
    /// <paramref name="vector"/>, which <see cref="SetVectorAligned"/> started with
    /// <paramref name="count"/> items and <paramref name="alignment"/>. The padding that aligns the next
    /// item is written first and belongs to this item, whose end follows it. The last item has no
    /// padding after it.
    /// </summary>
    /// <exception cref="BuildException">The padding ends past the table, before anything is written.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="alignment"/> isn't 1, 2, 4 or 8, or the item's end lies outside the bytes.
    /// </exception>
    public void SetItemEndAligned(VectorPosition vector, int item, int count, int alignment)
    {
        TableLayout.CheckAlignment(alignment);

        if (item + 1 < count)
        {
            Reserve(TableLayout.Padding(_position - _table, alignment), 0);
        }

        SetItemEnd(vector, item);
    }

    private void SetArray<T>(int index, ReadOnlySpan<T> values)
        where T : unmanaged
    {
        int size = Unsafe.SizeOf<T>();
        Elements.Write(values, StartCounted(index, values.Length, size, size));
    }

    /// <summary>
    /// Starts a field of a count of <paramref name="count"/> elements of <paramref name="size"/> bytes,
    /// padded so that the elements start at a multiple of <paramref name="alignment"/> from the table's
    /// start, writes the count, and returns the elements' bytes
    /// </summary>
    private Span<byte> StartCounted(int index, int count, int size, int alignment)
    {
        var width = Width;
        var padding = TableLayout.Padding((long)_position + width - _table, alignment);
        var start = _position + padding;
        var field = StartField(index, padding, width + (long)count * size);

        WriteSlot(start, (uint)count);
        return field[width..];
    }

    /// <summary>
    /// Writes <paramref name="padding"/> zeros and the offset of field <paramref name="index"/> after
    /// them, moves past the field's <paramref name="byteLength"/> bytes, and returns them
    /// </summary>
    /// <exception cref="BuildException">The field ends past the table, before anything is written.</exception>
    private Span<byte> StartField(int index, int padding, long byteLength)
    {
        var start = _position + padding;
        var field = Reserve(padding, byteLength);
        WriteOffset(index, start);

        return field;
    }

    /// <summary>
    /// Writes <paramref name="padding"/> zeros, moves past the <paramref name="byteLength"/> bytes after
    /// them, and returns those bytes
    /// </summary>
    /// <exception cref="BuildException">They end past the table, before anything is written.</exception>
    private Span<byte> Reserve(int padding, long byteLength)
    {
        var start = (long)_position + padding;
        if (start + byteLength > _length)
        {
            ThrowNotAsSized(_position - _start, _length - _start);
        }

        if (padding != 0)
        {
            _bytes.AsSpan(_position, padding).Clear();
        }

        _position = (int)(start + byteLength);
        return _bytes.AsSpan((int)start, (int)byteLength);
    }

    /// <summary>Writes the offset of field <paramref name="index"/> of the table being written, to <paramref name="position"/></summary>
    private readonly void WriteOffset(int index, int position) =>
        WriteSlot(_slots + index * Width, (uint)(position - _table));

    /// <summary>Writes an offset, count, item end or header slot at <paramref name="position"/>, as wide as the offset size</summary>
    private readonly void WriteSlot(int position, uint value) => WriteSlot(_bytes, position, value, _offsetType);

    /// <summary>Writes a slot of <paramref name="offsetType"/> at <paramref name="position"/> in <paramref name="bytes"/></summary>
    internal static void WriteSlot(byte[]? bytes, int position, uint value, OffsetType offsetType)
    {
        switch (offsetType)
        {
            case OffsetType.UInt8:
                bytes.AsSpan(position, sizeof(byte))[0] = (byte)value;
                break;

            case OffsetType.UInt16:
                BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(position, sizeof(ushort)), (ushort)value);
                break;

            default:
                BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(position, sizeof(uint)), value);
                break;
        }
    }

    /// <summary>Reads the count of a <c>uint8</c> or <c>uint16</c> table's string at <paramref name="position"/>, which the writer wrote</summary>
    private readonly int ReadSlot(int position) =>
        _offsetType == OffsetType.UInt8
            ? _bytes.AsSpan(position, sizeof(byte))[0]
            : BinaryPrimitives.ReadUInt16LittleEndian(_bytes.AsSpan(position, sizeof(ushort)));

    private readonly void CheckFilled()
    {
        if (_position != _length)
        {
            ThrowNotAsSized(_position - _start, _length - _start);
        }
    }

    /// <summary>
    /// Throws the error of fields that differ from those sized, which wrote <paramref name="written"/>
    /// of the table's <paramref name="length"/> bytes, in all or before one that would end past the
    /// table
    /// </summary>
    /// <remarks>Static, and given the values, so that a writer kept in registers needn't be stored for it</remarks>
    [DoesNotReturn]
    private static void ThrowNotAsSized(int written, int length) => throw BuildException.NotAsSized(written, length);
}

/// <summary>The table that a nested table or vector item was started in, which <see cref="TableWriter.EndTable"/> takes back.</summary>
public readonly struct WriterParent
{
    /// <summary>The parent of a table that has its offset type</summary>
    internal WriterParent(int table)
    {
        Table = table;
    }

    /// <summary>The parent of a table that was started with an offset type of its own</summary>
    internal WriterParent(int table, OffsetType offsetType)
    {
        Table = table;
        OffsetType = offsetType;
        ChangesOffsetType = true;
    }

    /// <summary>The parent's start, which its offsets count from</summary>
    internal int Table { get; }

    /// <summary>The parent's offset type, when <see cref="ChangesOffsetType"/></summary>
    internal OffsetType OffsetType { get; }

    /// <summary>Whether the table was started with an offset type of its own, so that its end returns to the parent's</summary>
    internal bool ChangesOffsetType { get; }
}

/// <summary>
/// The position of a vector that <see cref="TableWriter.SetVector"/> or <see cref="TableWriter.SetVectorAligned"/>
/// wrote, which <see cref="TableWriter.SetItemEnd"/> and <see cref="TableWriter.SetItemEndAligned"/> take.
/// </summary>
public readonly struct VectorPosition
{
    internal VectorPosition(int position)
    {
        Position = position;
    }

    /// <summary>The vector's position, which its items' ends count from</summary>
    internal int Position { get; }
}
