"""Checks of the composite actions that the language workflows share, run
with their commands stubbed: apt-install's updates and install."""

from __future__ import annotations

from pathlib import Path
from typing import Any

from checks import check
from harness import Repository, Stubs, run_step, step_by, temporary_directory

_STRICT_UPDATE = ["apt-get", "--error-on=any", "update"]
_INSTALL = ["apt-get", "install", "--yes", "--no-install-recommends"]


@check("apt-install")
def apt_install(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The apt-install action retries a strict update, waiting 15 and then 30
    seconds, installs once whether or not a source recovers, and fails when
    the install does or when no package is named."""
    action = repository.action("apt-install")
    step = step_by(action["runs"], name="Install the packages")
    failures = []
    for case in fixtures["apt-install"]["cases"]:
        with temporary_directory("apt-install") as temp:
            failures += _check_apt_case(step, case, temp)
    return failures


def _check_apt_case(
    step: dict[str, Any], case: dict[str, Any], temp: Path
) -> list[str]:
    sudo_rules = [
        {"args": _STRICT_UPDATE, "exit": 100, "times": case.get("failures", 0)},
        {"args": _INSTALL, "exit": 100 if case.get("install_fails") else 0},
    ]
    stubs_dir = temp / "stubs"
    stubs_dir.mkdir()
    stubs = Stubs(
        stubs_dir,
        {
            "sudo": sudo_rules,
            "sleep": [],
            "clang++": [{"args": ["-dumpversion"], "stdout": "21.1.8\n"}],
        },
    )
    step_temp = temp / "step"
    step_temp.mkdir()
    inputs = {
        "packages": case.get("packages", ""),
        "clang-runtime": str(case.get("clang-runtime", False)).lower(),
    }
    result = run_step(
        step, contexts={"inputs": inputs}, cwd=temp, temp=step_temp, env=stubs.env()
    )

    where = f"apt-install, {case['name']}"
    failures = []
    if (result.exit_code == 0) != case["succeeds"]:
        failures.append(f"{where}: exited {result.exit_code}: {result.output.strip()}")
    calls = stubs.calls("sudo")
    updates = [call for call in calls if call[-1:] == ["update"]]
    installs = [call[len(_INSTALL) :] for call in calls if call[:2] == _INSTALL[:2]]
    if any(call != _STRICT_UPDATE for call in updates):
        failures.append(
            f"{where}: updated with {updates}, rather than {_STRICT_UPDATE}"
        )
    if len(updates) != case["updates"]:
        failures.append(
            f"{where}: updated {len(updates)} times, rather than {case['updates']}"
        )
    sleeps = [call[0] for call in stubs.calls("sleep")]
    if sleeps != case["sleeps"]:
        failures.append(f"{where}: slept {sleeps}, rather than {case['sleeps']}")
    expected = [case["install"]] if "install" in case else []
    if installs != expected:
        failures.append(f"{where}: installed {installs}, rather than {expected}")
    return failures
