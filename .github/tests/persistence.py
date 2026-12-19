"""Checks of the composite actions that keep what a run grew for a later run:
the fuzz corpus's artifacts, which the weekly fuzzing restores and saves, and
the compiler cache, which C++ saves on main. Both run their decisions only on
main or on a schedule, where a mistake would first show as a campaign that
starts from its seeds, or a cache that no run restores."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from collections.abc import Mapping
from datetime import UTC, datetime, timedelta
from pathlib import Path, PurePosixPath
from typing import Any

from checks import check
from harness import ActionStep, Repository, Stubs, run_composite, temporary_directory

# Runs a github-script step's script as the action does, as the body of an
# async function of github, context and core, with an API that answers from
# a fixture: the artifacts that a listing returns, or its error, and the runs
# that reading one returns, or an error for a run that the fixture lacks
LOOKUP_DRIVER = r"""
const fs = require('node:fs');
const [scriptPath, fixturePath] = process.argv.slice(2);
const script = fs.readFileSync(scriptPath, 'utf8');
const fixture = JSON.parse(fs.readFileSync(fixturePath, 'utf8'));
const runs = new Map(fixture.runs.map((run) => [run.id, run]));
const outputs = {};
const warnings = [];
const listings = [];

const github = {
    rest: {
        actions: {
            listArtifactsForRepo: 'listArtifactsForRepo',
            getWorkflowRun: async ({ run_id }) => {
                if (!runs.has(run_id)) {
                    throw new Error(`HTTP 404: no run ${run_id}`);
                }
                return { data: runs.get(run_id) };
            }
        }
    },
    paginate: async (endpoint, parameters) => {
        listings.push({ endpoint, ...parameters });
        if (fixture.listError) {
            throw new Error(fixture.listError);
        }
        return fixture.artifacts;
    }
};
const core = {
    setOutput: (name, value) => {
        outputs[name] = value;
    },
    warning: (message) => warnings.push(String(message)),
    info: () => {}
};
const context = { repo: { owner: 'owner', repo: 'repo' } };

const AsyncFunction = (async () => {}).constructor;
new AsyncFunction('github', 'context', 'core', script)(github, context, core).then(
    () => process.stdout.write(JSON.stringify({ outputs, warnings, listings })),
    (error) => {
        process.stderr.write(String(error && error.stack));
        process.exit(1);
    }
);
"""

# Fixtures' artifacts are this old, a day for each unit of their ID, at the
# fixtures' time
FIXTURE_TIME = datetime(2026, 12, 21, 5, tzinfo=UTC)


@check("fuzz-corpus-lookup")
def fuzz_corpus_lookup(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The fuzz corpus action's lookup, its github-script run with Node, finds
    the newest artifact of its name and the one before it, from completed
    scheduled or manual runs of the Fuzz workflow on the run's own branch in
    this repository, within the size bound, and starts from the seeds, with
    a warning, when it finds none or the API fails."""
    node = shutil.which("node")
    if node is None:
        return ["fuzz corpus lookup: needs node, which runs the action's github-script"]

    fixture = fixtures["fuzz-corpus"]["lookup"]
    action = repository.action("fuzz-corpus")
    failures = []
    for case in fixture["cases"]:
        with temporary_directory("fuzz-corpus") as temp:
            failures += _check_lookup_case(node, action, fixture, case, temp)
    return failures


