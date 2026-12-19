"""The repository's workflows and actions as data, and the means to run their
steps' scripts locally: with fixtures for GitHub's contexts, and stub commands
in place of those that would write to GitHub or a registry.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable, Collection, Iterator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import yaml
from expressions import evaluate_condition, interpolate

STUB = Path(__file__).with_name("stub.py")

# Git in a fixture reads none of the machine's configuration, such as hooks or
# signing, which a runner doesn't have
ISOLATED_GIT = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}


class Repository:
    """The files of a checkout, with some replaced, as a mutant replaces a
    workflow's text to check that a check fails on it."""

    def __init__(self, root: Path, overrides: Mapping[str, str] | None = None) -> None:
        self.root = root
        self.overrides = dict(overrides or {})
        self._tracked: list[str] | None = None

    def read(self, path: str) -> str:
        if path in self.overrides:
            return self.overrides[path]
        return (self.root / path).read_text()

    def yaml(self, path: str) -> dict[str, Any]:
        document = yaml.safe_load(self.read(path))
        # YAML 1.1 reads the key on as true
        if isinstance(document, dict) and True in document:
            document["on"] = document.pop(True)
        return document

    def workflow(self, name: str) -> dict[str, Any]:
        return self.yaml(f".github/workflows/{name}")

    def action(self, name: str) -> dict[str, Any]:
        return self.yaml(f".github/actions/{name}/action.yml")

    def workflow_files(self) -> list[str]:
        return sorted(
            path.name for path in (self.root / ".github/workflows").glob("*.yml")
        )

    def action_names(self) -> list[str]:
        return sorted(
            path.parent.name
            for path in (self.root / ".github/actions").glob("*/action.yml")
        )

    def tracked(self) -> list[str]:
        if self._tracked is None:
            output = subprocess.run(
                ["git", "ls-files", "-z"],
                cwd=self.root,
                check=True,
                capture_output=True,
                text=True,
            ).stdout
            self._tracked = [path for path in output.split("\0") if path]
        return self._tracked

    def is_tracked_path(self, path: str) -> bool:
        """Whether a file, or a directory of files, is in the checkout."""
        prefix = path.rstrip("/") + "/"
        return any(
            tracked == path or tracked.startswith(prefix) for tracked in self.tracked()
        )


def step_by(
    job: Mapping[str, Any], *, id: str | None = None, name: str | None = None
) -> dict[str, Any]:
    for step in job.get("steps", []):
        if (id is not None and step.get("id") == id) or (
            name is not None and step.get("name") == name
        ):
            return step
    raise LookupError(f"no step with id {id!r} or name {name!r}")


def steps_using(
    document: Mapping[str, Any], prefix: str
) -> Iterator[tuple[str, dict[str, Any]]]:
    """Each step of a workflow's jobs, or of a composite action, whose `uses`
    starts with a prefix, with its job's ID, or '' in an action."""
    if "jobs" in document:
        for job_id, job in document["jobs"].items():
            for step in job.get("steps", []):
                if str(step.get("uses", "")).startswith(prefix):
                    yield job_id, step
    else:
        for step in document.get("runs", {}).get("steps", []):
            if str(step.get("uses", "")).startswith(prefix):
                yield "", step


class Stubs:
    """A directory of commands that log their arguments and answer from rules,
    first on PATH, in place of commands such as gh and npm.

    A rule is a dict of `args`, a prefix of the arguments in which `*`
    matches any one, and the `stdout` and `exit` code to answer with."""

    def __init__(
        self, directory: Path, commands: Mapping[str, list[dict[str, Any]]]
    ) -> None:
        self.directory = directory
        self.log = directory / "calls.jsonl"
        self.log.touch()
        for command, rules in commands.items():
            rules_path = directory / f"{command}.rules.json"
            rules_path.write_text(json.dumps(rules))
            executable = directory / command
            # The interpreter by its path, so that a stub can stand in for
            # python3 itself
            executable.write_text(
                f'#!/bin/sh\nexec "{sys.executable}" "{STUB}" "{command}" "{rules_path}" "$@"\n'
            )
            executable.chmod(0o755)

    def env(self) -> dict[str, str]:
        return {
            "PATH": f"{self.directory}{os.pathsep}{os.environ['PATH']}",
            "STUB_LOG": str(self.log),
        }

    def calls(self, command: str | None = None) -> list[list[str]]:
        calls = [json.loads(line) for line in self.log.read_text().splitlines()]
        return [
            call["args"]
            for call in calls
            if command is None or call["command"] == command
        ]


