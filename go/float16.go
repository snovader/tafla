package tafla

import "math"

// Float16 is the bits of an IEEE 754 binary16, a float16: a sign bit, 5 bits
// of exponent and 10 of fraction. Go has no float16 of its own, so the
// runtime reads and writes a float16 field as a float32, which holds every
// float16 exactly, and an array of float16s as Float16s, which
// [TableReader.GetFloat16Array] reads in place, as it reads other arrays.
// [Float16.Float32] widens a Float16, and [Float16FromFloat32] rounds a
// float32 to one.
//
// Writers write a Float16 as its bits, unconverted, a NaN's payload too, as
// they write an array's elements.
type Float16 uint16

// Float16FromFloat32 rounds value to the nearest float16, and to the one
// whose last bit is 0 when it lies halfway between two, as IEEE 754's
// default rounding does. A float16 holds a value within its range exactly
// when it can, and:
//
//   - A magnitude of 65,520 or more, halfway from the largest float16,
//     65,504, to 2^16, rounds to the infinity of its sign, as the infinities
//     do.
//   - A magnitude below the smallest normal float16, 2^-14, rounds to a
//     subnormal one, a multiple of 2^-24, and one of at most 2^-25 to the
//     zero of its sign. -0 stays -0.
//   - A NaN is the quiet NaN 0x7e00, or 0xfe00 when its sign bit is set,
//     without its payload.
//
// It's the conversion that SPEC.md gives every writer of a float16, which
// the setters of float16 fields use.
func Float16FromFloat32(value float32) Float16 {
	bits := math.Float32bits(value)
	sign := uint16(bits>>16) & 0x8000
	magnitude := bits &^ (1 << 31)

	switch {
	case magnitude > 0x7f80_0000:
		// An exponent of all ones and a fraction, which only a NaN has
		return Float16(sign | 0x7e00)
	case magnitude >= 0x477f_f000:
		// 65,520, and past it
		return Float16(sign | 0x7c00)
	case magnitude >= 0x3880_0000:
		// A normal float16, from 2^-14: the exponent's bias goes from 127 to
		// 15, and the 13 bits of fraction that it drops round it, past half
		// up, and at half to the even one. A carry out of the fraction goes
		// into the exponent, as it should.
		rebiased := magnitude - (127-15)<<23
		rounded := rebiased + 0xfff + (rebiased>>13)&1
		return Float16(sign | uint16(rounded>>13))
	case magnitude > 0x3300_0000:
		// A subnormal float16, which counts 2^-24s, above 2^-25: the
		// significand, with its leading 1, shifted right by 14 to 24 bits,
		// the further the smaller its exponent, and rounded as above. The
		// largest round up to the smallest normal float16, 0x0400.
		shift := 126 - magnitude>>23
		significand := magnitude&0x7f_ffff | 0x80_0000
		half := uint32(1) << (shift - 1)
		rest := significand & (half<<1 - 1)
		rounded := significand >> shift
		if rest > half || (rest == half && rounded&1 != 0) {
			rounded++
		}
		return Float16(sign | uint16(rounded))
	default:
		// At most 2^-25, half the smallest subnormal float16
		return Float16(sign)
	}
}

// Float32 returns the float16 as a float32, which holds it exactly: a NaN as
// a NaN, with the float16's payload in the top bits of its own.
func (f Float16) Float32() float32 {
	// The exponent and fraction in a float32's place, its exponent's bias
	// going from 15 to 127. Correcting it in two cases, rather than widening
	// each class of float16 on its own, keeps the method within the
	// compiler's budget for inlining, at a cost of 54 of 80 in Go 1.27, so
	// that a loop over an array's elements inlines it.
	bits := uint32(f&0x7fff)<<13 + (127-15)<<23

	switch bits & 0x7f80_0000 {
	case (127 - 15 + 0x1f) << 23:
		// An exponent of all ones, of an infinity or a NaN, which stays all
		// ones
		bits += (0xff - 0x1f - (127 - 15)) << 23
	case (127 - 15) << 23:
		// An exponent of all zeros, of zero or a subnormal float16, which
		// counts 2^-24s: 2^-14 more as a normal float32, and then less,
		// exactly, without arithmetic on a subnormal float32
		bits = math.Float32bits(math.Float32frombits(bits+1<<23) - 0x1p-14)
	}

	return math.Float32frombits(uint32(f&0x8000)<<16 | bits)
}
