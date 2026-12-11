package nesting

// The shapes of tables that later changes to TableBuilder must hold: tables
// of arrays and strings at the sizes where a builder could switch between
// copying and keeping a value, many short strings and scalars, and a padded
// document. vector_shapes.go holds the vectors among them. Each way sets
// the fields on its own type, a TableBuilder or an Item, so that the timed
// calls are the setters themselves, rather than calls through an interface.

import (
	"bytes"
	"errors"
	"fmt"
	"strings"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/harness"
)

const (
	// arrayByte is the byte of each uint8 array of the tables of arrays
	arrayByte = 9
	// arrayElements is the elements of each array of the tables of arrays of
	// 1,000 elements
	arrayElements = 1_000
	// documentRows is the rows of the padded document
	documentRows = 1_000
)

var (
	// int16Elements is each int16 array of a table: element j is j - 500
	int16Elements = elements(arrayElements, func(j int) int16 { return int16(j - 500) })
	// float64Elements is each float64 array of a table: element j is j + 0.5
	float64Elements = elements(arrayElements, func(j int) float64 { return float64(j) + 0.5 })
	// shortString is the string of each table of short strings: 8 bytes of
	// ASCII
	shortString = strings.Repeat("h", 8)

	// The padded document's values: the uint8 array before it, of one byte,
	// its int32 column, each row's index, and its float64 column, each row's
	// index + 0.5
	documentPrefix = []byte{1}
	documentInts   = elements(documentRows, func(row int) int32 { return int32(row) })
	documentFloats = elements(documentRows, func(row int) float64 { return float64(row) + 0.5 })
)

// elements returns count elements, element j of them element(j)
func elements[T any](count int, element func(j int) T) []T {
	values := make([]T, count)
	for j := range values {
		values[j] = element(j)
	}

	return values
}

// nestedShape is a root of one field, a table of fields fields: from a
// builder of its own, which fillBuilder fills and the root's builder nests
// with SetTable(), or in place with SetTableFunc(), whose Item fillItem
// fills with the same values. readTable reads the nested table, which has
// fields fields.
func nestedShape(
	name string,
	fields int,
	fillBuilder func(table *tafla.TableBuilder) error,
	fillItem func(table tafla.Item) error,
	readTable func(nested table) error,
) Shape {
	return Shape{
		Name: name,
		Ways: []Way{
			{Builders, func() ([]byte, error) { return nestedFromBuilder(fields, fillBuilder) }},
			{InPlace, func() ([]byte, error) { return nestedInPlace(fields, fillItem) }},
		},
		read: func(bytes []byte) error { return readNested(bytes, fields, readTable) },
	}
}

