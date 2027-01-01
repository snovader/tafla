"""Compares ``TableWriter.write_array_table()``, which writes a nested table of
fixed fields and then arrays of numbers in one call, with the setters that it
replaces, in the native and the pure-Python writer: the same bytes, or an
exception of the same class, and a ``BuildError`` of the same numbers. And
so ``write_array_table_with_offset_type()`` and
``write_table_with_offset_type()``, which write a table of an offset type of
its own in one call, with the calls that they replace, between
``start_table_with_offset_type()`` and ``end_table_with_offset_type()``."""

import tracemalloc
import unittest
from array import array
from collections.abc import Callable
from types import ModuleType
from typing import Any, cast

from hypothesis import given, settings
from hypothesis.strategies import (
    DataObject,
    DrawFn,
    booleans,
    composite,
    data,
    integers,
    just,
    lists,
    one_of,
    sampled_from,
    tuples,
)

import tafla
from tafla import BuildError, BuildErrorKind, fixed_fields, layout, table_writer
from tests.byte_order import big_endian_host
from tests.tables import LONGEST, OffsetType, offset_size_of
from tests.test_implementations import (
    ELEMENTS,
    FLOAT_VALUES,
    INTEGER_VALUES,
    TABLE_OFFSET_TYPES,
    layout_arguments,
    layout_from,
    sequences,
)

try:
    from tafla import _native
except ImportError:
    _native = None

SETTERS = {
    "b": "int8",
    "B": "uint8",
    "h": "int16",
    "H": "uint16",
    "i": "int32",
    "I": "uint32",
    "q": "int64",
    "Q": "uint64",
    "e": "float16",
    "f": "float32",
    "d": "float64",
}

BYTES = bytes(range(256)) * 4


class Pure:
    TableWriter = table_writer.TableWriter
    FixedFields = fixed_fields.FixedFields
    TableLayout = layout.TableLayout


IMPLEMENTATIONS: list[type[Pure] | ModuleType] = [Pure]
if _native is not None:
    IMPLEMENTATIONS.append(_native)


def draw_array(draw: Callable[[Any], Any], code: str) -> Callable[[], Any]:
    """Returns what creates an array's values, anew for each write, since a
    generator gives them once"""
    kind = draw(sampled_from(["buffer", "buffer", "view", "list", "ints", "iter"]))
    if kind in ("buffer", "view"):
        size = {"e": 2}.get(code) or array(code).itemsize
        count = draw(one_of(integers(0, 6), integers(0, 300)))
        start = draw(integers(0, 8))
        view = memoryview((BYTES * 3)[start * 8 : start * 8 + count * size])
        view = view.cast("B").cast(cast(Any, code))
        if kind == "view" and draw(booleans()):
            view = view[:: draw(sampled_from([1, 2, -1]))]
        elif kind == "view":
            view = view.cast("B")
        return lambda: view

    values = draw(
        lists(integers(0, 100), max_size=80)
        if kind == "ints"
        else sequences(ELEMENTS, 4)
    )
    return (lambda: iter(values)) if kind == "iter" else (lambda: values)


def outcome(
    write: Callable[[Any], None],
    module: Any,
    held: bool,
    *,
    before: int,
    parent: dict[str, Any] | None = None,
) -> Any:
    """Writes a child between two fields of a parent. Returns the parent's
    bytes or the class of the error, with a ``BuildError``'s numbers."""
    root = module.TableLayout.DEFAULT if parent is None else layout_from(module, parent)
    writer = module.TableWriter(3, root)
    try:
        writer.set_struct(0, bytes(before))
        writer.set_table(1, 8)
        # A view that's held keeps the writer from growing its bytes
        view = writer.bytes() if held else None
        write(writer)
        del view
        # The third offset must follow the parent's header and first two offsets.
        writer.set_uint8(2, 42)
        return bytes(writer.bytes())
    except BuildError as error:
        return error.kind, error.length, error.offset_type
    except (BufferError, OverflowError, TypeError, ValueError) as error:
        return type(error)


