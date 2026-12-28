"""Nested tables of another offset type than their parent's, as ``SPEC.md``'s
Reading nested tables describes them: each has its own limit, a vector item
is read up to its end, and a table field up to its parent's. The tables are
built from descriptions in the shape of the conformance suite's, with
``TableBuilder`` and with the ``TableWriter`` calls that take an offset type."""

import unittest
from collections.abc import Buffer, Callable
from typing import Any

from hypothesis import assume, given
from hypothesis.strategies import (
    DataObject,
    DrawFn,
    SearchStrategy,
    binary,
    composite,
    data,
    fixed_dictionaries,
    integers,
    just,
    lists,
    permutations,
    sampled_from,
)

from tafla import (
    BuildError,
    BuildErrorKind,
    DecodeError,
    FixedFields,
    TableBuilder,
    TableLayout,
    TableReader,
    TableWriter,
)
from tests.descriptions import (
    OFFSET_TYPES,
    SCALAR_FIELDS,
    SCALAR_VALUES,
    STRING_FIELDS,
)
from tests.tables import (
    LONGEST,
    Description,
    MismatchError,
    OffsetType,
    build_table,
    comparable_table,
    offset_size_of,
    read_table,
    write_table,
)
from tests.test_properties import placements_of, vector_items

NARROW_OFFSET_TYPES: tuple[OffsetType, ...] = ("uint8", "uint16")

# An array aligned to 8, of at most one element, so that tables of a few
# fields that nest two levels of others still fit uint8 offsets
_SHORT_ARRAY_FIELDS: SearchStrategy[Description] = fixed_dictionaries(
    {"type": just("float64[]"), "value": lists(SCALAR_VALUES["float64"], max_size=1)}
)

_SMALL_FIELDS: SearchStrategy[list[Description]] = lists(
    sampled_from([SCALAR_FIELDS, STRING_FIELDS, _SHORT_ARRAY_FIELDS]).flatmap(
        lambda kind: kind
    ),
    max_size=2,
)


def _layout(offset_type: OffsetType) -> Description:
    return {"sized": False, "versioned": False, "offsetType": offset_type}


def _nested(table: Description) -> Description:
    return {"from": "builder", "table": table}


@composite
def _tables_of_other_offset_types(
    draw: DrawFn, offset_types: list[OffsetType]
) -> Description:
    """A table of the first of ``offset_types``, without a header, that
    nests tables of the next one as a field and as a vector's items, which
    nest tables of the one after it in turn, among a few fields of its own"""
    own, *nested = offset_types
    fields = draw(_SMALL_FIELDS)
    if nested:
        tables = _tables_of_other_offset_types(nested)
        items = [_nested(table) for table in draw(lists(tables, max_size=2))]
        fields += [
            {"type": "table", **_nested(draw(tables))},
            {"type": "vector", "items": items},
        ]

    return {"layout": _layout(own), "fields": draw(permutations(fields))}


@composite
def mixed_offset_tables(draw: DrawFn) -> Description:
    """Tables that fit their offset types, each nesting tables of another
    than its own, in a field and in a vector, two levels deep: narrower and
    wider than their parents, in any order of the three, or of two that
    alternate"""
    first, second, third = draw(permutations(OFFSET_TYPES))
    offset_types = draw(sampled_from([[first, second, third], [first, second, first]]))
    table = draw(_tables_of_other_offset_types(offset_types))
    assume(fits(table))

    return table


def fits(table: Description) -> bool:
    try:
        build_table(table).bytes()
    except BuildError:
        return False
    return True


def build_bytes(table: Description) -> memoryview:
    return build_table(table).bytes()


def outcome(write: Callable[[Description], Any], table: Description) -> object:
    """The bytes that a write of the table returns, or what a ``BuildError``
    says of the table that it's too long for"""
    try:
        return bytes(write(table))
    except BuildError as error:
        return error.kind, error.length, error.offset_type


def read_outcome(data: Buffer, table: Description) -> object:
    """What reading a table of its own bytes gives: its description, with
    the values that were read, ``DecodeError``, or ``MismatchError`` for
    another shape than the description's. Anything else propagates."""
    try:
        return comparable_table(read_table(data, table))
    except DecodeError as error:
        return DecodeError, error.kind
    except MismatchError:
        return MismatchError


