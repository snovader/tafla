"""The code generated from ``schemas/layouts.tafla``, of the same fields in
the layouts that the other schemas don't declare: the longest table that
each offset type addresses, beyond the properties of every message in
``test_messages.py``."""

import unittest

from tests.generated.layouts import layouts
from tests.generated.messages import MESSAGES
from tests.tables import LONGEST

_LAYOUTS = [
    message for message in MESSAGES if message.reader.__module__ == layouts.__name__
]


class TestLimits(unittest.TestCase):
    def test_writes_the_longest_table_that_uint8_and_uint16_offsets_address_and_rejects_longer(
        self,
    ) -> None:
        values = [1, 0xFFFF]

        for message in _LAYOUTS:
            if message.offset_type == "uint32":
                continue

            with self.subTest(message.name):
                # A table of this message ends with its values, an array of
                # uint16 aligned to 2 from the table's start, so its length is
                # even: the longest is one short of the largest length, which
                # is odd, and two more bytes of name make it one too long
                longest = LONGEST[message.offset_type] - 1
                shortest = len(message.reader.serialize(id=1, name="", values=values))
                name = "a" * (longest - shortest)

                data = message.reader.serialize(id=1, name=name, values=values)
                self.assertEqual(len(data), longest)
                self.assertEqual(
                    message.read(data), {"id": 1, "name": name, "values": values}
                )

                with self.assertRaises(ValueError):
                    message.reader.serialize(id=1, name=f"{name}aa", values=values)


if __name__ == "__main__":
    unittest.main()