def write_each(
    writer: Any,
    prefix: list[str],
    codes: list[str],
    values: list[Any],
    arrays: list[Any],
    offset_type: OffsetType | None = None,
) -> None:
    """Writes the table with the calls that ``write_array_table()`` replaces,
    or with those that ``write_array_table_with_offset_type()`` replaces,
    for a table of ``offset_type``"""
    fields = len(prefix) + len(codes)
    if offset_type is None:
        parent = writer.start_table(fields)
    else:
        parent = writer.start_table_with_offset_type(fields, offset_type)
    left = iter(values)
    for index, format in enumerate(prefix):
        if format == "3s":
            writer.set_struct(index, next(left))
        elif format == "?":
            writer.set_uint8(index, 1 if next(left) else 0)
        elif format == "pair":
            writer.set_table(index, 1)
            nested = writer.start_table(2)
            writer.set_float32(0, next(left))
            writer.set_uint8(1, next(left))
            writer.end_table(nested)
        else:
            getattr(writer, f"set_{SETTERS[format]}")(index, next(left))
    for index, (code, array_values) in enumerate(
        zip(codes, arrays, strict=True), len(prefix)
    ):
        getattr(writer, f"set_{SETTERS[code]}_array")(index, array_values)
    if offset_type is None:
        writer.end_table(parent)
    else:
        writer.end_table_with_offset_type(parent)


def table_length(
    module: Any, offset_type: OffsetType, write: Callable[[Any, int], None], length: int
) -> object:
    """The byte length of the table that ``write`` writes from ``length``, as
    the only field of a table of ``offset_type``, or what a ``BuildError``
    says of the table that's too long"""
    writer = module.TableWriter(1, module.TableLayout(offset_type=offset_type))
    writer.set_table(0, 1)
    start = len(writer.bytes())
    try:
        write(writer, length)
        return len(writer.bytes()) - start
    except BuildError as error:
        return error.kind, error.length, error.offset_type


@composite
def array_tables(
    draw: DrawFn,
) -> tuple[list[str], list[str], list[Any], list[Callable[[], Any]]]:
    """A table's fixed fields, by their formats, the type codes of its
    arrays, the fixed fields' values, and what creates each array's"""
    prefix = draw(lists(sampled_from([*SETTERS, "?", "3s", "pair"]), max_size=4))
    codes = draw(lists(sampled_from([*SETTERS]), min_size=1, max_size=4))

    values: list[Any] = []
    for format in prefix:
        if format == "3s":
            values.append(b"abc")
        elif format == "?":
            values.append(draw(booleans()))
        elif format == "pair":
            values.extend(draw(tuples(FLOAT_VALUES, integers(-2, 255))))
        else:
            sound = just(1) if draw(integers(0, 4)) else INTEGER_VALUES
            values.append(draw(FLOAT_VALUES if format in "efd" else sound))
    arrays = [draw_array(draw, code) for code in codes]

    return prefix, codes, values, arrays


def fields_of(
    module: Any, prefix: list[str], codes: list[str], offset_type: OffsetType | None
) -> Any:
    """The ``FixedFields`` of a table, with the layout of ``offset_type``
    when the table has an offset type of its own"""
    pair = module.FixedFields(2, "f", "B")
    table_layout = (
        None if offset_type is None else module.TableLayout(offset_type=offset_type)
    )
    return module.FixedFields(
        len(prefix) + len(codes),
        *(pair if format == "pair" else format for format in prefix),
        arrays="".join(codes),
        layout=table_layout,
    )


