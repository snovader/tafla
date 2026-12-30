"""The code generated from ``tests/array_tables.tafla`` for nested tables of
offset types of their own, uint8 and uint16, which it writes in one call
each, in messages of another offset type and of the same: beyond the
properties of every message in ``test_messages.py``, whose tables are short,
the tables at the most bytes that their offset type addresses and past them.
The generated code writes or rejects them as ``TableBuilder`` does, and as
the ``TableWriter`` calls that it made for such a table before it wrote one
in one call do: its fields' setters, or ``set_fields()``, between
``start_table_with_offset_type()`` and ``end_table_with_offset_type()``."""

import unittest
from collections.abc import Callable, Generator
from contextlib import ExitStack, contextmanager
from copy import deepcopy
from functools import partial
from typing import Any
from unittest.mock import patch

from hypothesis import given
from hypothesis.strategies import (
    DataObject,
    data,
    integers,
    one_of,
    sampled_from,
)

from tafla import BuildError, BuildErrorKind, TableWriter
from tests.array_tables import array_tables
from tests.generated import SETTINGS
from tests.generated.expectations import assert_same_table
from tests.generated.messages import MESSAGES, Message
from tests.tables import (
    LONGEST,
    Description,
    OffsetType,
    build_table,
    write_table,
)

_MESSAGES = {
    message.reader: message
    for message in MESSAGES
    if message.reader in (array_tables.Outline, array_tables.Small, array_tables.Middle)
}

# Where each message's tables of offset types of their own grow by a byte:
# the last array of a table that ends in arrays, whose elements are single
# bytes unless only a message of its own offset type holds it, and the string
# of a table of fixed fields and a string. The first key of a path that's a
# vector is followed by the index of an item.
_GROWING: dict[Any, list[tuple[Any, ...]]] = {
    array_tables.Outline: [
        ("narrow", "levels"),
        ("medium", "values"),
        ("tag", "text"),
        ("code", "text"),
        ("narrows", 0, "levels"),
        ("narrows", 1, "levels"),
    ],
    array_tables.Small: [("narrow", "levels"), ("tag", "text"), ("local", "values")],
    array_tables.Middle: [("medium", "values"), ("code", "text"), ("narrow", "levels")],
}


# The offset type of the table in each field that grows
_OFFSET_TYPES: dict[str, OffsetType] = {
    "narrow": "uint8",
    "narrows": "uint8",
    "tag": "uint8",
    "local": "uint8",
    "medium": "uint16",
    "code": "uint16",
}


def grown(fields: dict[str, Any], path: tuple[Any, ...], length: int) -> dict[str, Any]:
    """The fields with ``length`` more elements or characters at ``path``, when
    the fields have the vector item that it names"""
    fields = deepcopy(fields)
    table: Any = fields
    for key in path[:-1]:
        if isinstance(key, int) and key >= len(table):
            return fields
        table = table[key]

    value = table[path[-1]]
    table[path[-1]] = (
        value + "a" * length
        if isinstance(value, str)
        else [
            *value,
            *([1] * length),
        ]
    )
    return fields


# Each table's ``write()`` as tafla-gen generated it before it wrote a table
# of an offset type of its own in one call


def _write_narrow(writer: TableWriter, fields: array_tables.NarrowFields) -> None:
    parent = writer.start_table_with_offset_type(4, "uint8")
    writer.set_uint16(0, fields["base"])
    writer.set_uint16_array(1, fields["values"])
    writer.set_float64_array(2, fields["wide"])
    writer.set_uint8_array(3, fields["levels"])
    writer.end_table_with_offset_type(parent)


def _write_medium(writer: TableWriter, fields: array_tables.MediumFields) -> None:
    parent = writer.start_table_with_offset_type(2, "uint16")
    writer.set_float64_array(0, fields["wide"])
    writer.set_uint8_array(1, fields["values"])
    writer.end_table_with_offset_type(parent)


def _write_tag(writer: TableWriter, fields: array_tables.TagFields) -> None:
    parent = writer.start_table_with_offset_type(2, "uint8")
    writer.set_fields(array_tables.Tag._FIXED_FIELDS, (fields["id"],), fields["text"])
    writer.end_table_with_offset_type(parent)


def _write_code(writer: TableWriter, fields: array_tables.CodeFields) -> None:
    parent = writer.start_table_with_offset_type(2, "uint16")
    writer.set_fields(array_tables.Code._FIXED_FIELDS, (fields["id"],), fields["text"])
    writer.end_table_with_offset_type(parent)


_FIELD_BY_FIELD: dict[Any, Callable[[TableWriter, Any], None]] = {
    array_tables.Narrow: _write_narrow,
    array_tables.Medium: _write_medium,
    array_tables.Tag: _write_tag,
    array_tables.Code: _write_code,
}


@contextmanager
def field_by_field() -> Generator[None]:
    """Writes each table of an offset type of its own with the calls that
    start and end it, around its fields', in place of the one that writes it
    whole, while a message that holds it is written"""
    with ExitStack() as stack:
        for table, write in _FIELD_BY_FIELD.items():
            stack.enter_context(patch.object(table, "write", staticmethod(write)))
        yield


