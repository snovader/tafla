"""The messages and structs of the code that tafla-gen generates from the
example schemas, and from ``tests/array_tables.tafla``, whose nested tables
end in arrays, which the tests write and read the same way: each message's
layout, as its attributes set it, and the scalar types of each schema's
fields, which Python's annotations don't name. ``reflection.py`` finds the
rest from the generated types.

Presence's messages, whose optional fields read as None or their defaults, and
whose versions read each other, have tests of their own."""

import sys
from dataclasses import dataclass
from typing import Any, override

from hypothesis.strategies import SearchStrategy

from tafla import OffsetType
from tests.array_tables import array_tables
from tests.generated.all_types import all_types
from tests.generated.descriptions import layout, message
from tests.generated.fixed_fields import fixed_fields
from tests.generated.layouts import layouts
from tests.generated.reflection import Kinds, Reflection, ViewItems, in_order
from tests.generated.shapes import shapes
from tests.tables import Description

# The scalars of every type, as the fields of Scalars, Arrays and Packed are
# named, but bool_, whose annotation names it
_SCALAR_TYPES = [
    "int8",
    "uint8",
    "int16",
    "uint16",
    "int32",
    "uint32",
    "int64",
    "uint64",
    "float32",
    "float64",
    "float16",
]
_OF_EVERY_TYPE = {kind: kind for kind in _SCALAR_TYPES}

_SHAPES: Kinds = {
    shapes.PointFields: {"x": "float64", "y": "float64", "id": "int64"},
    shapes.DocumentFields: {"x": "float64", "y": "float64"},
    shapes.ColumnsFields: {
        "base": "int64",
        "keys": "uint32",
        "a": "float32",
        "b": "float32",
    },
    shapes.ItemFields: {"value": "float32"},
    shapes.PairFields: {"first": "float32", "second": "float32"},
    shapes.Sample: {"key": "uint32", "a": "float32", "b": "float32"},
    # The enums Priority, an int8, and State, a uint16
    shapes.TaskFields: {"priority": "int8", "history": "uint16"},
    shapes.Step: {"state": "uint16", "priority": "int8", "seconds": "uint32"},
}

_LAYOUTS: list[tuple[Any, OffsetType, bool]] = [
    (layouts.Uint8OffsetsVersioned, "uint8", False),
    (layouts.Uint16OffsetsSized, "uint16", True),
    (layouts.Uint16OffsetsVersioned, "uint16", False),
    (layouts.Uint32OffsetsSized, "uint32", True),
]
"""Every message of layouts.tafla, of the same fields in the layouts that the
other schemas don't declare, with the offset type and the length in the
header, or not, that its attributes give"""

_ALL_TYPES: Kinds = {
    all_types.ScalarsFields: _OF_EVERY_TYPE,
    all_types.ArraysFields: _OF_EVERY_TYPE,
    all_types.OuterFields: {"count": "uint32"},
    all_types.InnerFields: {"values": "float64"},
    all_types.TreeFields: {"value": "int32"},
    all_types.KeywordsFields: dict.fromkeys(
        ["class_", "default", "in_", "match_", "self"], "uint8"
    ),
    all_types.StringVectorsFields: {"id": "uint32"},
    all_types.NarrowStringVectorsFields: {"count": "uint8"},
    all_types.Packed: _OF_EVERY_TYPE,
    all_types.Documented: {"one": "uint8", "two": "uint16", "undocumented": "uint32"},
    all_types.Point: {"x": "float32", "y": "float32"},
    # Each enum, and each array of them, as the integer type that stores it
    all_types.EnumsFields: {
        **dict.fromkeys(["level", "levels", "word"], "uint8"),
        **dict.fromkeys(["direction", "directions"], "int8"),
        **dict.fromkeys(["unit", "units"], "uint16"),
        **dict.fromkeys(["change", "changes"], "int16"),
        **dict.fromkeys(["status", "statuses"], "uint32"),
        **dict.fromkeys(["sign", "signs"], "int32"),
        **dict.fromkeys(["mask", "masks"], "uint64"),
        **dict.fromkeys(["extent", "extents"], "int64"),
    },
    all_types.StepFields: {"level": "uint8"},
    all_types.Mark: {
        "level": "uint8",
        "change": "int16",
        "weight": "float32",
        "extent": "int64",
    },
    all_types.Turn: {"direction": "int8", "mask": "uint64"},
}

_FIXED_FIELDS: Kinds = {
    fixed_fields.Vec2: {"x": "float32", "y": "float32"},
    fixed_fields.Quad: dict.fromkeys("abcdefgh", "float64"),
    fixed_fields.RangeFields: {"start": "uint32", "end": "uint32"},
    fixed_fields.FrameFields: {"flags": "uint16"},
    fixed_fields.TinyFields: {"id": "uint16", "kind": "uint8"},
    fixed_fields.TaggedFields: {"id": "uint32"},
    fixed_fields.HeaderFields: {"kind": "uint8", "length": "uint16", "values": "uint8"},
    fixed_fields.PixelFields: {"color": "uint32"},
    fixed_fields.StripFields: {"id": "uint32", "values": "uint16"},
    fixed_fields.TrackFields: {"id": "uint32", "points": "float32"},
    fixed_fields.OverflowFields: {"id": "uint8"},
}

