using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CsCheck;
using Tafla.Tests.Tables;

namespace Tafla.Tests;

/// <summary>
/// float16s, which the setters write from a <see cref="Half"/> as its bits, and round to from a
/// <see cref="float"/> as SPEC.md's float16 section fixes it, and the getters read as Halfs. Floats
/// compare by their bits, so that -0 and NaN count, and are made from them in memory, since 32-bit
/// x86 may quiet a signalling NaN that a method returns.
/// </summary>
public class Float16Tests
{
    /// <summary>
    /// Floats and the float16s that they round to: -0, the infinities, NaNs of either sign with any
    /// payload, the quiet bit set or not, which are written as the quiet NaN of their sign, values
    /// past the largest float16 and from 65,520, which round to infinity, the largest and smallest
    /// normal and subnormal values, values at and past 2^-25, which round to zero or to the smallest
    /// subnormal, and a value that isn't exact
    /// </summary>
    public static TheoryData<uint, ushort> Rounded =>
        new()
        {
            { 0x0000_0000, 0x0000 },
            { 0x8000_0000, 0x8000 }, // -0
            { 0x7f80_0000, 0x7c00 }, // infinity
            { 0xff80_0000, 0xfc00 }, // -infinity
            { 0x7fc0_0000, 0x7e00 }, // the quiet NaN
            { 0xffc0_0000, 0xfe00 }, // .NET's float.NaN, whose sign bit is set
            { 0x7fe0_0000, 0x7e00 }, // a payload whose top bits (Half) keeps, as 0x7f00
            { 0xffe0_1234, 0xfe00 },
            { 0x7fff_ffff, 0x7e00 },
            { 0x7f80_0001, 0x7e00 }, // a signalling NaN
            { 0xff80_2000, 0xfe00 },
            { 0x7f7f_ffff, 0x7c00 }, // float.MaxValue
            { 0xff7f_ffff, 0xfc00 }, // float.MinValue
            { 0x477f_e000, 0x7bff }, // 65,504, the largest float16
            { 0x477f_efff, 0x7bff }, // just below 65,520
            { 0x477f_f000, 0x7c00 }, // 65,520
            { 0xc77f_f000, 0xfc00 }, // -65,520
            { 0x3880_0000, 0x0400 }, // 2^-14, the smallest normal float16
            { 0x387f_c000, 0x03ff }, // the largest subnormal float16
            { 0x3380_0000, 0x0001 }, // 2^-24, the smallest subnormal float16
            { 0x3300_0001, 0x0001 }, // just past 2^-25
            { 0x3300_0000, 0x0000 }, // 2^-25, halfway to the smallest subnormal, which rounds to even
            { 0xb300_0000, 0x8000 }, // -2^-25, to -0
            { 0x0000_0001, 0x0000 }, // the smallest subnormal float32
            { 0x8000_0001, 0x8000 },
            { 0x3eaa_aaab, 0x3555 }, // a third, which no float16 holds
        };

    /// <summary>
    /// Bits of float16s that a Half's setters write unchanged: -0, the infinities, the limits, and
    /// NaNs of either sign, signalling and with payloads, which the float setters wouldn't keep
    /// </summary>
    public static TheoryData<ushort[]> HalfBits =>
        new()
        {
            new ushort[] { 0x0000, 0x8000, 0x7c00, 0xfc00, 0x7bff, 0xfbff, 0x0400, 0x03ff, 0x0001, 0x8001 },
            new ushort[] { 0x7e00, 0xfe00, 0x7c01, 0xfd01, 0x7fff, 0x7f00 },
            Array.Empty<ushort>(),
        };

    [Theory]
    [MemberData(nameof(Rounded))]
    public void RoundsAFloatToTheNearestFloat16(uint value, ushort expected)
    {
        var single = Unsafe.As<uint, float>(ref value);
        float[] values = [single];

        var builder = new TableBuilder(2);
        builder.SetFloat16(single);
        builder.SetFloat16Array(values);

        var sizer = new TableSizer(2);
        sizer.AddFloat16();
        sizer.AddFloat16Array(1);
        var writer = sizer.CreateWriter();
        writer.SetFloat16(0, single);
        writer.SetFloat16Array(1, values);

        var outer = new TableBuilder(1);
        outer.SetTable(2, item =>
        {
            item.SetFloat16(values[0]);
            item.SetFloat16Array(values);
        });

        foreach (var (bytes, table) in new[] { (builder.ToArray(), -1), (writer.Bytes, -1), (outer.ToArray(), 0) })
        {
            var reader = new TableReader(bytes);
            Assert.Equal(expected, BitConverter.HalfToUInt16Bits(reader.GetFloat16(FieldOf(reader, table, 0))));
            Assert.Equal([expected], MemoryMarshal.Cast<Half, ushort>(reader.GetFloat16Array(FieldOf(reader, table, 1))).ToArray());
        }
    }