def by_field(message: Message, fields: dict[str, Any]) -> object:
    """What writing a message gives, as ``outcome()`` gives it, with each
    table of an offset type of its own written field by field"""
    with field_by_field():
        return serialized(message, fields)


def serialized(message: Message, fields: dict[str, Any]) -> object:
    """What the generated code's write of a message gives"""
    return outcome(partial(message.serialize, fields))


def built(description: Description) -> object:
    """What ``TableBuilder``'s write of the described table gives"""
    return outcome(lambda: build_table(description).bytes())


def outcome(write: Callable[[], Any]) -> object:
    """The bytes that a write returns, or what a ``BuildError`` says of the
    table that it's too long for"""
    try:
        return bytes(write())
    except BuildError as error:
        return error.kind, error.length, error.offset_type


# Tables of no elements and strings of no characters but those that a test
# grows, in each message that holds them
_NARROW: array_tables.NarrowFields = {
    "base": 7,
    "values": [],
    "wide": [],
    "levels": [],
}
_MEDIUM: array_tables.MediumFields = {"wide": [], "values": []}
_TAG: array_tables.TagFields = {"id": 7, "text": ""}
_CODE: array_tables.CodeFields = {"id": 7, "text": ""}

# The byte length of each table above, 17, 10, 5 and 10: Narrow's four offsets, its base, and
# the counts of its arrays, of which the uint16s' is padded by a byte and
# the float64s' by seven; Medium's two offsets and two counts, the first
# padded by two bytes; and the two offsets, the id and the string's length
# of Tag and of Code
_OUTLINE: dict[str, Any] = {
    "name": "outline",
    "narrow": _NARROW,
    "medium": _MEDIUM,
    "tag": _TAG,
    "code": _CODE,
    "narrows": [_NARROW, _NARROW],
}
_MIDDLE: dict[str, Any] = {"medium": _MEDIUM, "code": _CODE, "narrow": _NARROW}

# Each table of an offset type of its own in a message of a wider one, which
# so holds the table at its longest: the message's fields, where the table
# grows, its offset type, and its length before it grows
_WIDER: list[tuple[Any, dict[str, Any], tuple[Any, ...], OffsetType, int]] = [
    (array_tables.Outline, _OUTLINE, ("narrow", "levels"), "uint8", 17),
    (array_tables.Outline, _OUTLINE, ("narrows", 1, "levels"), "uint8", 17),
    (array_tables.Outline, _OUTLINE, ("medium", "values"), "uint16", 10),
    (array_tables.Outline, _OUTLINE, ("tag", "text"), "uint8", 5),
    (array_tables.Outline, _OUTLINE, ("code", "text"), "uint16", 10),
    (array_tables.Middle, _MIDDLE, ("narrow", "levels"), "uint8", 17),
]


_SMALL: dict[str, Any] = {"narrow": _NARROW, "tag": _TAG, "local": {"values": []}}


def _names_of_write(table: type) -> tuple[str, ...]:
    """The names that the ``write()`` of a generated table uses, if it has
    one"""
    write = getattr(table, "write", None)
    return write.__code__.co_names if write is not None else ()


