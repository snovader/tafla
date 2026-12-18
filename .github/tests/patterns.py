"""The patterns that tafla's workflows match paths and names with.

Two dialects: dorny/paths-filter's globs, which picomatch matches with
`dot: true`, and GitHub's filter patterns, such as a `workflow_run` trigger's
workflow names. Each supports what the workflows use, and rejects any other
syntax rather than matching it differently from GitHub.
"""

from __future__ import annotations

import re


class PatternError(Exception):
    """A pattern that doesn't parse, or that uses syntax this doesn't support."""


def path_filter_regex(pattern: str) -> re.Pattern[str]:
    """A paths-filter glob as a regular expression: `*` matches within a path
    segment, `**` as a whole segment matches any number of segments, and
    files whose names start with a dot match too."""
    if re.search(r"[?\[\]{}!+@()\\]", pattern):
        raise PatternError(
            f"{pattern!r} uses glob syntax that the harness doesn't support"
        )

    segments = pattern.split("/")
    parts = []
    for index, segment in enumerate(segments):
        last = index == len(segments) - 1
        if segment == "**":
            parts.append(".*" if last else "(?:[^/]*/)*")
            continue
        if "**" in segment:
            raise PatternError(f"{pattern!r} uses ** inside a segment")
        text = "[^/]*".join(re.escape(piece) for piece in segment.split("*"))
        parts.append(text if last else text + "/")
    return re.compile("".join(parts) + r"\Z")


def matches_path_filter(patterns: list[str], path: str) -> bool:
    return any(path_filter_regex(pattern).match(path) for pattern in patterns)


def filter_pattern_regex(pattern: str) -> re.Pattern[str]:
    """A GitHub filter pattern as a regular expression. `*` matches any
    characters but `/`, `**` any characters, `?` and `+` repeat the preceding
    character zero or one, and one or more times, and `\\` escapes the next
    character. A `+` or `?` with nothing to repeat, such as the second of
    `C++`, doesn't parse, as GitHub then fails the workflow at startup."""
    if pattern.startswith("!"):
        raise PatternError(f"{pattern!r} negates, which the harness doesn't support")

    parts: list[str] = []
    repeatable = False
    index = 0
    while index < len(pattern):
        character = pattern[index]
        if character == "\\":
            if index + 1 == len(pattern):
                raise PatternError(f"{pattern!r} ends with an escape")
            parts.append(re.escape(pattern[index + 1]))
            repeatable = True
            index += 2
            continue
        if character in "?+":
            if not repeatable:
                raise PatternError(
                    f"{pattern!r} has {character!r} with nothing to repeat"
                )
            parts.append(character)
            repeatable = False
        elif character == "*":
            if pattern.startswith("**", index):
                parts.append(".*")
                index += 1
            else:
                parts.append("[^/]*")
            repeatable = False
        elif character in "[]":
            raise PatternError(
                f"{pattern!r} uses a character class, which the harness doesn't support"
            )
        else:
            parts.append(re.escape(character))
            repeatable = True
        index += 1
    return re.compile("".join(parts) + r"\Z")
