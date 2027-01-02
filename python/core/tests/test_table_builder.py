import pickle
import sys
import tracemalloc
import unittest
from array import array
from collections.abc import Buffer, Callable
from copy import copy
from math import inf
from struct import pack
from typing import Any, cast, override

from hypothesis import given
from hypothesis.strategies import integers, one_of

from tafla import (
    BuildError,
    BuildErrorKind,
    TableBuilder,
    TableLayout,
    TableReader,
    TableWriter,
)
from tests.descriptions import tables
from tests.tables import (
    LONGEST,
    Description,
    OffsetType,
    alignment_of,
    build_table,
    build_table_in_place,
    float16_view,
)


def nested_as_bytes(table: Description) -> Description:
    """Returns a table's description with every table nested in it, at any
    depth, given as its bytes, and nested with ``set_table()`` at the
    alignment that its builder had"""
    return {**table, "fields": [_field_as_bytes(field) for field in table["fields"]]}


def _field_as_bytes(field: Description) -> Description:
    kind = field["type"]

    if kind == "table":
        nested = nested_as_bytes(field["table"])
        return {
            **field,
            "from": "bytes",
            "alignment": alignment_of(field),
            "table": nested,
        }

    if kind == "vector":
        items = [
            {"from": "bytes", "table": nested_as_bytes(item["table"])}
            for item in field["items"]
        ]
        return {**field, "items": items}

    return field


def root_vector(reader: TableReader, index: int) -> list[bytes]:
    """Reads the items of the vector of a root field"""
    return [
        bytes(item) for item in reader.get_vector_item_bytes(reader.root_offset(index))
    ]


def vector_peak(set_vector: Callable[[TableBuilder], None]) -> tuple[int, int]:
    """The length of a table of one vector and the peak bytes traced while
    recording and writing it, including any values its setter creates."""
    # Traces already started, as by python -X tracemalloc, go on after it
    started = not tracemalloc.is_tracing()
    if started:
        tracemalloc.start()
    tracemalloc.reset_peak()
    before, _ = tracemalloc.get_traced_memory()
    try:
        builder = TableBuilder(1)
        set_vector(builder)
        length = len(builder.bytes())
        _, peak = tracemalloc.get_traced_memory()
    finally:
        if started:
            tracemalloc.stop()

    return length, peak - before


def parent_of(nested: Callable[[], TableBuilder | Buffer], length: int) -> bytes:
    """A table of a uint8[] of ``length`` zeros, which starts the next field
    at any offset from an alignment of 8, and then the table that ``nested``
    returns, nested with ``set_table()`` at an alignment of 8 and twice in a
    vector"""
    parent = TableBuilder(3)
    parent.set_uint8_array(bytes(length))
    parent.set_table(nested(), 8)
    parent.set_vector([nested(), nested()])

    return bytes(parent.bytes())


class TestTableBuilder(unittest.TestCase):
    def test_finalizes_once_and_returns_the_same_buffer(self) -> None:
        builder = TableBuilder(1)
        builder.set_string("once")

        self.assertIs(builder.finalize(), builder.finalize())
        self.assertEqual(builder.bytes(), pack("<II", 4, 4) + b"once")

    def test_finalizes_an_empty_table(self) -> None:
        self.assertEqual(TableBuilder(0).bytes(), b"")

    def test_rejects_a_scalar_that_doesnt_fit_its_type_from_finalize(self) -> None:
        for setter, value in [("set_uint32", 2**32), ("set_float32", 1e300)]:
            builder = TableBuilder(1)
            getattr(builder, setter)(value)

            with self.subTest(setter=setter), self.assertRaises(ValueError):
                builder.finalize()

    def test_rejects_setting_a_field_after_finalizing(self) -> None:
        builder = TableBuilder(0)
        builder.finalize()

        with self.assertRaises(TypeError):
            builder.set_int8(1)
        with self.assertRaises(TypeError):
            builder.set_float64_array(array("d", [1.5]))

    def test_writes_values_as_they_are_when_finalizing(self) -> None:
        values = array("f", [1, 2])
        builder = TableBuilder(1)
        builder.set_float32_array(values)
        values[0] = 3

        reader = builder.finalize()

        self.assertEqual(
            reader.get_float32_array(reader.root_offset(0)).tolist(), [3, 2]
        )

    def test_keeps_a_converted_list_as_it_was_when_set(self) -> None:
        values = [1.0, 2.0]
        builder = TableBuilder(1)
        builder.set_float32_array(values)
        values.append(3.0)

        reader = builder.finalize()

        self.assertEqual(
            reader.get_float32_array(reader.root_offset(0)).tolist(), [1, 2]
        )

    def test_keeps_converted_float16s_as_they_were_when_set(self) -> None:
        """Rounded when they're set, so a value that isn't a number raises
        from the setter, and a buffer of float16s is copied when written"""
        values = [1.0, 65520.0]
        float16s = float16_view(bytearray(pack("<2e", 1.0, 2.0)))
        builder = TableBuilder(2)
        builder.set_float16_array(values)
        builder.set_float16_array(float16s)
        values[0] = 3.0
        float16s[1] = 4.0

        reader = builder.finalize()

        self.assertEqual(
            reader.get_float16_array(reader.root_offset(0)).tolist(), [1, inf]
        )
        self.assertEqual(
            reader.get_float16_array(reader.root_offset(1)).tolist(), [1, 4]
        )
        with self.assertRaises(TypeError):
            TableBuilder(1).set_float16_array(cast(Any, ["x"]))

    def test_keeps_converted_bools_as_they_were_when_set(self) -> None:
        values = [True, False]
        builder = TableBuilder(1)
        builder.set_bool_array(values)
        values.append(True)
        values[0] = False

        reader = builder.finalize()

        self.assertEqual(reader.get_bool_array(reader.root_offset(0)), [True, False])

    def test_keeps_a_vector_as_it_was_when_set(self) -> None:
        vector = [b"ab", b"c"]
        builder = TableBuilder(1)
        builder.set_vector(vector)
        vector.pop()

        reader = builder.finalize()

        self.assertEqual(root_vector(reader, 0), [b"ab", b"c"])


class Rejected(BuildError):
    """A subclass, at the module's level, where pickle finds it by name"""


