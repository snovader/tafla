import pickle
import sys
import unittest
from collections.abc import Callable, Generator
from contextlib import contextmanager

from tafla import DecodeError, DecodeErrorKind, TableReader


@contextmanager
def _int_max_str_digits(limit: int) -> Generator[None]:
    """Sets the most digits that Python converts an integer to or from"""
    previous = sys.get_int_max_str_digits()
    sys.set_int_max_str_digits(limit)
    try:
        yield
    finally:
        sys.set_int_max_str_digits(previous)


class TestDecodeError(unittest.TestCase):
    def test_is_a_value_error(self) -> None:
        self.assertIsInstance(DecodeError("message"), ValueError)

    def test_has_no_kind_when_built_from_a_message(self) -> None:
        """As the code that tafla-gen generates raises it for a version"""
        error = DecodeError("message")

        self.assertIsNone(error.kind)
        self.assertIsNone(error.position)

    def test_pickles_with_its_kind_and_numbers(self) -> None:
        error = DecodeError.item_ends_before_start(position=12, end=11)
        unpickled = pickle.loads(pickle.dumps(error))

        self.assertEqual(str(unpickled), str(error))
        self.assertEqual(unpickled.kind, DecodeErrorKind.ITEM_ENDS_BEFORE_START)
        self.assertEqual((unpickled.position, unpickled.end), (12, 11))

    def test_names_each_kind_and_its_numbers_in_its_message(self) -> None:
        """The suite describes each error by its kind and numbers, and these
        its messages"""
        cases: list[tuple[bytes, Callable[[TableReader], object], str]] = [
            (
                bytes(8),
                lambda reader: reader.get_float64(4),
                "Read exceeds the supplied buffer: 8 bytes at 4 of 8",
            ),
            (
                bytes([1, 0, 0, 0, 0x80]),
                lambda reader: reader.get_string(0),
                "The string at 0 isn't valid UTF-8",
            ),
            (
                bytes([2, 0, 0, 0, 11, 0, 0, 0, 12, 0, 0, 0]),
                lambda reader: reader.get_vector_offset(0, 0),
                "The vector item at 12 ends before it starts, at 11",
            ),
        ]

        for data, read, message in cases:
            with self.subTest(message=message):
                with self.assertRaises(DecodeError) as raised:
                    read(TableReader(data))
                self.assertEqual(str(raised.exception), message)

    def test_raises_at_negative_positions_and_sizes(self) -> None:
        """A negative position would otherwise count from the end"""
        reader = TableReader(bytes(8))

        reads: list[tuple[str, Callable[[], object], int, int]] = [
            ("get_float16", lambda: reader.get_float16(-2), -2, 2),
            ("get_int64", lambda: reader.get_int64(-1), -1, 8),
            ("get_uint32", lambda: reader.get_uint32(-4), -4, 4),
            ("field_offset", lambda: reader.field_offset(-8, 0), -8, 4),
            ("get_struct", lambda: reader.get_struct(-1, 1), -1, 1),
            ("get_struct", lambda: reader.get_struct(4, -1), 4, -1),
        ]

        for name, get, position, byte_length in reads:
            with self.subTest(read=name), self.assertRaises(DecodeError) as raised:
                get()
            self.assertEqual(raised.exception.kind, DecodeErrorKind.OUT_OF_RANGE)
            self.assertEqual(
                (raised.exception.position, raised.exception.byte_length),
                (position, byte_length),
            )

    def test_raises_at_positions_beyond_a_c_ssize_t_and_the_digit_limit(
        self,
    ) -> None:
        """struct takes positions as a C ssize_t, and once raised OverflowError
        for a larger one. Formatting a position of more digits than Python
        converts, 4,300 by default, once raised ValueError."""
        reader = TableReader(bytes(8))

        reads: list[tuple[str, Callable[[int], object]]] = [
            ("get_uint32", reader.get_uint32),
            ("get_float64", reader.get_float64),
            ("get_float16", reader.get_float16),
            ("get_string", reader.get_string),
            ("get_int16_array", reader.get_int16_array),
            ("get_float16_array", reader.get_float16_array),
            ("get_bool_array", reader.get_bool_array),
            ("get_vector_offsets", reader.get_vector_offsets),
            ("root_offset", reader.root_offset),
            ("field_offset", lambda position: reader.field_offset(position, 0)),
            ("field_offset", lambda index: reader.field_offset(0, index)),
        ]

        for position in [2**63, 2**100, -(2**100), 2**15000, -(2**15000)]:
            for name, get in reads:
                with (
                    # Reports the bit length, which a failure can format
                    self.subTest(read=name, bits=position.bit_length()),
                    self.assertRaisesRegex(
                        DecodeError, "Read exceeds the supplied buffer"
                    ),
                ):
                    get(position)

    def test_gives_positions_and_lengths_beyond_64_bits_by_their_bit_length(
        self,
    ) -> None:
        """Whatever the digit limit, which callers can lower to 640"""
        reader = TableReader(bytes(8))

        cases: list[tuple[Callable[[], object], str]] = [
            (
                lambda: reader.get_uint32(2**64 - 1),
                "4 bytes at 18446744073709551615 of 8",
            ),
            (lambda: reader.get_uint32(2**64), "4 bytes at <65-bit integer> of 8"),
            (
                lambda: reader.get_uint32(-(2**64) + 1),
                "4 bytes at -18446744073709551615 of 8",
            ),
            (
                lambda: reader.get_uint32(-(2**64)),
                "4 bytes at <negative 65-bit integer> of 8",
            ),
            (
                lambda: reader.get_float64(2**15000),
                "8 bytes at <15001-bit integer> of 8",
            ),
            (
                lambda: reader.get_struct(0, 2**15000),
                "<15001-bit integer> bytes at 0 of 8",
            ),
        ]

        with _int_max_str_digits(640):
            for read, range_ in cases:
                with (
                    self.subTest(range=range_),
                    self.assertRaisesRegex(DecodeError, f"Read exceeds .*: {range_}$"),
                ):
                    read()

    def test_gives_the_unicode_decode_error_of_a_string_as_its_cause(self) -> None:
        reader = TableReader(bytes([1, 0, 0, 0, 0x80]))

        with self.assertRaises(DecodeError) as context:
            reader.get_string(0)

        self.assertIsInstance(context.exception.__cause__, UnicodeDecodeError)

    def test_rejects_counts_before_allocating_for_them_or_viewing_their_bytes(
        self,
    ) -> None:
        reader = TableReader((2**32 - 1).to_bytes(4, "little") + bytes(4))

        reads: list[tuple[str, Callable[[], object]]] = [
            ("get_vector_length", lambda: reader.get_vector_length(0)),
            ("get_vector_offsets", lambda: reader.get_vector_offsets(0)),
            ("get_vector", lambda: reader.get_vector(0)),
            ("get_struct_array", lambda: reader.get_struct_array(0, 8)),
            ("get_bool_array", lambda: reader.get_bool_array(0)),
            ("get_float16_array", lambda: reader.get_float16_array(0)),
        ]

        for name, get in reads:
            with self.subTest(read=name), self.assertRaises(DecodeError):
                get()


if __name__ == "__main__":
    unittest.main()
