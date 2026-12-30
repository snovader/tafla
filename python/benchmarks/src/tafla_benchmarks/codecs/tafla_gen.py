from collections.abc import Buffer

from tafla_benchmarks.codecs.codec import (
    Codec,
    DocumentWorkload,
    SeriesWorkload,
    Workload,
)
from tafla_benchmarks.generated.tafla.workloads import (
    AlignedSeriesList,
    Document,
    ItemList,
    NarrowItemList,
    Record,
    Sample,
    SeriesFields,
    SeriesList,
    SeriesVector,
    Triples,
)
from tafla_benchmarks.workloads import (
    DocumentInput,
    DocumentOutput,
    ItemInput,
    ListInput,
    RecordInput,
    SampleInput,
    SeriesInput,
    SeriesListInput,
)


def serialize_record(input: RecordInput) -> bytes:
    """Writes the fields' values in their order, as ``serialize_values()``
    takes them, into bytes of the record's own in one call"""
    return Record.serialize_values(input.x, input.y, input.id, input.name)


def deserialize_record(data: Buffer) -> RecordInput:
    """Reads every field's value at once with ``read_values()``, without a
    reader, as an application that wants them all would"""
    return RecordInput(*Record.read_values(data))


def serialize_document(input: DocumentInput) -> memoryview:
    return Document.serialize(
        x=input.x,
        y=input.y,
        name=input.name,
        columns={"base": input.base, "keys": input.keys, "a": input.a, "b": input.b},
    )


def deserialize_document(data: Buffer) -> DocumentOutput:
    """Reads every field's value at once with ``read_values()``, without a
    reader, the nested columns' as a tuple of their own"""
    x, y, name, (base, keys, a, b) = Document.read_values(data)

    return DocumentOutput(x, y, name, base, keys, a, b)


def sum_a(data: Buffer) -> float:
    """Sums the elements of the column's view, as the builder codec does"""
    a = Document(data).columns().a()

    total = 0.0
    for i in range(len(a)):
        total += a[i]

    return total


def serialize_list(input: ListInput) -> memoryview:
    """Writes the items' values, each pair's in place of it, as the view's
    ``field_values()`` reads them, with ``serialize_values()``"""
    items = [(item.value, item.first, item.second) for item in input.items]

    return ItemList.serialize_values(items)


def deserialize_list(data: Buffer) -> ListInput:
    """Reads every item's values at once with the view's ``field_values()``,
    each nested pair's in place of it"""
    values = ItemList(data).items().field_values()

    return ListInput([ItemInput(*item) for item in values])


def serialize_narrow_list(input: ListInput) -> memoryview:
    """Writes the items' values as ``serialize_list()`` does, into the vector
    whose tables have narrow offsets"""
    items = [(item.value, item.first, item.second) for item in input.items]

    return NarrowItemList.serialize_values(items)


def deserialize_narrow_list(data: Buffer) -> ListInput:
    """Reads every item's values at once, as ``deserialize_list()`` does"""
    values = NarrowItemList(data).items().field_values()

    return ListInput([ItemInput(*item) for item in values])


# The two vectors of series differ in the schema alone, so each is written
# and read by the same calls


def _series_fields(input: SeriesListInput) -> list[SeriesFields]:
    """The series as the generated ``serialize()`` takes them"""
    return [{"values": series.values, "id": series.id} for series in input.series]


def _read_series(series: SeriesVector) -> SeriesListInput:
    """Every series' array, as its getter returns it, and its id"""
    return SeriesListInput([SeriesInput(item.values(), item.id()) for item in series])


def _sum_values(values: memoryview[float]) -> float:
    total = 0.0
    for value in values:
        total += value

    return total


def _sum_every(series: SeriesVector) -> float:
    total = 0.0
    for item in series:
        total += _sum_values(item.values())

    return total


def serialize_series_list(input: SeriesListInput) -> memoryview:
    return SeriesList.serialize(series=_series_fields(input))


def deserialize_series_list(data: Buffer) -> SeriesListInput:
    return _read_series(SeriesList(data).series())