class TestBuildError(unittest.TestCase):
    def test_is_a_value_error(self) -> None:
        self.assertIsInstance(BuildError.too_many_fields(fields=1), ValueError)

    def test_pickles_with_its_kind_and_numbers(self) -> None:
        error = BuildError.too_long(index=1, length=256, offset_type="uint8")
        unpickled = pickle.loads(pickle.dumps(error))

        self.assertEqual(str(unpickled), str(error))
        self.assertEqual(unpickled.kind, BuildErrorKind.TOO_LONG)
        self.assertEqual(
            (unpickled.index, unpickled.length, unpickled.offset_type),
            (1, 256, "uint8"),
        )

    def test_pickles_and_copies_a_subclass_as_itself(self) -> None:
        error = Rejected.too_many_fields(fields=1)

        for copied in [pickle.loads(pickle.dumps(error)), copy(error)]:
            self.assertIs(type(copied), Rejected)
            self.assertEqual(str(copied), str(error))
            self.assertEqual(
                (copied.kind, copied.fields), (BuildErrorKind.TOO_MANY_FIELDS, 1)
            )

    def test_names_each_kind_and_its_numbers_in_its_message(self) -> None:
        """The suite describes each error by its kind and numbers, and these
        its messages"""
        uint8 = TableLayout(offset_type="uint8")

        def too_many_fields() -> None:
            builder = TableBuilder(1)
            builder.set_uint8(1)
            builder.set_uint8(2)

        def too_long() -> None:
            builder = TableBuilder(2, uint8)
            builder.set_uint8_array(bytes(252))
            builder.set_uint8(7)

        def incomplete() -> None:
            builder = TableBuilder(3)
            builder.set_uint8(1)
            builder.set_uint8(2)
            builder.bytes()

        def table_writer_too_long() -> None:
            TableWriter(1, uint8).set_uint8_array(0, bytes(300))

        cases: list[tuple[Callable[[], object], str]] = [
            (
                lambda: TableLayout(version=256, offset_type="uint8"),
                "Version 256 doesn't fit in a uint8 slot",
            ),
            (
                lambda: TableBuilder(256, uint8),
                "A header of 256 fields doesn't fit in uint8 offsets",
            ),
            (too_many_fields, "Can't add field 2 to a table of 1"),
            (too_long, "Field 2 makes the table 256 bytes, too long for uint8 offsets"),
            (
                table_writer_too_long,
                "The table's fields make it 302 bytes, too long for uint8 offsets",
            ),
            (incomplete, "Only 2 of the table's 3 fields were set"),
            (
                lambda: TableBuilder(1).set_struct_array(bytes(5), 2, 1),
                "5 bytes aren't a whole number of 2-byte structs",
            ),
            (
                lambda: TableBuilder(1).set_struct_array(bytes(4), 0, 1),
                "A struct's size must be a positive integer, not 0",
            ),
        ]

        for build, message in cases:
            with self.subTest(message=message):
                with self.assertRaises(BuildError) as raised:
                    build()
                self.assertEqual(str(raised.exception), message)

    def test_a_table_writer_names_no_field_that_makes_the_table_too_long(
        self,
    ) -> None:
        """It doesn't count its fields, as TableBuilder does"""
        with self.assertRaises(BuildError) as raised:
            TableWriter(1, TableLayout(offset_type="uint8")).set_uint8_array(
                0, bytes(300)
            )

        self.assertEqual(raised.exception.kind, BuildErrorKind.TOO_LONG)
        self.assertIsNone(raised.exception.index)
        self.assertEqual(raised.exception.length, 302)


class TestStructs(unittest.TestCase):
    def test_writes_a_struct_as_it_is_without_padding(self) -> None:
        struct = pack("<Hd", 0xFEDC, -0.0)
        builder = TableBuilder(2)
        builder.set_uint8(1)
        builder.set_struct(struct)

        reader = builder.finalize()

        self.assertEqual(reader.root_offset(1), 9)
        self.assertEqual(bytes(reader.get_struct(9, len(struct))), struct)

    def test_rejects_struct_sizes_and_bytes_it_cant_write_and_stays_as_it_was(
        self,
    ) -> None:
        """Sizes that the suite can't describe: a negative one, and one of
        more digits than Python converts to a string"""
        cases = [
            (bytes(4), -1, "A struct's size must be a positive integer, not -1"),
            # A size of more digits than Python converts to a string is given
            # by its bit length
            (
                bytes(5),
                2**15000,
                "5 bytes aren't a whole number of <15001-bit integer>-byte structs",
            ),
        ]

        for data, size, message in cases:
            with self.subTest(message):
                builder = TableBuilder(1)

                with self.assertRaises(BuildError) as raised:
                    builder.set_struct_array(data, size, 1)
                self.assertEqual(
                    raised.exception.kind, BuildErrorKind.NOT_WHOLE_STRUCTS
                )
                self.assertEqual(str(raised.exception), message)

                builder.set_struct_array(bytes([1, 2, 3, 4]), 2, 2)
                self.assertEqual(
                    builder.bytes(), pack("<II", 4, 2) + b"\x01\x02\x03\x04"
                )

    def test_rejects_bytes_that_arent_c_contiguous_from_the_setter_and_stays_as_it_was(
        self,
    ) -> None:
        setters: list[tuple[str, Callable[[TableBuilder, memoryview], None]]] = [
            ("set_struct", TableBuilder.set_struct),
            (
                "set_struct_array",
                lambda builder, data: builder.set_struct_array(data, 2, 2),
            ),
            ("set_table", TableBuilder.set_table),
            ("set_vector", lambda builder, data: builder.set_vector([b"", data])),
        ]
        # A step makes a view of bytes, or of wider elements, that isn't
        # C-contiguous
        strided_views = [
            memoryview(bytes(range(8)))[::2],
            memoryview(array("h", range(8)))[::-2],
        ]

        for strided in strided_views:
            for name, set_field in setters:
                with self.subTest(setter=name, format=strided.format):
                    builder = TableBuilder(1)

                    with self.assertRaisesRegex(TypeError, "isn't C-contiguous"):
                        set_field(builder, strided)

                    builder.set_struct(b"\x01\x02")
                    self.assertEqual(builder.bytes(), pack("<I", 4) + b"\x01\x02")

    def test_pads_an_array_of_structs_so_that_they_start_at_their_alignment(
        self,
    ) -> None:
        builder = TableBuilder(2)
        builder.set_uint8(7)
        builder.set_struct_array(bytes(16), 8, 8)

        # The count goes at 12, after the uint8 at 8 and 3 bytes of padding, so
        # that the structs start at 16
        reader = builder.finalize()

        self.assertEqual(reader.root_offset(1), 12)
        self.assertEqual(reader.get_uint32(12), 2)
        self.assertEqual(len(reader.get_struct_array(12, 8)), 16)

    def test_aligns_a_nested_builder_to_its_arrays_of_structs(self) -> None:
        nested = TableBuilder(1)
        nested.set_struct_array(bytes(9), 9, 8)

        parent = TableBuilder(2)
        parent.set_uint8(7)
        parent.set_table(nested)

        # After the uint8 at 8, the nested table is padded to 16, so that its
        # structs, 8 bytes from its start, start at 24
        self.assertEqual(parent.finalize().root_offset(1), 16)


def nested_uint8_array(values: bytearray) -> TableBuilder:
    """A builder of one uint8[] of ``values``, which a parent writes in place"""
    nested = TableBuilder(1)
    nested.set_uint8_array(values)
    return nested


