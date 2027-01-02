"""Compares the native implementation of the classes that generated code uses
with the pure-Python one, which it replaces when it's available. The rest of
the tests run against the implementation that ``tafla`` chose, and CI runs
them with each.

The two share a contract for the calls within the domain that the classes
document, which holds every call that generated code makes:

- Positions, indices, counts, sizes and a layout's version are ints from 0
  to ``sys.maxsize``. A position may lie past the bytes, and a field index
  past its table. The index of a vector's item may be any int, since
  generated code's views pass on their callers': a ``StringVector`` counts a
  negative one from the end, as a sequence does, and the reader's getters of
  an item raise ``IndexError`` for any outside the vector, a negative one
  too.
- Values are of their field's type, or are listed in the package
  docstring's Conversions table, which says how each converts or fails: an
  int, a bool or an object with ``__index__()``, such as numpy's integers,
  for an integer field, a float or int for a float field, a str for a
  string, bytes for a struct, and a buffer or an iterable of such values for
  an array.
- ``end_table()`` takes what ``start_table()`` returned,
  ``end_table_with_offset_type()`` what ``start_table_with_offset_type()``
  returned, each for the table that was started last, ``set_item_end()``
  what ``set_vector()`` returned, ``set_item_end_aligned()`` what
  ``set_vector_aligned()`` returned, and ``get_vector_item_offset()``,
  ``get_vector_item()`` and ``get_string_vector_item()`` the count that
  ``get_vector_length()`` returned. ``set_fields()`` is a table's first
  call, after the constructor, ``start_table()`` or
  ``start_table_with_offset_type()``, as its docstring says, and it and
  ``write_table()`` take the ``FixedFields`` of the table that they write,
  of its number of fields, as ``write_table_with_offset_type()`` and
  ``write_array_table_with_offset_type()`` do, created with the table's
  layout, which has no header. ``bytes()`` and ``memoryview()`` follow the end
  of every table that ``start_table_with_offset_type()`` started, whose
  offset type the writer has until then.

Within it, both write the same bytes and return the same values, and for a
documented failure, such as a value outside its field's range, a table too
long for its offset type, a slot past the bytes, or bytes that don't hold
what a read expects, both raise an exception of the same class. Their
messages and causes may differ. A scalar setter that raised wrote nothing,
in both; after any other call that raised, the writer's bytes are undefined.

Outside the domain, neither promises more than staying within the bytes:
a call raises ``TypeError``, ``ValueError``, ``OverflowError`` or what an
argument's own methods raise, or writes undefined bytes within the table, as
a field index outside its table does, and the two needn't agree. The
pure-Python writer, for one, counts a negative index from the end of the
bytes, as ``struct`` does, where the native one raises ``OverflowError``.
These tests call within the domain, and a few calls outside it check that
the native classes stay within the bytes there."""

import inspect
import os
import struct
import subprocess
import sys
import unittest
from array import array
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field
from functools import partial
from types import ModuleType
from typing import Any, override

from hypothesis import given
from hypothesis.strategies import (
    DataObject,
    DrawFn,
    SearchStrategy,
    binary,
    booleans,
    builds,
    characters,
    composite,
    data,
    floats,
    integers,
    just,
    lists,
    none,
    one_of,
    sampled_from,
    text,
    tuples,
)

import tafla
from tafla import (
    OffsetType,
    fixed_fields,
    layout,
    string_vector,
    table_builder,
    table_reader,
    table_writer,
)
from tests.tables import FORMATS, float16_view
from tests.test_fixed_fields import Misreported

try:
    from tafla import _native
except ImportError:
    _native = None

OFFSET_TYPES = ("uint8", "uint16", "uint32")
TABLE_OFFSET_TYPES: tuple[OffsetType, ...] = OFFSET_TYPES

# Positions, indices, counts and sizes, which the contract takes from 0 to
# sys.maxsize: small ones, and any, most of them past any bytes
POSITIONS: SearchStrategy[int] = one_of(integers(0, 80), integers(0, sys.maxsize))

# The indices of a vector's items, which may be any int
ITEMS: SearchStrategy[int] = one_of(integers(-8, 8), integers(-(2**70), 2**70))

# Counts of a writer's fields or of a vector's tables: small ones, and ones
# that no offset type can write, which fail before the writer allocates. The
# writers allocate what a count in between asks for, up to 16 GB.
COUNTS: SearchStrategy[int] = one_of(integers(0, 80), integers(2**32, sys.maxsize))

# Integers that values may be, which a field's type may not hold: within an
# i64, beyond it, and beyond the digits that Python converts to a string.
# They're computed from their exponents, so that Hypothesis can describe the
# strategy without converting them.
LARGE_INTEGERS: SearchStrategy[int] = builds(
    lambda exponent, below, sign: sign * (2**exponent - below),
    sampled_from([63, 64, 100, 15000]),
    sampled_from([0, 1]),
    sampled_from([1, -1]),
)
INTEGERS: SearchStrategy[int] = one_of(integers(-8, 80), integers(), LARGE_INTEGERS)

SCALARS = [*sorted(FORMATS), "bool"]


class Index:
    """An object with ``__index__()``, such as numpy's integers, which the
    classes and ``struct`` take as an integer"""

    def __init__(self, value: int) -> None:
        self.value = value

    def __index__(self) -> int:
        return self.value

    @override
    def __repr__(self) -> str:
        return f"Index({self.value!r})"


FLOATS: SearchStrategy[float] = one_of(
    floats(),
    floats(width=32),
    sampled_from([0.0, -0.0, 1e39, -1e39, 3.4028235677973366e38, 5e-324]),
    # Around a float16's overflow, which rounds to infinity, and the
    # smallest subnormal float16 and half of it, which rounds to 0
    sampled_from([65504.0, 65519.99609375, 65520.0, -65520.0, 2.0**-24, 2.0**-25]),
    # NaNs of every payload, quiet and signaling
    integers(0, 2**64 - 1).map(
        lambda bits: struct.unpack("<d", bits.to_bytes(8, "little"))[0]
    ),
)


class Int(int):
    """An int of a subclass, which ``array()`` converts as an int"""


class Float(float):
    """A float of a subclass, which ``array()`` converts as a float"""


class Doubled(list[Any]):
    """A list whose items read as twice what it holds, as ``array()`` reads
    them, through ``__getitem__()``, unlike an exact list's"""

    @override
    def __getitem__(self, index: Any) -> Any:
        return 2 * super().__getitem__(index)


class Tuple(tuple[Any, ...]):
    """A tuple of a subclass"""


# The limits of every array's elements and the integers beside them, and
# integers beyond a double
ELEMENT_LIMITS: list[int] = sorted(
    {
        limit + step
        for bits in (8, 16, 32, 64)
        for limit in (0, -(2 ** (bits - 1)), 2 ** (bits - 1) - 1, 2**bits - 1)
        for step in (-1, 0, 1)
    }
    | {2**1024, -(2**1024)}
)

# Values of an integer field, those that its type holds and those that it
# doesn't, and fractions and NaNs, which the Conversions table lists
INTEGER_VALUES: SearchStrategy[Any] = one_of(
    INTEGERS,
    sampled_from(ELEMENT_LIMITS),
    booleans(),
    builds(Int, integers(-300, 300)),
    builds(Index, integers(-300, 300)),
    FLOATS,
)

