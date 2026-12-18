"""Checks the tables that ``tafla_benchmarks.report`` prints from pyperf's
results"""

import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

import pyperf

from tafla_benchmarks import report

_DOCUMENT = "document of 100 rows: serialize"
_NESTED_DOCUMENT = "nested writes: document of 100 rows"
_NESTED_VECTOR = "nested writes: vector of 100 nested tables"


class TestReport(unittest.TestCase):
    def test_prints_the_nested_writes_apart_with_ratios_to_in_place(self) -> None:
        lines = _report(
            {
                (_DOCUMENT, "tafla"): 2e-6,
                (_DOCUMENT, "msgpack"): 1e-6,
                (_NESTED_DOCUMENT, "in place"): 2e-6,
                (_NESTED_DOCUMENT, "separate builders"): 3e-6,
                (_NESTED_DOCUMENT, "in place A/A"): 2e-6,
                (_NESTED_VECTOR, "in place"): 100e-6,
                (_NESTED_VECTOR, "separate builders"): 150e-6,
            }
        )

        self.assertIn("| Benchmark | tafla | msgpack |", lines)
        self.assertIn(f"| {_DOCUMENT} | 2.000 | 1.000 (0.50×) |", lines)
        self.assertIn(
            "| Benchmark | in place | separate builders | in place A/A |", lines
        )
        self.assertIn(
            f"| {_NESTED_DOCUMENT} | 2.000 | 3.000 (1.50×) | 2.000 (1.00×) |", lines
        )
        self.assertIn(f"| {_NESTED_VECTOR} | 100.0 | 150.0 (1.50×) |  |", lines)

    def test_prints_no_ratio_without_in_place(self) -> None:
        lines = _report({(_NESTED_VECTOR, "separate builders"): 150e-6})

        self.assertIn("| Benchmark | separate builders |", lines)
        self.assertIn(f"| {_NESTED_VECTOR} | 150.0 |", lines)
        self.assertNotIn("| Benchmark | tafla |", "\n".join(lines))

    def test_prints_the_classes_that_the_workers_used(self) -> None:
        lines = _report({(_NESTED_VECTOR, "in place"): 1e-4}, implementation="python")

        self.assertIn("tafla's classes: python", lines)


def _report(
    fastest: dict[tuple[str, str], float], *, implementation: str = "native"
) -> list[str]:
    """Returns the lines that the report prints of results with the fastest
    value of each benchmark, by its group and codec"""
    benchmarks = [
        pyperf.Benchmark([_run(group, codec, value, implementation)])
        for (group, codec), value in fastest.items()
    ]

    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "results.json"
        pyperf.BenchmarkSuite(benchmarks).dump(str(path))

        output = StringIO()
        with patch("sys.argv", ["report", str(path)]), redirect_stdout(output):
            report.main()

    return output.getvalue().splitlines()


def _run(group: str, codec: str, value: float, implementation: str) -> pyperf.Run:
    metadata = {
        "name": f"{codec}: {group}",
        "group": group,
        "codec": codec,
        "tafla_implementation": implementation,
        "load_avg_1min": 1.0,
        "date": "2026-12-18T00:00:00",
        "loops": 1,
    }

    return pyperf.Run([value, value * 1.01], metadata=metadata, collect_metadata=False)


if __name__ == "__main__":
    unittest.main()
