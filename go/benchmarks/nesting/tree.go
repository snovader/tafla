package nesting

import (
	"errors"
	"fmt"
	"strings"

	tafla "github.com/snovader/tafla/go"
)

// leafString is the string of every leaf of a tree: 20 characters of ASCII
var leafString = strings.Repeat("d", 20)

// tree is a tree of tables: a node of a level above 0 holds the level as a
// uint32, and then a vector of fanout nodes of the level below it, and a
// leaf, of level 0, a uint32 of 1, a float64 of 2 and leafString. The root
// is the node of level depth.
func tree(name string, depth, fanout int) Shape {
	return Shape{
		Name: fmt.Sprintf("%s (depth %d, fanout %d)", name, depth, fanout),
		Ways: []Way{
			{Builders, func() ([]byte, error) { return treeOfBuilders(depth, fanout) }},
			{InPlace, func() ([]byte, error) { return treeInPlace(depth, fanout) }},
		},
		read: func(bytes []byte) error { return readTree(bytes, depth, fanout) },
	}
}

// treeOfBuilders writes each node of a tree with a builder of its own,
// which its parent's builder nests in its vector
func treeOfBuilders(depth, fanout int) ([]byte, error) {
	root, err := nodeOfBuilders(depth, fanout)
	if err != nil {
		return nil, err
	}

	return root.Bytes()
}

func nodeOfBuilders(level, fanout int) (*tafla.TableBuilder, error) {
	if level == 0 {
		leaf, err := tafla.NewTableBuilder(3, tafla.TableLayout{})
		if err != nil {
			return nil, err
		}

		return leaf, errors.Join(leaf.SetUint32(1), leaf.SetFloat64(2), leaf.SetString(leafString))
	}

	items := make([]tafla.NestedTable, fanout)
	for index := range items {
		item, err := nodeOfBuilders(level-1, fanout)
		if err != nil {
			return nil, err
		}
		items[index] = item
	}

	node, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	return node, errors.Join(node.SetUint32(uint32(level)), node.SetVector(items...))
}

// treeInPlace writes a tree with the root's builder alone, each node nested
// in place in its parent's vector
func treeInPlace(depth, fanout int) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = errors.Join(
		builder.SetUint32(uint32(depth)),
		builder.SetVectorFunc(fanout, nodeFields(depth-1), func(_ int, item tafla.Item) error {
			return nodeInPlace(item, depth-1, fanout)
		}),
	)
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

func nodeInPlace(node tafla.Item, level, fanout int) error {
	if level == 0 {
		return errors.Join(node.SetUint32(1), node.SetFloat64(2), node.SetString(leafString))
	}

	return errors.Join(
		node.SetUint32(uint32(level)),
		node.SetVectorFunc(fanout, nodeFields(level-1), func(_ int, item tafla.Item) error {
			return nodeInPlace(item, level-1, fanout)
		}),
	)
}

// nodeFields returns the fields of a node of level
func nodeFields(level int) int {
	if level == 0 {
		return 3
	}

	return 2
}

func readTree(bytes []byte, depth, fanout int) error {
	leaves, err := readNode(tableOf(bytes), depth, fanout)
	if err != nil {
		return err
	}

	expected := 1
	for range depth {
		expected *= fanout
	}
	if leaves != expected {
		return fmt.Errorf("the tree has %d leaves, rather than %d", leaves, expected)
	}

	return nil
}

// readNode reads a node of level and the nodes below it, and returns the
// leaves among them
func readNode(node table, level, fanout int) (int, error) {
	if err := node.hasFields(nodeFields(level)); err != nil {
		return 0, err
	}
	if level == 0 {
		return 1, errors.Join(
			expect(node, 0, tafla.TableReader.GetUint32, 1),
			expectFloat64(node, 1, 2),
			expect(node, 2, tafla.TableReader.GetString, leafString),
		)
	}

	if err := expect(node, 0, tafla.TableReader.GetUint32, uint32(level)); err != nil {
		return 0, err
	}
	vector, err := vectorOf(node, 1, fanout)
	if err != nil {
		return 0, err
	}

	leaves := 0
	for index := range fanout {
		item, err := itemOf(vector, index)
		if err != nil {
			return 0, err
		}
		itemLeaves, err := readNode(item, level-1, fanout)
		if err != nil {
			return 0, err
		}
		leaves += itemLeaves
	}

	return leaves, nil
}
