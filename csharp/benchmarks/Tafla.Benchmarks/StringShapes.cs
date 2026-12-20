using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Tafla.Benchmarks;

/// <summary>The strings of one table of the strings suite: its shape's name in the report, and its 16 strings.</summary>
internal sealed record StringShape(string Name, string[] Strings);

/// <summary>
/// The strings that the strings suite writes and reads: for each shape, 16 distinct strings of the
/// same length and mix of UTF-8 widths, from ASCII to characters of 4 bytes, and 16 empty strings,
/// which time what a call takes without any.
/// <para>
/// They're the TypeScript suite's shapes, of <c>typescript/benchmarks/strings/shapes.ts</c>, with its
/// generator, seeds and alphabets, so that they hold its strings, and shapes either side of the lengths
/// at which .NET's libraries change how they write or read a string, with the seed of a shape of that
/// name in another language's suite, which then holds its strings too, and otherwise one of their own.
/// <c>StringsTests</c> checks each shape against what the TypeScript generator made of it. The shapes
/// are in the order of each string's length in UTF-8.
/// </para>
/// </summary>
internal static class StringShapes
{
    /// <summary>The strings of each table</summary>
    public const int Count = 16;

    private const string Ascii = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

    /// <summary>Latin-1 letters, of one UTF-16 code unit and two bytes in UTF-8</summary>
    private const string TwoBytes = "àáâãäåæçèéêëìíîïñòóôõöøùúûüý";

    /// <summary>The first of the CJK ideographs, of one UTF-16 code unit and three bytes in UTF-8</summary>
    private const int ThreeBytes = 0x4e00;

    /// <summary>The first of the emoji, of a surrogate pair and four bytes in UTF-8</summary>
    private const int FourBytes = 0x1f600;

    /// <summary>
    /// Every shape. Those that the TypeScript suite hasn't sit either side of a length:
    /// <list type="bullet">
    /// <item>10 and 11, and 85 and 86 chars of 3 bytes, 30 and 33, and 255 and 258 bytes: MessagePack
    /// reserves room for a string's header from its number of chars, 1 byte up to 31 chars and 2 up to
    /// 255, and moves the bytes that it encoded when their count needs a longer header.</item>
    /// <item>42 and 43 chars of ASCII: protobuf encodes a string of up to 42 chars, 128 bytes at 3 a
    /// char, straight into its buffer, and counts the UTF-8 of a longer one again before it writes
    /// it, as Java's suite has them.</item>
    /// <item>128 and 129 chars of ASCII, and 42 and 43 chars of 3 bytes, 126 and 129 bytes:
    /// <see cref="TableReader.GetString"/> decodes UTF-8 that isn't ASCII into chars on the stack up
    /// to 128 bytes, and a longer string, ASCII or not, in a method of its own, into the thread's
    /// chars up to 1,024 bytes if it isn't ASCII. The TypeScript suite's 32 and 33 chars of ASCII
    /// sit either side of the length from which it checks for ASCII first, and widens it into the
    /// string.</item>
    /// <item>1,024 and 1,025 chars of ASCII, and 341 and 342 chars of 3 bytes, 1,023 and 1,026 bytes:
    /// <see cref="TableReader.GetString"/> decodes a string of more than 1,024 bytes that isn't ASCII
    /// by counting the chars after its ASCII and decoding them into the string, and checks ASCII 1,024
    /// bytes at a time.</item>
    /// </list>
    /// </summary>
    public static readonly StringShape[] All =
    [
        new("empty", [.. Enumerable.Repeat("", Count)]),
        Shape("8 chars of ASCII", 8, 1),
        Shape("8 chars, one of 2 bytes", 8, 2, index => index == 3, PickTwoBytes),
        Shape("16 chars of ASCII", 16, 17),
        Shape("16 chars, two of 2 bytes", 16, 4, index => index is 2 or 11, PickTwoBytes),
        Shape("15 chars, one of 4 bytes", 15, 5, index => index == 7, PickFourBytes),
        Shape("8 chars of 3 bytes", 8, 3, Every, PickThreeBytes),
        Shape("10 chars of 3 bytes", 10, 44, Every, PickThreeBytes),
        Shape("31 chars, last of 2 bytes", 31, 18, index => index == 30, PickTwoBytes),
        Shape("32 chars of ASCII", 32, 19),
        Shape("11 chars of 3 bytes", 11, 45, Every, PickThreeBytes),
        Shape("33 chars of ASCII", 33, 11),
        Shape("33 chars, last of 2 bytes", 33, 12, index => index == 32, PickTwoBytes),
        Shape("42 chars of ASCII", 42, 20),
        Shape("43 chars of ASCII", 43, 21),
        Shape("64 chars of ASCII", 64, 7),
        Shape("32 chars of 3 bytes", 32, 6, Every, PickThreeBytes),
        Shape("42 chars of 3 bytes", 42, 42, Every, PickThreeBytes),
        Shape("128 chars of ASCII", 128, 28),
        Shape("43 chars of 3 bytes", 43, 43, Every, PickThreeBytes),
        Shape("129 chars of ASCII", 129, 40),
        Shape("85 chars of 3 bytes", 85, 46, Every, PickThreeBytes),
        Shape("256 chars of ASCII", 256, 8),
        Shape("86 chars of 3 bytes", 86, 47, Every, PickThreeBytes),
        Shape("256 chars of 3 bytes", 256, 9, Every, PickThreeBytes),
        Shape("341 chars of 3 bytes", 341, 31, Every, PickThreeBytes),
        Shape("1,024 chars of ASCII", 1024, 10),
        Shape("1,025 chars of ASCII", 1025, 41),
        Shape("342 chars of 3 bytes", 342, 23, Every, PickThreeBytes),
    ];

