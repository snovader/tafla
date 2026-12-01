"""The builders suite: how ``TableBuilder`` writes tables nested in tables,
from a builder per table and in place, in pyperf benchmarks, in the shapes of
every language's suite: chains of tables, trees, vectors of many tables and
padded nesting, which ``builder_shapes.py`` writes.
``python -m tafla_benchmarks.builders`` runs it, with pyperf's options and
the suite's own, ``--filter``, ``--codec``, ``--reverse`` and ``--long``,
which adds the longest rows. With ``TAFLA_PUREPYTHON`` set, it times the
pure-Python classes; README.md describes it.

Each row checks, before it's timed, when its worker first times it, that it
reads back the shape's values, and that it writes the bytes that the shape's
builders write.
"""

import re
from collections.abc import Buffer, Callable
from dataclasses import dataclass
from functools import partial
from typing import Any

import tafla
from tafla import DecodeError
from tafla_benchmarks.builder_shapes import (
    Chain,
    Nesting,
    StringVector,
    Tree,
    Vector,
    chain_in_place,
    chain_of_builders,
    check_chain,
    check_nesting,
    check_string_tables,
    check_tree,
    check_uint32_tables,
    nesting_from_builders,
    nesting_in_place,
    string_builders,
    string_tables_in_place,
    tree_in_place,
    tree_of_builders,
    uint32_builders,
    uint32_tables_in_place,
)
from tafla_benchmarks.check import RoundTripError
from tafla_benchmarks.runner import run_suite
from tafla_benchmarks.suite import Call, Group, Variant

NATIVE = "tafla"
"""The variant of each row with the native classes"""

PURE_PYTHON = "tafla (pure)"
"""The variant of each row with the pure-Python classes, which
``TAFLA_PUREPYTHON`` selects for the whole process"""


@dataclass(frozen=True, slots=True)
class BuilderRow[S]:
    """One way of writing a shape, and how its bytes are checked"""

    name: str
    shape: S
    write: Callable[[S], Buffer]
    """Writes the shape's tables, and returns the root's bytes"""
    builders: Callable[[S], Buffer]
    """Writes the shape from a builder per table, whose bytes every way of
    writing it writes"""
    check: Callable[[Buffer, S], None]
    """Raises ``RoundTripError`` unless the bytes hold the shape's values, or
    ``DecodeError`` if they don't hold its tables"""
    long: bool
    """Whether the row is one of the longest, which only ``--long`` runs"""


# The shapes' sizes. Only the vectors of 100,000 tables are among the longest
_CHAINS = (10, 200, 400)
_TREES = (("deep", 12, 2), ("wide", 4, 10))
_UINT32_ITEMS = 100_000
_STRING_ITEMS = 5_000
_NESTINGS = (1, 10, 100, 400)


def builder_rows(*, long: bool = False) -> list[BuilderRow[Any]]:
    """Every row, in every language's order, without the longest unless
    ``long``: the vectors of 100,000 tables"""
    rows: list[BuilderRow[Any]] = []

    for depth in _CHAINS:
        rows += _pair(
            Chain(depth),
            check_chain,
            builders=(f"chain of {depth:,} builders", chain_of_builders),
            in_place=(f"chain of {depth:,} tables in place", chain_in_place),
            long=False,
        )

    for kind, depth, fanout in _TREES:
        tree = f"{kind} tree (depth {depth}, fanout {fanout})"
        rows += _pair(
            Tree(depth, fanout),
            check_tree,
            builders=(f"{tree} of builders", tree_of_builders),
            in_place=(f"{tree} in place", tree_in_place),
            long=False,
        )

    uint32s = f"vector of {_UINT32_ITEMS:,}"
    rows += _pair(
        Vector(_UINT32_ITEMS),
        check_uint32_tables,
        builders=(f"{uint32s} builders of a uint32", uint32_builders),
        in_place=(f"{uint32s} tables of a uint32 in place", uint32_tables_in_place),
        long=True,
    )

    strings = f"vector of {_STRING_ITEMS:,}"
    rows += _pair(
        StringVector(_STRING_ITEMS),
        check_string_tables,
        builders=(f"{strings} builders of a string", string_builders),
        in_place=(f"{strings} tables of a string in place", string_tables_in_place),
        long=False,
    )

    for depth in _NESTINGS:
        nesting = f"padded nesting of depth {depth:,}"
        rows += _pair(
            Nesting(depth),
            check_nesting,
            builders=(f"{nesting} from builders", nesting_from_builders),
            in_place=(f"{nesting} in place", nesting_in_place),
            long=False,
        )

    return [row for row in rows if long or not row.long]


type _Way[S] = tuple[str, Callable[[S], Buffer]]
"""A row's name, and the function that writes the shape"""


def _pair[S](
    shape: S,
    check: Callable[[Buffer, S], None],
    *,
    builders: _Way[S],
    in_place: _Way[S],
    long: bool,
) -> list[BuilderRow[S]]:
    """The rows of the shape from builders and in place, in that order"""
    from_builders = builders[1]

    return [
        BuilderRow(name, shape, write, from_builders, check, long)
        for name, write in (builders, in_place)
    ]


def builder_groups(*, long: bool = False) -> list[Group]:
    """A group of each row, whose one variant is named after the classes
    that this process uses, so that a run of each implementation appended to
    one file makes two variants of each row"""
    codec = PURE_PYTHON if tafla.IMPLEMENTATION == "python" else NATIVE

    return [
        Group(row.name, (Variant(codec, partial(_prepare, row)),))
        for row in builder_rows(long=long)
    ]


def _prepare(row: BuilderRow[Any]) -> Call[Any]:
    """Returns the call to time, after checking the row's bytes"""
    check_row(row)
    return Call(row.write, row.shape)


def check_row(row: BuilderRow[Any]) -> None:
    """Checks that the row reads back the shape's values, and writes the bytes
    of the shape's builders.

    Raises ``RoundTripError`` if it doesn't, or its bytes don't decode as
    the shape's tables.
    """
    data = row.write(row.shape)
    try:
        row.check(data, row.shape)
    except DecodeError as error:
        raise RoundTripError(f"{row.name} didn't decode as its shape") from error

    if row.write is not row.builders and bytes(data) != bytes(row.builders(row.shape)):
        raise RoundTripError(f"{row.name} wrote other bytes than its builders")


def selected_builder_groups(
    *, group: str = "", codec: str = "", long: bool = False
) -> list[Group]:
    """Returns the groups whose name matches the regular expression ``group``,
    with their variants whose codec matches ``codec``"""
    group_pattern = re.compile(group)
    codec_pattern = re.compile(codec)

    selected: list[Group] = []
    for candidate in builder_groups(long=long):
        if not group_pattern.search(candidate.name):
            continue

        variants = [v for v in candidate.variants if codec_pattern.search(v.codec)]
        if variants:
            selected.append(Group(candidate.name, tuple(variants)))

    return selected


def main() -> None:
    run_suite(
        "tafla_benchmarks.builders",
        lambda args: selected_builder_groups(
            group=args.filter, codec=args.codec, long=args.long
        ),
        inherited_variable="TAFLA_PUREPYTHON",
        metadata={"tafla_implementation": tafla.IMPLEMENTATION},
        # Reversing the groups spreads each row's workers over two runs
        reverse="groups",
        flags={"--long": "run the longest rows too"},
    )


if __name__ == "__main__":
    main()