@dataclass
class StepResult:
    exit_code: int
    stdout: str
    stderr: str
    outputs: dict[str, str] = field(default_factory=dict)

    @property
    def output(self) -> str:
        return self.stdout + self.stderr


def shell_command(shell: str | None, script: Path) -> list[str]:
    """The command that a runner on Linux runs a script with: `bash -e` when
    the step names no shell, and with pipefail too when it names bash."""
    bash = shutil.which("bash") or "bash"
    if shell is None:
        return [bash, "-e", str(script)]
    if shell == "bash":
        return [bash, "--noprofile", "--norc", "-eo", "pipefail", str(script)]
    if shell == "sh":
        return ["sh", "-e", str(script)]
    raise ValueError(f"the harness doesn't run {shell} steps")


def run_script(
    script: str,
    *,
    shell: str | None,
    cwd: Path,
    env: Mapping[str, str],
    temp: Path,
) -> StepResult:
    """Runs a step's script, as rendered, with RUNNER_TEMP and GITHUB_OUTPUT in
    a directory of the test's own, and returns its outputs."""
    script_path = temp / "step.sh"
    script_path.write_text(script)
    outputs_path = temp / "github_output"
    outputs_path.write_text("")
    runner_temp = temp / "runner"
    runner_temp.mkdir(exist_ok=True)

    environment = {
        **os.environ,
        "GITHUB_OUTPUT": str(outputs_path),
        "RUNNER_TEMP": str(runner_temp),
        "GITHUB_ACTIONS": "true",
        **ISOLATED_GIT,
        **env,
    }
    process = subprocess.run(
        shell_command(shell, script_path),
        check=False,
        cwd=cwd,
        env=environment,
        capture_output=True,
        text=True,
        timeout=120,
    )
    return StepResult(
        process.returncode,
        process.stdout,
        process.stderr,
        parse_outputs(outputs_path.read_text()),
    )


def parse_outputs(text: str) -> dict[str, str]:
    """GITHUB_OUTPUT's name=value lines, and name<<delimiter blocks."""
    outputs = {}
    lines = iter(text.splitlines())
    for line in lines:
        if "<<" in line and ("=" not in line or line.index("<<") < line.index("=")):
            name, delimiter = line.split("<<", 1)
            value = []
            for inner in lines:
                if inner == delimiter:
                    break
                value.append(inner)
            outputs[name] = "\n".join(value)
        elif "=" in line:
            name, value = line.split("=", 1)
            outputs[name] = value
    return outputs


def render_env(
    *layers: Mapping[str, Any] | None, contexts: Mapping[str, Any]
) -> dict[str, str]:
    """A step's environment from the workflow's, the job's and its own `env`,
    each interpolated, the later overriding the earlier."""
    environment: dict[str, str] = {}
    for layer in layers:
        for name, value in (layer or {}).items():
            environment[name] = interpolate(
                str(value) if not isinstance(value, bool) else str(value).lower(),
                contexts,
            )
    return environment


def run_step(
    step: Mapping[str, Any],
    *,
    contexts: Mapping[str, Any],
    cwd: Path,
    temp: Path,
    env: Mapping[str, str] | None = None,
    inherited_env: tuple[Mapping[str, Any] | None, ...] = (),
    shell: str | None = None,
) -> StepResult:
    """Renders a step's script and environment in the given contexts, and runs
    it. `env` adds to the step's environment, as stubs' PATH does."""
    script = interpolate(step["run"], contexts)
    environment = {
        **render_env(*inherited_env, step.get("env"), contexts=contexts),
        **(env or {}),
    }
    return run_script(
        script, shell=step.get("shell", shell), cwd=cwd, env=environment, temp=temp
    )


@dataclass
class JobOutcome:
    ran: bool
    passed: bool
    steps: list[tuple[str, StepResult | None]] = field(default_factory=list)


