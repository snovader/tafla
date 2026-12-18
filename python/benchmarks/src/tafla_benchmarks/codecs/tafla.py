from collections.abc import Buffer
from struct import Struct

from tafla import SIZEOF_32, TableBuilder, TableLayout, TableReader
from tafla_benchmarks.codecs.codec import Codec, DocumentWorkload, Workload
from tafla_benchmarks.workloads import (
    DocumentInput,
    DocumentOutput,
    ItemInput,
    ListInput,
    RecordInput,
    SampleInput,
)

DOCUMENT_VERSION = 1
DOCUMENT_LAYOUT = TableLayout(sized=True, version=DOCUMENT_VERSION)

SAMPLE_SIZE = 3 * SIZEOF_32
# The fixed-size record's fields, a uint32 and two float32s, which
# serialize_sample() packs each at its offset
UINT32 = Struct("<I")
FLOAT32 = Struct("<f")

ITEM_STRUCT = Struct("<fff")
"""An item as a struct: its three float32s, aligned to 4 in an array"""


def serialize_record(input: RecordInput) -> memoryview:
    builder = TableBuilder(4)
    builder.set_float64(input.x)
    builder.set_float64(input.y)
    builder.set_int64(input.id)
    builder.set_string(input.name)

    return builder.bytes()


def deserialize_record(data: Buffer) -> RecordInput:
    reader = TableReader(data)

    return RecordInput(
        reader.get_float64(reader.root_offset(0)),
        reader.get_float64(reader.root_offset(1)),
        reader.get_int64(reader.root_offset(2)),
        reader.get_string(reader.root_offset(3)),
    )


def serialize_document(input: DocumentInput) -> memoryview:
    """Arrays of the columns' element types are copied as bytes, and lists are
    converted as ``array()`` converts them"""
    document = TableBuilder(4, DOCUMENT_LAYOUT)
    document.set_float64(input.x)
    document.set_float64(input.y)
    document.set_string(input.name)
    document.set_table_in_place(_set_columns, input, fields=4)

    return document.bytes()


def serialize_document_from_builders(input: DocumentInput) -> memoryview:
    """Writes the document's bytes as ``serialize_document()`` does, from a
    builder of the columns of its own, which ``set_table()`` nests"""
    document = TableBuilder(4, DOCUMENT_LAYOUT)
    document.set_float64(input.x)
    document.set_float64(input.y)
    document.set_string(input.name)

    columns = TableBuilder(4)
    _set_columns(columns, input)
    document.set_table(columns)

    return document.bytes()


def _set_columns(columns: TableBuilder, input: DocumentInput) -> None:
    columns.set_int64(input.base)
    columns.set_uint32_array(input.keys)
    columns.set_float32_array(input.a)
    columns.set_float32_array(input.b)


def deserialize_document(data: Buffer) -> DocumentOutput:
    reader = _open_document(data)
    columns = reader.root_offset(3)

    return DocumentOutput(
        reader.get_float64(reader.root_offset(0)),
        reader.get_float64(reader.root_offset(1)),
        reader.get_string(reader.root_offset(2)),
        reader.get_int64(reader.field_offset(columns, 0)),
        reader.get_uint32_array(reader.field_offset(columns, 1)),
        reader.get_float32_array(reader.field_offset(columns, 2)),
        reader.get_float32_array(reader.field_offset(columns, 3)),
    )


def sum_a(data: Buffer) -> float:
    """Sums the elements of the column's view, as tafla's documentation advises
    over a getter call per element"""
    reader = _open_document(data)
    a = reader.get_float32_array(reader.field_offset(reader.root_offset(3), 2))

    total = 0.0
    for i in range(len(a)):
        total += a[i]

    return total


def _open_document(data: Buffer) -> TableReader:
    """Raises ``ValueError`` if the document is in another version"""
    reader = TableReader(data, DOCUMENT_LAYOUT)
    if reader.version() != DOCUMENT_VERSION:
        raise ValueError(f"Unsupported document version {reader.version()}")

    return reader


def serialize_list(input: ListInput) -> memoryview:
    builder = TableBuilder(1)
    builder.set_vector_in_place(input.items, _set_item, fields=2)

    return builder.bytes()


