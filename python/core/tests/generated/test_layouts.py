"""The code generated from ``schemas/layouts.tafla``, of the same fields in
the layouts that the other schemas don't declare: the longest table that
each offset type addresses, beyond the properties of every message in
``test_messages.py``, and pages of an offset type of their own, as a field
and in vectors of their own offset type and of another, aligned and not."""

import unittest
from typing import Any

from hypothesis import given
from hypothesis.strategies import (
    SearchStrategy,
    binary,
    deferred,
    fixed_dictionaries,
    floats,
    integers,
    lists,
    none,
    one_of,
    text,
)

from tafla import BuildError, DecodeError, TableLayout, TableReader
from tests.generated import SETTINGS
from tests.generated.descriptions import (
    layout,
    message as root_table,
    string,
    typed_array,
)
from tests.generated.layouts import layouts
from tests.generated.messages import MESSAGES
from tests.suite import SUITES
from tests.tables import LONGEST, Description, build_table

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


# Pages as ``layouts.Page.write()`` takes them, with pages of their own, one
# level deep, so that most fit their 255 bytes
# A NaN's description is its name, which has no sign or payload to compare
_FLOATS = floats(allow_nan=False)
_LEAVES: SearchStrategy[Any] = fixed_dictionaries(
    {"values": lists(_FLOATS, max_size=3)},
    optional={"label": one_of(none(), text(max_size=8))},
)
PAGES: SearchStrategy[Any] = deferred(
    lambda: fixed_dictionaries(
        {"values": lists(_FLOATS, max_size=3)},
        optional={
            "label": one_of(none(), text(max_size=8)),
            "children": one_of(none(), lists(_LEAVES, max_size=3)),
        },
    )
)

_PAGE_LAYOUT = layout(offset_type="uint8")


def describe_page(page: Any) -> Description:
    """A page as ``tests/tables.py`` builds it: from a builder, with uint8
    offsets, with an absent field for each that the page leaves out, and
    with its children aligned, as the schema declares them"""
    label, children = page.get("label"), page.get("children")
    fields = [
        typed_array("float64", page["values"]),
        {"type": "absent"} if label is None else string(label),
        {"type": "absent"}
        if children is None
        else describe_pages(children, aligned=True),
    ]
    return {"from": "builder", "table": {"layout": _PAGE_LAYOUT, "fields": fields}}


def describe_pages(pages: list[Any], *, aligned: bool) -> Description:
    """A vector of pages, aligned to their arrays of float64 or not"""
    vector = {"type": "vector", "items": [describe_page(page) for page in pages]}
    if aligned:
        vector["alignment"] = 8

    return vector


def describe_batch(tag: int, pages: list[Any], tail: int) -> Description:
    fields = [
        {"type": "uint8", "value": tag},
        describe_pages(pages, aligned=True),
        {"type": "uint8", "value": tail},
    ]
    return root_table(layout(sized=True, offset_type="uint16"), fields)


def describe_small_batch(first: Any, pages: list[Any]) -> Description:
    fields = [
        {"type": "table", **describe_page(first)},
        describe_pages(pages, aligned=False),
    ]
    return root_table(layout(offset_type="uint8"), fields)


def outcome(call: Any) -> object:
    """The bytes that a write returns, or the class of the error that it
    raises for a table too long for its offset type"""
    try:
        return bytes(call())
    except ValueError as error:
        return type(error)


def read_page(page: layouts.Page) -> object:
    """What every getter of a page reads, its children's included, each as
    its value or the class of ``DecodeError``, and nothing else"""

    def read(getter: Any) -> object:
        try:
            value = getter()
        except DecodeError:
            return DecodeError
        if isinstance(value, memoryview):
            return value.tobytes()
        if isinstance(value, layouts.PageVector):
            return read_pages(value)
        return value

    return [read(page.values), read(page.label), read(page.children)]


def read_pages(pages: layouts.PageVector) -> object:
    """Every page of a vector, by index and in order, which read the same"""
    by_index = [read_item(pages, index) for index in range(len(pages))]
    try:
        in_order: object = [read_page(page) for page in pages]
    except DecodeError:
        in_order = DecodeError

    return by_index, in_order


def read_item(pages: layouts.PageVector, index: int) -> object:
    try:
        return read_page(pages[index])
    except DecodeError:
        return DecodeError


