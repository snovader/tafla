package tafla_test

import (
	"bytes"
	"encoding/binary"
	"math"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
)

// PutElements writes the elements of every type little-endian at the start of
// bytes, wherever they lie in memory, and leaves the bytes after them, and
// panics for bytes that don't hold them all
func TestPutsTheElementsOfEveryTypeAtAnyAlignment(t *testing.T) {
	checkPutElements(t, []int8{math.MinInt8, -1, math.MaxInt8})
	checkPutElements(t, []uint8{0, 1, math.MaxUint8})
	checkPutElements(t, []int16{math.MinInt16, -2, math.MaxInt16})
	checkPutElements(t, []uint16{0x0102, 0, math.MaxUint16})
	checkPutElements(t, []int32{math.MinInt32, -2, math.MaxInt32})
	checkPutElements(t, []uint32{0x01020304, 0, math.MaxUint32})
	checkPutElements(t, []int64{math.MinInt64, -2, math.MaxInt64})
	checkPutElements(t, []uint64{0x0102030405060708, 0, math.MaxUint64})
	checkPutElements(t, []tafla.Float16{0x3c00, 0x8000, 0x7d01})
	checkPutElements(t, []float32{1.5, float32(math.Copysign(0, -1)), math.Float32frombits(tables.QuietNaN32)})
	checkPutElements(t, []float64{1.5, math.Copysign(0, -1), math.Inf(-1)})
}

func checkPutElements[T tafla.Element](t *testing.T, values []T) {
	t.Helper()
	after := []byte{0xa5, 0xa5, 0xa5}

	for count := range len(values) + 1 {
		elements := must(binary.Append(nil, binary.LittleEndian, values[:count]))
		for byteOffset := range 8 {
			dst := tables.AtByteOffset(bytes.Repeat([]byte{0xa5}, len(elements)+len(after)), byteOffset)
			tafla.PutElements(dst, values[:count])
			if !bytes.Equal(dst, append(elements[:len(elements):len(elements)], after...)) {
				t.Errorf("%T at %d: put % x rather than % x", values, byteOffset, dst, elements)
			}
		}

		if count > 0 {
			expectPanic(t, "bytes shorter than the elements", func() {
				tafla.PutElements(make([]byte, len(elements)-1), values[:count])
			})
		}
	}
}
