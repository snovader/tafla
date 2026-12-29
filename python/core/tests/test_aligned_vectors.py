"""Vectors of tables whose items are aligned, as ``SPEC.md``'s Alignment of
nested tables describes them: each item starts at a multiple of the vector's
alignment from the start of the table that holds it, after zeros before the
vector's count and after every item but the last. The tables are built from
descriptions in the shape of the conformance suite's, with ``TableBuilder``'s
``set_vector(items, alignment=...)`` and with ``TableWriter``'s
``set_vector_aligned()`` and ``set_item_end_aligned()``."""

import unittest
from collections.abc import Callable
from typing import Any, cast

from hypothesis import given
from hypothesis.strategies import integers

from tafla import BuildError, BuildErrorKind, TableBuilder, TableLayout, TableWriter
from tests.descriptions import aligned_vector_field_lists, tables
from tests.tables import (
    LONGEST,
    Alignment,
    Description,
    OffsetType,
    build_table,
    comparable_table,
    nested_in_place,
    offset_size_of,
    read_table,
    write_table,
)
from tests.test_properties import placements_of, vector_items

NARROW_OFFSET_TYPES: tuple[OffsetType, ...] = ("uint8", "uint16")

# Tables with a vector that has an alignment among their own fields, and
# tables nested a level below its items
ALIGNED_TABLES = tables(field_lists=aligned_vector_field_lists)


def with_vector_alignments(
    table: Description, change: Callable[[Description], Description]
) -> Description:
    """The table with ``change`` applied to every vector of tables in it, at
    any depth"""

    def changed(field: Description) -> Description:
        if field["type"] == "table":
            return {**field, "table": with_vector_alignments(field["table"], change)}
        if field["type"] == "vector":
            items = [
                {**item, "table": with_vector_alignments(item["table"], change)}
                for item in field["items"]
            ]
            return change({**field, "items": items})
        return field

    return {**table, "fields": [changed(field) for field in table["fields"]]}


def without_alignment(vector: Description) -> Description:
    return {key: value for key, value in vector.items() if key != "alignment"}


def outcome(write: Callable[[Description], Any], table: Description) -> object:
    """The bytes that a write of the table returns, or what a ``BuildError``
    says of the table that it's too long for"""
    try:
        return bytes(write(table))
    except BuildError as error:
        return error.kind, error.length, error.offset_type


def build_bytes(table: Description) -> memoryview[int]:
    return build_table(table).bytes()


class TestRoundTrip(unittest.TestCase):
    @given(ALIGNED_TABLES, integers(0, 7))
    def test_a_table_with_aligned_vectors_reads_back_the_values_it_was_built_with(
        self, table: Description, misalignment: int
    ) -> None:
        backing = bytearray(misalignment) + build_table(table).bytes()

        read = read_table(memoryview(backing)[misalignment:], table)

        self.assertEqual(comparable_table(read), comparable_table(table))

    @given(ALIGNED_TABLES)
    def test_table_builder_and_table_writer_write_the_same_bytes_which_read_back(
        self, table: Description
    ) -> None:
        """A ``TableWriter`` writes nested tables in place, without headers"""
        table = nested_in_place(table)
        built = bytes(build_table(table).bytes())

        self.assertEqual(bytes(write_table(table)), built)
        self.assertEqual(
            comparable_table(read_table(built, table)), comparable_table(table)
        )

    @given(ALIGNED_TABLES)
    def test_every_item_starts_at_a_multiple_of_the_alignment_and_only_the_last_has_no_padding(
        self, table: Description
    ) -> None:
        """An item is the bytes of its table built alone, and then, but for
        the last, the fewest zeros that end it at a multiple of the alignment
        from the start of the table that holds the vector"""
        data = build_table(table).bytes()
        aligned = [
            placement
            for placement in placements_of(data, table)
            if placement.field["type"] == "vector" and "alignment" in placement.field
        ]
        self.assertTrue(aligned)

        for placement in aligned:
            alignment = placement.field["alignment"]
            descriptions = placement.field["items"]
            items = vector_items(placement)
            self.assertEqual(len(items), len(descriptions))

            # Where the first item starts, from the table's start: after the
            # vector's count and ends
            start = (
                placement.position
                - placement.table
                + (len(items) + 1) * placement.offset_size
            )
            for index, (item, description) in enumerate(
                zip(items, descriptions, strict=True)
            ):
                self.assertEqual(start % alignment, 0)

                alone = bytes(build_table(description["table"]).bytes())
                last = index == len(items) - 1
                padding = 0 if last else -(start + len(alone)) % alignment
                self.assertEqual(bytes(item), alone + bytes(padding))

                start += len(item)

    @given(ALIGNED_TABLES)
    def test_an_alignment_of_1_writes_the_bytes_of_a_vector_without_one(
        self, table: Description
    ) -> None:
        aligned_to_1 = with_vector_alignments(
            nested_in_place(table), lambda vector: {**vector, "alignment": 1}
        )
        unaligned = with_vector_alignments(aligned_to_1, without_alignment)
        expected = bytes(build_table(unaligned).bytes())

        self.assertEqual(bytes(build_table(aligned_to_1).bytes()), expected)
        self.assertEqual(bytes(write_table(aligned_to_1)), expected)
        self.assertEqual(bytes(write_table(unaligned)), expected)


