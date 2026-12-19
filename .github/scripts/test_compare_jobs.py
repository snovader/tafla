"""Tests of compare_jobs.py, from go.yml's description of its jobs.

Run from the repository's root, with PyYAML for the check of the description
against go.yml's jobs:

    uv run --no-project --with pyyaml python -m unittest discover -s .github/scripts

The replays read the jobs that the API listed for real runs, in fixtures/,
with the comparison's own job added, since those runs predate it.
"""

from __future__ import annotations

import collections
import contextlib
import copy
import http.server
import io
import json
import re
import tempfile
import threading
import unittest
import urllib.parse
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any
from unittest import mock

import compare_jobs
from compare_jobs import Finding, Job, Report, compare, expected_jobs, observe

HERE = Path(__file__).parent
WORKFLOW = HERE.parent / "workflows" / "go.yml"
OWN_NAME = "Compare the jobs with the plan"
OWN_ID = 1
RUN_URL = "https://github.com/snovader/tafla/actions/runs/1"


@dataclass
class Plan:
    """The planner's outputs, and the workflow's inputs."""

    outputs: Any
    inputs: Any = field(default_factory=dict)


GO_PLAN = Plan({"go": "true", "reporter": "false"})
EMPTY_PLAN = Plan({"go": "false", "reporter": "false"})
# A call from the release workflow, which sets every output
RELEASE_PLAN = Plan(
    {"go": "true", "reporter": "true"}, {"all_paths": True, "skip_benchmarks": True}
)


def read_description() -> dict[str, Any]:
    """Reads EXPECTED_JOBS from go.yml: the lines indented below its key."""
    lines = WORKFLOW.read_text(encoding="utf-8").splitlines()
    start = next(
        index for index, line in enumerate(lines) if line.strip() == "EXPECTED_JOBS: |"
    )
    indent = len(lines[start]) - len(lines[start].lstrip())

    block = []
    for line in lines[start + 1 :]:
        if line.strip() and len(line) - len(line.lstrip()) <= indent:
            break
        block.append(line)

    return json.loads("\n".join(block))


DESCRIPTION = read_description()


def load_run(run_id: int) -> list[Job]:
    return json.loads(
        (HERE / "fixtures" / f"run-{run_id}.json").read_text(encoding="utf-8")
    )["jobs"]


def own_job(attempt: int = 1, prefix: str = "") -> Job:
    return {
        "id": OWN_ID,
        "name": prefix + OWN_NAME,
        "run_attempt": attempt,
        "status": "in_progress",
        "conclusion": None,
        "runner_id": 7,
        "started_at": "2026-12-18T15:20:10Z",
        "html_url": f"{RUN_URL}/job/{OWN_ID}",
        "steps": [],
    }


class Listing:
    """A run's jobs as the API lists them, in which every job ran as planned."""

    def __init__(self, plan: Plan, *, prefix: str = "", attempt: int = 1) -> None:
        self.prefix = prefix
        self.attempt = attempt
        self.jobs: list[Job] = [own_job(attempt, prefix)]
        self.add("Changes", "success")
        self.add("Go checks", "success")

        skeletons = set()
        for expected in expected_jobs(DESCRIPTION, plan.outputs, plan.inputs):
            if expected.selected:
                self.add(expected.name, "success")
            elif expected.skeleton is None:
                self.add(expected.name, "skipped")
            elif expected.skeleton not in skeletons:
                skeletons.add(expected.skeleton)
                self.add(expected.skeleton, "skipped")

    def add(
        self,
        name: str,
        conclusion: str | None,
        *,
        attempt: int | None = None,
        **fields: Any,
    ) -> Job:
        job_id = 1000 * self.attempt + len(self.jobs)
        ran = conclusion not in ("skipped", None)
        job = {
            "id": job_id,
            "name": self.prefix + name,
            "run_attempt": attempt or self.attempt,
            "status": "completed" if conclusion else "in_progress",
            "conclusion": conclusion,
            "runner_id": 5000 + job_id if ran else None,
            "started_at": f"2026-12-18T15:{job_id % 60:02}:00Z",
            "html_url": f"{RUN_URL}/job/{job_id}",
            "steps": [{"number": 1, "conclusion": conclusion}] if ran else [],
        }
        job.update(fields)
        self.jobs.append(job)
        return job

    def find(self, name: str) -> Job:
        return next(job for job in self.jobs if job["name"] == self.prefix + name)

    def remove(self, name: str) -> None:
        self.jobs.remove(self.find(name))


def run(
    jobs: list[Job],
    plan: Plan,
    *,
    plan_result: str = "success",
    run_attempt: int = 1,
) -> Report:
    return compare(
        DESCRIPTION,
        plan_result,
        plan.outputs,
        plan.inputs,
        jobs,
        run_attempt=run_attempt,
        check_run_id=OWN_ID,
        run_url=RUN_URL,
    )


def problems(report: Report) -> list[tuple[str, str]]:
    return [(finding.problem, finding.name) for finding in report.findings]


