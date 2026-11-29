package tafla_test

// Float16FromFloat32 rounds as SPEC.md's float16 section says: to the
// nearest float16, ties to even, to infinity from 65,520, to subnormals and
// the zeros of their sign, and a NaN to the quiet NaN of its sign. Float32
// widens every float16 exactly. The tests compare both with models of their
// own, over every float16 and over float32s of every class, and with bits.

import (
	"math"
	"slices"
	"sort"
	"testing"
	"unsafe"

	tafla "github.com/snovader/tafla/go"
	"pgregory.net/rapid"
)

// float16Value is the value of a float16's bits, from its sign, exponent and
// fraction, as a float64, which holds it exactly, or NaN
func float16Value(bits uint16) float64 {
	sign := 1.0
	if bits&0x8000 != 0 {
		sign = -1
	}
	exponent := int(bits>>10) & 0x1f
	fraction := float64(bits & 0x3ff)

	switch exponent {
	case 0x1f:
		if fraction != 0 {
			return math.NaN()
		}
		return math.Inf(int(sign))
	case 0:
		return sign * math.Ldexp(fraction, -24)
	default:
		return sign * math.Ldexp(1024+fraction, exponent-25)
	}
}

// widenedBits are the bits of the float32 that a float16 widens to: its
// value, and a NaN's sign and payload, in the top bits of its own
func widenedBits(bits uint16) uint32 {
	value := float16Value(bits)
	if math.IsNaN(value) {
		return uint32(bits&0x8000)<<16 | 0x7f80_0000 | uint32(bits&0x3ff)<<13
	}

	// Exact, since a float32 holds every float16
	return math.Float32bits(float32(value))
}

func TestWidensEveryFloat16ExactlyToAFloat32(t *testing.T) {
	for bits := range math.MaxUint16 + 1 {
		widened := tafla.Float16(bits).Float32()
		if math.Float32bits(widened) != widenedBits(uint16(bits)) {
			t.Fatalf("widened %#04x to %#08x rather than %#08x", bits, math.Float32bits(widened), widenedBits(uint16(bits)))
		}
	}
}

func TestRoundsEveryFloat16BackToItsBitsButNaNs(t *testing.T) {
	for bits := range math.MaxUint16 + 1 {
		f := tafla.Float16(bits)
		rounded := tafla.Float16FromFloat32(f.Float32())

		expected := f
		if math.IsNaN(float16Value(uint16(bits))) {
			expected = f&0x8000 | 0x7e00
		}
		if rounded != expected {
			t.Fatalf("rounded %#04x back to %#04x", bits, rounded)
		}
	}
}

// finiteFloat16s are the values of the finite float16s, in order, -0 before
// 0, which nearestFloat16 searches
var finiteFloat16s = func() []uint16 {
	var finite []uint16
	for bits := range math.MaxUint16 + 1 {
		if bits&0x7c00 != 0x7c00 {
			finite = append(finite, uint16(bits))
		}
	}
	sort.Slice(finite, func(i, j int) bool {
		a, b := float16Value(finite[i]), float16Value(finite[j])
		return a < b || (a == b && math.Signbit(a) && !math.Signbit(b))
	})
	return finite
}()

// nearestFloat16 is a model of the rounding: the float16 nearest a finite,
// non-zero value, of its two neighbours, the one whose last bit is 0 on a
// tie, past 65,504 infinity from halfway to 2^16, and a zero of its sign
func nearestFloat16(value float64) uint16 {
	if math.Abs(value) >= 65520 {
		if value < 0 {
			return 0xfc00
		}
		return 0x7c00
	}

	above := sort.Search(len(finiteFloat16s), func(i int) bool {
		return float16Value(finiteFloat16s[i]) >= value
	})
	candidates := []uint16{finiteFloat16s[max(above-1, 0)], finiteFloat16s[min(above, len(finiteFloat16s)-1)]}
	nearest := candidates[0]
	for _, candidate := range candidates[1:] {
		distance := math.Abs(float16Value(candidate) - value)
		best := math.Abs(float16Value(nearest) - value)
		if distance < best || (distance == best && candidate&1 == 0) {
			nearest = candidate
		}
	}

	// Zero has the value's sign
	if nearest&0x7fff == 0 {
		nearest = 0
		if math.Signbit(value) {
			nearest = 0x8000
		}
	}

	return nearest
}

