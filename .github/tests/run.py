# /// script
# requires-python = ">=3.12"
# dependencies = ["pyyaml==6.0.3"]
# ///
"""Tests the repository's CI: its workflows, composite actions, Dependabot's
configuration and this harness, with local fixtures and stubbed writes, so
that a change to them fails here before a privileged or scheduled job runs it.

    uv run --script .github/tests/run.py [<check>...] [--no-mutants]

Runs every check, or those named, and then each mutant of mutants.yml: a
deliberate break of a workflow or an action that its check must fail on, so
that a check that passes whatever the workflows say fails too. README.md
describes the checks and their fixtures.
"""

from __future__ import annotations

import argparse
import os
import sys
import time
from pathlib import Path
from typing import Any

# The modules register their checks as they're imported
import lint  # noqa: F401
import maintenance  # noqa: F401
import persistence  # noqa: F401
import planning  # noqa: F401
import release  # noqa: F401
import suites  # noqa: F401
import yaml
from checks import CHECKS
from harness import Repository

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent


def load_fixtures() -> dict[str, Any]:
    return {
        path.stem: yaml.safe_load(path.read_text())
        for path in sorted((HERE / "fixtures").glob("*.yml"))
    }


def report_failure(name: str, message: str) -> None:
    print(f"    {message}")
    if os.environ.get("GITHUB_ACTIONS") == "true":
        print(f"::error title={name}::{message}")


def run_check(name: str, repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """A check's failures, of which an exception that it raises is one, so
    that a check that a change breaks fails, and the others still run."""
    try:
        return CHECKS[name](repository, fixtures)
    except Exception as error:  # noqa: BLE001
        return [f"{name} raised {type(error).__name__}: {error}"]


def run_checks(
    names: list[str], repository: Repository, fixtures: dict[str, Any]
) -> bool:
    passed = True
    for name in names:
        start = time.monotonic()
        failures = run_check(name, repository, fixtures)
        elapsed = time.monotonic() - start
        print(f"{'ok  ' if not failures else 'FAIL'} {name} ({elapsed:.1f} s)")
        for message in failures:
            report_failure(name, message)
        passed = passed and not failures
    return passed


def run_mutants(names: list[str], fixtures: dict[str, Any]) -> bool:
    """Each mutant's check must fail on the mutated file: one that passes
    tests nothing that the mutant breaks."""
    passed = True
    mutants = yaml.safe_load((HERE / "mutants.yml").read_text())
    for mutant in mutants:
        if mutant["check"] not in names:
            continue
        repository = Repository(ROOT)
        text = repository.read(mutant["file"])
        count = text.count(mutant["replace"])
        if count != 1:
            report_failure(
                "mutants",
                f"{mutant['name']}: {mutant['file']} has its text {count} times, rather than once",
            )
            passed = False
            continue

        mutated = Repository(
            ROOT, {mutant["file"]: text.replace(mutant["replace"], mutant["with"])}
        )
        failures = run_check(mutant["check"], mutated, fixtures)
        print(
            f"{'ok  ' if failures else 'FAIL'} mutant: {mutant['name']} fails {mutant['check']}"
        )
        if failures:
            print(f"    {failures[0].splitlines()[0]}")
        else:
            report_failure(
                "mutants",
                f"{mutant['name']}: {mutant['check']} passes on the broken {mutant['file']}",
            )
            passed = False
    return passed


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("checks", nargs="*", metavar="check", help=", ".join(CHECKS))
    parser.add_argument("--no-mutants", action="store_true", help="skip the mutants")
    arguments = parser.parse_args()

    unknown = [name for name in arguments.checks if name not in CHECKS]
    if unknown:
        parser.error(
            f"no check {', '.join(unknown)}; the checks are {', '.join(CHECKS)}"
        )

    names = arguments.checks or list(CHECKS)
    fixtures = load_fixtures()
    passed = run_checks(names, Repository(ROOT), fixtures)
    if not arguments.no_mutants:
        passed = run_mutants(names, fixtures) and passed
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
