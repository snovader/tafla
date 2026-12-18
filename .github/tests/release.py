"""Checks of the release: which jobs a plan runs, which artifacts each job
downloads, how the release-tag action checks and pushes a tag, and which
tarball the npm publish action chooses."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from checks import check
from expressions import ExpressionError, evaluate_condition, interpolate
from harness import (
    Repository,
    Stubs,
    git,
    matrix_entries,
    run_step,
    step_by,
    steps_using,
    temporary_directory,
)
from patterns import path_filter_regex

_DOWNLOAD = "actions/download-artifact@"
_UPLOAD = "actions/upload-artifact@"


def needs_of(job: dict[str, Any]) -> list[str]:
    needs = job.get("needs", [])
    return [needs] if isinstance(needs, str) else list(needs)


def topological_order(jobs: dict[str, Any]) -> list[str]:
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


def simulate_jobs(workflow: dict[str, Any], scenario: dict[str, Any]) -> dict[str, str]:
    """Each job's result in a run in which the plan job gives the scenario's
    outputs, the jobs that it names in `fails` fail, and every other job that
    runs succeeds. A job whose `if:` calls no status function runs only when
    all its needs succeeded, as GitHub runs it."""
    jobs = workflow["jobs"]
    github = {
        "event_name": scenario["event"],
        "ref": scenario.get("ref", "refs/heads/main"),
    }
    plan_outputs = {key: _output(value) for key, value in scenario["plan"].items()}
    results: dict[str, str] = {}
    for job_id in topological_order(jobs):
        job = jobs[job_id]
        needs = {
            need: {
                "result": results[need],
                "outputs": plan_outputs if need == "plan" else {},
            }
            for need in needs_of(job)
        }
        contexts = {
            "github": github,
            "inputs": scenario.get("inputs", {}),
            "needs": needs,
            "vars": {},
        }
        status = {
            "success": all(need["result"] == "success" for need in needs.values()),
            "failure": any(need["result"] == "failure" for need in needs.values()),
            "cancelled": False,
        }
        if evaluate_condition(job.get("if"), contexts, status):
            results[job_id] = (
                "failure" if job_id in scenario.get("fails", []) else "success"
            )
        else:
            results[job_id] = "skipped"
    return results


def _output(value: Any) -> str:
    return value if isinstance(value, str) else json.dumps(value)


def writes(job: dict[str, Any]) -> bool:
    """Whether a job can publish or push: it runs in an environment, or may
    write the repository's contents or ask for an OIDC token."""
    permissions = job.get("permissions") or {}
    return (
        "environment" in job
        or permissions.get("contents") == "write"
        or permissions.get("id-token") == "write"
    )


