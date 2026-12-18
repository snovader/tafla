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
from expressions import evaluate, interpolate_value, to_string
from harness import (
    Repository,
    git,
    needs_of,
    run_step,
    simulate_job,
    simulate_workflow,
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
        failures += _check_outputs(name, outputs, list(filters), called)
    return failures


def _check_outputs(
    workflow: str, outputs: dict[str, Any], filters: list[str], called: bool
) -> list[str]:
    """Evaluates every output with no filter set, every filter set, and each
    filter set alone, so that an output that reads another's filter fails:
    each output is 'true' exactly when its own filter is, and in a call that
    sets all_paths."""
    cases: list[tuple[str, dict[str, str], dict[str, Any]]] = [
        ("no filter", dict.fromkeys(filters, "false"), {}),
        ("every filter", dict.fromkeys(filters, "true"), {}),
    ]
    cases += [
        (f"only {name}", {other: str(other == name).lower() for other in filters}, {})
        for name in filters
    ]
    if called:
        cases.append(
            ("all_paths", dict.fromkeys(filters, "false"), {"all_paths": True})
        )

    failures = [
        f"{workflow}: the output {output!r} isn't named after a filter"
        for output in outputs
        if output not in filters
    ]
    for label, values, inputs in cases:
        actual = changes_outputs_for(outputs, values, inputs)
        for output, value in actual.items():
            wanted = (
                "true"
                if inputs.get("all_paths") or values.get(output) == "true"
                else "false"
            )
            if value != wanted:
                failures.append(
                    f"{workflow}: changes output {output} is {value!r} with {label}, "
                    f"rather than {wanted!r}"
                )
    return failures


def changes_outputs_for(
    outputs: dict[str, Any], filter_values: dict[str, str], inputs: dict[str, Any]
) -> dict[str, str]:
    """A changes job's outputs, given its filter's outputs and the inputs."""
    contexts = {"inputs": inputs, "steps": {"filter": {"outputs": filter_values}}}
    return {
        output: to_string(interpolate_value(str(expression), contexts))
        for output, expression in outputs.items()
    }


@check("job-selection")
def job_selection(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The jobs that each fixture's change runs in a pull request: its paths
    through the paths filter, the changes job's outputs and each job's if."""
    failures = []
    for case in fixtures["job-selection"]["cases"]:
        workflow = repository.workflow(case["workflow"])
        ran = selected_jobs(workflow, case["paths"])
        wanted = set(case["runs"])
        where = f"{case['workflow']}, {case['name']}"
        failures += [
            f"{where}: runs {job}, which the fixture doesn't expect"
            for job in sorted(ran - wanted)
        ]
        failures += [
            f"{where}: skips {job}, which the fixture expects to run"
            for job in sorted(wanted - ran)
        ]
    return failures


def selected_jobs(workflow: dict[str, Any], paths: list[str]) -> set[str]:
    """The work jobs that a pull request of the paths runs: neither the
    planner nor the jobs that run always to report on the others."""
    filters = path_filters(workflow) or {}
    values = {
        name: str(any(name in planned_outputs(filters, path) for path in paths)).lower()
        for name in filters
    }
    outputs = changes_outputs_for(
        workflow["jobs"]["changes"].get("outputs", {}), values, {}
    )
    results = simulate_workflow(
        workflow,
        github={"event_name": "pull_request", "ref": "refs/pull/1/merge"},
        inputs={},
        outputs={"changes": outputs},
        results={"changes": "success"},
    )
    return {
        job_id
        for job_id, result in results.items()
        if result != "skipped"
        and job_id != "changes"
        and not runs_always(workflow["jobs"][job_id])
    }


def runs_always(job: dict[str, Any]) -> bool:
    return "always()" in str(job.get("if", "")).replace(" ", "")


@check("aggregate")
def aggregate(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each required result, found by its name, waits on every other job of
    its workflow but its documented observers, and passes or fails as the
    fixtures' results of those jobs say it should. An observer never blocks
    the run, observes every job that the result waits on, and the result
    doesn't wait on it."""
    cases = fixtures["aggregate"]["cases"]
    failures = []
    with temporary_directory("aggregate") as temp:
        for file, spec in fixtures["aggregate"]["workflows"].items():
            spec = {"result": spec} if isinstance(spec, str) else spec
            workflow = repository.workflow(file)
            jobs = workflow["jobs"]
            found = [
                job_id
                for job_id, job in jobs.items()
                if job.get("name") == spec["result"]
            ]
            if len(found) != 1:
                failures.append(
                    f"{file}: {len(found)} jobs are named {spec['result']!r}, rather than one"
                )
                continue
            job_id = found[0]
            observers = spec.get("observers", [])
            failures += _check_result_job(file, spec["result"], job_id, jobs, observers)
            for observer in observers:
                failures += _check_observer(file, observer, job_id, jobs, observers)
            for case in cases:
                failures += _check_aggregate_case(
                    file, jobs[job_id], needs_of(jobs[job_id]), case, temp
                )
    return failures


def _check_result_job(
    file: str, name: str, job_id: str, jobs: dict[str, Any], observers: list[str]
) -> list[str]:
    needs = set(needs_of(jobs[job_id]))
    failures = (
        [] if runs_always(jobs[job_id]) else [f"{file}: {name!r} doesn't run always()"]
    )
    failures += [
        f"{file}: {name!r} doesn't wait on the job {other}"
        for other in sorted(set(jobs) - {job_id} - set(observers) - needs)
    ]
    failures += [
        f"{file}: {name!r} waits on the observer {observer}, which must not decide it"
        for observer in sorted(needs & set(observers))
    ]
    return failures


def _check_observer(
    file: str, observer: str, result: str, jobs: dict[str, Any], observers: list[str]
) -> list[str]:
    if observer not in jobs:
        return [f"{file}: the fixture's observer {observer} isn't a job"]
    job = jobs[observer]
    failures = []
    if job.get("continue-on-error") is not True:
        failures.append(
            f"{file}: the observer {observer} can fail the run, without continue-on-error"
        )
    if not runs_always(job):
        failures.append(f"{file}: the observer {observer} doesn't run always()")
    work = set(jobs) - {result} - set(observers)
    failures += [
        f"{file}: the observer {observer} doesn't observe the job {other}"
        for other in sorted(work - set(needs_of(job)))
    ]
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