class TestRoundTrip(unittest.TestCase):
    def test_writes_a_field_after_a_vector_of_narrow_tables(self) -> None:
        writer = TableWriter(2, TableLayout(sized=True, version=2))
        fields = FixedFields(1, "1s", layout=TableLayout(offset_type="uint8"))
        writer.set_vector_tables(0, fields, [(memoryview(b"X"),)])
        writer.set_uint8(1, 42)

        # The header, field offsets, vector count and item end are uint32s.
        # Only the item's offset to its struct is a uint8.
        expected = bytes.fromhex(
            "1b000000 02000000 10000000 1a000000 01000000 0a000000 01 58 2a"
        )
        self.assertEqual(bytes(writer.bytes()), expected)

    @given(mixed_offset_tables())
    def test_table_builder_and_table_writer_write_the_same_bytes_which_read_back(
        self, table: Description
    ) -> None:
        built = bytes(build_table(table).bytes())

        self.assertEqual(bytes(write_table(table)), built)
        self.assertEqual(
            comparable_table(read_table(built, table)), comparable_table(table)
        )

    @given(mixed_offset_tables(), data())
    def test_an_item_of_another_offset_type_reads_the_same_whatever_follows_it(
        self, table: Description, data: DataObject
    ) -> None:
        """Bytes overwritten within an item, at any depth, read as values or
        raise ``DecodeError``, and as the same whatever the bytes after the
        item's end: every read of the item stays within it"""
        built = build_table(table).bytes()
        vectors = [
            placement
            for placement in placements_of(built, table)
            if placement.field["type"] == "vector" and placement.field["items"]
        ]
        assume(vectors)

        # An item's bytes, and its description, as its own reader reads them
        placement = data.draw(sampled_from(vectors), label="vector")
        index = data.draw(integers(0, len(placement.field["items"]) - 1), label="item")
        item = bytearray(vector_items(placement)[index])
        description = placement.field["items"][index]["table"]
        assume(item)

        at = data.draw(integers(0, len(item) - 1), label="at")
        overwrite = data.draw(binary(min_size=1, max_size=8), label="overwrite")
        item[at : at + len(overwrite)] = overwrite[: len(item) - at]

        # The item in a vector of a table of the vector's offset type, before
        # bytes that vary
        offset_type = _offset_type_of(placement.offset_size)
        after = data.draw(lists(binary(max_size=16), min_size=2, max_size=3))
        reads = [
            _read_only_item(offset_type, bytes(item), rest, description)
            for rest in after
        ]

        self.assertEqual(reads[1:], reads[:-1])
        self.assertEqual(reads[0], read_outcome(bytes(item), description))


def _offset_type_of(offset_size: int) -> OffsetType:
    return next(each for each in OFFSET_TYPES if offset_size_of(each) == offset_size)


def _read_only_item(
    offset_type: OffsetType, item: bytes, rest: bytes, description: Description
) -> object:
    """Reads ``item`` as the only item of a vector that's the first field of
    a table of ``offset_type``, written by hand, with ``rest`` after the
    item, through the bytes that ``get_vector_item()`` and
    ``get_vector_item_bytes()`` return for it"""
    size = offset_size_of(offset_type)
    slots = [size, 1, 2 * size + len(item)]
    head = b"".join(slot.to_bytes(size, "little") for slot in slots)
    assume(max(slots) <= LONGEST[offset_type])

    reader = TableReader(head + item + rest, TableLayout(offset_type=offset_type))
    vector = reader.root_offset(0)
    one = reader.get_vector_item(vector, reader.get_vector_length(vector), 0)
    (among_all,) = reader.get_vector_item_bytes(vector)
    assert bytes(one) == bytes(among_all) == item

    return read_outcome(one, description)


def _child(offset_type: OffsetType, length: int) -> Description:
    """A table of ``offset_type`` and ``length`` bytes: an offset, and a
    struct of the rest"""
    size = offset_size_of(offset_type)
    scalars = [{"type": "uint8", "value": 1}] * (length - size)
    fields = [{"type": "struct", "fields": scalars}]
    return _nested({"layout": _layout(offset_type), "fields": fields})