class Replays(unittest.TestCase):
    """Real runs, whose required check passed while a job hadn't run."""

    def test_pull_request_678_reports_the_macos_job_without_a_runner(self) -> None:
        jobs = load_run(50322254522)
        report = run([*jobs, own_job()], GO_PLAN)

        self.assertEqual(
            problems(report), [("unassigned", "Test (macos-latest, Go 1.23)")]
        )
        self.assertEqual(
            report.findings[0].url,
            "https://github.com/snovader/tafla/actions/runs/50322254522/job/155228212485",
        )

        # The required check passed, the discrepancy that this comparison reports
        checks = next(job for job in jobs if job["name"] == "Go checks")
        self.assertEqual(checks["conclusion"], "success")

    def test_pull_request_677_reports_the_macos_job_without_a_runner(self) -> None:
        report = run([*load_run(50309191246), own_job()], GO_PLAN)

        self.assertEqual(
            problems(report), [("unassigned", "Test (macos-latest, Go 1.23)")]
        )
        self.assertEqual(
            report.findings[0].url,
            "https://github.com/snovader/tafla/actions/runs/50309191246/job/155184464159",
        )

    def test_release_call_reports_its_own_jobs_alone(self) -> None:
        jobs = load_run(50309191412)
        report = run([*jobs, own_job(prefix="Checks (Go) / ")], RELEASE_PLAN)

        self.assertEqual(
            problems(report),
            [("unassigned", "Checks (Go) / Test (macos-latest, Go 1.23)")],
        )
        self.assertEqual(
            report.findings[0].url,
            "https://github.com/snovader/tafla/actions/runs/50309191412/job/155187710005",
        )

        # The call skips the benchmark, deliberately
        benchmark = next(
            entry for entry in report.entries if entry.name == "Checks (Go) / Benchmark"
        )
        self.assertEqual((benchmark.selected, benchmark.outcome), (False, "omitted"))

    def test_partial_rerun_passes_with_the_carried_jobs(self) -> None:
        report = run([*load_run(49817777811), own_job(2)], GO_PLAN, run_attempt=2)

        self.assertEqual(report.findings, [])
        # Copies under the run's attempt need no other read
        self.assertFalse(report.pending)
        outcomes = {entry.name: entry.outcome for entry in report.entries}
        self.assertEqual(outcomes["Test (macos-latest, Go 1.23)"], "success")
        self.assertEqual(
            outcomes["Test (macos-latest, Go stable)"],
            "success, carried into attempt 2",
        )

    def test_partial_reruns_read_the_retried_job_listed_late(self) -> None:
        # Each run's retry of the macOS entry that never got a runner, which
        # the first read doesn't list yet, while the earlier attempt's
        # cancellation stands in for it
        cases = {
            49817777811: (153521069929, "Test (macos-latest, Go 1.23)"),
            49803509174: (153453271362, "Test (macos-latest, Go stable)"),
        }

        for run_id, (retry, name) in cases.items():
            with self.subTest(run_id=run_id):
                full = [*load_run(run_id), own_job(2)]
                early = [job for job in full if job["id"] != retry]
                self.assertEqual(
                    problems(run(early, GO_PLAN, run_attempt=2)), [("unassigned", name)]
                )

                reads = [early, full]
                sleeps: list[float] = []
                report = observe(
                    lambda reads=reads: reads.pop(0),
                    lambda jobs: run(jobs, GO_PLAN, run_attempt=2),
                    sleep=sleeps.append,
                )

                self.assertEqual(report.findings, [])
                self.assertEqual((reads, len(sleeps)), ([], 1))

    def test_first_attempt_of_the_rerun_run_reports_the_macos_job(self) -> None:
        report = run([*load_run(49817777811), own_job(1)], GO_PLAN, run_attempt=1)

        self.assertEqual(
            problems(report), [("unassigned", "Test (macos-latest, Go 1.23)")]
        )

    def test_push_without_go_changes_passes_with_every_job_omitted(self) -> None:
        report = run([*load_run(50308503822), own_job()], EMPTY_PLAN)

        self.assertEqual(report.findings, [])
        self.assertEqual({entry.outcome for entry in report.entries}, {"omitted"})
        self.assertEqual(len(report.entries), 15)


