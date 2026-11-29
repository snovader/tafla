package nesting

import (
	"fmt"
	"math"

	tafla "github.com/snovader/tafla/go"
)

// table reads the fields of a table in the default layout: a root, or a
// vector's item read as bytes of its own, whose fields RootOffset finds, or
// a table nested in one at position, whose fields FieldOffset finds
type table struct {
	reader   tafla.TableReader
	position int
	root     bool
}

// tableOf returns the table of bytes, which starts at their start
func tableOf(bytes []byte) table {
	return table{reader: tafla.NewTableReader(bytes, tafla.TableLayout{}), root: true}
}

func (t table) offset(index int) (int, error) {
	if t.root {
		return t.reader.RootOffset(index)
	}

	return t.reader.FieldOffset(t.position, index)
}

// nested returns the table nested in field index
func (t table) nested(index int) (table, error) {
	position, err := t.offset(index)
	return table{reader: t.reader, position: position}, err
}

// itemOf returns item index of a vector, read in place
func itemOf(vector tafla.Vector, index int) (table, error) {
	bytes, err := vector.GetInPlace(index)
	return tableOf(bytes), err
}

// hasFields checks that the table's first value follows its offsets, as it
// does in a table of count fields whose first value needs no padding, so
// that a table of another number of fields fails
func (t table) hasFields(count int) error {
	first, err := t.offset(0)
	if err != nil {
		return err
	}
	if first != t.position+4*count {
		return fmt.Errorf("the table at %d has its first value at %d, rather than after %d offsets", t.position, first, count)
	}

	return nil
}

// alignedTo checks that the table starts at a multiple of alignment bytes
// from the bytes' start
func (t table) alignedTo(alignment int) error {
	if t.position%alignment != 0 {
		return fmt.Errorf("the table at %d isn't padded to a multiple of %d", t.position, alignment)
	}

	return nil
}

// field reads field index of a table with a getter of TableReader
func field[T any](t table, index int, get func(tafla.TableReader, int) (T, error)) (T, error) {
	position, err := t.offset(index)
	if err != nil {
		var zero T
		return zero, err
	}

	return get(t.reader, position)
}

// expect checks that field index of a table reads as value
func expect[T comparable](t table, index int, get func(tafla.TableReader, int) (T, error), value T) error {
	read, err := field(t, index, get)
	if err != nil {
		return err
	}
	if read != value {
		return fmt.Errorf("field %d of the table at %d reads %v, rather than %v", index, t.position, read, value)
	}

	return nil
}

// expectFloat64 checks that field index of a table reads as the bits of
// value
func expectFloat64(t table, index int, value float64) error {
	read, err := field(t, index, tafla.TableReader.GetFloat64)
	if err != nil {
		return err
	}
	if math.Float64bits(read) != math.Float64bits(value) {
		return fmt.Errorf("field %d of the table at %d reads %v, rather than %v", index, t.position, read, value)
	}

	return nil
}

// vectorOf reads the vector in field index of a table, and checks that it
// holds count items
func vectorOf(t table, index, count int) (tafla.Vector, error) {
	vector, err := field(t, index, tafla.TableReader.GetVector)
	if err != nil {
		return tafla.Vector{}, err
	}
	if vector.Len() != count {
		return tafla.Vector{}, fmt.Errorf("the vector in field %d of the table at %d holds %d items, rather than %d",
			index, t.position, vector.Len(), count)
	}

	return vector, nil
}
