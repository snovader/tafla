"""Hypothesis strategies of table descriptions in the shape of the conformance
suite's ``cases.json``, which ``tests/tables.py`` builds and reads.

They cover every layout, element type and kind of field: integers at their
limits, 64-bit ones included; floats of every width with -0.0, NaN and the
infinities, and float16s and float32s that are exact; strings with characters outside the
Basic Multilingual Plane and U+FEFF, but no lone surrogates, which
``set_string()`` rejects, alone and in vectors of strings, empty too; arrays
of bools, empty too; structs of one to four scalars of any type, alone and
in arrays, empty too; nested tables from builders and from bytes, with and
without an alignment; and vectors of tables of any layout, with and without
an alignment.

They follow the format's rules: a table nested with ``set_table()`` has no
header, as the builder's docstring asks, and is read in place when it has its
parent's offset type; versions fit their slot; and every table fits its offset
type.
"""

import struct
import sys
from collections.abc import Callable
from functools import cache, partial
from math import inf, nan
from typing import Any, Literal

from hypothesis import reject
from hypothesis.strategies import (
    DrawFn,
    SearchStrategy,
    booleans,
    characters,
    composite,
    fixed_dictionaries,
    floats,
    integers,
    just,
    lists,
    one_of,
    sampled_from,
    text,
    tuples,
)

from tests.tables import (
    ELEMENT_SIZES,
    LONGEST,
    Alignment,
    Description,
    OffsetType,
    from_json,
    offset_size_of,
    struct_alignment,
    struct_of,
    to_json_number,
)

OFFSET_TYPES: tuple[OffsetType, ...] = ("uint8", "uint16", "uint32")

# What a nested table or the items of a vector are aligned to
ALIGNMENTS: tuple[Alignment, ...] = (1, 2, 4, 8)

# Levels of tables nested below the root
MAX_DEPTH = 2
MAX_FIELDS = 6
MAX_ELEMENTS = 8
MAX_ITEMS = 3
MAX_STRINGS = 6
MAX_STRUCT_SCALARS = 4
MAX_STRUCTS = 4

# The most padding before a nested table, which aligns it to at most 8
_MAX_TABLE_PADDING = 7

_FLOAT32_MAX: float = struct.unpack("<f", b"\xff\xff\x7f\x7f")[0]

# The largest and smallest finite magnitudes of each float width
_FLOAT_LIMITS: dict[int, tuple[float, float]] = {
    16: (65504.0, 2.0**-24),
    32: (_FLOAT32_MAX, 2.0**-149),
    64: (sys.float_info.max, 2.0**-1074),
}


def _integers(bits: int, *, signed: bool) -> SearchStrategy[int]:
    """Integers of ``bits``, half of them at its limits, which Hypothesis
    otherwise draws once in a hundred"""
    low, high = (
        (-(2 ** (bits - 1)), 2 ** (bits - 1) - 1) if signed else (0, 2**bits - 1)
    )
    return one_of(integers(low, high), sampled_from([low, high]))


def _floats(width: Literal[16, 32, 64]) -> SearchStrategy[float | str]:
    """Floats exact at ``width``, as JSON holds them, half of them the edge
    cases that Hypothesis otherwise draws less often: the zeros, the
    infinities, NaN, and the largest and smallest finite magnitudes. Any NaN is
    named, and written as the quiet NaN."""
    largest, smallest = _FLOAT_LIMITS[width]
    edges = [0.0, -0.0, inf, -inf, nan, largest, -largest, smallest, -smallest]

    return one_of(floats(width=width), sampled_from(edges)).map(to_json_number)


# The values of each scalar type, as JSON holds them
SCALAR_VALUES: dict[str, SearchStrategy[Any]] = {
    "int8": _integers(8, signed=True),
    "uint8": _integers(8, signed=False),
    "int16": _integers(16, signed=True),
    "uint16": _integers(16, signed=False),
    "int32": _integers(32, signed=True),
    "uint32": _integers(32, signed=False),
    "int64": _integers(64, signed=True).map(str),
    "uint64": _integers(64, signed=False).map(str),
    "float16": _floats(16),
    "float32": _floats(32),
    "float64": _floats(64),
}


def scalar_values(kind: str) -> SearchStrategy[Any]:
    """The values of a scalar type as tafla takes them, rather than as JSON
    holds them: ints, and floats with -0.0, NaN and the infinities, such as
    the fields of generated code take"""
    return SCALAR_VALUES[kind].map(partial(from_json, kind))


# Characters drawn more often than the default alphabet would: U+FEFF, which is
# part of a string rather than a byte order mark, and ones outside the Basic
# Multilingual Plane, which take 4 bytes of UTF-8
_RARE_CHARACTERS = ["\ufeff", "\U00010000", "\U0001f9ea", "\U0010ffff"]

