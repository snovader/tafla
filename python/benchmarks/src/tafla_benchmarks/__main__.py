"""Runs the benchmarks with pyperf, which takes its own options too. See
README.md for full and quick runs."""

import tafla
from tafla_benchmarks.codecs import IMPLEMENTATION_VARIABLE
from tafla_benchmarks.runner import run_suite
from tafla_benchmarks.suite import selected_groups


def main() -> None:
    # Each process names protobuf's codec after the implementation that it
    # imported, so without the variable, workers would time upb, under upb's
    # name, where this process asked for pure Python. Each worker records
    # which of tafla's classes it imported, which --inherit-environ
    # TAFLA_PUREPYTHON passes on to it.
    run_suite(
        "tafla_benchmarks",
        lambda args: selected_groups(group=args.filter, codec=args.codec),
        inherited_variable=IMPLEMENTATION_VARIABLE,
        metadata={"tafla_implementation": tafla.IMPLEMENTATION},
        variant_noun="codecs",
    )


if __name__ == "__main__":
    main()
