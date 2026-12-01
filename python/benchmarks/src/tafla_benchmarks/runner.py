"""The pyperf command that runs each suite: its options, the command lines of
its workers, and a benchmark of each of its groups' variants."""

import argparse
import sysconfig
from collections.abc import Callable, Mapping, Sequence
from functools import partial
from typing import Literal

import pyperf

from tafla_benchmarks.suite import Group, time_variant


def run_suite(
    module: str,
    select: Callable[[argparse.Namespace], Sequence[Group]],
    *,
    inherited_variable: str,
    metadata: Mapping[str, str] | None = None,
    variant_noun: str = "variants",
    reverse: Literal["variants", "groups"] = "variants",
    flags: Mapping[str, str] | None = None,
) -> None:
    """Runs the suite of ``python -m module`` with pyperf, which takes its own
    options too, and the suite's: ``--filter`` and ``--codec``, regular
    expressions of the groups and the variants to run, ``--reverse``, and each
    of ``flags``, a boolean option named with its help.

    ``select`` returns the groups to time from the parsed options.
    ``--reverse`` runs each group's variants in reverse order, or with
    ``reverse="groups"`` the groups themselves, for a suite whose groups have
    one variant each. The workers inherit ``inherited_variable``, which pyperf
    doesn't pass on, so that they time what this process asked for. The help
    calls the variants ``variant_noun``, as a suite of codecs calls them codecs.
    """
    flags = flags or {}
    runner = pyperf.Runner(
        program_args=("-m", module),
        add_cmdline_args=partial(_add_worker_options, flags=flags),
        metadata={"python_build": _python_build(), **(metadata or {})},
    )
    _add_options(runner.argparser, variant_noun, reverse, flags)
    args = runner.parse_args()
    _inherit(args, inherited_variable)

    # A worker registers the same benchmarks in the same order, and runs the
    # one whose index it was given
    groups = select(args)
    reverse_groups = args.reverse and reverse == "groups"
    reverse_variants = args.reverse and reverse == "variants"
    for group in reversed(groups) if reverse_groups else groups:
        for variant in reversed(group.variants) if reverse_variants else group.variants:
            runner.bench_time_func(
                f"{variant.codec}: {group.name}",
                time_variant,
                variant.prepare,
                metadata={"group": group.name, "codec": variant.codec},
            )


def _add_options(
    parser: argparse.ArgumentParser,
    variant_noun: str,
    reverse: Literal["variants", "groups"],
    flags: Mapping[str, str],
) -> None:
    parser.add_argument(
        "--filter",
        default="",
        metavar="REGEX",
        help="run only the groups whose name matches",
    )
    parser.add_argument(
        "--codec",
        default="",
        metavar="REGEX",
        help=f"run only the {variant_noun} whose name matches",
    )
    parser.add_argument(
        "--reverse",
        action="store_true",
        help=(
            "run the groups in reverse order, since each has one variant, "
            "rather than each group's variants"
            if reverse == "groups"
            else f"run each group's {variant_noun} in reverse order"
        ),
    )
    for flag, help in flags.items():
        parser.add_argument(flag, action="store_true", help=help)


def _inherit(args: argparse.Namespace, variable: str) -> None:
    """Passes the variable on to the workers, since pyperf passes them only
    some variables"""
    inherited = args.inherit_environ or []
    if variable not in inherited:
        args.inherit_environ = [*inherited, variable]


def _add_worker_options(
    command: list[str], args: argparse.Namespace, *, flags: Mapping[str, str]
) -> None:
    command.extend(("--filter", args.filter, "--codec", args.codec))
    if args.reverse:
        command.append("--reverse")
    for flag in flags:
        if getattr(args, flag.removeprefix("--").replace("-", "_")):
            command.append(flag)


def _python_build() -> str:
    """Whether the interpreter was built with the GIL or free-threaded"""
    return "free-threaded" if sysconfig.get_config_var("Py_GIL_DISABLED") else "GIL"