    [Theory]
    [MemberData(nameof(HalfBits))]
    public void WritesAHalfAsItsBits(ushort[] bits)
    {
        var halves = MemoryMarshal.Cast<ushort, Half>(bits).ToArray();

        var builder = new TableBuilder(bits.Length + 1);
        var sizer = new TableSizer(bits.Length + 1);
        foreach (var value in halves)
        {
            builder.SetFloat16(value);
            sizer.AddFloat16();
        }

        builder.SetFloat16Array(halves);
        sizer.AddFloat16Array(halves.Length);

        var writer = sizer.CreateWriter();
        for (var index = 0; index < halves.Length; index++)
        {
            writer.SetFloat16(index, halves[index]);
        }

        writer.SetFloat16Array(halves.Length, halves);

        var outer = new TableBuilder(1);
        outer.SetTable(bits.Length + 1, item =>
        {
            foreach (var value in halves)
            {
                item.SetFloat16(value);
            }

            item.SetFloat16Array(halves);
        });

        foreach (var (bytes, table) in new[] { (builder.ToArray(), -1), (writer.Bytes, -1), (outer.ToArray(), 0) })
        {
            var reader = new TableReader(bytes);
            for (var index = 0; index < bits.Length; index++)
            {
                var position = FieldOf(reader, table, index);
                Assert.Equal(bits[index], reader.GetUInt16(position));
                Assert.Equal(bits[index], BitConverter.HalfToUInt16Bits(reader.GetFloat16(position)));
            }

            var array = FieldOf(reader, table, bits.Length);
            Assert.Equal(bits, reader.GetUInt16Array(array).ToArray());
            Assert.Equal(bits, MemoryMarshal.Cast<Half, ushort>(reader.GetFloat16Array(array)).ToArray());
        }
    }

    /// <summary>
    /// A float16 is unaligned, as every scalar is, and an array of them is aligned to 2 from the
    /// table's start: after a uint8 and a float16, by a byte of padding. Its elements are
    /// little-endian.
    /// </summary>
    [Fact]
    public void WritesFloat16sLittleEndianWithArraysAlignedTo2()
    {
        var builder = new TableBuilder(3);
        builder.SetUInt8(7);
        builder.SetFloat16((Half)1.5);
        builder.SetFloat16Array([-1.5f, 65504f]);

        // Offsets 12, 13 and 16, where a byte of padding aligns the elements after the count to 20
        byte[] expected = [12, 0, 0, 0, 13, 0, 0, 0, 16, 0, 0, 0, 7, 0x00, 0x3e, 0, 2, 0, 0, 0, 0x00, 0xbe, 0xff, 0x7b];
        Assert.Equal(expected, builder.ToArray());
    }

    /// <summary>
    /// The float setters' and the Half setters' empty arrays, which C# picks the float setter for
    /// as a collection expression, are the same count of 0
    /// </summary>
    [Fact]
    public void WritesEmptyArraysOfFloat16s()
    {
        var builder = new TableBuilder(3);
        builder.SetFloat16Array([]);
        builder.SetFloat16Array(ReadOnlySpan<Half>.Empty);
        builder.SetFloat16Array(ReadOnlySpan<float>.Empty);

        var reader = new TableReader(builder.ToArray());
        for (var index = 0; index < 3; index++)
        {
            Assert.Equal(0u, reader.GetUInt32(reader.RootOffset(index)));
            Assert.True(reader.GetFloat16Array(reader.RootOffset(index)).IsEmpty);
        }
    }

    /// <summary>
    /// Every float rounds to the float16 that .NET's own conversion rounds it to, but for a NaN, which
    /// is the quiet NaN of its sign rather than the top of its payload
    /// </summary>
    [Fact]
    public void RoundsEveryFloatAsDotNetButNaNs() =>
        Gen.UInt.Check(bits =>
        {
            var value = Unsafe.As<uint, float>(ref bits);
            var builder = new TableBuilder(1);
            builder.SetFloat16(value);
            var reader = new TableReader(builder.ToArray());

            var native = BitConverter.HalfToUInt16Bits((Half)value);
            var expected = float.IsNaN(value) ? (ushort)((bits >> 16 & 0x8000) | 0x7e00) : native;
            Assert.Equal(expected, reader.GetUInt16(reader.RootOffset(0)));
        });

    /// <summary>A float16 widens to a float exactly, so that the float setters write a Half's float as the Half's bits, but for a NaN's payload</summary>
    [Fact]
    public void WritesTheFloatOfAnyHalfAsTheHalf() =>
        Gen.UShort.Check(bits =>
        {
            var half = BitConverter.UInt16BitsToHalf(bits);
            var builder = new TableBuilder(1);
            builder.SetFloat16((float)half);
            var reader = new TableReader(builder.ToArray());

            var expected = Half.IsNaN(half) ? (ushort)((bits & 0x8000) | 0x7e00) : bits;
            Assert.Equal(expected, reader.GetUInt16(reader.RootOffset(0)));
        });

    /// <summary>The scalars and arrays of float16s that are cut short, or whose counts reach past the bytes, fail to read</summary>
    [Fact]
    public void FailsToReadFloat16sPastTheBytes()
    {
        byte[] bytes = [1, 0, 0, 0, 0];

        Assert.Throws<DecodeException>(() => new TableReader(bytes).GetFloat16(4));
        Assert.Throws<DecodeException>(() => new TableReader(bytes).GetFloat16(-1));
        Assert.Throws<DecodeException>(() => new TableReader(bytes).GetFloat16Array(0));
        Assert.Throws<DecodeException>(() => new TableReader([0xff, 0xff, 0xff, 0x7f, 0, 0]).GetFloat16Array(0));
    }

    /// <summary>The position of field <paramref name="index"/> of the root, or of the table nested in root field <paramref name="table"/></summary>
    private static int FieldOf(TableReader reader, int table, int index) =>
        table < 0 ? reader.RootOffset(index) : reader.FieldOffset(reader.RootOffset(table), index);
}