func nestedFromBuilder(fields int, fill func(table *tafla.TableBuilder) error) ([]byte, error) {
	table, err := tafla.NewTableBuilder(fields, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := fill(table); err != nil {
		return nil, err
	}

	root, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := root.SetTable(table); err != nil {
		return nil, err
	}

	return root.Bytes()
}

func nestedInPlace(fields int, fill func(table tafla.Item) error) ([]byte, error) {
	root, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := root.SetTableFunc(fields, fill); err != nil {
		return nil, err
	}

	return root.Bytes()
}

func readNested(bytes []byte, fields int, readTable func(nested table) error) error {
	// The root's only value may be padded, so hasFields doesn't apply
	nested, err := tableOf(bytes).nested(0)
	if err != nil {
		return err
	}
	if err := nested.hasFields(fields); err != nil {
		return err
	}

	return readTable(nested)
}

// uint8Arrays is a table of count uint8 arrays, each of length bytes of
// arrayByte, one array that every field shares
func uint8Arrays(count, length int) Shape {
	array := bytes.Repeat([]byte{arrayByte}, length)

	return nestedShape(
		fmt.Sprintf("table of %s uint8 arrays of %d B", harness.Thousands(count), length),
		count,
		func(table *tafla.TableBuilder) error {
			for range count {
				if err := table.SetUint8Array(array); err != nil {
					return err
				}
			}
			return nil
		},
		func(table tafla.Item) error {
			for range count {
				if err := table.SetUint8Array(array); err != nil {
					return err
				}
			}
			return nil
		},
		func(nested table) error {
			for index := range count {
				read, err := field(nested, index, tafla.TableReader.GetUint8Array)
				if err != nil {
					return err
				}
				if !bytes.Equal(read, array) {
					return fmt.Errorf("array %d isn't %d bytes of %d", index, length, arrayByte)
				}
			}
			return nil
		},
	)
}

// int16Arrays is a table of count int16 arrays of int16Elements
func int16Arrays(count int) Shape {
	return nestedShape(
		fmt.Sprintf("table of %s int16 arrays of %s", harness.Thousands(count), harness.Thousands(arrayElements)),
		count,
		func(table *tafla.TableBuilder) error {
			for range count {
				if err := table.SetInt16Array(int16Elements); err != nil {
					return err
				}
			}
			return nil
		},
		func(table tafla.Item) error {
			for range count {
				if err := table.SetInt16Array(int16Elements); err != nil {
					return err
				}
			}
			return nil
		},
		func(nested table) error {
			for index := range count {
				if err := expectArray(nested, index, tafla.TableReader.GetInt16Array, int16Elements); err != nil {
					return err
				}
			}
			return nil
		},
	)
}

// float64Arrays is a table of a uint8 of 1 and then count float64 arrays of
// float64Elements, which the uint8 makes the first of them be padded for
func float64Arrays(count int) Shape {
	return nestedShape(
		fmt.Sprintf("table of %s float64 arrays of %s", harness.Thousands(count), harness.Thousands(arrayElements)),
		1+count,
		func(table *tafla.TableBuilder) error {
			if err := table.SetUint8(1); err != nil {
				return err
			}
			for range count {
				if err := table.SetFloat64Array(float64Elements); err != nil {
					return err
				}
			}
			return nil
		},
		func(table tafla.Item) error {
			if err := table.SetUint8(1); err != nil {
				return err
			}
			for range count {
				if err := table.SetFloat64Array(float64Elements); err != nil {
					return err
				}
			}
			return nil
		},
		func(nested table) error {
			if err := expect(nested, 0, tafla.TableReader.GetUint8, 1); err != nil {
				return err
			}
			for index := 1; index <= count; index++ {
				err := errors.Join(
					nested.elementsAlignedTo(index, 8),
					expectArray(nested, index, tafla.TableReader.GetFloat64Array, float64Elements),
				)
				if err != nil {
					return err
				}
			}
			return nil
		},
	)
}

// longStrings is a table of count strings, each of length characters of
// ASCII
func longStrings(count, length int) Shape {
	return stringTable(
		fmt.Sprintf("table of %s strings of %d B", harness.Thousands(count), length),
		count,
		strings.Repeat("s", length),
	)
}

// shortStrings is a table of count strings, each shortString
func shortStrings(count int) Shape {
	return stringTable(fmt.Sprintf("table of %s strings of 8 B", harness.Thousands(count)), count, shortString)
}

// stringTable is a table of count strings, each value
func stringTable(name string, count int, value string) Shape {
	return nestedShape(
		name,
		count,
		func(table *tafla.TableBuilder) error {
			for range count {
				if err := table.SetString(value); err != nil {
					return err
				}
			}
			return nil
		},
		func(table tafla.Item) error {
			for range count {
				if err := table.SetString(value); err != nil {
					return err
				}
			}
			return nil
		},
		func(nested table) error {
			for index := range count {
				if err := expect(nested, index, tafla.TableReader.GetString, value); err != nil {
					return err
				}
			}
			return nil
		},
	)
}

// uint32s is a table of count uint32s, each its index
func uint32s(count int) Shape {
	return nestedShape(
		fmt.Sprintf("table of %s uint32s", harness.Thousands(count)),
		count,
		func(table *tafla.TableBuilder) error {
			for index := range count {
				if err := table.SetUint32(uint32(index)); err != nil {
					return err
				}
			}
			return nil
		},
		func(table tafla.Item) error {
			for index := range count {
				if err := table.SetUint32(uint32(index)); err != nil {
					return err
				}
			}
			return nil
		},
		func(nested table) error {
			for index := range count {
				if err := expect(nested, index, tafla.TableReader.GetUint32, uint32(index)); err != nil {
					return err
				}
			}
			return nil
		},
	)
}

// paddedDocument is a root of documentPrefix, a uint8 array, and then a
// document: a uint32, its count of rows, documentInts and documentFloats.
// The float64 column makes the document need 8-byte alignment, which the
// array before it doesn't leave, so it's padded.
func paddedDocument() Shape {
	return Shape{
		Name: fmt.Sprintf("padded document of %s rows", harness.Thousands(documentRows)),
		Ways: []Way{
			{Builders, paddedDocumentFromBuilder},
			{InPlace, paddedDocumentInPlace},
		},
		read: readPaddedDocument,
	}
}

func paddedDocumentFromBuilder() ([]byte, error) {
	document, err := tafla.NewTableBuilder(3, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	err = errors.Join(
		document.SetUint32(documentRows),
		document.SetInt32Array(documentInts),
		document.SetFloat64Array(documentFloats),
	)
	if err != nil {
		return nil, err
	}

	root, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := errors.Join(root.SetUint8Array(documentPrefix), root.SetTable(document)); err != nil {
		return nil, err
	}

	return root.Bytes()
}

func paddedDocumentInPlace() ([]byte, error) {
	root, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	err = errors.Join(
		root.SetUint8Array(documentPrefix),
		root.SetTableFunc(3, func(document tafla.Item) error {
			return errors.Join(
				document.SetUint32(documentRows),
				document.SetInt32Array(documentInts),
				document.SetFloat64Array(documentFloats),
			)
		}),
	)
	if err != nil {
		return nil, err
	}

	return root.Bytes()
}

func readPaddedDocument(written []byte) error {
	root := tableOf(written)
	if err := root.hasFields(2); err != nil {
		return err
	}
	prefix, err := field(root, 0, tafla.TableReader.GetUint8Array)
	if err != nil {
		return err
	}
	if !bytes.Equal(prefix, documentPrefix) {
		return fmt.Errorf("the array before the document is %v, rather than %v", prefix, documentPrefix)
	}

	document, err := root.nested(1)
	if err != nil {
		return err
	}

	return errors.Join(
		document.alignedTo(8),
		document.hasFields(3),
		expect(document, 0, tafla.TableReader.GetUint32, documentRows),
		expectArray(document, 1, tafla.TableReader.GetInt32Array, documentInts),
		document.elementsAlignedTo(2, 8),
		expectArray(document, 2, tafla.TableReader.GetFloat64Array, documentFloats),
	)
}
