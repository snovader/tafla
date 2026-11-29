"""The tables that the builders suite writes with tables nested in tables:
chains, trees, vectors of many tables and padded nesting, in the shapes and
with the values of every language's suite. Each is written from a builder per
table, nested with ``set_table()`` or ``set_vector()``, and in place, with
``set_table_in_place()`` or ``set_vector_in_place()``. Both ways write the
same bytes, which the checks read back with ``TableReader``.

Every write returns the root table's bytes, from ``TableBuilder.bytes()``.
"""

import sys
from array import array
from collections.abc import Buffer
from dataclasses import dataclass
from functools import cache

from tafla import TableBuilder, TableLayout, TableReader
from tafla_benchmarks.check import RoundTripError

CHAIN_STRING = "c" * 100
"""The string of every table of a chain"""

LEAF_STRING = "d" * 20
"""The string of every leaf of a tree"""

ITEM_STRING = "e" * 300
"""The string of every item of the vector of tables of a string"""

# The innermost table of padded nesting: an array of four float64, which
# makes every table around it need 8-byte alignment, and so be padded, and
# 500 arrays of 200 bytes
_COLUMN = array("d", [1.5] * 4)
_SMALL_ARRAYS = 500
_SMALL = bytes([7] * 200)
_INNERMOST_FIELDS = 1 + _SMALL_ARRAYS

# The count before an array's elements, of the default layout's offset type
_OFFSET_SIZE = TableLayout.DEFAULT.offset_size()

RECURSION_LIMIT = 10_000
"""The recursion limit that the deep shapes need. ``TableBuilder`` writes
nested builders in ``bytes()``, and records tables in place with their fills,
in two Python frames per level, so the chain of 2,000 needs about 4,000,
where CPython's default limit is 1,000."""


def allow_deep_nesting() -> None:
    """Raises the process's recursion limit to ``RECURSION_LIMIT``, which the
    chain of 2,000 and padded nesting of depth 1,000 need. CPython calls
    Python functions from Python without growing the C stack, since 3.11."""
    sys.setrecursionlimit(max(sys.getrecursionlimit(), RECURSION_LIMIT))


# Chains: a table of the string, and ``depth`` tables of the string and the
# table before, the last of which is the root


@dataclass(frozen=True, slots=True)
class Chain:
    depth: int


def chain_of_builders(chain: Chain) -> Buffer:
    table = TableBuilder(1)
    table.set_string(CHAIN_STRING)

    for _ in range(chain.depth):
        outer = TableBuilder(2)
        outer.set_string(CHAIN_STRING)
        outer.set_table(table)
        table = outer

    return table.bytes()


def chain_in_place(chain: Chain) -> Buffer:
    root = TableBuilder(_chain_fields(chain.depth))
    _fill_chain(root, chain.depth)

    return root.bytes()


def _fill_chain(table: TableBuilder, depth: int) -> None:
    """Sets the fields of the table of ``depth`` tables around the first"""
    table.set_string(CHAIN_STRING)
    if depth:
        inner = depth - 1
        table.set_table_in_place(_fill_chain, inner, fields=_chain_fields(inner))


def _chain_fields(depth: int) -> int:
    return 2 if depth else 1


def check_chain(data: Buffer, chain: Chain) -> None:
    """Checks the chain's depth, and every table's string"""
    reader = TableReader(data)

    strings = [reader.get_string(reader.root_offset(0))]
    if chain.depth:
        position = reader.root_offset(1)
        for inner in range(chain.depth - 1, -1, -1):
            strings.append(reader.get_string(reader.field_offset(position, 0)))
            if inner:
                position = reader.field_offset(position, 1)

    if strings != [CHAIN_STRING] * (chain.depth + 1):
        raise RoundTripError(f"The chain of {chain.depth} didn't read back")


# Trees: a node of level d > 0 holds d and a vector of ``fanout`` nodes of
# level d - 1, and a leaf, of level 0, holds 1, 2.0 and the leaf's string.
# The root is the node of level ``depth``.


@dataclass(frozen=True, slots=True)
class Tree:
    depth: int
    fanout: int

    def root(self) -> Node:
        """The root node, made once, whose children are each the same node
        of the level below"""
        return _tree_root(self)


