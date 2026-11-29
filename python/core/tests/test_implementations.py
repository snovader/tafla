"""Compares the native implementation of the classes that generated code uses
with the pure-Python one, which it replaces when it's available: the same
calls, with any arguments, write the same bytes, read the same values and
raise the same errors. The rest of the tests run against the implementation
that ``tafla`` chose, and CI runs them with each."""

import inspect
import os
import struct
import subprocess
import sys
import unittest
from array import array
from collections.abc import Callable, Generator, Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from functools import partial
from types import ModuleType
from typing import Any, override
from unittest.mock import patch

from hypothesis import example, given, settings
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
    deferred,
    floats,
    integers,
    just,
    lists,
    none,
    one_of,
    recursive,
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
from tests import tables
from tests.descriptions import KINDS_OF_FIELDS, UNSIZED_UINT8, any_tables
from tests.tables import FORMATS, LONGEST, Description
from tests.test_fixed_fields import Misreported
from tests.test_table_builder import outcomes as building_outcomes

try:
    from tafla import _native
except ImportError:
    _native = None

OFFSET_TYPES = ("uint8", "uint16", "uint32")
TABLE_OFFSET_TYPES: tuple[OffsetType, ...] = OFFSET_TYPES

# Integers at the limits of the arguments that the classes take: within an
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

# Counts of a writer's fields or of a vector's tables: small ones, and ones
# that no offset type can write, which fail before the writer allocates. The
# writers allocate what a count in between asks for, up to 16 GB.
COUNTS: SearchStrategy[int] = one_of(
    integers(-8, 80), integers(max_value=-1), integers(min_value=2**32), LARGE_INTEGERS
)

SCALARS = [*sorted(FORMATS), "bool"]


class Index:
    """An object with ``__index__()``, which the classes and ``struct`` take
    as an integer, and whose error they propagate"""

    def __init__(self, value: int | None) -> None:
        self.value = value

    def __index__(self) -> int:
        if self.value is None:
            raise KeyError("no index")
        return self.value

    @override
    def __repr__(self) -> str:
        return f"Index({self.value!r})"


class Unpackable:
    """An object whose ``__index__()`` raises an error that ``struct`` raises
    itself for a value that it can't pack, which the scalar setters raise as
    their ``ValueError``, and ``array()`` as it is"""

    def __init__(self, error: type[Exception]) -> None:
        self.error = error

    def __index__(self) -> int:
        raise self.error("no index")

    @override
    def __repr__(self) -> str:
        return f"Unpackable({self.error.__name__})"


UNPACKABLE: SearchStrategy[Unpackable] = builds(
    Unpackable, sampled_from([OverflowError, IndexError, struct.error])
)

FLOATS: SearchStrategy[float] = one_of(
    floats(),
    floats(width=32),
    sampled_from([0.0, -0.0, 1e39, -1e39, 3.4028235677973366e38, 5e-324]),
    # NaNs of every payload, quiet and signaling
    integers(0, 2**64 - 1).map(
        lambda bits: struct.unpack("<d", bits.to_bytes(8, "little"))[0]
    ),
)

