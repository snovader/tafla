"""The unit tests of the CI's own scripts in .github/scripts, such as the
cache cleanup's and the job comparison's, run with this harness."""

from __future__ import annotations

import re
import subprocess
import sys
from typing import Any

from checks import check
from harness import Repository


@check("script-tests")
def script_tests(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """unittest's discovery of .github/scripts, in this harness's Python, which
    has PyYAML, so that the tests that need it run rather than skip. A skip
    fails too, since a test that skips here skips in every run."""
    directory = repository.root / ".github/scripts"
    if not any(directory.glob("test_*.py")):
        return []

    process = subprocess.run(
        [sys.executable, "-m", "unittest", "discover", "-s", str(directory)],
        cwd=repository.root,
        check=False,
        capture_output=True,
        text=True,
    )
    ran = re.search(r"^Ran (\d+) tests?", process.stderr, re.MULTILINE)
    skipped = re.search(r"skipped=(\d+)", process.stderr)
    print(f"    {ran.group(0) if ran else 'Ran no tests'} in .github/scripts")
    if process.returncode != 0:
        return [
            f".github/scripts: {line}" for line in process.stderr.splitlines()[-20:]
        ]
    if not ran or ran.group(1) == "0":
        return [".github/scripts has test files, but unittest ran no tests"]
    if skipped:
        return [f".github/scripts: {skipped.group(1)} tests skipped"]
    return []
