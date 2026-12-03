package nesting

// The vectors among the shapes that later changes to TableBuilder must
// hold, as table_shapes.go describes them: vectors of many small tables,
// and a vector too long for its table, which the builder rejects.

import (
	"bytes"
	"errors"
	"fmt"
	"strings"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/harness"
)

var (
	// smallTableString is the string of each table of 32 bytes: 16 bytes of
	// ASCII
	smallTableString = strings.Repeat("r", 16)
	// float32Elements is the float32 array of each table of 512 bytes:
	// element j is j + 0.25
	float32Elements = elements(124, func(j int) float32 { return float32(j) + 0.25 })
)

// The vector that the builder rejects: its items' uint16 offsets limit each
// table to 65,535 bytes, and its items, each of rejectedBytes, a uint8
// array of 996 bytes of arrayByte, make it about 2 MB
var (
	uint16Layout  = tafla.TableLayout{}.WithOffsetType(tafla.Uint16)
	rejectedBytes = bytes.Repeat([]byte{arrayByte}, 996)
)

const (
	rejectedItems = 2_000
	// rejectedLength is the length that the rejected vector makes its root:
	// the offset of the root's one field, the vector's count and the end of
	// each item, and the items, each of an offset, its array's count and the
	// array of 996 bytes
	rejectedLength = 2 + 2 + rejectedItems*(2+2+2+996)
)

// vectorShape is a root of one field, a vector of count tables of fields
// fields each: from a builder for each, which fillBuilder fills and the
// root's builder nests with SetVector(), or in place with SetVectorFunc(),
// whose Items fillItem fills with the same values. readItem reads each
// item, which has fields fields.
func vectorShape(
	name string,
	count, fields int,
	fillBuilder func(index int, item *tafla.TableBuilder) error,
	fillItem func(index int, item tafla.Item) error,
	readItem func(index int, item table) error,
) Shape {
	return Shape{
		Name: name,
		Ways: []Way{
			{Builders, func() ([]byte, error) { return vectorFromBuilders(count, fields, fillBuilder) }},
			{InPlace, func() ([]byte, error) { return vectorInPlace(count, fields, fillItem) }},
		},
		read: func(bytes []byte) error {
			return readVector(bytes, count, func(index int, item table) error {
				if err := item.hasFields(fields); err != nil {
					return err
				}
				return readItem(index, item)
			})
		},
	}
}

func vectorFromBuilders(count, fields int, fill func(index int, item *tafla.TableBuilder) error) ([]byte, error) {
	items := make([]tafla.NestedTable, count)
	for index := range items {
		item, err := tafla.NewTableBuilder(fields, tafla.TableLayout{})
		if err != nil {
			return nil, err
		}
		if err := fill(index, item); err != nil {
			return nil, err
		}
		items[index] = item
	}

	return vectorOfBuilders(items)
}

func vectorInPlace(count, fields int, fill func(index int, item tafla.Item) error) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := builder.SetVectorFunc(count, fields, fill); err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// smallTables is a root of a vector of count tables of 32 bytes, each of a
// uint32, its index, and smallTableString
func smallTables(count int) Shape {
	return vectorShape(
		fmt.Sprintf("vector of %s tables of 32 B", harness.Thousands(count)),
		count, 2,
		func(index int, item *tafla.TableBuilder) error {
			return errors.Join(item.SetUint32(uint32(index)), item.SetString(smallTableString))
		},
		func(index int, item tafla.Item) error {
			return errors.Join(item.SetUint32(uint32(index)), item.SetString(smallTableString))
		},
		func(index int, item table) error {
			return errors.Join(
				expect(item, 0, tafla.TableReader.GetUint32, uint32(index)),
				expect(item, 1, tafla.TableReader.GetString, smallTableString),
			)
		},
	)
}

// largeTables is a root of a vector of count tables of 512 bytes, each of a
// uint32, its index, and float32Elements
func largeTables(count int) Shape {
	return vectorShape(
		fmt.Sprintf("vector of %s tables of 512 B", harness.Thousands(count)),
		count, 2,
		func(index int, item *tafla.TableBuilder) error {
			return errors.Join(item.SetUint32(uint32(index)), item.SetFloat32Array(float32Elements))
		},
		func(index int, item tafla.Item) error {
			return errors.Join(item.SetUint32(uint32(index)), item.SetFloat32Array(float32Elements))
		},
		func(index int, item table) error {
			return errors.Join(
				expect(item, 0, tafla.TableReader.GetUint32, uint32(index)),
				expectArray(item, 1, tafla.TableReader.GetFloat32Array, float32Elements),
			)
		},
	)
}

// rejectedVector is a root of uint16 offsets, of a vector of rejectedItems
// tables of 1,000 bytes, each of rejectedBytes, which the builder rejects:
// the items make the table far longer than uint16 offsets reach. Each way
// checks that it's rejected, and writes no bytes.
func rejectedVector() Shape {
	return Shape{
		Name:     fmt.Sprintf("rejected vector of %s tables of 1,000 B", harness.Thousands(rejectedItems)),
		Rejected: true,
		Ways: []Way{
			{Builders, rejectedVectorFromBuilders},
			{InPlace, rejectedVectorInPlace},
		},
		read: readRejected,
	}
}

func rejectedVectorFromBuilders() ([]byte, error) {
	items := make([]tafla.NestedTable, rejectedItems)
	for index := range items {
		item, err := tafla.NewTableBuilder(1, uint16Layout)
		if err != nil {
			return nil, err
		}
		if err := item.SetUint8Array(rejectedBytes); err != nil {
			return nil, err
		}
		items[index] = item
	}

	root, err := tafla.NewTableBuilder(1, uint16Layout)
	if err != nil {
		return nil, err
	}

	return rejected(root.SetVector(items...))
}

func rejectedVectorInPlace() ([]byte, error) {
	root, err := tafla.NewTableBuilder(1, uint16Layout)
	if err != nil {
		return nil, err
	}

	return rejected(root.SetVectorFunc(rejectedItems, 1, func(_ int, item tafla.Item) error {
		return item.SetUint8Array(rejectedBytes)
	}))
}

// rejected returns no bytes and no error once err is the builder's error
// for a table too long for uint16 offsets, for the root's one field and
// rejectedLength, and an error otherwise: err, such as an item's own, or
// that the builder wrote the table
func rejected(err error) ([]byte, error) {
	if isRejection(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("the builder failed other than as a root too long for uint16 offsets at %d bytes: %w", rejectedLength, err)
	}

	return nil, errors.New("the builder wrote a vector too long for uint16 offsets")
}

// isRejection reports whether err is the builder's error for the rejected
// vector's root: too long for uint16 offsets, with its one field, at
// rejectedLength
func isRejection(err error) bool {
	var buildError *tafla.BuildError
	if !errors.As(err, &buildError) {
		return false
	}

	return buildError.Kind == tafla.TooLong && buildError.OffsetType == tafla.Uint16 &&
		buildError.Index == 0 && buildError.Length == rejectedLength
}

// readRejected checks that a way of the rejected vector wrote no bytes
func readRejected(bytes []byte) error {
	if len(bytes) != 0 {
		return fmt.Errorf("wrote %d bytes of a table that the builder rejects", len(bytes))
	}

	return nil
}