VALUES: SearchStrategy[Any] = one_of(
    INTEGERS,
    FLOATS,
    booleans(),
    none(),
    just("x"),
    binary(max_size=6),
    builds(Index, one_of(none(), integers(-300, 300))),
    UNPACKABLE,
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

# Elements of the arrays that callers pass as sequences: integers, floats and
# bools, which the native writer converts itself, their subclasses, objects
# that array() converts through __index__(), and objects that it rejects
ELEMENTS: SearchStrategy[Any] = one_of(
    INTEGERS,
    sampled_from(ELEMENT_LIMITS),
    FLOATS,
    booleans(),
    builds(Int, integers(-300, 300)),
    builds(Float, FLOATS),
    builds(Index, one_of(none(), integers(-300, 300))),
    UNPACKABLE,
    none(),
    just("x"),
)

SEQUENCES: list[Callable[[list[Any]], Any]] = [list, tuple, Doubled, Tuple]


def sequences(elements: SearchStrategy[Any], max_size: int) -> SearchStrategy[Any]:
    """Lists and tuples of elements, and their subclasses'"""
    return tuples(sampled_from(SEQUENCES), lists(elements, max_size=max_size)).map(
        lambda drawn: drawn[0](drawn[1])
    )


class Truthless:
    """An object whose truth raises, as ``bool()`` takes it, and whose error
    both writers raise for an array of bools that holds it"""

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
    if code in "fd":
        return one_of(FLOATS, integers(-(2**64), 2**64), booleans())

    bits = 8 * struct.calcsize(code)
    low = 0 if code.isupper() else -(2 ** (bits - 1))
    high = low + 2**bits - 1
    return one_of(integers(low, high), sampled_from([low, high]), booleans())


@dataclass
class Implementation:
    """The classes of one implementation, which never mix with the other's"""

    name: str
    TableReader: Any
    FixedFields: Any
    TableBuilder: Any
    TableLayout: Any
    TableWriter: Any
    StringVector: Any


PURE = Implementation(
    "python",
    table_reader.TableReader,
    fixed_fields.FixedFields,
    table_builder.TableBuilder,
    layout.TableLayout,
    table_writer.TableWriter,
    string_vector.StringVector,
)


def native_implementation(module: ModuleType) -> Implementation:
    return Implementation(
        "native",
        module.TableReader,
        module.FixedFields,
        module.TableBuilder,
        module.TableLayout,
        module.TableWriter,
        module.StringVector,
    )


@dataclass(frozen=True)
class Raised:
    """An error as the comparison sees it: its class and message, and its
    cause's class. A ``TypeError`` from using the API wrongly, such as with
    bytes that aren't C-contiguous, compares by its class alone, since CPython
    words it differently where the pure-Python classes rely on it."""

    error: type[BaseException]
    message: str
    cause: type[BaseException] | None


def outcome(call: Callable[[], object]) -> object:
    """What a call returns, in a form that compares floats by their bits and
    views by their contents, or the error that it raises"""
    try:
        return comparable(call())
    except Exception as error:  # noqa: BLE001
        cause = None if error.__cause__ is None else type(error.__cause__)
        message = "" if type(error) is TypeError else str(error)
        return Raised(type(error), message, cause)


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


# Structs and counts of fields too large for any table, whose bytes pass a C
# ssize_t, alone or together, as two of 2**63 bytes wrap a 64-bit length to
# 0, which FixedFields rejects as struct does. Each is computed from its
# exponent, as LARGE_INTEGERS is. Those within a ssize_t can't be compared:
# no writer can allocate them, and the pure-Python one raises MemoryError for
# packing them where the native one writes them with the setters.
HUGE_STRUCTS: SearchStrategy[str] = builds(
    lambda exponent, below: f"{2**exponent - below}s",
    sampled_from([63, 64, 100]),
    sampled_from([0, 1]),
)
HUGE_COUNTS: SearchStrategy[int] = builds(
    lambda exponent: 2**exponent, sampled_from([63, 64, 15000])
)


@composite
def descriptions(draw: DrawFn, depth: int = 1) -> tuple[int, list[Any], bool]:
    """A ``FixedFields``' arguments: the table's fields, the formats of its
    leading fields, nested tables' as descriptions, and whether a string
    follows them. A few are fields of no table, or fewer fields than they
    describe, which both reject."""
    nested = descriptions(depth - 1).map(lambda nested: (*nested[:2], False))
    format_strategy: SearchStrategy[Any] = sampled_from(
        ["b", "B", "h", "H", "i", "I", "q", "Q", "f", "d", "?", "3s", "8s"]
    )
    format_strategy = one_of(format_strategy, HUGE_STRUCTS)
    if depth > 0:
        format_strategy = one_of(format_strategy, nested)

    formats = draw(lists(format_strategy, max_size=4))
    string = draw(booleans()) if depth == 1 else False
    extra = draw(one_of(integers(0, 2), integers(-2, -1), HUGE_COUNTS))
    fields = len(formats) + string + extra
    return fields, formats, string


def fixed_fields_of(
    implementation: Implementation,
    description: tuple[int, list[Any], bool],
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


def value_count(description: tuple[int, list[Any], bool]) -> int:
    _, formats, _ = description
    return sum(value_count(each) if isinstance(each, tuple) else 1 for each in formats)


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
            self.assertIs(tafla.TableBuilder, self.native.TableBuilder)
            self.assertIs(tafla.TableReader, self.native.TableReader)
            self.assertIs(tafla.StringVector, self.native.StringVector)
        else:
            self.assertIs(tafla.TableWriter, PURE.TableWriter)
            self.assertIs(tafla.TableBuilder, PURE.TableBuilder)
            self.assertIs(tafla.TableReader, PURE.TableReader)
            self.assertIs(tafla.StringVector, PURE.StringVector)

    def test_have_the_same_methods_with_the_same_parameters(self) -> None:
        for name in [
            "TableReader",
            "FixedFields",
            "TableBuilder",
            "TableLayout",
            "TableWriter",
            "StringVector",
        ]:
            pure, native = getattr(PURE, name), getattr(self.native, name)
            names = {
                attribute for attribute in dir(pure) if not attribute.startswith("_")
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
            self.assertEqual(reader.get_version(), 3)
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

    @given(data())
    def test_read_the_same_values_and_raise_the_same_errors_whatever_the_bytes(
        self, draw: DataObject
    ) -> None:
        arguments = draw.draw(layout_arguments())
        content = draw.draw(binary(max_size=48))
        description = draw.draw(descriptions())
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
                    partial(read, reader, implementation, method, args, description)
                )
                for implementation, reader in readers
            ]
            self.assertEqual(outcomes[1], outcomes[0], describe_call(method, args))

    @given(data())
    def test_view_vectors_of_strings_as_each_other_whatever_the_bytes(
        self, draw: DataObject
    ) -> None:
        """Each implementation's StringVector, of its own reader: its length,
        its strings by index and every string, or the errors that they
        raise"""
        arguments = draw.draw(layout_arguments())
        content = draw.draw(one_of(binary(max_size=48), STRING_VECTOR_TABLES))
        position = draw.draw(one_of(integers(0, 8), POSITIONS))
        indices = draw.draw(lists(one_of(integers(-8, 8), INTEGERS), max_size=4))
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
        fields = draw.draw(one_of(integers(0, 6), COUNTS))
        version = draw.draw(one_of(none(), integers(-1, 300), INTEGERS))
        description = draw.draw(descriptions())
        calls = draw.draw(lists(WRITES, max_size=10))

        self.assert_same_writes(arguments, fields, version, description, calls)

    @given(data())
    def test_write_the_same_arrays_from_lists_and_tuples_of_any_elements(
        self, draw: DataObject
    ) -> None:
        """An exact list or tuple of ints, floats and bools is converted
        natively, and any other as ``array()`` converts it: each writes the
        same elements, or raises the same error having written nothing, for
        every array type, after fields that pad it, and while a view of the
        bytes is held"""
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
        and 0, or raises the same error having written nothing, after fields
        that pad it, and while a view of the bytes is held"""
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

    def test_write_a_list_as_it_was_before_the_tables_start_changes_it(self) -> None:
        """Regression: the native writer subtracted from the table's start
        while it read a list's items, so a start from ``end_table()`` whose
        subtraction changed the list made it read the changed items, or
        freed ones of a list that it cleared. ``array()`` has converted the
        list by then, so its elements convert, and only the start fails."""
        outcomes = []
        for implementation in (PURE, self.native):
            values: list[Any] = [1.0, 2.0, 3.0]

            class Start(int):
                @override
                def __sub__(self, other: int) -> int:
                    values[0] = "not an element"  # noqa: B023
                    return int(self) - other

            writer = implementation.TableWriter(1)
            writer.end_table(Start(2**70))
            written = outcome(partial(writer.set_float64_array, 0, values))

            self.assertEqual(values[0], "not an element", "the subtraction ran")
            outcomes.append((written, outcome(writer.bytes)))

        written = outcomes[0][0]
        assert isinstance(written, Raised)
        self.assertIs(written.error, ValueError)
        self.assertEqual(outcomes[1], outcomes[0])

    def test_write_what_appends_no_bytes_while_a_view_is_held(self) -> None:
        """Regressions: the native writer raised BufferError for any write
        while a view was held, rather than for those that change the bytes'
        length, as the pure-Python one does"""
        arguments = {"sized": True, "versioned": False, "offset_type": "uint16"}
        view = ("hold_view", ())
        cases = [
            (0, (0, [], False), [view, ("set_fields", ([], ""))]),
            (2, (2, [], False), [view, ("set_fields", ([], ""))]),
            (
                1,
                (0, [], False),
                [view, ("set_table", (0, 1)), ("write_table", ([], ""))],
            ),
            (1, (0, [], False), [view, ("start_table", (0,)), ("end_table", (0,))]),
            (1, (0, [], False), [view, ("set_struct", (0, b""))]),
            # Fields as long as the bytes after the slots, set again, which
            # are written in place
            (
                1,
                (1, ["h"], False),
                [("set_fields", ([1], "")), view, ("set_fields", ([2], ""))],
            ),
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
            ((1, ["b"], False), [view, ("set_fields", ([1000], ""))]),
            ((2, ["b", "B"], False), [view, ("set_fields", ([1000, 1], ""))]),
            ((2, ["b", "B"], False), [view, ("set_fields", ([1, 1000], ""))]),
            ((2, ["b"], True), [view, ("set_fields", ([1], "\ud800"))]),
            (
                (1, ["b"], False),
                [("set_fields", ([1], "")), view, ("set_fields", ([1000], ""))],
            ),
            ((1, ["b"], False), [view, ("set_vector_tables", (0, [([1000], "")], 0))]),
        ]
        for description, calls in cases:
            with self.subTest(description=description, calls=calls):
                self.assert_same_writes(arguments, 2, None, description, calls)

    def test_raise_the_same_error_for_a_nested_table_too_long_for_its_slots(
        self,
    ) -> None:
        """Regressions: start_table() raised MemoryError natively and
        OverflowError in pure Python for the slots of 2**63 - 1 fields, as
        each failed to allocate them, before both checked them against the
        offset type"""
        for offset_type in OFFSET_TYPES:
            arguments = {"sized": False, "versioned": False, "offset_type": offset_type}
            for count in [300, 2**30, 2**63 - 1, 2**63, 2**64 - 1, 2**100, 2**15000]:
                with self.subTest(offset_type=offset_type, count=count):
                    calls = [("set_table", (0, 1)), ("start_table", (count,))]
                    self.assert_same_writes(arguments, 1, None, (0, [], False), calls)

            # A nested table whose offsets don't fit, which write_table()
            # starts as start_table() does
            with self.subTest(offset_type=offset_type, nested=300):
                calls = [("set_table", (0, 1)), ("write_table", ([1], ""))]
                description = (300, ["b"], False)
                self.assert_same_writes(arguments, 1, None, description, calls)

    def test_raise_the_same_error_for_a_value_whose_index_raises_what_struct_raises(
        self,
    ) -> None:
        """Regressions: for a value whose ``__index__()`` raised
        ``OverflowError``, ``IndexError`` or ``struct.error``, the native
        setters of integers raised that error, where the pure-Python ones
        raise the ``ValueError`` of a value that ``struct`` can't pack"""
        arguments = {"sized": False, "versioned": False, "offset_type": "uint16"}
        description = (2, ["b", "Q"], False)
        for error in (OverflowError, IndexError, struct.error):
            value = Unpackable(error)
            cases: list[list[tuple[str, tuple[Any, ...]]]] = [
                *([(f"set_{kind}", (0, value))] for kind in sorted(FORMATS)),
                [("set_fields", ([value, 1], ""))],
                [("set_fields", ([1, value], ""))],
                [("set_table", (0, 1)), ("write_table", ([1, value], ""))],
                [("set_vector_tables", (0, [([1, 2], ""), ([value, 2], "")], 0))],
            ]
            for calls in cases:
                with self.subTest(error=error.__name__, calls=calls):
                    self.assert_same_writes(arguments, 2, None, description, calls)

            written = [
                outcome(
                    partial(
                        _write_message,
                        implementation,
                        arguments,
                        description,
                        (1, value),
                        "",
                        None,
                    )
                )
                for implementation in (PURE, self.native)
            ]
            with self.subTest(error=error.__name__, call="write_fields"):
                self.assertEqual(written[1], written[0])
                assert isinstance(written[0], Raised)
                self.assertIs(written[0].error, ValueError)

    def assert_same_writes(
        self,
        arguments: dict[str, Any],
        fields: int,
        version: int | None,
        description: tuple[int, list[Any], bool],
        calls: list[tuple[str, tuple[Any, ...]]],
    ) -> None:
        """Makes the same calls to a writer of each implementation, which
        return the same and raise the same errors, and write the same bytes"""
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

        for method, args in calls:
            outcomes = [
                outcome(
                    partial(write, writer, implementation, method, args, description)
                )
                for implementation, writer in writers
            ]
            self.assertEqual(outcomes[1], outcomes[0], describe_call(method, args))

        for _, writer in writers:
            write(writer, PURE, "release_views", (), description)
        written = [outcome(writer.bytes) for _, writer in writers]
        self.assertEqual(written[1], written[0])

    @given(
        layout_arguments(),
        descriptions(),
        lists(VALUES, max_size=12),
        one_of(text(max_size=4), sampled_from(["\ud800", "é" * 300])),
        booleans(),
        tuples(integers(0, 2**16), integers(0, 255)),
    )
    def test_write_and_read_fixed_fields_as_each_other_whatever_the_values(
        self,
        arguments: dict[str, Any],
        description: tuple[int, list[Any], bool],
        values: list[Any],
        string: str,
        nested: bool,
        corruption: tuple[int, int],
    ) -> None:
        """Values that fit their fields, and any others, as set_fields() and
        write_table() take them, which fall back to the setters, and the
        fields read back from the table, and from it with a byte replaced"""
        fixed = FixedTable(arguments, description, nested)
        values = values[: value_count(description)]
        written = [
            outcome(partial(fixed.write, implementation, tuple(values), string))
            for implementation in (PURE, self.native)
        ]
        self.assertEqual(written[1], written[0])

        data = getattr(written[0], "data", None)
        if not isinstance(data, bytes):
            return
        at, byte = corruption
        corrupted = bytearray(data)
        if corrupted:
            corrupted[at % len(corrupted)] = byte

        for table in [data, bytes(corrupted)]:
            read = [
                outcome(partial(fixed.read, implementation, table))
                for implementation in (PURE, self.native)
            ]
            self.assertEqual(read[1], read[0])

    @given(
        layout_arguments(),
        descriptions(),
        lists(VALUES, max_size=12),
        one_of(text(max_size=4), sampled_from(["\ud800", "é" * 300])),
        one_of(none(), integers(0, 2**16), integers(-1, 1), INTEGERS),
        tuples(integers(0, 2**16), integers(0, 255)),
    )
    # A version that doesn't fit raises from the layout in both, before a
    # value whose conversion raises an error of its own
    @example(
        arguments={"sized": False, "versioned": True, "offset_type": "uint8"},
        description=(1, ["b"], False),
        values=[Index(None)],
        string="",
        version=256,
        corruption=(0, 0),
    )
    @example(
        arguments={"sized": True, "versioned": True, "offset_type": "uint16"},
        description=(3, ["d", (1, ["H"], False)], True),
        values=[1.5, Index(None)],
        string="a",
        version=-1,
        corruption=(0, 0),
    )
    # And the value's own error for a version that fits
    @example(
        arguments={"sized": True, "versioned": True, "offset_type": "uint8"},
        description=(1, ["b"], False),
        values=[Index(None)],
        string="",
        version=255,
        corruption=(0, 0),
    )
    def test_write_and_read_messages_of_fixed_fields_as_each_other_in_one_call(
        self,
        arguments: dict[str, Any],
        description: tuple[int, list[Any], bool],
        values: list[Any],
        string: str,
        version: int | None,
        corruption: tuple[int, int],
    ) -> None:
        """write_fields() of any values and version, which fall back to the
        writer's calls, and read_fields() of what it wrote, and of it with a
        byte replaced, with its version, another and none"""
        values = values[: value_count(description)]
        written = [
            outcome(
                partial(
                    _write_message,
                    implementation,
                    arguments,
                    description,
                    tuple(values),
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
        at, byte = corruption
        corrupted = bytearray(data)
        if corrupted:
            corrupted[at % len(corrupted)] = byte

        for table in [data, bytes(corrupted)]:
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

    @settings(max_examples=300)
    @given(
        any_tables(),
        sampled_from([-1, 0, 1]),
        booleans(),
        one_of(none(), integers(1, 6)),
    )
    def test_build_the_same_tables_and_raise_the_same_errors_call_by_call(
        self,
        table: Description,
        extra_fields: int,
        in_place: bool,
        raise_at: int | None,
    ) -> None:
        """Every field of tables of any offset type, and of short offsets
        whose limits they reach, from builders or written in place, with a
        field more or fewer than the header holds, and fills that raise
        partway, returns and raises the same, messages included"""
        built = []
        for implementation in (PURE, self.native):
            with building_with(implementation):
                built.append(
                    building_outcomes(
                        table,
                        extra_fields=extra_fields,
                        in_place=in_place,
                        raise_at=raise_at,
                    )
                )

        self.assertEqual(built[1], built[0])

    def test_build_each_kind_of_field_at_every_position_near_the_limit(
        self,
    ) -> None:
        """After an array that starts it at every offset near the limit of
        uint8 offsets, each kind of field, nested from builders or written in
        place, fits or raises the same"""
        for field in KINDS_OF_FIELDS:
            for length in range(200, 256):
                array_field = {"type": "uint8[]", "value": [0] * length}
                table = {"layout": UNSIZED_UINT8, "fields": [array_field, field]}
                for in_place in (False, True):
                    built = []
                    for implementation in (PURE, self.native):
                        with building_with(implementation):
                            built.append(building_outcomes(table, in_place=in_place))
                    self.assertEqual(built[1], built[0], (field, length, in_place))

    def test_raise_the_same_errors_for_counts_and_sizes_that_arent_ints(
        self,
    ) -> None:
        """A struct size or a count of fields that isn't an int, which
        ``__index__()`` converts if it has one, raises ``TypeError`` from each
        builder, or is taken as the int, as the random calls draw them only
        now and then"""
        not_ints = [4.0, 2.5, "4", None, b"4", Index(None), Index(4), True]

        def set_struct_array(table: Any, size: Any) -> None:
            table.set_struct_array(bytes(8), size, 4)

        def set_table_in_place(table: Any, fields: Any) -> None:
            table.set_table_in_place(lambda _: None, fields=fields)

        def set_vector_in_place(table: Any, fields: Any) -> None:
            table.set_vector_in_place([], lambda _, __: None, fields=fields)

        for call in (set_struct_array, set_table_in_place, set_vector_in_place):
            for value in not_ints:
                built = []
                for implementation in (PURE, self.native):
                    builder = implementation.TableBuilder(2)
                    result = outcome(partial(call, builder, value))
                    built.append((result, outcome(builder.bytes)))
                self.assertEqual(built[1], built[0], (call.__name__, value))

    @given(
        layout_arguments(),
        one_of(integers(0, 6), COUNTS),
        one_of(none(), integers(-1, 300), INTEGERS),
        one_of(none(), integers(-1, 300), INTEGERS, deferred(lambda: NOT_INTS)),
    )
    def test_construct_builders_the_same_whatever_the_arguments(
        self,
        arguments: dict[str, Any],
        fields: int,
        version: int | None,
        capacity: Any,
    ) -> None:
        def create(implementation: Implementation) -> object:
            table_layout = layout_from(implementation, arguments, version)
            if capacity is None:
                builder = implementation.TableBuilder(fields, table_layout)
            else:
                builder = implementation.TableBuilder.with_capacity(
                    capacity, fields, table_layout
                )
            return builder.bytes()

        # The layout's or the constructor's error, or the bytes of a table of
        # no fields
        built = [outcome(partial(create, each)) for each in (PURE, self.native)]

        self.assertEqual(built[1], built[0])

    @settings(max_examples=300)
    @given(data())
    def test_build_the_same_bytes_and_raise_the_same_errors_whatever_the_calls(
        self, draw: DataObject
    ) -> None:
        """Any calls with any arguments, nested builders and tables written
        in place among them, whose fills make calls of their own and may
        raise, return and raise the same, and leave the builders the same"""
        arguments = draw.draw(layout_arguments())
        fields = draw.draw(integers(0, 6))
        offset_type = arguments["offset_type"]
        version = (
            draw.draw(integers(0, LONGEST[offset_type]))
            if arguments["versioned"]
            else None
        )
        calls = draw.draw(lists(BUILDS, max_size=8))

        builders = []
        for implementation in (PURE, self.native):
            table_layout = layout_from(implementation, arguments, version)
            builder = implementation.TableBuilder(fields, table_layout)
            builders.append((implementation, builder))

        try:
            for method, args in calls:
                results = []
                for implementation, builder in builders:
                    made: list[object] = []
                    result = outcome(
                        partial(build, builder, implementation, method, args, made)
                    )
                    results.append((result, made))
                self.assertEqual(results[1], results[0], describe_call(method, args))

            written = [outcome(builder.bytes) for _, builder in builders]
            self.assertEqual(written[1], written[0])
        finally:
            for _, builder in builders:
                for view in HELD_VIEWS.pop(id(builder), []):
                    view.release()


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
    vector = implementation.StringVector(reader, position)
    reads: list[Callable[[], object]] = [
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
    description: tuple[int, list[Any], bool],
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
    description: tuple[int, list[Any], bool],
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


@dataclass(frozen=True)
class FixedTable:
    """A table that starts with fixed fields, of a layout, or that nests a
    table of them in its last field"""

    arguments: dict[str, Any]
    description: tuple[int, list[Any], bool]
    nested: bool

    def fields(self, implementation: Implementation) -> Any:
        table_layout = layout_from(implementation, self.arguments, 1)
        root_layout = None if self.nested else table_layout
        return fixed_fields_of(implementation, self.description, root_layout)

    def write(
        self, implementation: Implementation, values: tuple[Any, ...], string: str
    ) -> Written:
        table_layout = layout_from(implementation, self.arguments, 1)
        writer = implementation.TableWriter(self.description[0] + 1, table_layout)
        fields = self.fields(implementation)
        if self.nested:
            writer.set_table(self.description[0], 1)
            writer.write_table(fields, values, string)
        else:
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


def describe_call(method: str, args: tuple[Any, ...]) -> str:
    """A call, for a failure's message, unless an integer in it has more
    digits than Python converts to a string"""
    try:
        return f"{method}{args!r}"
    except ValueError:
        return f"{method}(...)"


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
    "get_vector_offsets",
    "get_vector",
    "get_fields",
    "get_vector_fields",
    "iter_vector_fields",
    "get_string_vector",
    "get_string_vector_item",
    "get_size",
    "get_version",
    "bytes",
]

POSITIONS = INTEGERS
SIZES = one_of(integers(-2, 20), INTEGERS)

READ_ARGUMENTS: dict[str, SearchStrategy[tuple[Any, ...]]] = {
    **{method: tuples(POSITIONS) for method in SCALAR_READS + ARRAY_READS},
    "get_bool_array": tuples(POSITIONS),
    "get_string": tuples(POSITIONS),
    "root_offset": tuples(POSITIONS),
    "field_offset": tuples(POSITIONS, POSITIONS),
    "get_struct": tuples(POSITIONS, SIZES),
    "get_struct_array": tuples(POSITIONS, SIZES),
    "get_vector_length": tuples(POSITIONS),
    "get_vector_offset": tuples(POSITIONS, POSITIONS),
    "get_vector_item_offset": tuples(POSITIONS, integers(0, 12), POSITIONS),
    "get_string_vector": tuples(POSITIONS),
    "get_string_vector_item": tuples(POSITIONS, integers(0, 12), POSITIONS),
    "get_vector_offsets": tuples(POSITIONS),
    "get_vector": tuples(POSITIONS),
    "get_fields": tuples(POSITIONS),
    "get_vector_fields": tuples(POSITIONS),
    "iter_vector_fields": tuples(POSITIONS),
    "get_size": just(()),
    "get_version": just(()),
    "bytes": just(()),
}


def read(
    reader: Any,
    implementation: Implementation,
    method: str,
    args: tuple[Any, ...],
    description: tuple[int, list[Any], bool],
) -> object:
    if method in {"get_fields", "get_vector_fields"}:
        # A nested table's fields, for any offset type
        fields = fixed_fields_of(implementation, description)
        return getattr(reader, method)(*args, fields)
    if method == "iter_vector_fields":
        fields = fixed_fields_of(implementation, description)
        return _items_until_error(
            reader.iter_vector_fields(*args, fields, lambda offset: ("read", offset))
        )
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
    binary(max_size=8),
    binary(min_size=2, max_size=8).map(lambda data: memoryview(data)[::2]),
)

# What callers pass as an array of bools: sequences of any values, and other
# iterables, of bytes and of ints, and an object that isn't iterable
BOOL_ARRAYS: SearchStrategy[Any] = one_of(
    sequences(BOOL_ELEMENTS, max_size=4),
    binary(max_size=8),
    builds(array, just("i"), lists(integers(-2, 2), max_size=4)),
    none(),
)

STRUCTS: SearchStrategy[Any] = one_of(
    binary(max_size=12),
    binary(max_size=12).map(bytearray),
    binary(min_size=2, max_size=12).map(lambda data: memoryview(data)[::2]),
)

ALIGNMENTS: SearchStrategy[Any] = one_of(
    sampled_from([1, 2, 4, 8]), sampled_from([0, 3, -4, 16, 2.0, True])
)

INDICES = one_of(integers(-6, 8), INTEGERS)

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

WRITES: SearchStrategy[tuple[str, tuple[Any, ...]]] = one_of(
    tuples(
        sampled_from([f"set_{kind}" for kind in sorted(FORMATS)]),
        tuples(INDICES, VALUES),
    ),
    tuples(
        sampled_from([f"set_{kind}_array" for kind in sorted(FORMATS)]),
        tuples(INDICES, ARRAYS),
    ),
    tuples(just("set_bool_array"), tuples(INDICES, BOOL_ARRAYS)),
    tuples(
        just("set_string"),
        tuples(
            INDICES,
            one_of(text(characters(codec="utf-8"), max_size=6), just("\ud800")),
        ),
    ),
    tuples(just("set_struct"), tuples(INDICES, STRUCTS)),
    tuples(
        just("set_struct_array"),
        tuples(INDICES, STRUCTS, one_of(integers(-1, 4), INTEGERS), ALIGNMENTS),
    ),
    tuples(just("set_table"), tuples(INDICES, ALIGNMENTS)),
    # Counts of fields and parents outside the contract too, which the
    # pure-Python writer takes as any int, and counts of more fields than
    # _ZEROS holds the slots of, up to those whose slots no offset type
    # addresses, which both reject before allocating them
    tuples(
        just("start_table"),
        tuples(
            one_of(
                integers(0, 4),
                integers(-80, -1),
                integers(5, 300),
                integers(min_value=2**30),
                HUGE_COUNTS,
                LARGE_INTEGERS,
            )
        ),
    ),
    tuples(just("end_table"), tuples(one_of(integers(0, 40), INTEGERS))),
    # A view of the bytes that's released at once, one that's held, and the
    # release of those held, between which the bytes can't grow
    tuples(sampled_from(["bytes", "hold_view", "release_views"]), just(())),
    tuples(just("set_vector"), tuples(INDICES, one_of(integers(-1, 4), COUNTS))),
    tuples(just("set_item_end"), tuples(one_of(integers(-4, 40), INTEGERS), INDICES)),
    tuples(
        sampled_from(["set_fields", "write_table"]),
        tuples(lists(VALUES, max_size=8), text(max_size=4)),
    ),
    tuples(
        just("set_vector_tables"),
        tuples(
            INDICES,
            lists(tuples(lists(VALUES, max_size=8), text(max_size=4)), max_size=3),
            # How far the items' len() is from their number
            one_of(just(0), sampled_from([-1, 1])),
        ),
    ),
    tuples(just("set_string_vector"), tuples(INDICES, STRING_VECTOR_VALUES)),
)


# The views of each writer that the calls hold, by the writer's id, until a
# call releases them, or the test does
HELD_VIEWS: dict[int, list[memoryview[int]]] = {}


def write(
    writer: Any,
    implementation: Implementation,
    method: str,
    args: tuple[Any, ...],
    description: tuple[int, list[Any], bool],
) -> object:
    if method == "hold_view":
        view = memoryview(writer)
        HELD_VIEWS.setdefault(id(writer), []).append(view)
        return view
    if method == "release_views":
        for view in HELD_VIEWS.pop(id(writer), []):
            view.release()
        return None
    if method in {"set_fields", "write_table"}:
        values, string = args
        fields = fixed_fields_of(implementation, description)
        # At most the fields' values, as the methods take them: given more,
        # the pure-Python packer ignores them for nested tables alone
        values = tuple(values[: value_count(description)])
        return getattr(writer, method)(fields, values, string)
    if method == "set_vector_tables":
        index, items, misreported = args
        fields = fixed_fields_of(implementation, description)
        has_string = description[2]
        # Each item's values as set_fields() takes them, and its string last
        tables = [
            (*values[: value_count(description)], *([string] if has_string else []))
            for values, string in items
        ]
        length = max(len(tables) + misreported, 0)
        return writer.set_vector_tables(index, fields, Misreported(tables, length))
    return getattr(writer, method)(*args)


@contextmanager
def building_with(implementation: Implementation) -> Generator[None]:
    """Makes ``tests.tables`` build tables with ``implementation``'s builder
    and layouts"""
    with (
        patch.object(tables, "TableBuilder", implementation.TableBuilder),
        patch.object(tables, "TableLayout", implementation.TableLayout),
    ):
        yield


# Tables to nest, which build() makes with the builder's implementation: a
# complete builder, one with a field left to set, one that was finalized,
# one with a header, one of uint8 offsets, and the builder itself
# Builders: those of 4 KiB or more, which tables keep rather than copy, as
# those that keep builders themselves are
NESTED_BUILDERS = [
    "complete",
    "incomplete",
    "finalized",
    "sized",
    "uint8",
    "itself",
    "kept",
    "keeping",
    "keeping, finalized",
]
NESTED: SearchStrategy[Any] = one_of(
    sampled_from(NESTED_BUILDERS), STRUCTS, one_of(none(), integers(-1, 3))
)


class Encoded(str):
    """A string whose own encode() the builders don't call"""

    @override
    def encode(self, encoding: str = "utf-8", errors: str = "strict") -> bytes:
        return b"encode() of the subclass"


# Strings, and the other objects that set_string() rejects
STRINGS: SearchStrategy[Any] = one_of(
    text(characters(codec="utf-8"), max_size=6),
    just("\ud800"),
    builds(Encoded, text(max_size=3)),
    one_of(none(), integers(-1, 3), binary(max_size=3)),
)

# Objects that aren't ints, which arguments taken as ints reject, or take
# through __index__()
NOT_INTS: SearchStrategy[Any] = one_of(
    none(),
    sampled_from([1.0, 2.5, True, "2"]),
    builds(Index, one_of(none(), integers(0, 3))),
)

# Counts of fields of tables written in place: those of no table, and those
# whose slots no offset type addresses
IN_PLACE_FIELDS: SearchStrategy[Any] = one_of(
    integers(0, 3),
    integers(-3, -1),
    integers(60, 300),
    HUGE_COUNTS,
    LARGE_INTEGERS,
    NOT_INTS,
)

SETTERS: SearchStrategy[tuple[str, tuple[Any, ...]]] = one_of(
    tuples(sampled_from([f"set_{kind}" for kind in sorted(FORMATS)]), tuples(VALUES)),
    tuples(
        sampled_from([f"set_{kind}_array" for kind in sorted(FORMATS)]),
        tuples(ARRAYS),
    ),
    tuples(just("set_bool_array"), tuples(BOOL_ARRAYS)),
    tuples(just("set_string"), tuples(STRINGS)),
    tuples(just("set_string_vector"), tuples(STRING_VECTOR_VALUES)),
    tuples(just("set_struct"), tuples(one_of(STRUCTS, none(), integers(-1, 3)))),
    tuples(
        just("set_struct_array"),
        tuples(STRUCTS, one_of(integers(-1, 4), INTEGERS, NOT_INTS), ALIGNMENTS),
    ),
    # A nested builder, which may be reset and set again once it's nested
    tuples(just("set_table"), tuples(NESTED, one_of(none(), ALIGNMENTS), booleans())),
    # A vector's items, from an iterator that finalizes each builder that it
    # gave already, or not, and which may be reset and set again once they're
    # nested
    tuples(
        just("set_vector"), tuples(lists(NESTED, max_size=3), booleans(), booleans())
    ),
    tuples(sampled_from(["bytes", "finalize", "to_bytes"]), just(())),
    # The next table, of any layout or the default, in new bytes while a view
    # of the last one's is held
    tuples(
        just("reset"),
        tuples(
            one_of(integers(0, 4), integers(-1, -1), NOT_INTS),
            one_of(none(), layout_arguments()),
        ),
    ),
    tuples(sampled_from(["hold_view", "release_views"]), just(())),
)


def _in_place(
    calls: SearchStrategy[list[tuple[str, tuple[Any, ...]]]],
) -> SearchStrategy[tuple[str, tuple[Any, ...]]]:
    """In-place setters whose fills make ``calls`` and may raise: a table's,
    with up to 9 arguments for its fill, and a vector's, whose values' len()
    may be off by one"""
    return one_of(
        tuples(
            just("set_table_in_place"),
            tuples(
                IN_PLACE_FIELDS,
                integers(0, 9),
                calls,
                booleans(),
                one_of(none(), ALIGNMENTS),
            ),
        ),
        # A table's block, and a vector's, whose items each hold any number
        # of fields, as many as its count or one more or fewer
        tuples(
            just("table"),
            tuples(IN_PLACE_FIELDS, one_of(none(), ALIGNMENTS), calls, booleans()),
        ),
        tuples(
            just("vector"),
            tuples(
                one_of(integers(0, 3), integers(-1, -1), NOT_INTS),
                lists(one_of(integers(0, 3), IN_PLACE_FIELDS), max_size=4),
                calls,
                booleans(),
            ),
        ),
        # The values' iterator may use the builder too
        tuples(
            just("set_vector_in_place"),
            tuples(
                IN_PLACE_FIELDS,
                integers(0, 3),
                sampled_from([0, 0, -1, 1]),
                calls,
                booleans(),
                booleans(),
            ),
        ),
    )


BUILDS: SearchStrategy[tuple[str, tuple[Any, ...]]] = recursive(
    SETTERS, lambda calls: _in_place(lists(calls, max_size=4)), max_leaves=12
)


class FillRaised(Exception):
    """What a fill raises once it has made its calls"""


def build(
    builder: Any,
    implementation: Implementation,
    method: str,
    args: tuple[Any, ...],
    made: list[object],
) -> object:
    """Makes a call of ``BUILDS`` to ``builder``. A fill appends the outcome
    of each call that it makes to ``made``."""
    if method == "finalize":
        return ("buffer", bytes(builder.finalize().bytes()))
    if method == "hold_view":
        view = builder.bytes()
        HELD_VIEWS.setdefault(id(builder), []).append(view)
        return ("view", bytes(view))
    if method == "release_views":
        for view in HELD_VIEWS.pop(id(builder), []):
            view.release()
        return None
    if method == "reset":
        fields, arguments = args
        if arguments is None:
            return builder.reset(fields)
        return builder.reset(fields, layout_from(implementation, arguments))
    if method == "table":
        fields, alignment, calls, raises = args
        with builder.table(fields, alignment=alignment) as table:
            fill(table, implementation, calls, raises, made)
        return None
    if method == "vector":
        count, items, calls, raises = args
        with builder.vector(count) as vector:
            for index, item_fields in enumerate(items):
                with vector.table(item_fields) as item:
                    last = index == len(items) - 1
                    fill(item, implementation, calls, raises and last, made)
        return None
    if method == "set_table":
        nested, alignment, resetting = args
        table = nested_table(builder, implementation, nested)
        if alignment is None:
            result = builder.set_table(table)
        else:
            result = builder.set_table(table, alignment)
        if resetting:
            made.append(outcome(partial(set_again, builder, table)))
        return result
    if method == "set_vector":
        items, finalizing, resetting = args
        tables = [nested_table(builder, implementation, item) for item in items]
        result = builder.set_vector(
            finalizing_taken(tables, made) if finalizing else tables
        )
        if resetting:
            for table in tables:
                made.append(outcome(partial(set_again, builder, table)))
        return result
    if method == "set_table_in_place":
        fields, arguments, calls, raises, alignment = args

        def fill_table(item: Any, *values: object) -> None:
            made.append(values)
            fill(item, implementation, calls, raises, made)

        if alignment is None:
            return builder.set_table_in_place(
                fill_table, *range(arguments), fields=fields
            )
        return builder.set_table_in_place(
            fill_table, *range(arguments), fields=fields, alignment=alignment
        )
    if method == "set_vector_in_place":
        fields, count, misreported, calls, raises, using = args
        items = [(value,) for value in range(count)]
        if using:
            values: Any = UsingBuilder(builder, items, count + misreported, made)
        else:
            values = Misreported(items, count + misreported)

        def fill_item(item: Any, value: tuple[int]) -> None:
            made.append(value)
            fill(item, implementation, calls, raises and value[0] == count - 1, made)

        return builder.set_vector_in_place(values, fill_item, fields=fields)
    return getattr(builder, method)(*args)


def fill(
    builder: Any,
    implementation: Implementation,
    calls: list[tuple[str, tuple[Any, ...]]],
    raises: bool,
    made: list[object],
) -> None:
    for method, args in calls:
        made.append(
            outcome(partial(build, builder, implementation, method, args, made))
        )
    if raises:
        raise FillRaised


def set_again(builder: Any, table: Any) -> object:
    """Resets a builder that was nested in ``builder``, other than the builder
    itself, and sets its table again, differently, and returns its bytes"""
    if table is builder or not hasattr(table, "reset"):
        return None
    table.reset(2)
    table.set_uint8(9)
    table.set_string("set again")
    return bytes(table.bytes())


def finalizing_taken(tables: list[Any], made: list[object]) -> Iterator[Any]:
    """Gives each table, finalizing each builder that it gave already before
    it gives the next"""
    for index, table in enumerate(tables):
        yield table
        for taken in tables[: index + 1]:
            if hasattr(taken, "finalize"):
                made.append(outcome(lambda taken=taken: taken.finalize().bytes()))


class UsingBuilder(Misreported[tuple[Any, ...]]):
    """Values whose iterator sets a field on the builder and writes it, before
    each value that it gives"""

    def __init__(
        self,
        builder: Any,
        items: list[tuple[Any, ...]],
        length: int,
        made: list[object],
    ) -> None:
        super().__init__(items, length)
        self.builder = builder
        self.made = made

    @override
    def __iter__(self) -> Iterator[tuple[Any, ...]]:
        for item in self.items:
            self.made.append(outcome(partial(self.builder.set_uint8, 1)))
            self.made.append(outcome(self.builder.bytes))
            yield item


def nested_table(builder: Any, implementation: Implementation, nested: Any) -> Any:
    """A table to nest in ``builder``, as ``NESTED`` describes it"""
    if nested == "itself":
        return builder
    if not isinstance(nested, str):
        return nested

    table_layout = implementation.TableLayout(
        sized=nested == "sized",
        offset_type="uint8" if nested == "uint8" else "uint32",
    )
    table = implementation.TableBuilder(2, table_layout)
    table.set_uint8(1)
    if nested == "kept":
        table.set_float64_array([1.5] * 8192)
    elif nested.startswith("keeping"):
        table.set_table(nested_table(builder, implementation, "kept"))
    elif nested != "incomplete":
        table.set_float64_array([1.5])
    if nested.endswith("finalized"):
        table.finalize()
    return table


if __name__ == "__main__":
    unittest.main()
