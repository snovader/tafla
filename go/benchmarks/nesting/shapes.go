// Package nesting holds the tables of nested tables that cmd/nesting times,
// and the two ways that it writes each with TableBuilder: from a builder for
// every table, which its parent nests with SetTable() or SetVector(), and in
// place, with SetTableFunc() or SetVectorFunc(), which record each nested
// table among its parent builder's fields. Both ways write the same bytes.
// Every language's suite of nested builders writes these shapes, with the
// same values.
package nesting

import (
	"bytes"
	"fmt"
)

// Shape is a table of nested tables, and the ways to write it.
type Shape struct {
	Name string
	// Long says that the shape takes long to time, so that cmd/nesting times
	// it only when it's asked to.
	Long bool
	Ways []Way
	// read reads a table of the shape and checks its structure and values
	read func(bytes []byte) error
}

// Way is a way to write a shape's table.
type Way struct {
	Name  string
	Write func() ([]byte, error)
}

// The names of the ways, which name the report's columns
const (
	Builders = "builders"
	InPlace  = "in place"
)

// Shapes are every shape, in the order that reports list them.
var Shapes = []Shape{
	chain(10),
	chain(200),
	long(chain(2_000)),
	tree("deep tree", 12, 2),
	tree("wide tree", 4, 10),
	long(uint32Vector(100_000)),
	stringVector(5_000),
	padded(1),
	padded(10),
	padded(100),
	long(padded(1_000)),
}

// long marks a shape as one that takes long to time
func long(shape Shape) Shape {
	shape.Long = true
	return shape
}

// Read reads a table of the shape, and checks that it has the shape's
// structure and values: how deep its tables nest, how many items each
// vector holds, the fields of each table and every value.
func (s Shape) Read(bytes []byte) error {
	return s.read(bytes)
}

// Check writes the shape's table in each way, and checks that every way
// writes the same bytes, which read back as the shape.
func Check(shape Shape) error {
	var first []byte
	for index, way := range shape.Ways {
		written, err := way.Write()
		if err != nil {
			return fmt.Errorf("%s, %s: %w", shape.Name, way.Name, err)
		}

		if index == 0 {
			if err := shape.Read(written); err != nil {
				return fmt.Errorf("%s, %s: %w", shape.Name, way.Name, err)
			}
			first = written
		} else if !bytes.Equal(written, first) {
			return fmt.Errorf("%s: %s wrote %d bytes that differ from the %d of %s",
				shape.Name, way.Name, len(written), len(first), shape.Ways[0].Name)
		}
	}

	return nil
}
