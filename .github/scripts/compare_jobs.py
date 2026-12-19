"""Compares the jobs that a workflow's plan selected with their results.

A language's required check, such as `Go checks`, fails only when one of the
jobs that it needs reports failure or cancellation as a whole. GitHub reduces
a matrix's entries to one result, and an entry that never got a runner, and
was cancelled, has left that result a success. This comparison reads every
job of the run from the API instead, and checks each against the plan of the
workflow's `Changes` job:

- the plan succeeded, and set each output that selects a job to 'true' or
  'false',
- each job, and each entry of a matrix, that the plan selected succeeded,
  in the run's own attempt, and
- each job that the plan didn't select was skipped or never listed.

Only the run's own attempt counts: a full rerun runs every job again, and
skips again, under the attempt's number, and a partial rerun copies each job
that it doesn't run, the planner among them, into its attempt, with the
runner and start of the original. An earlier attempt's job stands in for one
that the run's attempt doesn't list only when that attempt's planner is such
a copy; otherwise the job is missing, which the API may list later. Even
then, a partial rerun may have run that job again, alone or with the jobs
that need it, so the comparison reads again, within its bounded reads, and
takes the earlier job only if the run's attempt still doesn't list one.

Anything else is a discrepancy, as is a job of the workflow that the
description below doesn't name, or results that can't be read.

The workflow describes its jobs in `EXPECTED_JOBS`, as JSON:

    {
      "planner": "Changes",
      "required": "Go checks",
      "jobs": [
        {"name": "Test ({os}, Go {go})",
         "matrix": {"os": ["ubuntu-latest"], "go": ["stable", "1.23"]},
         "when": ["go"], "unless": ["skip_benchmarks"]}
      ]
    }

A job runs when any of the plan's outputs that `when` names is 'true', or it
has no `when`, and none of the workflow's inputs that `unless` names is true.
The outputs, in `PLAN`, must each be 'true' or 'false': a missing or empty
output, as when an output is renamed or the step that sets it is skipped,
would otherwise read as a plan that selected nothing. The inputs, in
`INPUTS`, are optional, since only a call sets them. A matrix's entries are the
product of its values, named by the job's name with `{key}` replaced by the
entry's value. Skipped as a whole, a matrix job is listed under its name
unexpanded, with `${{ matrix.key }}`.

In a reusable workflow, GitHub names each job `<caller> / <job>`. The
comparison finds its own job by `CHECK_RUN_ID`, takes the prefix from its
name, and compares only the jobs under it, so that a release run's other jobs
don't count. Its own name contains no ` / ` of its own.

It runs after the required check, and reports that check's result, from
`REQUIRED_RESULT`, beside its own: a result other than success, failure,
cancelled or skipped, including none, is reported as missing.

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
    "outputs": "The plan's outputs are missing or invalid",
    "missing": "Selected, but not listed in the run",
    "unassigned": "Selected, but cancelled before it got a runner",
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


# The results that a job's needs report for it
RESULTS = ("success", "failure", "cancelled", "skipped")


def invalid_flags(
    description: dict[str, Any], outputs: object, inputs: object
) -> list[str]:
    """Describes each output that `when` names and that isn't 'true' or 'false',
    and each input that `unless` names and that is set to something other than
    a boolean.
    """
    if not isinstance(outputs, dict):
        return [f"the outputs are {json.dumps(outputs)}, not an object"]
    if not isinstance(inputs, dict):
        return [f"the inputs are {json.dumps(inputs)}, not an object"]

    invalid = []

    names = {flag for job in description["jobs"] for flag in job.get("when", [])}
    for name in sorted(names):
        if name not in outputs:
            invalid.append(f"{name} is missing")
        elif outputs[name] not in ("true", "false"):
            invalid.append(f"{name} is {json.dumps(outputs[name])}")

    names = {flag for job in description["jobs"] for flag in job.get("unless", [])}
    for name in sorted(names):
        if inputs.get(name) not in (None, True, False):
            invalid.append(f"the input {name} is {json.dumps(inputs[name])}")

    return invalid


def expected_jobs(
    description: dict[str, Any], outputs: dict[str, Any], inputs: dict[str, Any]
) -> list[Expected]:
    """Expands the description into the jobs and matrix entries that it names.

    The outputs and inputs are those that invalid_flags() accepts.
    """
    jobs = []

    for job in description["jobs"]:
        when = job.get("when")
        selected = (
            when is None or any(outputs[flag] == "true" for flag in when)
        ) and not any(inputs.get(flag) is True for flag in job.get("unless", []))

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


@dataclass
class Attempts:
    """A workflow's jobs by name, in the run's own attempt and before it."""

    run_attempt: int
    current: dict[str, Job]
    # The latest job of each name in the attempts before the run's own
    earlier: dict[str, Job]
    # The names whose job in the run's attempt a partial rerun copied from an
    # earlier attempt, with the runner and start of the original
    copies: set[str]

    def find(self, names: Iterable[str], partial: bool) -> tuple[Job | None, str]:
        """The job of the first name that the run's attempt lists, or, after a
        partial rerun, the newest of an earlier attempt, with a note on where
        it comes from.
        """
        names = list(names)

        for name in names:
            job = self.current.get(name)
            if job is not None:
                copied = name in self.copies
                return job, f"carried into attempt {self.run_attempt}" if copied else ""

        if partial:
            older = [self.earlier[name] for name in names if name in self.earlier]
            if older:
                job = max(older, key=lambda job: job["run_attempt"])
                return job, f"from attempt {job['run_attempt']}"

        return None, ""


def by_attempt(jobs: Iterable[Job], run_attempt: int) -> Attempts:
    """Sorts the jobs of the attempts up to the run's own by attempt and name."""
    current: dict[str, Job] = {}
    earlier: dict[str, Job] = {}
    first: dict[tuple[str, Any, Any], int] = {}

    for job in jobs:
        attempt = job["run_attempt"]
        if attempt > run_attempt:
            continue

        name = job["name"]
        key = (name, job.get("runner_id"), job.get("started_at"))
        first[key] = min(attempt, first.get(key, attempt))

        jobs_of_attempt = current if attempt == run_attempt else earlier
        known = jobs_of_attempt.get(name)
        if known is None or attempt > known["run_attempt"]:
            jobs_of_attempt[name] = job

    copies = {
        name
        for name, job in current.items()
        if job.get("runner_id")
        and first[(name, job.get("runner_id"), job.get("started_at"))] < run_attempt
    }

    return Attempts(run_attempt, current, earlier, copies)


