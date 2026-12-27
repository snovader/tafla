"""How the tests read, describe and draw the messages, tables and structs of
the code that tafla-gen generates from every example schema, the same way for
each, by reflection over the types of their fields:

- ``read()`` reads every field of a table through its getter, into the dict
  of fields that writes it, and the items of the views that the getters of
  vectors and arrays of structs return, in order or by index from the last,
- ``read_values()`` reads every field's value through its getter, into the
  tuple that ``field_values()`` reads, with a nested table's values in place
  of it or in a tuple of their own, as its ``FieldValues`` alias has them,
- ``describe()`` describes the fields of a table as the conformance suite
  describes the table that they write, which ``build_table()`` builds,
- ``fields_strategy()`` draws the fields of a table of any values, and
  ``struct_strategy()`` a struct.

A table's fields are the keys of its ``Fields`` TypedDict, and a struct's
those of its dataclass, in the schema's order. Their annotations tell a bool,
a string, an array, a nested table, a vector, a struct and an array of structs
apart, but not which scalar an ``int`` or a ``float`` is, nor which an array's
elements are, so ``Kinds`` names those of each type: an enum by the integer
type that stores it.
"""

import sys
from collections.abc import Buffer, Callable, Iterable, Sequence
from dataclasses import astuple, dataclass, fields, is_dataclass
from enum import Enum
from functools import cache
from types import UnionType
from typing import (
    Any,
    Protocol,
    TypeAliasType,
    get_args,
    get_origin,
    get_type_hints,
    is_typeddict,
)

from hypothesis.strategies import (
    SearchStrategy,
    booleans,
    builds,
    just,
    lists,
)

from tests.descriptions import STRINGS, scalar_values
from tests.generated.descriptions import (
    bool_array,
    boolean,
    scalar,
    string,
    struct,
    struct_array,
    table,
    typed_array,
    vector,
)
from tests.tables import FORMATS, Description, OffsetType, from_json

type Kinds = dict[type, dict[str, str]]
"""The scalar type of each field of a ``Fields`` TypedDict or a struct that's
an ``int`` or a ``float``, or an array of them, by the field's name"""

# The most elements of an array or a vector of strings, and the most items of
# a vector of tables and of an array of structs
_MAX_ELEMENTS = 8
_MAX_ITEMS = 3


# The getters of vectors, vectors of strings and arrays of structs return
# views, which read each item when it's asked for. A function reads a view's
# items into a list: by iterating it, or by index.


class View(Protocol):
    def __len__(self) -> int: ...

    def __getitem__(self, index: int) -> Any: ...


type ViewItems = Callable[[Any], list[Any]]


def in_order(view: Iterable[Any]) -> list[Any]:
    """Reads a view's items by iterating it"""
    return list(view)


def from_last(view: View) -> list[Any]:
    """Reads a view's items by negative indices, from the last to the first, as
    a reader that skips items would, into a list in order, and checks that
    the view has no item past either end"""
    length = len(view)
    items = [view[index] for index in range(-1, -length - 1, -1)]
    items.reverse()

    for outside in [length, -length - 1]:
        try:
            view[outside]
        except IndexError:
            continue
        raise AssertionError(f"{type(view).__name__} has an item {outside}")

    return items


class Shape(Enum):
    """What a field holds, as the annotation of its type tells"""

    SCALAR = "scalar"
    BOOL = "bool"
    STRING = "string"
    ARRAY = "array"
    BOOL_ARRAY = "bool[]"
    STRING_VECTOR = "string[]"
    TABLE = "table"
    VECTOR = "vector"
    STRUCT = "struct"
    STRUCT_ARRAY = "struct[]"


@dataclass(frozen=True)
class Field:
    """A field of a table or a struct"""

    name: str
    shape: Shape
    kind: str = ""
    """The scalar type of a scalar or of an array's elements, and otherwise
    empty"""
    type: Any = None
    """The ``Fields`` TypedDict of a nested table or of a vector's tables, or
    the dataclass of a struct or of an array's structs"""


