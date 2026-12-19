"""Checks of the release: which jobs a plan runs, which artifacts each job
downloads, how the release-tag action checks and pushes a tag, and which
tarball the npm publish action chooses."""

from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path
from typing import Any

from checks import check
from expressions import ExpressionError, evaluate_condition, interpolate
from harness import (
    Repository,
    StepResult,
    Stubs,
    git,
    matrix_entries,
    needs_of,
    run_step,
    simulate_workflow,
    step_by,
    steps_using,
    temporary_directory,
)
from patterns import path_filter_regex

_DOWNLOAD = "actions/download-artifact@"
_UPLOAD = "actions/upload-artifact@"


def own_version(repository: Repository, package: str) -> str:
    """A package's version, as its manifests record it. The Go module and the
    Swift package record none, and a release names any version for them."""
    if package in ("go", "swift"):
        return "1.0.0"
    process = subprocess.run(
        ["scripts/version.sh", package],
        cwd=repository.root,
        check=True,
        capture_output=True,
        text=True,
    )
    return process.stdout.strip()


def run_dispatch_plan(
    repository: Repository,
    workflow: dict[str, Any],
    inputs: dict[str, Any],
    ref: str,
    temp: Path,
) -> StepResult:
    """The release's plan of a manual run, its own step run in the checkout,
    whose version script it reads, with the run's inputs and ref."""
    step = step_by(workflow["jobs"]["plan"], id="dispatch")
    contexts = {
        "inputs": {key: _input(value) for key, value in inputs.items()},
        "github": {"ref": ref, "event_name": "workflow_dispatch"},
    }
    return run_step(step, contexts=contexts, cwd=repository.root, temp=temp)


def _input(value: Any) -> Any:
    # A boolean input renders as true or false, as GitHub renders it
    return str(value).lower() if isinstance(value, bool) else value


def dispatch_inputs(
    repository: Repository, workflow: dict[str, Any], inputs: dict[str, Any]
) -> dict[str, Any]:
    """A fixture's inputs of a manual run as the run gets them: its version
    `own` resolved, and each input that it leaves out taking the workflow's
    default, or as GitHub gives an input that has none, false for a boolean
    and an empty string otherwise."""
    definitions = repository.workflow("release.yml")["on"]["workflow_dispatch"][
        "inputs"
    ]
    resolved = {
        name: definition.get(
            "default", False if definition.get("type") == "boolean" else ""
        )
        for name, definition in definitions.items()
    }
    resolved.update(inputs)
    if resolved.get("version") == "own":
        resolved["version"] = own_version(repository, resolved["package"])
    return resolved


def plan_steps_run(workflow: dict[str, Any], github: dict[str, Any]) -> dict[str, bool]:
    """Whether each of the plan job's two planning steps runs on an event."""
    plan = workflow["jobs"]["plan"]
    return {
        step_id: evaluate_condition(
            step_by(plan, id=step_id).get("if"), {"github": github}
        )
        for step_id in ("dispatch", "pull_request")
    }