def _parent(offset_type: OffsetType, field: Description, filler: int) -> Description:
    """A table of ``offset_type`` whose fields are a struct of ``filler``
    bytes and then ``field``"""
    scalars = [{"type": "uint8", "value": 2}] * filler
    fields = [{"type": "struct", "fields": scalars}, field]
    return {"layout": _layout(offset_type), "fields": fields}


class TestLimits(unittest.TestCase):
    def test_a_nested_table_of_the_most_bytes_that_its_offset_type_addresses_is_written(
        self,
    ) -> None:
        for offset_type in NARROW_OFFSET_TYPES:
            longest = LONGEST[offset_type]
            child = _child(offset_type, longest)
            for field in (
                {"type": "table", "alignment": 1, **child},
                {"type": "vector", "items": [child, child]},
            ):
                table = _parent("uint32", field, 3)
                with self.subTest(offset_type=offset_type, field=field["type"]):
                    built = bytes(build_table(table).bytes())
                    self.assertEqual(bytes(write_table(table)), built)
                    self.assertEqual(read_table(built, table), table)

    def test_a_nested_table_one_byte_too_long_for_its_offset_type_is_rejected(
        self,
    ) -> None:
        for offset_type in NARROW_OFFSET_TYPES:
            too_long = LONGEST[offset_type] + 1
            child = _child(offset_type, too_long)
            expected = (BuildErrorKind.TOO_LONG, too_long, offset_type)
            for field in (
                {"type": "table", "alignment": 1, **child},
                {"type": "vector", "items": [_child(offset_type, 1), child]},
            ):
                table = _parent("uint32", field, 3)
                with self.subTest(offset_type=offset_type, field=field["type"]):
                    # The writer's error counts the table from its own start,
                    # as its builder's does, rather than from the message's
                    self.assertEqual(outcome(write_table, table), expected)
                    self.assertEqual(outcome(build_bytes, table), expected)

    def test_a_nested_table_that_fits_is_rejected_where_its_parent_then_doesnt(
        self,
    ) -> None:
        """A child of a wider offset type, which fits it, in a parent that
        ends at its limit with it, and passes it with one byte more"""
        for offset_type, wider in (("uint8", "uint16"), ("uint16", "uint32")):
            longest = LONGEST[offset_type]
            size = offset_size_of(offset_type)
            # Two offsets and a struct of three bytes before the child, and
            # for a vector its count and end
            for kind, before in (("table", 2 * size + 3), ("vector", 4 * size + 3)):
                for extra in (0, 1):
                    child = _child(wider, longest - before + extra)
                    field = (
                        {"type": "table", "alignment": 1, **child}
                        if kind == "table"
                        else {"type": "vector", "items": [child]}
                    )
                    table = _parent(offset_type, field, 3)
                    with self.subTest(offset_type=offset_type, kind=kind, extra=extra):
                        written = outcome(write_table, table)
                        built = outcome(build_bytes, table)
                        self.assertEqual(written, built)
                        if extra:
                            self.assertEqual(
                                written,
                                (BuildErrorKind.TOO_LONG, longest + 1, offset_type),
                            )
                        else:
                            assert isinstance(written, bytes)
                            self.assertEqual(len(written), longest)

    @given(mixed_offset_tables(), integers(0, 300), data())
    def test_table_writer_rejects_what_table_builder_rejects_as_too_long(
        self, table: Description, length: int, data: DataObject
    ) -> None:
        """A table that grows by a string, at any depth, is written by both
        or by neither"""
        grown = _with_string(table, length, data)

        written = outcome(write_table, grown)
        built = outcome(build_bytes, grown)
        self.assertEqual(isinstance(written, bytes), isinstance(built, bytes))
        if isinstance(written, bytes):
            self.assertEqual(written, built)


