"""Properties of every message of the example schemas' generated code, and of
the tests' own schema, which ``messages.py`` lists: it writes the bytes that ``TableBuilder`` writes of
the same fields, reads them back wherever they lie, through the views of its
vectors in order and by index, reads corrupted and arbitrary bytes as values
or ``DecodeError``, reads every field at once as its getters do, writes back
what it reads, reads its version and rejects every other, and rejects data
that isn't C-contiguous."""

import unittest
from collections.abc import Callable
from dataclasses import is_dataclass
from functools import partial
from importlib import import_module
from pathlib import Path
from typing import Any, get_type_hints

from hypothesis import given, note
from hypothesis.strategies import (
    SearchStrategy,
    binary,
    integers,
    just,
    lists,
    one_of,
    tuples,
)

from tafla import DecodeError, DecodeErrorKind
from tests.array_tables import array_tables
from tests.generated import SETTINGS
from tests.generated.byte_strategies import (
    Overwrite,
    Slice,
    Truncation,
    corruptions,
    slices,
)
from tests.generated.expectations import (
    assert_same_table,
    assert_values_or_decode_error,
    fields_or_decode_error,
    plain,
    until_decode_error,
)
from tests.generated.fixed_fields.fixed_fields import Overflow
from tests.generated.messages import MESSAGES, REFLECTION, STRUCTS, Message
from tests.generated.reflection import Shape, from_last, in_order, plain_structs
from tests.tables import LONGEST, build_table, offset_size_of


def for_every_message(
    test: unittest.TestCase,
    check: Callable[..., None],
    *strategies: SearchStrategy[Any],
    messages: list[Message] = MESSAGES,
) -> None:
    """Checks a property of each message, as a subtest of its own: ``check``
    takes the message, fields of it, and a value of each strategy"""
    for message in messages:
        with test.subTest(message.name):
            _property_of(message, check, strategies)()


def _property_of(
    message: Message,
    check: Callable[..., None],
    strategies: tuple[SearchStrategy[Any], ...],
) -> Callable[[], None]:
    @SETTINGS
    @given(message.fields(), tuples(*strategies))
    def property_of(fields: dict[str, Any], values: tuple[Any, ...]) -> None:
        check(message, fields, *values)

    return property_of


# The bytes of a table as written, at a slice of a larger buffer, corrupted,
# or arbitrary
_ANY_BYTES = one_of(slices, corruptions, binary(max_size=64))


def _bytes_of(data: bytes, where: Slice | Truncation | Overwrite | bytes) -> Any:
    if isinstance(where, Slice):
        return where.of(data)
    if isinstance(where, bytes):
        return where

    return where.apply(bytes(data))


_GENERATED = __name__.rpartition(".")[0]


def _schema_names() -> list[str]:
    """The schemas whose generated code lies in a directory of their name
    beside the tests, but presence, whose messages have tests of their own"""
    directories = Path(__file__).parent.iterdir()
    names = [path.name for path in directories if (path / f"{path.name}.py").exists()]

    return sorted(set(names) - {"presence"})


class TestTheTables(unittest.TestCase):
    def test_list_every_message_and_struct_of_the_schemas(self) -> None:
        """A message is a class that reads and writes a table, and a struct a
        dataclass. Overflow, which is always too long, has a test of its
        own."""
        schemas = [
            array_tables,
            *(import_module(f"{_GENERATED}.{name}.{name}") for name in _schema_names()),
        ]
        generated = [
            value
            for schema in schemas
            for value in vars(schema).values()
            if isinstance(value, type) and value.__module__ == schema.__name__
        ]

        messages = {
            value
            for value in generated
            if hasattr(value, "read_values") and not is_dataclass(value)
        }
        self.assertEqual(
            {message.reader for message in MESSAGES}, messages - {Overflow}
        )
        self.assertEqual(
            set(STRUCTS), {value for value in generated if is_dataclass(value)}
        )