// Of float32s from any bits, and the float16s' neighbours, ties and halves
func TestRoundsAFloat32ToTheNearestFloat16TiesToEven(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		value := rapid.OneOf(
			rapid.Map(rapid.Uint32(), math.Float32frombits),
			// Near a float16, and halfway between it and the next
			rapid.Custom(func(t *rapid.T) float32 {
				f := tafla.Float16(rapid.Uint16().Draw(t, "float16"))
				bits := math.Float32bits(f.Float32()) + uint32(rapid.IntRange(-2, 2).Draw(t, "steps"))<<12
				return math.Float32frombits(bits + uint32(rapid.IntRange(-1, 1).Draw(t, "nudge")))
			}),
			// Of the magnitudes that round to subnormal float16s and zero
			rapid.Map(rapid.Uint32Range(0x3000_0000, 0x3900_0000), math.Float32frombits),
		).Draw(t, "value")

		rounded := tafla.Float16FromFloat32(value)
		switch {
		case math.IsNaN(float64(value)):
			if expected := tafla.Float16(math.Float32bits(value)>>16&0x8000 | 0x7e00); rounded != expected {
				t.Fatalf("rounded %#08x to %#04x rather than %#04x", math.Float32bits(value), rounded, expected)
			}
		case math.IsInf(float64(value), 0):
			if rounded.Float32() != value {
				t.Fatalf("rounded %v to %#04x", value, rounded)
			}
		default:
			if expected := tafla.Float16(nearestFloat16(float64(value))); rounded != expected {
				t.Fatalf("rounded %v (%#08x) to %#04x rather than %#04x", value, math.Float32bits(value), rounded, expected)
			}
		}
	})
}

func TestRoundsTheLimitsOfEachClassOfFloat16(t *testing.T) {
	for _, test := range []struct {
		name  string
		value float32
		bits  tafla.Float16
	}{
		{"0", 0, 0x0000},
		{"-0", float32(math.Copysign(0, -1)), 0x8000},
		{"1", 1, 0x3c00},
		{"the largest float16", 65504, 0x7bff},
		{"just below halfway past it", math.Nextafter32(65520, 0), 0x7bff},
		{"halfway past it", 65520, 0x7c00},
		{"halfway past it, negative", -65520, 0xfc00},
		{"the largest float32", math.MaxFloat32, 0x7c00},
		{"infinity", float32(math.Inf(1)), 0x7c00},
		{"-infinity", float32(math.Inf(-1)), 0xfc00},
		{"the smallest normal float16", 0x1p-14, 0x0400},
		{"the largest subnormal float16", 0x3ffp-24, 0x03ff},
		{"halfway between them", 0x7ffp-25, 0x0400},
		{"the smallest subnormal float16", 0x1p-24, 0x0001},
		{"a tie between subnormals, down to the even one", 0x5p-25, 0x0002},
		{"a tie between subnormals, up to the even one", 0x3p-25, 0x0002},
		{"half the smallest subnormal", 0x1p-25, 0x0000},
		{"just past half of it", math.Nextafter32(0x1p-25, 1), 0x0001},
		{"half of it, negative", -0x1p-25, 0x8000},
		{"the smallest float32", math.SmallestNonzeroFloat32, 0x0000},
		{"a tie, down to the even one", 1 + 0x1p-11, 0x3c00},
		{"a tie, up to the even one", 1 + 0x3p-11, 0x3c02},
		{"2,049, a tie down", 2049, 0x6800},
		{"2,051, a tie up", 2051, 0x6802},
	} {
		if rounded := tafla.Float16FromFloat32(test.value); rounded != test.bits {
			t.Errorf("%s: rounded %v to %#04x rather than %#04x", test.name, test.value, rounded, test.bits)
		}
	}
}

func TestRoundsANaNToTheQuietNaNOfItsSignWithoutItsPayload(t *testing.T) {
	for _, test := range []struct {
		bits     uint32
		expected tafla.Float16
	}{
		{0x7fc0_0000, 0x7e00}, // the quiet NaN
		{0xffc0_0000, 0xfe00}, // of the other sign
		{0x7f80_0001, 0x7e00}, // signaling, with a payload that a float16 can't hold
		{0x7fa0_2000, 0x7e00}, // with a payload in the bits that a float16 holds
		{0xffff_ffff, 0xfe00}, // negative, with every bit of payload
	} {
		if rounded := tafla.Float16FromFloat32(math.Float32frombits(test.bits)); rounded != test.expected {
			t.Errorf("rounded %#08x to %#04x rather than %#04x", test.bits, rounded, test.expected)
		}
	}
}

