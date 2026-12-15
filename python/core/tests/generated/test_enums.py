"""The enums of ``schemas/all_types.tafla``: names for some of the integers of
a type, which the generated code stores as that type, so a field of an enum
reads any integer of it, named or not, as an ``int``. ``test_messages.py``
writes and reads any integers of them, as every message's fields."""

import unittest
from collections.abc import Iterator
from dataclasses import fields as dataclass_fields, is_dataclass
from enum import IntEnum
from typing import Any

from hypothesis import given
from hypothesis.strategies import (
    SearchStrategy,
    builds,
    integers,
    lists,
    sampled_from,
)

from tafla import TableLayout, TableReader
from tests.descriptions import STRINGS, scalar_values
from tests.generated import SETTINGS
from tests.generated.all_types.all_types import (
    Change,
    Direction,
    Enums,
    EnumsFields,
    Extent,
    Level,
    Mark,
    Mask,
    Sign,
    Status,
    StepFields,
    Turn,
    Unit,
    Word,
)
from tests.generated.expectations import assert_same_table, plain
from tests.generated.messages import REFLECTION, Message

_ENUMS = Message(Enums)

ENUM_VALUES: list[tuple[type[IntEnum], str, dict[str, int]]] = [
    (Level, "uint8", {"LOW": 0, "MEDIUM": 1, "HIGH": 2}),
    (
        Direction,
        "int8",
        {"BACKWARD": -1, "NONE": 0, "FORWARD": 1, "FURTHEST_BACK": -128},
    ),
    (Unit, "uint16", {"LAST": 65_535, "FIRST": 0, "V_2": 2}),
    (Change, "int16", {"LEAST": -32_768, "GREATEST": 32_767}),
    (Status, "uint32", {"OK": 0, "NOT_FOUND": 404, "GREATEST": 4_294_967_295}),
    (Sign, "int32", {"LEAST": -2_147_483_648, "GREATEST": 2_147_483_647}),
    (
        Mask,
        "uint64",
        {
            "NONE": 0,
            "ONE": 1,
            "BEYOND_FLOAT64": 9_007_199_254_740_993,
            "ALL": 2**64 - 1,
        },
    ),
    (Extent, "int64", {"LEAST": -(2**63), "ZERO": 0, "GREATEST": 2**63 - 1}),
    (
        Word,
        "uint8",
        {
            "CLASS": 0,
            "DEFAULT": 1,
            "IN": 2,
            "MATCH": 3,
            "SELF": 4,
            "TYPE": 5,
            "TRUE": 6,
            "NULL": 7,
            "NONE": 8,
            "INIT": 9,
            "NEW": 10,
            "NAME": 11,
            "VALUE": 12,
        },
    ),
]
"""The enums of ``all_types.tafla``, with the integer type that stores each
and the values that the schema names, by their names in upper case"""

# The enums' members, rather than plain ints, of each field of an Enums, and
# of a Mark


def _members(enum: type[IntEnum]) -> SearchStrategy[IntEnum]:
    return sampled_from(list(enum))


member_marks: SearchStrategy[Mark] = builds(
    Mark,
    level=_members(Level),
    change=_members(Change),
    weight=scalar_values("float32"),
    extent=_members(Extent),
    turn=builds(Turn, direction=_members(Direction), mask=_members(Mask)),
)

# Each field of an enum, and the array of it after it
_ENUM_FIELDS: list[tuple[str, str, type[IntEnum]]] = [
    ("level", "levels", Level),
    ("direction", "directions", Direction),
    ("unit", "units", Unit),
    ("change", "changes", Change),
    ("status", "statuses", Status),
    ("sign", "signs", Sign),
    ("mask", "masks", Mask),
    ("extent", "extents", Extent),
]

member_fields: SearchStrategy[EnumsFields] = builds(
    EnumsFields,
    **{name: _members(enum) for name, _, enum in _ENUM_FIELDS},
    **{array: lists(_members(enum), max_size=8) for _, array, enum in _ENUM_FIELDS},
    word=_members(Word),
    mark=member_marks,
    marks=lists(member_marks, max_size=8),
    steps=lists(
        builds(StepFields, level=_members(Level), mark=member_marks, name=STRINGS),
        max_size=3,
    ),
)


class TestValues(unittest.TestCase):
    def test_names_the_integers_that_the_schema_names_in_its_order(self) -> None:
        for enum, kind, values in ENUM_VALUES:
            with self.subTest(enum.__name__, kind=kind):
                members = [(member.name, member.value) for member in enum]

                self.assertEqual(members, list(values.items()))

    def test_holds_each_value_as_a_member_that_is_the_int(self) -> None:
        for enum, _, values in ENUM_VALUES:
            for name, value in values.items():
                with self.subTest(enum.__name__, name=name):
                    member = enum[name]

                    self.assertIsInstance(member, enum)
                    self.assertIsInstance(member, int)
                    self.assertEqual(member, value)
                    self.assertEqual(hash(member), hash(value))
                    self.assertIs(enum(value), member)


