#!/usr/bin/env python3
"""Deletes the repository's caches that no run will restore.

Those are the caches of pull requests that GitHub reports closed or merged,
and on main, all but the newest generation of each cache that a run saves
anew under a commit's or a file's hash: C++'s ccache and fetched
dependencies, and CodeQL's overlay databases and dependencies. The other
workflows save caches only on main, under keys that this leaves alone.

A pull request whose state the API doesn't report keeps its caches, with a
warning. Deletions that fail after the retries are errors, and fail the run
once the rest are done. With --report-only, it lists what it would delete,
and deletes nothing.

Runs with the standard library of the runner's Python 3.12 or later. The
tests beside it run it against fixtures, through a stub of the API.
"""

from __future__ import annotations

import argparse
import http.client
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from collections import defaultdict
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from datetime import UTC, datetime

API_VERSION = "2022-11-28"
MAIN = "refs/heads/main"
PER_PAGE = 100

# A request that fails with one of these, or without a response, is tried
# again, at most ATTEMPTS times in all, after waits that double from
# FIRST_WAIT seconds
TRANSIENT_STATUSES = frozenset({429, 500, 502, 503, 504})
ATTEMPTS = 4
FIRST_WAIT = 2.0

PULL_REQUEST_REF = re.compile(r"^refs/pull/([0-9]+)/")

# The caches that a run on main saves anew under a commit's or a file's hash,
# and restores from the newest whose key starts with the rest, by family.
# Each pattern's group is that rest. A key that starts with a family's prefix
# but matches none of its patterns is kept, with a notice.
GENERATIONS: dict[str, tuple[str, tuple[re.Pattern[str], ...]]] = {
    # .github/actions/ccache: the build's name and the commit
    "ccache": ("ccache-", (re.compile(r"^(?P<group>ccache-.+)-[0-9a-f]{40}$"),)),
    # .github/actions/fetchcontent: the OS and the hash of the CMake files
    "fetchcontent": (
        "fetchcontent-",
        (re.compile(r"^(?P<group>fetchcontent-.+)-[0-9a-f]{64}$"),),
    ),
    # CodeQL's default setup: an overlay base database for each language and
    # CLI version, saved under the commit, the run's ID and its attempt, and
    # dependencies under the hash of the language's dependency files
    "codeql": (
        "codeql-",
        (
            re.compile(
                r"^(?P<group>codeql-overlay-base-database-.+)-[0-9a-f]{40}-[0-9]+-[0-9]+$"
            ),
            re.compile(r"^(?P<group>codeql-dependencies-.+)-[0-9a-f]{64}$"),
        ),
    ),
}


class ApiError(Exception):
    """A request that failed after its retries, or a response out of shape."""


@dataclass(frozen=True)
class Cache:
    id: int
    key: str
    ref: str
    version: str
    size: int
    created_at: datetime

    @classmethod
    def from_api(cls, entry: dict) -> Cache:
        return cls(
            id=entry["id"],
            key=entry["key"],
            ref=entry["ref"],
            version=entry["version"],
            size=entry["size_in_bytes"],
            created_at=parse_time(entry["created_at"]),
        )

    def describe(self) -> str:
        return f"{self.id} ({mebibytes(self.size)}, {self.ref}, {self.key})"


@dataclass(frozen=True)
class Deletion:
    cache: Cache
    reason: str


@dataclass
class Plan:
    """What to delete, and what to keep despite matching a rule."""

    deletions: list[Deletion] = field(default_factory=list)
    # Pull requests whose state isn't known, with their state and caches
    unknown: dict[int, tuple[str, list[Cache]]] = field(default_factory=dict)
    # Keys in a family of GENERATIONS that none of its patterns match
    unrecognized: list[Cache] = field(default_factory=list)


@dataclass
class Response:
    status: int
    body: object
    # The transient failures before this response, such as "HTTP 502"
    retried: list[str] = field(default_factory=list)


Transport = Callable[[str, str], tuple[int, bytes]]


