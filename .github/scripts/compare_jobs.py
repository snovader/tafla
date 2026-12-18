"""Compares the jobs that a workflow's plan selected with their results.

A language's required check, such as `Go checks`, fails only when one of the
jobs that it needs reports failure or cancellation as a whole. GitHub reduces
a matrix's entries to one result, and an entry that never got a runner, and
was cancelled, has left that result a success. This comparison reads every
job of the run from the API instead, and checks each against the plan of the
workflow's `Changes` job:

- the plan succeeded,
- each job, and each entry of a matrix, that the plan selected succeeded,
  in the run's latest attempt, or in an earlier one that a partial rerun
  carried over, and
- each job that the plan didn't select was skipped or never listed.

Anything else is a discrepancy, as is a job of the workflow that the
description below doesn't name, or results that can't be read.

The workflow describes its jobs in `EXPECTED_JOBS`, as JSON:

    {
      "planner": "Changes",
      "ignore": ["Go checks"],
      "jobs": [
        {"name": "Test ({os}, Go {go})",
         "matrix": {"os": ["ubuntu-latest"], "go": ["stable", "1.23"]},
         "when": ["go"], "unless": ["skip_benchmarks"]}
      ]
    }

A job runs when any flag of `when` is true, or has no `when`, and no flag of
`unless` is. The flags are the plan's outputs, in `PLAN`, and the workflow's
inputs, in `INPUTS`: 'true' and true are true. A matrix's entries are the
product of its values, named by the job's name with `{key}` replaced by the
entry's value. Skipped as a whole, a matrix job is listed under its name
unexpanded, with `${{ matrix.key }}`.

In a reusable workflow, GitHub names each job `<caller> / <job>`. The
comparison finds its own job by `CHECK_RUN_ID`, takes the prefix from its
name, and compares only the jobs under it, so that a release run's other jobs
don't count. Its own name contains no ` / ` of its own.

It reads the jobs a few times, a while apart, while a selected job is missing
or unfinished, since the API can lag behind the jobs that the comparison
needs, and then reports what is still missing. It never waits on the run.
"""

from __future__ import annotations

import itertools
import json
import os
import sys
import time
import urllib.error
import urllib.request
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from typing import Any

# A job of the API, as a dict of its JSON
Job = dict[str, Any]

READ_ATTEMPTS = 6
READ_DELAY_SECONDS = 10

# The text of each problem, for the summary and the annotations' titles
PROBLEMS = {
    "planner": "The plan did not succeed",
    "missing": "Selected, but not listed in the run",
    "unassigned": "Selected, but never got a runner",
    "cancelled": "Selected, but cancelled",
    "failed": "Selected, but failed",
    "skipped": "Selected, but skipped",
    "unfinished": "Selected, but not finished",
    "other": "Selected, but did not succeed",
    "unselected": "Not selected, but ran",
    "unknown": "Not described by the comparison",
    "unreadable": "The results could not be read",
}


@dataclass
class Expected:
    """A job, or an entry of a matrix, that the plan selects or omits."""

    name: str
    selected: bool
    # The name of a matrix job that was skipped as a whole, unexpanded
    skeleton: str | None = None


@dataclass
class Finding:
    """A discrepancy between the plan and a job's result."""

    problem: str
    name: str
    detail: str
    url: str


@dataclass
class Entry:
    """The outcome of one expected job, for the summary."""

    name: str
    selected: bool
    outcome: str
    url: str


@dataclass
class Report:
    findings: list[Finding] = field(default_factory=list)
    entries: list[Entry] = field(default_factory=list)
    # Whether a later read might still find what this one missed
    pending: bool = False


def is_true(value: object) -> bool:
    return value is True or value == "true"


def expected_jobs(description: dict[str, Any], flags: dict[str, Any]) -> list[Expected]:
    """Expands the description into the jobs and matrix entries that it names."""
    jobs = []

    for job in description["jobs"]:
        when = job.get("when")
        selected = (
            when is None or any(is_true(flags.get(flag)) for flag in when)
        ) and not any(is_true(flags.get(flag)) for flag in job.get("unless", []))

        matrix = job.get("matrix")
        if not matrix:
            jobs.append(Expected(job["name"], selected))
            continue

        skeleton = job["name"]
        for key in matrix:
            skeleton = skeleton.replace(f"{{{key}}}", f"${{{{ matrix.{key} }}}}")

        keys = list(matrix)
        for values in itertools.product(*(matrix[key] for key in keys)):
            name = job["name"]
            for key, value in zip(keys, values, strict=True):
                name = name.replace(f"{{{key}}}", str(value))
            jobs.append(Expected(name, selected, skeleton))

    return jobs


