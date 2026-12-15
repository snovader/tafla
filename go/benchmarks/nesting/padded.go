package nesting

import (
	"bytes"
	"errors"
	"fmt"
	"math"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/harness"
)

// The innermost table of padded nesting: an array of four float64s, which
// every table around it needs to be padded to a multiple of 8 for, and
// innermostArrays arrays of 200 bytes, each byte 7
var (
	innermostColumn = []float64{1.5, 1.5, 1.5, 1.5}
	innermostBytes  = bytes.Repeat([]byte{7}, 200)
)

const (
	innermostArrays = 500
	innermostFields = 1 + innermostArrays
)

// padded is a root of a table of level depth, of which each holds a uint8
// of 1 and then the table of the level below it, or for level 0 the
// innermost table. Each of the depth + 2 nested tables is padded to start at
// a multiple of 8, for the innermost table's float64s.
func padded(depth int) Shape {
	return Shape{
		Name: fmt.Sprintf("padded nesting of depth %s", harness.Thousands(depth)),
		Ways: []Way{
			{Builders, func() ([]byte, error) { return paddedFromBuilders(depth) }},
			{InPlace, func() ([]byte, error) { return paddedInPlace(depth) }},
		},
		read: func(bytes []byte) error { return readPadded(bytes, depth) },
	}
}

// paddedFromBuilders writes each table of padded nesting with a builder of
// its own, which the next table's builder nests
func paddedFromBuilders(depth int) ([]byte, error) {
	inner, err := innermostBuilder()
	if err != nil {
		return nil, err
	}

	for range depth + 1 {
		level, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
		if err != nil {
			return nil, err
		}
		if err := errors.Join(level.SetUint8(1), level.SetTable(inner)); err != nil {
			return nil, err
		}
		inner = level
	}

	root, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := root.SetTable(inner); err != nil {
		return nil, err
	}

	return root.Bytes()
}

func innermostBuilder() (*tafla.TableBuilder, error) {
	builder, err := tafla.NewTableBuilder(innermostFields, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	if err := builder.SetFloat64Array(innermostColumn); err != nil {
		return nil, err
	}
	for range innermostArrays {
		if err := builder.SetUint8Array(innermostBytes); err != nil {
			return nil, err
		}
	}

	return builder, nil
}

// paddedInPlace writes padded nesting with the root's builder alone, each
// table nested in place in the one around it
func paddedInPlace(depth int) ([]byte, error) {
	root, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = root.SetTableFunc(2, func(table tafla.Item) error { return levelInPlace(table, depth) })
	if err != nil {
		return nil, err
	}

	return root.Bytes()
}

func levelInPlace(table tafla.Item, level int) error {
	if err := table.SetUint8(1); err != nil {
		return err
	}
	if level > 0 {
		return table.SetTableFunc(2, func(inner tafla.Item) error { return levelInPlace(inner, level-1) })
	}

	return table.SetTableFunc(innermostFields, innermostInPlace)
}

func innermostInPlace(table tafla.Item) error {
	if err := table.SetFloat64Array(innermostColumn); err != nil {
		return err
	}
	for range innermostArrays {
		if err := table.SetUint8Array(innermostBytes); err != nil {
			return err
		}
	}

	return nil
}

func readPadded(bytes []byte, depth int) error {
	// The root's only value is padded, so hasFields doesn't apply
	level, err := tableOf(bytes).nested(0)
	if err != nil {
		return err
	}

	for range depth + 1 {
		err := errors.Join(level.alignedTo(8), level.hasFields(2), expect(level, 0, tafla.TableReader.GetUint8, 1))
		if err != nil {
			return err
		}
		if level, err = level.nested(1); err != nil {
			return err
		}
	}

	if err := errors.Join(level.alignedTo(8), level.hasFields(innermostFields)); err != nil {
		return err
	}

	return readInnermost(level)
}

func readInnermost(innermost table) error {
	column, err := field(innermost, 0, tafla.TableReader.GetFloat64Array)
	if err != nil {
		return err
	}
	if column.Len() != len(innermostColumn) {
		return fmt.Errorf("the innermost table's column holds %d float64s, rather than %d", column.Len(), len(innermostColumn))
	}
	for index, value := range column.All() {
		if math.Float64bits(value) != math.Float64bits(innermostColumn[index]) {
			return fmt.Errorf("float64 %d of the innermost table's column is %v, rather than %v", index, value, innermostColumn[index])
		}
	}

	for index := 1; index <= innermostArrays; index++ {
		array, err := field(innermost, index, tafla.TableReader.GetUint8Array)
		if err != nil {
			return err
		}
		if !bytes.Equal(array, innermostBytes) {
			return fmt.Errorf("array %d of the innermost table isn't 200 bytes of 7", index)
		}
	}

	return nil
}