class TestEveryMessage(unittest.TestCase):
    def test_writes_the_bytes_that_table_builder_writes(self) -> None:
        def check(message: Message, fields: dict[str, Any]) -> None:
            by_hand = bytes(build_table(message.describe(fields)).bytes())

            self.assertEqual(bytes(message.serialize(fields)), by_hand)

        for_every_message(self, check)

    def test_returns_what_it_writes_as_the_type_that_serialize_declares(self) -> None:
        """A message written in one call, such as one of fixed fields alone,
        returns bytes of its own, and any other a view of its writer's"""

        def check(message: Message, fields: dict[str, Any]) -> None:
            declared = get_type_hints(message.reader.serialize)["return"]

            self.assertIn(declared, [bytes, memoryview])
            self.assertIs(type(message.serialize(fields)), declared)

        for_every_message(self, check)

    def test_reads_back_its_fields_wherever_its_bytes_lie(self) -> None:
        """In order, and by index from the last item of each view, as a reader
        that skips items would"""

        def check(message: Message, fields: dict[str, Any], where: Slice) -> None:
            data = where.of(message.serialize(fields))

            for items in [in_order, from_last]:
                read = message.read(data, items)
                assert_same_table(
                    self,
                    message.describe(read),
                    message.describe(fields),
                    items.__name__,
                )

        for_every_message(self, check, slices)

    def test_reads_corrupted_bytes_as_values_or_raises_decode_error(self) -> None:
        def check(
            message: Message,
            fields: dict[str, Any],
            corrupted_by: list[Truncation | Overwrite],
        ) -> None:
            data = bytes(message.serialize(fields))
            for corruption in corrupted_by:
                data = corruption.apply(data)

            for items in [in_order, from_last]:
                assert_values_or_decode_error(partial(message.read, data, items))

        for_every_message(self, check, lists(corruptions, min_size=1, max_size=3))

    @SETTINGS
    @given(binary(max_size=64))
    def test_reads_arbitrary_bytes_as_every_message_or_raises_decode_error(
        self, data: bytes
    ) -> None:
        for message in MESSAGES:
            note(f"Reading {message.name}")
            for items in [in_order, from_last]:
                assert_values_or_decode_error(partial(message.read, data, items))

    def test_reads_every_tables_fields_and_values_as_its_getters_do(self) -> None:
        """``fields()`` and ``field_values()`` of the message, of each table
        nested in it, and of the views of its vectors and arrays of structs,
        return what the getters read or raise ``DecodeError`` as they do,
        whatever the bytes, and ``read_values()`` reads the message's values
        without a reader, raising for another version as its constructor
        does"""

        def check(
            message: Message,
            fields: dict[str, Any],
            where: Slice | Truncation | Overwrite | bytes,
        ) -> None:
            data = _bytes_of(message.serialize(fields), where)
            self.assertEqual(
                fields_or_decode_error(lambda: plain(message.reader.read_values(data))),
                fields_or_decode_error(
                    lambda: plain(message.reader(data).field_values())
                ),
            )

            try:
                reader = message.reader(data)
            except DecodeError:
                return
            _assert_as_getters(self, reader, message.fields_type)

        for_every_message(self, check, _ANY_BYTES)

    def test_writes_back_the_fields_and_values_that_it_reads(self) -> None:
        """``serialize()`` writes the fields that ``fields()`` reads, and
        ``serialize_values()`` the values that ``field_values()`` reads, with
        a vector's as its items' values"""

        def check(message: Message, fields: dict[str, Any], where: Slice) -> None:
            data = message.serialize(fields)
            reader = message.reader(where.of(data))

            if hasattr(reader, "fields"):
                written = message.reader.serialize(**reader.fields())
                self.assertEqual(bytes(written), bytes(data), "fields()")
            if hasattr(message.reader, "serialize_values"):
                values = [_writable(value) for value in reader.field_values()]
                written = message.reader.serialize_values(*values)
                self.assertEqual(bytes(written), bytes(data), "field_values()")

        for_every_message(self, check, slices)

    def test_rejects_data_that_isnt_c_contiguous_with_type_error(self) -> None:
        """The readers read views of the data, which a copy of it wouldn't be"""
        strided = memoryview(bytes(64))[::2]

        for message in MESSAGES:
            with self.subTest(message.name):
                with self.assertRaises(TypeError):
                    message.reader(strided)
                with self.assertRaises(TypeError):
                    message.reader.read_values(strided)


_VERSIONED = [message for message in MESSAGES if message.version is not None]


class TestEveryVersionedMessage(unittest.TestCase):
    def test_reads_its_version_from_its_bytes_and_rejects_every_other(self) -> None:
        """An application reads the version to choose the reader of it"""

        def check(message: Message, fields: dict[str, Any], version: int) -> None:
            data = build_table(message.describe(fields, version)).bytes()

            self.assertEqual(message.reader.version_of(data), version)
            if version == message.version:
                assert_same_table(
                    self,
                    message.describe(message.read(data)),
                    message.describe(fields),
                )
                return

            for read in [message.reader, message.reader.read_values]:
                with self.assertRaises(DecodeError) as raised:
                    read(data)
                error = raised.exception
                self.assertEqual(error.kind, DecodeErrorKind.UNSUPPORTED_VERSION)
                self.assertEqual(
                    (error.version, error.supported), (version, message.version)
                )

        for message in _VERSIONED:
            # The version that the message reads, or any that its offsets hold
            versions = one_of(
                just(message.version), integers(0, LONGEST[message.offset_type])
            )
            for_every_message(self, check, versions, messages=[message])

    def test_raises_decode_error_for_the_version_of_data_without_a_header(
        self,
    ) -> None:
        def check(message: Message, fields: dict[str, Any], cut: int) -> None:
            # The version follows the length, when the header holds it
            width = offset_size_of(message.offset_type)
            header = 2 * width if message.sized else width
            data = message.serialize(fields)[: cut % header]

            with self.assertRaises(DecodeError):
                message.reader.version_of(data)

        for_every_message(self, check, integers(min_value=0), messages=_VERSIONED)