def float64s_and_uint8(values: array[float]) -> TableBuilder:
    """A float64[] after the header at 8: its count at 12, after 4 bytes of
    padding, and its elements from 16, followed by a uint8"""
    builder = TableBuilder(2)
    builder.set_float64_array(values)
    builder.set_uint8(7)
    return builder


class TestChangedLengths(unittest.TestCase):
    """Buffers whose length changed after they were set, which the builder's
    contract rules out. The writer writes each offset as it reaches its
    field, so the table's length is what shows the change."""

    def test_raises_value_error_for_an_array_that_grew_or_shrank_and_writes_it_once_restored(
        self,
    ) -> None:
        expected = bytes(float64s_and_uint8(array("d", [1, 2, 3])).bytes())
        cases = [
            ("grew", [1, 2, 3, 4], "The fields wrote 49 bytes rather than the 41"),
            ("shrank", [1, 2], "The fields wrote 33 bytes rather than the 41"),
        ]

        for change, changed, message in cases:
            with self.subTest(change=change):
                values = array("d", [1, 2, 3])
                builder = float64s_and_uint8(values)

                values[:] = array("d", changed)
                with self.assertRaisesRegex(ValueError, message):
                    builder.bytes()
                with self.assertRaisesRegex(ValueError, message):
                    builder.finalize()

                values[:] = array("d", [1, 2, 3])
                self.assertEqual(builder.bytes(), expected)
                self.assertEqual(builder.finalize().bytes(), expected)

    def test_raises_value_error_for_any_buffer_whose_length_changed_the_tables(
        self,
    ) -> None:
        cases: list[tuple[str, Callable[[TableBuilder, Any], None], Any]] = [
            ("uint8 array", TableBuilder.set_uint8_array, bytearray(b"ab")),
            ("float64 array", TableBuilder.set_float64_array, array("d", [1.5, 2.5])),
            ("struct", TableBuilder.set_struct, bytearray(b"ab")),
            (
                "struct array",
                lambda b, v: b.set_struct_array(v, 1, 1),
                bytearray(b"ab"),
            ),
            ("table", TableBuilder.set_table, bytearray(b"abcd")),
            ("vector item", lambda b, v: b.set_vector([v]), bytearray(b"ab")),
            (
                "nested builder's array",
                lambda b, v: b.set_table(nested_uint8_array(v)),
                bytearray(b"ab"),
            ),
        ]

        for name, set_buffer, values in cases:
            for change in ["pop", "append"]:
                with self.subTest(field=name, change=change):
                    builder = TableBuilder(2)
                    set_buffer(builder, values)
                    builder.set_uint8(7)

                    original = values[:]
                    if change == "pop":
                        values.pop()
                    else:
                        values.append(0)

                    with self.assertRaisesRegex(ValueError, "The fields wrote"):
                        builder.finalize()

                    values[:] = original
                    unchanged = TableBuilder(2)
                    set_buffer(unchanged, original)
                    unchanged.set_uint8(7)
                    self.assertEqual(builder.bytes(), unchanged.bytes())

    def test_writes_the_values_of_buffers_whose_lengths_changed_but_not_the_tables(
        self,
    ) -> None:
        # The uint8[]'s count is at 8 and its bytes at 12, and the float64[]'s
        # count at 20, after padding, and its elements at 24. A uint8[] of up
        # to 8 bytes takes some of that padding, and leaves the table's length
        # as it was.
        values = bytearray(b"ab")
        builder = TableBuilder(2)
        builder.set_uint8_array(values)
        builder.set_float64_array([1.5])

        values.append(ord("c"))
        reader = builder.finalize()

        self.assertEqual(bytes(reader.get_uint8_array(reader.root_offset(0))), b"abc")
        self.assertEqual(
            reader.get_float64_array(reader.root_offset(1)).tolist(), [1.5]
        )
        self.assertEqual(reader.root_offset(1), 20)


class TestVersions(unittest.TestCase):
    def test_rejects_a_version_that_its_slot_cannot_hold(self) -> None:
        """Versions that the suite can't describe, which other runtimes take
        as 32-bit integers: one past the largest of a uint32 slot, which is
        too large, and a negative one, which isn't a version"""
        cases: list[tuple[OffsetType, int, type[ValueError]]] = [
            ("uint32", 2**32, BuildError),
            ("uint32", -1, ValueError),
        ]

        for offset_type, version, error in cases:
            with self.subTest(offset_type=offset_type, version=version):
                layout = TableLayout(version=0, offset_type=offset_type)
                message = f"Version {version} doesn't fit in a {offset_type} slot"

                with self.assertRaises(ValueError) as created:
                    TableLayout(version=version, offset_type=offset_type)
                with self.assertRaises(ValueError) as changed:
                    layout.with_version(version)

                for raised in [created, changed]:
                    self.assertIs(type(raised.exception), error)
                    self.assertEqual(str(raised.exception), message)

    def test_reads_a_tables_version_whatever_the_version_of_the_readers_layout(
        self,
    ) -> None:
        first = TableLayout(sized=True, version=1)
        second = first.with_version(2)

        table = TableBuilder(0, second).bytes()

        self.assertEqual(second.version(), 2)
        self.assertTrue(second.is_sized())
        self.assertEqual(TableReader(table, first).version(), 2)
        self.assertEqual(TableReader(table, second).version(), 2)

    def test_rejects_reading_the_version_of_an_unversioned_table(self) -> None:
        layout = TableLayout(sized=True)
        reader = TableReader(TableBuilder(0, layout).bytes(), layout)

        with self.assertRaises(TypeError):
            reader.version()