def _with_string(table: Description, length: int, data: DataObject) -> Description:
    """The table with a string of ``length`` bytes after its fields, or after
    those of a table nested in it, at a depth that's drawn"""
    nested = [
        index for index, field in enumerate(table["fields"]) if field["type"] == "table"
    ]
    if nested and data.draw(sampled_from([True, False]), label="deeper"):
        index = nested[0]
        field = table["fields"][index]
        grown = {**field, "table": _with_string(field["table"], length, data)}
        fields = [*table["fields"][:index], grown, *table["fields"][index + 1 :]]
        return {**table, "fields": fields}

    string = {"type": "string", "value": "a" * length}
    return {**table, "fields": [*table["fields"], string]}


class TestWriterErrors(unittest.TestCase):
    def test_a_count_that_doesnt_fit_reports_the_nested_tables_length(self) -> None:
        """Regression: the error held the message's length, 275 here, with
        the nested table's offset type"""
        writer = TableWriter(2)
        writer.set_struct(0, bytes(9))
        writer.set_table(1, 1)
        writer.start_table_with_offset_type(1, "uint8")

        with self.assertRaises(BuildError) as raised:
            writer.set_string(0, "a" * 256)

        # The table's offset, the string's length, and the string
        error = raised.exception
        self.assertEqual(
            (error.kind, error.length, error.offset_type, error.index),
            (BuildErrorKind.TOO_LONG, 1 + 1 + 256, "uint8", None),
        )

    def test_a_last_field_that_passes_the_limit_raises_when_the_table_ends(
        self,
    ) -> None:
        """Its offset fits, so its setter writes it: the writer has no sizer"""
        for length, fits in ((254, True), (255, False)):
            writer = TableWriter(1, TableLayout(offset_type="uint16"))
            writer.set_table(0, 1)
            parent = writer.start_table_with_offset_type(1, "uint8")
            writer.set_struct(0, bytes(length))

            with self.subTest(length=length):
                if fits:
                    writer.end_table_with_offset_type(parent)
                    self.assertEqual(len(writer.bytes()), 2 + 1 + length)
                    continue

                with self.assertRaises(BuildError) as raised:
                    writer.end_table_with_offset_type(parent)
                error = raised.exception
                self.assertEqual((error.length, error.offset_type), (256, "uint8"))

    def test_the_parents_errors_count_from_its_own_start_again(self) -> None:
        writer = TableWriter(2, TableLayout(offset_type="uint8"))
        writer.set_table(0, 1)
        parent = writer.start_table_with_offset_type(1, "uint16")
        writer.set_struct(0, bytes(300))
        writer.end_table_with_offset_type(parent)

        with self.assertRaises(BuildError) as raised:
            writer.set_uint8(1, 1)
        error = raised.exception
        self.assertEqual((error.length, error.offset_type), (2 + 302, "uint8"))

    def test_rejects_what_isnt_an_offset_type_as_a_layout_does(self) -> None:
        """Regression: the call that took a layout ignored a header that the
        layout had, where ``FixedFields`` raised ``TypeError`` for it. An
        offset type has no header to ignore."""
        for offset_type in ("uint64", "", None, 4, ["uint8"], TableLayout.DEFAULT):
            with self.subTest(offset_type=offset_type):
                with self.assertRaises(ValueError) as from_layout:
                    TableLayout(offset_type=offset_type)  # ty: ignore[invalid-argument-type]
                writer = TableWriter(1)
                writer.set_table(0, 1)
                with self.assertRaises(ValueError) as from_writer:
                    writer.start_table_with_offset_type(1, offset_type)  # ty: ignore[invalid-argument-type]

                self.assertIs(type(from_writer.exception), ValueError)
                self.assertEqual(str(from_writer.exception), str(from_layout.exception))
                # Nothing was started: the root's field is written as it was
                writer.start_table(0)
                writer.end_table(0)
                self.assertEqual(bytes(writer.bytes()), (4).to_bytes(4, "little"))

    def test_an_item_of_fixed_fields_too_long_for_its_offset_type_reports_its_length(
        self,
    ) -> None:
        fields = FixedFields(
            2, "h", string=True, layout=TableLayout(offset_type="uint8")
        )
        for length, fits in ((250, True), (251, False), (300, False)):
            writer = TableWriter(1)
            with self.subTest(length=length):
                if fits:
                    writer.set_vector_tables(0, fields, [(1, "x" * length)])
                    self.assertEqual(len(writer.bytes()), 12 + 255)
                    continue

                with self.assertRaises(BuildError) as raised:
                    writer.set_vector_tables(0, fields, [(1, "x" * length)])
                error = raised.exception
                # Two offsets, the int16, the string's length, and the string
                self.assertEqual(
                    (error.length, error.offset_type), (5 + length, "uint8")
                )

    def test_table_builder_writes_a_builder_of_another_offset_type_as_its_bytes(
        self,
    ) -> None:
        """It's written in place, between the calls that take an offset type,
        or copied once it was finalized, as the same bytes"""

        def nested() -> TableBuilder:
            builder = TableBuilder(2, TableLayout(offset_type="uint8"))
            builder.set_string("né")
            builder.set_float64_array([1.5])
            return builder

        def build(table: TableBuilder | memoryview) -> bytes:
            builder = TableBuilder(3, TableLayout(offset_type="uint16"))
            builder.set_uint8(7)
            builder.set_table(table, 8)
            builder.set_vector([table, table])
            return bytes(builder.bytes())

        finalized = nested()
        finalized.finalize()

        self.assertEqual(build(nested()), build(nested().bytes()))
        self.assertEqual(build(finalized), build(nested().bytes()))


