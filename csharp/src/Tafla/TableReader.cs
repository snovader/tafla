using System;
using System.Buffers;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Unicode;

namespace Tafla;

/// <summary>
/// Reads a table from the supplied bytes, in the layout it was written with. Fields are found by
/// index with <see cref="RootOffset"/>, or <see cref="FieldOffset"/> for a table nested in another,
/// and then read at that position by their type's getter.
/// </summary>
/// <remarks>
/// <para>
/// Every read checks that it stays within the bytes, and throws a <see cref="DecodeException"/>
/// otherwise, so no bytes, however corrupted, make a read throw any other exception or return values
/// from outside them. Strings must be valid UTF-8. A read allocates nothing for a count that the
/// bytes can't hold.
/// </para>
/// <para>
/// Arrays, structs and vector items are read in place, as spans of the bytes rather than copies, so
/// they show changes made to the bytes later. On a big-endian host, and on 32-bit Arm, arrays of
/// elements wider than a byte are copied instead, since their bytes can't be read in place there. A
/// string, and each string of a vector of strings, is decoded into a new <see cref="string"/>, and
/// an array of bools into a new array.
/// </para>
/// <para>
/// A <see cref="TableReader"/> is a <c>ref struct</c> over a span of the bytes, which can be those of
/// an array, a slice of one, a <see cref="ReadOnlyMemory{T}"/>'s <see cref="ReadOnlyMemory{T}.Span"/>,
/// or stack or native memory. It's a small value, which is cheap to copy and to create for each read,
/// and it lives on the stack, as a span does: it can't be stored in a class, or in a struct other than
/// a <c>ref struct</c>, captured by a lambda, or kept across an <c>await</c> or a <c>yield</c>. Code
/// that keeps a table keeps its bytes, and creates a reader where it reads them. Its default value
/// reads no bytes in the default layout.
/// </para>
/// </remarks>
public readonly ref struct TableReader
{
    /// <summary>A UTF-8 decoder that throws for invalid UTF-8, rather than replacing it with U+FFFD</summary>
    private static readonly UTF8Encoding StrictUtf8 = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    /// <summary>The most characters that a <see cref="string"/> holds, which .NET doesn't expose</summary>
    private const int MaxStringLength = 0x3fff_ffdf;

    /// <summary>
    /// The most bytes worth decoding on the stack without checking for ASCII first. Above this
    /// length, widening verified ASCII directly into the string saves zeroing and copying the chars.
    /// </summary>
    private const int MaxStringLengthBeforeAsciiCheck = 32;

    /// <summary>The longest string, in bytes, that the reader decodes into chars on the stack.</summary>
    private const int MaxStackStringLength = 128;

    /// <summary>
    /// The longest string, in bytes, that isn't ASCII and that <see cref="GetString"/> decodes into
    /// <see cref="MediumStringChars"/> in one pass. A longer one is counted and decoded into the
    /// string, so that no thread holds on to chars as long as the longest string that it read. ASCII
    /// longer than <see cref="MaxStringLengthBeforeAsciiCheck"/> is widened into the string.
    /// </summary>
    private const int MaxMediumStringLength = 1024;

    /// <summary>
    /// The bytes of a string longer than <see cref="MaxMediumStringLength"/> that each call of
    /// <see cref="Ascii.IsValid(ReadOnlySpan{byte})"/> checks, so that a string that isn't ASCII
    /// counts the chars after the chunks that were found to be ASCII
    /// </summary>
    private const int AsciiChunkLength = 1024;

    /// <summary>
    /// The chars that a string of up to <see cref="MaxMediumStringLength"/> bytes that isn't ASCII
    /// decodes into on this thread, allocated once for each thread that reads one, and zeroed only
    /// then. They hold the last such string that the thread read, so only the chars that a decode
    /// wrote are read.
    /// </summary>
    [ThreadStatic]
    private static char[]? MediumStringChars;

    private readonly ReadOnlySpan<byte> _bytes;
    private readonly Header _layout;

    /// <summary>
    /// Creates a reader of the table in <paramref name="bytes"/>, in the default layout, the layout of
    /// nested tables. An array, an <see cref="ArraySegment{T}"/> or a <see cref="Span{T}"/> converts to
    /// the span implicitly.
    /// </summary>
    // A constructor of its own, rather than a default argument of the other: copying the default
    // layout's header compiles to nothing, but its IL still counts against the inlining budget of each
    // method that inlines it, and reading the last of 100 nested tables took 1.07 times as long, as
    // the budget ran out a call sooner.
    public TableReader(ReadOnlySpan<byte> bytes)
    {
        _bytes = bytes;
        _layout = default;
    }

    /// <summary>
    /// Creates a reader of the table in <paramref name="bytes"/>, in <paramref name="layout"/>. An array,
    /// an <see cref="ArraySegment{T}"/> or a <see cref="Span{T}"/> converts to the span implicitly.
    /// </summary>
    public TableReader(ReadOnlySpan<byte> bytes, TableLayout layout)
    {
        _bytes = bytes;
        _layout = new Header(layout.Sized, layout.Versioned, layout.OffsetType);
    }

    /// <summary>The bytes that the reader reads.</summary>
    public ReadOnlySpan<byte> Bytes => _bytes;

    /// <summary>Whether the layout that the reader was given is sized.</summary>
    public bool Sized => _layout.Sized;

    /// <summary>The offset type of the layout that the reader was given.</summary>
    public OffsetType OffsetType => _layout.OffsetType;

    /// <summary>
    /// Returns the table's byte length from its header when the layout is sized, and otherwise the
    /// length of the bytes.
    /// </summary>
    /// <exception cref="DecodeException">The header doesn't lie within the bytes.</exception>
    public uint GetSize() => _layout.Sized ? ReadSlot(_bytes, 0) : (uint)_bytes.Length;

    /// <summary>
    /// Returns the version that the table's header carries, after its length when it's sized. It's as
    /// wide as the header's other slots. The reader doesn't compare versions: a reader of another
    /// version throws <see cref="DecodeException.UnsupportedVersion"/>.
    /// </summary>
    /// <exception cref="DecodeException">The header doesn't lie within the bytes.</exception>
    /// <exception cref="InvalidOperationException">The layout isn't versioned.</exception>
    public uint GetVersion()
    {
        if (!_layout.Versioned)
        {
            throw new InvalidOperationException("The layout has no version");
        }

        return ReadSlot(_bytes, _layout.Sized ? _layout.OffsetSize : 0);
    }

    /// <summary>Returns the position of field <paramref name="index"/> of the root table.</summary>
    /// <exception cref="DecodeException">
    /// The field's offset doesn't lie within the bytes, or leads past the largest <see cref="int"/>,
    /// past any bytes. An offset to elsewhere outside them throws from the read at its position.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="index"/> is negative.</exception>
    public int RootOffset(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);

        var bytes = _bytes;
        long offset = ReadSlot(bytes, _layout.HeaderSize + (long)index * _layout.OffsetSize);

        return ToPosition(offset, bytes.Length);
    }

    /// <summary>
    /// Returns the position of field <paramref name="index"/> of a nested table, which has no header
    /// and stores its field offsets from its own start, at <paramref name="tablePosition"/>, the
    /// position of the field that holds it.
    /// </summary>
    /// <exception cref="DecodeException">
    /// The field's offset doesn't lie within the bytes, or leads past the largest <see cref="int"/>,
    /// past any bytes. An offset to elsewhere outside them throws from the read at its position.
    /// </exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="index"/> is negative.</exception>
    public int FieldOffset(int tablePosition, int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);

        var bytes = _bytes;
        int width = _layout.OffsetSize;
        if (tablePosition < 0)
        {
            DecodeException.ThrowOutOfRange(tablePosition, width, bytes.Length);
        }

        long offset = ReadSlot(bytes, tablePosition + (long)index * width);
        return ToPosition(tablePosition + offset, bytes.Length);
    }

    // The scalar getters read the value at a position, which must lie within the bytes. Unsigned
    // values are read into C#'s unsigned types.

    /// <summary>Reads the <c>int8</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public sbyte GetInt8(int position) => (sbyte)GetUInt8(position);

    /// <summary>Reads the <c>uint8</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public byte GetUInt8(int position)
    {
        var bytes = _bytes;
        if ((uint)position >= (uint)bytes.Length)
        {
            DecodeException.ThrowOutOfRange(position, sizeof(byte), bytes.Length);
        }

        return bytes[position];
    }

    /// <summary>Reads the <c>int16</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public short GetInt16(int position) =>
        BinaryPrimitives.ReadInt16LittleEndian(Scalar(position, sizeof(short)));

    /// <summary>Reads the <c>uint16</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public ushort GetUInt16(int position) =>
        BinaryPrimitives.ReadUInt16LittleEndian(Scalar(position, sizeof(ushort)));

    /// <summary>Reads the <c>int32</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public int GetInt32(int position) =>
        BinaryPrimitives.ReadInt32LittleEndian(Scalar(position, sizeof(int)));

    /// <summary>Reads the <c>uint32</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public uint GetUInt32(int position) =>
        BinaryPrimitives.ReadUInt32LittleEndian(Scalar(position, sizeof(uint)));

    /// <summary>Reads the <c>int64</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public long GetInt64(int position) =>
        BinaryPrimitives.ReadInt64LittleEndian(Scalar(position, sizeof(long)));

    /// <summary>Reads the <c>uint64</c> at <paramref name="position"/>.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public ulong GetUInt64(int position) =>
        BinaryPrimitives.ReadUInt64LittleEndian(Scalar(position, sizeof(ulong)));

    /// <summary>
    /// Reads the <c>float16</c> at <paramref name="position"/> as a <see cref="Half"/>, with all its
    /// bits, a NaN's payload too. A <see cref="Half"/> converts to a <see cref="float"/> exactly.
    /// </summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public Half GetFloat16(int position) =>
        BinaryPrimitives.ReadHalfLittleEndian(Scalar(position, sizeof(ushort)));

    /// <summary>Reads the <c>float32</c> at <paramref name="position"/>, with all its bits, a NaN's payload too.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public float GetFloat32(int position) =>
        BinaryPrimitives.ReadSingleLittleEndian(Scalar(position, sizeof(float)));

    /// <summary>Reads the <c>float64</c> at <paramref name="position"/>, with all its bits, a NaN's payload too.</summary>
    /// <exception cref="DecodeException">The value doesn't lie within the bytes.</exception>
    public double GetFloat64(int position) =>
        BinaryPrimitives.ReadDoubleLittleEndian(Scalar(position, sizeof(double)));

    // The array getters check the count at a position against the bytes, and return the elements
    // after it, as a span of the bytes where the host reads them in place.

    /// <summary>Reads the array of <c>int8</c>s at <paramref name="position"/>, as a span of the bytes.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<sbyte> GetInt8Array(int position) =>
        MemoryMarshal.Cast<byte, sbyte>(ArrayBytes(position, sizeof(sbyte)));

    /// <summary>Reads the array of <c>uint8</c>s at <paramref name="position"/>, as a span of the bytes.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<byte> GetUInt8Array(int position) => ArrayBytes(position, sizeof(byte));

    /// <summary>
    /// Reads the array of <c>int16</c>s at <paramref name="position"/>, as a span of the bytes on a
    /// little-endian host, and a copy otherwise.
    /// </summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<short> GetInt16Array(int position) =>
        Elements.Read<short>(ArrayBytes(position, sizeof(short)));

    /// <summary>Reads the array of <c>uint16</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<ushort> GetUInt16Array(int position) =>
        Elements.Read<ushort>(ArrayBytes(position, sizeof(ushort)));

    /// <summary>Reads the array of <c>int32</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<int> GetInt32Array(int position) =>
        Elements.Read<int>(ArrayBytes(position, sizeof(int)));

    /// <summary>Reads the array of <c>uint32</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<uint> GetUInt32Array(int position) =>
        Elements.Read<uint>(ArrayBytes(position, sizeof(uint)));

    /// <summary>Reads the array of <c>int64</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<long> GetInt64Array(int position) =>
        Elements.Read<long>(ArrayBytes(position, sizeof(long)));

    /// <summary>Reads the array of <c>uint64</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<ulong> GetUInt64Array(int position) =>
        Elements.Read<ulong>(ArrayBytes(position, sizeof(ulong)));

    /// <summary>
    /// Reads the array of <c>float16</c>s at <paramref name="position"/> as <see cref="Half"/>s, with
    /// all their bits, as <see cref="GetInt16Array"/> does.
    /// </summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<Half> GetFloat16Array(int position) =>
        Elements.Read<Half>(ArrayBytes(position, sizeof(ushort)));

    /// <summary>Reads the array of <c>float32</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<float> GetFloat32Array(int position) =>
        Elements.Read<float>(ArrayBytes(position, sizeof(float)));

    /// <summary>Reads the array of <c>float64</c>s at <paramref name="position"/>, as <see cref="GetInt16Array"/> does.</summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public ReadOnlySpan<double> GetFloat64Array(int position) =>
        Elements.Read<double>(ArrayBytes(position, sizeof(double)));

    /// <summary>
    /// Reads the array of bools at <paramref name="position"/>, a <c>uint8</c> array whose bytes are
    /// true where they aren't 0, into a new array. <see cref="GetUInt8Array"/> reads the same bytes in
    /// place.
    /// </summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    public bool[] GetBoolArray(int position) => Elements.ReadBools(ArrayBytes(position, sizeof(byte)));

    /// <summary>
    /// Reads the string at <paramref name="position"/>, whose bytes must be valid UTF-8, into a new
    /// <see cref="string"/>. A leading U+FEFF is part of the string rather than a byte order mark.
    /// </summary>
    /// <exception cref="DecodeException">
    /// The string doesn't lie within the bytes, isn't valid UTF-8, or has more characters than a
    /// <see cref="string"/> holds, 1,073,741,791, which only a string of more bytes than that can.
    /// </exception>
    // Not inlined, so that its callers, such as generated getters, keep their inlining budget for the
    // reads of offsets, which they lost to it when it was inlined: the comparison suite's record took
    // 1.05 times as long to read.
    [MethodImpl(MethodImplOptions.NoInlining)]
    public string GetString(int position)
    {
        var bytes = ArrayBytes(position, sizeof(byte));
        if (bytes.Length > MaxStackStringLength)
        {
            return bytes.Length <= MaxMediumStringLength ? DecodeMediumString(bytes, position) : DecodeLongString(bytes, position);
        }

        // When the last character is multibyte, skip the extra scan of its ASCII prefix.
        // An ASCII last byte still requires checking the whole string.
        if (bytes.Length > MaxStringLengthBeforeAsciiCheck && bytes[^1] < 128 && Ascii.IsValid(bytes))
        {
            return WidenAscii(bytes);
        }

        // A short string decodes in one pass, into chars on the stack that it copies into the string,
        // rather than in two, which count its chars and then decode them into the string.
        // UTF-8 has at most one UTF-16 char per byte: a 4-byte sequence is two
        Span<char> chars = stackalloc char[bytes.Length];
        var status = Utf8.ToUtf16(bytes, chars, out _, out var length, replaceInvalidSequences: false);
        if (status != OperationStatus.Done)
        {
            throw InvalidUtf8(bytes, position);
        }

        return new string(chars[..length]);
    }

    /// <summary>Widens bytes already checked for ASCII, which map to the same chars in Latin-1.</summary>
    // Sharing the BCL's decoder saved 384 to 484 bytes of Arm64 code over inlining it at all
    // four calls on .NET 11 and 10. Keep the ASCII check in the caller.
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static string WidenAscii(ReadOnlySpan<byte> bytes) => Encoding.Latin1.GetString(bytes);

    /// <summary>
    /// Decodes a string of up to <see cref="MaxMediumStringLength"/> bytes. ASCII is Latin-1 too, whose
    /// chars are its bytes, so the BCL widens it into a string of its length. Other UTF-8 decodes in
    /// one pass, into the thread's <see cref="MediumStringChars"/>, which it copies into the string.
    /// </summary>
    private static string DecodeMediumString(ReadOnlySpan<byte> bytes, int position)
    {
        if (Ascii.IsValid(bytes))
        {
            return WidenAscii(bytes);
        }

        var chars = MediumStringChars ??= new char[MaxMediumStringLength];
        var status = Utf8.ToUtf16(bytes, chars, out _, out var length, replaceInvalidSequences: false);

        return status == OperationStatus.Done ? new string(chars, 0, length) : throw InvalidUtf8(bytes, position);
    }

    /// <summary>
    /// Decodes a string of more than <see cref="MaxMediumStringLength"/> bytes. ASCII is widened into
    /// the string, as a medium string's is, and the chars of other UTF-8 counted after the ASCII that
    /// it starts with, and decoded into a string of their length. A read of invalid UTF-8 may allocate
    /// that string, up to 2 bytes for each of its bytes, before the decode finds it invalid.
    /// </summary>
    // Not inlined, so that GetString and StringVector's DecodeString keep the code that they had for
    // shorter strings when this counted and decoded in a try block, which kept it from being inlined
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static string DecodeLongString(ReadOnlySpan<byte> bytes, int position)
    {
        // UTF-8 has at most one character per byte, so only a string of more bytes than a string
        // holds characters can have too many
        if (bytes.Length > MaxStringLength)
        {
            return CountAndDecodeString(bytes, position);
        }

        var ascii = AsciiLength(bytes);

        return ascii == bytes.Length ? WidenAscii(bytes) : DecodeCountedString(bytes, ascii, position);
    }

    /// <summary>
    /// Returns the length of <paramref name="bytes"/> if they're ASCII, and otherwise that of the
    /// ASCII before them in whole chunks of <see cref="AsciiChunkLength"/> bytes
    /// </summary>
    private static int AsciiLength(ReadOnlySpan<byte> bytes)
    {
        var length = 0;
        while (bytes.Length - length > AsciiChunkLength)
        {
            if (!Ascii.IsValid(bytes.Slice(length, AsciiChunkLength)))
            {
                return length;
            }

            length += AsciiChunkLength;
        }

        return Ascii.IsValid(bytes[length..]) ? bytes.Length : length;
    }

    /// <summary>
    /// Decodes a string that isn't empty, and whose first <paramref name="ascii"/> bytes are ASCII,
    /// into a string of the length that <see cref="Utf16Length"/> counts, in one pass. Valid UTF-8
    /// decodes into exactly as many chars, from 1 to one per byte, so a count outside that range, or a
    /// decode that writes another number of chars, is invalid UTF-8.
    /// </summary>
    private static string DecodeCountedString(ReadOnlySpan<byte> bytes, int ascii, int position)
    {
        var length = ascii + Utf16Length.Of(bytes[ascii..]);
        if ((uint)(length - 1) >= (uint)bytes.Length)
        {
            throw InvalidUtf8(bytes, position);
        }

        return string.Create(length, new Utf8String(bytes, position), DecodeInto);
    }

    /// <summary>Decodes <paramref name="utf8"/> into <paramref name="chars"/>, all of them, or throws its decode error.</summary>
    private static void DecodeInto(Span<char> chars, Utf8String utf8)
    {
        var status = Utf8.ToUtf16(utf8.Bytes, chars, out _, out var length, replaceInvalidSequences: false);
        if (status != OperationStatus.Done || length != chars.Length)
        {
            throw InvalidUtf8(utf8.Bytes, utf8.Position);
        }
    }

    /// <summary>The bytes of a string that <see cref="DecodeInto"/> decodes, and its position for an error</summary>
    private readonly ref struct Utf8String(ReadOnlySpan<byte> bytes, int position)
    {
        public readonly ReadOnlySpan<byte> Bytes = bytes;
        public readonly int Position = position;
    }

    /// <summary>
    /// Decodes a string of more bytes than a string holds chars in two passes: the strict decoder
    /// counts its chars, which checks that they're valid UTF-8 and that a string holds them, before
    /// anything is allocated for it, and then decodes them into a string of that length.
    /// </summary>
    private static string CountAndDecodeString(ReadOnlySpan<byte> bytes, int position)
    {
        try
        {
            var length = StrictUtf8.GetCharCount(bytes);
            if (length > MaxStringLength)
            {
                throw DecodeException.StringTooLong(position, bytes.Length);
            }

            return string.Create(length, new Utf8String(bytes, position), DecodeInto);
        }
        catch (DecoderFallbackException exception)
        {
            throw DecodeException.InvalidUtf8(position, exception);
        }
    }

    /// <summary>
    /// The decode error for the string at <paramref name="position"/>, whose <paramref name="bytes"/>
    /// a one-pass decode found invalid, with the strict decoder's exception within it, as a long
    /// string's has, which names the bytes that it couldn't decode and where. Only a read that fails
    /// decodes them again for it.
    /// </summary>
    private static DecodeException InvalidUtf8(ReadOnlySpan<byte> bytes, int position)
    {
        try
        {
            StrictUtf8.GetCharCount(bytes);
        }
        catch (DecoderFallbackException exception)
        {
            return DecodeException.InvalidUtf8(position, exception);
        }

        // Utf8.ToUtf16 and the strict decoder accept the same UTF-8, so this is never reached
        return DecodeException.InvalidUtf8(position);
    }

    /// <summary>
    /// Reads the <paramref name="size"/> bytes of the struct at <paramref name="position"/>, as a span
    /// of the bytes. Its scalars lie at fixed offsets from its start, little-endian, which
    /// <see cref="BinaryPrimitives"/> reads.
    /// </summary>
    /// <exception cref="DecodeException">The struct doesn't lie within the bytes.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="size"/> is negative.</exception>
    public ReadOnlySpan<byte> GetStruct(int position, int size)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(size);
        return Range(_bytes, position, size);
    }

    /// <summary>
    /// Reads the bytes of the structs of the array at <paramref name="position"/>, each of
    /// <paramref name="size"/> bytes, one after another after the count, as a span of the bytes.
    /// Struct <c>i</c> starts at <c>i * size</c>, and their number is the span's length over
    /// <paramref name="size"/>.
    /// </summary>
    /// <exception cref="DecodeException">The array doesn't lie within the bytes.</exception>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="size"/> is less than 1.</exception>
    public ReadOnlySpan<byte> GetStructArray(int position, int size)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(size);
        return ArrayBytes(position, size);
    }

    /// <summary>
    /// Reads the vector at <paramref name="position"/>, after checking that its count and the ends of
    /// its items lie within the bytes. Each item is checked when it's read.
    /// </summary>
    /// <exception cref="DecodeException">The count or the ends don't lie within the bytes.</exception>
    public Vector GetVector(int position)
    {
        var bytes = _bytes;
        uint count = ReadSlot(bytes, position);

        // Every item has an end, so this rejects an impossible count before any item is read
        int width = _layout.OffsetSize;
        Range(bytes, (long)position + width, (long)count * width);

        return new Vector(_bytes, position, (int)count, _layout.OffsetType);
    }

    /// <summary>
    /// Reads the vector of strings at <paramref name="position"/>, after checking that its count and the
    /// ends of its strings lie within the bytes, as <see cref="GetVector"/> checks a vector's. Each
    /// string is read, and checked as UTF-8, when it's asked for.
    /// </summary>
    /// <exception cref="DecodeException">The count or the ends don't lie within the bytes.</exception>
    public StringVector GetStringVector(int position) => new(GetVector(position));

    /// <summary>
    /// Decodes <paramref name="bytes"/>, a string of a vector of strings that starts at
    /// <paramref name="position"/>, which must be valid UTF-8, into a new <see cref="string"/>, as
    /// <see cref="GetString"/> decodes a string, with its decode errors
    /// </summary>
    // Not inlined, so that each string's chars on the stack are freed when it returns, rather than
    // kept in the frame of StringVector's loops. GetString keeps its own copy of the short path:
    // calling this from it costs a call for each string, which took the comparison's record 1.02 to
    // 1.04 times as long to read, and tables of strings of up to 129 bytes 1.02 to 1.12 times, with
    // tiered compilation and without it, on .NET 10.0.16 on arm64 macOS in December 2026.
    [MethodImpl(MethodImplOptions.NoInlining)]
    internal static string DecodeString(ReadOnlySpan<byte> bytes, int position)
    {
        if (bytes.Length > MaxStackStringLength)
        {
            return bytes.Length <= MaxMediumStringLength ? DecodeMediumString(bytes, position) : DecodeLongString(bytes, position);
        }

        if (bytes.Length > MaxStringLengthBeforeAsciiCheck && bytes[^1] < 128 && Ascii.IsValid(bytes))
        {
            return WidenAscii(bytes);
        }

        // In one pass into chars on the stack, as GetString decodes a short string
        Span<char> chars = stackalloc char[bytes.Length];
        var status = Utf8.ToUtf16(bytes, chars, out _, out var length, replaceInvalidSequences: false);
        if (status != OperationStatus.Done)
        {
            throw InvalidUtf8(bytes, position);
        }

        return new string(chars[..length]);
    }

    /// <summary>Returns the <paramref name="size"/> bytes of a scalar at <paramref name="position"/>.</summary>
    private ReadOnlySpan<byte> Scalar(int position, int size)
    {
        var bytes = _bytes;
        // Match Slice's check. Negative positions become larger than any span.
        if ((ulong)unchecked((uint)position) + (uint)size > (uint)bytes.Length)
        {
            DecodeException.ThrowOutOfRange(position, size, bytes.Length);
        }

        return bytes.Slice(position, size);
    }

    /// <summary>
    /// Returns the bytes of the elements of <paramref name="elementSize"/> bytes each after the count
    /// at <paramref name="position"/>, once they're checked to lie within the bytes, so that nothing
    /// is allocated for a count that the bytes can't hold
    /// </summary>
    private ReadOnlySpan<byte> ArrayBytes(int position, int elementSize)
    {
        var bytes = _bytes;
        uint count = ReadSlot(bytes, position);

        // At most 2^32 - 1 elements of up to 2^31 - 1 bytes, which a long holds
        return Range(bytes, (long)position + _layout.OffsetSize, (long)count * elementSize);
    }

    /// <summary>Reads a header slot, count, offset or item end, as wide as the offset size, at <paramref name="position"/>.</summary>
    private uint ReadSlot(ReadOnlySpan<byte> bytes, long position)
    {
        int width = _layout.OffsetSize;
        if (position < 0 || position > bytes.Length - width)
        {
            DecodeException.ThrowOutOfRange(position, width, bytes.Length);
        }

        return ReadUnsigned(bytes.Slice((int)position, width), _layout.OffsetType);
    }

    /// <summary>Reads an unsigned value of <paramref name="offsetType"/> at the start of <paramref name="slot"/>.</summary>
    internal static uint ReadUnsigned(ReadOnlySpan<byte> slot, OffsetType offsetType) =>
        offsetType switch
        {
            OffsetType.UInt8 => slot[0],
            OffsetType.UInt16 => BinaryPrimitives.ReadUInt16LittleEndian(slot),
            _ => BinaryPrimitives.ReadUInt32LittleEndian(slot),
        };

    /// <summary>Returns the <paramref name="byteLength"/> bytes at <paramref name="position"/>.</summary>
    private static ReadOnlySpan<byte> Range(ReadOnlySpan<byte> bytes, long position, long byteLength)
    {
        if (position < 0 || position > bytes.Length || byteLength > bytes.Length - position)
        {
            DecodeException.ThrowOutOfRange(position, byteLength, bytes.Length);
        }

        return bytes.Slice((int)position, (int)byteLength);
    }

    /// <summary>
    /// Converts an offset to a position, which the read at it checks against the bytes. An offset past
    /// the largest <see cref="int"/> lies past any bytes, and throws here, since a position can't hold it.
    /// </summary>
    private static int ToPosition(long offset, int available)
    {
        if (offset > int.MaxValue)
        {
            DecodeException.ThrowOutOfRange(offset, 0, available);
        }

        return (int)offset;
    }

    /// <summary>
    /// What the reader takes from its layout. It reads tables of any version, so it doesn't keep the
    /// layout's: holding the whole layout, which is longer for it, made generated code take 1.10-1.12
    /// times as long to read a vector of nested tables.
    /// </summary>
    private readonly struct Header(bool sized, bool versioned, OffsetType offsetType)
    {
        public bool Sized { get; } = sized;

        public bool Versioned { get; } = versioned;

        public OffsetType OffsetType { get; } = offsetType;

        public int OffsetSize => OffsetType.Size;

        public int HeaderSize => ((Sized ? 1 : 0) + (Versioned ? 1 : 0)) * OffsetSize;
    }
}