_CHARACTERS = one_of(characters(codec="utf-8"), sampled_from(_RARE_CHARACTERS))

# Strings, some of them after a leading U+FEFF
STRINGS: SearchStrategy[str] = one_of(
    text(_CHARACTERS, max_size=MAX_ELEMENTS),
    text(_CHARACTERS, max_size=MAX_ELEMENTS).map(lambda string: f"\ufeff{string}"),
)

SCALAR_FIELDS: SearchStrategy[Description] = one_of(
    [
        fixed_dictionaries({"type": just(kind), "value": values})
        for kind, values in SCALAR_VALUES.items()
    ]
)

ARRAY_FIELDS: SearchStrategy[Description] = one_of(
    [
        fixed_dictionaries(
            {"type": just(f"{kind}[]"), "value": lists(values, max_size=MAX_ELEMENTS)}
        )
        for kind, values in SCALAR_VALUES.items()
    ]
)

# Arrays of bools, empty too
BOOL_ARRAY_FIELDS: SearchStrategy[Description] = fixed_dictionaries(
    {"type": just("bool[]"), "value": lists(booleans(), max_size=MAX_ELEMENTS)}
)

STRING_FIELDS: SearchStrategy[Description] = fixed_dictionaries(
    {"type": just("string"), "value": STRINGS}
)

# Vectors of strings, empty too, and of empty strings
STRING_VECTOR_FIELDS: SearchStrategy[Description] = fixed_dictionaries(
    {"type": just("string[]"), "value": lists(STRINGS, max_size=MAX_STRINGS)}
)

# A struct's scalars are described as scalar fields are
STRUCT_FIELDS: SearchStrategy[Description] = lists(
    SCALAR_FIELDS, min_size=1, max_size=MAX_STRUCT_SCALARS
).map(lambda scalars: {"type": "struct", "fields": scalars})

# The scalar types of a struct
STRUCT_TYPES: SearchStrategy[list[str]] = lists(
    sampled_from(list(SCALAR_VALUES)), min_size=1, max_size=MAX_STRUCT_SCALARS
)


def _struct_arrays(types: list[str]) -> SearchStrategy[Description]:
    """Arrays of structs of scalars of these types, empty too"""
    struct_values = tuples(*(SCALAR_VALUES[kind] for kind in types)).map(list)
    return fixed_dictionaries(
        {
            "type": just("struct[]"),
            "fields": just(types),
            "items": lists(struct_values, max_size=MAX_STRUCTS),
        }
    )


STRUCT_ARRAY_FIELDS: SearchStrategy[Description] = STRUCT_TYPES.flatmap(_struct_arrays)


# The strategy of a table's fields, from the levels of tables that may be nested
# below it and its offset type
type FieldLists = Callable[[int, OffsetType], SearchStrategy[list[Description]]]

LAYOUTS: SearchStrategy[Description] = fixed_dictionaries(
    {
        "sized": booleans(),
        "versioned": booleans(),
        "offsetType": sampled_from(OFFSET_TYPES),
    }
)


@composite
def tables(
    draw: DrawFn,
    depth: int = MAX_DEPTH,
    *,
    header: bool = True,
    offset_types: tuple[OffsetType, ...] = OFFSET_TYPES,
    parent_offset_type: OffsetType | None = None,
    field_lists: FieldLists | None = None,
) -> Description:
    """Descriptions of tables with up to ``depth`` levels of tables nested
    below them. ``header=False`` leaves out the size and version slots.
    ``field_lists`` draws the fields, by default of every kind.

    The offset type is drawn first, from ``offset_types`` and more often the
    parent's, so that the table's own nested tables can share it and be read in
    place. It's then widened to the next wider of ``offset_types`` if the
    fields don't fit, and the example is rejected if none fits.
    """
    sized = header and draw(booleans())
    versioned = header and draw(booleans())

    if parent_offset_type is None:
        drawn = draw(sampled_from(offset_types))
    else:
        drawn = draw(sampled_from((parent_offset_type, *offset_types)))

    fields = draw((field_lists or _field_lists)(depth, drawn))

    drawn_size = offset_size_of(drawn)
    wider = [each for each in offset_types if offset_size_of(each) >= drawn_size]
    layout = _fitting_layout(
        sized, versioned, sorted(wider, key=offset_size_of), fields
    )
    if layout is None:
        reject()

    table: Description = {"layout": layout}
    if versioned:
        table["version"] = draw(integers(0, LONGEST[layout["offsetType"]]))

    table["fields"] = fields
    return table


def _fitting_layout(
    sized: bool,
    versioned: bool,
    offset_types: list[OffsetType],
    fields: list[Description],
) -> Description | None:
    """Returns the layout of the first of ``offset_types`` whose longest table
    of ``fields`` fits, or ``None`` if none fits"""
    for offset_type in offset_types:
        layout = {"sized": sized, "versioned": versioned, "offsetType": offset_type}
        if longest_length({"layout": layout, "fields": fields}) <= LONGEST[offset_type]:
            return layout

    return None


