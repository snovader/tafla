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

// The length of each shape's table, which TypeScript's and Python's suites
// write too, so that a shape that writes the same values in another
// structure fails
var lengths = map[string]int{
	"chain of 10 tables":                   1_228,
	"chain of 200 tables":                  22_508,
	"chain of 400 tables":                  44_908,
	"deep tree (depth 12, fanout 2)":       294_888,
	"wide tree (depth 4, fanout 10)":       542_216,
	"vector of 100,000 tables of a uint32": 1_200_008,
	"vector of 5,000 tables of a string":   1_600_008,

	"vector of 5,000 tables of 32 B":             180_008,
	"vector of 1,000 tables of 512 B":            516_008,
	"rejected vector of 2,000 tables of 1,000 B": 0,
}

func TestEachShapeWritesItsLength(t *testing.T) {
	if len(nesting.Shapes) != len(lengths) {
		t.Errorf("%d shapes have %d lengths", len(nesting.Shapes), len(lengths))
	}

	for _, shape := range nesting.Shapes {
		written, err := shape.Ways[0].Write()
		if err != nil {
			t.Fatal(err)
		}

		length, ok := lengths[shape.Name]
		if !ok {
			t.Errorf("%s: has no length", shape.Name)
		} else if len(written) != length {
			t.Errorf("%s: wrote %d bytes, rather than %d", shape.Name, len(written), length)
		}
	}
}

// The table of each shape ends with the last value of its innermost table,
// a leaf or the last item, which Read checks. A rejected shape writes no
// table.
func TestReadRejectsAChangedLastValue(t *testing.T) {
	for _, shape := range nesting.Shapes {
		if shape.Rejected {
			continue
		}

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