class TestNestedBuilders(unittest.TestCase):
    @given(tables())
    def test_writes_nested_builders_as_their_bytes_at_the_builders_alignment(
        self, table: Description
    ) -> None:
        built = bytes(build_table(table).bytes())

        self.assertEqual(built, build_table(nested_as_bytes(table)).bytes())

    @given(tables(), integers(0, 7))
    def test_writes_a_builder_that_was_finalized_or_of_any_layout_as_the_bytes_that_it_writes(
        self, table: Description, length: int
    ) -> None:
        """A builder that was finalized, or whose layout has a header, is
        copied as a table nested as bytes is; any other is written in place,
        one of another offset type than its parent's between the writer's
        calls that take an offset type, as the same bytes"""
        own = bytes(build_table(table).bytes())
        finalized = build_table(table)
        finalized.finalize()

        expected = parent_of(lambda: own, length)
        self.assertEqual(parent_of(lambda: build_table(table), length), expected)
        self.assertEqual(parent_of(lambda: finalized, length), expected)

        reader = TableReader(expected)
        self.assertEqual(root_vector(reader, 2), [own, own])

    def test_rejects_a_builder_with_fields_left_to_set(self) -> None:
        nested = TableBuilder(2)
        nested.set_uint8(1)

        parent = TableBuilder(2)
        with self.assertRaises(BuildError):
            parent.set_table(nested)
        with self.assertRaises(BuildError):
            parent.set_vector([bytes(1), nested])

        # The parent is as it was
        nested.set_uint8(2)
        parent.set_table(nested)
        parent.set_vector([nested])

        reader = parent.finalize()
        table = reader.root_offset(0)

        self.assertEqual(reader.get_uint8(reader.field_offset(table, 1)), 2)
        self.assertEqual(root_vector(reader, 1), [nested.bytes()])

    def test_writes_a_builder_nested_several_times_the_same_each_time(self) -> None:
        nested = TableBuilder(2)
        nested.set_float64_array([1, 2])
        nested.set_string("nested")

        # Written straight into the parent, and then copied once finalized
        first = TableBuilder(2)
        first.set_table(nested)
        first.set_vector([nested, nested])
        written = bytes(first.bytes())

        own = bytes(nested.bytes())
        second = TableBuilder(2)
        second.set_table(nested)
        second.set_vector([nested, nested])

        self.assertEqual(second.bytes(), written)
        self.assertEqual(root_vector(second.finalize(), 1), [own, own])

    def test_writes_a_nested_builders_values_as_they_are_when_finalized(self) -> None:
        values = array("f", [1, 2])
        nested = TableBuilder(1)
        nested.set_float32_array(values)

        parent = TableBuilder(1)
        parent.set_table(nested)
        values[0] = 3

        reader = parent.finalize()
        position = reader.field_offset(reader.root_offset(0), 0)

        self.assertEqual(reader.get_float32_array(position).tolist(), [3, 2])

    def test_writes_vector_items_given_as_any_buffer_as_their_bytes(self) -> None:
        """Bytes, which the builder counts by their length, and any other
        buffer, which it counts by a view of it, and builders"""

        class Bytes(bytes):
            pass

        nested = TableBuilder(2)
        nested.set_uint32(7)
        nested.set_string("item")
        table = bytes(nested.bytes())
        items: list[TableBuilder | Buffer] = [
            table,
            Bytes(table),
            bytearray(table),
            memoryview(table),
            nested,
            b"",
        ]

        builder = TableBuilder(1)
        builder.set_vector(items)

        self.assertEqual(root_vector(builder.finalize(), 0), [table] * 5 + [b""])

    def test_rejects_vector_items_given_as_bytes_too_long_from_the_setter(
        self,
    ) -> None:
        builder = TableBuilder(1, TableLayout(offset_type="uint8"))
        message = "Field 1 makes the table 305 bytes, too long for uint8 offsets"

        with self.assertRaises(ValueError) as raised:
            builder.set_vector([bytes(100)] * 3)
        self.assertEqual(str(raised.exception), message)
        builder.set_vector([bytes(4)])

        self.assertEqual(root_vector(builder.finalize(), 0), [bytes(4)])

    def test_holds_memory_in_proportion_to_a_vector_of_bytes(self) -> None:
        """A vector of items given as bytes holds memory in proportion to the
        table, rather than, say, a view of each item, which takes a few
        hundred bytes: a builder that held one held 102 MB for 300,000 items
        of 8 bytes, a table of 3.6 MB"""
        items = [bytes(8)] * 100_000

        length, peak = vector_peak(lambda builder: builder.set_vector(items))

        self.assertLess(peak, 2 * length + 64 * 1024)


def with_offset_type(table: Description, offset_type: OffsetType) -> Description:
    """Returns a table's description with every table in it, nested ones
    included, of ``offset_type``, and versions that fit its slots, so that a
    table of short offsets may be too long for them"""
    layout = {**table["layout"], "offsetType": offset_type}
    shortened: Description = {**table, "layout": layout}
    if "version" in table:
        shortened["version"] = min(table["version"], LONGEST[offset_type])

    shortened["fields"] = [
        _field_with_offset_type(field, offset_type) for field in table["fields"]
    ]
    return shortened


def _field_with_offset_type(field: Description, offset_type: OffsetType) -> Description:
    if field["type"] == "table":
        return {**field, "table": with_offset_type(field["table"], offset_type)}

    if field["type"] == "vector":
        items = [
            {**item, "table": with_offset_type(item["table"], offset_type)}
            for item in field["items"]
        ]
        return {**field, "items": items}

    return field


def built_by(
    build: Callable[[Description], TableBuilder], table: Description
) -> object:
    """The bytes that a builder of the table writes, or the type of what it
    raises"""
    try:
        return bytes(build(table).bytes())
    except (TypeError, ValueError) as error:
        return type(error)


def items_of(values: list[float], builder: TableBuilder) -> bytes:
    """Records the vector of nested tables that the benchmarks write in
    place, an item of a float32 and a pair of float32s for each value, and
    returns the builder's bytes"""
    builder.set_vector_in_place(values, set_item, fields=2)
    return bytes(builder.bytes())


def set_item(item: TableBuilder, value: float) -> None:
    item.set_float32(value)
    item.set_table_in_place(set_pair, value + 1, value + 2, fields=2)


def set_pair(pair: TableBuilder, first: float, second: float) -> None:
    pair.set_float32(first)
    pair.set_float32(second)


def items_from_builders(values: list[float]) -> bytes:
    builder = TableBuilder(1)
    builder.set_vector([_item_builder(value) for value in values])
    return bytes(builder.bytes())


def _item_builder(value: float) -> TableBuilder:
    pair = TableBuilder(2)
    pair.set_float32(value + 1)
    pair.set_float32(value + 2)

    item = TableBuilder(2)
    item.set_float32(value)
    item.set_table(pair)
    return item


VALUES = [1.0, 2.0, 3.0]


