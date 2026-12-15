"""Builds the tables of the conformance suite's rejections, which a builder
must reject at a step, and of their neighbours, which it must build, as
``conformance/README.md`` at the root of the repository describes them.

A rejection's fields are a valid case's, except that a large value is
described rather than stored: an array's value, a string of a vector of
strings, or a vector's items may be ``{"fill": value, "length": n}``, and an
array of structs holds their bytes, size and alignment.
"""

from array import array
from typing import Any

from tafla import TableBuilder, TableLayout
from tests.tables import FORMATS, Description, from_json, set_field

# The array module's type codes of the elements that it holds, which a fill
# of an array repeats in bulk: every scalar type but float16, whose "e" it
# has only from Python 3.15
_TYPE_CODES = {kind: code for kind, code in FORMATS.items() if kind != "float16"}


def build_to(table: Description, step: Description, *, finish: bool) -> bytes | None:
    """Builds ``table`` up to ``step``: creating its builder, and its layout
    with it, setting field ``step["field"]``, after the fields before it, or
    finishing it. Raises what that step raises, and returns ``None``, or the
    table's bytes when ``finish``, which sets every field after the step's
    and writes them. A table of fewer fields than the step's sets them all.
    """
    builder = _create_builder(table)
    fields = table["fields"]

    if step["at"] == "constructor" and not finish:
        return None

    before = min(step["field"], len(fields)) if step["at"] == "field" else len(fields)
    for field in fields[:before]:
        _set(builder, field)

    if step["at"] == "field":
        if before < len(fields):
            _set(builder, fields[before])
        if not finish:
            return None

        for field in fields[before + 1 :]:
            _set(builder, field)

    return bytes(builder.bytes())


def _create_builder(table: Description) -> TableBuilder:
    """The builder of ``table``, of its ``count`` fields when it has one"""
    layout = table["layout"]
    table_layout = TableLayout(
        sized=layout["sized"],
        version=table["version"] if layout["versioned"] else None,
        offset_type=layout["offsetType"],
    )
    return TableBuilder(table.get("count", len(table["fields"])), table_layout)


def _set(builder: TableBuilder, field: Description) -> None:
    kind = field["type"]

    if kind == "table":
        builder.set_table(_nested(field), field.get("alignment"))
    elif kind == "vector":
        builder.set_vector(_items(field["items"]))
    elif kind == "struct[]":
        builder.set_struct_array(
            bytes(field["bytes"]), field["size"], field["alignment"]
        )
    elif kind == "string[]":
        builder.set_string_vector([_string(value) for value in field["value"]])
    elif kind.endswith("[]") and _is_fill(field["value"]):
        builder_setter = getattr(builder, f"set_{kind.removesuffix('[]')}_array")
        builder_setter(_array_fill(kind.removesuffix("[]"), field["value"]))
    else:
        set_field(builder, field)


def _nested(nested: Description) -> TableBuilder | memoryview[int]:
    """A nested table or vector item, from its builder, whose fields are set
    but which may not hold them all, or from its bytes"""
    table = nested["table"]
    builder = _create_builder(table)
    for field in table["fields"]:
        _set(builder, field)

    return builder if nested["from"] == "builder" else builder.bytes()


def _items(items: Any) -> list[TableBuilder | memoryview[int]]:
    """A vector's items, of which a fill nests one item, built once, as many
    times as its length"""
    if _is_fill(items):
        return [_nested(items["fill"])] * items["length"]

    return [_nested(item) for item in items]


def _string(value: Any) -> str:
    return value["fill"] * value["length"] if _is_fill(value) else value


def _array_fill(element: str, fill: Description) -> Any:
    """The values of an array that repeats ``fill["fill"]``, as an
    ``array`` of the element type where the array module has one, which
    the setter copies as bytes"""
    value = from_json(element, fill["fill"])
    if element in _TYPE_CODES:
        return array(_TYPE_CODES[element], [value]) * fill["length"]

    return [value] * fill["length"]


def _is_fill(value: Any) -> bool:
    return isinstance(value, dict) and "fill" in value