class TestLimits(unittest.TestCase):
    def test_writes_a_table_of_the_most_bytes_that_its_offset_type_addresses(
        self,
    ) -> None:
        for reader, fields, path, offset_type, empty in _WIDER:
            message = _MESSAGES[reader]
            longest = grown(fields, path, LONGEST[offset_type] - empty)
            with self.subTest(message=message.name, path=path):
                data = bytes(message.serialize(longest))
                description = message.describe(longest)

                self.assertEqual(data, by_field(message, longest))
                self.assertEqual(data, bytes(build_table(description).bytes()))
                self.assertEqual(data, bytes(write_table(description)))
                assert_same_table(
                    self, message.describe(message.read(data)), description
                )

    def test_rejects_a_table_one_byte_too_long_for_its_offset_type(self) -> None:
        """With the table's own length and offset type, rather than the
        message's, as its builder and the writer's calls report it"""
        for reader, fields, path, offset_type, empty in _WIDER:
            message = _MESSAGES[reader]
            too_long = grown(fields, path, LONGEST[offset_type] - empty + 1)
            expected = (
                BuildErrorKind.TOO_LONG,
                LONGEST[offset_type] + 1,
                offset_type,
            )
            with self.subTest(message=message.name, path=path):
                description = message.describe(too_long)

                self.assertEqual(serialized(message, too_long), expected)
                self.assertEqual(by_field(message, too_long), expected)
                self.assertEqual(outcome(partial(write_table, description)), expected)
                self.assertEqual(built(description), expected)

    def test_rejects_an_overlong_table_with_a_single_use_integer(self) -> None:
        class SingleUseInteger:
            def __init__(self) -> None:
                self.values = iter([7])

            def __index__(self) -> int:
                return next(self.values)

        for reader, fields, path, offset_type, empty in _WIDER:
            if path[-1] != "text":
                continue

            message = _MESSAGES[reader]
            limit = LONGEST[offset_type]
            with self.subTest(message=message.name, path=path):
                longest = grown(fields, path, limit - empty)
                expected = message.serialize(longest)
                longest[path[0]]["id"] = SingleUseInteger()
                self.assertEqual(message.serialize(longest), expected)

                # First the table overflows, then the string count itself.
                for count in (limit - empty + 1, limit + 1):
                    too_long = grown(fields, path, count)
                    too_long[path[0]]["id"] = SingleUseInteger()
                    self.assertEqual(
                        serialized(message, too_long),
                        (BuildErrorKind.TOO_LONG, empty + count, offset_type),
                    )

    def test_a_message_of_a_tables_own_offset_type_limits_it(self) -> None:
        """A table that fits its offset type, in a message of the same one
        that it then makes too long, is rejected as the calls that wrote it
        field by field reject it, and where ``TableBuilder`` rejects it. The
        tables after it are padded, so the lengths around the message's
        longest are each written or rejected."""
        for reader, fields, path in (
            (array_tables.Small, _SMALL, ("narrow", "levels")),
            (array_tables.Small, _SMALL, ("tag", "text")),
            (array_tables.Small, _SMALL, ("local", "values")),
            (array_tables.Middle, _MIDDLE, ("medium", "values")),
            (array_tables.Middle, _MIDDLE, ("code", "text")),
        ):
            message = _MESSAGES[reader]
            room = LONGEST[message.offset_type] - len(message.serialize(fields))
            # A uint16 takes two bytes
            size = 2 if path == ("local", "values") else 1
            fitting: list[bool] = []
            for extra in range((room - 16) // size, room // size + 2):
                with self.subTest(message=message.name, path=path, extra=extra):
                    longer = grown(fields, path, extra)
                    written = serialized(message, longer)
                    fitting.append(isinstance(written, bytes))

                    self.assertEqual(written, by_field(message, longer))
                    by_builder = built(message.describe(longer))
                    if isinstance(written, bytes):
                        self.assertEqual(written, by_builder)
                        self.assertLessEqual(len(written), LONGEST[message.offset_type])
                    else:
                        self.assertNotIsInstance(by_builder, bytes)

            # The shorter are written, and the longest isn't
            self.assertEqual(fitting, sorted(fitting, reverse=True))
            self.assertEqual((fitting[0], fitting[-1]), (True, False))


class TestEveryLength(unittest.TestCase):
    @SETTINGS
    @given(data())
    def test_writes_what_the_calls_that_wrote_it_field_by_field_write_or_fails_as_they(
        self, drawn: DataObject
    ) -> None:
        """Fields of any values, with one table grown to any length around
        what uint8 and uint16 offsets address: the bytes that the calls that
        wrote each table field by field write, or their ``BuildError``, with
        its length and offset type, and the bytes that ``TableBuilder``
        writes, when it writes them, which read back"""
        message = drawn.draw(sampled_from(list(_MESSAGES.values())))
        path = drawn.draw(sampled_from(_GROWING[message.reader]))
        # Often within a few bytes of the most that the table's offset type
        # addresses, where its last field alone makes it too long
        longest = LONGEST[_OFFSET_TYPES[path[0]]]
        length = drawn.draw(
            one_of(integers(0, 40), integers(longest - 50, longest + 10))
        )
        fields = grown(drawn.draw(message.fields()), path, length)
        description: Description = message.describe(fields)

        written = serialized(message, fields)
        self.assertEqual(written, by_field(message, fields))

        by_builder = built(description)
        self.assertEqual(isinstance(written, bytes), isinstance(by_builder, bytes))
        if isinstance(written, bytes):
            self.assertEqual(written, by_builder)
            assert_same_table(
                self, message.describe(message.read(written)), description
            )

    def test_writes_empty_arrays_and_strings(self) -> None:
        for reader, fields in (
            (array_tables.Outline, _OUTLINE),
            (array_tables.Small, _SMALL),
            (array_tables.Middle, _MIDDLE),
        ):
            message = _MESSAGES[reader]
            with self.subTest(message=message.name):
                data = bytes(message.serialize(fields))
                description = message.describe(fields)

                self.assertEqual(data, by_field(message, fields))
                self.assertEqual(data, bytes(build_table(description).bytes()))
                assert_same_table(
                    self, message.describe(message.read(data)), description
                )

    def test_the_tables_written_field_by_field_are_those_of_another_offset_type(
        self,
    ) -> None:
        """The comparisons above replace the ``write()`` of each table that
        the generated code writes in a call that takes its offset type"""
        whole = {
            table
            for table in vars(array_tables).values()
            if isinstance(table, type)
            and any("with_offset_type" in name for name in _names_of_write(table))
        }
        self.assertEqual(whole, set(_FIELD_BY_FIELD))


if __name__ == "__main__":
    unittest.main()
