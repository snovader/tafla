"""Compares ``TableWriter.write_array_table()``, which writes a nested table of
fixed fields and then arrays of numbers in one call, with the setters that it
replaces, in the native and the pure-Python writer: the same bytes, or an
exception of the same class, and a ``BuildError`` of the same numbers."""

import tracemalloc
import unittest
from array import array
from collections.abc import Callable
from types import ModuleType
from typing import Any, cast

from hypothesis import given, settings
from hypothesis.strategies import (
    DataObject,
    booleans,
    data,
    integers,
    just,
    lists,
    one_of,
    sampled_from,
    tuples,
)

import tafla
from tafla import BuildError, fixed_fields, layout, table_writer
from tests.byte_order import big_endian_host
from tests.test_implementations import (
    ELEMENTS,
    FLOAT_VALUES,
    INTEGER_VALUES,
    TABLE_OFFSET_TYPES,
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
    write: Callable[[Any], None], module: Any, held: bool, **options: Any
) -> Any:
    """Returns the bytes of a parent whose second field ``write`` writes, and
    whose setters follow it, or the class of the error that it raises, with a
    ``BuildError``'s numbers"""
    writer = module.TableWriter(
        2, module.TableLayout(offset_type=options["offset_type"])
    )
    try:
        writer.set_struct(0, bytes(options["before"]))
        writer.set_table(1, 8)
        # A view that's held keeps the writer from growing its bytes
        view = writer.bytes() if held else None
        write(writer)
        del view
        # A setter that follows counts from the parent again
        writer.set_struct(1, b"x")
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
) -> None:
    """Writes the table with the calls that ``write_array_table()`` replaces"""
    parent = writer.start_table(len(prefix) + len(codes))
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
    writer.end_table(parent)


class ArrayTables(unittest.TestCase):
    @settings(max_examples=500)
    @given(data())
    def test_writes_what_the_setters_write(self, drawn: DataObject) -> None:
        draw = drawn.draw
        offset_type = draw(sampled_from(TABLE_OFFSET_TYPES))
        prefix = draw(lists(sampled_from([*SETTERS, "?", "3s", "pair"]), max_size=4))
        codes = draw(lists(sampled_from([*SETTERS]), min_size=1, max_size=4))
        before = draw(sampled_from([0, 1, 5, 200]))
        held = draw(integers(0, 9)) == 0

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

        outcomes: list[Any] = []
        for module in IMPLEMENTATIONS:
            pair = module.FixedFields(2, "f", "B")
            fields = module.FixedFields(
                len(prefix) + len(codes),
                *(pair if format == "pair" else format for format in prefix),
                arrays="".join(codes),
            )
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
                    outcome(write, module, held, offset_type=offset_type, before=before)
                )

        self.assertEqual(outcomes, outcomes[:1] * len(outcomes))

    def test_swaps_each_elements_bytes_on_big_endian_hosts(self) -> None:
        prefix, codes, values = ["B"], [*SETTERS], [7]
        for arrays in (
            [array("H" if code == "e" else code, [1, 2, 3]) for code in codes],
            [[1, 2, 3] for _ in codes],
        ):
            fields = tafla.FixedFields(1 + len(codes), *prefix, arrays="".join(codes))
            with self.subTest(arrays=arrays), big_endian_host():
                written = [
                    outcome(write, tafla, False, offset_type="uint32", before=5)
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
                        offset_type="uint32",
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