# Values of a float field: floats, and ints, beyond a double too
FLOAT_VALUES: SearchStrategy[Any] = one_of(
    FLOATS, builds(Float, FLOATS), INTEGERS, booleans()
)

# Elements of the arrays that callers pass as sequences: integers, floats and
# bools, which the native writer converts itself, their subclasses and
# objects that array() converts through __index__()
ELEMENTS: SearchStrategy[Any] = one_of(INTEGER_VALUES, FLOATS, builds(Float, FLOATS))

SEQUENCES: list[Callable[[list[Any]], Any]] = [list, tuple, Doubled, Tuple]


def sequences(elements: SearchStrategy[Any], max_size: int) -> SearchStrategy[Any]:
    """Lists and tuples of elements, and their subclasses'"""
    return tuples(sampled_from(SEQUENCES), lists(elements, max_size=max_size)).map(
        lambda drawn: drawn[0](drawn[1])
    )


class Truthless:
    """An object whose truth raises, as ``bool()`` takes it, and whose error
    both writers raise for an array of bools that holds it, as the
    Conversions table says"""

    def __bool__(self) -> bool:
        raise KeyError("no truth")

    @override
    def __repr__(self) -> str:
        return "Truthless()"


# Elements of the arrays of bools that callers pass: bools, which the native
# writer converts itself, and anything else, which both convert as bool()
# takes it, or raise its error for
BOOL_ELEMENTS: SearchStrategy[Any] = one_of(booleans(), ELEMENTS, builds(Truthless))


def convertible(kind: str) -> SearchStrategy[Any]:
    """Elements that ``array()`` converts to an array of ``kind``"""
    code = FORMATS[kind]
    if code in "efd":
        return one_of(FLOATS, integers(-(2**64), 2**64), booleans())

    bits = 8 * struct.calcsize(code)
    low = 0 if code.isupper() else -(2 ** (bits - 1))
    high = low + 2**bits - 1
    return one_of(integers(low, high), sampled_from([low, high]), booleans())


def field_values(code: str) -> SearchStrategy[Any]:
    """Values of a field of the ``struct`` format code ``code``"""
    if code in "efd":
        return FLOAT_VALUES
    if code == "?":
        return one_of(booleans(), INTEGERS, FLOATS)
    if code.endswith("s"):
        # Bytes of the struct's size, which another length lies outside
        size = int(code[:-1])
        return one_of(
            binary(min_size=size, max_size=size),
            binary(min_size=size, max_size=size).map(bytearray),
        )
    return INTEGER_VALUES


@dataclass
class Implementation:
    """The classes of one implementation, which never mix with the other's"""

    name: str
    TableReader: Any
    FixedFields: Any
    TableLayout: Any
    TableWriter: Any
    StringVector: Any


PURE = Implementation(
    "python",
    table_reader.TableReader,
    fixed_fields.FixedFields,
    layout.TableLayout,
    table_writer.TableWriter,
    string_vector.StringVector,
)


def native_implementation(module: ModuleType) -> Implementation:
    return Implementation(
        "native",
        module.TableReader,
        module.FixedFields,
        module.TableLayout,
        module.TableWriter,
        module.StringVector,
    )


@dataclass(frozen=True)
class Raised:
    """An error as the contract compares it: by its class alone"""

    error: type[BaseException]


def outcome(call: Callable[[], object]) -> object:
    """What a call returns, in a form that compares floats by their bits and
    views by their contents, or the class of the error that it raises"""
    try:
        return comparable(call())
    except Exception as error:  # noqa: BLE001
        return Raised(type(error))


def comparable(value: object) -> object:
    if isinstance(value, float):
        return ("float", struct.pack("<d", value))
    if isinstance(value, memoryview):
        return ("view", value.format, value.shape, value.tobytes())
    if isinstance(value, array):
        return ("array", value.typecode, value.tobytes())
    if isinstance(value, (list, tuple)):
        return (type(value).__name__, *(comparable(item) for item in value))
    return value


type Description = tuple[int, list[Any], bool]


@composite
def descriptions(draw: DrawFn, depth: int = 1) -> Description:
    """A ``FixedFields``' arguments: the table's fields, the formats of its
    leading fields, nested tables' as descriptions, and whether a string
    follows them. A few are fewer fields than they describe, which both
    reject."""
    nested = descriptions(depth - 1).map(lambda nested: (*nested[:2], False))
    format_strategy: SearchStrategy[Any] = sampled_from(
        ["b", "B", "h", "H", "i", "I", "q", "Q", "e", "f", "d", "?", "3s", "8s"]
    )
    if depth > 0:
        format_strategy = one_of(format_strategy, nested)

    formats = draw(lists(format_strategy, max_size=4))
    string = draw(booleans()) if depth == 1 else False
    extra = draw(integers(-2, 2))
    fields = max(len(formats) + string + extra, 0)
    return fields, formats, string


@composite
def values_of(draw: DrawFn, description: Description) -> tuple[Any, ...]:
    """Values of the fields that ``description`` describes, as
    ``set_fields()`` takes them, with a nested table's in place of it"""
    _, formats, _ = description
    values: list[Any] = []
    for each in formats:
        if isinstance(each, tuple):
            values.extend(draw(values_of(each)))
        else:
            values.append(draw(field_values(each)))
    return tuple(values)


# A string of fixed fields, and a lone surrogate, which the writers reject
FIELD_STRINGS: SearchStrategy[str] = one_of(
    text(max_size=4), sampled_from(["\ud800", "é" * 300])
)


def fixed_fields_of(
    implementation: Implementation,
    description: Description,
    table_layout: Any = None,
) -> Any:
    fields, formats, string = description
    arguments = [
        fixed_fields_of(implementation, each) if isinstance(each, tuple) else each
        for each in formats
    ]
    return implementation.FixedFields(
        fields, *arguments, string=string, layout=table_layout
    )


def item_fields_of(
    implementation: Implementation,
    description: Description,
    offset_type: OffsetType | None,
) -> Any:
    """The fields of a vector's items: of the vector's table's offset type,
    or of ``offset_type``, in a layout without a header"""
    if offset_type is None:
        return fixed_fields_of(implementation, description)

    item_layout = implementation.TableLayout(offset_type=offset_type)
    return fixed_fields_of(implementation, description, item_layout)


def layout_from(
    implementation: Any, arguments: dict[str, Any], version: int | None = None
) -> Any:
    """A layout of ``arguments``, an implementation's, with ``version`` when
    it's versioned, or version 0 without one, as a reader's layout has"""
    return implementation.TableLayout(
        sized=arguments["sized"],
        version=(0 if version is None else version) if arguments["versioned"] else None,
        offset_type=arguments["offset_type"],
    )


def layout_arguments() -> SearchStrategy[dict[str, Any]]:
    return builds(
        dict,
        sized=booleans(),
        versioned=booleans(),
        offset_type=sampled_from(OFFSET_TYPES),
    )