def simulate_job(
    job: Mapping[str, Any],
    *,
    contexts: Mapping[str, Any],
    temp: Path,
    cwd: Path,
    env: Mapping[str, str] | None = None,
) -> JobOutcome:
    """Runs a job whose steps are all scripts, evaluating each step's `if:`
    against the results of the steps before it, as a runner does. The job's
    own `if:` is evaluated with the status that its needs' results give."""
    needs = contexts.get("needs", {})
    needs_status = {
        "success": all(need.get("result") == "success" for need in needs.values()),
        "failure": any(need.get("result") == "failure" for need in needs.values()),
        "cancelled": False,
    }
    if not evaluate_condition(job.get("if"), contexts, needs_status):
        return JobOutcome(ran=False, passed=True)

    outcome = JobOutcome(ran=True, passed=True)
    for step in job.get("steps", []):
        status = {
            "success": outcome.passed,
            "failure": not outcome.passed,
            "cancelled": False,
        }
        if not evaluate_condition(step.get("if"), contexts, status):
            outcome.steps.append((step.get("name", ""), None))
            continue
        if "run" not in step:
            raise ValueError(
                f"step {step.get('name')!r} uses an action, which simulate_job doesn't run"
            )
        result = run_step(step, contexts=contexts, cwd=cwd, temp=temp, env=env)
        outcome.steps.append((step.get("name", ""), result))
        if result.exit_code != 0:
            outcome.passed = False
    return outcome


@contextmanager
def temporary_directory(prefix: str) -> Iterator[Path]:
    with tempfile.TemporaryDirectory(prefix=f"tafla-ci-{prefix}-") as directory:
        yield Path(directory)


def git(*args: str, cwd: Path, check: bool = True) -> subprocess.CompletedProcess[str]:
    environment = {
        **os.environ,
        **ISOLATED_GIT,
        "GIT_AUTHOR_NAME": "Fixture",
        "GIT_AUTHOR_EMAIL": "fixture@example.com",
        "GIT_COMMITTER_NAME": "Fixture",
        "GIT_COMMITTER_EMAIL": "fixture@example.com",
    }
    return subprocess.run(
        ["git", *args],
        cwd=cwd,
        env=environment,
        check=check,
        capture_output=True,
        text=True,
    )


def matrix_entries(job: Mapping[str, Any]) -> list[dict[str, Any]]:
    """The combinations of a job's matrix: the product of its dimensions,
    each extended or added to by `include`, as GitHub expands them, less
    those that `exclude` names. A job without a matrix has one, empty."""
    matrix = (job.get("strategy") or {}).get("matrix")
    if not matrix:
        return [{}]
    if isinstance(matrix, str):
        raise TypeError(
            f"the harness doesn't expand a matrix from an expression: {matrix}"
        )

    dimensions = {
        key: value for key, value in matrix.items() if key not in ("include", "exclude")
    }
    entries: list[dict[str, Any]] = [{}]
    for key, values in dimensions.items():
        entries = [{**entry, key: value} for entry in entries for value in values]
    if not dimensions:
        entries = []

    for exclusion in matrix.get("exclude") or []:
        entries = [
            entry
            for entry in entries
            if any(entry.get(key) != value for key, value in exclusion.items())
        ]
    for inclusion in matrix.get("include") or []:
        extended = False
        for entry in entries:
            if all(
                entry.get(key, value) == value
                for key, value in inclusion.items()
                if key in dimensions
            ):
                entry.update(
                    {
                        key: value
                        for key, value in inclusion.items()
                        if key not in dimensions or key in entry
                    }
                )
                extended = True
        if not extended:
            entries.append(dict(inclusion))
    return entries


def needs_of(job: Mapping[str, Any]) -> list[str]:
    needs = job.get("needs", [])
    return [needs] if isinstance(needs, str) else list(needs)


def topological_order(jobs: Mapping[str, Any]) -> list[str]:
    order: list[str] = []
    visiting: set[str] = set()

    def visit(job_id: str) -> None:
        if job_id in order:
            return
        if job_id in visiting:
            raise ValueError(f"the jobs' needs cycle through {job_id}")
        visiting.add(job_id)
        for need in needs_of(jobs[job_id]):
            visit(need)
        visiting.discard(job_id)
        order.append(job_id)

    for job_id in jobs:
        visit(job_id)
    return order