def latest_jobs(
    jobs: Iterable[Job], run_attempt: int
) -> tuple[dict[str, Job], set[str]]:
    """Picks each name's job of the latest attempt, up to the run's own.

    Returns those jobs by name, and the names whose job a partial rerun
    carried over from an earlier attempt: GitHub copies a job that succeeded
    into the rerun's attempt, with the runner and times of the original.
    """
    latest: dict[str, Job] = {}
    earlier: dict[tuple[str, Any, Any], int] = {}

    for job in jobs:
        attempt = job["run_attempt"]
        if attempt > run_attempt:
            continue

        name = job["name"]
        key = (name, job.get("runner_id"), job.get("started_at"))
        earlier[key] = min(attempt, earlier.get(key, attempt))
        current = latest.get(name)
        if current is None or attempt > current["run_attempt"]:
            latest[name] = job

    carried = {
        name
        for name, job in latest.items()
        if job.get("runner_id")
        and earlier[(name, job.get("runner_id"), job.get("started_at"))]
        < job["run_attempt"]
    }

    return latest, carried


def classify(job: Job) -> str | None:
    """Names the problem of a selected job's result, or None if it succeeded."""
    if job.get("status") != "completed":
        return "unfinished"

    conclusion = job.get("conclusion")
    if conclusion == "success":
        return None
    if conclusion == "cancelled":
        # GitHub cancels a job that it couldn't give a runner, which then has
        # no runner and no steps
        return (
            "unassigned"
            if not job.get("runner_id") and not job.get("steps")
            else "cancelled"
        )
    if conclusion in ("failure", "timed_out"):
        return "failed"
    if conclusion == "skipped":
        return "skipped"
    return "other"


def compare(
    description: dict[str, Any],
    plan_result: str,
    flags: dict[str, Any],
    jobs: list[Job],
    *,
    run_attempt: int,
    check_run_id: int,
    run_url: str,
) -> Report:
    """Compares the plan's jobs with their results, as listed by the API."""
    report = Report()

    own = next((job for job in jobs if job.get("id") == check_run_id), None)
    if own is None:
        report.pending = True
        report.findings.append(
            Finding(
                "unreadable",
                "",
                f"The run does not list this job, {check_run_id}",
                run_url,
            )
        )
        return report

    # A reusable workflow's jobs are named after their caller's
    prefix, separator, _ = own["name"].rpartition(" / ")
    prefix += separator

    workflow_jobs = [job for job in jobs if job["name"].startswith(prefix)]
    latest, carried = latest_jobs(workflow_jobs, run_attempt)

    def url_of(job: Job | None) -> str:
        return (job.get("html_url") or run_url) if job else run_url

    planner_name = prefix + description["planner"]
    planner = latest.get(planner_name)
    if plan_result != "success":
        report.findings.append(
            Finding(
                "planner",
                planner_name,
                f"The plan ended {plan_result or 'without a result'}",
                url_of(planner),
            )
        )
        return report

    known = {own["name"], planner_name}
    known.update(prefix + name for name in description.get("ignore", []))

    for expected in expected_jobs(description, flags):
        name = prefix + expected.name
        known.add(name)

        job = latest.get(name)
        if expected.skeleton is not None:
            known.add(prefix + expected.skeleton)
            if job is None:
                job = latest.get(prefix + expected.skeleton)

        report.entries.append(
            evaluate(expected, name, job, name in carried, url_of(job), report)
        )

    for name, job in sorted(latest.items()):
        if name not in known:
            report.findings.append(
                Finding(
                    "unknown",
                    name,
                    f"Ended {job.get('conclusion') or job.get('status')}",
                    url_of(job),
                )
            )

    return report


def evaluate(
    expected: Expected,
    name: str,
    job: Job | None,
    carried: bool,
    url: str,
    report: Report,
) -> Entry:
    """Checks one expected job's result, adding any discrepancy to the report."""
    if not expected.selected:
        ran = job is not None and job.get("conclusion") != "skipped"
        if ran:
            report.findings.append(
                Finding(
                    "unselected",
                    name,
                    f"Ended {job.get('conclusion') or job.get('status')}",
                    url,
                )
            )
        return Entry(name, False, "ran" if ran else "omitted", url)

    if job is None:
        report.pending = True
        report.findings.append(Finding("missing", name, "The plan selected it", url))
        return Entry(name, True, "missing", url)

    problem = classify(job)
    if problem == "unfinished":
        report.pending = True

    attempt = f"attempt {job['run_attempt']}"
    if problem is None:
        return Entry(
            name,
            True,
            f"success, carried into {attempt}" if carried else "success",
            url,
        )

    detail = f"{job.get('status')}, {job.get('conclusion')}, in {attempt}"
    report.findings.append(Finding(problem, name, detail, url))
    return Entry(name, True, problem, url)