def _layout(offset_type: OffsetType) -> Description:
    return {"sized": False, "versioned": False, "offsetType": offset_type}


def _struct(byte: int, length: int) -> Description:
    """A struct of ``length`` bytes of ``byte``"""
    return {"type": "struct", "fields": [{"type": "uint8", "value": byte}] * length}


def _item(offset_type: OffsetType, byte: int, length: int) -> Description:
    """A table of ``offset_type`` and ``length`` bytes, from its builder: an
    offset, and a struct of the rest, of ``byte``"""
    fields = [_struct(byte, length - offset_size_of(offset_type))]
    return {
        "from": "builder",
        "table": {"layout": _layout(offset_type), "fields": fields},
    }


def _vector(items: list[Description], alignment: Alignment | None) -> Description:
    vector: Description = {"type": "vector", "items": items}
    if alignment is not None:
        vector["alignment"] = alignment

    return vector


def _parent(offset_type: OffsetType, filler: int, vector: Description) -> Description:
    """A table of ``offset_type`` whose fields are a struct of ``filler``
    bytes of 7 and then ``vector``"""
    return {"layout": _layout(offset_type), "fields": [_struct(7, filler), vector]}


# A table of uint8 offsets: its two offsets, a byte of 7, and a vector of
# tables of 2, 3 and 2 bytes, at each alignment. The vector's count and
# three ends take four bytes, so one byte of padding before the count starts
# the first item at 8 for every alignment but 1.
_ITEMS = [_item("uint8", 0xAA, 2), _item("uint8", 0xBB, 3), _item("uint8", 0xCC, 2)]
_ALIGNED_BYTES: dict[Alignment, str] = {
    1: "02 03 07 03 06 09 0b 01 aa 01 bb bb 01 cc",
    2: "02 04 07 00 03 06 0a 0c 01 aa 01 bb bb 00 01 cc",
    4: "02 04 07 00 03 08 0c 0e 01 aa 00 00 01 bb bb 00 01 cc",
    8: "02 04 07 00 03 0c 14 16 01 aa 00 00 00 00 00 00 01 bb bb 00 00 00 00 00 01 cc",
}