@dataclass(frozen=True, slots=True)
class Node:
    """A node above the leaves: its level, and its children, which are nodes
    of the level below, or at level 1 its leaves, a ``None`` for each, since
    their values are the same"""

    level: int
    children: tuple[Node, ...]
    leaves: tuple[None, ...]


@cache
def _tree_root(tree: Tree) -> Node:
    node = Node(1, (), (None,) * tree.fanout)
    for level in range(2, tree.depth + 1):
        node = Node(level, (node,) * tree.fanout, ())

    return node


def tree_of_builders(tree: Tree) -> Buffer:
    return _node_builder(tree.root()).bytes()


def _node_builder(node: Node) -> TableBuilder:
    if node.level == 1:
        children = [_leaf_builder() for _ in node.leaves]
    else:
        children = [_node_builder(child) for child in node.children]

    builder = TableBuilder(2)
    builder.set_uint32(node.level)
    builder.set_vector(children)

    return builder


def _leaf_builder() -> TableBuilder:
    builder = TableBuilder(3)
    _fill_leaf(builder, None)

    return builder


def tree_in_place(tree: Tree) -> Buffer:
    root = TableBuilder(2)
    _fill_node(root, tree.root())

    return root.bytes()


def _fill_node(table: TableBuilder, node: Node) -> None:
    table.set_uint32(node.level)
    if node.level == 1:
        table.set_vector_in_place(node.leaves, _fill_leaf, fields=3)
    else:
        table.set_vector_in_place(node.children, _fill_node, fields=2)


def _fill_leaf(table: TableBuilder, _: None) -> None:
    table.set_uint32(1)
    table.set_float64(2.0)
    table.set_string(LEAF_STRING)


def check_tree(data: Buffer, tree: Tree) -> None:
    """Checks every node's level and number of children, every leaf's values,
    and that the tree has ``fanout ** depth`` leaves"""
    reader = TableReader(data)
    root = (reader.root_offset(0), reader.root_offset(1))
    leaves = _check_node(reader, root, tree.depth, tree.fanout)

    if leaves != tree.fanout**tree.depth:
        raise RoundTripError(f"The tree read back {leaves} leaves")


def _check_node(
    reader: TableReader, fields: tuple[int, ...], level: int, fanout: int
) -> int:
    """Checks the node or leaf whose fields lie at ``fields``, and returns the
    number of leaves in it"""
    if level == 0:
        values = (
            reader.get_uint32(fields[0]),
            reader.get_float64(fields[1]),
            reader.get_string(fields[2]),
        )
        if values != (1, 2.0, LEAF_STRING):
            raise RoundTripError(f"A leaf read back {values!r}")
        return 1

    if reader.get_uint32(fields[0]) != level:
        raise RoundTripError(f"A node of level {level} read back another level")

    children = reader.get_vector_offsets(fields[1])
    if len(children) != fanout:
        raise RoundTripError(f"A node read back {len(children)} children")

    child_fields = range(3 if level == 1 else 2)
    leaves = 0
    for child in children:
        offsets = tuple(reader.field_offset(child, index) for index in child_fields)
        leaves += _check_node(reader, offsets, level - 1, fanout)

    return leaves


# Vectors of many tables: a root of one field, a vector of ``count`` tables,
# each of a uint32 that is its index, or of a uint32 of 1 and a string


@dataclass(frozen=True, slots=True)
class Vector:
    count: int


def uint32_builders(vector: Vector) -> Buffer:
    items: list[TableBuilder] = []
    for index in range(vector.count):
        item = TableBuilder(1)
        item.set_uint32(index)
        items.append(item)

    root = TableBuilder(1)
    root.set_vector(items)

    return root.bytes()


def uint32_tables_in_place(vector: Vector) -> Buffer:
    root = TableBuilder(1)
    root.set_vector_in_place(range(vector.count), _fill_uint32, fields=1)

    return root.bytes()


def _fill_uint32(table: TableBuilder, index: int) -> None:
    table.set_uint32(index)


