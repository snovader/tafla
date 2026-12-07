import Tafla
import Testing

// float16s convert as SPEC.md describes: every float16 widens exactly to a
// Float and rounds back to its bits, and a Float rounds to the nearest
// float16, ties to even, to infinity from 65,520, to subnormals and to zeros
// of its sign, and a NaN to the quiet NaN of its sign. The values compare
// with float16Value(of:), which computes a float16's value from its bits
// apart from the runtime, by their bits.
//
// The runtime converts with Swift's Float16 where it's available, and with
// its own conversion on macOS on x86_64 and with TAFLA_PORTABLE, whose tests
// run these too, and compare that conversion with Float16 where it's there.

@Suite("float16")
struct Float16Tests {
    @Test func widensEveryFloat16ExactlyAndRoundsItBackToItsBits() {
        for bits in UInt16.min...UInt16.max {
            let value = Float(Float16Bits(bitPattern: bits))
            #expect(sameFloat(value, float16Value(of: bits)), "\(bits)")

            let isNaN = bits & 0x7fff > 0x7c00
            let roundedBack = Float16Bits(value).bitPattern
            #expect(roundedBack == (isNaN ? bits & 0x8000 | 0x7e00 : bits), "\(bits)")
        }
    }

    // Halfway between each two float16s, the float32 rounds to the one whose
    // last bit is 0, and the float32s on either side of it to the nearer one,
    // from 0 and 2^-24, whose halfway 2^-25 rounds to 0, up to 65,504 and
    // 2^16, whose halfway 65,520 rounds to infinity, and the same negated
    @Test func roundsToTheNearestFloat16AndHalfwayToTheEvenOne() {
        for bits in UInt16(0)...0x7bff {
            let below = float16Value(of: bits)
            let above = bits == 0x7bff ? 65_536 : float16Value(of: bits + 1)
            // Exact, since a float32 holds a float16's significand and a bit
            let halfway = Float((below + above) / 2)
            let even = bits & 1 == 0 ? bits : bits + 1

            for sign in [UInt16(0), 0x8000] {
                let negated = sign != 0
                func rounded(_ value: Float) -> UInt16 { Float16Bits(negated ? -value : value).bitPattern }

                #expect(rounded(halfway) == sign | even, "\(halfway)")
                #expect(rounded(halfway.nextDown) == sign | bits, "\(halfway.nextDown)")
                #expect(rounded(halfway.nextUp) == sign | (bits + 1), "\(halfway.nextUp)")
            }
        }
    }

    @Test func roundsSignedZerosInfinitiesAndTheLimits() {
        let cases: [(Float, UInt16)] = [
            (0, 0x0000),
            (-0.0, 0x8000),
            (.infinity, 0x7c00),
            (-.infinity, 0xfc00),
            (65_504, 0x7bff),
            (-65_504, 0xfbff),
            (65_519.996, 0x7bff),
            (65_520, 0x7c00),
            (-65_520, 0xfc00),
            (.greatestFiniteMagnitude, 0x7c00),
            (-.greatestFiniteMagnitude, 0xfc00),
            (0x1p-14, 0x0400),
            (0x1p-24, 0x0001),
            (-0x1p-24, 0x8001),
            (0x3ffp-24, 0x03ff),
            (0x1p-25, 0x0000),
            (-0x1p-25, 0x8000),
            (.leastNormalMagnitude, 0x0000),
            (-.leastNonzeroMagnitude, 0x8000),
            (1, 0x3c00),
            (0.1, 0x2e66),
        ]

        for (value, bits) in cases {
            #expect(Float16Bits(value).bitPattern == bits, "\(value)")
        }
    }

    // Whatever its payload, quiet or signaling, a NaN rounds to the quiet NaN
    // 0x7e00, or 0xfe00 when its sign bit is set
    @Test func roundsEveryNaNToTheQuietNaNOfItsSign() {
        let nans: [UInt32] = [0x7fc0_0000, 0x7fc0_0001, 0x7f80_0001, 0x7fbf_ffff, 0x7fff_ffff, 0x7fe0_2000]

        for nan in nans {
            #expect(Float16Bits(Float(bitPattern: nan)).bitPattern == 0x7e00, "\(nan)")
            #expect(Float16Bits(Float(bitPattern: nan | 0x8000_0000)).bitPattern == 0xfe00, "\(nan)")
        }
        #expect(Float16Bits(.nan).bitPattern == 0x7e00)
        #expect(Float16Bits(-.nan).bitPattern == 0xfe00)
        #expect(Float16Bits(.signalingNaN).bitPattern == 0x7e00)
    }

