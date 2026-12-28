"""Reads and rebuilds the tables of tafla's conformance suite, which the
TypeScript runtime writes, and the cases of presence beside it. See
``conformance/README.md`` at the root of the repository for the format of
their descriptions in ``cases.json``."""

import struct
import unittest
from collections.abc import Callable, Iterator
from typing import Any

from tafla import (
    BuildError,
    DecodeError,
    StringVector,
    TableBuilder,
    TableReader,
    TableWriter,
)
from tests.rejections import build_to
from tests.suite import SUITES
from tests.tables import (
    FORMATS,
    Description,
    DescriptionReader,
    build_table,
    comparable_field,
    comparable_table,
    from_json,
    layout_of,
    read_table,
    to_json,
    write_table,
)

# The valid cases whose nested tables have another offset type than their
# parent's, which a TableWriter writes in place too
OTHER_OFFSET_TYPES = {
    "mixed-width-readings",
    "wide-items-in-narrow-table",
    "nested-table-widths",
}

# The valid cases with an aligned vector whose tables have no header, which
# a TableWriter writes with its aligned calls
ALIGNED_VECTORS = {
    "aligned-pages",
    "aligned-narrow-arrays",
    "missing-fields-aligned-vector",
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

    def test_table_writer_writes_every_valid_table_without_nested_headers(
        self,
    ) -> None:
        """A ``TableWriter`` writes a nested table in place, without a
        header, with ``start_table()`` or, for another offset type than its
        parent's, ``start_table_with_offset_type()``: the same bytes,
        whether the case nests it as a builder or as bytes"""
        written = set()
        for name, suite in SUITES.items():
            for case in suite.cases["valid"]:
                table = case["table"]
                if any(has_header(nested) for nested in nested_tables(table)):
                    continue

                written.add(case["name"])
                with self.subTest(suite=name, case=case["name"]):
                    self.assertEqual(
                        bytes(write_table(table)), suite.bytes_of(case["file"])
                    )

        self.assertLessEqual(OTHER_OFFSET_TYPES, written)
        self.assertLessEqual(ALIGNED_VECTORS, written)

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

                    with self.assertRaises(DecodeError) as raised:
                        reader.read_root_field(case["field"], fields[case["field"]])
                    if "error" in case:
                        self.assertEqual(
                            describe_decode_error(raised.exception), case["error"]
                        )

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

    def test_reads_return_their_values_or_errors(self) -> None:
        """Each read of bytes that aren't a table's returns its value, or
        raises its decode error"""
        for case in SUITES["conformance"].cases["reads"]:
            with self.subTest(case["name"]):
                expected = (
                    ("error", case["error"])
                    if "error" in case
                    else ("value", case["value"])
                )
                self.assertEqual(_perform(self, case), expected)

    def test_builders_reject_each_rejection_and_build_its_neighbour(self) -> None:
        """Each rejection raises its build error at its step, and its
        neighbour builds there, and when it has a length, finishes as that
        many bytes"""
        for case in SUITES["conformance"].cases["rejections"]:
            with self.subTest(case["name"]):
                with self.assertRaises(BuildError) as raised:
                    build_to(case["table"], case["fails"], finish=False)
                self.assertEqual(describe_build_error(raised.exception), case["error"])

                # Every rejection has a neighbour
                neighbour = case["neighbour"]
                length = neighbour.get("length")
                built = build_to(
                    neighbour["table"], case["fails"], finish=length is not None
                )
                self.assertEqual(None if built is None else len(built), length)

    def test_finds_valid_equivalent_and_invalid_cases_and_conversions(self) -> None:
        for name, suite in SUITES.items():
            with self.subTest(suite=name):
                self.assertGreater(len(suite.cases["valid"]), 0)
                self.assertGreater(len(suite.cases["invalid"]), 0)

        # The cases of presence have no equivalent tables or conversions
        conformance = SUITES["conformance"].cases
        self.assertGreater(len(conformance["equivalent"]), 0)
        self.assertGreater(len(conformance["conversions"]), 0)
        self.assertGreater(len(conformance["reads"]), 0)
        self.assertGreater(len(conformance["rejections"]), 0)


def nested_tables(table: Description) -> Iterator[Description]:
    """Every table nested in a table, at any depth"""
    for field in table["fields"]:
        if field["type"] == "table":
            children = [field["table"]]
        elif field["type"] == "vector":
            children = [item["table"] for item in field["items"]]
        else:
            continue

        for child in children:
            yield child
            yield from nested_tables(child)


def has_header(table: Description) -> bool:
    return table["layout"]["sized"] or table["layout"]["versioned"]


def describe_decode_error(error: DecodeError) -> Description:
    """A decode error as the suite describes it: its kind and numbers"""
    numbers = {
        "position": error.position,
        "byteLength": error.byte_length,
        "available": error.available,
        "end": error.end,
        "version": error.version,
        "supported": error.supported,
        "first": error.first,
        "last": error.last,
    }
    kind = None if error.kind is None else error.kind.value
    return {"kind": kind} | {
        name: value for name, value in numbers.items() if value is not None
    }


def describe_build_error(error: BuildError) -> Description:
    """A build error as the suite describes it: its kind and numbers"""
    numbers = {
        "version": error.version,
        "offsetType": error.offset_type,
        "fields": error.fields,
        "set": error.fields_set,
        "index": error.index,
        "length": error.length,
        "size": error.size,
    }
    return {"kind": error.kind.value} | {
        name: value for name, value in numbers.items() if value is not None
    }


type Outcome = tuple[str, Any]


def _outcome(read: Callable[[], Any]) -> Outcome:
    """What a read returns, as the suite describes values, or the decode
    error that it raises, as the suite describes errors"""
    try:
        return ("value", read())
    except DecodeError as error:
        return ("error", describe_decode_error(error))


def _perform(test: unittest.TestCase, case: Description) -> Outcome:
    """Performs a read of the suite, and checks that every way of reading
    the same vector item or string agrees"""
    reader = TableReader(bytes(case["bytes"]), layout_of(case["layout"]))
    kind, position = case["read"], case["position"]

    if kind == "field-offset":
        return _outcome(lambda: reader.field_offset(position, case["index"]))
    if kind == "struct":
        return _outcome(lambda: list(reader.get_struct(position, case["size"])))
    if kind == "struct[]":
        return _outcome(lambda: list(reader.get_struct_array(position, case["size"])))
    if kind == "vector":
        return _vector_item(test, reader, position, case.get("index"))
    if kind == "string[]":
        return _string_vector(test, reader, position, case.get("index"))
    if kind == "string":
        return _outcome(lambda: reader.get_string(position))
    if kind == "bool[]":
        return _outcome(lambda: reader.get_bool_array(position))
    if kind.endswith("[]"):
        element = kind.removesuffix("[]")
        getter = getattr(reader, f"get_{element}_array")
        return _outcome(
            lambda: [to_json(element, value) for value in getter(position).tolist()]
        )

    getter = getattr(reader, f"get_{kind}")
    return _outcome(lambda: to_json(kind, getter(position)))


def _vector_item(
    test: unittest.TestCase, reader: TableReader, position: int, index: int | None
) -> Outcome:
    """The count of a vector, which reading checks the ends of, or the bytes
    of its item ``index``, which finding it from its ends, from the count and
    its ends, and among every item must all find, or fail to find alike"""
    if index is None:
        return _outcome(lambda: reader.get_vector_length(position))

    found = _outcome(lambda: reader.get_vector_offset(position, index))
    from_count = _outcome(
        lambda: reader.get_vector_item_offset(
            position, reader.get_vector_length(position), index
        )
    )
    among_every = _outcome(lambda: reader.get_vector_offsets(position)[index])
    test.assertEqual(from_count, found)
    test.assertEqual(among_every, found)

    item = _outcome(lambda: list(reader.get_vector_item_bytes(position)[index]))
    one = _outcome(
        lambda: list(
            reader.get_vector_item(position, reader.get_vector_length(position), index)
        )
    )
    test.assertEqual(one, item)
    if found[0] == "error":
        test.assertEqual(item, found)
    return item


def _string_vector(
    test: unittest.TestCase, reader: TableReader, position: int, index: int | None
) -> Outcome:
    """Every string of a vector of strings, which reading them all and a
    ``StringVector`` must both read, or string ``index``, which the view and
    finding it from the count and its ends must both read"""
    if index is None:
        every = _outcome(lambda: reader.get_strings(position))
        test.assertEqual(
            _outcome(lambda: StringVector(reader, position).tolist()), every
        )
        return every

    found = _outcome(lambda: StringVector(reader, position)[index])
    from_count = _outcome(
        lambda: reader.get_string_vector_item(
            position, reader.get_vector_length(position), index
        )
    )
    test.assertEqual(from_count, found)

    return found


if __name__ == "__main__":
    unittest.main()
