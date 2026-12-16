"""Checks that every row of the builders suite writes its shape's values, in
the bytes that the shape's builders write, and that the rows are every
language's"""

import unittest
from collections.abc import Buffer, Callable
from dataclasses import replace
from functools import partial

from tafla import TableBuilder
from tafla_benchmarks.builder_shapes import (
    CHAIN_STRING,
    Chain,
    Nesting,
    StringVector,
    Tree,
    Vector,
    chain_in_place,
    chain_of_builders,
    tree_in_place,
)
from tafla_benchmarks.builders import (
    BuilderRow,
    builder_groups,
    builder_rows,
    check_row,
)
from tafla_benchmarks.check import RoundTripError
from tafla_benchmarks.table_shapes import (
    SHORT_STRING,
    STRING_CHARACTER,
    Float64Arrays,
    Int16Arrays,
    ItemBytes,
    LargeTables,
    PaddedDocument,
    RejectedVector,
    SmallTables,
    Strings,
    Uint8Arrays,
    Uint32s,
    rejected_vector_from_builders,
    rejected_vector_in_place,
)

# Every language's rows, in order, with the longest marked
ROWS = [
    ("chain of 10 builders", False),
    ("chain of 10 tables in place", False),
    ("chain of 200 builders", False),
    ("chain of 200 tables in place", False),
    ("chain of 400 builders", False),
    ("chain of 400 tables in place", False),
    ("deep tree (depth 12, fanout 2) of builders", False),
    ("deep tree (depth 12, fanout 2) in place", False),
    ("wide tree (depth 4, fanout 10) of builders", False),
    ("wide tree (depth 4, fanout 10) in place", False),
    ("vector of 100,000 builders of a uint32", True),
    ("vector of 100,000 tables of a uint32 in place", True),
    ("vector of 5,000 builders of a string", False),
    ("vector of 5,000 tables of a string in place", False),
    ("padded nesting of depth 1 from builders", False),
    ("padded nesting of depth 1 in place", False),
    ("padded nesting of depth 10 from builders", False),
    ("padded nesting of depth 10 in place", False),
    ("padded nesting of depth 100 from builders", False),
    ("padded nesting of depth 100 in place", False),
    ("padded nesting of depth 400 from builders", False),
    ("padded nesting of depth 400 in place", False),
    ("table of 1,000 uint8 arrays of 63 B from builders", False),
    ("table of 1,000 uint8 arrays of 63 B in place", False),
    ("table of 1,000 uint8 arrays of 255 B from builders", False),
    ("table of 1,000 uint8 arrays of 255 B in place", False),
    ("table of 100 int16 arrays of 1,000 from builders", False),
    ("table of 100 int16 arrays of 1,000 in place", False),
    ("table of 100 float64 arrays of 1,000 from builders", False),
    ("table of 100 float64 arrays of 1,000 in place", False),
    ("table of 2,000 strings of 63 B from builders", False),
    ("table of 2,000 strings of 63 B in place", False),
    ("table of 2,000 strings of 64 B from builders", False),
    ("table of 2,000 strings of 64 B in place", False),
    ("table of 2,000 strings of 255 B from builders", False),
    ("table of 2,000 strings of 255 B in place", False),
    ("table of 2,000 strings of 256 B from builders", False),
    ("table of 2,000 strings of 256 B in place", False),
    ("padded document of 1,000 rows from builders", False),
    ("padded document of 1,000 rows in place", False),
    ("table of 16 strings of 8 B from builders", False),
    ("table of 16 strings of 8 B in place", False),
    ("table of 100 strings of 8 B from builders", False),
    ("table of 100 strings of 8 B in place", False),
    ("table of 20,000 strings of 8 B from builders", False),
    ("table of 20,000 strings of 8 B in place", False),
    ("vector of 5,000 tables of 32 B from builders", False),
    ("vector of 5,000 tables of 32 B in place", False),
    # Python's alone
    ("vector of 5,000 tables of 32 B from bytes", False),
    ("vector of 1,000 tables of 512 B from builders", False),
    ("vector of 1,000 tables of 512 B in place", False),
    ("table of 20,000 uint32s from builders", False),
    ("table of 20,000 uint32s in place", False),
    ("rejected vector of 2,000 tables of 1,000 B from builders", False),
    ("rejected vector of 2,000 tables of 1,000 B in place", False),
]

# The length of each shape's table, which every language's suite writes
LENGTHS = {
    Chain(10): 1_228,
    Chain(200): 22_508,
    Chain(400): 44_908,
    Tree(12, 2): 294_888,
    Tree(4, 10): 542_216,
    Vector(100_000): 1_200_008,
    StringVector(5_000): 1_600_008,
    Nesting(1): 104_080,
    Nesting(10): 104_224,
    Nesting(100): 105_664,
    Nesting(400): 110_464,
    Uint8Arrays(1_000, 63): 71_004,
    Uint8Arrays(1_000, 255): 263_004,
    Int16Arrays(100): 200_804,
    Float64Arrays(100): 801_216,
    Strings(2_000, STRING_CHARACTER * 63): 142_004,
    Strings(2_000, STRING_CHARACTER * 64): 144_004,
    Strings(2_000, STRING_CHARACTER * 255): 526_004,
    Strings(2_000, STRING_CHARACTER * 256): 528_004,
    PaddedDocument(1_000): 12_040,
    Strings(16, SHORT_STRING): 260,
    Strings(100, SHORT_STRING): 1_604,
    Strings(20_000, SHORT_STRING): 320_004,
    SmallTables(5_000): 180_008,
    ItemBytes(SmallTables(5_000)): 180_008,
    LargeTables(1_000): 516_008,
    Uint32s(20_000): 160_004,
    # The builder rejects it, and each way returns no bytes
    RejectedVector(2_000): 0,
}