def simulate_workflow(
    workflow: Mapping[str, Any],
    *,
    github: Mapping[str, Any],
    inputs: Mapping[str, Any],
    outputs: Mapping[str, Mapping[str, str]],
    results: Mapping[str, str] | None = None,
    fails: Collection[str] = (),
) -> dict[str, str]:
    """Each job's result in a run in which the jobs that `results` names end
    so without their `if:` being evaluated, as a planner whose outputs
    `outputs` gives, those that `fails` names fail if they run, and every
    other job that runs succeeds. A job whose `if:` calls no status function
    runs only when all its needs succeeded, as GitHub runs it."""
    jobs = workflow["jobs"]
    decided = dict(results or {})
    final: dict[str, str] = {}
    for job_id in topological_order(jobs):
        if job_id in decided:
            final[job_id] = decided[job_id]
            continue
        needs = {
            need: {"result": final[need], "outputs": dict(outputs.get(need, {}))}
            for need in needs_of(jobs[job_id])
        }
        contexts = {"github": github, "inputs": inputs, "needs": needs, "vars": {}}
        status = {
            "success": all(need["result"] == "success" for need in needs.values()),
            "failure": any(need["result"] == "failure" for need in needs.values()),
            "cancelled": False,
        }
        if evaluate_condition(jobs[job_id].get("if"), contexts, status):
            final[job_id] = "failure" if job_id in fails else "success"
        else:
            final[job_id] = "skipped"
    return final


@dataclass
class ActionStep:
    """A composite action's step as a run took it: whether it ran, its outcome,
    and its conclusion, which `continue-on-error` makes a success, with a
    script's result, or the `with` that a step that uses an action was given."""

    name: str
    id: str | None
    ran: bool
    outcome: str | None = None
    conclusion: str | None = None
    result: StepResult | None = None
    given: dict[str, str] = field(default_factory=dict)


# A step that uses an action is answered by the test: given the step and its
# rendered `with`, its outcome and outputs
UsesHandler = Callable[[Mapping[str, Any], dict[str, str]], tuple[str, dict[str, str]]]


def run_composite(
    action: Mapping[str, Any],
    *,
    inputs: Mapping[str, str],
    github: Mapping[str, Any],
    workspace: Path,
    temp: Path,
    uses: UsesHandler,
    env: dict[str, str],
    path: Mapping[str, str] | None = None,
) -> list[ActionStep]:
    """Runs a composite action's steps in order, as a runner does: each step's
    `if:` with the action's inputs, its defaults included, the outputs and
    outcomes of the steps before it, and the job's `env`, which a script
    adds to through GITHUB_ENV. A script runs in the workspace; a step that
    uses an action is answered by `uses`. `env` holds the job's environment
    when the action starts, and holds it when the action ends, as a later
    step of the job would see it. `path` adds to every script's environment,
    as stubs' PATH does."""
    declared = action.get("inputs") or {}
    given_inputs = {
        name: str(inputs.get(name, (spec or {}).get("default", "")))
        for name, spec in declared.items()
    }
    steps: dict[str, dict[str, Any]] = {}
    taken: list[ActionStep] = []
    env_file = temp / "github_env"
    failed = False
    for step in action["runs"]["steps"]:
        contexts = {
            "inputs": given_inputs,
            "github": github,
            "env": dict(env),
            "steps": steps,
        }
        status = {"success": not failed, "failure": failed, "cancelled": False}
        record = ActionStep(step.get("name", ""), step.get("id"), ran=False)
        taken.append(record)
        if not evaluate_condition(step.get("if"), contexts, status):
            continue

        record.ran = True
        outputs: dict[str, str]
        if "run" in step:
            env_file.write_text("")
            script_env = {
                **env,
                **render_env(step.get("env"), contexts=contexts),
                **(path or {}),
                "GITHUB_ENV": str(env_file),
                "GITHUB_WORKSPACE": str(workspace),
            }
            script = interpolate(step["run"], contexts)
            record.result = run_script(
                script,
                shell=step.get("shell"),
                cwd=workspace,
                env=script_env,
                temp=temp,
            )
            env.update(parse_outputs(env_file.read_text()))
            outputs = record.result.outputs
            record.outcome = "success" if record.result.exit_code == 0 else "failure"
        else:
            # Rendered as an env is, a boolean as true or false
            record.given = render_env(step.get("with"), contexts=contexts)
            record.outcome, outputs = uses(step, record.given)

        record.conclusion = (
            "success" if step.get("continue-on-error") is True else record.outcome
        )
        failed = failed or record.conclusion == "failure"
        if record.id is not None:
            steps[record.id] = {
                "outputs": outputs,
                "outcome": record.outcome,
                "conclusion": record.conclusion,
            }
    return taken
