"""The code generated from ``schemas/layouts.tafla``, of the same fields in
the layouts that the other schemas don't declare: the longest table that
each offset type addresses, beyond the properties of every message in
``test_messages.py``."""

import unittest

from tafla import BuildError, DecodeError
from tests.generated.layouts import layouts
from tests.generated.messages import MESSAGES
from tests.suite import CONFORMANCE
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


class TestNestedLayouts(unittest.TestCase):
    def test_reads_and_writes_aligned_pages_with_their_own_offsets(self) -> None:
        data = layouts.Batch.serialize(
            tag=7,
            tail=9,
            pages=[
                {"values": [1.5], "label": "a", "children": []},
                {
                    "values": [],
                    "label": "",
                    "children": [{"values": [-2.0], "label": "bc", "children": []}],
                },
            ],
        )
        self.assertEqual(data, (CONFORMANCE / "valid/aligned-pages.bin").read_bytes())
        pages = layouts.Batch(data).pages()
        self.assertEqual([page.label() for page in pages], ["a", ""])
        children = pages[-1].children()
        assert children is not None
        self.assertEqual(children[0].label(), "bc")

        cut = (CONFORMANCE / "invalid/aligned-page-cut-short.bin").read_bytes()
        pages = layouts.Batch(cut).pages()
        with self.assertRaises(DecodeError):
            pages[0].values()
        with self.assertRaises(DecodeError):
            next(iter(pages)).values()

    def test_reads_a_page_with_its_parents_offset_type_in_place(self) -> None:
        data = bytearray(
            layouts.SmallBatch.serialize(
                first={"values": []}, pages=[{"values": [1.5]}]
            )
        )
        data[data[1] + 1] = 2 + 8
        pages = layouts.SmallBatch(data).pages()
        self.assertEqual(pages[0].values().tolist(), [1.5])
        self.assertEqual(next(iter(pages)).values().tolist(), [1.5])

    def test_padding_after_a_full_page_counts_only_towards_the_parent(self) -> None:
        def write(length: int) -> int:
            data = layouts.Batch.serialize(
                tag=7,
                tail=9,
                pages=[{"values": [], "label": "a" * length}, {"values": []}],
            )
            return len(data)

        self.assertEqual(write(246), 16 + 256 + 8 + 1)
        with self.assertRaises(BuildError):
            write(247)
        with self.assertRaises(BuildError):
            layouts.SmallBatch.serialize(
                first={"values": []}, pages=[{"values": [], "label": "a" * 246}]
            )


if __name__ == "__main__":
    unittest.main()
