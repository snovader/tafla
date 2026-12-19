"""Tests of plan_codeql.py, from pull requests that CI-15 replayed.

Run from this directory, with the standard library alone:

    python3 -m unittest test_plan_codeql
"""

from __future__ import annotations

import json
import os
import re
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from unittest import mock

import plan_codeql
from plan_codeql import ANALYSES, decide, plan, read_paths

WORKFLOW = Path(__file__).parent.parent / "workflows" / "codeql.yml"


def runs(paths: list[str] | None) -> dict[str, bool]:
    return {decision.language: decision.run for decision in decide(paths)}


def languages(include: list[dict[str, str]]) -> list[str]:
    return [analysis["language"] for analysis in include]


class Selection(unittest.TestCase):
    def test_other_runtimes_skip_both(self) -> None:
        # #452: C++ and Go
        paths = [
            "cpp/include/tafla/table_builder.hpp",
            "cpp/tests/exception_safety_test.cpp",
            "go/CHANGELOG.md",
            "go/table_builder.go",
            "go/tests/table_builder_test.go",
        ]
        self.assertEqual(runs(paths), {"swift": False, "rust": False})

    def test_root_markdown_skips_both(self) -> None:
        self.assertEqual(
            runs(["README.md", "SPEC.md"]), {"swift": False, "rust": False}
        )

    def test_rust_runs_swift_skips(self) -> None:
        # #454: Rust's benchmarks and runtime
        paths = ["rust/benchmarks/src/builders/chain.rs", "rust/core/CHANGELOG.md"]
        self.assertEqual(runs(paths), {"swift": False, "rust": True})

    def test_native_python_runs_rust(self) -> None:
        # #443: PyO3's sources are Rust
        self.assertEqual(
            runs(["python/core/native/src/writer.rs"]), {"swift": False, "rust": True}
        )

    def test_pure_python_keeps_rust(self) -> None:
        # #101: python/ is outside Rust's allowed trees, but for benchmarks
        self.assertEqual(
            runs(["python/core/src/tafla/__init__.py"]), {"swift": False, "rust": True}
        )
        self.assertEqual(
            runs(["python/benchmarks/README.md"]), {"swift": False, "rust": False}
        )

    def test_python_lock_keeps_rust(self) -> None:
        # Dependabot's uv bumps
        self.assertEqual(
            runs(["python/pyproject.toml", "python/uv.lock"]),
            {"swift": False, "rust": True},
        )

    def test_swift_runs_rust_skips(self) -> None:
        # #497: Swift's README alone
        self.assertEqual(runs(["swift/README.md"]), {"swift": True, "rust": False})

    def test_swift_package_resolution_runs_swift(self) -> None:
        # Dependabot's Swift bumps, and the root manifest
        self.assertTrue(runs(["swift/benchmarks/Package.resolved"])["swift"])
        self.assertTrue(runs(["Package.swift"])["swift"])
        self.assertTrue(runs(["Tafla.xcodeproj/project.pbxproj"])["swift"])

    def test_generated_code_in_another_tree_keeps_rust(self) -> None:
        # #457: generated C++, whatever the directory's case
        self.assertEqual(
            runs(["cpp/tests/generated/generated_presence_test.cpp"]),
            {"swift": False, "rust": True},
        )
        self.assertTrue(
            runs(["csharp/benchmarks/Tafla.Benchmarks/Generated/Lists/Lists.cs"])[
                "rust"
            ]
        )

    def test_schemas_keep_both(self) -> None:
        # #677: a benchmark schema, outside every allowed tree
        self.assertEqual(
            runs(["benchmarks/schemas/lists.tafla"]), {"swift": True, "rust": True}
        )
        self.assertTrue(runs(["cpp/tests/nesting.tafla"])["rust"])
        self.assertFalse(runs(["cpp/tests/nesting.tafla"])["swift"])

    def test_generator_keeps_both(self) -> None:
        # #627: tafla-gen, whose output reaches Swift too
        self.assertEqual(runs(["rust/gen/src/check.rs"]), {"swift": True, "rust": True})
        # #596: a generator package
        self.assertEqual(
            runs(["typescript/gen/package.json"]), {"swift": True, "rust": True}
        )

    def test_workflows_and_actions_keep_both(self) -> None:
        # #672, #558
        self.assertEqual(
            runs([".github/workflows/java.yml"]), {"swift": True, "rust": True}
        )
        self.assertEqual(
            runs([".github/actions/publish-maven/action.yml"]),
            {"swift": True, "rust": True},
        )

    def test_unknown_paths_keep_both(self) -> None:
        for path in (
            "conformance/cases.json",
            "scripts/version.sh",
            ".gitattributes",
            "new/file.txt",
        ):
            with self.subTest(path=path):
                self.assertEqual(runs([path]), {"swift": True, "rust": True})

    def test_one_broad_path_keeps_an_otherwise_skipped_analysis(self) -> None:
        self.assertEqual(
            runs(["go/table_builder.go", "conformance/cases.json"]),
            {"swift": True, "rust": True},
        )

    def test_reason_names_the_first_input(self) -> None:
        reasons = {
            d.language: d.reason for d in decide(["swift/b.swift", "swift/a.swift"])
        }
        self.assertEqual(reasons["swift"], "input: swift/a.swift (+1)")
        self.assertEqual(reasons["rust"], "no input changed")