class TestBoundedFields(unittest.TestCase):
    @given(
        sampled_from(OFFSET_TYPES),
        sampled_from(OFFSET_TYPES),
        lists(integers(-(2**15), 2**15 - 1), min_size=1, max_size=3),
        integers(min_value=0),
        integers(min_value=0),
        binary(max_size=6),
        lists(binary(max_size=8), min_size=2, max_size=3),
    )
    def test_fixed_fields_of_another_offset_type_read_the_same_whatever_follows_them(
        self,
        offset_type: OffsetType,
        item_type: OffsetType,
        numbers: list[int],
        cut: int,
        at: int,
        overwrite: bytes,
        after: list[bytes],
    ) -> None:
        """The calls that read every item's fields at once read the last
        item, whose end is moved back into it and whose bytes are
        overwritten, up to its end, as a reader of the item's bytes alone
        reads it, whatever follows the item"""
        assume(offset_type != item_type)
        table_layout = TableLayout(offset_type=offset_type)
        item_layout = TableLayout(offset_type=item_type)
        fields = FixedFields(2, "h", string=True, layout=item_layout)
        items = [(number, "ab") for number in numbers]

        writer = TableWriter(1, table_layout)
        writer.set_vector_tables(0, fields, items)
        data = bytearray(writer.bytes())

        # The last item, of two offsets, an int16, and a string's length and
        # two bytes, which ends the table, and the end that its vector holds
        # for it, after the vector's count and the other items' ends
        size = offset_size_of(offset_type)
        vector = TableReader(data, table_layout).root_offset(0)
        start = len(data) - (offset_size_of(item_type) * 3 + 2 + 2)
        end = len(data) - cut % (len(data) - start + 1)
        slot = vector + len(items) * size
        data[slot : slot + size] = (end - vector).to_bytes(size, "little")
        if end > start:
            at = start + at % (end - start)
            data[at : at + len(overwrite)] = overwrite[: end - at]

        reads = []
        for rest in after:
            followed = bytes(data[:end]) + rest
            reader = TableReader(followed, table_layout)
            expected = _fields_alone(followed[start:end], fields, item_layout)

            at_once = reader.get_vector_fields(vector, fields)
            one_by_one = list(
                reader.iter_vector_fields(vector, fields, lambda _: None, by_index=True)
            )

            self.assertEqual(one_by_one[:-1], items[:-1])
            self.assertEqual(one_by_one[-1], expected)
            self.assertEqual(at_once, None if expected is None else one_by_one)
            reads.append(one_by_one)

        self.assertEqual(reads[1:], reads[:-1])


def _fields_alone(
    item: bytes, fields: FixedFields, layout: TableLayout
) -> tuple[Any, ...] | None:
    """The fields of an item as a reader of its bytes alone reads them at
    once, or ``None`` where its getters would read them, or fail to"""
    try:
        return TableReader(item, layout).get_fields(0, fields)
    except DecodeError:
        return None


if __name__ == "__main__":
    unittest.main()
