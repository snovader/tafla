#!/usr/bin/env python3
"""Copies the builders that the harness compares into namespaces of their own.

Usage: setup.py <out> [main revision] [#212 revision] [before revision]

Writes <out>/<namespace>/*.hpp for each builder that isn't this branch's:
tafla_main (main's), tafla_212 (#212's), tafla_cp (this branch's builder
before it kept the builders moved into it, which copied every nested builder
into its parent's buffer when it was set), and two variants of this
branch's, which keep a builder moved in from another length than
`kKeepFrom`'s 1 KiB: tafla_k0, which keeps every one, and tafla_k128, which
keeps one of 128 bytes or more. The harness includes this branch's own
headers as `tafla`.
"""

import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
HEADERS = "cpp/include/tafla"
KEEP_FROM = "    static constexpr std::size_t kKeepFrom = 1024;"

def headers_at(revision):
    names = subprocess.run(
        ["git", "-C", str(ROOT), "ls-tree", "--name-only", f"{revision}:{HEADERS}"],
        check=True, capture_output=True, text=True,
    ).stdout.split()
    return {
        name: subprocess.run(
            ["git", "-C", str(ROOT), "show", f"{revision}:{HEADERS}/{name}"],
            check=True, capture_output=True, text=True,
        ).stdout
        for name in names
    }


def working_headers():
    return {path.name: path.read_text() for path in (ROOT / HEADERS).glob("*.hpp")}


def renamed(text, namespace):
    suffix = namespace.upper()
    text = re.sub(r"\bnamespace tafla\b", f"namespace {namespace}", text)
    text = re.sub(r"\btafla::", f"{namespace}::", text)
    text = re.sub(r"\bTAFLA_([A-Z0-9_]*_HPP)\b", rf"{suffix}_\1", text)
    return text


def keeping_from(headers, length):
    builder = headers["table_builder.hpp"]
    assert KEEP_FROM in builder
    builder = builder.replace(KEEP_FROM, KEEP_FROM.replace("1024", str(length)), 1)
    return {**headers, "table_builder.hpp": builder}


def write(out, namespace, headers):
    directory = out / namespace
    directory.mkdir(parents=True, exist_ok=True)
    for name, text in headers.items():
        (directory / name).write_text(renamed(text, namespace))


def main():
    out = pathlib.Path(sys.argv[1]).resolve()
    main_revision = sys.argv[2] if len(sys.argv) > 2 else "630f0016"
    rewrite_revision = sys.argv[3] if len(sys.argv) > 3 else "59d1c2d7"
    before_revision = sys.argv[4] if len(sys.argv) > 4 else "4b9b6976"

    write(out, "tafla_main", headers_at(main_revision))
    write(out, "tafla_212", headers_at(rewrite_revision))
    write(out, "tafla_cp", headers_at(before_revision))
    write(out, "tafla_k0", keeping_from(working_headers(), 0))
    write(out, "tafla_k128", keeping_from(working_headers(), 128))


if __name__ == "__main__":
    main()