@unittest.skipIf(_native is None, "the native implementation isn't built")
class TestImplementations(unittest.TestCase):
    native: Implementation

    @classmethod
    @override
    def setUpClass(cls) -> None:
        assert _native is not None
        cls.native = native_implementation(_native)

    def test_tafla_uses_the_native_classes_unless_pure_python_is_forced(self) -> None:
        if tafla.IMPLEMENTATION == "native":
            self.assertIs(tafla.TableWriter, self.native.TableWriter)
            self.assertIs(tafla.TableReader, self.native.TableReader)
            self.assertIs(tafla.StringVector, self.native.StringVector)
        else:
            self.assertIs(tafla.TableWriter, PURE.TableWriter)
            self.assertIs(tafla.TableReader, PURE.TableReader)
            self.assertIs(tafla.StringVector, PURE.StringVector)

    def test_have_the_same_methods_with_the_same_parameters(self) -> None:
        for name in [
            "TableReader",
            "FixedFields",
            "TableLayout",
            "TableWriter",
            "StringVector",
        ]:
            pure, native = getattr(PURE, name), getattr(self.native, name)
            names = {
                attribute
                for attribute in dir(pure)
                if not attribute.startswith("_") or attribute in BUILDER_METHODS
            }
            for attribute in sorted(names):
                with self.subTest(cls=name, attribute=attribute):
                    self.assertTrue(hasattr(native, attribute))
                    expected = getattr(pure, attribute)
                    if not callable(expected):
                        continue
                    self.assertEqual(
                        parameters(getattr(native, attribute)), parameters(expected)
                    )

    def test_native_classes_take_a_pure_python_layout_as_a_native_one(
        self,
    ) -> None:
        arguments = {"sized": True, "versioned": True, "offset_type": "uint16"}
        tables = []
        for table_layout in [
            layout_from(self.native, arguments, 3),
            layout_from(PURE, arguments, 3),
        ]:
            fields = self.native.FixedFields(2, "h", layout=table_layout)
            writer = self.native.TableWriter(2, table_layout)
            writer.set_fields(fields, (-2,))
            writer.set_string(1, "a")
            data = bytes(writer.bytes())

            reader = self.native.TableReader(data, table_layout)
            self.assertEqual(reader.version(), 3)
            self.assertEqual(reader.get_fields(0, fields), (-2,))
            tables.append(data)

        self.assertEqual(tables[1], tables[0])

    def test_native_classes_raise_type_error_for_a_layout_of_another_type(
        self,
    ) -> None:
        for table_layout in ["uint16", None.__class__, 4]:
            with (
                self.subTest(layout=table_layout),
                self.assertRaisesRegex(TypeError, "A layout is a TableLayout"),
            ):
                self.native.TableWriter(1, table_layout)

    def test_native_reader_converts_positions_and_field_indices(self) -> None:
        class InvalidPosition:
            def __index__(self) -> int:
                raise LookupError

        reader = self.native.TableReader(struct.pack("<If", 4, -0.0))
        self.assertEqual(reader.field_offset(Int(0), Index(0)), 4)
        self.assertEqual(comparable(reader.get_float32(Index(4))), comparable(-0.0))
        with self.assertRaises(LookupError):
            reader.get_float32(InvalidPosition())
        with self.assertRaises(TypeError):
            reader.get_float32(4.0)
        with self.assertRaises(OverflowError):
            reader.field_offset(0, -1)

        # An int that fits in usize reaches the reader's bounds check even
        # when it's beyond sys.maxsize.
        maximum = 2 * sys.maxsize + 1
        for position in (sys.maxsize, maximum):
            with self.subTest(position=position):
                with self.assertRaises(tafla.DecodeError) as error:
                    reader.get_float32(position)
                self.assertEqual(error.exception.position, position)
        with self.assertRaises(OverflowError):
            reader.get_float32(maximum + 1)

    def test_native_reader_doesnt_retry_an_invalid_index(self) -> None:
        # A second conversion could give a valid position and hide the error.
        positions = iter((-1, 4))

        class ChangingPosition:
            def __index__(self) -> int:
                return next(positions)

        reader = self.native.TableReader(struct.pack("<If", 4, 1.0))
        with self.assertRaises(OverflowError):
            reader.get_float32(ChangingPosition())

    @given(data())
    def test_read_the_same_values_and_raise_the_same_errors_whatever_the_bytes(
        self, draw: DataObject
    ) -> None:
        arguments = draw.draw(layout_arguments())
        content = draw.draw(binary(max_size=48))
        description = draw.draw(descriptions())
        # The offset type of the items of a vector of fixed fields, when
        # they have one of their own
        items = draw.draw(sampled_from([None, *TABLE_OFFSET_TYPES]))
        readers = [
            (
                implementation,
                implementation.TableReader(
                    content, layout_from(implementation, arguments)
                ),
            )
            for implementation in (PURE, self.native)
        ]

        for _ in range(8):
            method = draw.draw(sampled_from(READS))
            args = draw.draw(READ_ARGUMENTS[method])
            outcomes = [
                outcome(
                    partial(
                        read, reader, implementation, method, args, description, items
                    )
                )
                for implementation, reader in readers
            ]
            self.assertEqual(outcomes[1], outcomes[0], method)

    @given(data())
    def test_view_vectors_of_strings_as_each_other_whatever_the_bytes(
        self, draw: DataObject
    ) -> None:
        """Each implementation's StringVector, of its own reader: its length,
        its strings by index, from the end too, and every string, or the
        errors that they raise"""
        arguments = draw.draw(layout_arguments())
        content = draw.draw(one_of(binary(max_size=48), STRING_VECTOR_TABLES))
        position = draw.draw(one_of(integers(0, 8), POSITIONS))
        indices = draw.draw(lists(ITEMS, max_size=4))
        outcomes = [
            outcome(
                partial(
                    view_strings, implementation, arguments, content, position, indices
                )
            )
            for implementation in (PURE, self.native)
        ]
        self.assertEqual(outcomes[1], outcomes[0])

    def test_native_string_vector_rejects_a_pure_python_reader(self) -> None:
        reader = PURE.TableReader(bytes(8))

        with self.assertRaises(TypeError):
            self.native.StringVector(reader, 0)

    @given(data())
    def test_write_the_same_bytes_and_raise_the_same_errors_whatever_the_calls(
        self, draw: DataObject
    ) -> None:
        arguments = draw.draw(layout_arguments())
        description = draw.draw(descriptions())
        # Often the number of fields that the description's fixed fields are
        # of, which set_fields() needs
        fields = draw.draw(one_of(just(description[0]), integers(0, 6), COUNTS))
        version = draw.draw(one_of(none(), integers(-1, 300), POSITIONS))
        calls = draw.draw(lists(writes(description), max_size=10))

        self.assert_same_writes(arguments, fields, version, description, calls)

    @given(data())
    def test_write_the_same_arrays_from_lists_and_tuples_of_any_elements(
        self, draw: DataObject
    ) -> None:
        """An exact list or tuple of ints, floats and bools is converted
        natively, and any other as ``array()`` converts it: each writes the
        same elements, or raises the same error, for every array type, after
        fields that pad it, and while a view of the bytes is held"""
        arguments = draw.draw(layout_arguments())
        kind = draw.draw(sampled_from(sorted(FORMATS)))
        values = draw.draw(
            one_of(
                sequences(convertible(kind), max_size=40),
                sequences(one_of(convertible(kind), ELEMENTS), max_size=6),
            )
        )
        leading = draw.draw(integers(0, 3))

        calls: list[tuple[str, tuple[Any, ...]]] = [
            ("set_uint8", (index, 1)) for index in range(leading)
        ]
        if draw.draw(booleans()):
            calls.append(("hold_view", ()))
        calls.append((f"set_{kind}_array", (leading, values)))

        self.assert_same_writes(arguments, leading + 1, None, (0, [], False), calls)

    @given(data())
    def test_write_the_same_arrays_of_bools_from_lists_and_tuples_of_any_values(
        self, draw: DataObject
    ) -> None:
        """An exact list or tuple of bools is converted natively, and any
        other values as ``bool()`` takes them: each writes the same bytes of 1
        and 0, or raises the same error, after fields that pad it, and while
        a view of the bytes is held"""
        arguments = draw.draw(layout_arguments())
        values = draw.draw(
            one_of(
                sequences(booleans(), max_size=40),
                sequences(BOOL_ELEMENTS, max_size=6),
            )
        )
        leading = draw.draw(integers(0, 3))

        calls: list[tuple[str, tuple[Any, ...]]] = [
            ("set_uint8", (index, 1)) for index in range(leading)
        ]
        if draw.draw(booleans()):
            calls.append(("hold_view", ()))
        calls.append(("set_bool_array", (leading, values)))

        self.assert_same_writes(arguments, leading + 1, None, (0, [], False), calls)

    @given(data())
    def test_write_the_same_aligned_vectors_after_fields_of_any_length(
        self, draw: DataObject
    ) -> None:
        """A vector of items of any lengths, started and ended by the aligned
        calls as generated code makes them, at any alignment, and at what
        isn't one, after bytes that start it at any offset: each pads it the
        same, or raises the same error, while a view of the bytes is held
        too"""
        arguments = draw.draw(layout_arguments())
        leading = draw.draw(binary(max_size=9))
        items = draw.draw(lists(binary(max_size=12), max_size=4))
        alignment = draw.draw(ALIGNMENTS)
        count = len(items)

        calls: list[tuple[str, tuple[Any, ...]]] = [("set_struct", (0, leading))]
        if draw.draw(booleans()):
            calls.append(("hold_view", ()))
        calls.append(("set_vector_aligned", (1, count, alignment)))
        for index, item in enumerate(items):
            calls += [
                ("start_table", (1,)),
                ("set_struct", (0, item)),
                ("end_table", ()),
                ("set_item_end_aligned", (index, count, alignment)),
            ]
        calls.append(("set_uint8", (2, 1)))

        self.assert_same_writes(arguments, 3, None, (0, [], False), calls)

    @given(data())
    def test_convert_the_same_arrays_for_the_builder_from_any_values(
        self, draw: DataObject
    ) -> None:
        """``TableBuilder`` converts an array when it's set, through the
        writer's conversions, which convert an exact list or tuple of ints,
        floats and bools natively, and anything else as the pure-Python ones
        do: each returns the same elements, or raises the same error"""
        kind = draw.draw(sampled_from(SCALARS))
        if kind == "bool":
            values = draw.draw(
                one_of(
                    sequences(booleans(), max_size=40),
                    sequences(BOOL_ELEMENTS, max_size=6),
                )
            )
        else:
            values = draw.draw(
                one_of(
                    sequences(convertible(kind), max_size=40),
                    sequences(one_of(convertible(kind), ELEMENTS), max_size=6),
                )
            )

        pure, native = (
            outcome(partial(builder_elements, implementation, kind, values))
            for implementation in (PURE, self.native)
        )

        self.assertEqual(native, pure)

    def test_write_what_appends_no_bytes_while_a_view_is_held(self) -> None:
        """Regressions: the native writer raised BufferError for any write
        while a view was held, rather than for those that change the bytes'
        length, as the pure-Python one does"""
        arguments = {"sized": True, "versioned": False, "offset_type": "uint16"}
        view = ("hold_view", ())
        cases = [
            (0, (0, [], False), [view, ("set_fields", ((), ""))]),
            (2, (2, [], False), [view, ("set_fields", ((), ""))]),
            (
                1,
                (0, [], False),
                [view, ("set_table", (0, 1)), ("write_table", ((), ""))],
            ),
            (1, (0, [], False), [view, ("start_table", (0,)), ("end_table", ())]),
            (1, (0, [], False), [view, ("set_struct", (0, b""))]),
        ]
        for fields, description, calls in cases:
            with self.subTest(fields=fields, description=description, calls=calls):
                self.assert_same_writes(arguments, fields, None, description, calls)

    def test_raise_the_same_error_for_fixed_fields_while_a_view_is_held(
        self,
    ) -> None:
        """Regressions: the native set_fields() raised BufferError before
        packing the values, where the pure-Python one raises the first
        setter's error for one that doesn't pack"""
        arguments = {"sized": False, "versioned": False, "offset_type": "uint32"}
        view = ("hold_view", ())
        cases = [
            ((1, ["b"], False), [view, ("set_fields", ((1000,), ""))]),
            ((2, ["b", "B"], False), [view, ("set_fields", ((1000, 1), ""))]),
            ((2, ["b", "B"], False), [view, ("set_fields", ((1, 1000), ""))]),
            ((2, ["b"], True), [view, ("set_fields", ((1,), "\ud800"))]),
            (
                (1, ["b"], False),
                [view, ("set_vector_tables", (0, [((1000,), "")], 0, None))],
            ),
        ]
        for description, calls in cases:
            with self.subTest(description=description, calls=calls):
                fields = description[0]
                self.assert_same_writes(arguments, fields, None, description, calls)

    def test_raise_the_same_error_for_a_nested_table_too_long_for_its_slots(
        self,
    ) -> None:
        """Regressions: start_table() raised MemoryError natively and
        OverflowError in pure Python for the slots of 2**63 - 1 fields, as
        each failed to allocate them, before both checked them against the
        offset type"""
        for offset_type in OFFSET_TYPES:
            arguments = {"sized": False, "versioned": False, "offset_type": offset_type}
            for count in [300, 2**30, 2**62, sys.maxsize]:
                with self.subTest(offset_type=offset_type, count=count):
                    calls = [("set_table", (0, 1)), ("start_table", (count,))]
                    self.assert_same_writes(arguments, 1, None, (0, [], False), calls)

            # A nested table whose offsets don't fit, which write_table()
            # starts as start_table() does
            with self.subTest(offset_type=offset_type, nested=300):
                calls = [("set_table", (0, 1)), ("write_table", ((1,), ""))]
                description = (300, ["b"], False)
                self.assert_same_writes(arguments, 1, None, description, calls)

    def test_native_writer_stays_within_the_bytes_outside_the_domain(self) -> None:
        """Calls outside the contract's domain, which the implementations
        needn't agree on, raise or write within the native writer's bytes"""
        allowed = (TypeError, ValueError, OverflowError)
        for call in [
            lambda writer: writer.set_int8(-1, 1),
            lambda writer: writer.set_int8(2**64, 1),
            lambda writer: writer.set_string(-1, "a"),
            lambda writer: writer.start_table(-1),
            lambda writer: writer.set_vector(0, -1),
            lambda writer: writer.set_vector_aligned(0, -1, 8),
            lambda writer: writer.set_vector_aligned(0, 1, 2.0),
            lambda writer: writer.set_item_end_aligned(0, -1, 2, 8),
            lambda writer: writer.set_struct_array(0, b"", -1, 1),
            lambda writer: writer.set_table(0, 2.0),
        ]:
            writer = self.native.TableWriter(2)
            with self.subTest(call=call), self.assertRaises(allowed):
                call(writer)

        # A parent and a vector that the writer didn't return, past its bytes
        writer = self.native.TableWriter(2)
        writer.end_table(2**40)
        with self.assertRaises(ValueError):
            writer.set_uint8(0, 1)

        writer = self.native.TableWriter(2)
        writer.set_vector(1, 1)
        with self.assertRaises(ValueError):
            writer.set_item_end(2**40, 0)

        writer = self.native.TableWriter(2)
        writer.set_vector_aligned(1, 2, 8)
        with self.assertRaises(ValueError):
            writer.set_item_end_aligned(2**40, 0, 2, 8)

        # Regression: the bytes of a table whose header is shorter than a
        # slot of a nested table that hasn't ended, which panicked
        sized = self.native.TableLayout(sized=True, offset_type="uint8")
        for offset_type, raises in (
            ("uint32", True),
            ("uint16", True),
            ("uint8", False),
        ):
            writer = self.native.TableWriter(0, sized)
            writer.start_table_with_offset_type(0, offset_type)
            with self.subTest(offset_type=offset_type):
                if raises:
                    with self.assertRaises(allowed):
                        writer.bytes()
                    with self.assertRaises(allowed):
                        memoryview(writer)
                else:
                    self.assertEqual(bytes(writer.bytes()), b"\x01")

        reader = self.native.TableReader(bytes(8))
        for read in [
            lambda: reader.get_int8(-1),
            lambda: reader.get_struct(0, -1),
            lambda: reader.field_offset(sys.maxsize, sys.maxsize),
            lambda: reader.get_vector_item_offset(0, 2**64, 0),
        ]:
            with self.subTest(read=read), self.assertRaises(allowed):
                read()

    def assert_same_writes(
        self,
        arguments: dict[str, Any],
        fields: int,
        version: int | None,
        description: Description,
        calls: list[tuple[str, tuple[Any, ...]]],
    ) -> None:
        """Makes the same calls to a writer of each implementation, which
        return the same and raise the same errors, and write the same bytes,
        until a call other than a scalar setter raises, after which the
        bytes are undefined"""
        writers: list[tuple[Implementation, Any]] = []
        constructed = [
            outcome(
                partial(
                    create_writer, writers, implementation, arguments, fields, version
                )
            )
            for implementation in (PURE, self.native)
        ]
        self.assertEqual(constructed[1], constructed[0])
        if len(writers) < 2:
            return

        try:
            for method, args in calls:
                outcomes = [
                    outcome(
                        partial(
                            write, writer, implementation, method, args, description
                        )
                    )
                    for implementation, writer in writers
                ]
                self.assertEqual(outcomes[1], outcomes[0], method)
                if isinstance(outcomes[0], Raised) and method not in SCALAR_SETTERS:
                    return

            # The bytes follow the end of each table of its own offset type
            for method in reversed(self.unended(writers[0][1])):
                outcomes = [
                    outcome(
                        partial(write, writer, implementation, method, (), description)
                    )
                    for implementation, writer in writers
                ]
                self.assertEqual(outcomes[1], outcomes[0], method)
                if isinstance(outcomes[0], Raised):
                    return

            for _, writer in writers:
                write(writer, PURE, "release_views", (), description)
            written = [outcome(writer.bytes) for _, writer in writers]
            self.assertEqual(written[1], written[0])
        finally:
            for _, writer in writers:
                write(writer, PURE, "release_views", (), description)
                STATES.pop(id(writer), None)

    @staticmethod
    def unended(writer: Any) -> list[str]:
        """The calls that end the tables that were started and haven't
        ended, in the order of their starts, from the first that
        ``start_table_with_offset_type()`` started"""
        ends = [method for method, _ in STATES[id(writer)].parents]
        if "end_table_with_offset_type" not in ends:
            return []
        return ends[ends.index("end_table_with_offset_type") :]

    @given(data())
    def test_write_and_read_fixed_fields_as_each_other_whatever_the_values(
        self, draw: DataObject
    ) -> None:
        """Values that fit their fields, and others, as set_fields() and
        write_table() take them, which fall back to the setters, and the
        fields read back from the table, and from it with a byte replaced"""
        arguments = draw.draw(layout_arguments())
        description = draw.draw(descriptions())
        values = draw.draw(values_of(description))
        string = draw.draw(FIELD_STRINGS)
        fixed = FixedTable(arguments, description, draw.draw(booleans()))
        written = [
            outcome(partial(fixed.write, implementation, values, string))
            for implementation in (PURE, self.native)
        ]
        self.assertEqual(written[1], written[0])

        data = getattr(written[0], "data", None)
        if not isinstance(data, bytes):
            return
        for table in [data, corrupted(data, draw.draw(CORRUPTIONS))]:
            read = [
                outcome(partial(fixed.read, implementation, table))
                for implementation in (PURE, self.native)
            ]
            self.assertEqual(read[1], read[0])

    @given(data())
    def test_write_and_read_messages_of_fixed_fields_as_each_other_in_one_call(
        self, draw: DataObject
    ) -> None:
        """write_fields() of any values and version, which fall back to the
        writer's calls, and read_fields() of what it wrote, and of it with a
        byte replaced, with its version, another and none"""
        arguments = draw.draw(layout_arguments())
        description = draw.draw(descriptions())
        values = draw.draw(values_of(description))
        string = draw.draw(FIELD_STRINGS)
        version = draw.draw(one_of(none(), integers(-1, 2**16), POSITIONS))
        written = [
            outcome(
                partial(
                    _write_message,
                    implementation,
                    arguments,
                    description,
                    values,
                    string,
                    version,
                )
            )
            for implementation in (PURE, self.native)
        ]
        self.assertEqual(written[1], written[0])

        if not isinstance(written[0], Written):
            return
        data = written[0].data
        for table in [data, corrupted(data, draw.draw(CORRUPTIONS))]:
            for expected in [version, None, 0 if version is None else version + 1]:
                read = [
                    outcome(
                        partial(
                            _read_message,
                            implementation,
                            arguments,
                            description,
                            table,
                            expected,
                        )
                    )
                    for implementation in (PURE, self.native)
                ]
                self.assertEqual(read[1], read[0])


