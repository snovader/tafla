"""The code generated from ``schemas/shapes.tafla``: what holds for one of its
messages or structs, beyond the properties of every message in
``test_messages.py`` and of every struct in ``test_structs.py``."""

import unittest
from collections.abc import Callable
from functools import partial
from typing import Any

from hypothesis import given
from hypothesis.strategies import binary, one_of

from tafla import DecodeError, TableReader
from tests.generated import SETTINGS
from tests.generated.byte_strategies import Overwrite, Truncation, corruptions
from tests.generated.expectations import until_decode_error
from tests.generated.messages import REFLECTION, Message
from tests.generated.shapes.shapes import (
    Item,
    ItemFields,
    ItemList,
    Sample,
)

_ITEM_LIST = Message(ItemList)


def _read_item(item: Item) -> dict[str, Any]:
    return REFLECTION.read(item, ItemFields)


class TestItemList(unittest.TestCase):
    @SETTINGS
    @given(_ITEM_LIST.fields(), corruptions)
    def test_reads_each_item_of_a_corrupted_item_list_by_index_as_its_offset_finds_it(
        self, fields: Any, corruption: Truncation | Overwrite
    ) -> None:
        """The view reads each item from the count that it checked once, which
        reads the same values, DecodeError or IndexError as reading the count
        for each item"""
        data = corruption.apply(bytes(ItemList.serialize(**fields)))

        self.assertEqual(_items_by_index(data), _items_by_offset(data))

    @SETTINGS
    @given(binary(max_size=64))
    def test_reads_each_item_of_arbitrary_bytes_by_index_as_its_offset_finds_it(
        self, data: bytes
    ) -> None:
        self.assertEqual(_items_by_index(data), _items_by_offset(data))

    @SETTINGS
    @given(_ITEM_LIST.fields(), one_of(corruptions, binary(max_size=0)))
    def test_iterates_over_the_items_values_reading_each_when_it_reaches_it(
        self, fields: Any, corruption: Truncation | Overwrite | bytes
    ) -> None:
        """An item's leading fields are of fixed size, so its vector's
        ``iter_field_values()`` reads each item when it reaches it, and reads
        the items before one that it can't read, as reading them by index
        does, rather than every item's end first, as iterating the view
        does"""
        data = bytes(ItemList.serialize(**fields))
        if not isinstance(corruption, bytes):
            data = corruption.apply(data)
        try:
            view = ItemList(data).items()
        except DecodeError:
            return

        self.assertEqual(
            until_decode_error(view.iter_field_values()),
            until_decode_error(
                view[index].field_values() for index in range(len(view))
            ),
        )

    def test_reads_an_item_in_place_past_its_end_within_the_bytes_of_its_item_list(
        self,
    ) -> None:
        item: ItemFields = {"value": 1.5, "pair": {"first": 2.5, "second": 3.5}}
        data = bytearray(ItemList.serialize(items=[item]))
        # The vector at 4 holds its count and the item's end, 36, and then the
        # item at 12: its two offsets, its value at 20 and its Pair at 24. An
        # end of 16 leaves the item only its offsets, which point past it.
        self.assertEqual(data[8:12], (36).to_bytes(4, "little"))
        data[8:12] = (16).to_bytes(4, "little")
        item_list = ItemList(data)

        self.assertEqual(_ITEM_LIST.read(data), {"items": [item]})
        self.assertEqual(_read_item(item_list.items()[0]), item)

    def test_raises_decode_error_for_a_corrupted_item_when_its_read_not_before(
        self,
    ) -> None:
        items: list[ItemFields] = [
            {"value": 1.5, "pair": {"first": 2.5, "second": 3.5}},
            {"value": 4.5, "pair": {"first": 5.5, "second": 6.5}},
        ]
        data = bytearray(ItemList.serialize(items=items))
        # The vector at 4 holds its count and the items' ends, the second's at
        # 12, which is made to end past the bytes
        data[12:16] = (len(data) - 3).to_bytes(4, "little")

        # The getter reads the count and checks that the ends lie within the
        # bytes, and the view reads the first item alone
        view = ItemList(data).items()
        self.assertEqual(len(view), 2)
        self.assertEqual(_read_item(view[0]), items[0])
        with self.assertRaises(DecodeError):
            view[1]
        # Iterating reads every item's end before it reads any
        with self.assertRaises(DecodeError):
            list(view)

    def test_rejects_a_count_that_no_longer_fits_when_reading_all_items(self) -> None:
        data = bytearray(ItemList.serialize(items=[]))
        item_list = ItemList(data)
        items = item_list.items()

        # The empty vector at 4 has room for its count alone.
        data[4] = 1
        with self.assertRaises(DecodeError):
            item_list.fields()
        with self.assertRaises(DecodeError):
            items.fields()

    def test_reads_reversed_offsets_in_a_nested_pair(self) -> None:
        item: ItemFields = {"value": 1.5, "pair": {"first": 2.5, "second": 3.5}}
        data = bytearray(ItemList.serialize(items=[item]))
        item_list = ItemList(data)
        items = item_list.items()

        # The Pair at 24 still points to both floats, in the opposite order.
        data[24:28], data[28:32] = data[28:32], data[24:28]
        expected = [{"value": 1.5, "pair": {"first": 3.5, "second": 2.5}}]
        self.assertEqual(item_list.fields(), {"items": expected})
        self.assertEqual(items.fields(), expected)


class TestSample(unittest.TestCase):
    def test_raises_value_error_for_a_value_that_doesnt_fit_its_field(self) -> None:
        """Alone, from its values, and in an array, which each convert the
        values themselves"""
        for values in [(2**32, 0.0, 0.0), (-1, 0.0, 0.0), (0, 1e300, 0.0)]:
            sample = Sample(*values)
            writes = {
                "serialize()": sample.serialize,
                "serialize_values()": partial(Sample.serialize_values, *values),
                "serialize_array()": partial(Sample.serialize_array, [sample]),
            }

            for name, write in writes.items():
                with self.subTest(name, values=values), self.assertRaises(ValueError):
                    write()


def _items_by_index(data: bytes) -> list[str]:
    """Each item of an item list, read through its view by index, the last
    one again by -1, and one past it"""
    try:
        view = ItemList(data).items()
    except DecodeError as error:
        return [f"DecodeError: {error}"]

    def read(index: int) -> dict[str, Any]:
        return _read_item(view[index])

    indices = [*range(len(view)), -1, len(view)]
    return [_outcome(partial(read, index)) for index in indices]


def _items_by_offset(data: bytes) -> list[str]:
    """Each item of an item list, as ``_items_by_index()`` reads them, but
    found by ``get_vector_offset()``, which reads the count for each"""
    reader = TableReader(data)
    try:
        vector = reader.root_offset(0)
        count = reader.get_vector_length(vector)
    except DecodeError as error:
        return [f"DecodeError: {error}"]

    def read(index: int) -> dict[str, Any]:
        return _read_item(Item(reader, reader.get_vector_offset(vector, index)))

    indices = [*range(count), count - 1, count]
    return [_outcome(partial(read, index)) for index in indices]


def _outcome(read: Callable[[], dict[str, Any]]) -> str:
    """The fields that ``read`` returns, as their repr, which tells NaN and -0
    apart, or its DecodeError or IndexError, which no other error may be"""
    try:
        return repr(read())
    except (DecodeError, IndexError) as error:
        return f"{type(error).__name__}: {error}"


if __name__ == "__main__":
    unittest.main()
