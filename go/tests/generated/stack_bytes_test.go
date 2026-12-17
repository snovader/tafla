package generated_test

// Fields() returns the fields that it reads, whose strings and arrays share
// its receiver's bytes. Where nothing else that it reads sends the bytes to
// the heap, Go's compiler finds that they leak only to its result, so that a
// caller that reads a table from bytes on its own stack, and keeps the fields
// there, allocates nothing. A Fields() that filled its struct through a
// pointer, in a function that doesn't inline, would move such bytes to the
// heap on every read.
//
// Not every Fields() keeps the bytes on the stack: one that reads an array of
// other than bytes, a vector or a nested table, or that of a table that
// another table nests, already sends them to the heap. The cases are the
// messages of the example schemas whose Fields() keeps them there.

import (
	"encoding"
	"testing"

	"github.com/snovader/tafla/go/tests/generated/fixed_fields"
	"github.com/snovader/tafla/go/tests/generated/shapes"
)

func TestFieldsReadsBytesOnTheStackWithoutAllocating(t *testing.T) {
	point := marshal(t, shapes.PointFields{X: 1.5, Y: -2, Id: 3, Name: "point"})
	tagged := marshal(t, fixedfields.TaggedFields{Id: 4, Position: fixedfields.Vec2{X: 1, Y: 2}, Label: "tagged"})
	header := marshal(t, fixedfields.HeaderFields{Kind: 5, Length: 6, Values: []byte{7, 8, 9}})
	label := marshal(t, fixedfields.LabelFields{Text: "label"})

	// Each case reads from a buffer of its own, declared in the function
	// that reads it, and passes it to the generated code directly, since
	// passing it to a function value would send it to the heap itself. The
	// messages of uint32 offsets read on Fields()' fast path, and those of
	// uint8 offsets without it.
	cases := []struct {
		name string
		read func() int
	}{
		{"a message of scalars and a string", func() int {
			var buffer [64]byte
			fields, err := shapes.NewPoint(buffer[:copy(buffer[:], point)]).Fields()
			if err != nil {
				panic(err)
			}
			return len(fields.Name)
		}},
		{"a sized, versioned message of uint8 offsets with a struct and a string", func() int {
			var buffer [64]byte
			reader, err := fixedfields.NewTagged(buffer[:copy(buffer[:], tagged)])
			if err != nil {
				panic(err)
			}
			fields, err := reader.Fields()
			if err != nil {
				panic(err)
			}
			return len(fields.Label)
		}},
		{"a message of uint8 offsets with an array of bytes", func() int {
			var buffer [64]byte
			fields, err := fixedfields.NewHeader(buffer[:copy(buffer[:], header)]).Fields()
			if err != nil {
				panic(err)
			}
			return len(fields.Values)
		}},
		{"a message of one string", func() int {
			var buffer [64]byte
			fields, err := fixedfields.NewLabel(buffer[:copy(buffer[:], label)]).Fields()
			if err != nil {
				panic(err)
			}
			return len(fields.Text)
		}},
	}

	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			if test.read() == 0 {
				t.Fatal("read nothing of the bytes")
			}
			if allocations := testing.AllocsPerRun(1_000, func() { test.read() }); allocations != 0 {
				t.Errorf("allocated %v times per read, rather than 0", allocations)
			}
		})
	}
}

// marshal writes fields, which fit in the cases' 64 bytes
func marshal(t *testing.T, fields encoding.BinaryMarshaler) []byte {
	t.Helper()

	table, err := fields.MarshalBinary()
	if err != nil {
		t.Fatal(err)
	}
	if len(table) > 64 {
		t.Fatalf("wrote %d bytes, more than the cases' 64", len(table))
	}

	return table
}