def chain_with_another_string(chain: Chain) -> Buffer:
    """The chain's first table, of another string, which reads back as the
    chain only if the check misses it"""
    table = TableBuilder(1)
    table.set_string("x" * len(CHAIN_STRING))

    for _ in range(chain.depth):
        outer = TableBuilder(2)
        outer.set_string(CHAIN_STRING)
        outer.set_table(table)
        table = outer

    return table.bytes()


def chain_and_a_byte(chain: Chain) -> Buffer:
    """The chain's bytes and a byte after them, which read back as the chain"""
    return bytes(chain_in_place(chain)) + b"\0"


CHAIN_ROW = builder_rows()[0]
"""The chain of 10 builders"""

TREE_ROW = builder_rows()[6]
"""The deep tree of builders"""


def written_by[S](row: BuilderRow[S], write: Callable[[S], Buffer]) -> BuilderRow[S]:
    """The row, written by ``write``, whose bytes are its builders' too, so
    that only the check of the values that it reads back can reject it"""
    return replace(row, write=write, builders=write)


def chain_a_table_shorter(chain: Chain) -> Buffer:
    return chain_of_builders(Chain(chain.depth - 1))


def chain_a_table_longer(chain: Chain) -> Buffer:
    return chain_of_builders(Chain(chain.depth + 1))


def tree_in_place_of(other: Tree, _: Tree) -> Buffer:
    """Another tree than the row's"""
    return tree_in_place(other)


REJECTED_ROWS = [row for row in builder_rows() if row.name.startswith("rejected")]
"""The rejected vector from builders and in place"""

ACCEPTED_ITEMS = 60
"""A number of the rejected vector's items that uint16 offsets reach"""


def accepted_vector_from_builders(_: RejectedVector) -> Buffer:
    return rejected_vector_from_builders(RejectedVector(ACCEPTED_ITEMS))


def accepted_vector_in_place(_: RejectedVector) -> Buffer:
    return rejected_vector_in_place(RejectedVector(ACCEPTED_ITEMS))


class TestBuilderRows(unittest.TestCase):
    def test_has_every_languages_rows_in_order(self) -> None:
        rows = builder_rows(long=True)

        self.assertEqual([(row.name, row.long) for row in rows], ROWS)

    def test_leaves_the_longest_rows_to_long_runs(self) -> None:
        names = [row.name for row in builder_rows()]

        self.assertEqual(names, [name for name, long in ROWS if not long])

    def test_every_row_writes_its_shape_in_its_builders_bytes(self) -> None:
        for row in builder_rows(long=True):
            with self.subTest(row.name):
                check_row(row)

    def test_writes_each_shapes_length(self) -> None:
        rows = builder_rows(long=True)

        self.assertEqual({row.shape for row in rows}, LENGTHS.keys())
        for row in rows:
            with self.subTest(row.name):
                self.assertEqual(len(bytes(row.write(row.shape))), LENGTHS[row.shape])

    def test_rejects_a_chain_of_another_string(self) -> None:
        with self.assertRaises(RoundTripError):
            check_row(written_by(CHAIN_ROW, chain_with_another_string))

    def test_rejects_a_chain_a_table_shorter(self) -> None:
        with self.assertRaisesRegex(RoundTripError, "didn't decode as its shape"):
            check_row(written_by(CHAIN_ROW, chain_a_table_shorter))

    def test_rejects_a_chain_a_table_longer(self) -> None:
        with self.assertRaisesRegex(RoundTripError, "has more tables"):
            check_row(written_by(CHAIN_ROW, chain_a_table_longer))

    def test_rejects_trees_of_another_depth_or_fanout(self) -> None:
        tree: Tree = TREE_ROW.shape

        for other in (Tree(tree.depth - 1, tree.fanout), Tree(tree.depth, 1)):
            with self.subTest(other), self.assertRaises(RoundTripError):
                check_row(written_by(TREE_ROW, partial(tree_in_place_of, other)))

    def test_rejects_a_rejected_vector_that_the_builder_writes(self) -> None:
        ways = (accepted_vector_from_builders, accepted_vector_in_place)

        self.assertEqual(len(REJECTED_ROWS), len(ways))
        for row, write in zip(REJECTED_ROWS, ways, strict=True):
            with (
                self.subTest(row.name),
                self.assertRaisesRegex(RoundTripError, "wrote a vector"),
            ):
                check_row(written_by(row, write))

    def test_rejects_a_row_that_writes_other_bytes_than_its_builders(self) -> None:
        in_place = builder_rows()[1]

        with self.assertRaisesRegex(RoundTripError, "wrote other bytes"):
            check_row(replace(in_place, write=chain_and_a_byte))

    def test_prepares_every_benchmark_after_checking_it(self) -> None:
        """Each group's variant times a call that returns the root's bytes,
        for the rows of a default run"""
        for group in builder_groups():
            for variant in group.variants:
                with self.subTest(group=group.name, codec=variant.codec):
                    call = variant.prepare()
                    self.assertIsInstance(call.operation(call.argument), memoryview)


if __name__ == "__main__":
    unittest.main()