class GitHub:
    """The REST API's requests that pruning makes, retried within a bound.

    The transport sends one request and returns its status and body, or
    raises OSError without a response. Tests pass a stub of it.
    """

    def __init__(
        self,
        repository: str,
        transport: Transport,
        sleep: Callable[[float], None] = time.sleep,
    ) -> None:
        self._repository = repository
        self._transport = transport
        self._sleep = sleep

    def request(self, method: str, path: str) -> Response:
        """Sends a request, retrying transient failures.

        Returns the first response that isn't transient, or the last one.
        Raises ApiError if the last attempt has no response.
        """
        retried: list[str] = []
        wait = FIRST_WAIT

        for attempt in range(1, ATTEMPTS + 1):
            try:
                status, body = self._transport(
                    method, f"/repos/{self._repository}{path}"
                )
            except OSError as error:
                failure = f"{type(error).__name__}: {error}"
                if attempt == ATTEMPTS:
                    raise ApiError(
                        f"{method} {path}: {', '.join([*retried, failure])}"
                    ) from error
            else:
                if status not in TRANSIENT_STATUSES or attempt == ATTEMPTS:
                    return Response(status, decode(body), retried)
                failure = f"HTTP {status}"

            retried.append(failure)
            self._sleep(wait)
            wait *= 2

        raise AssertionError("unreachable")

    def list_caches(self) -> tuple[list[Cache], int]:
        """Lists every cache, and the total that the API reports.

        Pages in order of creation, so that a cache saved meanwhile joins the
        last page rather than shifting the others. A cache that the list shows
        twice counts once.
        """
        caches: dict[int, Cache] = {}
        total = 0
        page = 1

        while True:
            response = self.request(
                "GET",
                f"/actions/caches?per_page={PER_PAGE}&page={page}"
                "&sort=created_at&direction=asc",
            )
            if response.status != 200 or not isinstance(response.body, dict):
                raise ApiError(
                    f"Listing page {page} of the caches: HTTP {response.status}"
                )

            entries = response.body["actions_caches"]
            total = response.body["total_count"]
            new = [entry for entry in entries if entry["id"] not in caches]
            for entry in new:
                caches[entry["id"]] = Cache.from_api(entry)

            if len(entries) < PER_PAGE or not new:
                return list(caches.values()), total
            page += 1

    def pull_request_state(self, number: int) -> str:
        """Returns OPEN, CLOSED or MERGED, or why the state isn't known."""
        try:
            response = self.request("GET", f"/pulls/{number}")
        except ApiError as error:
            return f"unknown ({error})"

        body = response.body
        if response.status == 404:
            return "unknown (no such pull request, HTTP 404)"
        if response.status != 200 or not isinstance(body, dict):
            return f"unknown (HTTP {response.status})"

        state = body.get("state")
        if state == "open":
            return "OPEN"
        if state == "closed":
            return "MERGED" if body.get("merged_at") else "CLOSED"
        return f"unknown (state {state!r})"

    def delete_cache(self, cache: Cache) -> tuple[str, str]:
        """Deletes a cache: returns deleted, gone or failed, and the detail."""
        try:
            response = self.request("DELETE", f"/actions/caches/{cache.id}")
        except ApiError as error:
            return "failed", str(error)

        after = f" after {', '.join(response.retried)}" if response.retried else ""
        if response.status in (200, 204):
            return "deleted", after.strip()
        if response.status == 404:
            # Evicted or deleted meanwhile, or by an attempt whose response
            # was lost
            return "gone", f"HTTP 404{after}"
        return "failed", f"HTTP {response.status}{after}"