@check("release-jobs")
def release_jobs(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Each scenario's plan runs exactly the jobs that the fixture expects, and
    no job that can publish or push runs unless the plan publishes."""
    workflow = repository.workflow("release.yml")
    failures = []
    for scenario in fixtures["release-jobs"]["scenarios"]:
        try:
            results = simulate_jobs(workflow, scenario)
        except (ExpressionError, ValueError) as error:
            return [f"release jobs: {error}"]
        ran = {job_id for job_id, result in results.items() if result != "skipped"}
        expected = set(scenario["runs"])
        for job_id in sorted(ran - expected):
            failures.append(
                f"release, {scenario['name']}: runs {job_id}, which the fixture doesn't expect"
            )
        for job_id in sorted(expected - ran):
            failures.append(
                f"release, {scenario['name']}: skips {job_id}, which the fixture expects to run"
            )

        if scenario["plan"].get("publish") != "true":
            for job_id in sorted(ran):
                if writes(workflow["jobs"][job_id]):
                    failures.append(
                        f"release, {scenario['name']}: runs {job_id}, which can publish, without publishing"
                    )
    return failures


@check("artifacts")
def artifacts(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """Every artifact that a release job downloads, directly or through a local
    action, is uploaded by a job that it waits on, and a pattern matches no
    artifact of a job that it doesn't wait on, such as another package's."""
    workflow = repository.workflow("release.yml")
    jobs = workflow["jobs"]
    contexts_inputs = fixtures["artifacts"]["inputs"]
    uploads = _uploads(jobs, contexts_inputs)
    failures = []
    for job_id, job in jobs.items():
        waited = _transitive_needs(jobs, job_id)
        for kind, value, where in _downloads(repository, job, contexts_inputs):
            regex = path_filter_regex(value) if kind == "pattern" else None
            matched = {
                name: uploader
                for name, uploader in uploads.items()
                if (regex.match(name) if regex else name == value)
            }
            if not matched:
                failures.append(
                    f"release {job_id} {where}: downloads {kind} {value!r}, which no job uploads"
                )
            for name, uploader in sorted(matched.items()):
                if uploader not in waited:
                    failures.append(
                        f"release {job_id} {where}: downloads {name!r}, from {uploader}, which it doesn't wait on"
                    )
    return failures


def _uploads(jobs: dict[str, Any], inputs: dict[str, Any]) -> dict[str, str]:
    uploads = {}
    for job_id, job in jobs.items():
        for step in job.get("steps", []):
            if not str(step.get("uses", "")).startswith(_UPLOAD):
                continue
            for entry in matrix_entries(job):
                name = interpolate(
                    str(step["with"]["name"]), {"matrix": entry, "inputs": inputs}
                )
                uploads[name] = job_id
    return uploads


def _downloads(
    repository: Repository, job: dict[str, Any], inputs: dict[str, Any]
) -> list[tuple[str, str, str]]:
    """The names and patterns that a job's steps download, directly or through
    a local action that downloads what its caller names."""
    found = []
    contexts = {
        "inputs": inputs,
        "runner": {"temp": "/tmp"},
        "secrets": {},
        "github": {},
    }
    for step in job.get("steps", []):
        uses = str(step.get("uses", ""))
        if uses.startswith(_DOWNLOAD):
            given = {
                key: interpolate(str(value), contexts)
                for key, value in (step.get("with") or {}).items()
            }
            found += _download_names(given, step.get("name", uses))
        elif uses.startswith("./.github/actions/"):
            action = repository.action(uses.removeprefix("./.github/actions/"))
            downloads = [inner for _, inner in steps_using(action, _DOWNLOAD)]
            if not downloads:
                continue
            given = {
                key: interpolate(str(value), contexts)
                for key, value in (step.get("with") or {}).items()
            }
            declared = action.get("inputs") or {}
            action_inputs = {
                key: given.get(key, (spec or {}).get("default", ""))
                for key, spec in declared.items()
            }
            for inner in downloads:
                resolved = {
                    key: interpolate(
                        str(value),
                        {"inputs": action_inputs, "runner": {"temp": "/tmp"}},
                    )
                    for key, value in (inner.get("with") or {}).items()
                }
                found += _download_names(resolved, f"{step.get('name', uses)} ({uses})")
    return found


def _download_names(given: dict[str, str], where: str) -> list[tuple[str, str, str]]:
    if given.get("name"):
        return [("name", given["name"], repr(where))]
    if given.get("pattern"):
        return [("pattern", given["pattern"], repr(where))]
    return [("everything", "*", repr(where))]


def _transitive_needs(jobs: dict[str, Any], job_id: str) -> set[str]:
    seen: set[str] = set()
    pending = needs_of(jobs[job_id])
    while pending:
        need = pending.pop()
        if need not in seen:
            seen.add(need)
            pending += needs_of(jobs[need])
    return seen


@check("release-tag")
def release_tag(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The release-tag action, run in a clone of a local repository whose tags
    each fixture sets, exits as expected and leaves the expected tags."""
    action = repository.action("release-tag")
    step = step_by(action["runs"], name="Check or push the tag")
    defaults = {
        key: (spec or {}).get("default", "")
        for key, spec in (action.get("inputs") or {}).items()
    }
    failures = []
    for case in fixtures["release-tag"]["cases"]:
        with temporary_directory("release-tag") as temp:
            failures += _check_tag_case(
                step, {**defaults, **case["inputs"]}, case, temp
            )
    return failures


def _check_tag_case(
    step: dict[str, Any], inputs: dict[str, Any], case: dict[str, Any], temp: Path
) -> list[str]:
    origin, work = temp / "origin.git", temp / "work"
    git("init", "--quiet", "--bare", str(origin), cwd=temp)
    git("init", "--quiet", "-b", "main", str(work), cwd=temp)
    commits = {}
    for name in ("previous", "released"):
        git("commit", "--quiet", "--allow-empty", "-m", name, cwd=work)
        commits[name] = git("rev-parse", "HEAD", cwd=work).stdout.strip()
    git("remote", "add", "origin", str(origin), cwd=work)
    git("push", "--quiet", "origin", "main", cwd=work)
    for tag, commit in (case.get("tags") or {}).items():
        git("tag", "-a", tag, "-m", tag, commits[commit], cwd=work)
        git("push", "--quiet", "origin", f"refs/tags/{tag}", cwd=work)
        git("tag", "-d", tag, cwd=work)

    contexts = {
        "inputs": {
            key: str(value).lower() if isinstance(value, bool) else str(value)
            for key, value in inputs.items()
        }
    }
    step_temp = temp / "step"
    step_temp.mkdir()
    result = run_step(step, contexts=contexts, cwd=work, temp=step_temp)

    where = f"release-tag, {case['name']}"
    failures = []
    if (result.exit_code == 0) != case["succeeds"]:
        failures.append(f"{where}: exited {result.exit_code}: {result.output.strip()}")
    tags = _remote_tags(origin)
    expected = {
        tag: commits[commit] for tag, commit in (case.get("expect_tags") or {}).items()
    }
    if {tag: commit for tag, (commit, _) in tags.items()} != expected:
        failures.append(f"{where}: origin has tags {tags}, rather than {expected}")
    for tag, (_, kind) in tags.items():
        if kind != "tag":
            failures.append(
                f"{where}: {tag} is a lightweight tag, rather than an annotated one"
            )
    return failures


def _remote_tags(origin: Path) -> dict[str, tuple[str, str]]:
    listing = git(
        "for-each-ref",
        "--format=%(refname:strip=2) %(objecttype) %(*objectname) %(objectname)",
        "refs/tags",
        cwd=origin,
    )
    tags = {}
    for line in listing.stdout.splitlines():
        name, kind, peeled, target = (line.split(" ") + [""] * 4)[:4]
        tags[name] = (peeled or target, kind)
    return tags


@check("npm-artifact")
def npm_artifact(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The npm publish action publishes the one tarball of its artifact, with
    npm stubbed, fails when the artifact holds another number, and writes a
    token only as a reference to the environment."""
    action = repository.action("publish-npm")
    step = step_by(action["runs"], name="Publish to npm")
    failures = []
    for case in fixtures["npm-artifact"]["cases"]:
        with temporary_directory("npm") as temp:
            failures += _check_npm_case(step, case, temp)
    return failures


def _check_npm_case(
    step: dict[str, Any], case: dict[str, Any], temp: Path
) -> list[str]:
    stubs_dir = temp / "stubs"
    stubs_dir.mkdir()
    stubs = Stubs(stubs_dir, {"npm": []})
    step_temp = temp / "step"
    tarballs = step_temp / "runner" / "npm"
    tarballs.mkdir(parents=True)
    for name in case["tarballs"]:
        (tarballs / name).write_bytes(b"")

    result = run_step(
        step,
        contexts={"inputs": {"token": case.get("token", "")}},
        cwd=temp,
        temp=step_temp,
        env=stubs.env(),
    )
    where = f"publish-npm, {case['name']}"
    failures = []
    if (result.exit_code == 0) != case["succeeds"]:
        failures.append(f"{where}: exited {result.exit_code}: {result.output.strip()}")
    expected = [
        [part.replace("{tarballs}", str(tarballs)) for part in call]
        for call in case["npm_calls"]
    ]
    if stubs.calls("npm") != expected:
        failures.append(
            f"{where}: npm was called with {stubs.calls('npm')}, rather than {expected}"
        )
    npmrc = step_temp / "runner" / "npmrc"
    if case.get("token") and case["token"] in (
        npmrc.read_text() if npmrc.exists() else ""
    ):
        failures.append(f"{where}: the token was written to {npmrc.name}")
    return failures