    private static int PickTwoBytes(Xorshift random) => TwoBytes[Index(random, TwoBytes.Length)];

    private static int PickThreeBytes(Xorshift random) => ThreeBytes + Index(random, 0x5000);

    private static int PickFourBytes(Xorshift random) => FourBytes + Index(random, 0x50);

    private static bool Every(int index) => true;

    /// <summary><c>Math.floor(random() * length)</c>, an index below <paramref name="length"/>, as TypeScript picks one</summary>
    private static int Index(Xorshift random, int length) => (int)Math.Floor(random.Next() * length);

    /// <summary>16 distinct strings of <paramref name="length"/> chars of ASCII</summary>
    private static StringShape Shape(string name, int length, int seed) =>
        Shape(name, length, seed, _ => false, PickTwoBytes);

    /// <summary>
    /// 16 distinct strings of <paramref name="length"/> code points, of which those at the indexes that
    /// <paramref name="special"/> selects come from <paramref name="pick"/>, and the others from ASCII,
    /// a code point at a time, as the TypeScript suite's <c>shape()</c> makes them.
    /// </summary>
    /// <exception cref="InvalidOperationException">The strings aren't distinct.</exception>
    private static StringShape Shape(
        string name,
        int length,
        int seed,
        Func<int, bool> special,
        Func<Xorshift, int> pick
    )
    {
        var random = new Xorshift(seed);
        var chars = new char[2 * length];

        var strings = new string[Count];
        for (var index = 0; index < Count; index++)
        {
            var written = 0;
            for (var at = 0; at < length; at++)
            {
                var codePoint = special(at) ? pick(random) : Ascii[Index(random, Ascii.Length)];
                written += new Rune(codePoint).EncodeToUtf16(chars.AsSpan(written));
            }

            strings[index] = new string(chars, 0, written);
        }

        if (new HashSet<string>(strings, StringComparer.Ordinal).Count != Count)
        {
            throw new InvalidOperationException($"The strings of {name} aren't distinct");
        }

        return new StringShape(name, strings);
    }
}
