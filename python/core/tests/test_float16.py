"""Float16s, which writers round floats to as ``SPEC.md`` describes, and
readers widen exactly, in every way that the runtime writes and reads them.
The expected bytes come from ``round_to_float16()``, which finds the nearest
float16 among all of them, rather than converting as the runtime does."""

import struct
import unittest
from array import array
from collections.abc import Callable
from typing import Any, cast

from hypothesis import example, given
from hypothesis.strategies import floats, integers, one_of

from tafla import (
    FixedFields,
    TableBuilder,
    TableLayout,
    TableReader,
    TableWriter,
    float16_bits,
)
from tests.byte_order import big_endian_host
from tests.suite import SUITES
from tests.tables import float16_bytes_of, float16_view, from_json

# A float64 of each sign with a NaN's payload in its top bits, which struct's
# format e keeps, and in its bottom bits, which it drops, quiet and signaling
NAN_BITS = [
    0x7FF8_0000_0000_0000,
    0x7FFC_0000_0000_0000,
    0x7FF0_0000_0000_0001,
    0x7FF4_0400_0000_0000,
    0x7FFF_FFFF_FFFF_FFFF,
]
NANS = [
    struct.unpack("<d", (bits | sign).to_bytes(8, "little"))[0]
    for bits in NAN_BITS
    for sign in (0, 1 << 63)
]

# The float16 conversions of the conformance suite, whose values are exact
# as float32s, and values at the limits of a float64, which Python's setters
# round straight from: the largest, and the smallest subnormal. Each has the
# bits that it rounds to.
LIMITS: list[tuple[float, int]] = [
    *(
        (
            from_json("float16", case["value"]),
            int.from_bytes(bytes(case["bytes"]), "little"),
        )
        for case in SUITES["conformance"].cases["conversions"]
        if case["type"] == "float16"
    ),
    (1.7976931348623157e308, 0x7C00),
    (-1.7976931348623157e308, 0xFC00),
    (5e-324, 0x0000),
    (-5e-324, 0x8000),
]

# Writes a value, or a list of one, as a float16 in a table of one field,
# and returns the table's bytes
type Write = Callable[[Any], bytes]


def _builder_scalar(value: Any) -> bytes:
    builder = TableBuilder(1)
    builder.set_float16(value)
    return bytes(builder.bytes())


def _writer_scalar(value: Any) -> bytes:
    writer = TableWriter(1)
    writer.set_float16(0, value)
    return bytes(writer.bytes())


def _fixed_fields(value: Any) -> bytes:
    writer = TableWriter(1)
    writer.set_fields(FixedFields(1, "e"), (value,))
    return bytes(writer.bytes())


def _nested_fields(value: Any) -> bytes:
    writer = TableWriter(2)
    writer.set_fields(FixedFields(2, "B", FixedFields(1, "e")), (7, value))
    return bytes(writer.bytes())


def _message_fields(value: Any) -> bytes:
    fields = FixedFields(1, "e", layout=TableLayout.DEFAULT)
    return TableWriter.write_fields(fields, (value,))


def _builder_array(value: Any) -> bytes:
    builder = TableBuilder(1)
    builder.set_float16_array([value])
    return bytes(builder.bytes())


def _writer_array(value: Any) -> bytes:
    writer = TableWriter(1)
    writer.set_float16_array(0, [value])
    return bytes(writer.bytes())


def _writer_iterator(value: Any) -> bytes:
    writer = TableWriter(1)
    writer.set_float16_array(0, iter([value]))
    return bytes(writer.bytes())


# Each way to write a float16, with where its bytes lie: a scalar after the
# field's offset, and an array's element after its count too
WRITES: list[tuple[str, Write, int]] = [
    ("TableBuilder.set_float16()", _builder_scalar, 4),
    ("TableWriter.set_float16()", _writer_scalar, 4),
    ("TableWriter.set_fields()", _fixed_fields, 4),
    # After the uint8 and the nested table's offset
    ("TableWriter.set_fields() of a nested table", _nested_fields, 13),
    ("TableWriter.write_fields()", _message_fields, 4),
    ("TableBuilder.set_float16_array()", _builder_array, 8),
    ("TableWriter.set_float16_array()", _writer_array, 8),
    ("TableWriter.set_float16_array() of an iterator", _writer_iterator, 8),
]


def _builder_floats(values: Any) -> bytes:
    builder = TableBuilder(1)
    builder.set_float16_array(values)
    return bytes(builder.bytes())


def _writer_floats(values: Any) -> bytes:
    writer = TableWriter(1)
    writer.set_float16_array(0, values)
    return bytes(writer.bytes())