class Plans(unittest.TestCase):
    def test_selected_plan_passes_when_every_job_succeeded(self) -> None:
        report = run(Listing(GO_PLAN).jobs, GO_PLAN)

        self.assertEqual(report.findings, [])
        self.assertFalse(report.pending)
        # A Go edit, such as one to go/reader.go, still runs both macOS entries
        selected = {entry.name for entry in report.entries if entry.selected}
        self.assertIn("Test (macos-latest, Go stable)", selected)
        self.assertIn("Test (macos-latest, Go 1.23)", selected)
        self.assertEqual(len(selected), 15)

    def test_reporter_plan_selects_the_benchmark_alone(self) -> None:
        plan = Plan({"go": "false", "reporter": "true"})
        report = run(Listing(plan).jobs, plan)

        self.assertEqual(report.findings, [])
        self.assertEqual(
            [entry.name for entry in report.entries if entry.selected], ["Benchmark"]
        )

    def test_empty_plan_passes_with_skipped_jobs(self) -> None:
        report = run(Listing(EMPTY_PLAN).jobs, EMPTY_PLAN)

        self.assertEqual(report.findings, [])

    def test_empty_plan_passes_with_unlisted_jobs(self) -> None:
        listing = Listing(EMPTY_PLAN)
        listing.jobs = [job for job in listing.jobs if job["conclusion"] != "skipped"]

        self.assertEqual(run(listing.jobs, EMPTY_PLAN).findings, [])

    def test_missing_empty_or_malformed_outputs_are_reported(self) -> None:
        # A push without Go changes, whose plan, read wrong, would select nothing
        jobs = [*load_run(50308503822), own_job()]
        cases = {
            "every output missing": ({}, "go is missing; reporter is missing"),
            "an output missing": ({"reporter": "false"}, "go is missing"),
            "an empty output": ({"go": "", "reporter": "false"}, 'go is ""'),
            "a malformed output": ({"go": "yes", "reporter": "false"}, 'go is "yes"'),
            "a boolean output": ({"go": False, "reporter": "false"}, "go is false"),
            "no outputs": (None, "the outputs are null, not an object"),
            "a list of outputs": (["go"], 'the outputs are ["go"], not an object'),
        }

        for case, (outputs, detail) in cases.items():
            with self.subTest(case=case):
                report = run(jobs, Plan(outputs))
                self.assertEqual(problems(report), [("outputs", "Changes")])
                self.assertEqual(report.findings[0].detail, detail)
                self.assertEqual(
                    report.findings[0].url,
                    "https://github.com/snovader/tafla/actions/runs/50308503822/job/155180400257",
                )
                self.assertEqual(report.entries, [])

    def test_valid_empty_selection_beside_extra_outputs(self) -> None:
        plan = Plan({"go": "false", "reporter": "false", "other": ""})
        self.assertEqual(run([*load_run(50308503822), own_job()], plan).findings, [])

    def test_inputs_are_optional_and_boolean(self) -> None:
        for inputs in (
            {},
            {"all_paths": None, "skip_benchmarks": None},
            {"skip_benchmarks": False},
        ):
            with self.subTest(inputs=inputs):
                plan = Plan(GO_PLAN.outputs, inputs)
                self.assertEqual(run(Listing(plan).jobs, plan).findings, [])

        for inputs, detail in (
            ({"skip_benchmarks": "true"}, 'the input skip_benchmarks is "true"'),
            ("null", 'the inputs are "null", not an object'),
        ):
            with self.subTest(inputs=inputs):
                report = run(Listing(GO_PLAN).jobs, Plan(GO_PLAN.outputs, inputs))
                self.assertEqual(problems(report), [("outputs", "Changes")])
                self.assertEqual(report.findings[0].detail, detail)

    def test_failed_filter_reports_the_plan(self) -> None:
        listing = Listing(EMPTY_PLAN)
        listing.find("Changes")["conclusion"] = "failure"

        for result in ("failure", "cancelled", "skipped", ""):
            with self.subTest(result=result):
                report = run(listing.jobs, Plan({}), plan_result=result)
                self.assertEqual(problems(report), [("planner", "Changes")])
                self.assertEqual(
                    report.findings[0].url, listing.find("Changes")["html_url"]
                )

    def test_release_call_reports_its_failed_plan(self) -> None:
        listing = Listing(RELEASE_PLAN, prefix="Checks (Go) / ")
        report = run(listing.jobs, Plan({}), plan_result="failure")

        self.assertEqual(problems(report), [("planner", "Checks (Go) / Changes")])

    def test_release_call_omits_the_benchmark(self) -> None:
        listing = Listing(RELEASE_PLAN, prefix="Checks (Go) / ")
        report = run(listing.jobs, RELEASE_PLAN)

        self.assertEqual(report.findings, [])
        self.assertNotIn(
            "Checks (Go) / Benchmark",
            [entry.name for entry in report.entries if entry.selected],
        )

    def test_release_call_ignores_other_callers_jobs(self) -> None:
        listing = Listing(RELEASE_PLAN, prefix="Checks (Go) / ")
        other = Listing(GO_PLAN, prefix="Checks (Rust) / ")
        other.find("Formatting")["conclusion"] = "failure"
        unrelated = {
            **other.find("Lint"),
            "id": 99,
            "name": "Go module proxy (build and zip)",
            "conclusion": "failure",
        }
        jobs = (
            listing.jobs
            + [job for job in other.jobs if job["id"] != OWN_ID]
            + [unrelated]
        )

        self.assertEqual(run(jobs, RELEASE_PLAN).findings, [])


class Results(unittest.TestCase):
    def assert_problem(self, listing: Listing, problem: str, name: str) -> Report:
        report = run(listing.jobs, GO_PLAN)
        self.assertEqual(problems(report), [(problem, listing.prefix + name)])
        return report

    def test_missing_entry(self) -> None:
        listing = Listing(GO_PLAN)
        listing.remove("Fuzz (FuzzConformance, ubuntu-24.04-arm)")

        report = self.assert_problem(
            listing, "missing", "Fuzz (FuzzConformance, ubuntu-24.04-arm)"
        )
        self.assertTrue(report.pending)
        self.assertEqual(report.findings[0].url, RUN_URL)

    def test_missing_job(self) -> None:
        listing = Listing(GO_PLAN)
        listing.remove("Lint")

        self.assert_problem(listing, "missing", "Lint")

    def test_unassigned_entry(self) -> None:
        listing = Listing(GO_PLAN)
        listing.find("Test (macos-latest, Go stable)").update(
            conclusion="cancelled", runner_id=0, steps=[]
        )

        report = self.assert_problem(
            listing, "unassigned", "Test (macos-latest, Go stable)"
        )
        self.assertEqual(
            report.findings[0].url,
            listing.find("Test (macos-latest, Go stable)")["html_url"],
        )

    def test_cancelled_entry(self) -> None:
        listing = Listing(GO_PLAN)
        listing.find("Test (386)")["conclusion"] = "cancelled"

        self.assert_problem(listing, "cancelled", "Test (386)")

    def test_failed_entry(self) -> None:
        for conclusion in ("failure", "timed_out"):
            with self.subTest(conclusion=conclusion):
                listing = Listing(GO_PLAN)
                listing.find("Fuzz (FuzzTableReader, ubuntu-latest)")["conclusion"] = (
                    conclusion
                )

                self.assert_problem(
                    listing, "failed", "Fuzz (FuzzTableReader, ubuntu-latest)"
                )

    def test_other_conclusion(self) -> None:
        listing = Listing(GO_PLAN)
        listing.find("Formatting")["conclusion"] = "action_required"

        self.assert_problem(listing, "other", "Formatting")

    def test_unexpectedly_skipped_job(self) -> None:
        listing = Listing(GO_PLAN)
        listing.find("Benchmark").update(conclusion="skipped", runner_id=None, steps=[])

        self.assert_problem(listing, "skipped", "Benchmark")

    def test_unexpectedly_skipped_matrix(self) -> None:
        listing = Listing(GO_PLAN)
        for os in ("ubuntu-latest", "macos-latest"):
            for go in ("stable", "1.23"):
                listing.remove(f"Test ({os}, Go {go})")
        listing.add("Test (${{ matrix.os }}, Go ${{ matrix.go }})", "skipped")

        report = run(listing.jobs, GO_PLAN)
        self.assertEqual(
            sorted(problems(report)),
            [
                ("skipped", f"Test ({os}, Go {go})")
                for os in ("macos-latest", "ubuntu-latest")
                for go in ("1.23", "stable")
            ],
        )

    def test_unfinished_entry(self) -> None:
        listing = Listing(GO_PLAN)
        listing.find("Test (s390x)").update(status="in_progress", conclusion=None)

        report = self.assert_problem(listing, "unfinished", "Test (s390x)")
        self.assertTrue(report.pending)

    def test_unselected_job_that_ran(self) -> None:
        listing = Listing(RELEASE_PLAN)
        listing.find("Benchmark").update(
            conclusion="success", runner_id=3, steps=[{"number": 1}]
        )

        report = run(listing.jobs, RELEASE_PLAN)
        self.assertEqual(problems(report), [("unselected", "Benchmark")])

    def test_unknown_job(self) -> None:
        listing = Listing(GO_PLAN)
        listing.add("Test (windows-latest, Go stable)", "success")

        self.assert_problem(listing, "unknown", "Test (windows-latest, Go stable)")

    def test_required_check_and_planner_are_not_compared(self) -> None:
        listing = Listing(GO_PLAN)
        listing.find("Go checks").update(status="in_progress", conclusion=None)

        self.assertEqual(run(listing.jobs, GO_PLAN).findings, [])

    def test_own_job_missing(self) -> None:
        listing = Listing(GO_PLAN)
        listing.jobs = [job for job in listing.jobs if job["id"] != OWN_ID]

        report = run(listing.jobs, GO_PLAN)
        self.assertEqual(problems(report), [("unreadable", "")])
        self.assertTrue(report.pending)