# A byte of a table replaced, at a position taken modulo its length
CORRUPTIONS: SearchStrategy[tuple[int, int]] = tuples(
    integers(0, 2**16), integers(0, 255)
)


def corrupted(data: bytes, corruption: tuple[int, int]) -> bytes:
    at, byte = corruption
    replaced = bytearray(data)
    if replaced:
        replaced[at % len(replaced)] = byte
    return bytes(replaced)


def view_strings(
    implementation: Implementation,
    arguments: dict[str, Any],
    content: bytes,
    position: int,
    indices: list[int],
) -> list[object]:
    """What a view of the vector of strings at ``position`` reads: its
    length, its strings at ``indices`` and every string, each read's outcome
    on its own"""
    reader = implementation.TableReader(content, layout_from(implementation, arguments))
    reads: list[Callable[[], object]] = []
    # The view that the constructor makes, and the one that the reader's
    # get_string_vector() returns, which is of the same class
    for vector in (
        implementation.StringVector(reader, position),
        reader.get_string_vector(position),
    ):
        reads += [
            partial(isinstance, vector, implementation.StringVector),
            partial(len, vector),
            vector.tolist,
            partial(list, vector),
            *(partial(vector.__getitem__, index) for index in indices),
        ]
    return [outcome(read) for read in reads]


