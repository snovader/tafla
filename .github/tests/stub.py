"""A stub command, which logs its arguments and answers from rules.

    python3 stub.py <command> <rules.json> [<argument>...]

Appends {"command", "args"} to the file that STUB_LOG names, then prints the
stdout of the first rule whose `args` prefix the arguments match, `*`
matching any one, and exits with its `exit`, 0 by default. Without a matching
rule it prints nothing and exits 0.
"""

import json
import os
import sys


def matches(prefix: list[str], arguments: list[str]) -> bool:
    if len(prefix) > len(arguments):
        return False
    return all(
        expected in ("*", actual)
        for expected, actual in zip(prefix, arguments, strict=False)
    )


def main() -> int:
    command, rules_path, *arguments = sys.argv[1:]
    with open(os.environ["STUB_LOG"], "a") as log:
        log.write(json.dumps({"command": command, "args": arguments}) + "\n")

    with open(rules_path) as file:
        rules = json.load(file)
    for rule in rules:
        if matches(rule.get("args", []), arguments):
            sys.stdout.write(rule.get("stdout", ""))
            sys.stderr.write(rule.get("stderr", ""))
            return int(rule.get("exit", 0))
    return 0


if __name__ == "__main__":
    sys.exit(main())