_ARRAY_TABLES: Kinds = {
    array_tables.SummaryFields: {
        "totals": "int64",
        "counts": "uint32",
        "ratios": "float16",
        "levels": "int8",
    },
    array_tables.SeriesFields: {
        "channel": "uint8",
        "samples": "float64",
        "class_": "int16",
    },
    array_tables.MarksFields: {"kind": "uint16", "kinds": "uint16", "bytes": "uint8"},
    array_tables.RisingFields: {
        "base": "uint32",
        "small": "uint16",
        "medium": "float32",
        "large": "uint64",
    },
    array_tables.FlaggedFields: {"base": "uint32", "values": "float32"},
    array_tables.Position: {"x": "float32", "y": "float32", "z": "uint8"},
    array_tables.RangeFields: {"low": "float16", "high": "float16"},
    array_tables.NarrowFields: {
        "base": "uint16",
        "values": "uint16",
        "wide": "float64",
        "levels": "uint8",
    },
    array_tables.MediumFields: {"wide": "float64", "values": "uint8"},
    array_tables.TagFields: {"id": "uint16"},
    array_tables.CodeFields: {"id": "uint32"},
    array_tables.LocalFields: {"values": "uint16"},
}

# The Fields of each message of layouts.tafla, which are all of the same types
_LAYOUTS_FIELDS: list[type] = [
    getattr(layouts, f"{reader.__name__}Fields") for reader, _, _ in _LAYOUTS
]
_LAYOUTS_KINDS: Kinds = {
    fields_type: {"id": "uint32", "values": "uint16"} for fields_type in _LAYOUTS_FIELDS
}

REFLECTION = Reflection(
    {
        **_SHAPES,
        **_LAYOUTS_KINDS,
        **_ALL_TYPES,
        **_FIXED_FIELDS,
        **_ARRAY_TABLES,
    },
    offset_types={
        fixed_fields.ReadingFields: "uint8",
        array_tables.NarrowFields: "uint8",
        array_tables.MediumFields: "uint16",
        array_tables.TagFields: "uint8",
        array_tables.CodeFields: "uint16",
        array_tables.LocalFields: "uint8",
    },
)


@dataclass(frozen=True)
class Message:
    """A message of an example schema, with its generated code"""

    reader: Any
    """The message's generated class, which reads it and writes it"""
    offset_type: OffsetType = "uint32"
    sized: bool = False

    @property
    def name(self) -> str:
        """The schema's name and the message's, such as ``shapes.Point``"""
        schema = self.reader.__module__.rpartition(".")[2]
        return f"{schema}.{self.reader.__name__}"

    @property
    def fields_type(self) -> type:
        """The ``Fields`` TypedDict that ``serialize()`` takes"""
        return getattr(
            sys.modules[self.reader.__module__], f"{self.reader.__name__}Fields"
        )

    @property
    def version(self) -> int | None:
        """The version that it writes and reads, when it's versioned"""
        return getattr(self.reader, "FORMAT_VERSION", None)

    @property
    def layout(self) -> Description:
        return layout(
            sized=self.sized,
            versioned=self.version is not None,
            offset_type=self.offset_type,
        )

    def fields(self) -> SearchStrategy[dict[str, Any]]:
        """Fields of any values"""
        return REFLECTION.fields_strategy(self.fields_type)

    def serialize(self, fields: dict[str, Any]) -> bytes:
        return self.reader.serialize(**fields)

    def read(self, data: Any, items: ViewItems = in_order) -> dict[str, Any]:
        """Reads every field of ``data`` through its getter, with the items of
        views read by ``items``"""
        return REFLECTION.read(self.reader(data), self.fields_type, items)

    def describe(self, fields: Any, version: int | None = None) -> Description:
        """Describes a table of the message's fields, in its own version by
        default"""
        own = self.version if version is None else version
        return message(self.layout, REFLECTION.describe(self.fields_type, fields), own)

    @override
    def __repr__(self) -> str:
        return self.name


MESSAGES: list[Message] = [
    Message(shapes.Point),
    Message(shapes.Document, sized=True),
    Message(shapes.ItemList),
    Message(shapes.Task),
    *(Message(reader, offset_type, sized) for reader, offset_type, sized in _LAYOUTS),
    Message(all_types.Scalars),
    Message(all_types.Arrays),
    Message(all_types.Nested),
    Message(all_types.Reserved),
    Message(all_types.StringVectors),
    Message(all_types.NarrowStringVectors, "uint16"),
    Message(all_types.Structs),
    Message(all_types.Enums),
    # Fixed fields, which the generated code lays out itself. Overflow, which
    # is always too long, has a test of its own.
    Message(fixed_fields.Tiny, "uint8", sized=True),
    Message(fixed_fields.Tagged, "uint8", sized=True),
    Message(fixed_fields.Header, "uint8"),
    Message(fixed_fields.Pixel, "uint16", sized=True),
    Message(fixed_fields.Strip, "uint16"),
    Message(fixed_fields.Box),
    Message(fixed_fields.Track),
    Message(fixed_fields.Label),
    Message(fixed_fields.Span),
    Message(fixed_fields.Series, "uint16"),
    # Nested tables that end in arrays, from tests/array_tables.tafla
    Message(array_tables.Trace),
    # Tables of offset types of their own, each written in one call that
    # takes it, in messages of another offset type and of their own
    Message(array_tables.Outline),
    Message(array_tables.Small, "uint8"),
    Message(array_tables.Middle, "uint16"),
]
"""Every message of the example schemas but presence's, and the tests' own"""

STRUCTS: list[Any] = [
    shapes.Sample,
    shapes.Step,
    all_types.Segment,
    all_types.Point,
    all_types.Packed,
    all_types.Documented,
    all_types.Mark,
    all_types.Turn,
    fixed_fields.Vec2,
    fixed_fields.Quad,
    fixed_fields.Block,
    array_tables.Position,
]
"""Every struct of the example schemas but presence's, and the tests' own"""