class TestBytes(unittest.TestCase):
    def test_pads_before_the_count_and_after_every_item_but_the_last_for_each_alignment(
        self,
    ) -> None:
        for alignment, expected in _ALIGNED_BYTES.items():
            table = _parent("uint8", 1, _vector(_ITEMS, alignment))
            with self.subTest(alignment=alignment):
                self.assertEqual(build_bytes(table).hex(" "), expected)
                self.assertEqual(write_table(table).hex(" "), expected)
                self.assertEqual(read_table(bytes.fromhex(expected), table), table)

    def test_writes_no_padding_for_an_empty_vector(self) -> None:
        for alignment in (2, 4, 8):
            aligned = _parent("uint8", 1, _vector([], cast(Alignment, alignment)))
            with self.subTest(alignment=alignment):
                # The vector's count follows the byte of 7 at once
                self.assertEqual(build_bytes(aligned).hex(" "), "02 03 07 00")
                self.assertEqual(write_table(aligned).hex(" "), "02 03 07 00")

    def test_set_table_aligns_a_builder_that_holds_an_aligned_vector_even_an_empty_one(
        self,
    ) -> None:
        for alignment in (2, 4, 8):
            for items in ([], [TableBuilder(0)]):
                with self.subTest(alignment=alignment, items=len(items)):
                    nested = TableBuilder(1)
                    nested.set_vector(items, alignment=cast(Alignment, alignment))
                    parent = TableBuilder(2)
                    parent.set_uint8(7)
                    parent.set_table(nested)

                    reader = parent.finalize()
                    # The two offsets and the byte of 7 end at 9
                    self.assertEqual(reader.root_offset(1), 9 + -9 % alignment)

    def test_sets_an_aligned_vector_in_a_table_recorded_in_place_as_in_its_own_builder(
        self,
    ) -> None:
        def items() -> list[TableBuilder]:
            tables = []
            for values in ([1.5], [], [2.5, -0.0]):
                table = TableBuilder(2)
                table.set_float64_array(values)
                table.set_uint8(len(values))
                tables.append(table)
            return tables

        def fill(builder: TableBuilder) -> None:
            builder.set_uint8(3)
            builder.set_vector(items(), alignment=8)

        nested = TableBuilder(2)
        fill(nested)
        from_builder = TableBuilder(2)
        from_builder.set_uint8(7)
        from_builder.set_table(nested)

        in_place = TableBuilder(2)
        in_place.set_uint8(7)
        in_place.set_table_in_place(fill, fields=2)

        self.assertEqual(bytes(in_place.bytes()), bytes(from_builder.bytes()))
        # The nested table is aligned to its items' 8, after the two offsets
        # and the byte of 7
        self.assertEqual(in_place.finalize().root_offset(1), 16)

    def test_writes_items_from_bytes_and_from_builders_written_already_as_their_bytes(
        self,
    ) -> None:
        def item(byte: int) -> TableBuilder:
            table = TableBuilder(1, TableLayout(offset_type="uint8"))
            table.set_struct(bytes([byte]) * 2)
            return table

        def build(items: list[Any]) -> bytes:
            builder = TableBuilder(2, TableLayout(offset_type="uint8"))
            builder.set_uint8(7)
            builder.set_vector(items, alignment=4)
            return bytes(builder.bytes())

        written = item(0xBB)
        written.finalize()
        sized = TableBuilder(0, TableLayout(sized=True, offset_type="uint8"))

        self.assertEqual(
            build([item(0xAA), written, bytearray(b"\x01\xcc\xcc"), sized]).hex(" "),
            # No padding before the count, since it and the four ends end
            # at 8, and a byte after each item of three bytes but the last
            "02 03 07 04 09 0d 11 12 01 aa aa 00 01 bb bb 00 01 cc cc 00 01",
        )

    def test_writes_a_builder_that_would_nest_too_deep_as_its_bytes(self) -> None:
        def chain(depth: int) -> TableBuilder:
            table = TableBuilder(1)
            table.set_float64_array([depth])
            for _ in range(depth - 1):
                parent = TableBuilder(1)
                parent.set_table(table)
                table = parent
            return table

        depth = TableBuilder.MAX_IN_PLACE_DEPTH
        from_builders = TableBuilder(2)
        from_builders.set_uint8(7)
        from_builders.set_vector([chain(depth), chain(depth)], alignment=8)

        from_bytes = TableBuilder(2)
        from_bytes.set_uint8(7)
        from_bytes.set_vector(
            [bytes(chain(depth).bytes()), bytes(chain(depth).bytes())], alignment=8
        )

        self.assertEqual(bytes(from_builders.bytes()), bytes(from_bytes.bytes()))


