"""The benchmarks: every workload through every codec, in the TypeScript
comparison's groups and order.

A variant prepares its input when its worker first times it, after checking
that its codec reads back what it wrote, so that each worker prepares only the
variant that it runs.
"""

import re
from collections.abc import Buffer, Callable, Sequence
from dataclasses import dataclass
from functools import cache, partial
from time import perf_counter
from typing import Any

from tafla_benchmarks.check import check_sum, serialize_checked, serialize_like
from tafla_benchmarks.codecs import (
    ALIGNED_SERIES_LIST,
    CODECS,
    NARROW_LIST,
    SERIES_LIST,
    TAFLA,
    TAFLA_GEN,
    DocumentWorkload,
    SeriesWorkload,
    Workload,
    samples,
)
from tafla_benchmarks.codecs.tafla import DOCUMENT_FROM_BUILDERS, LIST_FROM_BUILDERS
from tafla_benchmarks.item_access import (
    ACCESSES,
    ItemAccess,
    every_narrow_table_of_getter,
    last_narrow_table_of_getter,
    sum_item,
    write_items,
    write_narrow_items,
)
from tafla_benchmarks.workloads import (
    DOCUMENT_ROWS,
    LIST_ITEMS,
    RECORD,
    SAMPLE,
    DocumentInput,
    ListInput,
    SeriesListInput,
    document_input,
    document_lists,
    list_input,
    series_list_input,
)

NARROW_VECTOR = f"vector of {LIST_ITEMS} nested tables, narrow offsets"
"""The vector of nested tables whose tables have narrow offsets, which only
tafla-gen's code writes and reads, as the TypeScript comparison names it"""

SERIES_VECTOR = f"vector of {LIST_ITEMS} series"
"""The vector of series, whose items aren't padded, which only tafla-gen's
code writes and reads, as the TypeScript comparison names it"""

ALIGNED_SERIES_VECTOR = f"{SERIES_VECTOR}, aligned"
"""The vector of series that the schema declares ``(aligned)``"""

IN_PLACE = "in place"
"""The nested writes' tafla codec, which records nested tables in place, and
which the other ways are compared with"""

SEPARATE_BUILDERS = "separate builders"
"""The nested writes' builder of each table, nested with ``set_table()`` and
``set_vector()``"""

IN_PLACE_AGAIN = f"{IN_PLACE} A/A"
"""The nested writes' tafla codec again, an A/A pair that shows the harness's
noise"""

NESTED_WRITERS: tuple[str, ...] = (IN_PLACE, SEPARATE_BUILDERS, IN_PLACE_AGAIN)
"""The ways of writing the nested writes' tables, in their order"""


@dataclass(frozen=True, slots=True)
class Call[T]:
    """An operation and the argument that it's timed with"""

    operation: Callable[[T], object]
    argument: T


@dataclass(frozen=True, slots=True)
class Variant:
    """One codec's benchmark in a group"""

    codec: str
    prepare: Callable[[], Call[Any]]
    """Returns the call to time, after checking the codec's round trip"""


@dataclass(frozen=True, slots=True)
class Group:
    """The codecs' variants of one operation on one workload"""

    name: str
    variants: tuple[Variant, ...]


def groups() -> list[Group]:
    """Returns the groups in the TypeScript comparison's order, with the
    documents of list columns last, as its documents of ``number[]`` are"""
    return [
        *_round_trip_groups(
            "record", [(c.name, c.record) for c in CODECS], lambda: RECORD
        ),
        *(group for rows in DOCUMENT_ROWS for group in _document_groups(rows)),
        *_round_trip_groups(
            f"vector of {LIST_ITEMS} nested tables",
            [(c.name, c.list) for c in CODECS],
            partial(list_input, LIST_ITEMS),
        ),
        *_round_trip_groups(
            NARROW_VECTOR,
            [(TAFLA_GEN.name, NARROW_LIST)],
            partial(list_input, LIST_ITEMS),
        ),
        *_series_groups(SERIES_VECTOR, SERIES_LIST),
        *_series_groups(ALIGNED_SERIES_VECTOR, ALIGNED_SERIES_LIST),
        *_round_trip_groups(
            f"array of {LIST_ITEMS} structs",
            [(c.name, c.structs) for c in CODECS],
            partial(list_input, LIST_ITEMS),
        ),
        *_access_groups(),
        *_narrow_access_groups(),
        *_round_trip_groups(
            "fixed-size record", list(samples().items()), lambda: SAMPLE
        ),
        *(_document_lists_group(rows) for rows in DOCUMENT_ROWS),
        *_nested_write_groups(),
    ]