class TestTablesInPlace(unittest.TestCase):
    @given(
        one_of(tables(), tables().map(lambda table: with_offset_type(table, "uint8")))
    )
    def test_tables_recorded_in_place_write_what_their_builders_write(
        self, table: Description
    ) -> None:
        """Tables nested from builders and recorded in place write the bytes
        that their builders write, and raise as they raise, for tables of any
        offset type and of uint8 offsets, whose limits the fields reach"""
        self.assertEqual(
            built_by(build_table_in_place, table), built_by(build_table, table)
        )

    def test_writes_the_vector_of_nested_tables_as_its_builders_do(self) -> None:
        self.assertEqual(items_of(VALUES, TableBuilder(1)), items_from_builders(VALUES))

    def test_holds_memory_in_proportion_to_a_vector_of_items_of_any_size(self) -> None:
        """A long first array followed by short ones. Keeping a list and a
        tuple per item took over 460 KB for this 42 KB table. The budget
        includes the arrays themselves and room for free-threaded Python."""

        def fill(item: TableBuilder, index: int) -> None:
            item.set_uint8_array(bytes(10_000 if index == 0 else 4))

        length, peak = vector_peak(
            lambda builder: builder.set_vector_in_place(range(2_000), fill, fields=1)
        )
        self.assertEqual(length, 42_004)
        self.assertLess(peak, 3 * length + 64 * 1024)

    @given(tables(depth=1, header=False, offset_types=("uint32",)))
    def test_one_field_items_can_use_different_setters_and_alignments(
        self, table: Description
    ) -> None:
        """Give each field its own item after a long run of identical ones,
        then return to the first setter without reordering the items."""
        layout = table["layout"]
        absent = {"type": "absent"}
        fields = [absent] * 256 + table["fields"] + [absent]
        items = [
            {"from": "builder", "table": {"layout": layout, "fields": [field]}}
            for field in fields
        ]
        vector = {"type": "vector", "items": items}
        root = {"layout": layout, "fields": [vector, {"type": "uint8", "value": 7}]}

        self.assertEqual(build_table_in_place(root).bytes(), build_table(root).bytes())

    def test_retries_a_vector_whose_last_table_has_a_different_alignment(self) -> None:
        data = bytearray(b"abcd")

        def fill(item: TableBuilder, index: int) -> None:
            item.set_table(data, 8 if index == 255 else 4)

        builder = TableBuilder(1)
        builder.set_vector_in_place(range(256), fill, fields=1)
        data.append(0)
        with self.assertRaisesRegex(ValueError, "The fields wrote"):
            builder.bytes()

        data[:] = b"wxyz"
        items = root_vector(builder.finalize(), 0)
        self.assertEqual(items[:-1], [pack("<I", 4) + data] * 255)
        self.assertEqual(items[-1], pack("<I", 8) + bytes(4) + data)

    def test_an_item_that_raises_leaves_the_builder_as_it_was(self) -> None:
        def fill(item: TableBuilder, value: float) -> None:
            item.set_float32(value)
            if value == 3:
                raise LookupError("The caller's")
            item.set_table_in_place(set_pair, 1, 2, fields=2)

        builder = TableBuilder(1)
        with self.assertRaisesRegex(LookupError, "The caller's"):
            builder.set_vector_in_place(VALUES, fill, fields=2)

        self.assertEqual(items_of(VALUES, builder), items_from_builders(VALUES))

    def test_an_incomplete_item_raises_and_leaves_the_builder_as_it_was(self) -> None:
        def fill(item: TableBuilder, value: float) -> None:
            item.set_float32(value)
            if value != 2:
                item.set_table_in_place(set_pair, 1, 2, fields=2)

        builder = TableBuilder(1)
        with self.assertRaisesRegex(ValueError, "Only 1 of item 1's 2 fields were set"):
            builder.set_vector_in_place(VALUES, fill, fields=2)

        def fill_one(item: TableBuilder, index: int) -> None:
            if index < 255:
                item.set_uint8(index)

        with self.assertRaisesRegex(ValueError, "Only 0 of item 255's 1 fields"):
            builder.set_vector_in_place(range(256), fill_one, fields=1)

        self.assertEqual(items_of(VALUES, builder), items_from_builders(VALUES))

    def test_an_incomplete_nested_table_raises_and_leaves_the_builder_as_it_was(
        self,
    ) -> None:
        def fill(item: TableBuilder, value: float) -> None:
            item.set_float32(value)
            item.set_table_in_place(TableBuilder.set_float32, value, fields=2)

        builder = TableBuilder(1)
        with self.assertRaisesRegex(
            ValueError, "Only 1 of the nested table's 2 fields were set"
        ):
            builder.set_vector_in_place(VALUES, fill, fields=2)

        self.assertEqual(items_of(VALUES, builder), items_from_builders(VALUES))

    def test_a_field_past_an_items_count_raises_and_leaves_the_builder_as_it_was(
        self,
    ) -> None:
        def fill(item: TableBuilder, value: float) -> None:
            set_item(item, value)
            item.set_float32(value)

        builder = TableBuilder(1)
        with self.assertRaisesRegex(ValueError, "Can't add field 3 to a table of 2"):
            builder.set_vector_in_place(VALUES, fill, fields=2)

        self.assertEqual(items_of(VALUES, builder), items_from_builders(VALUES))

    def test_rejects_a_count_too_long_for_the_table_before_recording_any_item(
        self,
    ) -> None:
        """A vector of 253 items of no fields holds its count and an end for
        each, of a byte each, which make a table of uint8 offsets, with its
        own offset, 255 bytes long. Another item makes it too long."""
        filled: list[int] = []

        def fill(item: TableBuilder, value: int) -> None:
            filled.append(value)

        builder = TableBuilder(1, TableLayout(offset_type="uint8"))
        with self.assertRaisesRegex(ValueError, "makes the table 256 bytes"):
            builder.set_vector_in_place(range(254), fill, fields=0)

        self.assertEqual(filled, [])
        builder.set_vector_in_place(range(253), fill, fields=0)
        self.assertEqual(len(builder.bytes()), 255)

    def test_rejects_items_that_make_the_table_too_long_once_recorded(
        self,
    ) -> None:
        """Items of a uint32 each, 5 bytes with their offset, and their ends
        make a table of uint8 offsets of 43 of them 260 bytes long, which their
        builders make too, though their count alone fits. The builder is left
        as it was, and holds 42 of them."""
        layout = TableLayout(offset_type="uint8")

        def fill(item: TableBuilder, value: int) -> None:
            item.set_uint32(value)

        def item_builder(value: int) -> TableBuilder:
            item = TableBuilder(1, layout)
            fill(item, value)
            return item

        builders = TableBuilder(1, layout)
        with self.assertRaises(BuildError) as from_builders:
            builders.set_vector([item_builder(value) for value in range(43)])

        builder = TableBuilder(1, layout)
        with self.assertRaises(BuildError) as in_place:
            builder.set_vector_in_place(range(43), fill, fields=1)

        self.assertEqual(str(in_place.exception), str(from_builders.exception))
        self.assertEqual(in_place.exception.kind, BuildErrorKind.TOO_LONG)
        builder.set_vector_in_place(range(42), fill, fields=1)
        builders.set_vector([item_builder(value) for value in range(42)])
        self.assertEqual(bytes(builder.bytes()), bytes(builders.bytes()))
        self.assertEqual(len(builder.bytes()), 254)

    def test_raises_for_values_that_give_other_than_their_length(self) -> None:
        class Shrinking(list[float]):
            @override
            def __len__(self) -> int:
                return super().__len__() + 1

        builder = TableBuilder(1)
        with self.assertRaisesRegex(ValueError, r"other than the 4 of len\(\)"):
            builder.set_vector_in_place(Shrinking(VALUES), set_item, fields=2)

        with self.assertRaisesRegex(ValueError, r"other than the 257 of len\(\)"):
            builder.set_vector_in_place(
                Shrinking([1.0] * 256), TableBuilder.set_float32, fields=1
            )

        self.assertEqual(items_of(VALUES, builder), items_from_builders(VALUES))

    def test_a_builder_written_within_fill_raises_and_is_left_as_it_was(
        self,
    ) -> None:
        """The builder holds the nested table's fields while fill runs, so
        writing it there writes them as a table of their own, which the
        in-place setter undoes once fill returns"""
        for write in (TableBuilder.bytes, TableBuilder.finalize):
            with self.subTest(write=write.__name__):

                def fill(
                    item: TableBuilder,
                    value: float,
                    write: Callable[[TableBuilder], object] = write,
                ) -> None:
                    set_item(item, value)
                    write(item)

                table = TableBuilder(2)
                table.set_float32(0)
                with self.assertRaisesRegex(ValueError, "was written while"):
                    table.set_table_in_place(fill, 1, fields=2)

                vector = TableBuilder(1)
                with self.assertRaisesRegex(ValueError, "was written while"):
                    vector.set_vector_in_place(VALUES, fill, fields=2)

                table.set_table_in_place(set_item, 1, fields=2)
                expected = TableBuilder(2)
                expected.set_float32(0)
                expected.set_table(_item_builder(1))
                self.assertEqual(table.bytes(), expected.bytes())
                self.assertEqual(items_of(VALUES, vector), items_from_builders(VALUES))

    def test_rejects_an_in_place_table_beyond_the_number_the_table_holds(
        self,
    ) -> None:
        filled: list[object] = []

        def fill(item: TableBuilder, *values: object) -> None:
            filled.append(values)

        builder = TableBuilder(0)
        with self.assertRaisesRegex(ValueError, "Can't add field 1 to a table of 0"):
            builder.set_table_in_place(fill, fields=0)
        with self.assertRaisesRegex(ValueError, "Can't add field 1 to a table of 0"):
            builder.set_vector_in_place([1], fill, fields=0)

        self.assertEqual(filled, [])


