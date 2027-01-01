"""Writes the bytes of a wheel's members to the standard output.

    python scripts/wheel_member.py <wheel> <pattern>

The pattern is fnmatch's, whose * also matches a /. It fails if no member
matches. The scripts and the release read wheels with it rather than with
unzip, which the bash of GitHub's Windows runners doesn't have.
"""

import sys
import zipfile
from fnmatch import fnmatchcase


def main(arguments: list[str]) -> int:
    if len(arguments) != 2:
        print("usage: wheel_member.py <wheel> <pattern>", file=sys.stderr)
        return 2
    path, pattern = arguments

    with zipfile.ZipFile(path) as wheel:
        names = [name for name in wheel.namelist() if fnmatchcase(name, pattern)]
        for name in names:
            sys.stdout.buffer.write(wheel.read(name))

    if not names:
        print(f"{path} has no member that matches {pattern}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