def _check_lookup_case(
    node: str,
    action: Mapping[str, Any],
    fixture: Mapping[str, Any],
    case: Mapping[str, Any],
    temp: Path,
) -> list[str]:
    where = f"fuzz corpus lookup, {case['name']}"
    branch = case.get("branch", "main")
    runs = [
        _fixture_run(run_id, branch, spec)
        for run_id, spec in case.get("runs", {}).items()
    ]
    api = {
        "artifacts": [
            _fixture_artifact(entry, runs, branch) for entry in case["artifacts"]
        ],
        "runs": runs,
        "listError": case.get("list_error"),
    }
    answers: list[dict[str, Any]] = []

    def uses(
        step: Mapping[str, Any], given: dict[str, str]
    ) -> tuple[str, dict[str, str]]:
        # A download leaves nothing to restore, which the restore checks
        if not step["uses"].startswith("actions/github-script@"):
            return "failure", {}
        answer = _run_lookup(node, given["script"], api, env, temp)
        answers.append(answer)
        return "success", answer["outputs"]

    workspace = temp / "workspace"
    workspace.mkdir()
    env = {
        "GITHUB_REF_NAME": branch,
        "GITHUB_WORKFLOW_REF": f"owner/repo/.github/workflows/fuzz.yml@refs/heads/{branch}",
    }
    taken = run_composite(
        action,
        inputs={"name": fixture["name"], "path": "corpus"},
        github={"token": "fixture"},
        workspace=workspace,
        temp=temp,
        uses=uses,
        env=env,
    )
    failures = _failed_scripts(where, taken)
    if len(answers) != 1:
        return [*failures, f"{where}: looked {len(answers)} times, rather than once"]

    answer = answers[0]
    names = [listing.get("name") for listing in answer["listings"]]
    if names != [fixture["artifact"]]:
        failures.append(
            f"{where}: listed artifacts named {names}, rather than {[fixture['artifact']]}"
        )

    outputs = answer["outputs"]
    found = {
        "status": outputs.get("status"),
        "newest": _artifact_id(outputs.get("newest-artifact-id")),
        "older": _artifact_id(outputs.get("older-artifact-id")),
        "warns": bool(answer["warnings"]),
    }
    expected = {
        "status": case["status"],
        "newest": case.get("newest"),
        "older": case.get("older"),
        "warns": case["warns"],
    }
    if found != expected:
        failures.append(f"{where}: found {found}, rather than {expected}")

    runs_of = {entry["id"]: entry["run"] for entry in case["artifacts"]}
    for which in ("newest", "older"):
        artifact = found[which]
        run = _artifact_id(outputs.get(f"{which}-run-id"))
        if artifact is not None and run != runs_of.get(artifact):
            failures.append(
                f"{where}: gave run {run} for the {which} artifact {artifact}, rather than {runs_of.get(artifact)}"
            )
    return failures


def _fixture_run(
    run_id: int, branch: str, spec: Mapping[str, Any] | None
) -> dict[str, Any]:
    """A run as the API reports it: of the Fuzz workflow, on the branch, by
    the schedule, completed, in this repository, but as `spec` says."""
    spec = spec or {}
    return {
        "id": run_id,
        "path": spec.get("path", ".github/workflows/fuzz.yml"),
        "head_branch": spec.get("head_branch", branch),
        "event": spec.get("event", "schedule"),
        "status": spec.get("status", "completed"),
        "head_sha": f"{run_id:040x}",
        "html_url": f"https://github.com/owner/repo/actions/runs/{run_id}",
        "repository": {"id": 1},
        "head_repository": {"id": 2 if spec.get("fork") else 1},
    }


def _fixture_artifact(
    entry: Mapping[str, Any], runs: list[dict[str, Any]], branch: str
) -> dict[str, Any]:
    run = next((run for run in runs if run["id"] == entry["run"]), None)
    created = FIXTURE_TIME - timedelta(days=entry["id"])
    return {
        "id": entry["id"],
        "expired": entry.get("expired", False),
        "size_in_bytes": entry.get("size", 300_000),
        "created_at": created.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "workflow_run": {
            "id": entry["run"],
            "head_branch": run["head_branch"] if run else branch,
        },
    }


def _run_lookup(
    node: str, script: str, api: Mapping[str, Any], env: Mapping[str, str], temp: Path
) -> dict[str, Any]:
    driver = temp / "driver.cjs"
    driver.write_text(LOOKUP_DRIVER)
    script_path = temp / "script.js"
    script_path.write_text(script)
    fixture_path = temp / "api.json"
    fixture_path.write_text(json.dumps(api))
    process = subprocess.run(
        [node, str(driver), str(script_path), str(fixture_path)],
        check=False,
        capture_output=True,
        text=True,
        env={"PATH": "/usr/bin:/bin", **env},
        timeout=60,
    )
    if process.returncode != 0:
        raise RuntimeError(f"the lookup's script failed: {process.stderr.strip()}")
    return json.loads(process.stdout)


def _artifact_id(value: str | None) -> int | None:
    return int(value) if value else None


