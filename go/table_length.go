package tafla

// How TableBuilder and TableSizer count a field's bytes.
//
// The builder counts from its table's start in uint32, and checks each field
// as it's set; the sizer counts absolute positions in uint64, up to past, and
// checks the root's fields later. Both pass these functions offsets and
// lengths small enough that their sums don't wrap a uint64: the builder's
// lengths of slices and offsets within a table, and the sizer's lengths up to
// past.

// past is a length past any table, which the sizer counts lengths up to, as
// stringVectorBytes counts strings up to it, so that they neither wrap nor
// saturate at the limit of a uint64: a count or length that isn't a slice's,
// such as a negative one, counts as past, and a sum of two lengths up to past
// doesn't wrap. Counting up to it rather than saturating each sum keeps the
// methods that add fields cheap enough to inline.
const past = 1 << 62

// arrayBytes returns the bytes of an array field of byteLength bytes of
// elements, at offset from its table's start: its count of width bytes, the
// padding that aligns its elements to alignment from the table's start, and
// its elements.
func arrayBytes(offset, width, byteLength uint64, alignment Alignment) uint64 {
	return width + alignment.padding(offset+width) + byteLength
}

// vectorBytes returns the bytes of a vector of count items before its items:
// its count and the end of each item, of width bytes each. count is at most
// a slice's length, or past/8, so that the product doesn't wrap.
func vectorBytes(count, width uint64) uint64 {
	return (count + 1) * width
}

// stringVectorBytes returns the bytes of a vector of strings: its count and
// the end of each string, of width bytes each, and the strings' bytes, which
// it counts up to past.
func stringVectorBytes(values []string, width uint64) uint64 {
	length := uint64(0)
	for _, value := range values {
		length = min(length+uint64(len(value)), past)
	}

	return vectorBytes(uint64(len(values)), width) + length
}
