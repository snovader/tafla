"""Properties of every struct of the example schemas' generated code, which
``messages.py`` lists: a frozen dataclass of its fields, which it writes
little-endian at fixed offsets, one struct after another in an array, and
reads back wherever they lie, raising ``DecodeError`` for data that ends
before a struct."""

import unittest
from collections.abc import Callable
from dataclasses import FrozenInstanceError, astuple, fields, replace
from functools import partial
from types import SimpleNamespace
from typing import Any

from hypothesis import given
from hypothesis.strategies import (
    SearchStrategy,
    binary,
    integers,
    lists,
    one_of,
    tuples,
)

from tafla import DecodeError, DecodeErrorKind
from tests.generated import SETTINGS
from tests.generated.descriptions import struct_bytes
from tests.generated.expectations import (
    assert_same_fields,
    assert_same_structs,
    assert_values_or_decode_error,
    fields_or_decode_error,
)
from tests.generated.messages import REFLECTION, STRUCTS
from tests.generated.reflection import Shape, plain_structs
from tests.tables import struct_alignment, struct_of

# Integers of more digits than Python converts to a string by default, 4,300,
# which formatting an offset once raised ValueError for
_BEYOND_THE_DIGIT_LIMIT = integers(2**15000, 2**15000 + 16)


# The structs of scalars alone, which read and write their values as tuples
_OF_VALUES = [struct for struct in STRUCTS if hasattr(struct, "serialize_values")]


def for_every_struct(
    test: unittest.TestCase,
    check: Callable[..., None],
    *strategies: Callable[[Any], SearchStrategy[Any]],
    structs: list[Any] = STRUCTS,
) -> None:
    """Checks a property of each struct, as a subtest of its own: ``check``
    takes the struct's class and a value of each strategy of it"""
    for struct_type in structs:
        with test.subTest(struct_type.__name__):
            _property_of(struct_type, check, strategies)()


def _property_of(
    struct_type: Any,
    check: Callable[..., None],
    strategies: tuple[Callable[[Any], SearchStrategy[Any]], ...],
) -> Callable[[], None]:
    @SETTINGS
    @given(tuples(*(strategy(struct_type) for strategy in strategies)))
    def property_of(values: tuple[Any, ...]) -> None:
        check(struct_type, *values)

    return property_of


def _structs(struct_type: Any) -> SearchStrategy[Any]:
    return REFLECTION.struct_strategy(struct_type)


def _arrays(struct_type: Any) -> SearchStrategy[list[Any]]:
    return lists(REFLECTION.struct_strategy(struct_type), max_size=8)


def _describe(struct_type: Any) -> Callable[[Any], list[Any]]:
    return partial(REFLECTION.describe_struct, struct_type)


def _bytes(struct_type: Any) -> SearchStrategy[bytes]:
    return binary(max_size=8)