def _string_vector_table(
    offset_type: OffsetType, strings: list[str], overwrites: list[tuple[int, int]]
) -> bytes:
    """A table of a vector of strings, with some of its bytes overwritten"""
    builder = table_builder.TableBuilder(1, layout.TableLayout(offset_type=offset_type))
    builder.set_string_vector(strings)
    data = bytearray(builder.bytes())
    for at, byte in overwrites:
        data[at % len(data)] = byte
    return bytes(data)


# Tables of a vector of short strings, which fit any offset type, and some
# with bytes overwritten
STRING_VECTOR_TABLES: SearchStrategy[bytes] = builds(
    _string_vector_table,
    sampled_from(TABLE_OFFSET_TYPES),
    lists(text(characters(codec="utf-8"), max_size=4), max_size=5),
    lists(tuples(integers(0, 100), integers(0, 255)), max_size=2),
)


def _write_message(
    implementation: Implementation,
    arguments: dict[str, Any],
    description: Description,
    values: tuple[Any, ...],
    string: str,
    version: int | None,
) -> object:
    """Writes a message with ``write_fields()``, with fields of a layout of
    ``arguments``"""
    layout = layout_from(implementation, arguments, version)
    fields = fixed_fields_of(implementation, description, layout)
    data = implementation.TableWriter.write_fields(fields, values, string)
    # Bytes, which the writer's bytes() would be a view of
    assert type(data) is bytes
    return Written(data)


