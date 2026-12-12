"""Writes and reads the cases of ``conformance/generated``: values of the
messages and the struct of ``schemas/shapes.tafla``, whose bytes the generated
TypeScript wrote. See ``conformance/generated/README.md`` at the root of the
repository for the format of their descriptions in ``shapes.json``."""

import json
import unittest
from collections.abc import Buffer
from typing import Any

from tests.generated.expectations import assert_same_fields
from tests.generated.messages import MESSAGES, REFLECTION
from tests.generated.shapes import shapes
from tests.generated.shapes.shapes import Priority, Sample, State, Step, Task
from tests.tables import Description
from tests.test_conformance import CONFORMANCE

GENERATED = CONFORMANCE / "generated"

CASES: list[Description] = json.loads(
    (GENERATED / "shapes.json").read_text(encoding="utf-8")
)["cases"]

# The messages of shapes.tafla, by name
_MESSAGES = {
    message.reader.__name__: message
    for message in MESSAGES
    if message.reader.__module__ == shapes.__name__
}


def read_bytes(file: str) -> bytes:
    return (GENERATED / file).read_bytes()


def values_of(case: Description) -> Any:
    """Returns a case's fields as the generated code takes them, a struct as
    itself"""
    kind = case["type"]
    owner = Sample if kind == "Sample" else _MESSAGES[kind].fields_type

    return REFLECTION.from_json(owner, case["fields"])


def serialize(kind: str, values: Any) -> Buffer:
    """Writes the values of a message or struct with the generated code"""
    if kind == "Sample":
        return values.serialize()

    return _MESSAGES[kind].serialize(values)


def read(kind: str, data: Buffer) -> object:
    """Reads every field of a message or struct with the generated code"""
    if kind == "Sample":
        return Sample.read(data)

    return _MESSAGES[kind].read(data)


def describe(kind: str, values: Any) -> list[Description]:
    """Describes the fields of a message or struct's values, to compare them
    with their floats by their bits"""
    if kind == "Sample":
        return REFLECTION.describe_struct(Sample, values)

    return REFLECTION.describe(_MESSAGES[kind].fields_type, values)


class TestShapesCases(unittest.TestCase):
    def test_writes_the_bytes_of_every_case(self) -> None:
        for case in CASES:
            with self.subTest(case["name"]):
                serialized = serialize(case["type"], values_of(case))

                self.assertEqual(bytes(serialized), read_bytes(case["file"]))

    def test_reads_the_values_of_every_case(self) -> None:
        for case in CASES:
            with self.subTest(case["name"]):
                kind = case["type"]
                values = read(kind, read_bytes(case["file"]))

                assert_same_fields(
                    self, describe(kind, values), describe(kind, values_of(case))
                )

    def test_finds_cases_of_every_message_and_the_struct(self) -> None:
        kinds = {case["type"] for case in CASES}

        self.assertEqual(kinds, {"Point", "Document", "ItemList", "Sample", "Task"})

    def test_writes_the_task_of_named_values_from_its_enums_members(self) -> None:
        """The case ``task`` holds integers that the schema names, which the
        members of the generated enums are"""
        serialized = Task.serialize(
            priority=Priority.LOW,
            history=[State.WAITING, State.RUNNING, State.FAILED],
            step=Step(State.DONE, Priority.HIGH, 0xFFFF_FFFF),
            name="task",
        )

        self.assertEqual(bytes(serialized), read_bytes("shapes/task.bin"))


if __name__ == "__main__":
    unittest.main()
