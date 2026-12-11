"""The tables that later changes to ``TableBuilder`` must hold, as the
builders suite writes them: tables of arrays and strings at the sizes where
a builder could switch between copying and keeping a value, many short
strings and scalars, vectors of many small tables, and a vector too long for
its table, in the shapes and with the values of every language's suite. Each
table is nested in a root, and written in the suite's two ways: from a
``TableBuilder`` of its own, nested with ``set_table()`` or ``set_vector()``,
and in place, with ``set_table_in_place()`` or ``set_vector_in_place()``.
Both ways write the same bytes, which the checks read back with
``TableReader``. A vector is also written from its items' bytes, which their
builders wrote before it's timed, with ``set_vector()``.

Every write returns the root table's bytes, from ``TableBuilder.bytes()``,
except the rejected vector's, which returns no bytes once the builder has
rejected it.
"""

from array import array
from collections.abc import Buffer, Callable, Iterable
from dataclasses import dataclass, field
from functools import cache, partial
from typing import Protocol

from tafla import TableBuilder, TableLayout, TableReader
from tafla_benchmarks.builder_shapes import OFFSET_SIZE
from tafla_benchmarks.check import RoundTripError

ARRAY_BYTE = 9
"""The byte of each uint8 array of the tables of arrays, and of the items of
the rejected vector"""

ARRAY_ELEMENTS = 1_000
"""The elements of each array of the tables of int16 and float64 arrays"""

STRING_CHARACTER = "s"
"""The character of each string of the tables of strings of 63 to 256 bytes"""

SHORT_STRING = "h" * 8
"""The string of each table of short strings"""

ITEM_STRING = "r" * 16
"""The string of each item of the vector of tables of 32 bytes"""

# The int16 and float64 arrays' elements, each its index - 500 or its index
# + 0.5, and the float32 array of each item of the vector of tables of 512
# bytes, each its index + 0.25
_INT16_ELEMENTS = array("h", range(-500, ARRAY_ELEMENTS - 500))
_FLOAT64_ELEMENTS = array("d", [j + 0.5 for j in range(ARRAY_ELEMENTS)])
_FLOAT32_ELEMENTS = array("f", [j + 0.25 for j in range(124)])

# The rejected vector's root and items have uint16 offsets, which limit a
# table to 65,535 bytes, and each item a uint8 array of 996 bytes
_UINT16_LAYOUT = TableLayout(offset_type="uint16")
_REJECTED_BYTES = bytes([ARRAY_BYTE]) * 996
_REJECTED_ERROR = f"too long for {_UINT16_LAYOUT.offset_type()} offsets"
_REJECTED = memoryview(b"")
"""What each way of the rejected vector returns, once it's rejected"""

# The alignment of float64s, from the start of the table that holds them
_FLOAT64_ALIGNMENT = _FLOAT64_ELEMENTS.itemsize


def _expect(actual: object, expected: object, what: str) -> None:
    """Raises ``RoundTripError`` unless ``actual`` equals ``expected``"""
    if actual != expected:
        raise RoundTripError(f"The {what} didn't read back")


def _float_bits(values: Iterable[float]) -> bytes:
    """The bits of floats, as float64s, which tell -0.0 from 0.0 and compare
    NaNs, as the suites compare floats. Widening float32s to float64s keeps
    their values and signs exactly."""
    return array("d", values).tobytes()


# Nested tables: a root of one field, a table that the shape fills, from a
# builder of its own nested with ``set_table()``, or with
# ``set_table_in_place()``


class NestedTable(Protocol):
    """A shape of a table nested in a root of one field"""

    def name(self) -> str: ...

    def fields(self) -> int:
        """The nested table's fields"""
        ...

    def fill(self, table: TableBuilder) -> None:
        """Sets the nested table's fields"""
        ...

    def check(self, reader: TableReader, table: int) -> None:
        """Raises ``RoundTripError`` unless the table at ``table`` holds the
        shape's values"""
        ...


def nested_table_from_builders(shape: NestedTable) -> Buffer:
    table = TableBuilder(shape.fields())
    shape.fill(table)

    root = TableBuilder(1)
    root.set_table(table)

    return root.bytes()


def nested_table_in_place(shape: NestedTable) -> Buffer:
    root = TableBuilder(1)
    root.set_table_in_place(shape.fill, fields=shape.fields())

    return root.bytes()


def check_nested_table(data: Buffer, shape: NestedTable) -> None:
    reader = TableReader(data)
    shape.check(reader, reader.root_offset(0))


