package nesting

import (
	"errors"
	"fmt"
	"strings"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/harness"
)

// chainString is the string of every table of a chain: 100 characters of
// ASCII
var chainString = strings.Repeat("c", 100)

// chain is a chain of length tables, each of chainString and then the table
// before it, the first around an innermost table of chainString alone. The
// last is the root.
func chain(length int) Shape {
	return Shape{
		Name: fmt.Sprintf("chain of %s tables", harness.Thousands(length)),
		Ways: []Way{
			{Builders, func() ([]byte, error) { return chainOfBuilders(length) }},
			{InPlace, func() ([]byte, error) { return chainInPlace(length) }},
		},
		read: func(bytes []byte) error { return readChain(bytes, length) },
	}
}

// chainOfBuilders writes each table of a chain with a builder of its own,
// which the next table's builder nests
func chainOfBuilders(length int) ([]byte, error) {
	inner, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := inner.SetString(chainString); err != nil {
		return nil, err
	}

	for range length {
		outer, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
		if err != nil {
			return nil, err
		}
		if err := errors.Join(outer.SetString(chainString), outer.SetTable(inner)); err != nil {
			return nil, err
		}
		inner = outer
	}

	return inner.Bytes()
}

// chainInPlace writes a chain with the root's builder alone, each table
// nested in place in the one around it
func chainInPlace(length int) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = errors.Join(
		builder.SetString(chainString),
		builder.SetTableFunc(linkFields(length-1), func(table tafla.Item) error { return link(table, length-1) }),
	)
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// link sets the fields of a table of a chain with tables before it, or of
// the innermost table when there are none
func link(table tafla.Item, before int) error {
	if before == 0 {
		return table.SetString(chainString)
	}

	return errors.Join(
		table.SetString(chainString),
		table.SetTableFunc(linkFields(before-1), func(inner tafla.Item) error { return link(inner, before-1) }),
	)
}

// linkFields returns the fields of a table of a chain with tables before it
func linkFields(before int) int {
	if before == 0 {
		return 1
	}

	return 2
}

func readChain(bytes []byte, length int) error {
	link := tableOf(bytes)
	for range length {
		err := errors.Join(link.hasFields(2), expect(link, 0, tafla.TableReader.GetString, chainString))
		if err != nil {
			return err
		}
		if link, err = link.nested(1); err != nil {
			return err
		}
	}

	return errors.Join(link.hasFields(1), expect(link, 0, tafla.TableReader.GetString, chainString))
}