class TestEveryStruct(unittest.TestCase):
    def test_gives_its_size_and_the_alignment_of_its_largest_scalar(self) -> None:
        for struct_type in STRUCTS:
            with self.subTest(struct_type.__name__):
                types = REFLECTION.struct_types(struct_type)
                self.assertEqual(struct_type.SIZE, struct_of(types).size)
                self.assertEqual(struct_type.ALIGNMENT, struct_alignment(types))

    def test_writes_its_scalars_little_endian_at_fixed_offsets(self) -> None:
        """Without padding, and a struct's scalars within it in its place"""

        def check(struct_type: Any, value: Any) -> None:
            expected = struct_bytes(REFLECTION.describe_struct(struct_type, value))

            self.assertEqual(value.serialize(), expected)

        for_every_struct(self, check, _structs)

    def test_reads_back_at_an_offset_in_longer_data(self) -> None:
        def check(struct_type: Any, value: Any, before: bytes, after: bytes) -> None:
            data = before + value.serialize() + after

            read = struct_type.read(data, len(before))
            describe = _describe(struct_type)
            assert_same_fields(self, describe(read), describe(value))

        for_every_struct(self, check, _structs, _bytes, _bytes)

    def test_raises_decode_error_when_the_data_ends_before_it(self) -> None:
        def check(struct_type: Any, data: bytes, missing: int) -> None:
            # Where the struct would end ``missing`` bytes after the data, or
            # at the start of data shorter than a struct
            offset = max(len(data) + missing - struct_type.SIZE, 0)

            with self.assertRaises(DecodeError) as raised:
                struct_type.read(data, offset)
            _assert_out_of_range(
                self, raised.exception, offset, struct_type.SIZE, len(data)
            )

        for_every_struct(
            self,
            check,
            lambda struct_type: binary(max_size=2 * struct_type.SIZE),
            lambda struct_type: integers(1, struct_type.SIZE),
        )

    def test_reads_any_data_at_any_offset_as_a_struct_or_raises_decode_error(
        self,
    ) -> None:
        """At a negative offset, or one however large, it raises
        ``DecodeError``, and ``read_values()`` reads what ``read()`` reads"""

        def check(struct_type: Any, data: bytes, offset: int) -> None:
            assert_values_or_decode_error(partial(struct_type.read, data, offset))
            # Struct.unpack_from() would read a negative offset from the end of
            # the data, which read() once read the last struct of
            if offset < 0:
                with self.assertRaises(DecodeError):
                    struct_type.read(data, offset)
            if struct_type in _OF_VALUES:
                self.assertEqual(
                    fields_or_decode_error(
                        partial(struct_type.read_values, data, offset)
                    ),
                    fields_or_decode_error(
                        lambda: astuple(struct_type.read(data, offset))
                    ),
                )

        for_every_struct(
            self,
            check,
            lambda struct_type: binary(max_size=4 * struct_type.SIZE),
            lambda struct_type: one_of(
                integers(-2 * struct_type.SIZE, 2 * struct_type.SIZE),
                # Struct.unpack_from() takes the offset as a C ssize_t, and
                # raises OverflowError for a larger one
                integers(min_value=2**63 - struct_type.SIZE),
                _BEYOND_THE_DIGIT_LIMIT,
                _BEYOND_THE_DIGIT_LIMIT.map(lambda offset: -offset),
            ),
        )

    def test_reads_back_every_struct_that_serialize_array_writes(self) -> None:
        """``serialize_array()`` writes each struct's ``serialize()`` one after
        another, and ``read_array()`` reads them back, but not a part of one
        more"""

        def check(struct_type: Any, items: list[Any], part: bytes) -> None:
            data = struct_type.serialize_array(items)

            self.assertEqual(data, b"".join(item.serialize() for item in items))
            read = struct_type.read_array(data)
            assert_same_structs(self, read, items, _describe(struct_type))
            # The bytes end within the struct after the whole ones
            reads = [struct_type.read_array]
            if hasattr(struct_type, "read_array_values"):
                reads.append(struct_type.read_array_values)
            for read_array in reads:
                with self.assertRaises(DecodeError) as raised:
                    read_array(data + part)
                _assert_out_of_range(
                    self,
                    raised.exception,
                    len(data),
                    struct_type.SIZE,
                    len(data) + len(part),
                )

        for_every_struct(
            self,
            check,
            _arrays,
            lambda struct_type: binary(min_size=1, max_size=struct_type.SIZE - 1),
        )

    def test_writes_an_array_from_any_objects_of_its_fields(self) -> None:
        """An array of structs reads its items' attributes, which the struct's
        protocol of fields types, so objects of the caller's own write the
        bytes that the structs write"""

        def check(struct_type: Any, items: list[Any]) -> None:
            objects = [_object_of(struct_type, item) for item in items]

            self.assertEqual(
                struct_type.serialize_array(objects),
                struct_type.serialize_array(items),
            )

        for_every_struct(self, check, _arrays)

    def test_constructs_by_keyword_as_a_frozen_dataclass_of_its_fields(self) -> None:
        """A struct takes its fields by keyword as by position, hashes and
        matches by them, copies with ``replace()``, and is frozen. It compares
        structs by their fields' bits rather than with ``==``, which a
        dataclass applies to each field, so that NaN differs from itself."""

        def check(struct_type: Any, value: Any) -> None:
            values = {field.name: getattr(value, field.name) for field in fields(value)}
            rebuilt = struct_type(**values)

            assert_same_structs(
                self, [rebuilt, replace(value)], [value, value], _describe(struct_type)
            )
            self.assertEqual(hash(rebuilt), hash(value))
            self.assertEqual(struct_type.__match_args__, tuple(values))
            with self.assertRaises(FrozenInstanceError):
                setattr(value, next(iter(values)), None)

        for_every_struct(self, check, _structs)

    def test_reads_and_writes_its_values_as_its_dataclass_holds_them(self) -> None:
        """A struct of scalars reads and writes its values as a tuple, alone
        and in an array"""

        def check(struct_type: Any, value: Any, before: bytes) -> None:
            values = astuple(value)
            data = before + value.serialize()
            array = struct_type.serialize_array([value, value])

            self.assertEqual(
                fields_or_decode_error(
                    partial(struct_type.read_values, data, len(before))
                ),
                fields_or_decode_error(lambda: values),
            )
            self.assertEqual(struct_type.serialize_values(*values), value.serialize())
            self.assertEqual(
                fields_or_decode_error(partial(struct_type.read_array_values, array)),
                fields_or_decode_error(lambda: [values, values]),
            )
            self.assertEqual(
                fields_or_decode_error(partial(struct_type.read_array_values, data)),
                fields_or_decode_error(
                    lambda: plain_structs(struct_type.read_array(data))
                ),
            )

        for_every_struct(self, check, _structs, _bytes, structs=_OF_VALUES)

    def test_raises_type_error_for_data_that_isnt_c_contiguous(self) -> None:
        for struct_type in STRUCTS:
            strided = memoryview(bytes(4 * struct_type.SIZE))[::2]
            reads = [struct_type.read, struct_type.read_array]
            if struct_type in _OF_VALUES:
                reads += [struct_type.read_values, struct_type.read_array_values]

            for read in reads:
                with self.subTest(read.__qualname__), self.assertRaises(TypeError):
                    read(strided)


def _object_of(struct_type: Any, value: Any) -> SimpleNamespace:
    """An object of the struct's fields, which isn't the struct, and of those
    of each struct within it"""
    attributes: dict[str, Any] = {}
    for field in REFLECTION.fields_of(struct_type):
        member = getattr(value, field.name)
        if field.shape is Shape.STRUCT:
            member = _object_of(field.type, member)
        attributes[field.name] = member

    return SimpleNamespace(**attributes)


def _assert_out_of_range(
    test: unittest.TestCase,
    error: DecodeError,
    position: int,
    byte_length: int,
    available: int,
) -> None:
    """Asserts that ``error`` is of a read of ``byte_length`` bytes at
    ``position`` that leaves the ``available`` bytes"""
    test.assertEqual(error.kind, DecodeErrorKind.OUT_OF_RANGE)
    test.assertEqual(
        (error.position, error.byte_length, error.available),
        (position, byte_length, available),
    )


if __name__ == "__main__":
    unittest.main()