    #if !((os(macOS) || targetEnvironment(macCatalyst)) && arch(x86_64))
        // The conversion that the runtime compiled, its own with
        // TAFLA_PORTABLE, agrees with Swift's Float16, but for the NaNs that
        // Float16 keeps the payload of, of float32s across their range
        @Test func convertsAsSwiftsFloat16Converts() {
            for high in stride(from: UInt32(0), through: 0xffff, by: 1) {
                let value = Float(bitPattern: high << 16 | (high &* 0x9e37) & 0xffff)
                let native = Float16(value).bitPattern
                let expected = native & 0x7fff > 0x7c00 ? native & 0x8000 | 0x7e00 : native
                #expect(Float16Bits(value).bitPattern == expected, "\(value.bitPattern)")
            }

            for bits in UInt16.min...UInt16.max {
                let native = Float(Float16(bitPattern: bits))
                #expect(sameFloat(Float(Float16Bits(bitPattern: bits)), Double(native)), "\(bits)")
            }
        }
    #endif

    @Test func describesItsValue() {
        #expect(Float16Bits(1.5).description == "1.5")
        #expect(Float16Bits(-0.0).description == "-0.0")
        #expect(Float16Bits(bitPattern: 0x7e00).description == "nan")
    }

    // A float16 field holds the 2 bytes of the float16 that its value rounds
    // to, unpadded, and an array of them is aligned to 2 from the table's
    // start, as the builder, the item, the sizer and writer, and the struct
    // writer write them, and as the reader reads them back
    @Test func writesFloat16sAndArraysOfThemAlignedTo2() throws {
        var builder = try TableBuilder(fields: 5)
        try builder.setUInt8(7)
        try builder.setFloat16(0.1)
        try builder.setFloat16Array([1.5, -.nan, 65_520])
        try builder.setFloat16Array([])
        try builder.setTable(fields: 1) { item throws(BuildError) in
            try item.setFloat16Array([-0.0])
        }
        let bytes = try builder.bytes()

        // Five offsets, the uint8 at 20 and the float16 at 21, unpadded, a
        // byte of padding and the count at 24, the float16s at 28, aligned,
        // the empty array, and the nested table's offset, count and float16
        let expected: [UInt8] =
            [7, 0x66, 0x2e, 0, 3, 0, 0, 0, 0x00, 0x3e, 0x00, 0xfe, 0x00, 0x7c, 0, 0, 0, 0]
            + [4, 0, 0, 0, 1, 0, 0, 0, 0x00, 0x80]
        #expect(bytes[20...] == expected[...])

        var sizer = try TableSizer(fields: 5)
        sizer.addUInt8()
        sizer.addFloat16()
        sizer.addFloat16Array(count: 3)
        sizer.addFloat16Array(count: 0)
        sizer.addTable(alignment: .two)
        let parent = sizer.startTable(fields: 1)
        sizer.addFloat16Array(count: 1)
        sizer.endTable(parent)
        let written = try sizer.bytes { writer in
            writer.setUInt8(0, 7)
            writer.setFloat16(1, 0.1)
            writer.setFloat16Array(2, [1.5, -.nan, 65_520])
            writer.setFloat16Array(3, [])
            writer.setTable(4, alignment: .two)
            let parent = writer.startTable(fields: 1)
            writer.setFloat16Array(0, [-0.0])
            writer.endTable(parent)
        }
        #expect(written == bytes)

        try withSpan(of: bytes) { bytes throws in
            let reader = TableReader(bytes)
            #expect(try reader.float16(at: reader.rootOffset(1)) == 0.0999755859375)

            let values = try reader.float16Array(at: reader.rootOffset(2))
            #expect(values.count == 3)
            #expect(Float(values[0]) == 1.5)
            #expect(Float(values[1]).isNaN && Float(values[1]).sign == .minus)
            #expect(Float(values[2]) == .infinity)
            #expect(try reader.float16Array(at: reader.rootOffset(3)).isEmpty)

            let nested = try reader.rootOffset(4)
            let inner = try reader.float16Array(at: reader.fieldOffset(0, inTableAt: nested))
            #expect(Array(inner) == [Float16Bits(bitPattern: 0x8000)])
        }
    }