class TestLimits(unittest.TestCase):
    def test_padding_alone_makes_a_parent_too_long_where_the_same_items_unpadded_fit(
        self,
    ) -> None:
        for offset_type in NARROW_OFFSET_TYPES:
            longest = LONGEST[offset_type]
            size = offset_size_of(offset_type)
            # Two offsets and a byte, then the vector's count and two ends,
            # an item of 9 bytes, and one that ends the table at its limit
            before = 5 * size + 1
            items = [
                _item(offset_type, 0xAA, 9),
                _item(offset_type, 0xBB, longest - before - 9),
            ]

            for alignment in (None, 1):
                table = _parent(offset_type, 1, _vector(items, alignment))
                with self.subTest(offset_type=offset_type, alignment=alignment):
                    built = bytes(build_bytes(table))
                    self.assertEqual(len(built), longest)
                    self.assertEqual(bytes(write_table(table)), built)

            for alignment in (2, 4, 8):
                table = _parent(
                    offset_type, 1, _vector(items, cast(Alignment, alignment))
                )
                first = before + -before % alignment
                padded = first + 9 + -(first + 9) % alignment + longest - before - 9
                self.assertGreater(padded, longest)

                with self.subTest(offset_type=offset_type, alignment=alignment):
                    expected = (BuildErrorKind.TOO_LONG, padded, offset_type)
                    self.assertEqual(outcome(build_bytes, table), expected)
                    self.assertEqual(outcome(write_table, table), expected)

    def test_a_builder_that_rejects_an_aligned_vector_stays_as_it_was(self) -> None:
        builder = TableBuilder(2, TableLayout(offset_type="uint8"))
        builder.set_uint8(7)
        # Two offsets, the byte, a count and two ends, and 249 bytes of items
        items = [bytes(9), bytes(240)]

        with self.assertRaises(BuildError) as raised:
            builder.set_vector(items, alignment=8)
        self.assertEqual(raised.exception.kind, BuildErrorKind.TOO_LONG)
        self.assertEqual(raised.exception.length, 8 + 16 + 240)

        builder.set_vector(items)
        self.assertEqual(len(builder.bytes()), 255)

    def test_an_item_at_its_own_offset_types_limit_isnt_charged_for_the_padding_after_it(
        self,
    ) -> None:
        """The zeros that pad the next item count in the item's end, and so
        in the length of the table that holds the vector, of a wider offset
        type, and not in the item's own"""
        for offset_type, wider in (
            ("uint8", "uint16"),
            ("uint8", "uint32"),
            ("uint16", "uint32"),
        ):
            longest = LONGEST[offset_type]
            for alignment in (2, 4, 8):
                with self.subTest(offset_type=offset_type, alignment=alignment):
                    items = [
                        _item(offset_type, 0xAA, longest),
                        _item(offset_type, 0xBB, 3),
                    ]
                    table = _parent(
                        wider, 1, _vector(items, cast(Alignment, alignment))
                    )
                    built = bytes(build_bytes(table))
                    self.assertEqual(bytes(write_table(table)), built)
                    self.assertEqual(read_table(built, table), table)

                    # Padded: the limits are odd
                    size = offset_size_of(wider)
                    first = 5 * size + 1
                    first += -first % alignment
                    after = first + longest
                    self.assertEqual(len(built), after + -after % alignment + 3)
                    self.assertGreater(-after % alignment, 0)

                    items[0] = _item(offset_type, 0xAA, longest + 1)
                    expected = (BuildErrorKind.TOO_LONG, longest + 1, offset_type)
                    self.assertEqual(outcome(build_bytes, table), expected)
                    self.assertEqual(outcome(write_table, table), expected)


class TestErrors(unittest.TestCase):
    def test_rejects_an_alignment_other_than_1_2_4_or_8(self) -> None:
        for alignment in [0, 3, 16, 5]:
            with self.subTest(alignment=alignment):
                writer = TableWriter(2)
                with self.assertRaises(ValueError):
                    writer.set_vector_aligned(0, 2, cast(Any, alignment))
                # Nothing was written: the vector follows the two offsets
                vector = writer.set_vector_aligned(0, 2, 1)
                self.assertEqual(vector, 8)
                with self.assertRaises(ValueError):
                    writer.set_item_end_aligned(vector, 0, 2, cast(Any, alignment))

        # The builder's alignment is the caller's own, of any type
        for alignment in [0, 3, 16, 5, -8, True, 1.0, 1 + 0j, 2.0, "8", None]:
            with self.subTest(alignment=alignment):
                builder = TableBuilder(1)
                with self.assertRaises(ValueError):
                    builder.set_vector([b""], alignment=cast(Any, alignment))
                # The builder is as it was
                builder.set_vector([b""], alignment=8)
                self.assertEqual(len(builder.bytes()), 4 + 4 + 4 + 4)

    def test_rejects_a_builder_with_fields_left_to_set_and_stays_as_it_was(
        self,
    ) -> None:
        builder = TableBuilder(1)

        with self.assertRaises(BuildError) as raised:
            builder.set_vector([TableBuilder(0), TableBuilder(1)], alignment=4)
        self.assertEqual(raised.exception.kind, BuildErrorKind.INCOMPLETE)

        builder.set_vector([TableBuilder(0)], alignment=4)
        self.assertEqual(len(builder.bytes()), 4 + 4 + 4)


if __name__ == "__main__":
    unittest.main()
