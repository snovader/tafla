"""Reads and rebuilds the tables of tafla's conformance suite, which the
TypeScript runtime writes. See ``conformance/README.md`` at the root of the
repository for the format of their descriptions in ``cases.json``."""

import json
import struct
import unittest
from pathlib import Path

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

SUITE: Description = json.loads(
    (CONFORMANCE / "cases.json").read_text(encoding="utf-8")
)
VALID_CASES: dict[str, Description] = {case["name"]: case for case in SUITE["valid"]}


def read_bytes(file: str) -> bytes:
    return (CONFORMANCE / file).read_bytes()


class TestConformance(unittest.TestCase):
    def test_reads_every_valid_table(self) -> None:
        for case in SUITE["valid"]:
            with self.subTest(case["name"]):
                table = case["table"]
                read = read_table(read_bytes(case["file"]), table)

                self.assertEqual(comparable_table(read), comparable_table(table))

    def test_rebuilds_every_valid_table_byte_for_byte(self) -> None:
        for case in SUITE["valid"]:
            with self.subTest(case["name"]):
                built = bytes(build_table(case["table"]).bytes())
                self.assertEqual(built, read_bytes(case["file"]))

    def test_reads_every_equivalent_table_as_its_valid_case(self) -> None:
        """Readers accept more than writers write, such as any byte other than
        0 as a true bool, so these bytes read the valid case's values"""
        for case in SUITE["equivalent"]:
            with self.subTest(case["name"]):
                table = VALID_CASES[case["case"]]["table"]
                read = read_table(read_bytes(case["file"]), table)

                self.assertEqual(comparable_table(read), comparable_table(table))

    def test_reads_invalid_tables_up_to_the_field_that_raises(self) -> None:
        for case in SUITE["invalid"]:
            with self.subTest(case["name"]):
                fields = VALID_CASES[case["case"]]["table"]["fields"]
                layout = VALID_CASES[case["case"]]["table"]["layout"]
                reader = DescriptionReader(read_bytes(case["file"]), layout)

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
        for case in SUITE["conversions"]:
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
        self.assertGreater(len(SUITE["valid"]), 0)
        self.assertGreater(len(SUITE["equivalent"]), 0)
        self.assertGreater(len(SUITE["invalid"]), 0)
        self.assertGreater(len(SUITE["conversions"]), 0)


if __name__ == "__main__":
    unittest.main()