# The strategies of nested tables are cached, since building them on every draw
# took most of the time that generating a table took


@cache
def _field_lists(
    depth: int, offset_type: OffsetType
) -> SearchStrategy[list[Description]]:
    kinds = [
        SCALAR_FIELDS,
        ARRAY_FIELDS,
        BOOL_ARRAY_FIELDS,
        STRING_FIELDS,
        STRUCT_FIELDS,
        STRUCT_ARRAY_FIELDS,
        STRING_VECTOR_FIELDS,
    ]
    if depth > 0:
        kinds += [
            _table_fields(depth - 1, offset_type),
            _vector_fields(depth - 1, offset_type),
        ]

    # A kind of field is drawn first, since one_of() would flatten the scalars'
    # and arrays' one_of() into a branch per type, and draw a string, struct,
    # table or vector one time in 25
    fields = sampled_from(kinds).flatmap(lambda kind: kind)

    return lists(fields, max_size=MAX_FIELDS)


def _table_fields(depth: int, offset_type: OffsetType) -> SearchStrategy[Description]:
    """Tables nested with ``set_table()``, without a header"""
    return fixed_dictionaries(
        {
            "type": just("table"),
            "from": sampled_from(["builder", "bytes"]),
            "table": tables(depth, header=False, parent_offset_type=offset_type),
        },
        optional={"alignment": sampled_from(ALIGNMENTS)},
    )


def _vector_fields(depth: int, offset_type: OffsetType) -> SearchStrategy[Description]:
    """Vectors of tables of any layout, aligned or not: an alignment of 1 is
    written through the aligned calls, as the bytes of a vector without one"""
    return fixed_dictionaries(
        {"type": just("vector"), "items": _vector_items(depth, offset_type)},
        optional={"alignment": sampled_from(ALIGNMENTS)},
    )


def _vector_items(
    depth: int, offset_type: OffsetType
) -> SearchStrategy[list[Description]]:
    item = fixed_dictionaries(
        {
            "from": sampled_from(["builder", "bytes"]),
            "table": tables(depth, parent_offset_type=offset_type),
        }
    )
    return lists(item, max_size=MAX_ITEMS)


@cache
def aligned_vector_field_lists(
    depth: int, offset_type: OffsetType
) -> SearchStrategy[list[Description]]:
    """The fields of a table that holds a vector of tables with an alignment,
    of 1 too, between fields of every kind, which start it at any offset. Its
    items nest tables ``depth`` - 1 levels deep, which is at least 0, with
    vectors that have an alignment or none."""
    vector = fixed_dictionaries(
        {
            "type": just("vector"),
            "items": _vector_items(depth - 1, offset_type),
            "alignment": sampled_from(ALIGNMENTS),
        }
    )
    others = _field_lists(0, offset_type)
    return tuples(others, vector, others).map(
        lambda drawn: [*drawn[0], drawn[1], *drawn[2]]
    )


def longest_length(table: Description) -> int:
    """The most bytes that a table of the description can take, from the
    format's rules, with the most padding that each array and nested table can
    need. It keeps generated tables within their offset type without building
    them."""
    layout = table["layout"]
    offset_size = offset_size_of(layout["offsetType"])
    fields = table["fields"]

    slots = int(layout["sized"]) + int(layout["versioned"]) + len(fields)
    values = sum(_longest_field_length(field, offset_size) for field in fields)

    return slots * offset_size + values


def _longest_field_length(field: Description, offset_size: int) -> int:
    kind = field["type"]

    if kind == "table":
        return _MAX_TABLE_PADDING + longest_length(field["table"])

    if kind == "vector":
        items = field["items"]
        lengths = sum(longest_length(item["table"]) for item in items)
        # Each item of an aligned vector is padded
        padding = (field.get("alignment", 1) - 1) * len(items)
        return offset_size * (1 + len(items)) + padding + lengths

    if kind == "string":
        return offset_size + len(field["value"].encode())

    if kind == "bool[]":
        return offset_size + len(field["value"])
    if kind == "string[]":
        strings = field["value"]
        utf8 = sum(len(string.encode()) for string in strings)
        return offset_size * (1 + len(strings)) + utf8

    if kind == "struct":
        return struct_of(scalar["type"] for scalar in field["fields"]).size

    if kind == "struct[]":
        types = field["fields"]
        padding = struct_alignment(types) - 1
        return padding + offset_size + struct_of(types).size * len(field["items"])

    if kind.endswith("[]"):
        element_size = ELEMENT_SIZES[kind.removesuffix("[]")]
        padding = element_size - 1
        return padding + offset_size + element_size * len(field["value"])

    return ELEMENT_SIZES[kind]