class ArrayTables(unittest.TestCase):
    @settings(max_examples=500)
    @given(data())
    def test_writes_what_the_setters_write(self, drawn: DataObject) -> None:
        draw = drawn.draw
        root = draw(layout_arguments())
        prefix, codes, values, arrays = draw(array_tables())
        before = draw(sampled_from([0, 1, 5, 200]))
        held = draw(integers(0, 9)) == 0

        outcomes: list[Any] = []
        for module in IMPLEMENTATIONS:
            fields = fields_of(module, prefix, codes, None)
            writes: list[Callable[[Any], None]] = [
                lambda writer, fields=fields: writer.write_array_table(
                    fields, (*values, *(create() for create in arrays))
                ),
                lambda writer: write_each(
                    writer, prefix, codes, values, [create() for create in arrays]
                ),
            ]
            for write in writes:
                outcomes.append(
                    outcome(write, module, held, parent=root, before=before)
                )

        self.assertEqual(outcomes, outcomes[:1] * len(outcomes))

    @settings(max_examples=500)
    @given(data())
    def test_writes_a_table_of_its_own_offset_type_as_the_calls_that_take_it_write_it(
        self, drawn: DataObject
    ) -> None:
        """Parents with and without a size or version can have a different
        offset type than the nested table. Arrays of up to 300 elements
        pass what uint8 offsets address."""
        draw = drawn.draw
        root = draw(layout_arguments())
        own = draw(sampled_from(TABLE_OFFSET_TYPES))
        prefix, codes, values, arrays = draw(array_tables())
        before = draw(sampled_from([0, 1, 5, 200]))

        outcomes: list[Any] = []
        for module in IMPLEMENTATIONS:
            fields = fields_of(module, prefix, codes, own)
            writes: list[Callable[[Any], None]] = [
                lambda writer, fields=fields: writer.write_array_table_with_offset_type(
                    fields, (*values, *(create() for create in arrays))
                ),
                lambda writer: write_each(
                    writer, prefix, codes, values, [create() for create in arrays], own
                ),
            ]
            for write in writes:
                outcomes.append(
                    outcome(write, module, False, parent=root, before=before)
                )

        self.assertEqual(outcomes, outcomes[:1] * len(outcomes))

    @settings(max_examples=500)
    @given(data())
    def test_writes_fixed_fields_of_their_own_offset_type_as_the_calls_that_take_it(
        self, drawn: DataObject
    ) -> None:
        """A table of fixed fields, and of those and a string, which passes
        what uint8 offsets address, and what uint16 offsets do"""
        draw = drawn.draw
        root = draw(layout_arguments())
        own = draw(sampled_from(TABLE_OFFSET_TYPES))
        formats = draw(lists(sampled_from([*SETTERS, "?", "3s", "pair"]), max_size=4))
        has_string = draw(booleans())
        before = draw(sampled_from([0, 1, 5, 200]))

        values: list[Any] = []
        for format in formats:
            if format == "3s":
                values.append(b"abc" if draw(booleans()) else memoryview(b"abc"))
            elif format == "?":
                values.append(draw(booleans()))
            elif format == "pair":
                values.extend(draw(tuples(FLOAT_VALUES, integers(-2, 255))))
            else:
                sound = just(1) if draw(integers(0, 4)) else INTEGER_VALUES
                values.append(draw(FLOAT_VALUES if format in "efd" else sound))
        string = ""
        if has_string:
            length = draw(
                one_of(integers(0, 6), integers(200, 300), integers(65_400, 65_600))
            )
            string = draw(sampled_from(["a", "é", "\ud800"])) * length
        count = len(formats) + has_string

        def fixed_fields_of(module: Any) -> Any:
            pair = module.FixedFields(2, "f", "B")
            return module.FixedFields(
                count,
                *(pair if format == "pair" else format for format in formats),
                string=has_string,
                layout=module.TableLayout(offset_type=own),
            )

        def set_fields(writer: Any, fields: Any) -> None:
            parent = writer.start_table_with_offset_type(count, own)
            writer.set_fields(fields, tuple(values), string)
            writer.end_table_with_offset_type(parent)

        def set_each(writer: Any) -> None:
            parent = writer.start_table_with_offset_type(count, own)
            left = iter(values)
            for index, format in enumerate(formats):
                if format == "3s":
                    writer.set_struct(index, next(left))
                elif format == "?":
                    writer.set_uint8(index, 1 if next(left) else 0)
                elif format == "pair":
                    writer.set_table(index, 1)
                    nested = writer.start_table(2)
                    writer.set_float32(0, next(left))
                    writer.set_uint8(1, next(left))
                    writer.end_table(nested)
                else:
                    getattr(writer, f"set_{SETTERS[format]}")(index, next(left))
            if has_string:
                writer.set_string(len(formats), string)
            writer.end_table_with_offset_type(parent)

        outcomes: list[Any] = []
        for module in IMPLEMENTATIONS:
            fields = fixed_fields_of(module)
            writes: list[Callable[[Any], None]] = [
                lambda writer, fields=fields: writer.write_table_with_offset_type(
                    fields, tuple(values), string
                ),
                lambda writer, fields=fields: set_fields(writer, fields),
                set_each,
            ]
            for write in writes:
                outcomes.append(
                    outcome(write, module, False, parent=root, before=before)
                )

        self.assertEqual(outcomes, outcomes[:1] * len(outcomes))

    def test_writes_a_field_after_a_narrow_table_in_a_sized_message(self) -> None:
        # The length and the two offsets are uint32s. Only the child's
        # offset and array count are uint8s.
        expected = bytes.fromhex("10000000 0c000000 0f000000 01 01 58 2a")
        for module in IMPLEMENTATIONS:
            with self.subTest(module=module.__name__):
                writer = module.TableWriter(2, module.TableLayout(sized=True))
                fields = fields_of(module, [], ["B"], "uint8")
                writer.set_table(0, 1)
                writer.write_array_table_with_offset_type(fields, (b"X",))
                writer.set_uint8(1, 42)
                self.assertEqual(bytes(writer.bytes()), expected)

    def test_writes_a_table_of_the_most_bytes_that_its_offset_type_addresses(
        self,
    ) -> None:
        """A table of an array of bytes is its offset, the array's count and
        the bytes, and one of a uint8 and a string its two offsets, the
        uint8, the string's length and its bytes. One byte more is rejected,
        with the table's own length and offset type, whatever its parent's,
        and the longest is rejected by a parent that then can't hold it."""
        for module in IMPLEMENTATIONS:
            for own in ("uint8", "uint16"):
                size, longest = offset_size_of(own), LONGEST[own]
                own_layout = module.TableLayout(offset_type=own)
                arrays = module.FixedFields(1, arrays="B", layout=own_layout)
                strings = module.FixedFields(2, "B", string=True, layout=own_layout)

                def write_arrays(
                    writer: Any, length: int, arrays: Any = arrays
                ) -> None:
                    writer.write_array_table_with_offset_type(arrays, (bytes(length),))

                def write_string(
                    writer: Any, length: int, strings: Any = strings
                ) -> None:
                    writer.write_table_with_offset_type(strings, (7,), "a" * length)

                for parent in TABLE_OFFSET_TYPES:
                    for write, length in (
                        (write_arrays, longest - 2 * size),
                        (write_string, longest - 3 * size - 1),
                    ):
                        with self.subTest(
                            module=module.__name__,
                            own=own,
                            parent=parent,
                            write=write.__name__,
                        ):
                            slot = offset_size_of(parent)
                            written = table_length(module, parent, write, length)
                            if LONGEST[parent] > longest:
                                self.assertEqual(written, longest)
                            else:
                                # The parent's offset, and the table
                                self.assertEqual(
                                    written,
                                    (BuildErrorKind.TOO_LONG, slot + longest, parent),
                                )

                            too_long = table_length(module, parent, write, length + 1)
                            self.assertEqual(
                                too_long, (BuildErrorKind.TOO_LONG, longest + 1, own)
                            )

    def test_writes_empty_arrays_in_a_table_of_its_own_offset_type(self) -> None:
        for module in IMPLEMENTATIONS:
            for own in TABLE_OFFSET_TYPES:
                fields = fields_of(module, ["H"], ["H", "d"], own)
                with self.subTest(module=module.__name__, own=own):
                    written = [
                        outcome(write, module, False, before=5)
                        for write in (
                            lambda writer, fields=fields: (
                                writer.write_array_table_with_offset_type(
                                    fields, (7, [], [])
                                )
                            ),
                            lambda writer, own=own: write_each(
                                writer, ["H"], ["H", "d"], [7], [[], []], own
                            ),
                        )
                    ]
                    self.assertIs(type(written[0]), bytes)
                    self.assertEqual(*written)

    def test_rejects_the_fields_of_a_layout_with_a_header_with_type_error(self) -> None:
        """Only a message's layout has a header, and its fields' offsets
        count from it"""
        for module in IMPLEMENTATIONS:
            sized = module.TableLayout(sized=True, offset_type="uint8")
            with self.subTest(module=module.__name__):
                writer = module.TableWriter(1)
                with self.assertRaises(TypeError):
                    writer.write_array_table_with_offset_type(
                        module.FixedFields(1, arrays="B", layout=sized), (b"",)
                    )
                with self.assertRaises(TypeError):
                    writer.write_table_with_offset_type(
                        module.FixedFields(1, "B", layout=sized), (1,)
                    )

    def test_swaps_each_elements_bytes_on_big_endian_hosts(self) -> None:
        prefix, codes, values = ["B"], [*SETTERS], [7]
        for arrays in (
            [array("H" if code == "e" else code, [1, 2, 3]) for code in codes],
            [[1, 2, 3] for _ in codes],
        ):
            fields = tafla.FixedFields(1 + len(codes), *prefix, arrays="".join(codes))
            with self.subTest(arrays=arrays), big_endian_host():
                written = [
                    outcome(write, tafla, False, before=5)
                    for write in (
                        lambda writer, fields=fields, arrays=arrays: (
                            writer.write_array_table(fields, (*values, *arrays))
                        ),
                        lambda writer, arrays=arrays: write_each(
                            writer, prefix, codes, values, arrays
                        ),
                    )
                ]
                self.assertIs(type(written[0]), bytes)
                self.assertEqual(*written)

    def test_makes_room_for_a_buffers_items_rather_than_its_len(self) -> None:
        class Overstated:
            """A buffer of one int64 whose ``len()`` is 400 million"""

            def __buffer__(self, flags: int, /) -> memoryview:
                return memoryview(array("q", [7]))

            def __len__(self) -> int:
                return 400_000_000

        for module in IMPLEMENTATIONS:
            fields = module.FixedFields(1, arrays="q")
            with self.subTest(module=module.__name__):
                tracemalloc.start()
                try:
                    written = outcome(
                        lambda writer, fields=fields: writer.write_array_table(
                            fields, (Overstated(),)
                        ),
                        module,
                        False,
                        before=0,
                    )
                    _, peak = tracemalloc.get_traced_memory()
                finally:
                    tracemalloc.stop()

                self.assertIs(type(written), bytes)
                self.assertLess(peak, 1 << 20)

    def test_rejects_descriptions_that_it_cannot_write(self) -> None:
        for module in IMPLEMENTATIONS:
            Fields = module.FixedFields
            cases: list[tuple[tuple[Any, ...], dict[str, Any]]] = [
                ((3, "q"), {"arrays": "I"}),
                ((2, "q"), {"arrays": "?"}),
                ((3, "q"), {"arrays": "I", "string": True}),
            ]
            for arguments, keywords in cases:
                with self.assertRaises(ValueError):
                    Fields(*arguments, **keywords)


if __name__ == "__main__":
    unittest.main()