@check("dispatch-plan")
def dispatch_plan(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The release's plan of a manual run, run for each package and case,
    publishes only from main without a dry run, builds otherwise, and rejects
    a version that isn't MAJOR.MINOR.PATCH or isn't the package's own."""
    fixture = fixtures["dispatch-plan"]
    workflow = repository.workflow("release.yml")
    failures = []
    with temporary_directory("dispatch") as temp:
        for package in fixture["packages"]:
            for case in fixture["cases"]:
                if package in case.get("except", []):
                    continue
                failures += _check_dispatch_case(
                    repository, workflow, package, case, temp
                )
    return failures


def _check_dispatch_case(
    repository: Repository,
    workflow: dict[str, Any],
    package: str,
    case: dict[str, Any],
    temp: Path,
) -> list[str]:
    given = {"package": package, "version": case["version"]}
    if "dry_run" in case:
        given["dry_run"] = case["dry_run"]
    inputs = dispatch_inputs(repository, workflow, given)
    step_temp = Path(tempfile.mkdtemp(dir=temp))
    result = run_dispatch_plan(repository, workflow, inputs, case["ref"], step_temp)
    dry_run = case.get("dry_run", "default")
    where = f"dispatch plan, {package} {inputs['version']} dry_run={dry_run} on {case['ref']}"
    if case["expect"] == "reject":
        return (
            []
            if result.exit_code != 0
            else [f"{where}: accepted, rather than rejected"]
        )
    if result.exit_code != 0:
        return [f"{where}: exited {result.exit_code}: {result.output.strip()}"]

    expected = {
        "packages": json.dumps([package], separators=(",", ":")),
        "publish": "true" if case["expect"] == "publish" else "false",
        "go_version": inputs["version"],
        "swift_version": inputs["version"],
    }
    differences = {
        key: result.outputs.get(key)
        for key, value in expected.items()
        if result.outputs.get(key) != value
    }
    if differences:
        return [f"{where}: outputs {differences}, rather than {expected}"]
    return []


def simulate_release(
    repository: Repository,
    workflow: dict[str, Any],
    scenario: dict[str, Any],
    temp: Path,
) -> tuple[dict[str, str], dict[str, str], dict[str, Any]]:
    """Each release job's result in a scenario, the plan job's outputs, and
    the inputs of a manual run. A pull request's plan step gives the
    fixture's outputs, which the release-plan check derives from changes; a
    manual run's plan step is run. Each step gives outputs only if its `if`
    lets it run, and the plan job exports them as its `outputs` map them."""
    ref = scenario.get("ref", "refs/heads/main")
    github = {"event_name": scenario["event"], "ref": ref}
    runs = plan_steps_run(workflow, github)
    inputs: dict[str, Any] = {}
    results: dict[str, str] = {}
    steps: dict[str, dict[str, Any]] = {
        "dispatch": {"outputs": {}},
        "pull_request": {"outputs": {}},
    }
    if scenario["event"] == "workflow_dispatch":
        inputs = dispatch_inputs(repository, workflow, scenario.get("inputs", {}))
        if runs["dispatch"]:
            plan = run_dispatch_plan(
                repository, workflow, inputs, ref, Path(tempfile.mkdtemp(dir=temp))
            )
            steps["dispatch"]["outputs"] = plan.outputs
            if plan.exit_code != 0:
                results["plan"] = "failure"
    elif runs["pull_request"]:
        steps["pull_request"]["outputs"] = {
            key: _output(value) for key, value in scenario["plan"].items()
        }

    outputs = plan_outputs(workflow, steps)
    simulated = simulate_workflow(
        workflow,
        github=github,
        inputs=inputs,
        outputs={"plan": outputs},
        results=results,
        fails=scenario.get("fails", []),
    )
    return simulated, outputs, inputs


def plan_outputs(
    workflow: dict[str, Any], steps: dict[str, dict[str, Any]]
) -> dict[str, str]:
    """The plan job's outputs, given its steps' outputs: each a string, as
    GitHub gives a job's outputs to the jobs that need it."""
    mapping = workflow["jobs"]["plan"]["outputs"]
    return {
        name: interpolate(str(value), {"steps": steps})
        for name, value in mapping.items()
    }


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
    """Each scenario runs exactly the jobs that the fixture expects, a manual
    run with the outputs that its plan step gives, and no job that can
    publish or push runs unless the plan publishes."""
    workflow = repository.workflow("release.yml")
    failures = []
    with temporary_directory("release-jobs") as temp:
        for scenario in fixtures["release-jobs"]["scenarios"]:
            where = f"release, {scenario['name']}"
            failures += _check_plan_steps(workflow, scenario, where)
            try:
                results, outputs, inputs = simulate_release(
                    repository, workflow, scenario, temp
                )
            except (ExpressionError, ValueError) as error:
                failures.append(f"{where}: {error}")
                continue
            failures += _compare_jobs(workflow, scenario, results, outputs)
            # A plan that fails, rejecting the version, exports none
            if results.get("plan") != "failure":
                failures += _compare_versions(scenario, outputs, inputs, where)
    return failures


def _check_plan_steps(
    workflow: dict[str, Any], scenario: dict[str, Any], where: str
) -> list[str]:
    """A manual run plans with the dispatch step and a pull request with its
    own, the other step skipped."""
    github = {
        "event_name": scenario["event"],
        "ref": scenario.get("ref", "refs/heads/main"),
    }
    runs = plan_steps_run(workflow, github)
    expected = {
        "dispatch": scenario["event"] == "workflow_dispatch",
        "pull_request": scenario["event"] == "pull_request",
    }
    return [
        f"{where}: the plan step {step_id} {'runs' if runs[step_id] else 'is skipped'}"
        for step_id in expected
        if runs[step_id] != expected[step_id]
    ]


def _compare_versions(
    scenario: dict[str, Any],
    outputs: dict[str, str],
    inputs: dict[str, Any],
    where: str,
) -> list[str]:
    """The plan job exports a manual run's version as the Go module's and the
    Swift package's, which their tags and builds take, and a pull request's
    plan step's versions as it gives them."""
    if scenario["event"] == "workflow_dispatch":
        expected = {"go_version": inputs["version"], "swift_version": inputs["version"]}
    else:
        expected = {
            key: _output(scenario["plan"][key])
            for key in ("go_version", "swift_version")
            if key in scenario["plan"]
        }
    return [
        f"{where}: the plan exports {key} {outputs.get(key)!r}, rather than {value!r}"
        for key, value in expected.items()
        if outputs.get(key) != value
    ]


def _compare_jobs(
    workflow: dict[str, Any],
    scenario: dict[str, Any],
    results: dict[str, str],
    outputs: dict[str, str],
) -> list[str]:
    where = f"release, {scenario['name']}"
    ran = {job_id for job_id, result in results.items() if result != "skipped"}
    expected = set(scenario["runs"])
    failures = [
        f"{where}: runs {job_id}, which the fixture doesn't expect"
        for job_id in sorted(ran - expected)
    ]
    failures += [
        f"{where}: skips {job_id}, which the fixture expects to run"
        for job_id in sorted(expected - ran)
    ]
    publishes = outputs.get("publish") == "true"
    if "publishes" in scenario and publishes != scenario["publishes"]:
        failures.append(f"{where}: the plan's publish is {outputs.get('publish')!r}")
    if not publishes:
        failures += [
            f"{where}: runs {job_id}, which can publish, without publishing"
            for job_id in sorted(ran)
            if writes(workflow["jobs"][job_id])
        ]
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
