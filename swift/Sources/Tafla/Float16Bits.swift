/// A `float16`, an IEEE 754 binary16, as a table stores it: its 16 bits,
/// which convert to and from `Float`.
///
/// It's the element of an array of float16s that `ArrayView` reads in place,
/// since Swift's own `Float16` isn't available on every system that the
/// package runs on: not on macOS on x86_64. `Float(_:)` widens one exactly,
/// and `init(_:)` rounds a `Float` to one, as `SPEC.md` describes: to the
/// nearest float16, ties to even, from 65,520 to infinity, and below 2^-14 to
/// subnormals and to zeros of its sign. A NaN is rounded to the quiet NaN
/// `0x7e00`, or `0xfe00` when its sign bit is set, whatever its payload.
/// Where Swift's `Float16` is available, the two convert by their
/// `bitPattern`, unconverted, as `TableBuilder.setArray(_:)` writes
/// `Float16Bits`.
///
/// Two are equal when their bits are, so a NaN equals a NaN of the same bits
/// and -0 doesn't equal 0, as a table's bytes compare.
public struct Float16Bits: Hashable, Sendable, CustomStringConvertible {
    /// The bits: a sign bit, 5 bits of exponent and 10 of fraction
    public var bitPattern: UInt16

    /// The float16 of `bitPattern`, unconverted
    @inlinable
    public init(bitPattern: UInt16) {
        self.bitPattern = bitPattern
    }

    /// The float16 nearest `value`, rounded as the type describes
    @inlinable
    public init(_ value: Float) {
        self.init(bitPattern: float16Bits(of: value))
    }

    /// The value as a `Float`, which writes NaN as `nan`
    public var description: String { Float(self).description }
}

extension Float16Bits: ArrayElement {
    @inlinable
    public init(_taflaBits bits: UInt16) { self.init(bitPattern: bits) }

    @inlinable
    public var _taflaBits: UInt16 { bitPattern }
}

extension Float {
    /// The float16's value, which a `Float` holds exactly. A NaN is a NaN of
    /// the same sign.
    @inlinable
    public init(_ value: Float16Bits) {
        self = float(ofFloat16Bits: value.bitPattern)
    }
}

// The conversions use Swift's Float16 where it's available, which arm64
// converts in an instruction, and convert the bits themselves elsewhere: on
// macOS and Mac Catalyst on x86_64, where the standard library doesn't
// declare it, and with the compilation condition TAFLA_PORTABLE, which
// `swift test -Xswiftc -DTAFLA_PORTABLE` tests on any host.
#if !((os(macOS) || targetEnvironment(macCatalyst)) && arch(x86_64)) && !TAFLA_PORTABLE
    /// The bits of `value` rounded to a float16, with a NaN's as the quiet NaN
    /// of its sign. The conversion keeps the top bits of a NaN's payload,
    /// which are dropped.
    @inlinable
    @inline(__always)
    func float16Bits(of value: Float) -> UInt16 {
        let bits = Float16(value).bitPattern

        // An exponent of all ones with a fraction, which only a NaN has
        return bits & 0x7fff > 0x7c00 ? bits & 0x8000 | 0x7e00 : bits
    }

    /// The `Float` of a float16's bits
    @inlinable
    @inline(__always)
    func float(ofFloat16Bits bits: UInt16) -> Float {
        Float(Float16(bitPattern: bits))
    }
#else
    @inlinable
    @inline(__always)
    func float16Bits(of value: Float) -> UInt16 {
        roundedFloat16Bits(of: value)
    }

    @inlinable
    @inline(__always)
    func float(ofFloat16Bits bits: UInt16) -> Float {
        widenedFloat16(bits)
    }
#endif

/// The bits of `value` rounded to the nearest float16, ties to even, from
/// its bits: those of a float32, a sign bit, 8 bits of exponent, biased by
/// 127, and 23 of fraction
@inlinable
func roundedFloat16Bits(of value: Float) -> UInt16 {
    let bits = value.bitPattern
    let sign = UInt16(truncatingIfNeeded: bits >> 16) & 0x8000
    let magnitude = bits & 0x7fff_ffff

    // Infinity, and NaN, whose payload is dropped
    if magnitude >= 0x7f80_0000 {
        return sign | (magnitude == 0x7f80_0000 ? 0x7c00 : 0x7e00)
    }
    // From 65,520, halfway from the largest float16 to 2^16
    if magnitude >= 0x477f_f000 {
        return sign | 0x7c00
    }
    // From 2^-14, a normal float16, whose exponent is 112 less and fraction
    // 13 bits shorter. Rounding up carries into the exponent, from the
    // largest fraction to the next power of two.
    if magnitude >= 0x3880_0000 {
        let truncated = (magnitude &- 0x3800_0000) >> 13
        return sign | UInt16(truncatingIfNeeded: rounded(truncated, rest: magnitude & 0x1fff, half: 0x1000))
    }
    // At most 2^-25, half the smallest subnormal, to zero
    if magnitude <= 0x3300_0000 {
        return sign
    }

    // A subnormal, a multiple of 2^-24: the significand, with its leading
    // bit, times 2^(exponent - 150), shifted by 14 to 24 bits. Rounding up
    // the largest makes the smallest normal float16, whose bits follow.
    let significand = magnitude & 0x7f_ffff | 0x80_0000
    let shift = 126 &- (magnitude >> 23)
    let rest = significand & (1 << shift &- 1)
    return sign | UInt16(truncatingIfNeeded: rounded(significand >> shift, rest: rest, half: 1 << (shift &- 1)))
}

/// `truncated` rounded to the nearest integer, ties to even, from the bits
/// below it, `rest`, of which `half` is a half
@inlinable
@inline(__always)
func rounded(_ truncated: UInt32, rest: UInt32, half: UInt32) -> UInt32 {
    rest > half || (rest == half && truncated & 1 == 1) ? truncated &+ 1 : truncated
}

/// The `Float` of a float16's bits, from them: a NaN keeps its payload,
/// shifted into the float32's fraction
@inlinable
func widenedFloat16(_ bits: UInt16) -> Float {
    let sign = UInt32(bits & 0x8000) << 16
    let exponent = UInt32(bits >> 10 & 0x1f)
    let fraction = UInt32(bits & 0x3ff)

    switch exponent {
    case 0x1f:
        return Float(bitPattern: sign | 0x7f80_0000 | fraction << 13)
    case 0:
        // A subnormal or zero, a multiple of 2^-24, which a float32 holds
        // exactly
        let magnitude = Float(fraction) * 0x1p-24
        return Float(bitPattern: sign | magnitude.bitPattern)
    default:
        return Float(bitPattern: sign | (exponent &+ 112) << 23 | fraction << 13)
    }
}
