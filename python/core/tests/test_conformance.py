"""Reads and rebuilds the tables of tafla's conformance suite, which the
TypeScript runtime writes, and the cases of presence beside it. See
``conformance/README.md`` at the root of the repository for the format of
their descriptions in ``cases.json``."""

import json
import struct
import unittest
from dataclasses import dataclass
from pathlib import Path
from typing import Self

from tafla import DecodeError, TableBuilder, TableReader, TableWriter
from tests.tables import (
    FORMATS,
    Description,
    DescriptionReader,
    build_table,
    comparable_field,
    comparable_table,
    from_json,
    read_table,
)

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


class TestConformance(unittest.TestCase):
    def test_reads_every_valid_table(self) -> None:
        for name, suite in SUITES.items():
            for case in suite.cases["valid"]:
                with self.subTest(suite=name, case=case["name"]):
                    table = case["table"]
                    read = read_table(suite.bytes_of(case["file"]), table)

                    self.assertEqual(comparable_table(read), comparable_table(table))

    def test_rebuilds_every_valid_table_byte_for_byte(self) -> None:
        for name, suite in SUITES.items():
            for case in suite.cases["valid"]:
                with self.subTest(suite=name, case=case["name"]):
                    built = bytes(build_table(case["table"]).bytes())
                    self.assertEqual(built, suite.bytes_of(case["file"]))

    def test_reads_every_equivalent_table_as_its_valid_case(self) -> None:
        """Readers accept more than writers write, such as any byte other than
        0 as a true bool, so these bytes read the valid case's values"""
        for name, suite in SUITES.items():
            for case in suite.cases["equivalent"]:
                with self.subTest(suite=name, case=case["name"]):
                    table = suite.valid_table(case["case"])
                    read = read_table(suite.bytes_of(case["file"]), table)

                    self.assertEqual(comparable_table(read), comparable_table(table))

    def test_reads_invalid_tables_up_to_the_field_that_raises(self) -> None:
        for name, suite in SUITES.items():
            for case in suite.cases["invalid"]:
                with self.subTest(suite=name, case=case["name"]):
                    table = suite.valid_table(case["case"])
                    fields = table["fields"]
                    data = suite.bytes_of(case["file"])
                    reader = DescriptionReader(data, table["layout"])

                    for index in range(case["field"]):
                        read = reader.read_root_field(index, fields[index])
                        self.assertEqual(
                            comparable_field(read), comparable_field(fields[index])
                        )

                    with self.assertRaises(DecodeError):
                        reader.read_root_field(case["field"], fields[case["field"]])

    def test_writes_each_conversion_as_its_bytes_and_reads_them_as_the_value_rounded(
        self,
    ) -> None:
        """Each value, written with the setters of its type as a field and as
        an array's element, with TableBuilder and TableWriter, is written as
        the bytes that it rounds to, which read back as the value rounded"""
        for case in SUITES["conformance"].cases["conversions"]:
            with self.subTest(case["name"]):
                kind = case["type"]
                value = from_json(kind, case["value"])
                expected = bytes(case["bytes"])
                (rounded,) = struct.unpack(f"<{FORMATS[kind]}", expected)

                builder = TableBuilder(2)
                getattr(builder, f"set_{kind}")(value)
                getattr(builder, f"set_{kind}_array")([value])
                writer = TableWriter(2)
                getattr(writer, f"set_{kind}")(0, value)
                getattr(writer, f"set_{kind}_array")(1, [value])

                for data in [bytes(builder.bytes()), bytes(writer.bytes())]:
                    reader = TableReader(data)
                    scalar = reader.root_offset(0)
                    array = reader.root_offset(1)
                    # The array's element follows its uint32 count
                    element = array + 4
                    self.assertEqual(data[scalar : scalar + len(expected)], expected)
                    self.assertEqual(data[element:], expected)

                    read = [
                        getattr(reader, f"get_{kind}")(scalar),
                        *getattr(reader, f"get_{kind}_array")(array),
                    ]
                    self.assertEqual(
                        [struct.pack("<d", each) for each in read],
                        [struct.pack("<d", rounded)] * 2,
                    )

    def test_finds_valid_equivalent_and_invalid_cases_and_conversions(self) -> None:
        for name, suite in SUITES.items():
            with self.subTest(suite=name):
                self.assertGreater(len(suite.cases["valid"]), 0)
                self.assertGreater(len(suite.cases["invalid"]), 0)

        # The cases of presence have no equivalent tables or conversions
        conformance = SUITES["conformance"].cases
        self.assertGreater(len(conformance["equivalent"]), 0)
        self.assertGreater(len(conformance["conversions"]), 0)


if __name__ == "__main__":
    unittest.main()