// The setters of fields round, and those of arrays write Float16s as their
// bits, a NaN's payload too, which the getters read back in place
func TestWritesFloat16FieldsRoundedAndArraysAsTheirBits(t *testing.T) {
	signalingNaN := math.Float32frombits(0xff80_0001)
	bits := []tafla.Float16{0x7d01, 0xffff, 0x3c00, 0x0001}

	builder := must(tafla.NewTableBuilder(3, tafla.TableLayout{}))
	check(t, builder.SetFloat16(65520))
	check(t, builder.SetFloat16(signalingNaN))
	check(t, builder.SetFloat16Array(bits))
	built := must(builder.Bytes())

	sizer := must(tafla.NewTableSizer(3, tafla.TableLayout{}))
	sizer.AddFloat16()
	sizer.AddFloat16()
	sizer.AddFloat16Array(len(bits))
	writer := must(sizer.Writer())
	writer.SetFloat16(0, 65520)
	writer.SetFloat16(1, signalingNaN)
	writer.SetFloat16Array(2, bits)
	written := must(writer.Bytes())

	// The offsets, 12, 14 and 16, infinity and the negative quiet NaN, the
	// array's count, and its elements, aligned to 2 without padding
	expected := []byte{
		12, 0, 0, 0, 14, 0, 0, 0, 16, 0, 0, 0,
		0x00, 0x7c, 0x00, 0xfe,
		4, 0, 0, 0, 0x01, 0x7d, 0xff, 0xff, 0x00, 0x3c, 0x01, 0x00,
	}
	if !slices.Equal(built, expected) || !slices.Equal(written, expected) {
		t.Fatalf("built % x and wrote % x", built, written)
	}

	reader := tafla.NewTableReader(built, tafla.TableLayout{})
	if value := must(reader.GetFloat16(must(reader.RootOffset(0)))); !math.IsInf(float64(value), 1) {
		t.Errorf("read %v", value)
	}
	if value := must(reader.GetFloat16(must(reader.RootOffset(1)))); math.Float32bits(value) != 0xffc0_0000 {
		t.Errorf("read %#08x", math.Float32bits(value))
	}

	view := must(reader.GetFloat16Array(must(reader.RootOffset(2))))
	if read := view.Append(nil); !slices.Equal(read, bits) {
		t.Errorf("read %#04x", read)
	}
	if values, ok := view.AsSlice(); ok && unsafe.Pointer(&values[0]) != unsafe.Pointer(&built[20]) {
		t.Errorf("the elements % x are a copy", view.Bytes())
	}
	if value := view.At(2).Float32(); value != 1 {
		t.Errorf("read %v", value)
	}
}

func TestReadsAnEmptyArrayOfFloat16s(t *testing.T) {
	builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	check(t, builder.SetFloat16Array(nil))
	built := must(builder.Bytes())

	if !slices.Equal(built, []byte{4, 0, 0, 0, 0, 0, 0, 0}) {
		t.Fatalf("built % x", built)
	}

	reader := tafla.NewTableReader(built, tafla.TableLayout{})
	if view := must(reader.GetFloat16Array(must(reader.RootOffset(0)))); view.Len() != 0 {
		t.Fatalf("read %d elements", view.Len())
	}
}

// After a uint8, an array of float16s is padded by a byte, so that its
// elements lie at a multiple of 2 from the table's start, and is read at any
// address, element by element where it isn't aligned in memory
func TestAlignsArraysOfFloat16sTo2AndReadsThemUnaligned(t *testing.T) {
	builder := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
	check(t, builder.SetUint8(7))
	check(t, builder.SetFloat16Array([]tafla.Float16{0xbe00, 0x0001}))
	built := must(builder.Bytes())

	expected := []byte{8, 0, 0, 0, 10, 0, 0, 0, 7, 0, 2, 0, 0, 0, 0x00, 0xbe, 0x01, 0x00}
	if !slices.Equal(built, expected) {
		t.Fatalf("built % x", built)
	}

	for byteOffset := range 8 {
		backing := make([]byte, byteOffset+len(built))
		copy(backing[byteOffset:], built)
		reader := tafla.NewTableReader(backing[byteOffset:], tafla.TableLayout{})

		view := must(reader.GetFloat16Array(must(reader.RootOffset(1))))
		var values []float32
		for value := range view.Values() {
			values = append(values, value.Float32())
		}
		if !slices.Equal(values, []float32{-1.5, 0x1p-24}) {
			t.Errorf("read %v at %d", values, byteOffset)
		}
	}
}