def classify(job: Job) -> str | None:
    """Names the problem of a selected job's result, or None if it succeeded."""
    if job.get("status") != "completed":
        return "unfinished"

    conclusion = job.get("conclusion")
    if conclusion == "success":
        return None
    if conclusion == "cancelled":
        # A job that GitHub couldn't give a runner, and a queued job of a run
        # that a newer one superseded, end so, with no runner and no steps.
        # Only the run's annotations tell them apart.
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
    outputs: object,
    inputs: object,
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
    attempts = by_attempt(workflow_jobs, run_attempt)

    def url_of(job: Job | None) -> str:
        return (job.get("html_url") or run_url) if job else run_url

    planner_name = prefix + description["planner"]
    planner, _ = attempts.find([planner_name], partial=True)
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

    invalid = invalid_flags(description, outputs, inputs)
    if invalid:
        report.findings.append(
            Finding("outputs", planner_name, "; ".join(invalid), url_of(planner))
        )
        return report

    assert isinstance(outputs, dict) and isinstance(inputs, dict)
    known = {own["name"], planner_name, prefix + description["required"]}
    # A partial rerun copies the planner that it doesn't run again
    partial = planner_name in attempts.copies

    for expected in expected_jobs(description, outputs, inputs):
        names = [prefix + expected.name]
        if expected.skeleton is not None:
            names.append(prefix + expected.skeleton)
        known.update(names)

        job, origin = attempts.find(names, partial)
        if expected.selected and job is not None and job["run_attempt"] < run_attempt:
            # The run's attempt may list the job's own result in a later read
            report.pending = True

        report.entries.append(
            evaluate(expected, names[0], job, origin, url_of(job), report)
        )

    for name, job in sorted(attempts.current.items()):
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
    origin: str,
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

    if problem is None:
        return Entry(name, True, f"success, {origin}" if origin else "success", url)

    detail = (
        f"{job.get('status')}, {job.get('conclusion')}, in attempt {job['run_attempt']}"
    )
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


def escape_property(text: str) -> str:
    """Escapes a property of a runner's command, such as an annotation's title,
    in which a comma would end the property and a colon the properties.
    """
    return escape(text).replace(":", "%3A").replace(",", "%2C")


def annotations(report: Report) -> list[str]:
    """The runner's error commands, one for each discrepancy."""
    return [
        f"::error title={escape_property(PROBLEMS[finding.problem])}::"
        f"{escape(f'{finding.name}: {finding.detail}, {finding.url}')}"
        for finding in report.findings
    ]


def observed(required_result: str | None) -> str:
    """The required check's result as its needs report it, or missing."""
    return required_result if required_result in RESULTS else "missing"


def summary(report: Report, required: str, required_result: str | None) -> str:
    """The step summary: the verdict beside the required check's, then each job.

    The required check's result is the one that this job's needs observed.
    """
    verdict = "success" if not report.findings else "failure"
    required_result = observed(required_result)
    lines = [
        "### The plan compared with the jobs' results",
        "",
        (
            f"Comparison: **{verdict}**, with {len(report.findings)} discrepancies. "
            f"{required}, as this job observed it: **{required_result}**."
        ),
        "",
    ]

    if (verdict == "success") != (required_result == "success"):
        lines += [f"The comparison and {required} disagree.", ""]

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


def to_json(report: Report, required_result: str | None) -> dict[str, Any]:
    return {
        "required_result": observed(required_result),
        "findings": [vars(finding) for finding in report.findings],
        "entries": [vars(entry) for entry in report.entries],
    }


def main() -> int:
    environment = os.environ
    run_id = environment["GITHUB_RUN_ID"]
    repository = environment["GITHUB_REPOSITORY"]
    run_url = f"{environment['GITHUB_SERVER_URL']}/{repository}/actions/runs/{run_id}"

    description = json.loads(environment["EXPECTED_JOBS"])
    outputs = json.loads(environment.get("PLAN") or "null")
    # Null outside a call, or with each input null
    inputs = json.loads(environment.get("INPUTS") or "null") or {}
    required_result = environment.get("REQUIRED_RESULT")

    def read() -> list[Job]:
        return read_jobs(
            environment["GITHUB_API_URL"], repository, run_id, environment["GH_TOKEN"]
        )

    def run(jobs: list[Job]) -> Report:
        return compare(
            description,
            environment.get("PLAN_RESULT", ""),
            outputs,
            inputs,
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
            file.write(summary(report, description["required"], required_result))

    print(json.dumps(to_json(report, required_result), indent=2))
    return 1 if report.findings else 0


if __name__ == "__main__":
    sys.exit(main())