@dataclass(frozen=True, slots=True)
class Uint8Arrays:
    """A table of ``count`` uint8 arrays, each of ``length`` bytes of 9, the
    same bytes for each"""

    count: int
    length: int

    def name(self) -> str:
        return f"table of {self.count:,} uint8 arrays of {self.length} B"

    def fields(self) -> int:
        return self.count

    def fill(self, table: TableBuilder) -> None:
        data = _array_bytes(self.length)
        for _ in range(self.count):
            table.set_uint8_array(data)

    def check(self, reader: TableReader, table: int) -> None:
        data = _array_bytes(self.length)
        for index in range(self.count):
            field = reader.field_offset(table, index)
            _expect(bytes(reader.get_uint8_array(field)), data, f"array {index}")


@cache
def _array_bytes(length: int) -> bytes:
    return bytes([ARRAY_BYTE]) * length


@dataclass(frozen=True, slots=True)
class Int16Arrays:
    """A table of ``count`` int16 arrays of 1,000 elements, each its index -
    500"""

    count: int

    def name(self) -> str:
        return f"table of {self.count:,} int16 arrays of {ARRAY_ELEMENTS:,}"

    def fields(self) -> int:
        return self.count

    def fill(self, table: TableBuilder) -> None:
        for _ in range(self.count):
            table.set_int16_array(_INT16_ELEMENTS)

    def check(self, reader: TableReader, table: int) -> None:
        expected = _INT16_ELEMENTS.tolist()
        for index in range(self.count):
            field = reader.field_offset(table, index)
            _expect(reader.get_int16_array(field).tolist(), expected, f"array {index}")


@dataclass(frozen=True, slots=True)
class Float64Arrays:
    """A table of a uint8, 1, and ``count`` float64 arrays of 1,000 elements,
    each its index + 0.5, the first of which the uint8 leaves to be padded"""

    count: int

    def name(self) -> str:
        return f"table of {self.count:,} float64 arrays of {ARRAY_ELEMENTS:,}"

    def fields(self) -> int:
        return 1 + self.count

    def fill(self, table: TableBuilder) -> None:
        table.set_uint8(1)
        for _ in range(self.count):
            table.set_float64_array(_FLOAT64_ELEMENTS)

    def check(self, reader: TableReader, table: int) -> None:
        _expect(reader.get_uint8(reader.field_offset(table, 0)), 1, "uint8")

        expected = _FLOAT64_ELEMENTS.tobytes()
        for index in range(1, 1 + self.count):
            field = reader.field_offset(table, index)
            if (field + OFFSET_SIZE) % _FLOAT64_ALIGNMENT:
                raise RoundTripError(f"The float64s of array {index} aren't aligned")
            values = _float_bits(reader.get_float64_array(field).tolist())
            _expect(values, expected, f"array {index}")


@dataclass(frozen=True, slots=True)
class Strings:
    """A table of ``count`` fields, each the string"""

    count: int
    string: str

    def name(self) -> str:
        length = len(self.string.encode())
        return f"table of {self.count:,} strings of {length} B"

    def fields(self) -> int:
        return self.count

    def fill(self, table: TableBuilder) -> None:
        string = self.string
        for _ in range(self.count):
            table.set_string(string)

    def check(self, reader: TableReader, table: int) -> None:
        for index in range(self.count):
            field = reader.field_offset(table, index)
            _expect(reader.get_string(field), self.string, f"string {index}")


@dataclass(frozen=True, slots=True)
class Uint32s:
    """A table of ``count`` uint32s, each its index"""

    count: int

    def name(self) -> str:
        return f"table of {self.count:,} uint32s"

    def fields(self) -> int:
        return self.count

    def fill(self, table: TableBuilder) -> None:
        for index in range(self.count):
            table.set_uint32(index)

    def check(self, reader: TableReader, table: int) -> None:
        values = [
            reader.get_uint32(reader.field_offset(table, index))
            for index in range(self.count)
        ]
        _expect(values, list(range(self.count)), "uint32s")


# The padded document: a root of a uint8 array of one byte, 1, and a document
# of a uint32, its count of rows, an int32 column, each row's index, and a
# float64 column, each row's index + 0.5. The float64 column makes the
# document need 8-byte alignment, which the array before it doesn't leave,
# so it's padded.

_PREFIX = bytes([1])
_DOCUMENT_FIELDS = 3


