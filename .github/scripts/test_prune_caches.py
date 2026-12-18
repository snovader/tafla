"""Runs prune_caches.py against fixtures, through a stub of GitHub's API.

No test reaches GitHub. Run with `python3 -m unittest discover -s .github/scripts`.

The snapshot is the repository's cache list at 14:58:13 UTC on 2026-12-18,
before a run of Prune selected 29 caches: 26 on main, and the 3 of pull
request #677, which had merged. The same 26 are what the shell script that
this replaced selected on main.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

from prune_caches import ApiError, GitHub, prune

SNAPSHOT = json.loads(
    (
        Path(__file__).parent / "fixtures" / "caches-2026-12-18T14-58-13Z.json"
    ).read_text()
)
SNAPSHOT_PULL_REQUEST = 677
SNAPSHOT_PULL_REQUEST_CACHES = {12362432377, 12362728218, 12363215622}
SNAPSHOT_MAIN_DELETIONS = {
    12356070311, 12357393224, 12357423212, 12357425327, 12357454693,
    12357506002, 12357563803, 12357602319, 12357606398, 12357637543,
    12357713620, 12357725299, 12357780370, 12361783860, 12361789727,
    12361797922, 12361819447, 12361830063, 12361831866, 12363055292,
    12363073804, 12363074656, 12363139600, 12363158381, 12363176387,
    12363186826,
}  # fmt: skip

OPEN = (200, {"state": "open", "merged_at": None})
CLOSED = (200, {"state": "closed", "merged_at": None})
MERGED = (200, {"state": "closed", "merged_at": "2026-12-18T14:58:00Z"})
NOT_FOUND = (404, {"message": "Not Found"})
BAD_GATEWAY = (502, None)
NO_CONTENT = (204, None)
NO_RESPONSE = ConnectionResetError("Connection reset by peer")

COMMIT = "a" * 40
HASH = "b" * 64


def entry(
    id: int,
    key: str,
    ref: str = "refs/heads/main",
    version: str = "v1",
    size: int = 2**20,
    created_at: str = "2026-12-18T00:00:00Z",
) -> dict:
    return {
        "id": id,
        "key": key,
        "ref": ref,
        "version": version,
        "size_in_bytes": size,
        "created_at": created_at,
    }


def minute(n: int) -> str:
    return f"2026-12-18T{n // 60:02}:{n % 60:02}:00.123456789Z"


class StubApi:
    """Answers the requests that pruning makes from fixtures, and records them.

    `pages` are the cache list's pages, in order. `pulls` and `deletes` map a
    pull request's number or a cache's ID to the answers to its successive
    requests, each a status and body, or an exception to raise; the last
    answer repeats. A deletion without answers succeeds.
    """

    def __init__(
        self,
        pages: list[list[dict]],
        pulls: dict[int, list] | None = None,
        deletes: dict[int, list] | None = None,
        total: int | None = None,
    ) -> None:
        self.pages = pages
        self.pulls = pulls or {}
        self.deletes = deletes or {}
        self.total = total if total is not None else sum(len(page) for page in pages)
        self.requests: list[tuple[str, str]] = []

    @classmethod
    def listing(cls, entries: list[dict], **options: object) -> StubApi:
        pages = [entries[i : i + 100] for i in range(0, len(entries), 100)] or [[]]
        return cls(pages, **options)

    def __call__(self, method: str, path: str) -> tuple[int, bytes]:
        self.requests.append((method, path))
        prefix = "/repos/owner/name"
        assert path.startswith(prefix), path
        path = path.removeprefix(prefix)

        if method == "GET" and path.startswith("/actions/caches?"):
            page = int(path.split("&page=")[1].split("&")[0])
            assert "sort=created_at&direction=asc" in path
            entries = self.pages[page - 1] if page <= len(self.pages) else []
            return 200, json.dumps(
                {"total_count": self.total, "actions_caches": entries}
            ).encode()
        if method == "GET" and path.startswith("/pulls/"):
            return self.answer(self.pulls, int(path.split("/")[2]), OPEN)
        if method == "DELETE" and path.startswith("/actions/caches/"):
            return self.answer(self.deletes, int(path.split("/")[3]), NO_CONTENT)
        raise AssertionError(f"Unexpected request {method} {path}")

    def answer(
        self, answers: dict[int, list], subject: int, default: tuple
    ) -> tuple[int, bytes]:
        sequence = answers.get(subject, [default])
        made = sum(1 for _method, path in self.requests if path.endswith(f"/{subject}"))
        answer = sequence[min(made, len(sequence)) - 1]
        if isinstance(answer, BaseException):
            raise answer
        status, body = answer
        return status, b"" if body is None else json.dumps(body).encode()

    def deleted(self) -> set[int]:
        return {
            int(path.rsplit("/", 1)[1])
            for method, path in self.requests
            if method == "DELETE"
        }


def run(stub: StubApi, report_only: bool) -> tuple[int, list[str], list[float]]:
    lines: list[str] = []
    waits: list[float] = []
    api = GitHub("owner/name", stub, sleep=waits.append)
    status = prune(api, report_only, out=lines.append)
    return status, lines, waits


def selected(lines: list[str]) -> set[int]:
    """The IDs of the caches that a report would delete."""
    return {int(line.split()[2]) for line in lines if line.startswith("Would delete ")}


def lines_starting(lines: list[str], prefix: str) -> list[str]:
    return [line for line in lines if line.startswith(prefix)]


class PullRequestStates(unittest.TestCase):
    """Deletes a pull request's caches only when it's closed or merged."""

    def report(self, *answers: object) -> tuple[set[int], list[str]]:
        stub = StubApi.listing(SNAPSHOT, pulls={SNAPSHOT_PULL_REQUEST: list(answers)})
        status, lines, _waits = run(stub, report_only=True)
        self.assertEqual(status, 0)
        self.assertEqual(stub.deleted(), set())
        return selected(lines), lines

    def assert_kept(self, *answers: object, state: str) -> None:
        ids, lines = self.report(*answers)
        self.assertEqual(ids, SNAPSHOT_MAIN_DELETIONS)
        warnings = lines_starting(lines, "::warning::")
        self.assertEqual(len(warnings), 1)
        self.assertIn(
            f"pull request #{SNAPSHOT_PULL_REQUEST}, whose state is {state}",
            warnings[0],
        )
        for id in SNAPSHOT_PULL_REQUEST_CACHES:
            self.assertIn(str(id), warnings[0])

    def test_open_keeps_its_caches(self) -> None:
        ids, lines = self.report(OPEN)
        self.assertEqual(ids, SNAPSHOT_MAIN_DELETIONS)
        self.assertEqual(lines_starting(lines, "::warning::"), [])

    def test_closed_deletes_its_caches(self) -> None:
        ids, lines = self.report(CLOSED)
        self.assertEqual(ids, SNAPSHOT_MAIN_DELETIONS | SNAPSHOT_PULL_REQUEST_CACHES)
        reasons = [line for line in lines if "pull request #677 is closed" in line]
        self.assertEqual(len(reasons), 3)

    def test_merged_deletes_its_caches(self) -> None:
        ids, lines = self.report(MERGED)
        self.assertEqual(ids, SNAPSHOT_MAIN_DELETIONS | SNAPSHOT_PULL_REQUEST_CACHES)
        reasons = [line for line in lines if "pull request #677 is merged" in line]
        self.assertEqual(len(reasons), 3)

    def test_missing_keeps_its_caches(self) -> None:
        self.assert_kept(NOT_FOUND, state="unknown (no such pull request, HTTP 404)")

    def test_api_error_keeps_its_caches(self) -> None:
        self.assert_kept(BAD_GATEWAY, state="unknown (HTTP 502)")

    def test_unauthorized_keeps_its_caches(self) -> None:
        self.assert_kept(
            (403, {"message": "Resource not accessible"}), state="unknown (HTTP 403)"
        )

    def test_no_response_keeps_its_caches(self) -> None:
        self.assert_kept(
            NO_RESPONSE, state="unknown (GET /pulls/677: ConnectionResetError"
        )

    def test_unexpected_body_keeps_its_caches(self) -> None:
        self.assert_kept((200, {"message": "?"}), state="unknown (state None)")
        self.assert_kept((200, None), state="unknown (HTTP 200)")

    def test_transient_error_retries_the_lookup(self) -> None:
        stub = StubApi.listing(
            SNAPSHOT, pulls={SNAPSHOT_PULL_REQUEST: [BAD_GATEWAY, NO_RESPONSE, MERGED]}
        )
        status, lines, waits = run(stub, report_only=True)
        self.assertEqual(status, 0)
        self.assertEqual(
            selected(lines), SNAPSHOT_MAIN_DELETIONS | SNAPSHOT_PULL_REQUEST_CACHES
        )
        self.assertEqual(waits, [2.0, 4.0])

    def test_retries_are_bounded(self) -> None:
        stub = StubApi.listing(SNAPSHOT, pulls={SNAPSHOT_PULL_REQUEST: [BAD_GATEWAY]})
        _status, _lines, waits = run(stub, report_only=True)
        lookups = [path for _method, path in stub.requests if "/pulls/" in path]
        self.assertEqual(len(lookups), 4)
        self.assertEqual(waits, [2.0, 4.0, 8.0])


class Generations(unittest.TestCase):
    """Keeps the newest of each family's group of keys, ref and version."""

    def report(self, entries: list[dict]) -> tuple[set[int], list[str]]:
        stub = StubApi.listing(entries)
        status, lines, _waits = run(stub, report_only=True)
        self.assertEqual(status, 0)
        self.assertEqual(stub.deleted(), set())
        return selected(lines), lines

    def test_keeps_the_newest_of_each_group(self) -> None:
        ids, lines = self.report(
            [
                entry(3, f"ccache-fuzz-{COMMIT}", created_at=minute(3)),
                entry(1, f"ccache-fuzz-{'1' * 40}", created_at=minute(1)),
                entry(2, f"ccache-fuzz-ssse3-{'2' * 40}", created_at=minute(2)),
                entry(4, f"ccache-fuzz-ssse3-{'4' * 40}", created_at=minute(4)),
                entry(5, f"fetchcontent-Linux-{HASH}", created_at=minute(5)),
                entry(6, f"fetchcontent-Linux-{'6' * 64}", created_at=minute(6)),
                entry(
                    7, f"codeql-dependencies-1-Linux-java-{HASH}", created_at=minute(7)
                ),
                entry(
                    8,
                    f"codeql-dependencies-1-Linux-java-{'8' * 64}",
                    created_at=minute(8),
                ),
            ]
        )
        self.assertEqual(ids, {1, 2, 5, 7})
        self.assertIn(
            "Would delete 1 (1.00 MiB, refs/heads/main, ccache-fuzz-111",
            lines_starting(lines, "Would delete 1 ")[0],
        )
        self.assertIn(
            "ccache: superseded by 3, created 2026-12-18T00:03:00Z",
            lines_starting(lines, "Would delete 1 ")[0],
        )

    def test_keeps_the_newest_of_each_cache_version(self) -> None:
        ids, _lines = self.report(
            [
                entry(
                    1,
                    f"ccache-benchmark-{'1' * 40}",
                    version="v1",
                    created_at=minute(1),
                ),
                entry(
                    2,
                    f"ccache-benchmark-{'2' * 40}",
                    version="v2",
                    created_at=minute(2),
                ),
            ]
        )
        self.assertEqual(ids, set())

        ids, _lines = self.report(
            [
                entry(
                    1,
                    f"ccache-benchmark-{'1' * 40}",
                    version="v1",
                    created_at=minute(1),
                ),
                entry(
                    2,
                    f"ccache-benchmark-{'2' * 40}",
                    version="v2",
                    created_at=minute(2),
                ),
                entry(
                    3,
                    f"ccache-benchmark-{'3' * 40}",
                    version="v1",
                    created_at=minute(3),
                ),
            ]
        )
        self.assertEqual(ids, {1})

    def test_overlay_databases_group_by_language_and_cli_version(self) -> None:
        def overlay(id: int, language: str, cli: str, commit: str, run: int) -> dict:
            database = f"codeql-overlay-base-database-2-c801913f1ee29663-{language}"
            key = f"{database}-{cli}-{commit}-{run}-1"
            return entry(id, key, created_at=minute(id))

        ids, _lines = self.report(
            [
                overlay(1, "javascript", "2.27.7", "1" * 40, 50304052154),
                overlay(2, "javascript", "2.27.7", "2" * 40, 50308503883),
                overlay(3, "javascript", "2.27.8", "3" * 40, 50318938686),
                overlay(4, "java", "2.27.7", "4" * 40, 50318938686),
            ]
        )
        self.assertEqual(ids, {1})

    def test_orders_by_creation_rather_than_id_or_listing(self) -> None:
        ids, _lines = self.report(
            [
                entry(
                    9,
                    f"ccache-benchmark-{'9' * 40}",
                    created_at="2026-12-18T00:00:01.25Z",
                ),
                entry(
                    1,
                    f"ccache-benchmark-{'1' * 40}",
                    created_at="2026-12-18T00:00:01.5Z",
                ),
                entry(
                    5,
                    f"ccache-benchmark-{'5' * 40}",
                    created_at="2026-12-18T00:00:01.123456789Z",
                ),
            ]
        )
        self.assertEqual(ids, {5, 9})

    def test_breaks_ties_by_id(self) -> None:
        ids, _lines = self.report(
            [
                entry(2, f"ccache-benchmark-{'2' * 40}", created_at=minute(1)),
                entry(1, f"ccache-benchmark-{'1' * 40}", created_at=minute(1)),
            ]
        )
        self.assertEqual(ids, {1})

    def test_keeps_keys_of_no_known_shape(self) -> None:
        ids, lines = self.report(
            [
                entry(1, "codeql-trap-cache-1-Linux-cpp-abc", created_at=minute(1)),
                entry(2, "codeql-trap-cache-1-Linux-cpp-abd", created_at=minute(2)),
                entry(3, "ccache-benchmark-", created_at=minute(3)),
                entry(4, "ccache-benchmark-", created_at=minute(4)),
            ]
        )
        self.assertEqual(ids, set())
        notices = lines_starting(lines, "::notice::")
        self.assertEqual(len(notices), 1)
        self.assertIn("Keeping 4 caches on main", notices[0])

    def test_leaves_other_families_and_refs_alone(self) -> None:
        ids, _lines = self.report(
            [
                entry(
                    1, f"v0-rust-benchmark-Linux-x64-{'1' * 8}", created_at=minute(1)
                ),
                entry(
                    2, f"v0-rust-benchmark-Linux-x64-{'2' * 8}", created_at=minute(2)
                ),
                entry(
                    3,
                    f"ccache-fuzz-{'3' * 40}",
                    ref="refs/heads/release",
                    created_at=minute(3),
                ),
                entry(
                    4,
                    f"ccache-fuzz-{'4' * 40}",
                    ref="refs/heads/release",
                    created_at=minute(4),
                ),
                entry(
                    5,
                    f"ccache-fuzz-{'5' * 40}",
                    ref="refs/tags/go/v1.0.0",
                    created_at=minute(5),
                ),
            ]
        )
        self.assertEqual(ids, set())

    def test_a_pull_requests_generations_go_with_it(self) -> None:
        ref = "refs/pull/12/merge"
        entries = [
            entry(1, f"ccache-fuzz-{'1' * 40}", ref=ref, created_at=minute(1)),
            entry(2, f"ccache-fuzz-{'2' * 40}", ref=ref, created_at=minute(2)),
        ]
        stub = StubApi.listing(entries, pulls={12: [OPEN]})
        _status, lines, _waits = run(stub, report_only=True)
        self.assertEqual(selected(lines), set())

        stub = StubApi.listing(entries, pulls={12: [CLOSED]})
        _status, lines, _waits = run(stub, report_only=True)
        self.assertEqual(selected(lines), {1, 2})


