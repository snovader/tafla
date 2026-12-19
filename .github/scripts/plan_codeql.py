"""Chooses the CodeQL analyses that a pull request runs.

codeql.yml analyzes nine languages, as CodeQL's default setup did. A push to
main, the weekly scan and a manual run analyze them all. A pull request skips
an analysis only when no file that it changes can reach that analyzer's
database, so that the analysis of the pull request's base, which main's full
scans hold, stands for it:

- Swift: autobuild builds the `swift/` packages, through `Package.swift` and
  `Package.resolved`. Nothing else reaches the Swift database, and the
  benchmarks' schemas reach it only as the generated Swift checked in under
  `swift/`.
- Rust: build mode none extracts every `.rs` file, under `rust/` and
  `python/core/native/`, and reads the Cargo manifests, the lock files and the
  toolchain.

An analysis is skipped when no changed path is one of its inputs and every
changed path lies in the trees that it allows: the other languages' trees,
outside tafla-gen's packages, and Markdown files at the root. A rename
counts both of its paths. Workflows, actions, conformance, schemas, scripts,
root configuration and any path not named here keep every analysis. The
other seven analyses, Actions among them, always run.

The files are those between the event's base and head commits, which a
rerun of the event compares again, rather than the pull request's own list,
which is its latest commit's. When the list is uncertain, every analysis
runs: when the event's count of changed files is missing or differs from the
files that the comparison listed, which lists at most 300, or when there are
none.

CI-15 replayed these rules over the 380 pull request scans of 4 to 18
December 2026: they would have skipped Swift on 161 and Rust on 125, none of
which changed one of the analyzer's inputs or reported a result.

Run in a workflow:

    gh api "repos/$REPOSITORY/compare/$BASE_SHA...$HEAD_SHA?per_page=1" \\
        --jq '(.files // [])[] | [.filename, .previous_filename // ""] | @tsv' \\
      | python3 .github/scripts/plan_codeql.py --changed-files "$COUNT"

It writes `include`, the matrix's entries as JSON, to `$GITHUB_OUTPUT`, and
the analyses that it omits, with the path that would have kept each, to
`$GITHUB_STEP_SUMMARY`. Without `--changed-files` it plans a full scan.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from collections.abc import Callable, Iterable
from dataclasses import dataclass

# The entries of default setup's matrix, as its workflow of 19 December 2026
# listed them, in its order
ANALYSES: list[dict[str, str]] = [
    {
        "language": language,
        "category": f"/language:{language}",
        "build-mode": mode,
        "runner": runner,
    }
    for language, mode, runner in (
        ("actions", "none", "ubuntu-latest"),
        ("c-cpp", "none", "ubuntu-latest"),
        ("csharp", "none", "ubuntu-latest"),
        ("go", "autobuild", "ubuntu-latest"),
        ("java-kotlin", "none", "ubuntu-latest"),
        ("javascript-typescript", "none", "ubuntu-latest"),
        ("python", "none", "ubuntu-latest"),
        ("rust", "none", "ubuntu-latest"),
        ("swift", "autobuild", "macos-latest"),
    )
]

# The comparison of two commits lists at most this many files
FILES_LIMIT = 300

# tafla-gen and its packages, whose output reaches every language
GENERATOR_PACKAGES = ("rust/gen/", "typescript/gen/", "java/gen/", "python/gen/")

XCODE = re.compile(
    r"\.(xcodeproj|xcworkspace|xcconfig|xcscheme|pbxproj|xctestplan)(/|$)"
)


def _root_markdown(path: str) -> bool:
    return "/" not in path and path.endswith(".md")


def swift_input(path: str) -> bool:
    """A path that can change what Swift's autobuild compiles."""
    name = path.rsplit("/", 1)[-1]
    return (
        path.startswith("swift/")
        or path.endswith(".swift")
        or name
        in {"Package.swift", "Package.resolved", ".swift-version", ".swift-format"}
        or XCODE.search(path) is not None
    )


def swift_allows(path: str) -> bool:
    """A path in a tree that Swift's analysis may skip."""
    if path.startswith(GENERATOR_PACKAGES):
        return False
    return _root_markdown(path) or path.startswith(
        ("go/", "typescript/", "cpp/", "java/", "csharp/", "python/", "rust/")
    )