def observe(
    read: Callable[[], list[Job]],
    run: Callable[[list[Job]], Report],
    *,
    attempts: int = READ_ATTEMPTS,
    delay: float = READ_DELAY_SECONDS,
    sleep: Callable[[float], None] = time.sleep,
    run_url: str = "",
) -> Report:
    """Reads and compares the jobs until nothing is pending, a bounded number of times.

    The last read's report stands, with its missing and unfinished jobs as
    findings. If no read succeeded, the report holds the last error.
    """
    report = None
    error = None

    for attempt in range(attempts):
        if attempt:
            sleep(delay)

        try:
            jobs = read()
        except (OSError, ValueError, KeyError, TypeError) as exception:
            error = exception
            continue

        report = run(jobs)
        if not report.pending:
            return report

    if report is None:
        return Report(
            [Finding("unreadable", "", f"{type(error).__name__}: {error}", run_url)]
        )

    return report


def read_jobs(api_url: str, repository: str, run_id: str, token: str) -> list[Job]:
    """Lists every job of every attempt of the run, following the pages."""
    url = f"{api_url}/repos/{repository}/actions/runs/{run_id}/jobs?filter=all&per_page=100"
    jobs = []

    while url:
        request = urllib.request.Request(
            url,
            headers={
                "Accept": "application/vnd.github+json",
                "Authorization": f"Bearer {token}",
                "X-GitHub-Api-Version": "2022-11-28",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                page = json.load(response)
                url = next_page(response.headers.get("Link"))
        except urllib.error.HTTPError as error:
            # The error holds the response, which its message describes
            error.close()
            raise

        jobs.extend(page["jobs"])

    return jobs


def next_page(link: str | None) -> str | None:
    """Finds the next page's URL in a Link header."""
    for part in (link or "").split(","):
        target, _, relation = part.partition(";")
        if relation.strip() == 'rel="next"':
            return target.strip().strip("<>")
    return None


def escape(text: str) -> str:
    """Escapes an annotation's message, as the runner's commands read it."""
    return text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def annotations(report: Report) -> list[str]:
    """The runner's error commands, one for each discrepancy."""
    return [
        f"::error title={escape(PROBLEMS[finding.problem])}::{escape(f'{finding.name}: {finding.detail}, {finding.url}')}"
        for finding in report.findings
    ]


def summary(report: Report, required_result: str) -> str:
    """The step summary: the verdict beside the required check's, then each job."""
    verdict = "success" if not report.findings else "failure"
    lines = [
        "### The plan compared with the jobs' results",
        "",
        f"Comparison: **{verdict}**, with {len(report.findings)} discrepancies. The required check: **{required_result}**.",
        "",
    ]

    if verdict != required_result:
        lines += ["The comparison and the required check disagree.", ""]

    if report.findings:
        lines += ["| Problem | Job | Detail |", "| --- | --- | --- |"]
        lines += [
            f"| {PROBLEMS[finding.problem]} | [{finding.name or 'run'}]({finding.url}) | {finding.detail} |"
            for finding in report.findings
        ]
        lines.append("")

    if report.entries:
        lines += [
            "<details><summary>Every expected job</summary>",
            "",
            "| Job | Selected | Outcome |",
            "| --- | --- | --- |",
        ]
        lines += [
            f"| [{entry.name}]({entry.url}) | {'yes' if entry.selected else 'no'} | {entry.outcome} |"
            for entry in report.entries
        ]
        lines += ["", "</details>", ""]

    return "\n".join(lines)


def to_json(report: Report) -> dict[str, Any]:
    return {
        "findings": [vars(finding) for finding in report.findings],
        "entries": [vars(entry) for entry in report.entries],
    }


def main() -> int:
    environment = os.environ
    run_id = environment["GITHUB_RUN_ID"]
    repository = environment["GITHUB_REPOSITORY"]
    run_url = f"{environment['GITHUB_SERVER_URL']}/{repository}/actions/runs/{run_id}"

    description = json.loads(environment["EXPECTED_JOBS"])
    flags = {
        **(json.loads(environment.get("INPUTS") or "null") or {}),
        **json.loads(environment["PLAN"]),
    }

    def read() -> list[Job]:
        return read_jobs(
            environment["GITHUB_API_URL"], repository, run_id, environment["GH_TOKEN"]
        )

    def run(jobs: list[Job]) -> Report:
        return compare(
            description,
            environment["PLAN_RESULT"],
            flags,
            jobs,
            run_attempt=int(environment["GITHUB_RUN_ATTEMPT"]),
            check_run_id=int(environment["CHECK_RUN_ID"]),
            run_url=run_url,
        )

    report = observe(read, run, delay=READ_DELAY_SECONDS, run_url=run_url)

    for line in annotations(report):
        print(line)

    summary_path = environment.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as file:
            file.write(summary(report, environment.get("REQUIRED_RESULT", "unknown")))

    print(json.dumps(to_json(report), indent=2))
    return 1 if report.findings else 0


if __name__ == "__main__":
    sys.exit(main())