def selected_groups(*, group: str = "", codec: str = "") -> list[Group]:
    """Returns the groups whose name matches the regular expression ``group``,
    with their variants whose codec matches ``codec``, leaving out the groups
    with none"""
    group_pattern = re.compile(group)
    codec_pattern = re.compile(codec)

    selected: list[Group] = []
    for candidate in groups():
        if not group_pattern.search(candidate.name):
            continue

        variants = [v for v in candidate.variants if codec_pattern.search(v.codec)]
        if variants:
            selected.append(Group(candidate.name, tuple(variants)))

    return selected


def _round_trip_groups[I](
    name: str,
    workloads: Sequence[tuple[str, Workload[I, Any]]],
    input: Callable[[], I],
) -> list[Group]:
    serialize = [
        Variant(codec, partial(_serializing, workload, input))
        for codec, workload in workloads
    ]
    deserialize = [
        Variant(codec, partial(_deserializing, workload, input))
        for codec, workload in workloads
    ]

    return [
        Group(f"{name}: serialize", tuple(serialize)),
        Group(f"{name}: deserialize", tuple(deserialize)),
    ]


def _access_groups() -> list[Group]:
    """Reads the last item of the vector of nested tables and of the array of
    structs, which a reader can find without reading the others, and sums every
    item, in tafla's bytes"""
    vector = f"vector of {LIST_ITEMS} nested tables"
    array = f"array of {LIST_ITEMS} structs"

    return [
        _access_group(
            f"{vector}: read the last item",
            lambda access: access.last_table,
            tables=True,
            last=True,
        ),
        _access_group(
            f"{vector}: sum every item",
            lambda access: access.every_table,
            tables=True,
            last=False,
        ),
        _access_group(
            f"{array}: read the last item",
            lambda access: access.last_struct,
            tables=False,
            last=True,
        ),
        _access_group(
            f"{array}: sum every item",
            lambda access: access.every_struct,
            tables=False,
            last=False,
        ),
    ]


def _access_group(
    name: str,
    select: Callable[[ItemAccess], Callable[[Buffer], float]],
    *,
    tables: bool,
    last: bool,
) -> Group:
    variants = [
        Variant(
            access.name, partial(_accessing, select(access), tables=tables, last=last)
        )
        for access in ACCESSES
    ]

    return Group(name, tuple(variants))


def _narrow_access_groups() -> list[Group]:
    """Reads the last item of the vector of nested tables with narrow
    offsets, and sums every item, with tafla-gen's getters, as
    ``_access_groups()`` reads the vector of the default offsets"""
    last = Variant(
        TAFLA_GEN.name,
        partial(_accessing_narrow, last_narrow_table_of_getter, last=True),
    )
    every = Variant(
        TAFLA_GEN.name,
        partial(_accessing_narrow, every_narrow_table_of_getter, last=False),
    )

    return [
        Group(f"{NARROW_VECTOR}: read the last item", (last,)),
        Group(f"{NARROW_VECTOR}: sum every item", (every,)),
    ]


def _series_groups(name: str, workload: SeriesWorkload) -> list[Group]:
    """A vector of series, written and read with tafla-gen's code alone:
    every field of every series, then the array of the last series, and then
    the arrays of them all, each summed"""
    input = partial(series_list_input, LIST_ITEMS)
    last = Variant(
        TAFLA_GEN.name,
        partial(_summing_series, workload, workload.sum_last, last=True),
    )
    every = Variant(
        TAFLA_GEN.name,
        partial(_summing_series, workload, workload.sum_every, last=False),
    )

    return [
        *_round_trip_groups(name, [(TAFLA_GEN.name, workload)], input),
        Group(f"{name}: read the last item's array", (last,)),
        Group(f"{name}: sum every item's array", (every,)),
    ]


def _document_groups(rows: int) -> list[Group]:
    name = _document_name(rows)
    input = partial(document_input, rows)
    summing = [
        Variant(codec.name, partial(_summing, codec.document, input))
        for codec in CODECS
    ]

    return [
        *_round_trip_groups(name, [(c.name, c.document) for c in CODECS], input),
        Group(f"{name}: sum a column per element", tuple(summing)),
    ]


def _document_lists_group(rows: int) -> Group:
    """Serializes the document from list columns, as parsed JSON would have"""
    input = partial(_document_of_lists, rows)
    serialize = [
        Variant(codec.name, partial(_serializing, codec.document, input))
        for codec in CODECS
    ]

    return Group(f"{_document_name(rows)}: serialize lists", tuple(serialize))