def rust_input(path: str) -> bool:
    """A path that Rust's extraction reads, or that generates Rust: schemas
    and generated code, in any tree, whatever their case."""
    name = path.rsplit("/", 1)[-1]
    directories = path.lower().split("/")[:-1]
    return (
        path.startswith(("rust/", "python/core/native/"))
        or path.endswith((".rs", ".tafla", ".proto", ".fbs"))
        or name in {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml"}
        or ".cargo" in directories
        or "schemas" in directories
        or "generated" in directories
    )


def rust_allows(path: str) -> bool:
    """A path in a tree that Rust's analysis may skip."""
    if path.startswith(GENERATOR_PACKAGES):
        return False
    return _root_markdown(path) or path.startswith(
        (
            "go/",
            "typescript/",
            "cpp/",
            "java/",
            "csharp/",
            "swift/",
            "python/benchmarks/",
        )
    )


@dataclass
class Rule:
    is_input: Callable[[str], bool]
    allows: Callable[[str], bool]


RULES = {
    "swift": Rule(swift_input, swift_allows),
    "rust": Rule(rust_input, rust_allows),
}


@dataclass
class Decision:
    language: str
    run: bool
    reason: str


def _first(paths: list[str]) -> str:
    more = f" (+{len(paths) - 1})" if len(paths) > 1 else ""
    return f"{paths[0]}{more}"


def decide(paths: list[str] | None) -> list[Decision]:
    """Decides each selectable analysis for a pull request's changed paths,
    or runs every one when `paths` is None, or empty."""
    decisions = []
    for language, rule in RULES.items():
        if not paths:
            decisions.append(Decision(language, True, "every analysis"))
            continue

        inputs = sorted(path for path in paths if rule.is_input(path))
        outside = sorted(path for path in paths if not rule.allows(path))
        if inputs:
            decisions.append(Decision(language, True, f"input: {_first(inputs)}"))
        elif outside:
            decisions.append(Decision(language, True, f"broad: {_first(outside)}"))
        else:
            decisions.append(Decision(language, False, "no input changed"))
    return decisions


def read_paths(
    lines: Iterable[str], changed_files: int | None
) -> tuple[list[str] | None, str]:
    """Reads the comparison's files, one per line, with a rename's earlier path after
    a tab. Returns None, to run everything, when the list is uncertain."""
    if changed_files is None:
        return None, "full scan"

    files = 0
    paths: set[str] = set()
    for line in lines:
        line = line.rstrip("\n")
        if not line:
            continue
        files += 1
        paths.update(path for path in line.split("\t") if path)

    if files == 0 or files >= FILES_LIMIT or files != changed_files:
        return (
            None,
            f"uncertain: the comparison listed {files} of {changed_files} files",
        )
    return sorted(paths), f"{files} changed files"


def plan(paths: list[str] | None) -> tuple[list[dict[str, str]], list[Decision]]:
    decisions = decide(paths)
    skipped = {decision.language for decision in decisions if not decision.run}
    include = [analysis for analysis in ANALYSES if analysis["language"] not in skipped]
    return include, decisions


def summary(source: str, decisions: list[Decision]) -> str:
    lines = [
        f"### CodeQL plan\n\n{source}\n",
        "| Analysis | Runs | Why |",
        "|---|---|---|",
    ]
    for decision in decisions:
        runs = "yes" if decision.run else "**skipped**"
        lines.append(f"| {decision.language} | {runs} | `{decision.reason}` |")
    lines.append("\nThe other seven analyses always run.\n")
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--changed-files", type=int, help="the pull request's count of changed files"
    )
    arguments = parser.parse_args(argv)

    lines = sys.stdin if arguments.changed_files is not None else []
    paths, source = read_paths(lines, arguments.changed_files)
    include, decisions = plan(paths)

    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"include={json.dumps(include, separators=(',', ':'))}\n")
    report = summary(source, decisions)
    with open(
        os.environ.get("GITHUB_STEP_SUMMARY", os.devnull), "a", encoding="utf-8"
    ) as step_summary:
        step_summary.write(report)
    print(report)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