def check_uint32_tables(data: Buffer, vector: Vector) -> None:
    """Checks the number of items, and every item's index"""
    reader = TableReader(data)
    items = reader.get_vector_offsets(reader.root_offset(0))
    values = [reader.get_uint32(reader.field_offset(item, 0)) for item in items]

    if values != list(range(vector.count)):
        raise RoundTripError(f"The vector of {vector.count} didn't read back")


@dataclass(frozen=True, slots=True)
class StringVector:
    count: int

    def strings(self) -> tuple[str, ...]:
        """The items' strings, made once, which both ways iterate over"""
        return _item_strings(self.count)


@cache
def _item_strings(count: int) -> tuple[str, ...]:
    return (ITEM_STRING,) * count


def string_builders(vector: StringVector) -> Buffer:
    items: list[TableBuilder] = []
    for string in vector.strings():
        item = TableBuilder(2)
        item.set_uint32(1)
        item.set_string(string)
        items.append(item)

    root = TableBuilder(1)
    root.set_vector(items)

    return root.bytes()


def string_tables_in_place(vector: StringVector) -> Buffer:
    root = TableBuilder(1)
    root.set_vector_in_place(vector.strings(), _fill_string, fields=2)

    return root.bytes()


def _fill_string(table: TableBuilder, string: str) -> None:
    table.set_uint32(1)
    table.set_string(string)


def check_string_tables(data: Buffer, vector: StringVector) -> None:
    """Checks the number of items, and every item's values"""
    reader = TableReader(data)
    items = reader.get_vector_offsets(reader.root_offset(0))
    values = [
        (
            reader.get_uint32(reader.field_offset(item, 0)),
            reader.get_string(reader.field_offset(item, 1)),
        )
        for item in items
    ]

    if values != [(1, ITEM_STRING)] * vector.count:
        raise RoundTripError(f"The vector of {vector.count} didn't read back")


# Padded nesting: a root of one field, the table of level ``depth``, where
# the table of each level k holds a uint8 of 1 and the table of level k - 1,
# or at level 0 the innermost table


@dataclass(frozen=True, slots=True)
class Nesting:
    depth: int


def nesting_from_builders(nesting: Nesting) -> Buffer:
    table = TableBuilder(_INNERMOST_FIELDS)
    _fill_innermost(table)

    for _ in range(nesting.depth + 1):
        level = TableBuilder(2)
        level.set_uint8(1)
        level.set_table(table)
        table = level

    root = TableBuilder(1)
    root.set_table(table)

    return root.bytes()


def nesting_in_place(nesting: Nesting) -> Buffer:
    root = TableBuilder(1)
    root.set_table_in_place(_fill_level, nesting.depth, fields=2)

    return root.bytes()


def _fill_level(table: TableBuilder, level: int) -> None:
    table.set_uint8(1)
    if level:
        table.set_table_in_place(_fill_level, level - 1, fields=2)
    else:
        table.set_table_in_place(_fill_innermost, fields=_INNERMOST_FIELDS)


def _fill_innermost(table: TableBuilder) -> None:
    table.set_float64_array(_COLUMN)
    for _ in range(_SMALL_ARRAYS):
        table.set_uint8_array(_SMALL)


def check_nesting(data: Buffer, nesting: Nesting) -> None:
    """Checks every level's uint8, and the innermost table's arrays, with its
    float64s aligned from the root's start, as the padding of every table
    around them aligns them"""
    reader = TableReader(data)

    position = reader.root_offset(0)
    for _ in range(nesting.depth + 1):
        if reader.get_uint8(reader.field_offset(position, 0)) != 1:
            raise RoundTripError("A level of the nesting read back another uint8")
        position = reader.field_offset(position, 1)

    column_offset = reader.field_offset(position, 0)
    if (column_offset + _OFFSET_SIZE) % _COLUMN.itemsize:
        raise RoundTripError(f"The float64s of depth {nesting.depth} aren't aligned")

    column = reader.get_float64_array(column_offset)
    arrays = [
        bytes(reader.get_uint8_array(reader.field_offset(position, index)))
        for index in range(1, _INNERMOST_FIELDS)
    ]
    if column.tolist() != _COLUMN.tolist() or arrays != [_SMALL] * _SMALL_ARRAYS:
        raise RoundTripError(f"The innermost table of depth {nesting.depth} differs")