class _ReplacingFloat:
    """A value that converts to 1.0, as ``float()`` takes it, and replaces the
    items of the list that holds it after it with 1.0s as it's converted"""

    def __init__(self, values: list[Any]) -> None:
        self.values = values

    def __float__(self) -> float:
        self.values[1:] = [1.0] * (len(self.values) - 1)
        return 1.0


class NanOnce:
    """A real number whose first conversion to a float returns ``nan``, and
    every later one 1.0"""

    def __init__(self, nan: float) -> None:
        self.converted = False
        self.nan = nan

    def __float__(self) -> float:
        if self.converted:
            return 1.0
        self.converted = True
        return self.nan


class TestWrites(unittest.TestCase):
    @given(one_of(floats(), integers(-(2**1000), 2**1000)))
    @example(65520).via("an int of the overflow, which struct rejects")
    @example(-70000).via("a negative int past it")
    @example(2049).via("an int that ties")
    def test_rounds_any_float_to_the_nearest_float16_ties_to_even(
        self, value: float
    ) -> None:
        expected = float16_bytes_of(float(value))

        for name, write, at in WRITES:
            self.assertEqual(write(value)[at : at + 2], expected, name)
        self.assertEqual(float16_bits(value).to_bytes(2, "little"), expected)

    def test_writes_the_limits_of_the_conversion(self) -> None:
        for value, bits in LIMITS:
            for name, write, at in WRITES:
                with self.subTest(name, value=value):
                    written = write(value)[at : at + 2]
                    self.assertEqual(written, bits.to_bytes(2, "little"))

    def test_writes_any_nan_as_the_quiet_nan_of_its_sign(self) -> None:
        for nan in NANS:
            sign = struct.pack("<d", nan)[7] & 0x80
            for name, write, at in WRITES:
                with self.subTest(name, nan=struct.pack(">d", nan).hex()):
                    written = write(nan)[at : at + 2]
                    self.assertEqual(written, bytes([0, 0x7E | sign]))

    def test_writes_nans_as_quiet_nans_when_a_values_conversion_changes_the_list(
        self,
    ) -> None:
        """A value of a type other than ``float`` runs Python code as it's
        converted, which may change the list that holds it, and the elements
        after it are then written as they were before or after. Either way,
        each NaN is written as the quiet NaN of its sign."""
        writes = [("TableBuilder", _builder_floats), ("TableWriter", _writer_floats)]
        for nan in NANS:
            sign = struct.pack("<d", nan)[7] & 0x80
            for name, serialize in writes:
                with self.subTest(name, nan=struct.pack(">d", nan).hex()):
                    values: list[Any] = [nan] * 4
                    values[0] = _ReplacingFloat(values)
                    # After the root offset and the count
                    written = set(struct.iter_unpack("<H", serialize(values)[8:]))
                    self.assertIn(
                        written, [{(0x3C00,), ((0x7E | sign) << 8,)}, {(0x3C00,)}]
                    )

    def test_writes_a_nan_as_the_quiet_nan_when_its_conversion_changes(
        self,
    ) -> None:
        """An array's item that struct packs isn't converted to a float again,
        so that the NaN that its first conversion returns, with a payload that
        struct's format e keeps, is written as the quiet NaN, whatever a later
        one would return"""
        expected = struct.pack("<3H", 0x4000, 0x7E00, 0x4200)
        writes = [
            ("TableBuilder.set_float16_array()", _builder_floats),
            ("TableWriter.set_float16_array()", _writer_floats),
        ]

        for container in [list, tuple]:
            for name, write in writes:
                with self.subTest(name, container=container.__name__):
                    values = container([2.0, NanOnce(NANS[2]), 3.0])
                    self.assertEqual(write(values)[8:], expected)

        # A value that overflows has every value converted again, as array()
        # converts it, which may write a later conversion, but not a payload
        either = [struct.pack("<2H", bits, 0x7C00) for bits in (0x7E00, 0x3C00)]
        for name, write in writes:
            with self.subTest(name, overflow=65520.0):
                self.assertIn(write([NanOnce(NANS[2]), 65520.0])[8:], either)

    def test_rounds_a_float_once_straight_to_a_float16(self) -> None:
        """A float64 just above halfway between two float16s rounds up, which
        rounding it to a float32 first, halfway, and then to even, wouldn't"""
        value = 1 + 2.0**-11 + 2.0**-40
        self.assertEqual(struct.unpack("<f", struct.pack("<f", value))[0], 1 + 2**-11)

        for name, write, at in WRITES:
            self.assertEqual(write(value)[at : at + 2], b"\x01\x3c", name)

    def test_writes_a_buffer_of_float16s_as_its_bits(self) -> None:
        """Even a NaN's payload, which no conversion keeps"""
        bits = array("H", [0x3C00, 0x7C01, 0xFE01, 0x8000, 0x0001])
        float16s = float16_view(bits)

        builder = TableBuilder(1)
        builder.set_float16_array(float16s)
        writer = TableWriter(1)
        writer.set_float16_array(0, float16s)

        for written in [bytes(builder.bytes()), bytes(writer.bytes())]:
            self.assertEqual(written[8:], struct.pack("<5H", *bits))

    def test_rounds_the_elements_of_buffers_of_other_floats(self) -> None:
        values = [1.0009765625, 65520.0, -0.0, 0.1]
        expected = b"".join(map(float16_bytes_of, values))

        for buffer in [array("d", values), array("f", values)]:
            with self.subTest(format=buffer.typecode):
                writer = TableWriter(1)
                writer.set_float16_array(0, buffer)
                self.assertEqual(bytes(writer.bytes())[8:], expected)

    def test_writes_empty_arrays_aligned_to_2(self) -> None:
        builder = TableBuilder(3)
        builder.set_uint8(7)
        builder.set_float16_array([])
        builder.set_float16_array(array("d"))

        # A byte of padding after the uint8 aligns the elements, after their
        # counts, to 2
        self.assertEqual(
            bytes(builder.bytes()),
            bytes(
                [12, 0, 0, 0, 14, 0, 0, 0, 18, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0]
            ),
        )

    def test_swaps_each_elements_bytes_on_big_endian_hosts(self) -> None:
        bits = array("H", [0x3C00, 0x7E00])

        # The host's own order is little-endian, so each element's bytes come
        # out reversed, from floats and from a buffer of float16s alike
        with big_endian_host():
            builder = TableBuilder(2)
            builder.set_float16_array([1.0, float("nan")])
            builder.set_float16_array(float16_view(bits))
            serialized = bytes(builder.bytes())

            reader = TableReader(serialized)
            read = reader.get_float16_array(reader.root_offset(0))

        self.assertEqual(serialized[12:16], b"\x3c\x00\x7e\x00")
        self.assertEqual(serialized[20:24], b"\x3c\x00\x7e\x00")
        self.assertEqual(read.format, "e")
        self.assertEqual(struct.pack("<2e", *read), b"\x00\x3c\x00\x7e")

    def test_raises_for_values_that_arent_real_numbers(self) -> None:
        """A scalar raises ValueError, as a float32 does, ``float16_bits()``
        struct's error, and an array the error of ``array("d")``"""
        values: list[Any] = ["1.5", None, 10**400]
        for value in values:
            with self.subTest(value=value):
                with self.assertRaises(ValueError):
                    _writer_scalar(value)
                with self.assertRaises(ValueError):
                    _builder_scalar(value)
                with self.assertRaises(struct.error):
                    float16_bits(value)

        cases: list[tuple[Any, type[Exception]]] = [
            ("1.5", TypeError),
            (None, TypeError),
            (10**400, OverflowError),
        ]
        for value, error in cases:
            with self.subTest(value=value), self.assertRaises(error):
                _writer_array(value)
            with self.subTest(value=value), self.assertRaises(error):
                _builder_array(value)