class Uncertainty(unittest.TestCase):
    def test_full_scan_without_a_pull_request(self) -> None:
        paths, _ = read_paths([], None)
        self.assertEqual(languages(plan(paths)[0]), languages(ANALYSES))

    def test_no_files_runs_everything(self) -> None:
        paths, source = read_paths([], 0)
        self.assertEqual(languages(plan(paths)[0]), languages(ANALYSES))
        self.assertIn("uncertain", source)

    def test_a_count_that_differs_runs_everything(self) -> None:
        paths, source = read_paths(["go/a.go\t\n"], 2)
        self.assertEqual(languages(plan(paths)[0]), languages(ANALYSES))
        self.assertIn("1 of 2", source)

    def test_the_comparison_limit_runs_everything(self) -> None:
        lines = [f"go/{index}.go\t\n" for index in range(plan_codeql.FILES_LIMIT)]
        paths, _ = read_paths(lines, plan_codeql.FILES_LIMIT)
        self.assertEqual(languages(plan(paths)[0]), languages(ANALYSES))

    def test_a_rename_counts_both_paths(self) -> None:
        # A Swift file moved into Go's tree still changes Swift's inputs
        paths, _ = read_paths(["go/moved.go\tswift/Sources/Tafla/old.swift\n"], 1)
        self.assertEqual(paths, ["go/moved.go", "swift/Sources/Tafla/old.swift"])
        self.assertTrue(runs(paths)["swift"])


class Matrix(unittest.TestCase):
    def test_skipping_leaves_the_other_analyses_in_order(self) -> None:
        include, _ = plan(["go/table_builder.go"])
        self.assertEqual(
            languages(include),
            [
                "actions",
                "c-cpp",
                "csharp",
                "go",
                "java-kotlin",
                "javascript-typescript",
                "python",
            ],
        )

    def test_workflow_falls_back_to_every_analysis(self) -> None:
        # The matrix's list for a plan that failed is ANALYSES, entry for entry
        text = WORKFLOW.read_text(encoding="utf-8")
        match = re.search(r"needs\.plan\.outputs\.include \|\| '(\[.*?\])'", text)
        assert match is not None, "codeql.yml's matrix has no fallback list"
        self.assertEqual(json.loads(match.group(1)), ANALYSES)

    def test_main_writes_the_output_and_summary(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory, "output")
            step_summary = Path(directory, "summary")
            environment = {
                "GITHUB_OUTPUT": str(output),
                "GITHUB_STEP_SUMMARY": str(step_summary),
            }
            with (
                mock.patch.dict(os.environ, environment),
                mock.patch("sys.stdin", StringIO("go/a.go\t\nREADME.md\t\n")),
                redirect_stdout(StringIO()),
            ):
                self.assertEqual(plan_codeql.main(["--changed-files", "2"]), 0)

            key, value = output.read_text(encoding="utf-8").strip().split("=", 1)
            self.assertEqual(key, "include")
            self.assertNotIn("swift", languages(json.loads(value)))
            self.assertIn(
                "| swift | **skipped** |", step_summary.read_text(encoding="utf-8")
            )


if __name__ == "__main__":
    unittest.main()
