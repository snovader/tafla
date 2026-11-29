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

import argparse
import re
import sysconfig
from collections.abc import Buffer, Callable
from dataclasses import dataclass
from functools import partial
from typing import Any

import pyperf

import tafla
from tafla import DecodeError
from tafla_benchmarks.builder_shapes import (
    Chain,
    Nesting,
    StringVector,
    Tree,
    Vector,
    allow_deep_nesting,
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
from tafla_benchmarks.suite import Call, Group, Variant, time_variant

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


# The shapes' sizes, and whether their rows are among the longest
_CHAINS = ((10, False), (200, False), (2_000, True))
_TREES = (("deep", 12, 2), ("wide", 4, 10))
_UINT32_ITEMS = 100_000
_STRING_ITEMS = 5_000
_NESTINGS = ((1, False), (10, False), (100, False), (1_000, True))


def builder_rows(*, long: bool = False) -> list[BuilderRow[Any]]:
    """Every row, in every language's order, without the longest unless
    ``long``: the chain of 2,000, the vectors of 100,000 tables, and padded
    nesting of depth 1,000"""
    rows: list[BuilderRow[Any]] = []

    for depth, is_long in _CHAINS:
        rows += _pair(
            Chain(depth),
            check_chain,
            builders=(f"chain of {depth:,} builders", chain_of_builders),
            in_place=(f"chain of {depth:,} tables in place", chain_in_place),
            long=is_long,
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

    for depth, is_long in _NESTINGS:
        nesting = f"padded nesting of depth {depth:,}"
        rows += _pair(
            Nesting(depth),
            check_nesting,
            builders=(f"{nesting} from builders", nesting_from_builders),
            in_place=(f"{nesting} in place", nesting_in_place),
            long=is_long,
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
    of the shape's builders, after raising the recursion limit that the
    deepest shapes need.

    Raises ``RoundTripError`` if it doesn't, or its bytes don't decode as
    the shape's tables.
    """
    allow_deep_nesting()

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
    runner = pyperf.Runner(
        program_args=("-m", "tafla_benchmarks.builders"),
        add_cmdline_args=_add_worker_options,
        metadata={
            "python_build": _python_build(),
            "tafla_implementation": tafla.IMPLEMENTATION,
        },
    )
    runner.argparser.add_argument(
        "--filter",
        default="",
        metavar="REGEX",
        help="run only the groups whose name matches",
    )
    runner.argparser.add_argument(
        "--codec",
        default="",
        metavar="REGEX",
        help="run only the variants whose name matches",
    )
    runner.argparser.add_argument(
        "--reverse",
        action="store_true",
        help="run the groups in reverse order",
    )
    runner.argparser.add_argument(
        "--long",
        action="store_true",
        help="run the longest rows too",
    )
    args = runner.parse_args()
    _inherit_implementation(args)

    # A worker registers the same benchmarks in the same order, and runs the
    # one whose index it was given. Each group has one variant, so --reverse
    # reverses the groups, which spreads each row's workers over two runs.
    groups = selected_builder_groups(
        group=args.filter, codec=args.codec, long=args.long
    )
    for group in reversed(groups) if args.reverse else groups:
        for variant in group.variants:
            runner.bench_time_func(
                f"{variant.codec}: {group.name}",
                time_variant,
                variant.prepare,
                metadata={"group": group.name, "codec": variant.codec},
            )


def _inherit_implementation(args: argparse.Namespace) -> None:
    """Passes the variable that selects tafla's pure-Python classes on to the
    workers, since pyperf passes them only some variables, so that they time
    the classes that this process uses"""
    inherited = args.inherit_environ or []
    if _PURE_PYTHON_VARIABLE not in inherited:
        args.inherit_environ = [*inherited, _PURE_PYTHON_VARIABLE]


_PURE_PYTHON_VARIABLE = "TAFLA_PUREPYTHON"


def _add_worker_options(command: list[str], args: argparse.Namespace) -> None:
    command.extend(("--filter", args.filter, "--codec", args.codec))
    if args.reverse:
        command.append("--reverse")
    if args.long:
        command.append("--long")


def _python_build() -> str:
    """Whether the interpreter was built with the GIL or free-threaded"""
    return "free-threaded" if sysconfig.get_config_var("Py_GIL_DISABLED") else "GIL"


if __name__ == "__main__":
    main()
