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

// The length of each shape's table, which every language's suite writes,
// so that a shape that writes the same values in another structure fails
var lengths = map[string]int{
	"chain of 10 tables":                   1_228,
	"chain of 200 tables":                  22_508,
	"chain of 400 tables":                  44_908,
	"deep tree (depth 12, fanout 2)":       294_888,
	"wide tree (depth 4, fanout 10)":       542_216,
	"vector of 100,000 tables of a uint32": 1_200_008,
	"vector of 5,000 tables of a string":   1_600_008,
	"padded nesting of depth 1":            104_080,
	"padded nesting of depth 10":           104_224,
	"padded nesting of depth 100":          105_664,
	"padded nesting of depth 400":          110_464,

	"table of 1,000 uint8 arrays of 63 B":        71_004,
	"table of 1,000 uint8 arrays of 255 B":       263_004,
	"table of 100 int16 arrays of 1,000":         200_804,
	"table of 100 float64 arrays of 1,000":       801_216,
	"table of 2,000 strings of 63 B":             142_004,
	"table of 2,000 strings of 64 B":             144_004,
	"table of 2,000 strings of 255 B":            526_004,
	"table of 2,000 strings of 256 B":            528_004,
	"padded document of 1,000 rows":              12_040,
	"table of 16 strings of 8 B":                 260,
	"table of 100 strings of 8 B":                1_604,
	"table of 20,000 strings of 8 B":             320_004,
	"vector of 5,000 tables of 32 B":             180_008,
	"vector of 1,000 tables of 512 B":            516_008,
	"table of 20,000 uint32s":                    160_004,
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