class Reflection:
    """The fields of the generated types of one or more schemas, with the
    scalar types that ``kinds`` names"""

    def __init__(self, kinds: Kinds, offset_types: dict[type, OffsetType]) -> None:
        # The offset type of each nested table that declares one, by its
        # ``Fields``: the others have the default, uint32
        self._offset_types = offset_types
        self._kinds = kinds
        self.fields_of = cache(self._fields_of)

    def _fields_of(self, owner: type) -> list[Field]:
        """The fields of a ``Fields`` TypedDict or a struct, in their order"""
        hints = get_type_hints(owner)
        if is_dataclass(owner):
            names = [field.name for field in fields(owner)]
        else:
            names = list(hints)

        return [self._field(owner, name, hints[name]) for name in names]

    def _field(self, owner: type, name: str, annotation: Any) -> Field:
        if annotation is bool:
            return Field(name, Shape.BOOL)
        if annotation is str:
            return Field(name, Shape.STRING)
        if annotation in (int, float):
            return Field(name, Shape.SCALAR, self._kind(owner, name, annotation))
        if is_dataclass(annotation):
            return Field(name, Shape.STRUCT, type=annotation)
        if is_typeddict(annotation):
            return Field(name, Shape.TABLE, type=annotation)

        origin, arguments = get_origin(annotation), get_args(annotation)
        if origin is UnionType and Buffer in arguments:
            # An array of integers or floats: Buffer | Iterable[int]
            (element,) = get_args(arguments[1])
            return Field(name, Shape.ARRAY, self._kind(owner, name, element))
        if origin is Iterable and arguments == (bool,):
            return Field(name, Shape.BOOL_ARRAY)
        if origin is Sequence and arguments == (str,):
            return Field(name, Shape.STRING_VECTOR)
        if origin is Sequence and is_typeddict(arguments[0]):
            return Field(name, Shape.VECTOR, type=arguments[0])
        if origin is Sequence and _is_protocol(arguments[0]):
            # The protocol of a struct's fields, which an array of them is
            # written from, is named after the struct
            return Field(name, Shape.STRUCT_ARRAY, type=_struct_of(arguments[0]))

        raise TypeError(f"{owner.__name__}.{name} is a {annotation!r}")

    def _kind(self, owner: type, name: str, annotation: type) -> str:
        kind = self._kinds[owner][name]
        if (annotation is float) != kind.startswith("float"):
            raise TypeError(f"{owner.__name__}.{name}, a {annotation}, isn't {kind}")

        return kind

    # Reading

    def read(
        self, reader: Any, fields_type: type, items: ViewItems = in_order
    ) -> dict[str, Any]:
        """Reads every field of a table through its getter, with the items of
        views read by ``items``, in order by default. Corrupted bytes raise
        the first field's error, as the fields are read in their order."""
        return {
            field.name: self._read_field(getattr(reader, field.name)(), field, items)
            for field in self.fields_of(fields_type)
        }

    def _read_field(self, value: Any, field: Field, items: ViewItems) -> Any:
        match field.shape:
            case Shape.ARRAY:
                assert value.format == FORMATS[field.kind], (field.name, value.format)
                return value.tolist()
            case Shape.BOOL_ARRAY:
                # The bytes in place, true where they aren't 0
                return [byte != 0 for byte in value]
            case Shape.STRING_VECTOR if items is in_order:
                # All at once, which reads what iterating reads
                strings = value.tolist()
                assert list(value) == strings, field.name
                return strings
            case Shape.STRING_VECTOR | Shape.STRUCT_ARRAY:
                return items(value)
            case Shape.TABLE:
                return self.read(value, field.type, items)
            case Shape.VECTOR:
                return [self.read(item, field.type, items) for item in items(value)]
            case _:
                return value

    def read_values(self, reader: Any, fields_type: type) -> tuple[Any, ...]:
        """Reads every field's value of a table through its getter, as
        ``field_values()`` reads them: a vector or an array of structs as its
        view, a vector of strings and an array of bools in a list, and a nested
        table's values in place of it, or in a tuple of their own where its
        ``FieldValues`` alias has one"""
        expected = get_args(_values_alias(fields_type).__value__)
        values: list[Any] = []

        for field in self.fields_of(fields_type):
            value = getattr(reader, field.name)()
            match field.shape:
                case Shape.TABLE:
                    nested = self.read_values(value, field.type)
                    if expected[len(values)] is _values_alias(field.type):
                        values.append(nested)
                    else:
                        values.extend(nested)
                case Shape.BOOL_ARRAY:
                    values.append([byte != 0 for byte in value])
                case Shape.STRING_VECTOR:
                    values.append(list(value))
                case _:
                    values.append(value)

        return tuple(values)

    # Describing

    def describe(self, fields_type: type, fields: Any) -> list[Description]:
        """The descriptions of a table's fields"""
        return [
            self._describe_field(field, fields[field.name])
            for field in self.fields_of(fields_type)
        ]

    def _describe_field(self, field: Field, value: Any) -> Description:
        match field.shape:
            case Shape.SCALAR:
                return scalar(field.kind, value)
            case Shape.BOOL:
                return boolean(value)
            case Shape.STRING:
                return string(value)
            case Shape.ARRAY:
                return typed_array(field.kind, value)
            case Shape.BOOL_ARRAY:
                return bool_array(value)
            case Shape.STRING_VECTOR:
                return {"type": "string[]", "value": list(value)}
            case Shape.TABLE:
                return table(
                    self.describe(field.type, value),
                    self._offset_types.get(field.type, "uint32"),
                )
            case Shape.VECTOR:
                return vector(
                    (self.describe(field.type, item) for item in value),
                    self._offset_types.get(field.type, "uint32"),
                )
            case Shape.STRUCT:
                return struct(self.describe_struct(field.type, value))
            case Shape.STRUCT_ARRAY:
                types = self.struct_types(field.type)
                items = (self.describe_struct(field.type, item) for item in value)
                return struct_array(types, items)

    def describe_struct(self, struct_type: type, value: Any) -> list[Description]:
        """The scalars of a struct, or of any object of its fields, in the
        order that they lie in its bytes: a struct's within it in its place,
        and a bool as the uint8 1 or 0"""
        scalars: list[Description] = []
        for field in self.fields_of(struct_type):
            member = getattr(value, field.name)
            if field.shape is Shape.STRUCT:
                scalars += self.describe_struct(field.type, member)
            elif field.shape is Shape.BOOL:
                scalars.append(scalar("uint8", 1 if member else 0))
            else:
                scalars.append(scalar(field.kind, member))

        return scalars

    def struct_types(self, struct_type: type) -> list[str]:
        """The scalar types of a struct, in the order that they lie in its
        bytes"""
        types: list[str] = []
        for field in self.fields_of(struct_type):
            if field.shape is Shape.STRUCT:
                types += self.struct_types(field.type)
            else:
                types.append("uint8" if field.shape is Shape.BOOL else field.kind)

        return types

    # Values from JSON

    def from_json(self, owner: type, json: dict[str, Any]) -> Any:
        """The fields of a table, as ``serialize()`` takes them, or a struct,
        from JSON that holds them as the conformance suite holds values: 64-bit
        integers as strings, and the floats that JSON has no number for as
        their names"""
        values = {
            field.name: self._field_from_json(field, json[field.name])
            for field in self.fields_of(owner)
        }
        return owner(**values) if is_dataclass(owner) else values

    def _field_from_json(self, field: Field, value: Any) -> Any:
        match field.shape:
            case Shape.SCALAR:
                return from_json(field.kind, value)
            case Shape.ARRAY:
                return [from_json(field.kind, element) for element in value]
            case Shape.TABLE | Shape.STRUCT:
                return self.from_json(field.type, value)
            case Shape.VECTOR | Shape.STRUCT_ARRAY:
                return [self.from_json(field.type, item) for item in value]
            case _:
                return value

    # Drawing

    def fields_strategy(
        self, fields_type: type, depth: int = 3
    ) -> SearchStrategy[dict[str, Any]]:
        """Fields of a table of any values: scalars over each type's full
        range, with -0.0, NaN and the infinities, strings outside the Basic
        Multilingual Plane, and empty arrays and vectors. A vector of tables
        that hold vectors of themselves nests ``depth`` deep."""
        return builds(
            dict,
            **{
                field.name: self._field_strategy(field, depth)
                for field in self.fields_of(fields_type)
            },
        )

    def _field_strategy(self, field: Field, depth: int) -> SearchStrategy[Any]:
        match field.shape:
            case Shape.SCALAR:
                return scalar_values(field.kind)
            case Shape.BOOL:
                return booleans()
            case Shape.STRING:
                return STRINGS
            case Shape.ARRAY:
                return lists(scalar_values(field.kind), max_size=_MAX_ELEMENTS)
            case Shape.BOOL_ARRAY:
                return lists(booleans(), max_size=_MAX_ELEMENTS)
            case Shape.STRING_VECTOR:
                return lists(STRINGS, max_size=_MAX_ELEMENTS)
            case Shape.TABLE:
                return self.fields_strategy(field.type, depth)
            case Shape.VECTOR:
                if depth == 0:
                    return just([])
                items = self.fields_strategy(field.type, depth - 1)
                return lists(items, max_size=_MAX_ITEMS)
            case Shape.STRUCT:
                return self.struct_strategy(field.type)
            case Shape.STRUCT_ARRAY:
                return lists(self.struct_strategy(field.type), max_size=_MAX_ITEMS)

    def struct_strategy(self, struct_type: type) -> SearchStrategy[Any]:
        """Structs of any values"""
        return builds(
            struct_type,
            **{
                field.name: self._field_strategy(field, 0)
                for field in self.fields_of(struct_type)
            },
        )


def plain_structs(structs: Iterable[Any]) -> list[tuple[Any, ...]]:
    """The values of each struct, as a tuple"""
    return [astuple(item) for item in structs]


def _is_protocol(annotation: Any) -> bool:
    return getattr(annotation, "_is_protocol", False)


def _module_of(owner: Any) -> Any:
    return sys.modules[owner.__module__]


def _struct_of(protocol: type) -> type:
    """The struct of a struct's protocol of fields, ``<Struct>Fields``"""
    return getattr(_module_of(protocol), protocol.__name__.removesuffix("Fields"))


def _values_alias(fields_type: type) -> TypeAliasType:
    """The alias of a table's values, ``<Table>FieldValues``, of its
    ``<Table>Fields``"""
    name = fields_type.__name__.removesuffix("Fields")
    return getattr(_module_of(fields_type), f"{name}FieldValues")