def _document_name(rows: int) -> str:
    return f"document of {rows:,} rows"


def _document_of_lists(rows: int) -> DocumentInput:
    return document_lists(document_input(rows))


def _nested_write_groups() -> list[Group]:
    """Writes the documents and the vector of nested tables in each of
    ``NESTED_WRITERS``' ways, which write the same bytes"""
    documents = [
        _nested_write_group(
            _document_name(rows),
            TAFLA.document,
            DOCUMENT_FROM_BUILDERS,
            partial(document_input, rows),
        )
        for rows in DOCUMENT_ROWS
    ]
    vector = _nested_write_group(
        f"vector of {LIST_ITEMS} nested tables",
        TAFLA.list,
        LIST_FROM_BUILDERS,
        partial(list_input, LIST_ITEMS),
    )

    return [*documents, vector]


def _nested_write_group[I](
    shape: str,
    in_place: Workload[I, Any],
    builders: Workload[I, Any],
    input: Callable[[], I],
) -> Group:
    variants = (
        Variant(IN_PLACE, partial(_serializing, in_place, input)),
        Variant(
            SEPARATE_BUILDERS, partial(_serializing_like, builders, in_place, input)
        ),
        Variant(IN_PLACE_AGAIN, partial(_serializing, in_place, input)),
    )

    return Group(f"nested writes: {shape}", variants)


def _serializing[I](workload: Workload[I, Any], input: Callable[[], I]) -> Call[I]:
    value = input()
    serialize_checked(workload, value)

    return Call(workload.serialize, value)


def _serializing_like[I](
    workload: Workload[I, Any], reference: Workload[I, Any], input: Callable[[], I]
) -> Call[I]:
    value = input()
    serialize_like(workload, reference, value)

    return Call(workload.serialize, value)


def _deserializing[I](
    workload: Workload[I, Any], input: Callable[[], I]
) -> Call[Buffer]:
    return Call(workload.deserialize, serialize_checked(workload, input()))


def _summing(
    workload: DocumentWorkload, input: Callable[[], DocumentInput]
) -> Call[Buffer]:
    return Call(workload.sum_a, serialize_checked(workload, input()))


def _accessing(
    read: Callable[[Buffer], float], *, tables: bool, last: bool
) -> Call[Buffer]:
    """Reads the vector's items if ``tables``, or else the array of structs', and
    the last one if ``last``, or else every one"""
    input = list_input(LIST_ITEMS)
    items = write_items(input)
    data = items.tables if tables else items.structs
    check_sum(read, data, _expected_sum(input, last=last))

    return Call(read, data)


def _accessing_narrow(read: Callable[[Buffer], float], *, last: bool) -> Call[Buffer]:
    """Reads the items of the vector with narrow offsets: the last one if
    ``last``, or else every one"""
    input = list_input(LIST_ITEMS)
    data = write_narrow_items(input)
    check_sum(read, data, _expected_sum(input, last=last))

    return Call(read, data)


def _summing_series(
    workload: SeriesWorkload, read: Callable[[Buffer], float], *, last: bool
) -> Call[Buffer]:
    """Sums the array of the last series if ``last``, or else of every one,
    in bytes that the workload reads back as it wrote them"""
    input = series_list_input(LIST_ITEMS)
    data = serialize_checked(workload, input)
    check_sum(read, data, expected_series_sum(input, last=last))

    return Call(read, data)


def expected_series_sum(input: SeriesListInput, *, last: bool) -> float:
    """The sum of the last series' values, or of every series' in order"""
    expected = 0.0
    for series in input.series[-1:] if last else input.series:
        for value in series.values:
            expected += value

    return expected


def _expected_sum(input: ListInput, *, last: bool) -> float:
    """The sum of the last item's float32s, or of every item's in order"""
    expected = 0.0
    for item in input.items[-1:] if last else input.items:
        expected += sum_item(item)

    return expected


@cache
def _prepared(prepare: Callable[[], Call[Any]]) -> Call[Any]:
    return prepare()


def time_variant(loops: int, prepare: Callable[[], Call[Any]]) -> float:
    """Times ``loops`` calls of the variant's operation, in seconds, after
    preparing it on the first call. pyperf runs each variant in worker
    processes of its own, so CPython specializes this loop for one operation,
    and it frees each result before the next call, as a caller would."""
    call = _prepared(prepare)
    operation = call.operation
    argument = call.argument
    iterations = range(loops)

    start = perf_counter()
    for _ in iterations:
        operation(argument)

    return perf_counter() - start