class Listing(unittest.TestCase):
    """Lists every cache, past 1,000, and deletes nothing if it can't."""

    def test_pages_past_a_thousand(self) -> None:
        entries = [
            entry(i, f"ccache-benchmark-{i:040x}", created_at=minute(i))
            for i in range(1, 1151)
        ]
        entries.append(
            entry(
                2000,
                "docker.io--tonistiigi--binfmt",
                ref="refs/pull/9/merge",
                created_at=minute(1200),
            )
        )
        stub = StubApi.listing(entries, pulls={9: [MERGED]})
        status, lines, _waits = run(stub, report_only=True)

        self.assertEqual(status, 0)
        self.assertEqual(selected(lines), set(range(1, 1150)) | {2000})
        pages = [path for _method, path in stub.requests if "/actions/caches?" in path]
        self.assertEqual(len(pages), 12)
        self.assertEqual(lines[0], "Listed 1151 caches of 1151.00 MiB")

    def test_counts_a_cache_listed_twice_once(self) -> None:
        # A cache saved while it lists them adds to the last page, and an
        # eviction shifts a later page's first entry back onto the page before
        first = [
            entry(i, f"ccache-benchmark-{i:040x}", created_at=minute(i))
            for i in range(1, 101)
        ]
        second = [
            first[-1],
            entry(101, f"ccache-benchmark-{101:040x}", created_at=minute(101)),
        ]
        stub = StubApi([first, second], total=102)
        status, lines, _waits = run(stub, report_only=True)

        self.assertEqual(status, 0)
        self.assertEqual(selected(lines), set(range(1, 101)))
        self.assertEqual(lines[0], "Listed 101 caches of 101.00 MiB")
        self.assertIn(
            "The API reported 102 caches, which changed while it listed them", lines
        )

    def test_a_late_write_after_the_listing_is_kept(self) -> None:
        # The newest listed generation is kept even if a run saves a newer
        # one after the listing: the next run deletes it then
        entries = [
            entry(1, f"ccache-benchmark-{'1' * 40}", created_at=minute(1)),
            entry(2, f"ccache-benchmark-{'2' * 40}", created_at=minute(2)),
        ]
        stub = StubApi.listing(entries, total=3)
        status, lines, _waits = run(stub, report_only=True)
        self.assertEqual(status, 0)
        self.assertEqual(selected(lines), {1})

    def test_a_failed_listing_deletes_nothing(self) -> None:
        first = [
            entry(i, f"ccache-benchmark-{i:040x}", created_at=minute(i))
            for i in range(1, 101)
        ]
        stub = StubApi([first])
        stub.pages.append([])
        original = stub.__call__

        def failing(method: str, path: str) -> tuple[int, bytes]:
            if "&page=2&" in path:
                stub.requests.append((method, path))
                return 500, b""
            return original(method, path)

        api = GitHub("owner/name", failing, sleep=lambda _seconds: None)
        with self.assertRaisesRegex(ApiError, "Listing page 2 of the caches: HTTP 500"):
            prune(api, report_only=False, out=lambda _line: None)
        self.assertEqual(stub.deleted(), set())
        self.assertEqual(sum("&page=2&" in path for _method, path in stub.requests), 4)