# Checking what fields() and field_values() read against the getters


def _assert_as_getters(test: unittest.TestCase, reader: Any, fields_type: type) -> None:
    """Asserts that a table's ``fields()``, where it has one, and its
    ``field_values()`` read what its getters read, and so for every table
    nested in it and the views of its vectors and arrays of structs"""
    if hasattr(reader, "fields"):
        _assert_same(
            test,
            reader.fields,
            partial(REFLECTION.read, reader, fields_type),
            f"{type(reader).__name__}.fields()",
        )
    _assert_same(
        test,
        reader.field_values,
        partial(REFLECTION.read_values, reader, fields_type),
        f"{type(reader).__name__}.field_values()",
    )

    for field in REFLECTION.fields_of(fields_type):
        if field.shape not in (Shape.TABLE, Shape.VECTOR, Shape.STRUCT_ARRAY):
            continue
        try:
            value = getattr(reader, field.name)()
        except DecodeError:
            continue

        if field.shape is Shape.TABLE:
            _assert_as_getters(test, value, field.type)
        elif field.shape is Shape.VECTOR:
            _assert_vector_as_getters(test, value, field.type)
        else:
            _assert_structs_as_getters(test, value)


def _assert_vector_as_getters(
    test: unittest.TestCase, view: Any, item_type: type
) -> None:
    """Asserts that the view of a vector of tables reads every item's fields
    and values, all at once, by iterating and by index, as each item's
    getters read them, and checks each item's own tables"""
    name = type(view).__name__
    read_values = partial(REFLECTION.read_values, fields_type=item_type)

    if hasattr(view, "fields"):
        _assert_same(
            test,
            view.fields,
            lambda: [REFLECTION.read(item, item_type) for item in view],
            f"{name}.fields()",
        )
    _assert_same(
        test,
        view.field_values,
        lambda: [read_values(item) for item in view],
        f"{name}.field_values()",
    )
    # iter_field_values() reads the items as iterating the view does, which
    # reads every item's end first, or, where the items' leading fields are
    # of fixed size, each item when it reaches it, as reading them by index
    # does, so that it reads the items before one that it can't read
    test.assertIn(
        until_decode_error(view.iter_field_values()),
        [
            until_decode_error(read_values(item) for item in view),
            until_decode_error(read_values(view[index]) for index in range(len(view))),
        ],
        f"{name}.iter_field_values()",
    )

    # Every index, from the end too
    for index in range(-len(view), len(view)):
        _assert_same(
            test,
            partial(view.item_field_values, index),
            lambda index=index: read_values(view[index]),
            f"{name}.item_field_values({index})",
        )
    _assert_no_item_outside(test, view)

    for index in range(len(view)):
        try:
            item = view[index]
        except DecodeError:
            continue
        _assert_as_getters(test, item, item_type)


def _assert_structs_as_getters(test: unittest.TestCase, view: Any) -> None:
    """Asserts that the view of an array of structs reads every struct's
    values, all at once, by iterating and by index, as its structs hold
    them"""
    name = type(view).__name__
    if not hasattr(view, "field_values"):
        return

    _assert_same(test, view.field_values, partial(plain_structs, view), name)
    _assert_same(
        test,
        lambda: list(view.iter_field_values()),
        partial(plain_structs, view),
        f"{name}.iter_field_values()",
    )
    for index in range(-len(view), len(view)):
        _assert_same(
            test,
            partial(view.item_field_values, index),
            lambda index=index: plain_structs([view[index]])[0],
            f"{name}.item_field_values({index})",
        )
    _assert_no_item_outside(test, view)


def _assert_no_item_outside(test: unittest.TestCase, view: Any) -> None:
    """Asserts that a view has no item's values one past either end"""
    for outside in [len(view), -len(view) - 1]:
        with test.assertRaises(IndexError, msg=f"item {outside}"):
            view.item_field_values(outside)


def _assert_same(
    test: unittest.TestCase,
    read: Callable[[], object],
    expected: Callable[[], object],
    msg: str,
) -> None:
    """Asserts that ``read`` returns what ``expected`` reads through the
    getters, or raises the same ``DecodeError``"""
    test.assertEqual(
        fields_or_decode_error(lambda: plain(read())),
        fields_or_decode_error(lambda: plain(expected())),
        msg,
    )


def _writable(value: Any) -> Any:
    """A value that ``field_values()`` reads as ``serialize_values()`` takes
    it: the view of a vector of tables as its items' values"""
    if hasattr(value, "iter_field_values"):
        return value.field_values()

    return value


if __name__ == "__main__":
    unittest.main()
