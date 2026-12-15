"""The code generated from ``schemas/all_types.tafla``, of every type of field:
what holds for one of its messages or structs, beyond the properties of every
message in ``test_messages.py`` and of every struct in ``test_structs.py``."""

import unittest
from collections.abc import Callable
from dataclasses import astuple, replace
from functools import partial
from struct import pack, unpack
from typing import Any, cast

from hypothesis import example, given
from hypothesis.strategies import floats, integers, one_of

from tafla import DecodeError, TableLayout, TableReader
from tests.generated import SETTINGS
from tests.generated.all_types.all_types import (
    Arrays,
    ArraysFields,
    Nested,
    NestedFields,
    Packed,
    Scalars,
    ScalarsFields,
    Structs,
)
from tests.generated.byte_strategies import Overwrite, Truncation, corruptions
from tests.generated.expectations import assert_values_or_decode_error
from tests.generated.messages import REFLECTION, Message
from tests.generated.reflection import from_last, in_order
from tests.tables import float16_bytes_of

_SCALARS = Message(Scalars)
_ARRAYS = Message(Arrays)
_NESTED = Message(Nested)
_STRUCTS = Message(Structs)

# A NaN with a payload, whose top bits struct's format e keeps
_PAYLOAD_NAN: float = unpack("<d", (0xFFF4_0000_0000_0001).to_bytes(8, "little"))[0]


# Fields of every message and struct that holds a float16, which a test sets
_ZERO_PACKED = Packed(0, 0, 0, 0, 0, 0, 0, 0, 0.0, 0.0, False, 0.0)
_ZERO_SCALARS: ScalarsFields = {
    "int8": 0,
    "uint8": 0,
    "int16": 0,
    "uint16": 0,
    "int32": 0,
    "uint32": 0,
    "int64": 0,
    "uint64": 0,
    "float32": 0.0,
    "float64": 0.0,
    "bool_": False,
    "float16": 0.0,
}
_EMPTY_ARRAYS: ArraysFields = {
    "int8": [],
    "uint8": [],
    "int16": [],
    "uint16": [],
    "int32": [],
    "uint32": [],
    "int64": [],
    "uint64": [],
    "float32": [],
    "float64": [],
    "bool_": [],
    "float16": [],
}


class TestBools(unittest.TestCase):
    @SETTINGS
    @given(_SCALARS.fields(), integers(2, 0xFF))
    def test_reads_a_bool_of_any_byte_but_0_as_true(
        self, fields: Any, byte: int
    ) -> None:
        """The generated code writes a true bool as 1, but reads any byte other
        than 0 as true"""
        data = bytearray(Scalars.serialize(**fields))
        # The bool is Scalars' field 10, in a table of the default layout
        position = TableReader(data, TableLayout.DEFAULT).root_offset(10)
        data[position] = byte

        self.assertIs(Scalars(data).bool_(), True)

    @SETTINGS
    @given(_ARRAYS.fields(), integers(2, 0xFF))
    def test_reads_an_array_of_bools_bytes_in_place_and_any_byte_but_0_as_true(
        self, fields: Any, byte: int
    ) -> None:
        """The getter of an array of bools returns its bytes in place, as a
        uint8 array's does, and fields(), field_values() and read_values()
        read them as bools, true wherever a byte isn't 0"""
        fields["bool_"] = [True, False, True]
        data = bytearray(Arrays.serialize(**fields))
        # The bools are Arrays' field 10, in a table of the default layout,
        # whose uint32 count comes first
        position = TableReader(data, TableLayout.DEFAULT).root_offset(10)
        data[position + 4] = byte

        arrays = Arrays(data)
        self.assertEqual(arrays.bool_().tolist(), [byte, 0, 1])
        for read in [
            arrays.fields()["bool_"],
            arrays.field_values()[10],
            Arrays.read_values(data)[10],
        ]:
            # By their names, which tell bools from ints
            self.assertEqual([repr(each) for each in read], ["True", "False", "True"])

    @SETTINGS
    @given(
        _SCALARS.fields(),
        _ARRAYS.fields(),
        REFLECTION.struct_strategy(Packed),
        one_of(floats(), integers(-(2**80), 2**80)),
    )
    @example(_ZERO_SCALARS, _EMPTY_ARRAYS, _ZERO_PACKED, 65520.0).via("overflow")
    @example(_ZERO_SCALARS, _EMPTY_ARRAYS, _ZERO_PACKED, -65520).via("an int")
    @example(_ZERO_SCALARS, _EMPTY_ARRAYS, _ZERO_PACKED, 2.0**-25).via("underflow")
    @example(_ZERO_SCALARS, _EMPTY_ARRAYS, _ZERO_PACKED, 1.0 + 3 * 2.0**-11).via("tie")
    @example(_ZERO_SCALARS, _EMPTY_ARRAYS, _ZERO_PACKED, _PAYLOAD_NAN).via("payload")
    def test_writes_any_float_as_the_nearest_float16(
        self,
        scalars: ScalarsFields,
        arrays: ArraysFields,
        packed: Packed,
        value: float,
    ) -> None:
        """The float16s of Scalars, Arrays and Packed take any float, which
        they write rounded to the nearest float16, ties to even, as SPEC.md
        describes, and a NaN as the quiet NaN of its sign, and read back
        widened"""
        expected = float16_bytes_of(float(value))

        scalars = scalars.copy()
        scalars["float16"] = value
        data = Scalars.serialize(**scalars)
        # Scalars' field 11, in a table of the default layout
        position = TableReader(data, TableLayout.DEFAULT).root_offset(11)
        self.assertEqual(bytes(data[position : position + 2]), expected)
        self.assertEqual(pack("<e", Scalars(data).float16()), expected)

        arrays = arrays.copy()
        arrays["float16"] = [value]
        data = Arrays.serialize(**arrays)
        # After the array's uint32 count
        position = TableReader(data, TableLayout.DEFAULT).root_offset(11) + 4
        self.assertEqual(bytes(data[position : position + 2]), expected)
        self.assertEqual(Arrays(data).float16().format, "e")

        # The float16 lies at offset 43
        rounded = replace(packed, float16=value)
        for serialized in [
            rounded.serialize(),
            Packed.serialize_values(*astuple(rounded)),
            bytes(Packed.serialize_array([rounded])),
        ]:
            self.assertEqual(serialized[43:], expected)
        read = Packed.read(rounded.serialize()).float16
        self.assertEqual(pack("<e", read), expected)

    def test_raises_value_error_for_a_packed_float16_that_isnt_a_number(
        self,
    ) -> None:
        packed = replace(_ZERO_PACKED, float16=cast(Any, "1.5"))

        with self.assertRaisesRegex(ValueError, "Packed's values don't fit"):
            packed.serialize()

    @SETTINGS
    @given(REFLECTION.struct_strategy(Packed), integers(2, 0xFF))
    def test_reads_a_packed_bool_of_any_byte_but_0_as_true(
        self, packed: Packed, byte: int
    ) -> None:
        """A ``Packed`` writes a true bool as 1, but reads any byte other than
        0 as true"""
        data = bytearray(packed.serialize())
        # The bool is at offset 42, before the float16
        data[42] = byte

        self.assertIs(Packed.read(data).bool_, True)
        self.assertIs(Packed.read_array(data)[0].bool_, True)