def _read_message(
    implementation: Implementation,
    arguments: dict[str, Any],
    description: Description,
    data: bytes,
    version: int | None,
) -> object:
    layout = layout_from(implementation, arguments)
    fields = fixed_fields_of(implementation, description, layout)
    return implementation.TableReader.read_fields(data, fields, version)


# Imports tafla with a finder that the module tafla._native finds first,
# which raises the error that a missing or a broken module raises, of the
# module named missing, and prints
# the implementation that tafla chose and the warnings that importing it gave
IMPORT_WITH_NATIVE_MODULE = """
import sys, warnings

class Finder:
    def find_spec(self, name, path=None, target=None):
        if name == "tafla._native":
            raise {error}("{message}", name={missing!r})
        return None

sys.meta_path.insert(0, Finder())
with warnings.catch_warnings(record=True) as caught:
    warnings.simplefilter("always")
    import tafla
print(tafla.IMPLEMENTATION)
for warning in caught:
    print(warning.category.__name__, warning.message)
"""


class TestChoice(unittest.TestCase):
    """How ``tafla`` chooses its implementation when the native module is
    missing, as without a native wheel, or fails to import, as a module built
    for another Python does"""

    def import_tafla(
        self, error: str, message: str, missing: str = "tafla._native"
    ) -> list[str]:
        code = IMPORT_WITH_NATIVE_MODULE.format(
            error=error, message=message, missing=missing
        )
        environment = {
            name: value
            for name, value in os.environ.items()
            if name != "TAFLA_PUREPYTHON"
        }
        result = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            env=environment,
            check=True,
        )
        return result.stdout.splitlines()

    def test_uses_pure_python_silently_when_the_native_module_is_missing(
        self,
    ) -> None:
        printed = self.import_tafla(
            "ModuleNotFoundError", "No module named 'tafla._native'"
        )
        self.assertEqual(printed, ["python"])

    def test_warns_when_the_native_module_fails_to_import(self) -> None:
        printed = self.import_tafla("ImportError", "undefined symbol: PyFoo")

        self.assertEqual(printed[0], "python")
        self.assertEqual(len(printed), 2)
        self.assertRegex(printed[1], r"^RuntimeWarning .*undefined symbol: PyFoo")

    def test_warns_when_a_module_that_the_native_module_imports_is_missing(
        self,
    ) -> None:
        printed = self.import_tafla(
            "ModuleNotFoundError", "No module named 'other'", "other"
        )
        self.assertEqual(printed[0], "python")
        self.assertRegex(printed[1], r"^RuntimeWarning ")


def create_writer(
    writers: list[tuple[Implementation, Any]],
    implementation: Implementation,
    arguments: dict[str, Any],
    fields: int,
    version: int | None,
) -> None:
    """Appends a writer, unless creating it raises"""
    table_layout = layout_from(implementation, arguments, version)
    writer = implementation.TableWriter(fields, table_layout)
    writers.append((implementation, writer))
    STATES[id(writer)] = WriterState(fields=[fields])


@dataclass(frozen=True)
class FixedTable:
    """A table that starts with fixed fields, of a layout, or that nests a
    table of them in its last field"""

    arguments: dict[str, Any]
    description: Description
    nested: bool

    def fields(self, implementation: Implementation) -> Any:
        table_layout = layout_from(implementation, self.arguments, 1)
        root_layout = None if self.nested else table_layout
        return fixed_fields_of(implementation, self.description, root_layout)

    def write(
        self, implementation: Implementation, values: tuple[Any, ...], string: str
    ) -> Written:
        table_layout = layout_from(implementation, self.arguments, 1)
        fields = self.fields(implementation)
        if self.nested:
            # A parent whose last field is the table
            writer = implementation.TableWriter(self.description[0] + 1, table_layout)
            writer.set_table(self.description[0], 1)
            writer.write_table(fields, values, string)
        else:
            writer = implementation.TableWriter(self.description[0], table_layout)
            writer.set_fields(fields, values, string)
        return Written(bytes(writer.bytes()))

    def read(self, implementation: Implementation, data: bytes) -> object:
        table_layout = layout_from(implementation, self.arguments)
        reader = implementation.TableReader(data, table_layout)
        position = reader.root_offset(self.description[0]) if self.nested else 0
        return reader.get_fields(position, self.fields(implementation))


@dataclass(frozen=True)
class Written:
    data: bytes


# The writer's private methods that TableBuilder calls
BUILDER_METHODS = {
    "_as_elements",
    "_as_float16_elements",
    "_bool_bytes",
    "_checked",
    "_copy_table",
    "_set_encoded_string",
    "_set_encoded_string_vector",
}


