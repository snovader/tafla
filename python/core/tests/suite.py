"""The conformance suite's cases, and the cases of presence beside it, as
``conformance/README.md`` at the root of the repository describes them"""

import json
from dataclasses import dataclass
from pathlib import Path
from typing import Self

from tests.tables import Description

CONFORMANCE = Path(__file__).parents[3] / "conformance"


@dataclass(frozen=True)
class Suite:
    """The cases that a directory's ``cases.json`` describes, whose tables'
    files lie in the directory"""

    directory: Path
    cases: Description

    @classmethod
    def load(cls, directory: Path) -> Self:
        cases = json.loads((directory / "cases.json").read_text(encoding="utf-8"))
        return cls(directory, cases)

    def bytes_of(self, file: str) -> bytes:
        return (self.directory / file).read_bytes()

    def valid_table(self, name: str) -> Description:
        """The table of the valid case ``name``"""
        return next(
            case["table"] for case in self.cases["valid"] if case["name"] == name
        )


SUITES: dict[str, Suite] = {
    "conformance": Suite.load(CONFORMANCE),
    # The cases of absent fields, whose offsets must be 0, and of tables that
    # a later revision reads, whose `missing` counts the fields that it finds
    # missing from them, which lie apart from the suite's other cases
    "presence": Suite.load(CONFORMANCE / "presence"),
}
