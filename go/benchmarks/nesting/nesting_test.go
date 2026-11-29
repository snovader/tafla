package nesting_test

// Every way writes the same bytes of each shape, which read back as the
// shape, as cmd/nesting checks again before timing them

import (
	"testing"

	"github.com/snovader/tafla/go/benchmarks/nesting"
)

func TestEveryWayWritesTheSameTable(t *testing.T) {
	for _, shape := range nesting.Shapes {
		if err := nesting.Check(shape); err != nil {
			t.Error(err)
		}
	}
}

// The table of each shape ends with the last value of its innermost table,
// a leaf or the last item, which Read checks
func TestReadRejectsAChangedLastValue(t *testing.T) {
	for _, shape := range nesting.Shapes {
		written, err := shape.Ways[0].Write()
		if err != nil {
			t.Fatal(err)
		}

		written[len(written)-1] ^= 1
		if err := shape.Read(written); err == nil {
			t.Errorf("%s: read its table with a changed last byte", shape.Name)
		}
	}
}

// Read checks how deep tables nest, how many items each vector holds and
// how many fields each table has, so it rejects every other shape's table
func TestReadRejectsTheOtherShapes(t *testing.T) {
	tables := make([][]byte, len(nesting.Shapes))
	for index, shape := range nesting.Shapes {
		written, err := shape.Ways[0].Write()
		if err != nil {
			t.Fatal(err)
		}
		tables[index] = written
	}

	for index, shape := range nesting.Shapes {
		for other, written := range tables {
			if other != index && shape.Read(written) == nil {
				t.Errorf("%s: read the table of %s", shape.Name, nesting.Shapes[other].Name)
			}
		}
	}
}