def _failed_scripts(where: str, taken: list[ActionStep]) -> list[str]:
    return [
        f"{where}: {step.name!r} exited {step.result.exit_code}: {step.result.output.strip()}"
        for step in taken
        if step.result is not None and step.result.exit_code != 0
    ]


@check("fuzz-corpus-restore")
def fuzz_corpus_restore(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The fuzz corpus action restores a corpus that downloaded whole, the
    newest or else the older, into the corpus's directory, nothing of a
    download that failed after extracting files, and removes what it
    downloaded; and the save that follows the target's run uploads every
    input, from a corpus under a hidden directory too, unless the lookup or
    every download failed. Each scenario runs for each corpus, Go's at an
    absolute path, and Swift's under .build."""
    find = _gnu_find()
    if find is None:
        return [
            "fuzz corpus restore: needs GNU find, as find or gfind, whose -printf the action uses"
        ]

    fixture = fixtures["fuzz-corpus"]["restore"]
    action = repository.action("fuzz-corpus")
    failures = []
    for corpus in fixture["corpora"]:
        for scenario in fixture["scenarios"]:
            with temporary_directory("fuzz-corpus") as temp:
                failures += _check_restore_scenario(
                    action, fixture, corpus, scenario, find, temp
                )
    return failures


def _gnu_find() -> dict[str, str] | None:
    """The PATH entry, if one is needed, that makes `find` GNU find."""
    for command in ("find", "gfind"):
        executable = shutil.which(command)
        if executable is None:
            continue
        version = subprocess.run(
            [executable, "--version"], check=False, capture_output=True, text=True
        ).stdout
        if "GNU findutils" not in version:
            continue
        if command == "find":
            return {}
        return {"GNU_FIND": executable}
    return None


def _check_restore_scenario(
    action: Mapping[str, Any],
    fixture: Mapping[str, Any],
    corpus_spec: str,
    scenario: Mapping[str, Any],
    find: Mapping[str, str],
    temp: Path,
) -> list[str]:
    workspace = temp / "workspace"
    workspace.mkdir()
    corpus_input = corpus_spec.replace("{home}", str(temp / "home"))
    corpus = workspace / corpus_input
    where = f"fuzz corpus, {corpus_spec}, {scenario['name']}"
    path = _find_path(find, temp)

    token = fixture["token"]
    found = scenario["find"]
    ids = {which: found[which] for which in ("newest", "older") if which in found}
    tried: list[str] = []
    uploads: list[dict[str, str]] = []
    failures: list[str] = []

    def uses(
        step: Mapping[str, Any], given: dict[str, str]
    ) -> tuple[str, dict[str, str]]:
        kind = step["uses"].split("@", 1)[0]
        if kind == "actions/github-script":
            outputs = {"status": found["status"]}
            for which, artifact in ids.items():
                outputs[f"{which}-artifact-id"] = str(artifact)
                outputs[f"{which}-run-id"] = str(100 + artifact)
            return "success", outputs
        if kind == "actions/download-artifact":
            return _download(
                given,
                ids,
                token,
                scenario["downloads"],
                tried,
                workspace,
                failures,
                where,
            )
        if kind == "actions/upload-artifact":
            return _upload(given, workspace, uploads)
        raise ValueError(
            f"the fuzz corpus action uses {step['uses']}, which the fixture doesn't answer"
        )

    env: dict[str, str] = {}
    name = "fixture-target"
    restoring = run_composite(
        action,
        inputs={"name": name, "path": corpus_input},
        github={"token": token},
        workspace=workspace,
        temp=temp,
        uses=uses,
        env=env,
        path=path,
    )
    failures += _failed_scripts(where, restoring)
    restored = env.get("FUZZ_CORPUS_RESTORED")
    inputs = sorted(file.name for file in _files(corpus))
    staging = env.get("FUZZ_CORPUS_STAGING")
    left = staging is not None and (workspace / staging).exists()

    # The target adds an input, as one that ran finds some
    corpus.mkdir(parents=True, exist_ok=True)
    (corpus / "found").write_text("found")
    saving = run_composite(
        action,
        inputs={"name": name, "path": corpus_input, "save": "true"},
        github={"token": token},
        workspace=workspace,
        temp=temp,
        uses=uses,
        env=env,
        path=path,
    )
    failures += _failed_scripts(where, saving)

    expected_upload = (
        [
            {
                "name": f"fuzz-corpus-v1-{name}",
                "files": len(inputs) + 1,
                "retention-days": str(fixture["retention_days"]),
            }
        ]
        if scenario["saves"]
        else []
    )
    got = {
        "restored": restored,
        "inputs": len(inputs),
        "tried": tried,
        "uploads": uploads,
    }
    expected = {
        "restored": scenario["restored"],
        "inputs": scenario["inputs"],
        "tried": scenario["tried"],
        "uploads": expected_upload,
    }
    if got != expected:
        failures.append(f"{where}: {got}, rather than {expected}")
    partial = [file for file in inputs if file.startswith("partial")]
    if partial:
        failures.append(f"{where}: restored {partial}, of a download that failed")
    if left:
        failures.append(f"{where}: left {staging} in the workspace")
    return failures


def _find_path(find: Mapping[str, str], temp: Path) -> dict[str, str]:
    """A PATH whose `find` is GNU find, where the system's isn't."""
    if not find:
        return {}
    shims = temp / "shims"
    shims.mkdir()
    shim = shims / "find"
    shim.write_text(f'#!/bin/sh\nexec "{find["GNU_FIND"]}" "$@"\n')
    shim.chmod(0o755)
    return {"PATH": f"{shims}:{os.environ['PATH']}"}


def _download(
    given: Mapping[str, str],
    ids: Mapping[str, int],
    token: str,
    outcomes: Mapping[str, str],
    tried: list[str],
    workspace: Path,
    failures: list[str],
    where: str,
) -> tuple[str, dict[str, str]]:
    """What download-artifact leaves: the artifact's inputs when it
    succeeds, and one file of it when it fails after extracting some."""
    which = next(
        (
            which
            for which, artifact in ids.items()
            if given["artifact-ids"] == str(artifact)
        ),
        None,
    )
    if which is None:
        failures.append(
            f"{where}: downloads artifact {given['artifact-ids']!r}, which the lookup didn't find"
        )
        return "failure", {}
    tried.append(which)
    if given.get("run-id") != str(100 + ids[which]):
        failures.append(
            f"{where}: downloads the {which} artifact from run {given.get('run-id')!r}, rather than {100 + ids[which]}"
        )
    # Without the run's token, download-artifact reads only this run's
    # artifacts, and finds none
    if given.get("github-token") != token:
        failures.append(
            f"{where}: downloads the {which} artifact with the token {given.get('github-token')!r}, rather than the run's"
        )

    directory = workspace / given["path"]
    directory.mkdir(parents=True, exist_ok=True)
    if outcomes.get(which) == "success":
        for index in range(2 if which == "newest" else 1):
            (directory / f"{which}-{index}").write_text(which)
        return "success", {}
    (directory / f"partial-{which}").write_text("partial")
    return "failure", {}


def _upload(
    given: Mapping[str, str], workspace: Path, uploads: list[dict[str, Any]]
) -> tuple[str, dict[str, str]]:
    """What upload-artifact uploads: the files under its path, less those
    under a hidden directory or named as hidden unless it includes hidden
    files, and fails when it finds none and is to fail then."""
    root = workspace / given["path"]
    files = [
        file
        for file in _files(root)
        if given.get("include-hidden-files") == "true"
        or not any(
            part.startswith(".")
            for part in PurePosixPath(given["path"], file.relative_to(root)).parts
        )
    ]
    if not files and given.get("if-no-files-found") == "error":
        return "failure", {}
    uploads.append(
        {
            "name": given["name"],
            "files": len(files),
            "retention-days": given.get("retention-days"),
        }
    )
    return "success", {}


def _files(directory: Path) -> list[Path]:
    return (
        sorted(path for path in directory.rglob("*") if path.is_file())
        if directory.is_dir()
        else []
    )


@check("ccache")
def ccache(repository: Repository, fixtures: dict[str, Any]) -> list[str]:
    """The ccache action keeps only a restored cache of its own build, saved
    under a commit, and discards another build's, whose name starts with its
    own; and saves on main unless the build hit for every compile, with
    ccache stubbed, so that a count that it can't read, or a ccache that
    fails, saves as before."""
    action = repository.action("ccache")
    fixture = fixtures["ccache"]
    failures = []
    for case in fixture["restore"]:
        with temporary_directory("ccache") as temp:
            failures += _check_ccache_restore(action, fixture, case, temp)
    for case in fixture["save"]:
        with temporary_directory("ccache") as temp:
            failures += _check_ccache_save(action, fixture, case, temp)
    return failures


def _check_ccache_restore(
    action: Mapping[str, Any],
    fixture: Mapping[str, Any],
    case: Mapping[str, Any],
    temp: Path,
) -> list[str]:
    where = f"ccache, {case['name']}"
    workspace = temp / "workspace"
    workspace.mkdir()
    stubs_dir = temp / "stubs"
    stubs_dir.mkdir()
    stubs = Stubs(stubs_dir, {"ccache": []})
    restored = case["restored"]
    # The cache the case restores matches only a request for this build's
    # key under the commit, or else for the build's newest
    requested = {
        "key": f"ccache-{case['build']}-{fixture['sha']}",
        "restore-keys": f"ccache-{case['build']}-",
    }
    failures: list[str] = []

    def uses(
        step: Mapping[str, Any], given: dict[str, str]
    ) -> tuple[str, dict[str, str]]:
        if not step["uses"].startswith("actions/cache/restore@"):
            raise ValueError(
                f"the ccache action restores with {step['uses']}, which the fixture doesn't answer"
            )
        request = {input: given.get(input) for input in requested}
        if request != requested:
            failures.append(f"{where}: restores {request}, rather than {requested}")
        if restored:
            (workspace / given["path"]).mkdir()
            (workspace / given["path"] / "object").write_text("object")
        return "success", {"cache-matched-key": restored}

    taken = run_composite(
        action,
        inputs={"name": case["build"]},
        github={"sha": fixture["sha"], "ref": "refs/heads/main"},
        workspace=workspace,
        temp=temp,
        uses=uses,
        env={},
        path=stubs.env(),
    )
    failures += _failed_scripts(where, taken)
    kept = (workspace / ".ccache").exists()
    warned = any("::warning::" in step.result.stdout for step in taken if step.result)
    got = {"keeps": kept, "warns": warned}
    expected = {"keeps": case["keeps"], "warns": case["warns"]}
    if got != expected:
        failures.append(f"{where}: {got}, rather than {expected}")
    return failures


def _check_ccache_save(
    action: Mapping[str, Any],
    fixture: Mapping[str, Any],
    case: Mapping[str, Any],
    temp: Path,
) -> list[str]:
    where = f"ccache, {case['name']}"
    workspace = temp / "workspace"
    workspace.mkdir()
    stubs_dir = temp / "stubs"
    stubs_dir.mkdir()
    print_stats = case["print_stats"]
    stubs = Stubs(
        stubs_dir,
        {
            "ccache": [
                {
                    "args": ["--print-stats"],
                    "stdout": print_stats.get("stdout", ""),
                    "exit": print_stats.get("exit", 0),
                }
            ]
        },
    )
    saved: list[dict[str, str]] = []

    def uses(
        step: Mapping[str, Any], given: dict[str, str]
    ) -> tuple[str, dict[str, str]]:
        if not step["uses"].startswith("actions/cache/save@"):
            raise ValueError(
                f"the ccache action saves with {step['uses']}, which the fixture doesn't answer"
            )
        saved.append({"key": given["key"], "path": given["path"]})
        return "success", {}

    taken = run_composite(
        action,
        inputs={"name": fixture["build"], "save": "true"},
        github={"sha": fixture["sha"], "ref": case.get("ref", "refs/heads/main")},
        workspace=workspace,
        temp=temp,
        uses=uses,
        env={},
        path=stubs.env(),
    )
    failures = _failed_scripts(where, taken)
    evicted = any(call[:1] == ["--evict-older-than"] for call in stubs.calls("ccache"))
    expected_saves = (
        [{"key": f"ccache-{fixture['build']}-{fixture['sha']}", "path": ".ccache"}]
        if case["saves"]
        else []
    )
    got = {"saves": saved, "evicts": evicted}
    expected = {"saves": expected_saves, "evicts": case["saves"]}
    if got != expected:
        failures.append(f"{where}: {got}, rather than {expected}")
    return failures
