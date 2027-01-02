"""Static checks of the workflows, the composite actions and Dependabot's
configuration: actionlint, ShellCheck of the actions' scripts, which
actionlint doesn't read, and the inputs that each local action is given."""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import PurePosixPath
from typing import Any

from checks import check
from harness import Repository, steps_using

ACTIONLINT_VERSION = "1.7.12"

# The checks that actionlint turns off in the scripts that it passes to
# ShellCheck, whose expressions it replaces, as these do
SHELLCHECK_EXCLUDED = "SC1091,SC2194,SC2050,SC2154,SC2157"

_EXPRESSION = re.compile(r"\$\{\{.*?\}\}", re.DOTALL)
_INPUT_REFERENCE = re.compile(r"\binputs\.([A-Za-z_][A-Za-z0-9_-]*)")
_STEP_REFERENCE = re.compile(r"\bsteps\.([A-Za-z_][A-Za-z0-9_-]*)\.")


@check("actionlint")
def actionlint(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """actionlint, with ShellCheck, of every workflow. actionlint skips the
    scripts without a word when ShellCheck isn't installed, so that fails."""
    executable = shutil.which("actionlint")
    if executable is None:
        return ["actionlint isn't installed"]
    if shutil.which("shellcheck") is None:
        return [
            "ShellCheck isn't installed, so actionlint wouldn't check the workflows' scripts"
        ]

    version = subprocess.run(
        [executable, "-version"], check=False, capture_output=True, text=True
    ).stdout.split()[0]
    failures = []
    if version != ACTIONLINT_VERSION:
        print(
            f"    note: actionlint {version}, rather than the workflow's {ACTIONLINT_VERSION}"
        )

    for name in repository.workflow_files():
        path = f".github/workflows/{name}"
        process = subprocess.run(
            [executable, "-no-color", "-oneline", "-stdin-filename", path, "-"],
            check=False,
            cwd=repository.root,
            input=repository.read(path),
            capture_output=True,
            text=True,
        )
        if process.returncode != 0:
            failures.extend(
                process.stdout.splitlines() or [f"{path}: {process.stderr.strip()}"]
            )
    return failures


@check("action-inputs")
def action_inputs(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each local action is given only the inputs that it declares, and every
    input that it requires without a default; and reads only inputs that it
    declares, and outputs of steps before it that have an ID."""
    failures = []
    actions = {name: repository.action(name) for name in repository.action_names()}

    callers = [
        (f".github/workflows/{name}", repository.workflow(name))
        for name in repository.workflow_files()
    ]
    callers += [
        (f".github/actions/{name}/action.yml", action)
        for name, action in actions.items()
    ]
    for path, document in callers:
        for job_id, step in steps_using(document, "./.github/actions/"):
            failures += _check_call(path, job_id, step, actions)

    for name, action in actions.items():
        failures += _check_references(f".github/actions/{name}/action.yml", action)
    return failures


def _check_call(
    path: str, job_id: str, step: dict[str, Any], actions: dict[str, Any]
) -> list[str]:
    name = step["uses"].removeprefix("./.github/actions/").rstrip("/")
    where = f"{path} {job_id or 'step'} {step.get('name', step['uses'])!r}"
    if name not in actions:
        return [f"{where}: no action {step['uses']}"]

    declared = actions[name].get("inputs") or {}
    given = set((step.get("with") or {}).keys())
    failures = [
        f"{where}: {name} has no input {key!r}"
        for key in sorted(given - declared.keys())
    ]
    for key, spec in declared.items():
        if (
            (spec or {}).get("required")
            and "default" not in (spec or {})
            and key not in given
        ):
            failures.append(f"{where}: {name} requires the input {key!r}")
    return failures


def _check_references(path: str, action: dict[str, Any]) -> list[str]:
    declared = set((action.get("inputs") or {}).keys())
    runs = action.get("runs") or {}
    failures = []
    if runs.get("using") != "composite":
        return failures

    seen_ids: set[str] = set()
    for step in runs.get("steps", []):
        text = json.dumps(step)
        for expression in _EXPRESSION.findall(text):
            for reference in _INPUT_REFERENCE.findall(expression):
                if reference not in declared:
                    failures.append(
                        f"{path}: reads inputs.{reference}, which it doesn't declare"
                    )
            for reference in _STEP_REFERENCE.findall(expression):
                if reference not in seen_ids:
                    failures.append(
                        f"{path}: reads steps.{reference}, which no step before it has as its ID"
                    )
        if "run" in step and "shell" not in step:
            failures.append(
                f"{path}: step {step.get('name')!r} runs a script without a shell, which composites need"
            )
        if "id" in step:
            seen_ids.add(step["id"])
    return failures


@check("action-scripts")
def action_scripts(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """ShellCheck of the composite actions' bash scripts, with each expression
    replaced by underscores, as actionlint does for the workflows'."""
    if shutil.which("shellcheck") is None:
        return ["ShellCheck isn't installed"]

    failures = []
    for name in repository.action_names():
        path = f".github/actions/{name}/action.yml"
        for step in (repository.action(name).get("runs") or {}).get("steps", []):
            if "run" not in step or step.get("shell") not in ("bash", "sh"):
                continue
            script = _EXPRESSION.sub(
                lambda match: "_" * len(match.group(0)), step["run"]
            )
            failures += _shellcheck(
                f"{path} {step.get('name')!r}", script, step["shell"]
            )
    return failures


def _shellcheck(where: str, script: str, shell: str) -> list[str]:
    process = subprocess.run(
        [
            "shellcheck",
            "--norc",
            "-s",
            shell,
            "-f",
            "json",
            "-e",
            SHELLCHECK_EXCLUDED,
            "-",
        ],
        check=False,
        input=script,
        capture_output=True,
        text=True,
    )
    if process.returncode not in (0, 1):
        return [f"{where}: shellcheck failed: {process.stderr.strip()}"]
    return [
        f"{where} line {finding['line']}: SC{finding['code']} {finding['message']}"
        for finding in json.loads(process.stdout or "[]")
    ]


@check("dependency-config")
def dependency_config(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each update in .github/dependabot.yml names a known ecosystem and
    directories that hold its manifests, so that Dependabot updates them."""
    manifests: dict[str, list[str]] = fixtures["dependabot-config"]["manifests"]
    config = repository.yaml(".github/dependabot.yml")
    failures = []
    for update in config.get("updates", []):
        ecosystem = update.get("package-ecosystem")
        if ecosystem not in manifests:
            failures.append(f"dependabot.yml: unknown ecosystem {ecosystem!r}")
            continue
        directories = update.get("directories") or [update.get("directory")]
        for directory in directories:
            failures += _check_directory(
                repository, ecosystem, directory, manifests[ecosystem]
            )

    failures += _check_locks(repository, config, fixtures["dependabot-config"]["locks"])
    return failures


def _check_locks(
    repository: Repository, config: dict[str, Any], locks: dict[str, Any]
) -> list[str]:
    """Each tracked lock file lies in a directory that an update of its
    ecosystem names, or beneath one where the ecosystem reads a directory's
    whole tree. Dependabot doesn't find a workspace of its own nested in
    another's directory, such as the fuzz targets' in rust/fuzz."""
    directories: dict[str, list[PurePosixPath]] = {}
    for update in config.get("updates", []):
        named = update.get("directories") or [update.get("directory")]
        for directory in named:
            if isinstance(directory, str):
                directories.setdefault(update.get("package-ecosystem"), []).extend(
                    _expand(repository, directory)
                )

    failures = []
    for path in map(PurePosixPath, repository.tracked()):
        for ecosystem, lock in locks.items():
            if path.name not in lock["files"]:
                continue
            covered = any(
                path.parent == directory
                or (lock.get("within") and path.parent.is_relative_to(directory))
                for directory in directories.get(ecosystem, [])
            )
            if not covered:
                failures.append(f"dependabot.yml: no {ecosystem} update covers {path}")
    return failures


def _expand(repository: Repository, directory: str) -> list[PurePosixPath]:
    """The directories that a directory of dependabot.yml names, relative to
    the repository, with its glob expanded."""
    pattern = directory.strip("/")
    if not pattern:
        return [PurePosixPath(".")]
    return [
        PurePosixPath(path.relative_to(repository.root).as_posix())
        for path in repository.root.glob(pattern)
        if path.is_dir()
    ]


def _check_directory(
    repository: Repository, ecosystem: str, directory: Any, manifests: list[str]
) -> list[str]:
    if not isinstance(directory, str) or not directory.startswith("/"):
        return [f"dependabot.yml: {ecosystem} directory {directory!r} isn't absolute"]
    pattern = directory.strip("/")
    matched = (
        [path for path in repository.root.glob(pattern) if path.is_dir()]
        if pattern
        else [repository.root]
    )
    if not matched:
        return [f"dependabot.yml: {ecosystem} directory {directory} doesn't exist"]
    return [
        f"dependabot.yml: {ecosystem} directory {path.relative_to(repository.root)} has none of {manifests}"
        for path in matched
        if not any(any(path.glob(manifest)) for manifest in manifests)
    ]