def sum_last_series(data: Buffer) -> float:
    """Sums the array of the last series, which the view finds from its
    ends, without reading the others"""
    return _sum_values(SeriesList(data).series()[-1].values())


def sum_every_series(data: Buffer) -> float:
    return _sum_every(SeriesList(data).series())


def serialize_aligned_series_list(input: SeriesListInput) -> memoryview:
    return AlignedSeriesList.serialize(series=_series_fields(input))


def deserialize_aligned_series_list(data: Buffer) -> SeriesListInput:
    return _read_series(AlignedSeriesList(data).series())


def sum_last_aligned_series(data: Buffer) -> float:
    return _sum_values(AlignedSeriesList(data).series()[-1].values())


def sum_every_aligned_series(data: Buffer) -> float:
    return _sum_every(AlignedSeriesList(data).series())


def serialize_structs(input: ListInput) -> memoryview:
    """Writes the items themselves, whose attributes are a ``Triple``'s
    fields, as ``TripleFields`` types them"""
    return Triples.serialize(items=input.items)


def deserialize_structs(data: Buffer) -> ListInput:
    """Reads each struct's values with the view's ``iter_field_values()``,
    rather than into a ``Triple`` each"""
    values = Triples(data).items().iter_field_values()

    return ListInput([ItemInput(*triple) for triple in values])


def serialize_sample(input: SampleInput) -> bytes:
    return Sample.serialize_values(input.key, input.a, input.b)


def deserialize_sample(data: Buffer) -> SampleInput:
    return SampleInput(*Sample.read_values(data))


TAFLA_GEN = Codec(
    name="tafla-gen",
    record=Workload(serialize_record, deserialize_record),
    document=DocumentWorkload(serialize_document, deserialize_document, sum_a),
    list=Workload(serialize_list, deserialize_list),
    structs=Workload(serialize_structs, deserialize_structs),
    sample=Workload(serialize_sample, deserialize_sample),
)
"""The code that tafla-gen generates from the repository's
``benchmarks/schemas/workloads.tafla``, which appends each message's fields to
a ``TableWriter`` in one call, rather than nesting ``TableBuilder`` instances,
and a vector of fixed-layout tables in one call too.

The record and the fixed-size record are written from their values, as
positional arguments, and read into tuples of them, with ``serialize_values()``
and ``read_values()``, the record into bytes of its own and from them in one
call each, without a writer or a reader. The document is written from a
``TypedDict`` of each table's fields, and read into a tuple of its values with
``read_values()``, its columns' in a tuple of their own, as views. The vector
is written from a tuple of each item's values, each pair's in place of it,
with ``serialize_values()``, and read into them with the ``field_values()``
of the view that its getter returns, which reads every item's values at
once. The array of structs is written from the
workload's own items, which the struct's protocol of fields types, and read
with its view's ``iter_field_values()``, into a tuple of each struct's values
rather than a struct.
Reading creates the workloads' dataclasses from the values that the generated
readers return."""

NARROW_LIST = Workload(serialize_narrow_list, deserialize_narrow_list)
"""The vector of nested tables with narrow offsets, which only the generated
code has: ``NarrowItemList``, whose offsets are uint16s, and whose items and
their pairs have uint8 offsets. It's written and read with the calls that
write and read ``TAFLA_GEN``'s vector."""

SERIES_LIST = SeriesWorkload(
    serialize_series_list, deserialize_series_list, sum_last_series, sum_every_series
)
"""The vector of series, which only the generated code has: ``SeriesList``,
whose items follow one another without padding, so that most of their arrays
of float64s lie unaligned in the message's bytes. Each series is written from
a ``TypedDict`` of its fields, and read with its getters, its array as a view
of the bytes."""

ALIGNED_SERIES_LIST = SeriesWorkload(
    serialize_aligned_series_list,
    deserialize_aligned_series_list,
    sum_last_aligned_series,
    sum_every_aligned_series,
)
"""The same series in ``AlignedSeriesList``, whose vector the schema declares
``(aligned)``: each item is padded to 8, so that every array lies aligned in
the message's bytes. It's written and read with the calls that write and read
``SERIES_LIST``."""