def builder_elements(
    implementation: Implementation, kind: str, values: Any
) -> tuple[str, bytes]:
    """The format and bytes of the elements that ``TableBuilder`` records
    for an array of ``kind`` set from ``values``"""
    writer = implementation.TableWriter
    if kind == "bool":
        elements = writer._bool_bytes(values)
    elif kind == "float16":
        elements = writer._as_float16_elements(values)
    else:
        elements = writer._as_elements(FORMATS[kind], values)

    view = memoryview(elements)
    return view.format, view.tobytes()


def parameters(method: Callable[..., object]) -> list[str]:
    """The names of a method's parameters, without ``self``"""
    names = list(inspect.signature(method).parameters)
    return names[1:] if names and names[0] in {"self", "cls"} else names


SCALAR_READS = [f"get_{kind}" for kind in sorted(FORMATS)]
ARRAY_READS = [f"get_{kind}_array" for kind in sorted(FORMATS)]

READS = [
    *SCALAR_READS,
    *ARRAY_READS,
    "get_bool_array",
    "get_string",
    "root_offset",
    "field_offset",
    "get_struct",
    "get_struct_array",
    "get_vector_length",
    "get_vector_offset",
    "get_vector_item_offset",
    "get_vector_item",
    "get_vector_offsets",
    "get_vector_item_bytes",
    "get_fields",
    "get_vector_fields",
    "iter_vector_fields",
    "get_strings",
    "get_string_vector_item",
    "offset_size",
    "size",
    "version",
    "bytes",
]

SIZES = one_of(integers(0, 20), POSITIONS)

READ_ARGUMENTS: dict[str, SearchStrategy[tuple[Any, ...]]] = {
    **{method: tuples(POSITIONS) for method in SCALAR_READS + ARRAY_READS},
    "get_bool_array": tuples(POSITIONS),
    "get_string": tuples(POSITIONS),
    "root_offset": tuples(POSITIONS),
    "field_offset": tuples(POSITIONS, POSITIONS),
    "get_struct": tuples(POSITIONS, SIZES),
    "get_struct_array": tuples(POSITIONS, SIZES),
    "get_vector_length": tuples(POSITIONS),
    "get_vector_offset": tuples(POSITIONS, ITEMS),
    # The item, of the vector's count, which read() reads first
    "get_vector_item_offset": tuples(POSITIONS, ITEMS),
    "get_vector_item": tuples(POSITIONS, ITEMS),
    "get_strings": tuples(POSITIONS),
    "get_string_vector_item": tuples(POSITIONS, ITEMS),
    "get_vector_offsets": tuples(POSITIONS),
    "get_vector_item_bytes": tuples(POSITIONS),
    "get_fields": tuples(POSITIONS),
    "get_vector_fields": tuples(POSITIONS),
    # Whether the items are read by their index
    "iter_vector_fields": tuples(POSITIONS, booleans()),
    "offset_size": just(()),
    "size": just(()),
    "version": just(()),
    "bytes": just(()),
}


def read(
    reader: Any,
    implementation: Implementation,
    method: str,
    args: tuple[Any, ...],
    description: Description,
    item_offset_type: OffsetType | None = None,
) -> object:
    if method == "get_fields":
        # A nested table's fields, for any offset type
        fields = fixed_fields_of(implementation, description)
        return reader.get_fields(*args, fields)
    if method == "get_vector_fields":
        fields = item_fields_of(implementation, description, item_offset_type)
        return reader.get_vector_fields(*args, fields)
    if method == "iter_vector_fields":
        position, by_index = args
        fields = item_fields_of(implementation, description, item_offset_type)
        return _items_until_error(
            reader.iter_vector_fields(
                position, fields, lambda key: ("read", key), by_index=by_index
            )
        )
    if method in {
        "get_vector_item_offset",
        "get_vector_item",
        "get_string_vector_item",
    }:
        # The count that get_vector_length() returns, as the contract has it
        position, index = args
        count = reader.get_vector_length(position)
        return getattr(reader, method)(position, count, index)
    return getattr(reader, method)(*args)


def _items_until_error(items: Iterator[object]) -> list[object]:
    """Each item that ``items`` gives, comparable, and then the error that it
    raises, if any, as ``outcome()`` describes it"""
    taken: list[object] = []
    while True:
        item = outcome(partial(next, items, StopIteration))
        if item is StopIteration:
            return taken
        taken.append(item)
        if isinstance(item, Raised):
            return taken