class Reruns(unittest.TestCase):
    MACOS = "Test (macos-latest, Go 1.23)"

    def first_attempt(self) -> Listing:
        """An attempt whose macOS entry never got a runner and whose lint failed."""
        listing = Listing(GO_PLAN)
        listing.find(self.MACOS).update(conclusion="cancelled", runner_id=0, steps=[])
        listing.find("Lint")["conclusion"] = "failure"
        listing.find("Go checks")["conclusion"] = "failure"
        return listing

    def test_full_rerun_passes(self) -> None:
        jobs = self.first_attempt().jobs[1:] + Listing(GO_PLAN, attempt=2).jobs

        report = run(jobs, GO_PLAN, run_attempt=2)
        self.assertEqual(report.findings, [])
        self.assertEqual(
            {entry.outcome for entry in report.entries if entry.selected}, {"success"}
        )

    def test_partial_rerun_passes_with_carried_successes(self) -> None:
        first = self.first_attempt()
        second = self.partial_rerun(first)

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        self.assertEqual(report.findings, [])
        self.assertFalse(report.pending)
        outcomes = {entry.name: entry.outcome for entry in report.entries}
        self.assertEqual(outcomes["Formatting"], "success, carried into attempt 2")
        self.assertEqual(outcomes[self.MACOS], "success")
        self.assertEqual(outcomes["Lint"], "success")

    def test_partial_rerun_reads_a_late_failure_after_an_earlier_success(self) -> None:
        # Attempt 2 reran Formatting, which succeeded in attempt 1, and the
        # first read doesn't list its result yet
        for conclusion, problem in (("failure", "failed"), ("cancelled", "cancelled")):
            with self.subTest(conclusion=conclusion):
                first = self.first_attempt()
                second = self.partial_rerun(first)
                formatting = next(job for job in second if job["name"] == "Formatting")
                formatting.update(
                    conclusion=conclusion,
                    runner_id=77_777,
                    started_at="2026-12-18T16:30:00Z",
                )
                early = [job for job in second if job["name"] != "Formatting"]

                reads = [first.jobs[1:] + early, first.jobs[1:] + second]
                report = observe(
                    lambda reads=reads: reads.pop(0),
                    lambda jobs: run(jobs, GO_PLAN, run_attempt=2),
                    sleep=lambda _: None,
                )

                self.assertEqual(problems(report), [(problem, "Formatting")])
                self.assertEqual(report.findings[0].url, formatting["html_url"])
                self.assertEqual(reads, [])

    def test_omitted_success_is_accepted_once_the_reads_run_out(self) -> None:
        first = self.first_attempt()
        second = [
            job for job in self.partial_rerun(first) if job["name"] != "Formatting"
        ]
        jobs = first.jobs[1:] + second
        reads: list[int] = []
        sleeps: list[float] = []

        def read() -> list[Job]:
            reads.append(1)
            return jobs

        report = observe(
            read, lambda jobs: run(jobs, GO_PLAN, run_attempt=2), sleep=sleeps.append
        )

        self.assertEqual(report.findings, [])
        outcomes = {entry.name: entry.outcome for entry in report.entries}
        self.assertEqual(outcomes["Formatting"], "success, from attempt 1")
        self.assertEqual(len(reads), compare_jobs.READ_ATTEMPTS)
        self.assertEqual(
            sleeps, [compare_jobs.READ_DELAY_SECONDS] * (compare_jobs.READ_ATTEMPTS - 1)
        )

    def test_partial_rerun_that_fails_again(self) -> None:
        first = self.first_attempt()
        second = self.partial_rerun(first)
        next(job for job in second if job["name"] == "Lint")["conclusion"] = "failure"

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        self.assertEqual(problems(report), [("failed", "Lint")])

    def test_success_omitted_from_a_partial_rerun_is_carried(self) -> None:
        first = self.first_attempt()
        second = [
            job for job in self.partial_rerun(first) if job["name"] != "Formatting"
        ]

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        self.assertEqual(report.findings, [])

    def test_failure_omitted_from_a_partial_rerun_is_reported(self) -> None:
        first = self.first_attempt()
        second = [
            job
            for job in self.partial_rerun(first)
            if job["name"] not in ("Lint", self.MACOS)
        ]

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        self.assertEqual(
            sorted(problems(report)), [("failed", "Lint"), ("unassigned", self.MACOS)]
        )

    def test_later_attempts_are_ignored(self) -> None:
        jobs = self.first_attempt().jobs + [
            job for job in Listing(GO_PLAN, attempt=2).jobs if job["id"] != OWN_ID
        ]

        report = run(jobs, GO_PLAN, run_attempt=1)
        self.assertEqual(
            sorted(problems(report)), [("failed", "Lint"), ("unassigned", self.MACOS)]
        )

    def test_full_rerun_judges_a_matrix_by_its_skip_in_the_rerun(self) -> None:
        # Every job succeeded in attempt 1. In attempt 2, with a fresh plan
        # that selects Go, the OS and Go matrix was skipped as a whole: its
        # successes in attempt 1 don't count.
        prior = Listing(GO_PLAN).jobs[1:]
        rerun = Listing(GO_PLAN, attempt=2)
        rerun.jobs = [job for job in rerun.jobs if ", Go " not in job["name"]]
        rerun.add("Test (${{ matrix.os }}, Go ${{ matrix.go }})", "skipped")

        report = run(prior + rerun.jobs, GO_PLAN, run_attempt=2)
        self.assertEqual(
            sorted(problems(report)),
            [
                ("skipped", f"Test ({os}, Go {go})")
                for os in ("macos-latest", "ubuntu-latest")
                for go in ("1.23", "stable")
            ],
        )
        self.assertEqual(
            {finding.url for finding in report.findings},
            {rerun.find("Test (${{ matrix.os }}, Go ${{ matrix.go }})")["html_url"]},
        )

    def test_full_rerun_missing_an_entry_reads_again_then_reports_it(self) -> None:
        prior = Listing(GO_PLAN).jobs[1:]
        rerun = Listing(GO_PLAN, attempt=2)
        rerun.remove(self.MACOS)

        report = run(prior + rerun.jobs, GO_PLAN, run_attempt=2)
        self.assertEqual(problems(report), [("missing", self.MACOS)])
        self.assertTrue(report.pending)

        # Listed by a later read, the entry's success in attempt 2 counts
        late = Listing(GO_PLAN, attempt=2)
        reads = [prior + rerun.jobs, prior + late.jobs]
        sleeps: list[float] = []
        report = observe(
            lambda: reads.pop(0),
            lambda jobs: run(jobs, GO_PLAN, run_attempt=2),
            sleep=sleeps.append,
        )
        self.assertEqual(report.findings, [])
        self.assertEqual(len(sleeps), 1)

    def test_full_rerun_without_work_ignores_the_earlier_jobs(self) -> None:
        prior = Listing(GO_PLAN).jobs[1:]
        rerun = Listing(EMPTY_PLAN, attempt=2)

        report = run(prior + rerun.jobs, EMPTY_PLAN, run_attempt=2)
        self.assertEqual(report.findings, [])
        self.assertEqual({entry.outcome for entry in report.entries}, {"omitted"})

    def test_rerun_with_a_fresh_planner_reuses_nothing(self) -> None:
        # The planner ran again, so every job ran again: an entry that the
        # rerun doesn't list is missing, whatever attempt 1 says
        first = self.first_attempt()
        second = self.partial_rerun(first)
        planner = next(job for job in second if job["name"] == "Changes")
        planner.update(runner_id=99_999, started_at="2026-12-18T16:00:00Z")
        second = [job for job in second if job["name"] != "Formatting"]

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        self.assertEqual(problems(report), [("missing", "Formatting")])
        self.assertTrue(report.pending)

    def test_partial_rerun_reports_where_an_earlier_success_comes_from(self) -> None:
        first = self.first_attempt()
        second = [
            job for job in self.partial_rerun(first) if job["name"] != "Formatting"
        ]

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        outcomes = {entry.name: entry.outcome for entry in report.entries}
        self.assertEqual(outcomes["Formatting"], "success, from attempt 1")
        self.assertEqual(outcomes["Lint"], "success")
        self.assertEqual(outcomes["Test (386)"], "success, carried into attempt 2")

    def test_partial_rerun_ignores_later_attempts(self) -> None:
        first = self.first_attempt()
        second = [
            job for job in self.partial_rerun(first) if job["name"] != "Formatting"
        ]
        third = Listing(GO_PLAN, attempt=3)
        third.find("Formatting")["conclusion"] = "failure"
        later = [job for job in third.jobs if job["id"] != OWN_ID]

        report = run(first.jobs[1:] + second + later, GO_PLAN, run_attempt=2)
        self.assertEqual(report.findings, [])
        outcomes = {entry.name: entry.outcome for entry in report.entries}
        self.assertEqual(outcomes["Formatting"], "success, from attempt 1")

    def test_partial_rerun_takes_the_newest_earlier_attempt(self) -> None:
        # Attempt 2 reran Lint, which failed in attempt 1, and attempt 3
        # doesn't list it
        first = self.first_attempt()
        second = self.partial_rerun(first)
        third = [
            {**job, "id": job["id"] + 10_000, "run_attempt": 3}
            for job in second
            if job["name"] not in ("Lint", OWN_NAME)
        ]

        report = run(
            first.jobs[1:] + second[1:] + [own_job(3), *third], GO_PLAN, run_attempt=3
        )
        self.assertEqual(report.findings, [])
        outcomes = {entry.name: entry.outcome for entry in report.entries}
        self.assertEqual(outcomes["Lint"], "success, from attempt 2")

    def test_only_the_runs_attempt_names_unknown_jobs(self) -> None:
        first = self.first_attempt()
        first.add("Test (windows-latest, Go stable)", "success")
        second = self.partial_rerun(first)
        second = [job for job in second if "windows" not in job["name"]]

        report = run(first.jobs[1:] + second, GO_PLAN, run_attempt=2)
        self.assertEqual(report.findings, [])

    def partial_rerun(self, first: Listing) -> list[Job]:
        """The second attempt: copies of the first's successes, and fresh runs of the rest."""
        second = [own_job(2)]
        for job in first.jobs[1:]:
            rerun = copy.deepcopy(job)
            rerun.update(
                id=job["id"] + 10_000,
                run_attempt=2,
                html_url=f"{RUN_URL}/job/{job['id'] + 10_000}",
            )
            if job["conclusion"] not in ("success", "skipped"):
                rerun.update(
                    conclusion="success",
                    runner_id=job["id"] + 20_000,
                    started_at="2026-12-18T16:00:00Z",
                    steps=[{"number": 1, "conclusion": "success"}],
                )
            second.append(rerun)

        return second


