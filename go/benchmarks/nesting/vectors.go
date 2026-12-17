package nesting

import (
	"errors"
	"fmt"
	"strings"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/harness"
)

// itemString is the string of every item of a vector of tables of a
// string: 300 characters of ASCII
var itemString = strings.Repeat("e", 300)

// arrayByte is the byte of each uint8 array of the rejected vector's items
const arrayByte = 9

// elements returns count elements, element j of them element(j)
func elements[T any](count int, element func(j int) T) []T {
	values := make([]T, count)
	for j := range values {
		values[j] = element(j)
	}

	return values
}

// uint32Vector is a root of a vector of count tables, each of a uint32, its
// index
func uint32Vector(count int) Shape {
	return Shape{
		Name: fmt.Sprintf("vector of %s tables of a uint32", harness.Thousands(count)),
		Ways: []Way{
			{Builders, func() ([]byte, error) { return uint32VectorOfBuilders(count) }},
			{InPlace, func() ([]byte, error) { return uint32VectorInPlace(count) }},
		},
		read: func(bytes []byte) error { return readUint32Vector(bytes, count) },
	}
}

// stringVector is a root of a vector of count tables, each of a uint32 of 1
// and itemString
func stringVector(count int) Shape {
	return Shape{
		Name: fmt.Sprintf("vector of %s tables of a string", harness.Thousands(count)),
		Ways: []Way{
			{Builders, func() ([]byte, error) { return stringVectorOfBuilders(count) }},
			{InPlace, func() ([]byte, error) { return stringVectorInPlace(count) }},
		},
		read: func(bytes []byte) error { return readStringVector(bytes, count) },
	}
}

func uint32VectorOfBuilders(count int) ([]byte, error) {
	items := make([]tafla.NestedTable, count)
	for index := range items {
		item, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
		if err != nil {
			return nil, err
		}
		if err := item.SetUint32(uint32(index)); err != nil {
			return nil, err
		}
		items[index] = item
	}

	return vectorOfBuilders(items)
}

func uint32VectorInPlace(count int) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = builder.SetVectorFunc(count, 1, func(index int, item tafla.Item) error {
		return item.SetUint32(uint32(index))
	})
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

func stringVectorOfBuilders(count int) ([]byte, error) {
	items := make([]tafla.NestedTable, count)
	for index := range items {
		item, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
		if err != nil {
			return nil, err
		}
		if err := errors.Join(item.SetUint32(1), item.SetString(itemString)); err != nil {
			return nil, err
		}
		items[index] = item
	}

	return vectorOfBuilders(items)
}

func stringVectorInPlace(count int) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = builder.SetVectorFunc(count, 2, func(_ int, item tafla.Item) error {
		return errors.Join(item.SetUint32(1), item.SetString(itemString))
	})
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// vectorOfBuilders writes a root of a vector of the items' builders
func vectorOfBuilders(items []tafla.NestedTable) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := builder.SetVector(items...); err != nil {
		return nil, err
	}

	return builder.Bytes()
}

func readUint32Vector(bytes []byte, count int) error {
	return readVector(bytes, count, func(index int, item table) error {
		return errors.Join(item.hasFields(1), expect(item, 0, tafla.TableReader.GetUint32, uint32(index)))
	})
}

func readStringVector(bytes []byte, count int) error {
	return readVector(bytes, count, func(_ int, item table) error {
		return errors.Join(
			item.hasFields(2),
			expect(item, 0, tafla.TableReader.GetUint32, 1),
			expect(item, 1, tafla.TableReader.GetString, itemString),
		)
	})
}

// readVector reads a root of a vector of count items, and each item with
// readItem
func readVector(bytes []byte, count int, readItem func(index int, item table) error) error {
	root := tableOf(bytes)
	if err := root.hasFields(1); err != nil {
		return err
	}
	vector, err := vectorOf(root, 0, count)
	if err != nil {
		return err
	}

	for index := range count {
		item, err := itemOf(vector, index)
		if err != nil {
			return err
		}
		if err := readItem(index, item); err != nil {
			return fmt.Errorf("item %d: %w", index, err)
		}
	}

	return nil
}