class TestReads(unittest.TestCase):
    def test_widens_every_float16_exactly(self) -> None:
        """Every one of the 65,536 float16s, read by the array getter, and at
        an odd position by the scalar getter and with ``FixedFields``,
        widens to the float that struct widens it to, a NaN to a NaN"""
        bits = struct.pack("<65536H", *range(65536))
        expected = [
            struct.pack("<d", value) for value in struct.unpack("<65536e", bits)
        ]

        # The array's offset, its count and its elements
        data = struct.pack("<2I", 4, 65536) + bits
        read = TableReader(data).get_float16_array(4)
        self.assertEqual(read.format, "e")
        self.assertEqual([struct.pack("<d", value) for value in read], expected)

        # The offsets of a uint8 and a float16, the uint8, and the float16
        fields = FixedFields(2, "B", "e")
        table = bytearray(struct.pack("<2IB", 8, 9, 7) + bytes(2))
        for index in range(65536):
            table[9:] = bits[2 * index : 2 * index + 2]
            reader = TableReader(bytes(table))
            values = reader.get_fields(0, fields)
            self.assertIsNotNone(values)
            for value in [reader.get_float16(9), cast(tuple[Any, ...], values)[1]]:
                if struct.pack("<d", value) != expected[index]:
                    self.fail(f"{index:#06x} read as {value!r}")


if __name__ == "__main__":
    unittest.main()
