"""Ways to read the items of tafla's vector of nested tables and of its array of
structs, which tafla and tafla-gen write alike: the last item alone, which a
reader can find without reading the others, and every item. Each sums the three
float32s of the items it reads, so that it returns a float rather than creating
objects of its own."""

from collections.abc import Buffer, Callable
from dataclasses import dataclass, replace
from struct import Struct

from tafla import TableReader
from tafla_benchmarks.generated.tafla.workloads import (
    ItemList,
    NarrowItemList,
    Triple,
    Triples,
)
from tafla_benchmarks.workloads import ItemInput, ListInput


@dataclass(frozen=True, slots=True)
class ItemAccess:
    name: str
    last_table: Callable[[Buffer], float]
    every_table: Callable[[Buffer], float]
    last_struct: Callable[[Buffer], float]
    every_struct: Callable[[Buffer], float]


@dataclass(frozen=True, slots=True)
class ItemBytes:
    """The list as a vector of nested tables and as an array of structs"""

    tables: Buffer
    structs: Buffer


def write_items(input: ListInput) -> ItemBytes:
    tables = ItemList.serialize(
        items=[
            {"value": item.value, "pair": {"first": item.first, "second": item.second}}
            for item in input.items
        ]
    )
    structs = Triples.serialize(
        items=[Triple(item.value, item.first, item.second) for item in input.items]
    )

    return ItemBytes(tables, structs)


def write_narrow_items(input: ListInput) -> Buffer:
    """The list as a vector of nested tables with narrow offsets"""
    return NarrowItemList.serialize(
        items=[
            {"value": item.value, "pair": {"first": item.first, "second": item.second}}
            for item in input.items
        ]
    )


def sum_item(item: ItemInput) -> float:
    """The sum of an item's three float32s, in the order that every access adds
    them"""
    return item.value + item.first + item.second


ITEM_STRUCT = Struct("<fff")
"""An item as a struct: its three float32s"""

# TableReader's getters by hand, as the tafla codec reads the list


def _last_table_by_hand(data: Buffer) -> float:
    reader = TableReader(data)
    vector = reader.root_offset(0)
    item = reader.get_vector_offset(vector, reader.get_vector_length(vector) - 1)

    return _sum_table(reader, item)


def _every_table_by_hand(data: Buffer) -> float:
    reader = TableReader(data)

    total = 0.0
    for item in reader.get_vector_offsets(reader.root_offset(0)):
        total += _sum_table(reader, item)

    return total


def _sum_table(reader: TableReader, item: int) -> float:
    pair = reader.field_offset(item, 1)

    return (
        reader.get_float32(reader.field_offset(item, 0))
        + reader.get_float32(reader.field_offset(pair, 0))
        + reader.get_float32(reader.field_offset(pair, 1))
    )


def _last_struct_by_hand(data: Buffer) -> float:
    reader = TableReader(data)
    structs = reader.get_struct_array(reader.root_offset(0), ITEM_STRUCT.size)
    value, first, second = ITEM_STRUCT.unpack_from(
        structs, len(structs) - ITEM_STRUCT.size
    )

    return value + first + second


def _every_struct_by_hand(data: Buffer) -> float:
    reader = TableReader(data)
    structs = reader.get_struct_array(reader.root_offset(0), ITEM_STRUCT.size)

    total = 0.0
    for value, first, second in ITEM_STRUCT.iter_unpack(structs):
        total += value + first + second

    return total


TABLE_READER = ItemAccess(
    "tafla",
    _last_table_by_hand,
    _every_table_by_hand,
    _last_struct_by_hand,
    _every_struct_by_hand,
)

# tafla-gen's getters, which return views that read each item when it's asked
# for, as a tuple of its values: the last with item_field_values(), and every
# item with iter_field_values(), as the hand-written reads unpack them


def _last_table_of_getter(data: Buffer) -> float:
    value, first, second = ItemList(data).items().item_field_values(-1)

    return value + first + second


def _every_table_of_getter(data: Buffer) -> float:
    total = 0.0
    for value, first, second in ItemList(data).items().iter_field_values():
        total += value + first + second

    return total


def _last_struct_of_getter(data: Buffer) -> float:
    value, first, second = Triples(data).items().item_field_values(-1)

    return value + first + second


def _every_struct_of_getter(data: Buffer) -> float:
    total = 0.0
    for value, first, second in Triples(data).items().iter_field_values():
        total += value + first + second

    return total


GETTERS = ItemAccess(
    "tafla-gen",
    _last_table_of_getter,
    _every_table_of_getter,
    _last_struct_of_getter,
    _every_struct_of_getter,
)

# The same getters of the vector whose tables have narrow offsets


def last_narrow_table_of_getter(data: Buffer) -> float:
    value, first, second = NarrowItemList(data).items().item_field_values(-1)

    return value + first + second


def every_narrow_table_of_getter(data: Buffer) -> float:
    total = 0.0
    for value, first, second in NarrowItemList(data).items().iter_field_values():
        total += value + first + second

    return total


ACCESSES: tuple[ItemAccess, ...] = (
    TABLE_READER,
    GETTERS,
    # The getters twice, an A/A pair that shows the harness's noise
    replace(GETTERS, name="tafla-gen A/A"),
)
