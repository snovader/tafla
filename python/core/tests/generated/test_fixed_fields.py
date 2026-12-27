"""The code generated from ``schemas/fixed_fields.tafla``, whose messages the
generated code lays out itself: what holds beyond the properties of every
message in ``test_messages.py``."""

import unittest
from functools import partial
from typing import Any

from hypothesis import given

from tafla import DecodeError
from tests.generated import SETTINGS
from tests.generated.fixed_fields.fixed_fields import (
    Box,
    Overflow,
    OverflowFields,
    Pixel,
    RangeFields,
    ReadingFields,
    Series,
    Tagged,
    Tiny,
    Vec2,
)
from tests.generated.messages import REFLECTION, Message
from tests.suite import CONFORMANCE
from tests.tables import build_table


class TestFixedFields(unittest.TestCase):
    def test_writes_a_message_of_fixed_fields_alone_into_bytes_of_its_own(
        self,
    ) -> None:
        """A message of only fixed fields, or of a string after them, is
        written in one call"""
        calls = [
            partial(Tiny.serialize, id=1, kind=2),
            partial(Tagged.serialize, id=1, position=Vec2(0.5, 1.5), label="a"),
            partial(Pixel.serialize, position=Vec2(0.5, 1.5), color=3),
            partial(
                Box.serialize,
                min=Vec2(0.0, 0.0),
                max=Vec2(1.0, 1.0),
                range=RangeFields(start=1, end=2),
            ),
        ]
        for call in calls:
            with self.subTest(call=call):
                self.assertIs(type(call()), bytes)

    def test_raises_value_error_for_a_value_that_doesnt_fit_its_field(self) -> None:
        for call in [
            partial(Tiny.serialize, id=2**16, kind=0),
            partial(Tagged.serialize, id=-1, position=Vec2(0.0, 0.0), label=""),
            partial(Tagged.serialize, id=0, position=Vec2(0.0, 0.0), label="é" * 200),
        ]:
            with self.subTest(call=call), self.assertRaises(ValueError):
                call()

    def test_the_nested_range_is_bounded_by_its_reading(self) -> None:
        readings = [
            ReadingFields(origin=Vec2(1.5, -0.0), range=RangeFields(start=7, end=42)),
            ReadingFields(
                origin=Vec2(-2.0, 3.0), range=RangeFields(start=42, end=0xFFFFFFFF)
            ),
        ]
        data = Series.serialize(readings=readings)
        self.assertEqual(
            data, (CONFORMANCE / "valid/mixed-width-readings.bin").read_bytes()
        )

        cut = (CONFORMANCE / "invalid/nested-range-cut-short.bin").read_bytes()
        items = Series(cut).readings()
        first = items[0]
        self.assertEqual(first.range().start(), 7)
        for read in [
            first.range().end,
            first.fields,
            first.field_values,
            items.field_values,
        ]:
            with self.subTest(read=read), self.assertRaises(DecodeError):
                read()

    @SETTINGS
    @given(REFLECTION.fields_strategy(OverflowFields))
    def test_raises_value_error_for_fixed_fields_too_long_as_table_builder_does(
        self, fields: Any
    ) -> None:
        """A message whose fixed fields alone are too long for its offset type
        raises as ``TableBuilder`` raises: its offsets, its id and then its
        block's 256 bytes make it 259 bytes long"""
        message = Message(Overflow, "uint8")
        too_long = "259 bytes, too long for uint8 offsets"

        with self.assertRaisesRegex(ValueError, too_long):
            Overflow.serialize(**fields)
        with self.assertRaisesRegex(ValueError, too_long):
            build_table(message.describe(fields))


if __name__ == "__main__":
    unittest.main()