class TestMembers(unittest.TestCase):
    # A member of an enum is an int, so the generated code writes it wherever
    # it writes the enum's integer type, and reads the integer back as an int
    # that equals the member, rather than looking the member up

    def test_writes_the_values_that_an_enum_names(self) -> None:
        turn = Turn(Direction.BACKWARD, Mask.BEYOND_FLOAT64)
        mark = Mark(Level.HIGH, Change.LEAST, 0.5, Extent.GREATEST, turn)

        data = Enums.serialize(
            level=Level.MEDIUM,
            levels=[Level.LOW, Level.HIGH],
            direction=Direction.FURTHEST_BACK,
            directions=[Direction.FORWARD, Direction.BACKWARD],
            unit=Unit.LAST,
            units=[Unit.V_2, Unit.FIRST],
            change=Change.GREATEST,
            changes=[Change.LEAST],
            status=Status.NOT_FOUND,
            statuses=[Status.GREATEST, Status.OK],
            sign=Sign.LEAST,
            signs=[Sign.GREATEST],
            mask=Mask.ALL,
            masks=[Mask.ONE, Mask.ALL],
            extent=Extent.LEAST,
            extents=[Extent.ZERO, Extent.GREATEST],
            word=Word.TRUE,
            mark=mark,
            marks=[mark],
            steps=[{"level": Level.HIGH, "mark": mark, "name": "step"}],
        )

        read_mark = Mark(2, -32_768, 0.5, 2**63 - 1, Turn(-1, 9_007_199_254_740_993))
        self.assertEqual(
            _ENUMS.read(data),
            {
                "level": 1,
                "levels": [0, 2],
                "direction": -128,
                "directions": [1, -1],
                "unit": 65_535,
                "units": [2, 0],
                "change": 32_767,
                "changes": [-32_768],
                "status": 404,
                "statuses": [4_294_967_295, 0],
                "sign": -2_147_483_648,
                "signs": [2_147_483_647],
                "mask": 2**64 - 1,
                "masks": [1, 2**64 - 1],
                "extent": -(2**63),
                "extents": [0, 2**63 - 1],
                "word": 6,
                "mark": read_mark,
                "marks": [read_mark],
                "steps": [{"level": 2, "mark": read_mark, "name": "step"}],
            },
        )

    @SETTINGS
    @given(member_fields)
    def test_writes_an_enums_members_as_the_integers_that_they_are(
        self, members: EnumsFields
    ) -> None:
        integers: EnumsFields = _as_integers(members)

        self.assertEqual(
            bytes(Enums.serialize(**members)), bytes(Enums.serialize(**integers))
        )

    @SETTINGS
    @given(lists(member_marks, min_size=1, max_size=8))
    def test_writes_a_structs_members_as_the_integers_that_they_are(
        self, members: list[Mark]
    ) -> None:
        integers: list[Mark] = _as_integers(members)
        turn, turn_integers = members[0].turn, integers[0].turn

        self.assertEqual(members[0].serialize(), integers[0].serialize())
        self.assertEqual(Mark.serialize_array(members), Mark.serialize_array(integers))
        self.assertEqual(
            Turn.serialize_values(turn.direction, turn.mask),
            Turn.serialize_values(turn_integers.direction, turn_integers.mask),
        )

    @SETTINGS
    @given(member_fields)
    def test_reads_an_integer_that_an_enum_names_as_an_int_equal_to_its_member(
        self, members: EnumsFields
    ) -> None:
        data = Enums.serialize(**members)
        enums = Enums(data)
        steps = enums.steps()

        reads: dict[str, object] = {
            "getters": _ENUMS.read(data),
            "fields()": enums.fields(),
            "field_values()": enums.field_values(),
            "read_values()": Enums.read_values(data),
            "a vector's fields()": steps.fields(),
            "a vector's field_values()": steps.field_values(),
            "a struct's read_values()": Turn.read_values(members["mark"].serialize()),
        }
        for name, read in reads.items():
            types = {type(value) for value in _scalars(read)}

            self.assertLessEqual(types, {int, float, str}, name)

        integers: EnumsFields = _as_integers(members)
        assert_same_table(
            self, _ENUMS.describe(_ENUMS.read(data)), _ENUMS.describe(integers)
        )


def _as_integers(value: Any) -> Any:
    """Fields, structs or values with each member of an enum as the plain int
    that it equals"""
    if isinstance(value, IntEnum):
        return int(value)

    if isinstance(value, dict):
        return {key: _as_integers(item) for key, item in value.items()}

    if isinstance(value, list):
        return [_as_integers(item) for item in value]

    if is_dataclass(value) and not isinstance(value, type):
        attributes = {
            field.name: _as_integers(getattr(value, field.name))
            for field in dataclass_fields(value)
        }
        return type(value)(**attributes)

    return value


def _scalars(value: object) -> Iterator[object]:
    """The scalars and strings that a reader returned, of its structs, arrays
    and nested fields too, but not of a view's items, which it hasn't read"""
    value = plain(value)

    if isinstance(value, dict):
        value = list(value.values())

    if isinstance(value, (list, tuple)):
        for item in value:
            yield from _scalars(item)
    else:
        yield value


class TestAnyByte(unittest.TestCase):
    @SETTINGS
    @given(_ENUMS.fields(), integers(0, 0xFF))
    def test_reads_any_byte_of_an_enum_of_uint8_as_its_value(
        self, fields: Any, byte: int
    ) -> None:
        data = bytearray(Enums.serialize(**fields))
        # The level is Enums' field 0, in a table of the default layout
        position = TableReader(data, TableLayout.DEFAULT).root_offset(0)
        data[position] = byte
        enums = Enums(data)

        self.assertEqual(enums.level(), byte)
        self.assertEqual(enums.fields()["level"], byte)
        self.assertEqual(enums.field_values()[0], byte)

    @SETTINGS
    @given(REFLECTION.struct_strategy(Mark), integers(0, 0xFF))
    def test_reads_any_byte_of_a_structs_enum_of_uint8_as_its_value(
        self, mark: Mark, byte: int
    ) -> None:
        data = bytearray(mark.serialize())
        # The level is a Mark's first byte
        data[0] = byte

        self.assertEqual(Mark.read(data).level, byte)
        self.assertEqual(Mark.read_array(data)[0].level, byte)


if __name__ == "__main__":
    unittest.main()