def plan(caches: Iterable[Cache], states: dict[int, str]) -> Plan:
    """Chooses the caches to delete, given the pull requests' states."""
    result = Plan()
    generations: dict[tuple[str, str, str, str], list[Cache]] = defaultdict(list)

    for cache in caches:
        number = pull_request_number(cache.ref)
        if number is not None:
            state = states[number]
            if state in ("CLOSED", "MERGED"):
                reason = f"pull request #{number} is {state.lower()}"
                result.deletions.append(Deletion(cache, reason))
            elif state != "OPEN":
                result.unknown.setdefault(number, (state, []))[1].append(cache)
        elif cache.ref == MAIN:
            generation = generation_of(cache.key)
            if generation is None:
                continue
            family, group = generation
            if group is None:
                result.unrecognized.append(cache)
            else:
                generations[family, group, cache.ref, cache.version].append(cache)

    for (family, _group, _ref, _version), group_caches in generations.items():
        group_caches.sort(key=lambda cache: (cache.created_at, cache.id))
        newest = group_caches[-1]
        created = format_time(newest.created_at)
        reason = f"{family}: superseded by {newest.id}, created {created}"
        result.deletions.extend(Deletion(cache, reason) for cache in group_caches[:-1])

    result.deletions.sort(
        key=lambda deletion: (deletion.cache.created_at, deletion.cache.id)
    )
    return result


def generation_of(key: str) -> tuple[str, str | None] | None:
    """Returns a key's family and group, None as the group if no pattern
    matches it, or None if it's in no family."""
    for family, (prefix, patterns) in GENERATIONS.items():
        if key.startswith(prefix):
            for pattern in patterns:
                match = pattern.match(key)
                if match:
                    return family, match["group"]
            return family, None
    return None


def pull_request_number(ref: str) -> int | None:
    match = PULL_REQUEST_REF.match(ref)
    return int(match[1]) if match else None


def prune(api: GitHub, report_only: bool, out: Callable[[str], None] = print) -> int:
    """Lists, chooses and deletes, and reports each step. Returns the exit
    status: 1 if a deletion failed."""
    caches, total = api.list_caches()
    out(f"Listed {len(caches)} caches of {size_of(caches)}")
    if total != len(caches):
        out(f"The API reported {total} caches, which changed while it listed them")

    numbers = {pull_request_number(cache.ref) for cache in caches} - {None}
    states = {number: api.pull_request_state(number) for number in sorted(numbers)}
    for number, state in states.items():
        out(f"Pull request #{number}: {state}")

    decided = plan(caches, states)
    report_kept(decided, out)

    if report_only:
        for deletion in decided.deletions:
            out(f"Would delete {deletion.cache.describe()}: {deletion.reason}")
        selected = [deletion.cache for deletion in decided.deletions]
        write_summary([("Would delete", selected), *kept_rows(decided)], out)
        return 0

    outcomes = delete_all(api, decided.deletions, out)
    rows = [
        ("Deleted", outcomes["deleted"]),
        ("Gone already", outcomes["gone"]),
        ("Failed", outcomes["failed"]),
        *kept_rows(decided),
    ]
    write_summary(rows, out)
    return 1 if outcomes["failed"] else 0


def delete_all(
    api: GitHub, deletions: list[Deletion], out: Callable[[str], None]
) -> dict[str, list[Cache]]:
    """Deletes each cache, and reports the outcome: deleted, gone already,
    or failed."""
    outcomes: dict[str, list[Cache]] = {"deleted": [], "gone": [], "failed": []}

    for deletion in deletions:
        cache = deletion.cache
        outcome, detail = api.delete_cache(cache)
        outcomes[outcome].append(cache)

        suffix = f" ({detail})" if detail else ""
        if outcome == "deleted":
            out(f"Deleted {cache.describe()}: {deletion.reason}{suffix}")
        elif outcome == "gone":
            out(f"Gone already {cache.describe()}: {deletion.reason}{suffix}")
        else:
            out(f"::error::Couldn't delete {cache.describe()}: {detail}")

    return outcomes