@dataclass(frozen=True, slots=True)
class PaddedDocument:
    rows: int

    def name(self) -> str:
        return f"padded document of {self.rows:,} rows"

    def fill(self, document: TableBuilder) -> None:
        ints, floats = _document_columns(self.rows)
        document.set_uint32(self.rows)
        document.set_int32_array(ints)
        document.set_float64_array(floats)


@cache
def _document_columns(rows: int) -> tuple[array[int], array[float]]:
    ints = array("i", range(rows))
    floats = array("d", [row + 0.5 for row in range(rows)])

    return ints, floats


def padded_document_from_builders(document: PaddedDocument) -> Buffer:
    table = TableBuilder(_DOCUMENT_FIELDS)
    document.fill(table)

    root = TableBuilder(2)
    root.set_uint8_array(_PREFIX)
    root.set_table(table)

    return root.bytes()


def padded_document_in_place(document: PaddedDocument) -> Buffer:
    root = TableBuilder(2)
    root.set_uint8_array(_PREFIX)
    root.set_table_in_place(document.fill, fields=_DOCUMENT_FIELDS)

    return root.bytes()


def check_padded_document(data: Buffer, document: PaddedDocument) -> None:
    """Checks the prefix, the document's values, and that the document and
    its float64 column are aligned"""
    reader = TableReader(data)
    _expect(bytes(reader.get_uint8_array(reader.root_offset(0))), _PREFIX, "prefix")

    position = reader.root_offset(1)
    if position % _FLOAT64_ALIGNMENT:
        raise RoundTripError("The padded document isn't aligned")

    column = reader.field_offset(position, 2)
    if (column + OFFSET_SIZE) % _FLOAT64_ALIGNMENT:
        raise RoundTripError("The padded document's float64s aren't aligned")

    ints, floats = _document_columns(document.rows)
    rows = reader.get_uint32(reader.field_offset(position, 0))
    _expect(rows, document.rows, "count of rows")
    ints_read = reader.get_int32_array(reader.field_offset(position, 1)).tolist()
    _expect(ints_read, ints.tolist(), "int32 column")
    floats_read = _float_bits(reader.get_float64_array(column).tolist())
    _expect(floats_read, floats.tobytes(), "float64 column")


# Vectors of tables: a root of one field, a vector of tables that the shape
# fills, from a builder for each, nested with ``set_vector()``, or with
# ``set_vector_in_place()``


class TableVector(Protocol):
    """A shape of a vector of tables in a root of one field"""

    def name(self) -> str: ...

    def items(self) -> range:
        """The items' indexes"""
        ...

    def fields(self) -> int:
        """The fields of each item"""
        ...

    def fill(self, item: TableBuilder, index: int) -> None:
        """Sets the fields of item ``index``"""
        ...

    def check(self, reader: TableReader, item: int, index: int) -> None:
        """Raises ``RoundTripError`` unless the table at ``item`` holds item
        ``index``'s values"""
        ...


def vector_from_builders(vector: TableVector) -> Buffer:
    fields = vector.fields()
    items: list[TableBuilder] = []
    for index in vector.items():
        item = TableBuilder(fields)
        vector.fill(item, index)
        items.append(item)

    root = TableBuilder(1)
    root.set_vector(items)

    return root.bytes()


def vector_in_place(vector: TableVector) -> Buffer:
    root = TableBuilder(1)
    root.set_vector_in_place(vector.items(), vector.fill, fields=vector.fields())

    return root.bytes()


def check_vector(data: Buffer, vector: TableVector) -> None:
    """Checks the number of items, and every item's values"""
    reader = TableReader(data)
    items = reader.get_vector_offsets(reader.root_offset(0))
    _expect(len(items), len(vector.items()), "number of items")

    for index, item in enumerate(items):
        vector.check(reader, item, index)


@dataclass(frozen=True, slots=True)
class ItemBytes:
    """A vector of tables whose items are given as their bytes, which each
    item's builder writes before the row is timed"""

    vector: TableVector
    items: tuple[bytes, ...] = field(init=False, repr=False, compare=False)

    def __post_init__(self) -> None:
        items = tuple(_item_bytes(self.vector, index) for index in self.vector.items())
        object.__setattr__(self, "items", items)

    def name(self) -> str:
        return f"{self.vector.name()} from bytes"


def _item_bytes(vector: TableVector, index: int) -> bytes:
    item = TableBuilder(vector.fields())
    vector.fill(item, index)

    return bytes(item.bytes())


def vector_from_bytes(shape: ItemBytes) -> Buffer:
    root = TableBuilder(1)
    root.set_vector(shape.items)

    return root.bytes()