class Reads(unittest.TestCase):
    def test_late_data_is_read_again(self) -> None:
        late = Listing(GO_PLAN)
        early = copy.deepcopy(late)
        early.remove("Benchmark")
        early.find("Test (386)").update(status="queued", conclusion=None)

        reads = [early.jobs, late.jobs]
        sleeps: list[float] = []
        report = observe(
            lambda: reads.pop(0), lambda jobs: run(jobs, GO_PLAN), sleep=sleeps.append
        )

        self.assertEqual(report.findings, [])
        self.assertEqual(sleeps, [compare_jobs.READ_DELAY_SECONDS])

    def test_missing_data_is_reported_after_bounded_reads(self) -> None:
        listing = Listing(GO_PLAN)
        listing.remove("Benchmark")
        reads: list[int] = []
        sleeps: list[float] = []

        def read() -> list[Job]:
            reads.append(1)
            return listing.jobs

        report = observe(
            read,
            lambda jobs: run(jobs, GO_PLAN),
            attempts=4,
            delay=2,
            sleep=sleeps.append,
        )

        self.assertEqual(problems(report), [("missing", "Benchmark")])
        self.assertEqual((len(reads), sleeps), (4, [2, 2, 2]))

    def test_unreadable_results_fail_closed(self) -> None:
        errors: list[Exception] = [
            OSError("HTTP Error 403: Forbidden"),
            ValueError("Expecting value"),
            KeyError("jobs"),
        ]

        for error in errors:
            with self.subTest(error=error):
                sleeps: list[float] = []

                def read(error: Exception = error) -> list[Job]:
                    raise error

                report = observe(
                    read,
                    lambda jobs: run(jobs, GO_PLAN),
                    attempts=3,
                    sleep=sleeps.append,
                    run_url=RUN_URL,
                )

                self.assertEqual(problems(report), [("unreadable", "")])
                self.assertIn(type(error).__name__, report.findings[0].detail)
                self.assertEqual(len(sleeps), 2)

    def test_an_error_after_a_pending_read_keeps_that_read(self) -> None:
        listing = Listing(GO_PLAN)
        listing.remove("Lint")
        reads: list[Any] = [listing.jobs, OSError("timed out")]

        def read() -> list[Job]:
            result = reads.pop(0)
            if isinstance(result, Exception):
                raise result
            return result

        report = observe(
            read, lambda jobs: run(jobs, GO_PLAN), attempts=2, sleep=lambda _: None
        )
        self.assertEqual(problems(report), [("missing", "Lint")])

    def test_next_page(self) -> None:
        link = (
            '<https://api.github.com/repositories/1/actions/runs/2/jobs?filter=all&per_page=100&page=2>; rel="next", '
            '<https://api.github.com/repositories/1/actions/runs/2/jobs?filter=all&per_page=100&page=3>; rel="last"'
        )

        self.assertEqual(
            compare_jobs.next_page(link),
            "https://api.github.com/repositories/1/actions/runs/2/jobs?filter=all&per_page=100&page=2",
        )
        self.assertIsNone(
            compare_jobs.next_page('<https://api.github.com/x?page=1>; rel="prev"')
        )
        self.assertIsNone(compare_jobs.next_page(None))