    // In place where they're aligned in memory on a little-endian host, and
    // read one by one wherever they lie
    @Test func readsArraysOfFloat16sInPlaceOrWhereverTheyLie() throws {
        var builder = try TableBuilder(fields: 1)
        try builder.setFloat16Array([1, -2, 0x1p-24])
        let bytes = try builder.bytes()

        for byteOffset in 0..<4 {
            try withSpan(of: bytes, atByteOffset: byteOffset) { bytes throws in
                let reader = TableReader(bytes)
                let values = try reader.float16Array(at: reader.rootOffset(0))

                #expect(values.indices.map { Float(values[$0]) } == [1, -2, 0x1p-24])
                #expect(Array(values).map(\.bitPattern) == [0x3c00, 0xc000, 0x0001])
                #expect((values.span != nil) == (byteOffset % 2 == 0 && littleEndianHost))
            }
        }
    }

    // Float16Bits are written as their bits, unconverted, NaNs' payloads too,
    // as an array of them and as scalars
    @Test func writesFloat16BitsAsTheirBits() throws {
        let bits: [Float16Bits] = [Float16Bits(bitPattern: 0x7c01), Float16Bits(bitPattern: 0xfd55)]

        var builder = try TableBuilder(fields: 2)
        try builder.setArray(bits)
        try builder.setScalar(Float16Bits(bitPattern: 0x7fff))

        var sizer = try TableSizer(fields: 2)
        sizer.addArray(count: 2, of: Float16Bits.self)
        sizer.addFloat16()
        let written = try sizer.bytes { writer in
            writer.setArray(0, bits)
            writer.setScalar(1, Float16Bits(bitPattern: 0x7fff))
        }

        #expect(try builder.bytes()[8...] == [2, 0, 0, 0, 0x01, 0x7c, 0x55, 0xfd, 0xff, 0x7f])
        #expect(written == (try builder.bytes()))
    }
}

/// Whether the host is little-endian, without TAFLA_PORTABLE, which reads
/// arrays as a big-endian host does
let littleEndianHost: Bool = {
    #if _endian(little) && !TAFLA_PORTABLE
        true
    #else
        false
    #endif
}()

/// The value of a float16's bits, computed from its sign, exponent and
/// fraction, apart from the runtime: NaN for a NaN, of its sign
func float16Value(of bits: UInt16) -> Double {
    let sign: Double = bits & 0x8000 == 0 ? 1 : -1
    let exponent = Int(bits >> 10 & 0x1f)
    let fraction = Double(bits & 0x3ff)

    switch exponent {
    case 0x1f where fraction == 0: return sign * .infinity
    case 0x1f: return bits & 0x8000 == 0 ? .nan : -.nan
    case 0: return sign * fraction * 0x1p-24
    default: return sign * (1 + fraction / 1024) * Double(sign: .plus, exponent: exponent - 15, significand: 1)
    }
}

/// Whether a float is `expected`, which a float holds: by its bits, or a NaN
/// of the same sign
func sameFloat(_ value: Float, _ expected: Double) -> Bool {
    expected.isNaN
        ? value.isNaN && value.sign == expected.sign
        : value.bitPattern == Float(expected).bitPattern
}

/// The bytes of `value` rounded to a float16 by each float16 setter: the
/// builder's and the writer's, as a field and as an array's only element, as
/// a struct's scalar, and of `Float16Bits`
func float16Writes(of value: Float) throws -> [[UInt8]] {
    var builder = try TableBuilder(fields: 2)
    try builder.setFloat16(value)
    try builder.setFloat16Array([value])

    var sizer = try TableSizer(fields: 3)
    sizer.addFloat16()
    sizer.addFloat16Array(count: 1)
    sizer.addStruct(size: 2)
    let written = try sizer.bytes { writer in
        writer.setFloat16(0, value)
        writer.setFloat16Array(1, [value])
        writer.setStruct(2)
        writer.writeStruct(size: 2).store(Float16Bits(value), at: 0)
    }

    let bits = Float16Bits(value).bitPattern
    return try float16Fields(of: builder.bytes(), count: 2) + float16Fields(of: written, count: 3)
        + [littleEndianBytes(bits)]
}

/// The two bytes of each field of a table of `count` fields, of a float16,
/// an array of one float16, and a struct of one
private func float16Fields(of bytes: [UInt8], count: Int) throws -> [[UInt8]] {
    let positions = try withSpan(of: bytes) { span throws in
        let reader = TableReader(span)
        return try (0..<count).map { index throws in try reader.rootOffset(index) + (index == 1 ? 4 : 0) }
    }

    return positions.map { Array(bytes[$0..<$0 + 2]) }
}