def _set_item(item: TableBuilder, input: ItemInput) -> None:
    item.set_float32(input.value)
    item.set_table_in_place(_set_pair, input, fields=2)


def _set_pair(pair: TableBuilder, input: ItemInput) -> None:
    pair.set_float32(input.first)
    pair.set_float32(input.second)


def serialize_list_from_builders(input: ListInput) -> memoryview:
    """Writes the list's bytes as ``serialize_list()`` does, from a builder of
    each item and of its pair, which ``set_table()`` and ``set_vector()``
    nest: 201 builders in all"""
    items: list[TableBuilder] = []
    for item_input in input.items:
        pair = TableBuilder(2)
        _set_pair(pair, item_input)

        item = TableBuilder(2)
        item.set_float32(item_input.value)
        item.set_table(pair)
        items.append(item)

    builder = TableBuilder(1)
    builder.set_vector(items)

    return builder.bytes()


def deserialize_list(data: Buffer) -> ListInput:
    reader = TableReader(data)
    offsets = reader.get_vector_offsets(reader.root_offset(0))

    items: list[ItemInput] = []
    for item in offsets:
        pair = reader.field_offset(item, 1)
        items.append(
            ItemInput(
                reader.get_float32(reader.field_offset(item, 0)),
                reader.get_float32(reader.field_offset(pair, 0)),
                reader.get_float32(reader.field_offset(pair, 1)),
            )
        )

    return ListInput(items)


def serialize_structs(input: ListInput) -> memoryview:
    """Packs the structs one after another with ``struct``, as tafla-gen's code
    writes an array of them"""
    items = input.items
    size = ITEM_STRUCT.size

    data = bytearray(len(items) * size)
    for index, item in enumerate(items):
        ITEM_STRUCT.pack_into(data, index * size, item.value, item.first, item.second)

    builder = TableBuilder(1)
    builder.set_struct_array(data, size, SIZEOF_32)

    return builder.bytes()


def deserialize_structs(data: Buffer) -> ListInput:
    """Unpacks the array's view with ``struct``, as tafla-gen's code reads it"""
    reader = TableReader(data)
    structs = reader.get_struct_array(reader.root_offset(0), ITEM_STRUCT.size)

    return ListInput(
        [ItemInput(*values) for values in ITEM_STRUCT.iter_unpack(structs)]
    )


def serialize_sample(input: SampleInput) -> bytearray:
    """Packs each field at its offset with ``struct``, which tafla's
    documentation recommends for records at fixed offsets, as the
    TypeScript codec writes each with ``StructWriter``. The ``struct`` codec
    packs the whole record in one call."""
    data = bytearray(SAMPLE_SIZE)
    UINT32.pack_into(data, 0, input.key)
    FLOAT32.pack_into(data, SIZEOF_32, input.a)
    FLOAT32.pack_into(data, 2 * SIZEOF_32, input.b)

    return data


def deserialize_sample(data: Buffer) -> SampleInput:
    reader = TableReader(data)

    return SampleInput(
        reader.get_uint32(0),
        reader.get_float32(SIZEOF_32),
        reader.get_float32(2 * SIZEOF_32),
    )


DOCUMENT_FROM_BUILDERS = Workload(
    serialize_document_from_builders, deserialize_document
)
"""The document written from a builder of each table, which the nested writes
compare with the codec's, recorded in place"""

LIST_FROM_BUILDERS = Workload(serialize_list_from_builders, deserialize_list)
"""The list written from a builder of each table, which the nested writes
compare with the codec's, recorded in place"""

TAFLA = Codec(
    name="tafla",
    record=Workload(serialize_record, deserialize_record),
    document=DocumentWorkload(serialize_document, deserialize_document, sum_a),
    list=Workload(serialize_list, deserialize_list),
    structs=Workload(serialize_structs, deserialize_structs),
    sample=Workload(serialize_sample, deserialize_sample),
)
"""tafla's tables, nested from their builders, with columns read back as
views. The fixed-size record is packed field by field with ``struct`` and read
with ``TableReader``'s getters at fixed positions, and an array of structs is
packed and unpacked with ``struct``, as tafla-gen's code does."""