def report_kept(decided: Plan, out: Callable[[str], None]) -> None:
    for number, (state, caches) in decided.unknown.items():
        ids = ", ".join(str(cache.id) for cache in caches)
        out(
            f"::warning::Keeping the {len(caches)} caches ({size_of(caches)}) of "
            f"pull request #{number}, whose state is {state}: {ids}"
        )

    if decided.unrecognized:
        keys = "; ".join(cache.key for cache in decided.unrecognized)
        out(
            f"::notice::Keeping {len(decided.unrecognized)} caches on main whose "
            f"keys have no known shape: {keys}"
        )


def kept_rows(decided: Plan) -> list[tuple[str, list[Cache]]]:
    unknown = [cache for _state, caches in decided.unknown.values() for cache in caches]
    return [
        ("Kept: pull request's state unknown", unknown),
        ("Kept: key of no known shape", decided.unrecognized),
    ]


def write_summary(
    rows: list[tuple[str, list[Cache]]], out: Callable[[str], None]
) -> None:
    """Writes a table of the caches and their size by outcome, to the output
    and the job's summary."""
    lines = [
        "| Caches | Count | Size |",
        "| --- | ---: | ---: |",
        *(f"| {label} | {len(caches)} | {size_of(caches)} |" for label, caches in rows),
    ]
    for line in lines:
        out(line)

    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as summary:
            summary.write("\n".join(lines) + "\n")


def parse_time(text: str) -> datetime:
    """Parses the API's times, whose fractions of a second have up to nine
    digits, which datetime keeps to six."""
    match = re.fullmatch(
        r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.(\d+))?(Z|[+-]\d\d:\d\d)", text
    )
    if not match:
        raise ApiError(f"A cache's time {text!r} isn't in ISO 8601")
    seconds, fraction, zone = match.groups()
    micro = (fraction or "").ljust(6, "0")[:6]
    zone = "+00:00" if zone == "Z" else zone
    return datetime.fromisoformat(f"{seconds}.{micro}{zone}").astimezone(UTC)


def format_time(moment: datetime) -> str:
    return moment.strftime("%Y-%m-%dT%H:%M:%SZ")


def mebibytes(size: int) -> str:
    return f"{size / 2**20:.2f} MiB"


def size_of(caches: Iterable[Cache]) -> str:
    return mebibytes(sum(cache.size for cache in caches))


def decode(body: bytes) -> object:
    if not body:
        return None
    try:
        return json.loads(body)
    except ValueError:
        return None


def urllib_transport(api_url: str, token: str) -> Transport:
    def send(method: str, path: str) -> tuple[int, bytes]:
        request = urllib.request.Request(
            api_url + path,
            method=method,
            headers={
                "Accept": "application/vnd.github+json",
                "Authorization": f"Bearer {token}",
                "X-GitHub-Api-Version": API_VERSION,
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return response.status, response.read()
        except urllib.error.HTTPError as error:
            return error.code, error.read()
        except http.client.HTTPException as error:
            # A response cut short, which counts as none
            raise OSError(f"{type(error).__name__}: {error}") from error

    return send


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--report-only",
        action="store_true",
        help="list what it would delete, and delete nothing",
    )
    arguments = parser.parse_args()

    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    repository = os.environ.get("GH_REPO") or os.environ.get("GITHUB_REPOSITORY")
    if not token or not repository:
        parser.error("set GH_TOKEN and GH_REPO, or GITHUB_TOKEN and GITHUB_REPOSITORY")
    api_url = os.environ.get("GITHUB_API_URL", "https://api.github.com")

    transport = urllib_transport(api_url, token)
    if arguments.report_only:
        transport = read_only(transport)

    try:
        return prune(GitHub(repository, transport), arguments.report_only)
    except ApiError as error:
        print(f"::error::{error}; deleted nothing")
        return 1


def read_only(transport: Transport) -> Transport:
    """Refuses every request but a GET, so that a report can't delete."""

    def send(method: str, path: str) -> tuple[int, bytes]:
        if method != "GET":
            raise AssertionError(f"A report sent {method} {path}")
        return transport(method, path)

    return send


if __name__ == "__main__":
    sys.exit(main())