class Output(unittest.TestCase):
    def test_summary_shows_the_disagreement_and_links(self) -> None:
        report = run([*load_run(50322254522), own_job()], GO_PLAN)
        text = compare_jobs.summary(report, "Go checks", "success")

        self.assertIn(
            "Comparison: **failure**, with 1 discrepancies. "
            "Go checks, as this job observed it: **success**.",
            text,
        )
        self.assertIn("The comparison and Go checks disagree.", text)
        self.assertIn(
            "[Test (macos-latest, Go 1.23)](https://github.com/snovader/tafla/actions/runs/50322254522/job/155228212485)",
            text,
        )

    def test_summary_of_agreement(self) -> None:
        text = compare_jobs.summary(
            run(Listing(GO_PLAN).jobs, GO_PLAN), "Go checks", "success"
        )

        self.assertNotIn("disagree", text)

    def test_failing_comparison_agrees_with_any_result_but_success(self) -> None:
        failing = run([*load_run(50322254522), own_job()], GO_PLAN)

        for result in ("failure", "cancelled", "skipped", ""):
            with self.subTest(result=result):
                self.assertNotIn(
                    "disagree", compare_jobs.summary(failing, "Go checks", result)
                )

    def test_required_result_other_than_success_is_never_shown_as_success(self) -> None:
        passing = run(Listing(GO_PLAN).jobs, GO_PLAN)
        cases = {
            None: "missing",
            "": "missing",
            "in_progress": "missing",
            "Success": "missing",
            "failure": "failure",
            "cancelled": "cancelled",
            "skipped": "skipped",
        }

        for result, shown in cases.items():
            with self.subTest(result=result):
                text = compare_jobs.summary(passing, "Go checks", result)

                self.assertIn(f"Go checks, as this job observed it: **{shown}**.", text)
                self.assertNotIn("observed it: **success**", text)
                self.assertIn("The comparison and Go checks disagree.", text)
                self.assertEqual(
                    compare_jobs.to_json(passing, result)["required_result"], shown
                )

    def test_annotation_titles_escape_commas_and_colons(self) -> None:
        # A comma ends a command's property, so an unescaped title was cut to
        # "Selected" on #683's first runs
        self.assertEqual(
            compare_jobs.escape_property("Selected, but: 100%"),
            "Selected%2C but%3A 100%25",
        )
        for title in compare_jobs.PROBLEMS.values():
            with self.subTest(title=title):
                escaped = compare_jobs.escape_property(title)
                self.assertNotIn(",", escaped)
                self.assertNotIn(":", escaped)

    def test_annotations_escape_their_messages(self) -> None:
        report = Report(
            [Finding("failed", "Lint", "100%\nfailed", "https://example.com/job/1")]
        )

        self.assertEqual(
            compare_jobs.annotations(report),
            [
                "::error title=Selected%2C but failed::Lint: 100%25%0Afailed, https://example.com/job/1"
            ],
        )


