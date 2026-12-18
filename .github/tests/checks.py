"""The registry of checks. A check takes the repository and the fixtures, and
returns a message for each way in which the workflows fail it."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from harness import Repository

Check = Callable[[Repository, dict[str, Any]], list[str]]

CHECKS: dict[str, Check] = {}


def check(name: str) -> Callable[[Check], Check]:
    def register(function: Check) -> Check:
        if name in CHECKS:
            raise ValueError(f"two checks named {name}")
        CHECKS[name] = function
        return function

    return register
