import mmap
import os
import sys
import tempfile
import unittest
from array import array
from collections.abc import Callable
from functools import partial
from struct import calcsize, iter_unpack, pack, unpack

from hypothesis import given
from hypothesis.strategies import DrawFn, binary, composite, integers, sampled_from

from tafla import SIZEOF_32, DecodeError, TableBuilder, TableLayout, TableReader
from tafla.types import IntTypeCode
from tests.byte_order import big_endian_host
from tests.descriptions import ARRAY_FIELDS
from tests.tables import DEFAULT_LAYOUT, Description, build_table


@composite
def strided_views(draw: DrawFn) -> memoryview:
    """Views with a step of bytes, or of wider elements, which are C-contiguous
    only when they hold at most one element"""
    codes: list[IntTypeCode] = ["B", "h", "i", "q"]
    type_code = draw(sampled_from(codes))
    count = draw(integers(0, 8))
    size = count * calcsize(type_code)
    data = draw(binary(min_size=size, max_size=size))
    step = draw(sampled_from([-3, -2, -1, 2, 3]))

    return memoryview(data).cast(type_code)[::step]


class TestTableReader(unittest.TestCase):
    @given(binary())
    def test_reads_the_same_table_with_an_implicit_or_explicit_default_layout(
        self, value: bytes
    ) -> None:
        builder = TableBuilder(1)
        builder.set_uint8_array(value)
        data = builder.bytes()

        for reader in (TableReader(data), TableReader(data, TableLayout())):
            self.assertEqual(reader.size(), len(data))
            self.assertEqual(reader.root_offset(0), SIZEOF_32)
            self.assertEqual(bytes(reader.get_uint8_array(SIZEOF_32)), value)
            with self.assertRaises(TypeError):
                reader.version()

    @given(strided_views())
    def test_takes_bytes_only_when_theyre_c_contiguous(self, view: memoryview) -> None:
        """Reads return views of the bytes, which a copy of them wouldn't be"""
        if view.c_contiguous:
            self.assertEqual(bytes(TableReader(view).bytes()), view.tobytes())
        else:
            with self.assertRaisesRegex(TypeError, "isn't C-contiguous"):
                TableReader(view)

    @unittest.skipUnless(sys.byteorder == "little", "Big-endian hosts read copies")
    @given(ARRAY_FIELDS, integers(1, 7))
    def test_reads_arrays_at_any_alignment_as_views_of_the_bytes(
        self, field: Description, misalignment: int
    ) -> None:
        table = {"layout": DEFAULT_LAYOUT, "fields": [field]}
        backing = bytearray(misalignment) + build_table(table).bytes()
        reader = TableReader(memoryview(backing)[misalignment:])

        element = field["type"].removesuffix("[]")
        values = getattr(reader, f"get_{element}_array")(reader.root_offset(0))

        self.assertIs(values.obj, backing)

    def test_swaps_each_elements_bytes_on_big_endian_hosts(self) -> None:
        values = array("i", [1, -2])

        # The host's own order is little-endian, so each element's bytes come
        # out reversed
        with big_endian_host():
            builder = TableBuilder(1)
            builder.set_int32_array(values)
            serialized = bytes(builder.bytes())

            read = TableReader(serialized).get_int32_array(SIZEOF_32)

        self.assertEqual(values.tolist(), [1, -2])
        self.assertEqual(serialized[2 * SIZEOF_32 :], b"\0\0\0\x01\xff\xff\xff\xfe")
        self.assertEqual(read.tolist(), [1, -2])
        self.assertIsNot(read.obj, serialized)

    def test_reads_bools_from_their_bytes_true_wherever_a_byte_isnt_0(self) -> None:
        builder = TableBuilder(3)
        builder.set_bool_array([True, False, True])
        builder.set_uint8_array(bytes([2, 0, 0x80, 0xFF, 1]))
        builder.set_bool_array([])
        reader = builder.finalize()

        self.assertEqual(
            reader.get_bool_array(reader.root_offset(0)), [True, False, True]
        )
        self.assertEqual(
            reader.get_bool_array(reader.root_offset(1)),
            [True, False, True, True, True],
        )
        self.assertEqual(reader.get_bool_array(reader.root_offset(2)), [])
        # The same bytes in place, as an array of bools is a uint8 array
        self.assertEqual(
            bytes(reader.get_uint8_array(reader.root_offset(0))), b"\x01\x00\x01"
        )

    def test_reads_a_new_list_of_bools_each_time(self) -> None:
        builder = TableBuilder(1)
        builder.set_bool_array([True])
        reader = builder.finalize()

        bools = reader.get_bool_array(reader.root_offset(0))
        bools.append(False)

        self.assertEqual(reader.get_bool_array(reader.root_offset(0)), [True])

    def test_rejects_struct_sizes_less_than_1(self) -> None:
        reader = TableReader(bytes(16))

        with self.assertRaisesRegex(ValueError, "must be a positive integer, not 0"):
            reader.get_struct_array(0, 0)

    @unittest.skipUnless(sys.byteorder == "little", "Big-endian hosts read copies")
    def test_reads_structs_as_views_of_the_bytes_at_any_alignment(self) -> None:
        builder = TableBuilder(2)
        builder.set_struct(pack("<hf", -2, 1.5))
        builder.set_struct_array(pack("<hfhf", 3, 0.5, 4, -0.5), 6, 4)

        backing = bytearray(1) + builder.bytes()
        reader = TableReader(memoryview(backing)[1:])
        struct_bytes = reader.get_struct(reader.root_offset(0), 6)
        array_bytes = reader.get_struct_array(reader.root_offset(1), 6)

        self.assertEqual(unpack("<hf", struct_bytes), (-2, 1.5))
        self.assertEqual(list(iter_unpack("<hf", array_bytes)), [(3, 0.5), (4, -0.5)])
        self.assertIs(struct_bytes.obj, backing)
        self.assertIs(array_bytes.obj, backing)

    def test_finds_each_vector_item_from_its_ends_as_reading_every_item_finds_it(
        self,
    ) -> None:
        builder = TableBuilder(1)
        builder.set_vector([b"\x01", b"", b"\x02\x03"])
        reader = builder.finalize()
        vector = reader.root_offset(0)

        # The count and the three ends, at 4, then the items from 20
        self.assertEqual(reader.get_vector_offsets(vector).tolist(), [20, 21, 21])
        self.assertEqual(
            [reader.get_vector_offset(vector, index) for index in range(3)],
            [20, 21, 21],
        )
        self.assertEqual(
            [reader.get_vector_item_offset(vector, 3, index) for index in range(3)],
            [20, 21, 21],
        )
        self.assertEqual(reader.get_vector_length(vector), 3)
        self.assertEqual(
            [bytes(item) for item in reader.get_vector_item_bytes(vector)],
            [b"\x01", b"", b"\x02\x03"],
        )

    @unittest.skipUnless(
        os.environ.get("TAFLA_LARGE_BUFFER_TESTS"),
        "Maps 4 GiB of address space; set TAFLA_LARGE_BUFFER_TESTS=1 to run",
    )
    def test_finds_vector_items_past_4_gib_in_a_larger_buffer(self) -> None:
        """A memory map of many tables can hold a table past 4 GiB, whose
        positions don't fit in 32 bits, though its own offsets do"""
        builder = TableBuilder(1)
        builder.set_vector([b"\x01", b"\x02\x03"])
        table = builder.bytes()
        position = 2**32

        with tempfile.TemporaryFile() as file:
            # A sparse file, which takes no disk space for the bytes before
            # the table
            file.truncate(position + len(table))
            file.seek(position)
            file.write(table)
            file.flush()

            with mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as mapped:
                reader = TableReader(mapped)
                try:
                    vector = position + reader.get_uint32(position)
                    # The table's offset, then the vector's count and two ends
                    expected = [position + 16, position + 17]

                    self.assertEqual(
                        reader.get_vector_offsets(vector).tolist(), expected
                    )
                    self.assertEqual(
                        [reader.get_vector_offset(vector, index) for index in range(2)],
                        expected,
                    )
                    self.assertEqual(
                        [bytes(item) for item in reader.get_vector_item_bytes(vector)],
                        [b"\x01", b"\x02\x03"],
                    )
                finally:
                    # Release the views of the map, so that it can close even
                    # when an assertion fails, whose error then surfaces
                    # rather than the map's BufferError
                    del reader

    def test_rejects_an_index_outside_a_vector_with_index_error(self) -> None:
        builder = TableBuilder(1)
        builder.set_vector([b"\x01", b"\x02\x03"])
        reader = builder.finalize()

        # A negative index too, which generated code's __getitem__() passes
        # for one from the end that's before the first item
        for index in [-1, 2, sys.maxsize, -sys.maxsize]:
            with (
                self.subTest(index=index),
                self.assertRaisesRegex(
                    IndexError, f"Item {index} is outside the vector of 2 at 4"
                ),
            ):
                reader.get_vector_offset(reader.root_offset(0), index)
            with (
                self.subTest(index=index, count="given"),
                self.assertRaisesRegex(
                    IndexError, f"Item {index} is outside the vector of 2 at 4"
                ),
            ):
                reader.get_vector_item_offset(reader.root_offset(0), 2, index)

    @given(binary(max_size=48), integers(0, 52))
    def test_finds_each_item_from_the_count_given_as_get_vector_offset_finds_it(
        self, data: bytes, position: int
    ) -> None:
        """With the count that get_vector_length() returns, each item's
        position or DecodeError is get_vector_offset()'s, for any bytes"""
        reader = TableReader(data)
        try:
            count = reader.get_vector_length(position)
        except DecodeError:
            return

        for index in range(count):
            with self.subTest(index=index):
                by_count = partial(reader.get_vector_item_offset, position, count)
                self.assertEqual(
                    _position_or_error(partial(by_count, index)),
                    _position_or_error(
                        partial(reader.get_vector_offset, position, index)
                    ),
                )

    def test_rejects_a_vector_count_that_the_bytes_cant_hold_before_the_index(
        self,
    ) -> None:
        # A count of 3, whose ends need 12 bytes after it, where 4 are left
        reader = TableReader(bytes([3, 0, 0, 0, 8, 0, 0, 0]))

        for index in [0, 3]:
            with self.subTest(index=index), self.assertRaises(DecodeError):
                reader.get_vector_offset(0, index)


def _position_or_error(find: Callable[[], int]) -> int | str:
    """The position that ``find`` returns, or the message of the
    ``DecodeError`` that it raises"""
    try:
        return find()
    except DecodeError as error:
        return str(error)


if __name__ == "__main__":
    unittest.main()
