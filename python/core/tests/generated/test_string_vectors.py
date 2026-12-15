"""The vectors of strings of the code generated from
``schemas/all_types.tafla``, whose getters return a ``StringVector``, and
whose ``fields()``, ``field_values()`` and writers take lists of strings:
what holds beyond the properties of every message in ``test_messages.py``."""

import unittest

from tafla import DecodeError, TableReader
from tests.generated.all_types.all_types import NarrowStringVectors, StringVectors


class TestStringVectors(unittest.TestCase):
    def test_raises_value_error_for_narrow_string_vectors_too_long_for_uint16(
        self,
    ) -> None:
        names = ["a" * 0x8000, "b" * 0x8000]

        with self.assertRaisesRegex(ValueError, "too long for uint16 offsets"):
            NarrowStringVectors.serialize(names=names, count=0)
        with self.assertRaisesRegex(ValueError, "too long for uint16 offsets"):
            NarrowStringVectors.serialize_values(names, 0)

    def test_raises_decode_error_for_a_tag_that_isnt_valid_utf8_and_reads_the_others(
        self,
    ) -> None:
        data = bytearray(
            StringVectors.serialize(
                id=1, tags=["ok", "bad"], labels={"values": []}, entries=[]
            )
        )
        # The second tag's first byte, after the count, two ends and "ok"
        reader = TableReader(bytes(data))
        data[reader.root_offset(1) + 3 * 4 + 2] = 0xC0
        tags = StringVectors(data).tags()

        self.assertEqual(tags[0], "ok")
        with self.assertRaises(DecodeError):
            tags[1]
        with self.assertRaises(DecodeError):
            tags.tolist()
        with self.assertRaises(DecodeError):
            StringVectors(data).field_values()


if __name__ == "__main__":
    unittest.main()