class Main(unittest.TestCase):
    """The script as the workflow runs it, against a stub of the API that pages."""

    def run_main(
        self, jobs: list[Job], environment: dict[str, str], *, status: int = 200
    ) -> tuple[int, str, str]:
        pages = [jobs[start : start + 2] for start in range(0, len(jobs), 2)]

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self) -> None:
                query = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query)
                page = int(query.get("page", ["1"])[0])
                assert query["filter"] == ["all"]
                assert self.headers["Authorization"] == "Bearer token"

                self.send_response(status)
                if page < len(pages):
                    base = (
                        f"http://{self.headers['Host']}{self.path.split('&page=')[0]}"
                    )
                    self.send_header("Link", f'<{base}&page={page + 1}>; rel="next"')
                self.end_headers()
                self.wfile.write(
                    json.dumps(
                        {"total_count": len(jobs), "jobs": pages[page - 1]}
                    ).encode()
                )

            def log_message(self, format: str, *arguments: object) -> None:
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()

        with tempfile.TemporaryDirectory() as directory:
            summary_path = Path(directory) / "summary.md"
            variables = {
                "GITHUB_API_URL": f"http://127.0.0.1:{server.server_address[1]}",
                "GITHUB_SERVER_URL": "https://github.com",
                "GITHUB_REPOSITORY": "snovader/tafla",
                "GITHUB_RUN_ID": "1",
                "GITHUB_RUN_ATTEMPT": "1",
                "GITHUB_STEP_SUMMARY": str(summary_path),
                "GH_TOKEN": "token",
                "CHECK_RUN_ID": str(OWN_ID),
                "EXPECTED_JOBS": json.dumps(DESCRIPTION),
                "PLAN_RESULT": "success",
                "REQUIRED_RESULT": "success",
                **environment,
            }
            output = io.StringIO()
            try:
                with (
                    mock.patch.dict("os.environ", variables, clear=True),
                    mock.patch.object(compare_jobs, "READ_DELAY_SECONDS", 0),
                    contextlib.redirect_stdout(output),
                ):
                    code = compare_jobs.main()
            finally:
                server.shutdown()
                server.server_close()

            return code, output.getvalue(), summary_path.read_text(encoding="utf-8")

    def test_pull_request_678(self) -> None:
        code, output, summary = self.run_main(
            [*load_run(50322254522), own_job()],
            {"PLAN": json.dumps({"go": "true", "reporter": "false"}), "INPUTS": "null"},
        )
        report = json.loads(output[output.index("{") :])

        self.assertEqual(code, 1)
        self.assertIn(
            "::error title=Selected%2C but cancelled before it got a runner::Test (macos-latest, Go 1.23): "
            "completed, cancelled, in attempt 1, "
            "https://github.com/snovader/tafla/actions/runs/50322254522/job/155228212485",
            output,
        )
        self.assertIn("The comparison and Go checks disagree.", summary)
        self.assertEqual(report["required_result"], "success")

    def test_release_call(self) -> None:
        code, output, _ = self.run_main(
            [*load_run(50309191412), own_job(prefix="Checks (Go) / ")],
            {
                "PLAN": json.dumps({"go": "true", "reporter": "true"}),
                "INPUTS": json.dumps({"all_paths": True, "skip_benchmarks": True}),
            },
        )

        self.assertEqual(code, 1)
        self.assertEqual(
            json.loads(output[output.index("{") :])["findings"][0]["name"],
            "Checks (Go) / Test (macos-latest, Go 1.23)",
        )

    def test_empty_plan_on_a_push(self) -> None:
        code, _, summary = self.run_main(
            [*load_run(50308503822), own_job()],
            {"PLAN": json.dumps({"go": "false", "reporter": "false"}), "INPUTS": "{}"},
        )

        self.assertEqual(code, 0)
        self.assertIn("Comparison: **success**, with 0 discrepancies.", summary)

    def test_required_result_not_given(self) -> None:
        code, output, summary = self.run_main(
            Listing(GO_PLAN).jobs,
            {
                "PLAN": json.dumps(GO_PLAN.outputs),
                "INPUTS": "{}",
                "REQUIRED_RESULT": "",
            },
        )

        self.assertEqual(code, 0)
        self.assertIn("Go checks, as this job observed it: **missing**.", summary)
        self.assertEqual(
            json.loads(output[output.index("{") :])["required_result"], "missing"
        )

    def test_outputs_missing_on_a_push(self) -> None:
        code, output, _ = self.run_main(
            [*load_run(50308503822), own_job()],
            {"PLAN": "{}", "INPUTS": "null"},
        )

        self.assertEqual(code, 1)
        self.assertIn(
            "::error title=The plan's outputs are missing or invalid::Changes: "
            "go is missing; reporter is missing",
            output,
        )

    def test_forbidden_read_fails_closed(self) -> None:
        code, output, summary = self.run_main(
            Listing(GO_PLAN).jobs,
            {"PLAN": json.dumps(GO_PLAN.outputs), "INPUTS": "{}"},
            status=403,
        )

        self.assertEqual(code, 1)
        self.assertIn("::error title=The results could not be read::", output)
        self.assertIn("HTTPError", summary)