class TestNestedOffsetTypes(unittest.TestCase):
    def test_reads_and_writes_aligned_pages_with_their_own_offset_type(self) -> None:
        pages: list[Any] = [
            {"values": [1.5], "label": "a", "children": []},
            {
                "values": [],
                "label": "",
                "children": [{"values": [-2.0], "label": "bc", "children": []}],
            },
        ]
        data = layouts.Batch.serialize(tag=7, tail=9, pages=pages)
        built = build_table(describe_batch(7, pages, 9)).bytes()
        self.assertEqual(bytes(data), bytes(built))
        self.assertEqual(
            bytes(data), SUITES["conformance"].bytes_of("valid/aligned-pages.bin")
        )

        batch = layouts.Batch(data)
        self.assertEqual([batch.tag(), batch.tail()], [7, 9])
        read = batch.pages()
        self.assertEqual([page.label() for page in read], ["a", ""])
        self.assertEqual(read[0].values().tolist(), [1.5])
        children = read[-1].children()
        assert children is not None
        self.assertEqual(children[0].label(), "bc")
        self.assertEqual(children[0].values().tolist(), [-2.0])

    def test_every_aligned_page_starts_at_a_multiple_of_8(self) -> None:
        """From the start of the table that holds its vector: the batch for
        its pages, and a page for its children. Only the last of each is
        followed by no padding."""
        child: layouts.PageFields = {"values": [0.5], "label": "abc"}
        pages: list[layouts.PageFields] = [
            {"values": [1.5], "label": "a", "children": [child, child]},
            {"values": [], "label": "bc"},
            {"values": [2.5], "label": "def"},
        ]
        data = layouts.Batch.serialize(tag=7, tail=9, pages=pages)

        reader = layouts.Batch(data)._reader
        vector = reader.root_offset(1)
        starts = [reader.get_vector_offset(vector, index) for index in range(3)]
        self.assertEqual([start % 8 for start in starts], [0, 0, 0])
        # The last page ends with its label, three bytes after its length,
        # and then the tail follows, without padding
        self.assertEqual(reader.root_offset(2), len(data) - 1)
        self.assertEqual(bytes(data[-5:]), b"\x03def\x09")

        # The first page's children count from the page's own start
        item = reader.get_vector_item(vector, 3, 0)
        page = TableReader(item, TableLayout(offset_type="uint8"))
        children = page.root_offset(2)
        child_starts = [page.get_vector_offset(children, index) for index in range(2)]
        self.assertEqual([start % 8 for start in child_starts], [0, 0])
        # The last child ends the page, whose end counts the zeros that pad
        # the next page
        content = bytes(item).rstrip(b"\x00")
        self.assertEqual(content[-4:], b"\x03abc")
        self.assertEqual(len(item), len(content) + -len(content) % 8)

        self.assertEqual(
            [each.values().tolist() for each in layouts.Batch(data).pages()],
            [[1.5], [], [2.5]],
        )

    def test_an_aligned_page_cut_short_fails_to_read_its_values(self) -> None:
        cut = SUITES["conformance"].bytes_of("invalid/aligned-page-cut-short.bin")
        pages = layouts.Batch(cut).pages()
        with self.assertRaises(DecodeError):
            pages[0].values()
        with self.assertRaises(DecodeError):
            next(iter(pages)).values()

    def test_a_page_of_another_offset_type_is_read_up_to_its_end(self) -> None:
        """The first page's end, moved to before its label, leaves the label
        within the message, but outside the page"""
        data = bytearray(
            layouts.Batch.serialize(
                tag=7, tail=9, pages=[{"values": [1.5], "label": "a"}, {"values": []}]
            )
        )
        # The vector follows the header's four slots, the tag, and a byte
        # that pads the first page to 16, after the count and two ends. The
        # page is three offsets, the array's count after four bytes of
        # padding, its element, and the label, and its end counts the six
        # bytes that pad the next page to 40 too.
        vector, page = 10, 16
        self.assertEqual(
            int.from_bytes(data[vector + 2 : vector + 4], "little"), 6 + 24
        )
        data[vector + 2 : vector + 4] = (6 + 16).to_bytes(2, "little")
        self.assertEqual(data[page + 16 : page + 18], b"\x01a")

        pages = layouts.Batch(data).pages()
        for first in (pages[0], next(iter(pages))):
            self.assertEqual(first.values().tolist(), [1.5])
            with self.assertRaises(DecodeError):
                first.label()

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

    def test_a_pages_limit_is_its_own_offset_types_and_not_its_parents(self) -> None:
        """A page of no values is its three offsets, the array's count after
        four bytes of padding, and then its label after its length. The byte
        that pads the next page after a page of 255 bytes counts in the
        batch's length, and not in the page's."""

        def write(length: int) -> int:
            data = layouts.Batch.serialize(
                tag=7,
                tail=9,
                pages=[{"values": [], "label": "a" * length}, {"values": []}],
            )
            return len(data)

        # The header, tag, a byte of padding, count and ends, a page of 255
        # bytes, a byte of padding, a page of 8, and the tail
        self.assertEqual(write(246), 9 + 1 + 6 + 255 + 1 + 8 + 1)
        with self.assertRaises(BuildError) as raised:
            write(247)
        self.assertEqual(
            (raised.exception.length, raised.exception.offset_type), (256, "uint8")
        )

        # A page that fits, in a table of uint8 offsets that then doesn't
        page: layouts.PageFields = {"values": [], "label": "a" * 246}
        with self.assertRaises(BuildError):
            layouts.SmallBatch.serialize(first={"values": []}, pages=[page])
        with self.assertRaises(BuildError):
            layouts.SmallBatch.serialize(first=page, pages=[])

    @SETTINGS
    @given(integers(0, 255), lists(PAGES, max_size=3), integers(0, 255))
    def test_writes_a_batch_as_table_builder_writes_it_or_fails_as_it_fails(
        self, tag: int, pages: list[Any], tail: int
    ) -> None:
        written = outcome(
            lambda: layouts.Batch.serialize(tag=tag, pages=pages, tail=tail)
        )
        built = outcome(lambda: build_table(describe_batch(tag, pages, tail)).bytes())
        self.assertEqual(written, built)

    @SETTINGS
    @given(PAGES, lists(PAGES, max_size=2))
    def test_writes_a_small_batch_as_table_builder_writes_it_or_fails_as_it_fails(
        self, first: Any, pages: list[Any]
    ) -> None:
        written = outcome(
            lambda: layouts.SmallBatch.serialize(first=first, pages=pages)
        )
        built = outcome(lambda: build_table(describe_small_batch(first, pages)).bytes())
        self.assertEqual(written, built)

    @SETTINGS
    @given(
        lists(PAGES, min_size=1, max_size=3),
        integers(min_value=0),
        binary(min_size=1, max_size=24),
        integers(min_value=0),
        binary(max_size=24),
        binary(max_size=24),
    )
    def test_a_page_of_another_offset_type_reads_the_same_whatever_follows_it(
        self,
        pages: list[Any],
        chosen: int,
        corruption: bytes,
        at: int,
        after: bytes,
        other: bytes,
    ) -> None:
        """Bytes corrupted within a page read as values or raise
        ``DecodeError``, and as the same whatever the bytes after the page"""
        try:
            data = bytearray(layouts.Batch.serialize(tag=1, pages=pages, tail=2))
        except BuildError:
            return

        index = chosen % len(pages)
        reader = layouts.Batch(data)._reader
        vector = reader.root_offset(1)
        start = reader.get_vector_item_offset(vector, len(pages), index)
        # The page's end, from the vector's start, in the uint16 after the
        # vector's count and the ends of the pages before it
        slot = vector + (index + 1) * 2
        end = vector + int.from_bytes(data[slot : slot + 2], "little")
        self.assertEqual(
            end - start, len(reader.get_vector_item(vector, len(pages), index))
        )
        if start == end:
            return

        at = start + at % (end - start)
        corruption = corruption[: end - at]
        data[at : at + len(corruption)] = corruption

        reads = []
        for rest in (bytes(data[end:]), after, other):
            followed = bytes(data[:end]) + rest
            reads.append(read_item(layouts.Batch(followed).pages(), index))

        self.assertEqual(reads[1], reads[0])
        self.assertEqual(reads[2], reads[0])


if __name__ == "__main__":
    unittest.main()
