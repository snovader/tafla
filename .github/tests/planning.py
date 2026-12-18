"""Checks of what the workflows decide to run: each language workflow's
changes job, its required result, the release's plan of a pull request, and
the names that a workflow_run trigger waits on."""

from __future__ import annotations

import re
import subprocess
import tempfile
from pathlib import Path
from typing import Any

import yaml
from checks import check
from expressions import evaluate
from harness import (
    Repository,
    git,
    run_step,
    simulate_job,
    step_by,
    steps_using,
    temporary_directory,
)
from patterns import PatternError, filter_pattern_regex, matches_path_filter

_FILTER_OUTPUT = re.compile(r"steps\.filter\.outputs\.([A-Za-z0-9_-]+)")


def path_filters(workflow: dict[str, Any]) -> dict[str, list[str]] | None:
    """The filters of a workflow's dorny/paths-filter step, by output."""
    for _, step in steps_using(workflow, "dorny/paths-filter@"):
        return yaml.safe_load(step["with"]["filters"])
    return None


def planned_outputs(filters: dict[str, list[str]], path: str) -> set[str]:
    return {
        output
        for output, patterns in filters.items()
        if matches_path_filter(patterns, path)
    }


@check("planning")
def planning(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each fixture's path, alone in a change, selects the outputs of each
    workflow's changes job that the fixture expects, and no others."""
    workflows = {}
    for name in repository.workflow_files():
        workflow = repository.workflow(name)
        filters = path_filters(workflow)
        if filters is not None:
            workflows[workflow["name"]] = filters

    failures = []
    probes: dict[str, dict[str, list[str]]] = fixtures["planning"]["paths"]
    unknown = {
        name for expected in probes.values() for name in (expected or {})
    } - workflows.keys()
    failures += [
        f"planning.yml names {name}, which has no paths filter"
        for name in sorted(unknown)
    ]
    for path, expected in probes.items():
        for name, filters in workflows.items():
            try:
                actual = planned_outputs(filters, path)
            except PatternError as error:
                return [f"{name}: {error}"]
            wanted = set((expected or {}).get(name, []))
            if actual != wanted:
                failures.append(
                    f"{path}: {name} selects {sorted(actual)}, but the fixture expects {sorted(wanted)}"
                )
    return failures


@check("changes-outputs")
def changes_outputs(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each changes job exports every filter as an output, which is 'true' in
    a call that sets all_paths, as the release's are, and the filter's result
    otherwise."""
    failures = []
    for name in repository.workflow_files():
        workflow = repository.workflow(name)
        filters = path_filters(workflow)
        if filters is None:
            continue
        outputs = workflow["jobs"]["changes"].get("outputs", {})
        exported = {
            match
            for value in outputs.values()
            for match in _FILTER_OUTPUT.findall(str(value))
        }
        failures += [
            f"{name}: the filter {output!r} isn't an output"
            for output in sorted(filters.keys() - exported)
        ]
        failures += [
            f"{name}: the output reads a filter {output!r} that isn't one"
            for output in sorted(exported - filters.keys())
        ]

        called = "all_paths" in (
            ((workflow.get("on") or {}).get("workflow_call") or {}).get("inputs") or {}
        )
        for output, expression in outputs.items():
            failures += _check_output(name, output, str(expression), filters, called)
    return failures


def _check_output(
    workflow: str,
    output: str,
    expression: str,
    filters: dict[str, list[str]],
    called: bool,
) -> list[str]:
    body = expression.strip().removeprefix("${{").removesuffix("}}")
    cases = [(None, "false", "false"), (None, "true", "true")]
    if called:
        cases.append((True, "false", "true"))
    failures = []
    for all_paths, filtered, wanted in cases:
        contexts = {
            "inputs": {"all_paths": all_paths} if all_paths is not None else {},
            "steps": {"filter": {"outputs": dict.fromkeys(filters, filtered)}},
        }
        value = evaluate(body, contexts)
        if value != wanted:
            failures.append(
                f"{workflow}: changes output {output} is {value!r} with all_paths {all_paths} and filter "
                f"{filtered}, rather than {wanted!r}"
            )
    return failures


def result_job(workflow: dict[str, Any]) -> tuple[str, dict[str, Any]] | None:
    """The job that reports the workflow's required result: the one that
    runs always, after the others."""
    for job_id, job in workflow["jobs"].items():
        if str(job.get("if", "")).replace(" ", "") in ("always()", "${{always()}}"):
            return job_id, job
    return None


@check("aggregate")
def aggregate(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each required result waits on every other job of its workflow, and
    passes or fails as the fixtures' results of those jobs say it should."""
    cases = fixtures["aggregate"]["cases"]
    names = fixtures["aggregate"]["workflows"]
    failures = []
    with temporary_directory("aggregate") as temp:
        for file, check_name in names.items():
            workflow = repository.workflow(file)
            found = result_job(workflow)
            if found is None:
                failures.append(
                    f"{file}: no job runs always() to report {check_name!r}"
                )
                continue
            job_id, job = found
            if job.get("name") != check_name:
                failures.append(
                    f"{file}: the result job is named {job.get('name')!r}, not {check_name!r}"
                )
            needs = job.get("needs", [])
            needs = [needs] if isinstance(needs, str) else needs
            missing = sorted(set(workflow["jobs"]) - {job_id} - set(needs))
            failures += [
                f"{file}: {check_name!r} doesn't wait on the job {other}"
                for other in missing
            ]
            for case in cases:
                failures += _check_aggregate_case(file, job, needs, case, temp)
    return failures


def _check_aggregate_case(
    file: str, job: dict[str, Any], needs: list[str], case: dict[str, Any], temp: Path
) -> list[str]:
    """Runs the result job with the case's results: `default` for every job,
    `changes` for the planner, and `each` for each other job in turn."""
    base = {need: case["default"] for need in needs}
    if "changes" in case and "changes" in base:
        base["changes"] = case["changes"]
    variants = [base]
    if "each" in case:
        variants = [{**base, need: case["each"]} for need in needs if need != "changes"]

    failures = []
    for results in variants:
        contexts = {
            "needs": {
                need: {"result": result, "outputs": {}}
                for need, result in results.items()
            }
        }
        outcome = simulate_job(job, contexts=contexts, temp=temp, cwd=temp)
        if not outcome.ran:
            failures.append(
                f"{file}: the result job didn't run when {case['name']}: {results}"
            )
        elif outcome.passed != case["passes"]:
            verb = "passed" if outcome.passed else "failed"
            failures.append(f"{file}: the result {verb} when {case['name']}: {results}")
    return failures


@check("workflow-run-names")
def workflow_run_names(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each workflow name that a workflow_run trigger lists parses as GitHub's
    filter pattern and matches exactly one workflow: an unescaped C++ fails at
    startup on every workflow's run, and a pattern that matches nothing never
    starts the run."""
    names = [repository.workflow(file)["name"] for file in repository.workflow_files()]
    failures = []
    for file in repository.workflow_files():
        trigger = (repository.workflow(file).get("on") or {}).get("workflow_run")
        if not isinstance(trigger, dict):
            continue
        for pattern in trigger.get("workflows", []):
            try:
                regex = filter_pattern_regex(pattern)
            except PatternError as error:
                failures.append(f"{file}: {error}")
                continue
            matched = [name for name in names if regex.match(name)]
            if len(matched) != 1:
                failures.append(
                    f"{file}: workflow_run pattern {pattern!r} matches {matched}, rather than one workflow"
                )
    return failures


@check("release-plan")
def release_plan(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The release's plan of a pull request, run on a commit that makes each
    fixture's change to the checkout, selects the packages that it expects."""
    release = repository.workflow("release.yml")
    step = step_by(release["jobs"]["plan"], id="pull_request")
    failures = []
    with temporary_directory("release-plan") as temp:
        checkout = temp / "checkout"
        git(
            "worktree",
            "add",
            "--quiet",
            "--detach",
            str(checkout),
            "HEAD",
            cwd=repository.root,
        )
        try:
            base = git("rev-parse", "HEAD", cwd=checkout).stdout.strip()
            for case in fixtures["release-plan"]["cases"]:
                failures += _check_plan_case(step, case, checkout, base, temp)
        finally:
            git(
                "worktree",
                "remove",
                "--force",
                str(checkout),
                cwd=repository.root,
                check=False,
            )
            git("worktree", "prune", cwd=repository.root, check=False)
    return failures


def _check_plan_case(
    step: dict[str, Any], case: dict[str, Any], checkout: Path, base: str, temp: Path
) -> list[str]:
    git("reset", "--quiet", "--hard", base, cwd=checkout)
    git("clean", "--quiet", "-fdx", cwd=checkout)
    git("worktree", "prune", cwd=checkout)
    _apply_change(case, checkout)
    git("add", "--all", cwd=checkout)
    git(
        "commit",
        "--quiet",
        "--allow-empty",
        "--no-verify",
        "-m",
        case["name"],
        cwd=checkout,
    )

    # The plan adds a worktree of main in RUNNER_TEMP, so each case has its own
    step_temp = Path(tempfile.mkdtemp(dir=temp))
    result = run_step(
        step,
        contexts={"github": {"event_name": "pull_request"}},
        cwd=checkout,
        temp=step_temp,
    )
    if result.exit_code != 0:
        return [
            f"release plan, {case['name']}: exited {result.exit_code}: {result.output.strip()}"
        ]

    failures = []
    packages = evaluate(
        "fromJSON(packages)", {"packages": result.outputs.get("packages", "")}
    )
    # A package listed twice is built once, since the jobs ask whether the
    # list contains it
    if set(packages) != set(case["packages"]):
        failures.append(
            f"release plan, {case['name']}: plans {packages}, but the fixture expects {case['packages']}"
        )
    for output in ("go_version", "swift_version"):
        if output in case and result.outputs.get(output) != case[output]:
            failures.append(
                f"release plan, {case['name']}: {output} is {result.outputs.get(output)!r}, not {case[output]!r}"
            )
    return failures


def _apply_change(case: dict[str, Any], checkout: Path) -> None:
    for path in case.get("touch", []):
        file = checkout / path
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open("a") as stream:
            stream.write("\n")
    for command in case.get("run", []):
        subprocess.run(
            command, shell=True, cwd=checkout, check=True, capture_output=True
        )
