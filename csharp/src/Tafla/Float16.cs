using System;

namespace Tafla;

/// <summary>
/// Converts floats to float16s as SPEC.md's float16 section fixes it for every implementation:
/// rounded to the nearest <see cref="Half"/>, ties to even, to infinity from 65,520, to subnormals
/// and to the zero of the value's sign, and a NaN to the quiet NaN <c>0x7e00</c>, or <c>0xfe00</c>
/// when its sign bit is set.
/// </summary>
internal static class Float16
{
    /// <summary>The bits of a float16's sign</summary>
    private const ushort SignBit = 0x8000;

    /// <summary>The bits of the quiet NaN that a NaN is written as, with the NaN's sign</summary>
    private const ushort QuietNaN = 0x7e00;

    /// <summary>
    /// Rounds <paramref name="value"/> to a float16. .NET's own conversion rounds as the format does,
    /// but keeps the top bits of a NaN's payload, such as <c>0x7f00</c> for <c>0x7fe00000</c>, so a
    /// NaN's bits are replaced with the quiet NaN's, keeping its sign.
    /// </summary>
    internal static Half Round(float value)
    {
        var rounded = (Half)value;

        return Half.IsNaN(rounded)
            ? BitConverter.UInt16BitsToHalf((ushort)((BitConverter.HalfToUInt16Bits(rounded) & SignBit) | QuietNaN))
            : rounded;
    }
}