ARRAYS: SearchStrategy[Any] = one_of(
    lists(one_of(integers(-130, 300), INTEGERS, FLOATS), max_size=4),
    sequences(one_of(integers(-130, 300), ELEMENTS), max_size=4),
    builds(array, just("i"), lists(integers(-(2**31), 2**31 - 1), max_size=4)),
    builds(array, just("d"), lists(FLOATS, max_size=4)),
    builds(array, just("B"), lists(integers(0, 255), max_size=4)),
    # Float16s of any bits, NaNs with payloads too, which the float16 setters
    # write as they are
    binary(max_size=8).map(lambda data: float16_view(data[: len(data) // 2 * 2])),
    binary(max_size=8),
    binary(min_size=2, max_size=8).map(lambda data: memoryview(data)[::2]),
)

# What callers pass as an array of bools: sequences of any values, and other
# iterables, of bytes and of ints
BOOL_ARRAYS: SearchStrategy[Any] = one_of(
    sequences(BOOL_ELEMENTS, max_size=4),
    binary(max_size=8),
    builds(array, just("i"), lists(integers(-2, 2), max_size=4)),
)

# Structs as bytes, and as a buffer that isn't C-contiguous, which the
# writers reject
STRUCTS: SearchStrategy[Any] = one_of(
    binary(max_size=12),
    binary(max_size=12).map(bytearray),
    binary(min_size=2, max_size=12).map(lambda data: memoryview(data)[::2]),
)

ALIGNMENTS: SearchStrategy[int] = sampled_from([1, 2, 4, 8, 0, 3, 16])

INDICES = one_of(integers(0, 8), POSITIONS)

# Strings as the writers take them, and a lone surrogate, which they reject
WRITTEN_STRINGS: SearchStrategy[str] = one_of(
    text(characters(codec="utf-8"), max_size=6), just("\ud800"), just("é" * 300)
)

# Vectors of strings: lists and tuples of strings, of their subclasses, a str,
# which the writers reject, and sequences whose len() isn't their number
STRING_VECTOR_VALUES: SearchStrategy[Any] = one_of(
    sequences(WRITTEN_STRINGS, max_size=4),
    WRITTEN_STRINGS,
    tuples(lists(WRITTEN_STRINGS, max_size=3), sampled_from([-1, 1])).map(
        lambda drawn: Misreported(drawn[0], max(len(drawn[0]) + drawn[1], 0))
    ),
)

SCALAR_SETTERS = {f"set_{kind}" for kind in FORMATS}


def writes(description: Description) -> SearchStrategy[tuple[str, tuple[Any, ...]]]:
    """Calls of a writer, with fixed fields that ``description`` describes"""
    scalars = [
        tuples(just(f"set_{kind}"), tuples(INDICES, field_values(code)))
        for kind, code in sorted(FORMATS.items())
    ]
    counts = one_of(
        just(description[0]),
        integers(0, 4),
        integers(5, 300),
        integers(2**30, sys.maxsize),
    )
    return one_of(
        *scalars,
        tuples(
            sampled_from([f"set_{kind}_array" for kind in sorted(FORMATS)]),
            tuples(INDICES, ARRAYS),
        ),
        tuples(just("set_bool_array"), tuples(INDICES, BOOL_ARRAYS)),
        tuples(just("set_string"), tuples(INDICES, WRITTEN_STRINGS)),
        tuples(just("set_struct"), tuples(INDICES, STRUCTS)),
        tuples(just("set_absent"), tuples(INDICES)),
        tuples(
            just("set_struct_array"),
            tuples(INDICES, STRUCTS, one_of(integers(0, 4), POSITIONS), ALIGNMENTS),
        ),
        tuples(just("set_table"), tuples(INDICES, ALIGNMENTS)),
        # Counts of the description's fields, which set_fields() can then
        # write, and of more fields than _ZEROS holds the slots of, up to
        # those whose slots no offset type addresses, which both reject
        # before allocating them
        tuples(just("start_table"), tuples(counts)),
        # The parent that the last start_table() returned, as write() keeps it
        tuples(just("end_table"), just(())),
        # A table of an offset type of its own, of any, and of what isn't one,
        # which both reject, and its end, with what the start returned
        tuples(
            just("start_table_with_offset_type"),
            tuples(
                counts,
                one_of(
                    sampled_from(OFFSET_TYPES),
                    sampled_from(OFFSET_TYPES),
                    sampled_from(["uint64", "", None, 4, ["uint8"]]),
                ),
            ),
        ),
        tuples(just("end_table_with_offset_type"), just(())),
        # A view of the bytes that's released at once, one that's held, and the
        # release of those held, between which the bytes can't grow
        tuples(sampled_from(["bytes", "hold_view", "release_views"]), just(())),
        tuples(just("set_vector"), tuples(INDICES, one_of(integers(0, 4), COUNTS))),
        # An item of the vector that the last set_vector() returned
        tuples(just("set_item_end"), tuples(one_of(integers(0, 6), POSITIONS))),
        # An aligned vector, at any alignment and at what isn't one, which
        # both reject, and an item of the vector that was started last, of
        # any count, so that it's the last one or not
        tuples(
            just("set_vector_aligned"),
            tuples(INDICES, one_of(integers(0, 4), COUNTS), ALIGNMENTS),
        ),
        tuples(
            just("set_item_end_aligned"),
            tuples(
                one_of(integers(0, 6), POSITIONS),
                one_of(integers(0, 8), COUNTS),
                ALIGNMENTS,
            ),
        ),
        tuples(
            sampled_from(["set_fields", "write_table"]),
            tuples(values_of(description), FIELD_STRINGS),
        ),
        # A table of an offset type of its own, written whole, of any
        # offset type, and one without a layout, of the table's own
        tuples(
            just("write_table_with_offset_type"),
            tuples(
                values_of(description),
                FIELD_STRINGS,
                sampled_from([None, *OFFSET_TYPES]),
            ),
        ),
        tuples(
            just("set_vector_tables"),
            tuples(
                INDICES,
                lists(tuples(values_of(description), FIELD_STRINGS), max_size=3),
                # How far the items' len() is from their number
                one_of(just(0), sampled_from([-1, 1])),
                # The items' offset type, when they have one of their own
                sampled_from([None, None, *OFFSET_TYPES]),
            ),
        ),
        tuples(just("set_string_vector"), tuples(INDICES, STRING_VECTOR_VALUES)),
        # Bytes, which needn't be UTF-8, since TableBuilder encodes them
        tuples(
            just("_set_encoded_string_vector"),
            tuples(INDICES, lists(binary(max_size=300), max_size=4)),
        ),
    )


@dataclass
class WriterState:
    """What a writer's calls returned that later calls take back: the
    parents that start_table() and start_table_with_offset_type() returned,
    each with the call that takes it back, the number of fields of the root
    and of each table that was started and hasn't ended, the vector that
    set_vector() or set_vector_aligned() returned last, and the views of its bytes that the calls
    hold, until a call releases them, or the test does"""

    fields: list[int]
    parents: list[tuple[str, Any]] = field(default_factory=list)
    vector: int | None = None
    # Whether no field of the table has been written, so that set_fields()
    # may write its leading fields
    at_start: bool = True
    views: list[memoryview[int]] = field(default_factory=list)


# Each writer's state, by its id
STATES: dict[int, WriterState] = {}


def write(
    writer: Any,
    implementation: Implementation,
    method: str,
    args: tuple[Any, ...],
    description: Description,
) -> object:
    state = STATES[id(writer)]
    of_offset_type = any(
        end == "end_table_with_offset_type" for end, _ in state.parents
    )
    if method in {"bytes", "hold_view"} and of_offset_type:
        return "a table of its own offset type hasn't ended"
    if method == "hold_view":
        view = memoryview(writer)
        state.views.append(view)
        return view
    if method == "release_views":
        for view in state.views:
            view.release()
        state.views.clear()
        return None
    if method == "set_fields" and not state.at_start:
        return "not the table's first call"
    if method == "set_fields" and state.fields[-1] != description[0]:
        # Outside the contract: the fast path writes the fields' slots over
        # the table's, and the fallbacks differ in whose slots they keep
        return "not fields of the table's number of fields"
    if method not in {"bytes", "hold_view", "release_views"}:
        state.at_start = method in {"start_table", "start_table_with_offset_type"}

    if method == "start_table":
        parent = writer.start_table(*args)
        state.parents.append(("end_table", parent))
        state.fields.append(args[0])
        return parent
    if method == "start_table_with_offset_type":
        parent = writer.start_table_with_offset_type(*args)
        state.parents.append(("end_table_with_offset_type", parent))
        state.fields.append(args[0])
        return parent
    if method == "end_table" and not state.parents:
        return writer.end_table(0)
    if method in {"end_table", "end_table_with_offset_type"}:
        # The table that was started last ends with the call of its start
        if not state.parents or state.parents[-1][0] != method:
            return "not the call that ends the table"
        state.fields.pop()
        return getattr(writer, method)(state.parents.pop()[1])
    if method in {"set_vector", "set_vector_aligned"}:
        state.vector = getattr(writer, method)(*args)
        return state.vector
    if method in {"set_item_end", "set_item_end_aligned"}:
        if state.vector is None:
            return "no vector"
        return getattr(writer, method)(state.vector, *args)
    if method in {"set_fields", "write_table"}:
        values, string = args
        fields = fixed_fields_of(implementation, description)
        return getattr(writer, method)(fields, values, string)
    if method == "write_table_with_offset_type":
        values, string, table_offset_type = args
        fields = item_fields_of(implementation, description, table_offset_type)
        return writer.write_table_with_offset_type(fields, values, string)
    if method == "set_vector_tables":
        index, items, misreported, item_offset_type = args
        fields = item_fields_of(implementation, description, item_offset_type)
        has_string = description[2]
        # Each item's values as set_fields() takes them, and its string last
        tables = [
            (*values, *([string] if has_string else [])) for values, string in items
        ]
        length = max(len(tables) + misreported, 0)
        return writer.set_vector_tables(index, fields, Misreported(tables, length))
    return getattr(writer, method)(*args)


if __name__ == "__main__":
    unittest.main()