def item_bytes_from_builders(shape: ItemBytes) -> Buffer:
    return vector_from_builders(shape.vector)


def check_item_bytes(data: Buffer, shape: ItemBytes) -> None:
    check_vector(data, shape.vector)


@dataclass(frozen=True, slots=True)
class SmallTables:
    """A vector of ``count`` tables of 32 bytes, each of a uint32, its index,
    and a string of 16 bytes"""

    count: int

    def name(self) -> str:
        return f"vector of {self.count:,} tables of 32 B"

    def items(self) -> range:
        return range(self.count)

    def fields(self) -> int:
        return 2

    def fill(self, item: TableBuilder, index: int) -> None:
        item.set_uint32(index)
        item.set_string(ITEM_STRING)

    def check(self, reader: TableReader, item: int, index: int) -> None:
        values = (
            reader.get_uint32(reader.field_offset(item, 0)),
            reader.get_string(reader.field_offset(item, 1)),
        )
        _expect(values, (index, ITEM_STRING), f"item {index}")


@dataclass(frozen=True, slots=True)
class LargeTables:
    """A vector of ``count`` tables of 512 bytes, each of a uint32, its index,
    and a float32 array of 124 elements, each its index + 0.25"""

    count: int

    def name(self) -> str:
        return f"vector of {self.count:,} tables of 512 B"

    def items(self) -> range:
        return range(self.count)

    def fields(self) -> int:
        return 2

    def fill(self, item: TableBuilder, index: int) -> None:
        item.set_uint32(index)
        item.set_float32_array(_FLOAT32_ELEMENTS)

    def check(self, reader: TableReader, item: int, index: int) -> None:
        floats = reader.get_float32_array(reader.field_offset(item, 1))
        values = (
            reader.get_uint32(reader.field_offset(item, 0)),
            _float_bits(floats.tolist()),
        )
        _expect(values, (index, _float_bits(_FLOAT32_ELEMENTS)), f"item {index}")


# The rejected vector: a root of uint16 offsets, of a vector of ``count``
# tables of 1,000 bytes, each of a uint8 array of 996 bytes of 9, which the
# builder rejects, since the items make the table longer than uint16 offsets
# reach. Each way checks that it's rejected, with the builder's error, and
# returns no bytes.


@dataclass(frozen=True, slots=True)
class RejectedVector:
    count: int

    def name(self) -> str:
        return f"rejected vector of {self.count:,} tables of 1,000 B"


def rejected_vector_from_builders(vector: RejectedVector) -> Buffer:
    items: list[TableBuilder] = []
    for index in range(vector.count):
        item = TableBuilder(1, _UINT16_LAYOUT)
        _fill_rejected_item(item, index)
        items.append(item)

    root = TableBuilder(1, _UINT16_LAYOUT)

    return _rejected(vector, partial(root.set_vector, items))


def rejected_vector_in_place(vector: RejectedVector) -> Buffer:
    root = TableBuilder(1, _UINT16_LAYOUT)
    set_vector = partial(
        root.set_vector_in_place, range(vector.count), _fill_rejected_item, fields=1
    )

    return _rejected(vector, set_vector)


def _fill_rejected_item(item: TableBuilder, _: int) -> None:
    item.set_uint8_array(_REJECTED_BYTES)


def _rejected(vector: RejectedVector, set_vector: Callable[[], object]) -> Buffer:
    """Returns no bytes once ``set_vector()`` raises the builder's error of a
    table too long for uint16 offsets, for the root's one field and the length
    that ``vector`` makes the root, and raises ``RoundTripError`` if it sets
    the vector. Any other error, such as an item's own, passes on."""
    try:
        set_vector()
    except ValueError as error:
        if (
            str(error)
            == f"Field 1 makes the table {_rejected_length(vector)} bytes, {_REJECTED_ERROR}"
        ):
            return _REJECTED
        raise

    raise RoundTripError(f"The builder wrote a vector {_REJECTED_ERROR}")


def _rejected_length(vector: RejectedVector) -> int:
    """The length that ``vector`` makes its root: the offset of the root's one
    field, the vector's count and the end of each item, and the items, each of
    an offset, its array's count and the array"""
    return 2 + 2 + vector.count * (2 + 2 + 2 + len(_REJECTED_BYTES))


def check_rejected_vector(data: Buffer, vector: RejectedVector) -> None:
    """Checks that the way returned no bytes, as it does once the builder
    has rejected the vector"""
    if memoryview(data).nbytes:
        raise RoundTripError(f"The {vector.name()} wrote a table")