# Deeper than Python's default recursion limit of 1,000 frames, which a
# builder that wrote nested tables by recursion exceeded, and than
# MAX_IN_PLACE_DEPTH, past which nested builders are written when set
DEPTH = 3_000

# The most tables that a builder records in place one within another, its
# own included
MAX_DEPTH = TableBuilder.MAX_IN_PLACE_DEPTH

type Nest = Callable[[TableBuilder, TableBuilder | bytes], None]


def chain(
    nest: Nest,
    layout: TableLayout = TableLayout.DEFAULT,
    *,
    as_bytes: bool = False,
    depth: int = DEPTH,
) -> TableBuilder:
    """A chain of ``depth`` + 1 tables, each of a uint16 of its depth and, but
    for the last, the next one, which ``nest`` nests from its builder, or from
    its bytes, which writes each table before its parent nests it"""
    table = TableBuilder(1, layout)
    table.set_uint16(depth)

    for level in reversed(range(depth)):
        parent = TableBuilder(2, layout)
        parent.set_uint16(level)
        nest(parent, bytes(table.bytes()) if as_bytes else table)
        table = parent

    return table


def nest_table(parent: TableBuilder, table: TableBuilder | bytes) -> None:
    parent.set_table(table, 1)


def nest_vector(parent: TableBuilder, table: TableBuilder | bytes) -> None:
    parent.set_vector([table])


type Fill = Callable[[TableBuilder, int, int], None]


def chain_in_place(fill: Fill, depth: int) -> TableBuilder:
    """The chain that ``chain()`` builds of ``depth`` + 1 tables, with each
    nested table recorded in place by ``fill``"""
    root = TableBuilder(2)
    fill(root, 0, depth)
    return root


def fill_table(builder: TableBuilder, level: int, depth: int) -> None:
    builder.set_uint16(level)
    if level < depth:
        fields = fields_after(level, depth)
        builder.set_table_in_place(fill_table, level + 1, depth, fields=fields)


def fill_item(builder: TableBuilder, level: int, depth: int) -> None:
    builder.set_uint16(level)
    if level < depth:
        fields = fields_after(level, depth)
        builder.set_vector_in_place(
            [level + 1],
            lambda item, value: fill_item(item, value, depth),
            fields=fields,
        )


def fields_after(level: int, depth: int) -> int:
    """The fields of the table nested in that of ``level``"""
    return 2 if level + 1 < depth else 1


def nested_in_chain(table: TableBuilder | Buffer) -> bytes:
    """The bytes of a chain of 1,000 tables, more than recursion could nest
    under CPython's default limit, each of the next one, around a table of
    ``table``, nested at an alignment of 8, and a vector of it"""
    innermost = TableBuilder(2)
    innermost.set_table(table, 8)
    innermost.set_vector([table])

    parent = innermost
    for _ in range(1_000):
        parent = TableBuilder(1)
        parent.set_table(innermost, 8)
        innermost = parent

    return bytes(parent.bytes())


def finalized(builder: TableBuilder) -> TableBuilder:
    builder.finalize()
    return builder


def small_table() -> bytes:
    table = TableBuilder(1)
    table.set_uint16(7)
    return bytes(table.bytes())


class ListBuffer(list[object]):
    """A list that is a buffer, of a table's bytes, which the builder nests
    as bytes, as it does any buffer that isn't a list itself"""

    def __buffer__(self, flags: int, /) -> memoryview:
        return memoryview(small_table())


def array_chain(values: bytearray, tables: int) -> TableBuilder:
    """A chain of ``tables`` builders one within another, the innermost of
    an array of ``values``, which the builder copies when it's written"""
    table = TableBuilder(1)
    table.set_uint8_array(values)

    for _ in range(tables - 1):
        parent = TableBuilder(1)
        parent.set_table(table, 1)
        table = parent

    return table


def innermost_array(table: TableBuilder, tables: int) -> bytes:
    """The array of the innermost table of an ``array_chain()`` of
    ``tables`` tables"""
    reader = table.finalize()
    position = reader.root_offset(0)
    for _ in range(tables - 1):
        position = reader.field_offset(position, 0)

    return bytes(reader.get_uint8_array(position))


