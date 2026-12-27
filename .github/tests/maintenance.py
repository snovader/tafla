"""Checks of the workflows that run on a schedule or for a bot, which a pull
request otherwise wouldn't exercise until they next run: the cache cleanup,
the weekly fuzzing's commands, and Dependabot's auto-merge."""

from __future__ import annotations

import glob
import os
import re
import shlex
import sys
from pathlib import Path
from types import ModuleType
from typing import Any

from checks import check
from expressions import ExpressionError, evaluate_condition, interpolate
from harness import (
    Repository,
    Stubs,
    matrix_entries,
    run_step,
    steps_using,
    temporary_directory,
)


@check("cache-cleanup")
def cache_cleanup(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The Caches workflow runs .github/scripts/prune_caches.py, with
    --report-only only when a manual run asks for a report, and the script's
    plan of each fixture's caches deletes exactly the caches that it
    expects. The script's own tests, which script-tests runs, cover its
    requests, retries and outcomes."""
    fixture = fixtures["cache-cleanup"]
    job = repository.workflow("caches.yml")["jobs"]["prune"]
    step = next(step for step in job["steps"] if "run" in step)
    failures = []
    for case in fixture["wrapper"]:
        with temporary_directory("caches") as temp:
            failures += _check_wrapper_case(step, case, temp)

    prune_caches = _load_script(repository, ".github/scripts/prune_caches.py")
    for case in fixture["cases"]:
        failures += _check_plan_case(prune_caches, case)
    return failures


def _check_wrapper_case(
    step: dict[str, Any], case: dict[str, Any], temp: Path
) -> list[str]:
    stubs_dir = temp / "stubs"
    stubs_dir.mkdir()
    stubs = Stubs(stubs_dir, {"python3": []})
    contexts = {
        "inputs": case.get("inputs", {}),
        "github": {"token": "fixture", "repository": "owner/repo"},
    }
    result = run_step(step, contexts=contexts, cwd=temp, temp=temp, env=stubs.env())
    where = f"cache cleanup, {case['name']}"
    if result.exit_code != 0:
        return [f"{where}: exited {result.exit_code}: {result.output.strip()}"]
    if stubs.calls("python3") != [case["runs"]]:
        return [
            f"{where}: runs python3 with {stubs.calls('python3')}, rather than {[case['runs']]}"
        ]
    return []


def _load_script(repository: Repository, path: str) -> ModuleType:
    """Loads a script as the repository holds it, a mutant's change
    included."""
    name = Path(path).stem
    module = ModuleType(name)
    module.__file__ = str(repository.root / path)
    # dataclasses look their module up by its name as they're defined
    sys.modules[name] = module
    code = compile(repository.read(path), module.__file__, "exec")
    try:
        # The repository's own script, which a mutant may have changed
        exec(code, module.__dict__)  # noqa: S102
    finally:
        del sys.modules[name]
    return module


def _check_plan_case(prune_caches: ModuleType, case: dict[str, Any]) -> list[str]:
    caches = [
        prune_caches.Cache(
            id=entry["id"],
            key=entry["key"],
            ref=entry["ref"],
            version=entry.get("version", "fixture"),
            size=entry.get("size", 0),
            created_at=prune_caches.parse_time(entry["createdAt"]),
        )
        for entry in case["caches"]
    ]
    states = {int(number): state for number, state in case["pulls"].items()}
    decided = prune_caches.plan(caches, states)
    deleted = sorted(deletion.cache.id for deletion in decided.deletions)
    unknown = sorted(decided.unknown)
    where = f"cache cleanup, {case['name']}"
    failures = []
    if deleted != sorted(case["deletes"]):
        failures.append(
            f"{where}: deletes {deleted}, rather than {sorted(case['deletes'])}"
        )
    if unknown != sorted(case.get("unknown", [])):
        failures.append(
            f"{where}: reports {unknown} as unknown, rather than {sorted(case.get('unknown', []))}"
        )
    return failures


@check("fuzz-commands")
def fuzz_commands(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The weekly fuzzing's commands, rendered for each combination of each
    job's matrix as a scheduled run renders them: each target is one that the
    language defines, and each path into the checkout that a command names
    exists."""
    workflow = repository.workflow("fuzz.yml")
    definitions = fixtures["fuzz-commands"]["targets"]
    failures = [
        f"fuzz.yml: no fixture says where job {job_id} defines its targets"
        for job_id in sorted(workflow["jobs"].keys() - definitions.keys())
    ]
    for job_id, job in workflow["jobs"].items():
        if job_id not in definitions:
            continue
        for entry in matrix_entries(job):
            failures += _check_fuzz_entry(
                repository, job_id, job, entry, definitions[job_id]
            )
    return failures


def _check_fuzz_entry(
    repository: Repository,
    job_id: str,
    job: dict[str, Any],
    entry: dict[str, Any],
    definition: dict[str, str],
) -> list[str]:
    where = f"fuzz {job_id} {entry}"
    failures = []
    target = str(entry["target"])
    pattern = re.compile(definition["pattern"].replace("{target}", re.escape(target)))
    files = glob.glob(definition["files"], root_dir=repository.root, recursive=True)
    if not any(pattern.search(repository.read(file)) for file in files):
        failures.append(
            f"{where}: no file of {definition['files']} defines the target {target!r}"
        )

    directory = ((job.get("defaults") or {}).get("run") or {}).get(
        "working-directory", "."
    )
    contexts = {
        "matrix": entry,
        "inputs": {},
        "github": {"event_name": "schedule"},
        "steps": {},
        "runner": {"temp": "/tmp"},
    }
    created: list[str] = []
    for step in job.get("steps", []):
        if "run" not in step:
            continue
        try:
            script = interpolate(step["run"], contexts)
            for value in (step.get("env") or {}).values():
                interpolate(str(value), contexts)
        except ExpressionError as error:
            failures.append(f"{where}: {error}")
            continue
        for words in _commands(script):
            paths = [
                os.path.normpath(os.path.join(directory, word))
                for word in _path_words(words)
            ]
            if words[:2] == ["mkdir", "-p"]:
                created += paths
                continue
            failures += [
                f"{where}: {step.get('name')!r} names {path}, which isn't in the checkout"
                for path in paths
                if _missing(repository, path, created)
            ]
    return failures


def _commands(script: str) -> list[list[str]]:
    joined = re.sub(r"\\\n\s*", " ", script)
    commands = []
    for line in joined.splitlines():
        try:
            commands.append(shlex.split(line, comments=True))
        except ValueError:
            continue
    return commands


def _path_words(words: list[str]) -> list[str]:
    """The words of a command that name relative paths, with an option's
    value after its `=`, but not those built from a shell variable."""
    paths = []
    for word in words:
        value = word.split("=", 1)[1] if word.startswith("-") and "=" in word else word
        if (
            "/" in value
            and "$" not in value
            and not value.startswith(("/", "-", "^"))
            and "://" not in value
        ):
            paths.append(value)
    return paths


def _missing(repository: Repository, path: str, created: list[str]) -> bool:
    """Whether a path should be in the checkout but isn't: one whose top
    directory isn't in it, or whose parent is but it isn't. A path under a
    directory that the job makes, or that a build makes, isn't checked."""
    if any(path == made or path.startswith(made + "/") for made in created):
        return False
    top = path.split("/", 1)[0]
    if not repository.is_tracked_path(top):
        return True
    parent = os.path.dirname(path)
    return repository.is_tracked_path(parent) and not repository.is_tracked_path(path)


@check("dependabot-merge")
def dependabot_merge(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The Dependabot workflow approves and auto-merges a pull request only
    for Dependabot, matched to its head commit, without checking it out or
    running on pull_request_target, and leaves the ecosystems that wait for a
    person alone, with gh stubbed."""
    workflow = repository.workflow("dependabot.yml")
    fixture = fixtures["dependabot-merge"]
    failures = []
    triggers = workflow.get("on") or {}
    if "pull_request_target" in triggers:
        failures.append(
            "dependabot.yml runs on pull_request_target, with the base's secrets and a PR's code"
        )
    for job_id, step in steps_using(workflow, "actions/checkout@"):
        failures.append(
            f"dependabot.yml {job_id}: checks out the pull request in {step.get('name', 'a step')!r}"
        )

    for job_id, job in workflow["jobs"].items():
        for actor, expected in fixture["actors"].items():
            runs = evaluate_condition(job.get("if"), {"github": {"actor": actor}})
            if runs != expected:
                failures.append(
                    f"dependabot.yml {job_id}: {'runs' if runs else 'skips'} for {actor}"
                )
        for ecosystem, merges in fixture["ecosystems"].items():
            with temporary_directory("dependabot") as temp:
                failures += _check_merge_calls(
                    job_id, job, fixture, ecosystem, merges, temp
                )
    return failures


def _check_merge_calls(
    job_id: str,
    job: dict[str, Any],
    fixture: dict[str, Any],
    ecosystem: str,
    merges: bool,
    temp: Path,
) -> list[str]:
    stubs_dir = temp / "stubs"
    stubs_dir.mkdir()
    stubs = Stubs(stubs_dir, {"gh": []})
    event = fixture["event"]
    contexts = {
        "github": {"actor": "dependabot[bot]", "event": event},
        "secrets": {"GITHUB_TOKEN": "fixture-token"},
        "steps": {"metadata": {"outputs": {"package-ecosystem": ecosystem}}},
    }
    for step in job.get("steps", []):
        if "run" in step and evaluate_condition(step.get("if"), contexts):
            result = run_step(
                step, contexts=contexts, cwd=temp, temp=temp, env=stubs.env()
            )
            if result.exit_code != 0:
                return [
                    f"dependabot.yml {job_id}, {ecosystem}: exited {result.exit_code}: {result.output.strip()}"
                ]
    url, sha = event["pull_request"]["html_url"], event["pull_request"]["head"]["sha"]
    expected = [
        [part.replace("{url}", url).replace("{sha}", sha) for part in call]
        for call in (fixture["gh_calls"] if merges else [])
    ]
    if stubs.calls("gh") != expected:
        return [
            f"dependabot.yml {job_id}, {ecosystem}: calls gh with {stubs.calls('gh')}, rather than {expected}"
        ]
    return []