try:
    import yaml
except ImportError:
    yaml = None


@unittest.skipIf(yaml is None, "PyYAML reads go.yml")
class Description(unittest.TestCase):
    """The description in EXPECTED_JOBS against go.yml's jobs."""

    def setUp(self) -> None:
        assert yaml is not None
        self.workflow = yaml.safe_load(WORKFLOW.read_text(encoding="utf-8"))
        self.jobs = self.workflow["jobs"]
        self.described = {job["name"]: job for job in DESCRIPTION["jobs"]}
        self.compared = [
            job
            for key, job in self.jobs.items()
            if key not in ("changes", "checks", "compare")
        ]

    def test_names_every_job(self) -> None:
        names = {
            re.sub(r"\$\{\{ matrix\.(\w+) \}\}", r"{\1}", job["name"])
            for job in self.compared
        }

        self.assertEqual(names, set(self.described))
        self.assertEqual(DESCRIPTION["planner"], self.jobs["changes"]["name"])
        self.assertEqual(DESCRIPTION["required"], self.jobs["checks"]["name"])
        self.assertEqual(self.jobs["compare"]["name"], OWN_NAME)

    def test_matrices_name_the_same_entries(self) -> None:
        for job in self.compared:
            with self.subTest(job=job["name"]):
                template = re.sub(r"\$\{\{ matrix\.(\w+) \}\}", r"{\1}", job["name"])
                entries = [
                    entry.name
                    for entry in expected_jobs(
                        {"jobs": [self.described[template]]},
                        collections.defaultdict(lambda: "true"),
                        {},
                    )
                ]
                self.assertEqual(sorted(entries), sorted(self.entries(job)))

    def test_conditions_name_the_same_flags(self) -> None:
        for job in self.compared:
            with self.subTest(job=job["name"]):
                template = re.sub(r"\$\{\{ matrix\.(\w+) \}\}", r"{\1}", job["name"])
                described = self.described[template]
                condition = job["if"]

                self.assertEqual(
                    set(re.findall(r"needs\.changes\.outputs\.(\w+)", condition)),
                    set(described["when"]),
                )
                self.assertEqual(
                    set(re.findall(r"!inputs\.(\w+)", condition)),
                    set(described.get("unless", [])),
                )

    def test_flags_are_the_planners_outputs_and_the_calls_inputs(self) -> None:
        outputs = set(self.jobs["changes"]["outputs"])
        inputs = set(self.workflow[True]["workflow_call"]["inputs"])

        for job in DESCRIPTION["jobs"]:
            with self.subTest(job=job["name"]):
                self.assertLessEqual(set(job["when"]), outputs)
                self.assertLessEqual(set(job.get("unless", [])), inputs)

    def test_compares_after_the_work_and_the_required_check(self) -> None:
        compare = self.jobs["compare"]
        checks = self.jobs["checks"]

        # It reads the required check's result, which never waits for it
        self.assertEqual(compare["needs"], [*checks["needs"], "checks"])
        self.assertNotIn("compare", checks["needs"])
        self.assertEqual(
            compare["steps"][-1]["env"]["REQUIRED_RESULT"], "${{ needs.checks.result }}"
        )
        self.assertEqual(
            (compare["if"], compare["continue-on-error"]), ("always()", True)
        )
        self.assertEqual(
            set(self.jobs["checks"]["needs"]),
            {
                "changes",
                *(
                    key
                    for key in self.jobs
                    if key not in ("changes", "checks", "compare")
                ),
            },
        )

    @staticmethod
    def entries(job: dict[str, Any]) -> list[str]:
        """The names of a job's matrix entries, as GitHub expands them."""
        matrix = job.get("strategy", {}).get("matrix")
        if not matrix:
            return [job["name"]]

        axes = {key: values for key, values in matrix.items() if key != "include"}
        combinations = [{}]
        for key, values in axes.items():
            combinations = [
                {**combination, key: value}
                for combination in combinations
                for value in values
            ]
        if "include" in matrix and not axes:
            combinations = list(matrix["include"])

        def name(values: dict[str, Any]) -> str:
            return re.sub(
                r"\$\{\{ matrix\.(\w+) \}\}",
                lambda match: str(values[match.group(1)]),
                job["name"],
            )

        return [name(combination) for combination in combinations]


if __name__ == "__main__":
    unittest.main()