class TestDeepNesting(unittest.TestCase):
    @given(tables())
    def test_writes_any_table_nested_deeper_than_recursion_could_as_its_bytes(
        self, table: Description
    ) -> None:
        own = nested_in_chain(bytes(build_table(table).bytes()))

        for build in (build_table, build_table_in_place):
            with self.subTest(build=build.__name__):
                self.assertEqual(nested_in_chain(build(table)), own)
                self.assertEqual(nested_in_chain(finalized(build(table))), own)

    def test_writes_a_chain_of_nested_builders_deeper_than_the_recursion_limit(
        self,
    ) -> None:
        reader = chain(nest_table).finalize()

        depths = [reader.get_uint16(reader.root_offset(0))]
        table = reader.root_offset(1)
        while len(depths) < DEPTH:
            depths.append(reader.get_uint16(reader.field_offset(table, 0)))
            table = reader.field_offset(table, 1)
        depths.append(reader.get_uint16(reader.field_offset(table, 0)))

        self.assertEqual(depths, list(range(DEPTH + 1)))

    def test_writes_deep_chains_as_the_bytes_of_each_table_nested_in_turn(
        self,
    ) -> None:
        for nest in (nest_table, nest_vector):
            with self.subTest(nest=nest.__name__):
                self.assertEqual(
                    chain(nest).bytes(), chain(nest, as_bytes=True).bytes()
                )

    def test_writes_deep_chains_of_builders_that_it_copies(self) -> None:
        """Builders whose layout has a header are written by writers of their
        own, and copied"""
        sized = TableLayout(sized=True)

        for nest in (nest_table, nest_vector):
            with self.subTest(nest=nest.__name__):
                self.assertEqual(
                    chain(nest, sized).bytes(),
                    chain(nest, sized, as_bytes=True).bytes(),
                )

    def test_copies_builders_with_a_header_beside_a_deep_chain(self) -> None:
        """A builder whose layout has a header is written by a writer of its
        own, and its bytes copied, beside a chain deep enough that builders
        in it are written when they're set"""

        def copied() -> TableBuilder:
            table = TableBuilder(1, TableLayout(sized=True))
            table.set_uint32(7)
            return table

        def root(first: TableBuilder | bytes, deep: TableBuilder | bytes) -> bytes:
            table = TableBuilder(3)
            table.set_table(first, 8)
            table.set_vector([first])
            table.set_table(deep, 1)
            return bytes(table.bytes())

        first = copied()
        written = root(first, chain(nest_table))

        self.assertEqual(first.bytes(), copied().bytes())
        self.assertEqual(
            written, root(bytes(copied().bytes()), bytes(chain(nest_table).bytes()))
        )

    def test_nests_a_list_that_is_a_buffer_in_a_deep_chain_as_bytes(self) -> None:
        """Only the builder's own lists are tables recorded in place: a
        list's subclass is bytes"""
        self.assertEqual(nested_in_chain(ListBuffer()), nested_in_chain(small_table()))

    def test_writes_tables_nested_in_place_as_deep_as_the_limit(self) -> None:
        """A chain of ``MAX_IN_PLACE_DEPTH`` tables, the builder's own
        included, recorded in place as tables and as vectors' items"""
        depth = MAX_DEPTH - 1
        for fill, nest in ((fill_table, nest_table), (fill_item, nest_vector)):
            with self.subTest(fill=fill.__name__):
                self.assertEqual(
                    chain_in_place(fill, depth).bytes(),
                    chain(nest, as_bytes=True, depth=depth).bytes(),
                )

    def test_rejects_a_table_recorded_in_place_deeper_than_the_limit(self) -> None:
        """One table more raises before its fill runs, and leaves the
        builder as it was, to record the table at a depth that it allows"""
        filled: list[object] = []

        def fill(builder: TableBuilder, *values: object) -> None:
            filled.append(values)
            builder.set_uint16(0)

        def record(builder: TableBuilder, level: int, nest: bool) -> None:
            builder.set_uint16(level)
            if level + 1 < MAX_DEPTH:
                builder.set_table_in_place(record, level + 1, nest, fields=2)
            elif nest:
                builder.set_table_in_place(fill, fields=1)
            else:
                builder.set_vector_in_place([0], fill, fields=1)

        for nest in (True, False):
            with self.subTest(nest=nest):
                builder = TableBuilder(2)
                with self.assertRaises(BuildError) as raised:
                    record(builder, 0, nest)

                self.assertEqual(raised.exception.kind, BuildErrorKind.TOO_DEEP)
                self.assertEqual(raised.exception.index, 1)
                self.assertEqual(filled, [])

                builder.set_table_in_place(fill, fields=1)
                expected = TableBuilder(2)
                expected.set_uint16(0)
                expected.set_table_in_place(fill, fields=1)
                self.assertEqual(builder.bytes(), expected.bytes())
                filled.clear()

    def test_records_an_empty_vector_in_place_at_the_limit(self) -> None:
        """An empty vector nests no table, so the deepest table recorded in
        place holds one recorded in place, as one of builders"""

        def fill(builder: TableBuilder, value: int) -> None:
            builder.set_uint16(value)

        def record(builder: TableBuilder, level: int, in_place: bool) -> None:
            builder.set_uint16(level)
            if level + 1 < MAX_DEPTH:
                builder.set_table_in_place(record, level + 1, in_place, fields=2)
            elif in_place:
                builder.set_vector_in_place([], fill, fields=1)
            else:
                builder.set_vector([])

        tables = []
        for in_place in (True, False):
            builder = TableBuilder(2)
            record(builder, 0, in_place)
            tables.append(bytes(builder.bytes()))

        self.assertEqual(tables[0], tables[1])

    def test_a_rejected_setter_leaves_a_deep_builder_unwritten(self) -> None:
        """A builder that a table or vector would write when it's set, as it
        nests ``MAX_IN_PLACE_DEPTH`` tables deep, isn't written by a setter
        that rejects the field: as too long, as one field too many, or for a
        later item with fields left to set. So it's written with an array
        that changed after the setter failed."""
        layout = TableLayout(offset_type="uint16")

        def deep_builder(values: Buffer) -> TableBuilder:
            table = TableBuilder(1, layout)
            table.set_uint8_array(values)
            for _ in range(MAX_DEPTH - 1):
                parent = TableBuilder(1, layout)
                parent.set_table(table, 1)
                table = parent
            return table

        def too_long() -> TableBuilder:
            builder = TableBuilder(2, layout)
            builder.set_uint8_array(bytes(65_400))
            return builder

        def full() -> TableBuilder:
            builder = TableBuilder(1, layout)
            builder.set_uint16(0)
            return builder

        def empty() -> TableBuilder:
            return TableBuilder(1, layout)

        def nest_with_unset_item(parent: TableBuilder, table: TableBuilder) -> None:
            parent.set_vector([table, TableBuilder(1, layout)])

        cases = [
            (too_long, nest_table),
            (full, nest_table),
            (too_long, nest_vector),
            (full, nest_vector),
            (empty, nest_with_unset_item),
        ]
        for parent, nest in cases:
            with self.subTest(parent=parent.__name__, nest=nest.__name__):
                values = bytearray(b"\x01")
                table = deep_builder(values)
                with self.assertRaises(ValueError):
                    nest(parent(), table)

                values[0] = 2
                self.assertEqual(
                    bytes(table.bytes()), bytes(deep_builder(b"\x02").bytes())
                )

    def test_writes_builders_nested_in_the_deepest_table_recorded_in_place(
        self,
    ) -> None:
        """A builder set in a table at the limit is written when it's set,
        and nests its bytes, at any depth of its own"""

        def fill(
            builder: TableBuilder, level: int, nested: TableBuilder | bytes
        ) -> None:
            builder.set_uint16(level)
            if level + 1 < MAX_DEPTH:
                builder.set_table_in_place(fill, level + 1, nested, fields=2)
            else:
                builder.set_table(nested, 1)

        for inner in (1, 2, DEPTH):
            with self.subTest(inner=inner):
                in_place = TableBuilder(2)
                fill(in_place, 0, chain(nest_table, depth=inner - 1))

                expected = TableBuilder(2)
                fill(expected, 0, bytes(chain(nest_table, depth=inner - 1).bytes()))

                self.assertEqual(in_place.bytes(), expected.bytes())

    def test_writes_a_builder_when_it_would_nest_deeper_than_the_limit(
        self,
    ) -> None:
        """A chain of ``MAX_IN_PLACE_DEPTH`` builders is written when the
        outermost is, so an array in it that changes before then is written
        as it is then. Nesting it in one more table, as a table or a vector's
        item, writes it when it's set, and so writes the array as it was
        then."""
        for count, written_when_set in ((MAX_DEPTH, False), (MAX_DEPTH + 1, True)):
            with self.subTest(tables=count):
                values = bytearray(b"\x01")
                table = array_chain(values, count)
                values[0] = 2

                self.assertEqual(
                    innermost_array(table, count),
                    b"\x01" if written_when_set else b"\x02",
                )

        for nest in (nest_table, nest_vector):
            for count, written_when_set in ((MAX_DEPTH - 1, False), (MAX_DEPTH, True)):
                with self.subTest(nest=nest.__name__, tables=count):
                    values = bytearray(b"\x01")
                    inner = array_chain(values, count)
                    nest(TableBuilder(1), inner)
                    values[0] = 2

                    self.assertEqual(
                        innermost_array(inner, count),
                        b"\x01" if written_when_set else b"\x02",
                    )

    def test_counts_tables_recorded_in_place_in_the_depth_of_a_builder(
        self,
    ) -> None:
        """Tables recorded in place, in a table or as a vector's items, count
        in the depth of the builder that records them, as nested builders
        do: nesting a builder whose own tables lie ``MAX_IN_PLACE_DEPTH``
        deep writes it when it's set, and so writes an array in it as it was
        then."""

        def fill(
            builder: TableBuilder, values: Buffer, levels: int, in_vector: bool
        ) -> None:
            if levels == 1:
                builder.set_uint8_array(values)
            elif in_vector:
                builder.set_vector_in_place(
                    [levels - 1],
                    lambda item, rest: fill(item, values, rest, True),
                    fields=1,
                )
            else:
                builder.set_table_in_place(fill, values, levels - 1, False, fields=1)

        def recorded(values: Buffer, levels: int, *, in_vector: bool) -> TableBuilder:
            builder = TableBuilder(1)
            fill(builder, values, levels, in_vector)
            return builder

        for in_vector in (False, True):
            for levels, written_when_set in ((MAX_DEPTH - 1, False), (MAX_DEPTH, True)):
                with self.subTest(in_vector=in_vector, tables=levels):
                    values = bytearray(b"\x01")
                    inner = recorded(values, levels, in_vector=in_vector)
                    TableBuilder(1).set_table(inner)
                    values[0] = 2

                    expected = recorded(
                        b"\x01" if written_when_set else b"\x02",
                        levels,
                        in_vector=in_vector,
                    )
                    self.assertEqual(bytes(inner.bytes()), bytes(expected.bytes()))

    def test_a_failed_in_place_setter_leaves_the_depth_as_it_was(self) -> None:
        """A table or a vector's item recorded in place that nests a builder
        ``MAX_IN_PLACE_DEPTH`` deep, and then fails, as its fill raises,
        leaves a field unset, writes the builder, or makes the table too
        long, leaves the builder's depth as it was. So nesting the builder,
        which then holds an array, doesn't write it when it's set, and it's
        written with the array as it is when it's written."""
        layout = TableLayout(offset_type="uint16")

        def deep_builder() -> TableBuilder:
            # Recorded at level 2, it reaches the limit
            table = TableBuilder(1, layout)
            table.set_uint16(0)
            for _ in range(MAX_DEPTH - 3):
                parent = TableBuilder(1, layout)
                parent.set_table(table, 1)
                table = parent
            return table

        def fill(builder: TableBuilder, failure: str) -> None:
            builder.set_table(deep_builder(), 1)
            if failure == "unset":
                return

            builder.set_uint16(1)
            if failure == "raises":
                raise RuntimeError(failure)
            if failure == "written":
                builder.bytes()

        def padded(padding: int) -> TableBuilder:
            builder = TableBuilder(3, layout)
            builder.set_uint8_array(bytes(padding))
            return builder

        def record_table(builder: TableBuilder, failure: str) -> None:
            builder.set_table_in_place(fill, failure, fields=2)

        def record_vector(builder: TableBuilder, failure: str) -> None:
            builder.set_vector_in_place([failure], fill, fields=2)

        for record in (record_table, record_vector):
            for failure in ("raises", "unset", "written", "too long"):
                with self.subTest(setter=record.__name__, failure=failure):
                    # Leaves room for the fields set after it, but not for the
                    # recorded table, whose deep builder is 254 bytes long
                    padding = 65_400 if failure == "too long" else 0
                    builder = padded(padding)
                    with self.assertRaises((RuntimeError, ValueError)):
                        record(builder, failure)

                    values = bytearray(b"\x01")
                    builder.set_uint8_array(values)
                    builder.set_uint16(0)
                    TableBuilder(1, layout).set_table(builder)
                    values[0] = 2

                    expected = padded(padding)
                    expected.set_uint8_array(b"\x02")
                    expected.set_uint16(0)
                    self.assertEqual(bytes(builder.bytes()), bytes(expected.bytes()))

    def test_writes_at_the_limit_within_its_recursion(self) -> None:
        """Writing tables nested as deep as the limit takes at most three
        Python frames for each, which vectors of builders take, whose layout
        has a header or not, so that it writes within CPython's default
        recursion limit of 1,000 frames when it's called from 600 deep"""
        frames = 0
        frame = sys._getframe()
        while frame is not None:
            frames += 1
            frame = frame.f_back

        limit = sys.getrecursionlimit()
        for layout in (TableLayout.DEFAULT, TableLayout(sized=True)):
            with self.subTest(sized=layout.header_size() > 0):
                table = chain(nest_vector, layout, depth=MAX_DEPTH - 1)
                sys.setrecursionlimit(frames + 3 * MAX_DEPTH + 8)
                try:
                    written = bytes(table.bytes())
                finally:
                    sys.setrecursionlimit(limit)

                self.assertEqual(
                    written,
                    bytes(
                        chain(
                            nest_vector, layout, as_bytes=True, depth=MAX_DEPTH - 1
                        ).bytes()
                    ),
                )


if __name__ == "__main__":
    unittest.main()