class TestViews(unittest.TestCase):
    @SETTINGS
    @given(_NESTED.fields(), corruptions)
    # Overwrites the last 4 of the 216 bytes, the count of the last tree's
    # empty vector of children, with 2.5 billion, which list() allocated for
    # when the view didn't check its count against the bytes
    @example(
        fields={
            "label": "000\x80\x80\x80𐀀𐀀",
            "outer": {"count": 0, "inner": {"name": "0\x80\x80𐀀", "values": [0.0] * 8}},
            "trees": [{"value": 0, "children": []}] * 3,
        },
        corruption=Overwrite(312302300, b"\x00\x00\x00\x95"),
    )
    def test_reads_a_corrupted_count_of_an_empty_vector_as_values_or_raises_decode_error(
        self, fields: NestedFields, corruption: Truncation | Overwrite
    ) -> None:
        data = corruption.apply(bytes(Nested.serialize(**fields)))

        for items in [in_order, from_last]:
            assert_values_or_decode_error(partial(_NESTED.read, data, items))

    # Formatting an index of more digits than Python converts to a string,
    # 4,300 by default, once raised ValueError
    @SETTINGS
    @given(
        _NESTED.fields(),
        _STRUCTS.fields(),
        one_of(integers(min_value=0), integers(2**15000, 2**15000 + 16)),
    )
    def test_raises_index_error_for_an_item_outside_a_view(
        self, nested_fields: Any, structs_fields: Any, past: int
    ) -> None:
        nested = Nested(Nested.serialize(**nested_fields))
        structs = Structs(Structs.serialize(**structs_fields))

        trees, documented = nested.trees(), structs.documented()
        reads: list[tuple[int, Callable[[int], object]]] = [
            (len(trees), trees.__getitem__),
            (len(documented), documented.__getitem__),
            (len(documented), documented.item_field_values),
        ]
        for length, read in reads:
            for index in [length + past, -length - 1 - past]:
                with self.assertRaises(IndexError):
                    read(index)

    def test_raises_decode_error_for_a_vector_whose_count_the_bytes_cant_hold(
        self,
    ) -> None:
        """A view checks its count against the bytes before ``len()`` gives it
        to a caller that allocates for it"""
        data = bytearray(
            Nested.serialize(
                label="",
                outer={"count": 0, "inner": {"name": "", "values": []}},
                trees=[{"value": 0, "children": []}],
            )
        )
        # The tree's empty vector of children, its count alone, ends the bytes
        data[-4:] = (2**31).to_bytes(4, "little")
        tree = Nested(data).trees()[0]

        with self.assertRaises(DecodeError):
            tree.children()


if __name__ == "__main__":
    unittest.main()