class Deleting(unittest.TestCase):
    """Reports each deletion, and tells a cache that's gone from a failure."""

    def run_deletions(self, deletes: dict[int, list]) -> tuple[int, list[str]]:
        entries = [
            entry(i, f"ccache-benchmark-{i:040x}", size=i * 2**20, created_at=minute(i))
            for i in range(1, 9)
        ]
        stub = StubApi.listing(entries, deletes=deletes)
        status, lines, _waits = run(stub, report_only=False)
        self.assertEqual(stub.deleted(), set(range(1, 8)))
        return status, lines

    def test_outcomes(self) -> None:
        status, lines = self.run_deletions(
            {
                2: [BAD_GATEWAY, NO_CONTENT],
                3: [NOT_FOUND],
                4: [BAD_GATEWAY, NOT_FOUND],
                5: [BAD_GATEWAY],
                6: [(403, {"message": "Resource not accessible by integration"})],
                7: [NO_RESPONSE],
            }
        )
        self.assertEqual(status, 1)

        deleted = lines_starting(lines, "Deleted ")
        self.assertEqual([line.split()[1] for line in deleted], ["1", "2"])
        self.assertEqual(
            deleted[0],
            f"Deleted 1 (1.00 MiB, refs/heads/main, ccache-benchmark-{1:040x}): "
            "ccache: superseded by 8, created 2026-12-18T00:08:00Z",
        )
        self.assertTrue(deleted[1].endswith("(after HTTP 502)"))

        gone = lines_starting(lines, "Gone already ")
        self.assertEqual([line.split()[2] for line in gone], ["3", "4"])
        self.assertTrue(gone[0].endswith("(HTTP 404)"))
        self.assertTrue(gone[1].endswith("(HTTP 404 after HTTP 502)"))

        errors = lines_starting(lines, "::error::")
        self.assertEqual([line.split()[2] for line in errors], ["5", "6", "7"])
        self.assertTrue(
            errors[0].endswith("HTTP 502 after HTTP 502, HTTP 502, HTTP 502")
        )
        self.assertTrue(errors[1].endswith("HTTP 403"))
        self.assertIn("ConnectionResetError", errors[2])

        self.assertIn("| Deleted | 2 | 3.00 MiB |", lines)
        self.assertIn("| Gone already | 2 | 7.00 MiB |", lines)
        self.assertIn("| Failed | 3 | 18.00 MiB |", lines)

    def test_succeeds_when_every_deletion_does(self) -> None:
        status, lines = self.run_deletions({3: [NOT_FOUND]})
        self.assertEqual(status, 0)
        self.assertIn("| Deleted | 6 | 25.00 MiB |", lines)

    def test_a_report_sends_no_deletion(self) -> None:
        # Every fixture above runs as a report through the stub, which records
        # a deletion; main() also refuses any request but a GET for a report
        from prune_caches import read_only

        sent: list[str] = []
        transport = read_only(lambda method, path: (sent.append(method), (204, b""))[1])
        with self.assertRaises(AssertionError):
            transport("DELETE", "/repos/owner/name/actions/caches/1")
        self.assertEqual(sent, [])


if __name__ == "__main__":
    unittest.main()
