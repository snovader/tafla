from collections.abc import Buffer, Callable, Collection, Iterable, Iterator, Sequence
from typing import Any, TypeIs

from .constants import SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64
from .elements import byte_view, str_vector_error, struct_count
from .errors import BuildError
from .implementation import TableLayout, TableReader, TableWriter
from .layout import MAX_LENGTHS, header_length, padding_to
from .types import ElementSize, OffsetSize

type _Write = Callable[..., object]

# A field as the builder records it: the TableWriter setter that writes it,
# the alignment that it's padded to, and its value
type _Record = tuple[_Write, ElementSize, Any]

# A table nested in a vector: a builder, bytes, or the records of a table
# nested in place
type _Nested = TableBuilder | Buffer | list[_Record]

# A level that TableBuilder.__write_deep() is within, outside the table
# whose fields it's writing, by its kind:
# - _TABLE: a table, as an iterator at the next of its records, that field's
#   index, and the parent's start that end_table() takes, or None for the
#   table that the loop started with, or that a writer of its own writes
# - _ITEMS: a vector, as an iterator at the next of its items, the vector's
#   position, and the index of the item that's written
# - _WRITER: a builder that a writer of its own writes, the writer that
#   copies it once written, and that writer's offset size
type _Level = tuple[int, Any, Any, Any]
_TABLE = 0
_ITEMS = 1
_WRITER = 2

# The writer's setters of the fields that take more than their index and
# value, which __write_fields() tells apart from the others by identity
_SET_STRUCT_ARRAY = TableWriter.set_struct_array
_SET_TABLE = TableWriter.set_table
_SET_VECTOR = TableWriter.set_vector

# The alignment that a table recorded in place starts from, as a builder's
# does, before any field needs one. It's declared rather than inferred, so
# that a type checker takes the table's alignment after fill() sets its
# fields for any of them, rather than for 1.
_UNALIGNED: ElementSize = SIZEOF_8

# The writer's constructor for arguments that the builder's own constructor
# checked, bound once: called through this name, it took 244 ns, and through
# the class 265 ns
_checked_writer = TableWriter._checked

# The writer's conversions of arrays, which the array setters make when
# they're called, bound once. The native writer's convert an exact list or
# tuple of ints, floats or bools natively, into bytes that the builder owns,
# as its setters write one, and with the pure-Python ones, as array() does.
_as_elements = TableWriter._as_elements
_as_float16_elements = TableWriter._as_float16_elements
_bool_bytes = TableWriter._bool_bytes


class TableBuilder:
    """Builds a table: a header with one offset per field, after the table's
    total length and version when its layout has them, followed by the fields
    in the order they're set. Arrays, strings and vectors start with their
    count, and a vector, of tables or of strings, then holds the end of each
    item. Arrays of scalars and
    of structs are padded so their elements are aligned from the start of the
    table. Fields are read back by index with ``TableReader.root_offset()``, or
    ``TableReader.field_offset()`` for a table nested in another.

    Setting a field records it and counts the table's length. ``finalize()``
    then writes every field, in order, through a ``TableWriter``, so arrays,
    structs and tables given as buffers must keep their length in between; a
    changed length that changes the table's raises ``ValueError``. Tables
    nested from their builders are written by the same writer, straight into
    this one. ``set_table_in_place()`` and ``set_vector_in_place()`` record a
    nested table, or each item of a vector, among this builder's own fields
    instead, without a builder of its own. A setter raises ``BuildError``, a
    ``ValueError``, and leaves the builder as it was, when its field would make the table longer
    than the layout's ``offset_type`` addresses: 255 bytes, 64 KiB or 4 GiB.
    Structs, and tables and vector items given as bytes, must be C-contiguous
    buffers: a setter given one that isn't, such as a slice with a step,
    raises ``TypeError`` and leaves the builder as it was too. Arrays are
    converted instead.
    """

    __slots__ = [
        "__alignment",
        "__fields",
        "__layout",
        "__max_length",
        "__offset",
        "__records",
        "__size",
        "__written",
    ]

    __size: OffsetSize
    __alignment: ElementSize
    # The table once written: its bytes, and then the reader of them that
    # finalize() returns
    __written: memoryview[int] | TableReader | None
    # Per field: the TableWriter setter that writes it, the alignment that
    # it's padded to, which is 1 for a field that isn't, and its value. The
    # writer pads each field and writes its offset as it reaches it, so the
    # record needn't hold either. The setters aren't bound to a writer, nor
    # to the builder, so that the builder isn't in a reference cycle with its
    # values.
    __records: list[_Record]

    def __init__(self, fields: int, layout: TableLayout = TableLayout.DEFAULT) -> None:
        """``fields`` is the number of fields that the table will hold, and
        ``layout`` its header and offset type, which its readers must use too,
        with the version to write to the header when it has one. Readers can
        check it with ``TableReader.get_version()`` before reading any field.

        Raises ``BuildError`` if the header alone is longer than the layout
        addresses.
        """
        size = layout.offset_size()

        self.__written = None
        self.__layout = layout
        self.__size = size
        self.__fields = fields
        self.__max_length = MAX_LENGTHS[size]
        # The table's length so far, which is where the next field goes
        self.__offset = header_length(fields, layout)
        # The largest alignment that a field needs from the table's start,
        # which a parent pads this table to when it nests it
        self.__alignment = SIZEOF_8
        self.__records = []

    def finalize(self) -> TableReader:
        """Writes the table, once, and returns a ``TableReader`` that reads
        it; later calls return the same reader.

        Raises ``BuildError`` if fewer fields were set than the table holds,
        and ``ValueError`` if an array, struct or table given as a buffer
        changed its length since it was set so that the table's changed. A
        failed write leaves the builder unfinalized, with its fields set.

        Tables nested too deep to write by recursion raise ``RecursionError``,
        which the builder can't tell from one that a buffer given to it
        raises, or that is raised as a buffer's ``__buffer__()`` is called at
        the recursion limit. So it writes the table again, once, in a loop
        that writes any depth, and that reads those buffers again, and passes
        on what that write raises, a ``RecursionError`` included.
        """
        written = self.__written
        if written is None:
            written = self.__write()
        elif isinstance(written, TableReader):
            return written

        reader = TableReader(written, self.__layout)
        self.__written = reader

        return reader

    def bytes(self) -> memoryview[int]:
        """Writes the table, once, as ``finalize()`` does, and returns its
        bytes, without the reader that ``finalize()`` creates. Raises as
        ``finalize()`` does."""
        written = self.__written
        if written is None:
            return self.__write()

        return written.bytes() if isinstance(written, TableReader) else written

    def set_int8(self, value: int) -> None:
        self.__add_field(TableWriter.set_int8, value, SIZEOF_8)

    def set_uint8(self, value: int) -> None:
        self.__add_field(TableWriter.set_uint8, value, SIZEOF_8)

    def set_int16(self, value: int) -> None:
        self.__add_field(TableWriter.set_int16, value, SIZEOF_16)

    def set_uint16(self, value: int) -> None:
        self.__add_field(TableWriter.set_uint16, value, SIZEOF_16)

    def set_int32(self, value: int) -> None:
        self.__add_field(TableWriter.set_int32, value, SIZEOF_32)

    def set_uint32(self, value: int) -> None:
        self.__add_field(TableWriter.set_uint32, value, SIZEOF_32)

    def set_int64(self, value: int) -> None:
        self.__add_field(TableWriter.set_int64, value, SIZEOF_64)

    def set_uint64(self, value: int) -> None:
        self.__add_field(TableWriter.set_uint64, value, SIZEOF_64)

    def set_float16(self, value: float) -> None:
        """Sets a float16: ``value`` rounded to the nearest float16, ties to
        even, as ``TableWriter.set_float16()`` writes it."""
        self.__add_field(TableWriter.set_float16, value, SIZEOF_16)

    def set_float32(self, value: float) -> None:
        self.__add_field(TableWriter.set_float32, value, SIZEOF_32)

    def set_float64(self, value: float) -> None:
        self.__add_field(TableWriter.set_float64, value, SIZEOF_64)

    # A contiguous buffer of the field's element type is copied when the table
    # is written. Anything else is converted when it's set, so that a value
    # that doesn't fit raises from its setter, and the builder owns the copy.
    # The native classes convert an exact list or tuple of numbers natively:
    # recording a list of 100,000 float32s took 54 µs so, against 971 µs
    # through array().

    def set_int8_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of int8s, such as
        ``array("b")``, is copied as bytes; anything else, such as a list, is
        converted as ``array("b", values)`` would, which takes several times as
        long."""
        elements = _as_elements("b", values)
        self.__add_array(SIZEOF_8, TableWriter.set_int8_array, elements)

    def set_uint8_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. Bytes, or any other contiguous buffer of
        uint8s, are copied as they are; anything else, such as a list, is
        converted as ``array("B", values)`` would, which takes several times as
        long."""
        elements = _as_elements("B", values)
        self.__add_array(SIZEOF_8, TableWriter.set_uint8_array, elements)

    def set_int16_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of int16s in the host's
        byte order, such as ``array("h")``, is copied as bytes; anything else,
        such as a list, is converted as ``array("h", values)`` would, which
        takes several times as long."""
        elements = _as_elements("h", values)
        self.__add_array(SIZEOF_16, TableWriter.set_int16_array, elements)

    def set_uint16_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of uint16s in the host's
        byte order, such as ``array("H")``, is copied as bytes; anything else,
        such as a list, is converted as ``array("H", values)`` would, which
        takes several times as long."""
        elements = _as_elements("H", values)
        self.__add_array(SIZEOF_16, TableWriter.set_uint16_array, elements)

    def set_int32_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of int32s in the host's
        byte order, such as ``array("i")``, is copied as bytes; anything else,
        such as a list, is converted as ``array("i", values)`` would, which
        takes several times as long."""
        elements = _as_elements("i", values)
        self.__add_array(SIZEOF_32, TableWriter.set_int32_array, elements)

    def set_uint32_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of uint32s in the host's
        byte order, such as ``array("I")``, is copied as bytes; anything else,
        such as a list, is converted as ``array("I", values)`` would, which
        takes several times as long."""
        elements = _as_elements("I", values)
        self.__add_array(SIZEOF_32, TableWriter.set_uint32_array, elements)

    def set_int64_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of int64s in the host's
        byte order, such as ``array("q")`` or a numpy int64 array, is copied as
        bytes; anything else, such as a list, is converted as
        ``array("q", values)`` would, which takes several times as long."""
        elements = _as_elements("q", values)
        self.__add_array(SIZEOF_64, TableWriter.set_int64_array, elements)

    def set_uint64_array(self, values: Buffer | Iterable[int]) -> None:
        """Sets an array field. A contiguous buffer of uint64s in the host's
        byte order, such as ``array("Q")`` or a numpy uint64 array, is copied
        as bytes; anything else, such as a list, is converted as
        ``array("Q", values)`` would, which takes several times as long."""
        elements = _as_elements("Q", values)
        self.__add_array(SIZEOF_64, TableWriter.set_uint64_array, elements)

    def set_float16_array(self, values: Buffer | Iterable[float]) -> None:
        """Sets an array field. A contiguous buffer of float16s in the host's
        byte order, such as a numpy float16 array, is copied as its bytes;
        anything else, such as a list, is converted as ``array("d", values)``
        would, and each float rounded to the nearest float16 as
        ``set_float16()`` rounds it."""
        elements = _as_float16_elements(values)
        self.__add_array(SIZEOF_16, TableWriter.set_float16_array, elements)

    def set_float32_array(self, values: Buffer | Iterable[float]) -> None:
        """Sets an array field. A contiguous buffer of float32s in the host's
        byte order, such as ``array("f")``, is copied as bytes; anything else,
        such as a list, is converted as ``array("f", values)`` would, which
        takes several times as long and writes a finite value past float32's
        range as an infinity of its sign."""
        elements = _as_elements("f", values)
        self.__add_array(SIZEOF_32, TableWriter.set_float32_array, elements)

    def set_float64_array(self, values: Buffer | Iterable[float]) -> None:
        """Sets an array field. A contiguous buffer of float64s in the host's
        byte order, such as ``array("d")``, is copied as bytes; anything else,
        such as a list, is converted as ``array("d", values)`` would, which
        takes several times as long."""
        elements = _as_elements("d", values)
        self.__add_array(SIZEOF_64, TableWriter.set_float64_array, elements)

    def set_bool_array(self, values: Iterable[bool]) -> None:
        """Sets an array of bools, which is written as a ``uint8`` array: 1 for
        each value that's true, as ``bool()`` takes it, and 0 for each that's
        false. They're converted to those bytes when they're set, so a value
        whose truth can't be taken raises its error from here."""
        elements = _bool_bytes(values)
        self.__add_array(SIZEOF_8, TableWriter.set_uint8_array, elements)

    def set_string(self, string: str) -> None:
        """Writes ``string`` as UTF-8. Raises ``UnicodeEncodeError``, a
        ``ValueError``, if it has a lone surrogate, which UTF-8 can't encode."""
        # An ASCII string is as long as its UTF-8, so the writer encodes it.
        # Any other is encoded here, to count its bytes, and written as they
        # are, since encoding it again made a table of a string of 1,000
        # characters outside ASCII take 40% longer to build.
        if string.isascii():
            self.__add_field(TableWriter.set_string, string, self.__size + len(string))
        else:
            encoded = string.encode()
            self.__add_field(
                TableWriter._set_encoded_string, encoded, self.__size + len(encoded)
            )

    def set_string_vector(self, strings: Sequence[str]) -> None:
        """Writes a vector of strings, each as UTF-8, after the end of each,
        which lets readers find any string without reading the others. It
        takes no more bytes for each string than the end of it, where a
        vector of tables of one string each takes each table's offset and the
        string's count too.

        Raises ``UnicodeEncodeError``, a ``ValueError``, if a string has a
        lone surrogate, which UTF-8 can't encode, and ``TypeError`` for a
        ``str``, which is a sequence of its characters.
        """
        if isinstance(strings, str):
            raise str_vector_error()

        # Strings of ASCII are as long as their UTF-8, so the writer encodes
        # them, from a tuple that the builder owns. Any others are encoded
        # here, to count their bytes, and written as they are, as
        # set_string() writes a string, which raises the error of the first
        # item that can't be encoded, as the writer does.
        items = tuple(strings)
        try:
            joined = "".join(items)
        except TypeError:
            joined = None
        if joined is not None and joined.isascii():
            byte_length = self.__size * (1 + len(items)) + len(joined)
            self.__add_field(TableWriter.set_string_vector, items, byte_length)
        else:
            encoded = list(map(str.encode, items))
            byte_length = self.__size * (1 + len(encoded)) + sum(map(len, encoded))
            self.__add_field(
                TableWriter._set_encoded_string_vector, encoded, byte_length
            )

    def set_absent(self) -> None:
        """Sets the next field as absent: an offset of 0 and no value. A reader
        finds it by comparing the field's offset, from
        ``TableReader.root_offset()``, with 0, or one from ``field_offset()``
        with the nested table's position, before it reads the field, so only a
        format whose readers make that check for the field can leave it out."""
        self.__add_field(_set_absent, None, 0)

    def set_struct(self, data: Buffer) -> None:
        """Sets a struct field from its bytes: its scalars, little-endian, one
        after another, which are written as they are, without padding. A
        ``struct.Struct`` with a ``<`` format packs them."""
        byte_length = byte_view(data).nbytes
        self.__add_field(TableWriter.set_struct, data, byte_length)

    def set_struct_array(self, data: Buffer, size: int, alignment: ElementSize) -> None:
        """Sets an array of structs of ``size`` bytes each, from their bytes
        one after another. It's padded so that the structs start at a multiple
        of ``alignment`` from the start of the table, which is the size of the
        structs' largest scalar.

        Raises ``BuildError`` if ``size`` is less than 1, or ``data`` isn't a
        whole number of structs.
        """
        byte_length = byte_view(data).nbytes
        struct_count(byte_length, size)
        padding = padding_to(self.__offset + self.__size, alignment)

        self.__add_field(
            _SET_STRUCT_ARRAY,
            (data, size),
            self.__size + byte_length,
            padding,
            alignment,
        )
        self.__align_to(alignment)

    def set_table(
        self, table: TableBuilder | Buffer, alignment: ElementSize | None = None
    ) -> None:
        """Embeds a table, from its builder or its bytes, without a length
        prefix. Readers find its fields with ``TableReader.field_offset()`` from
        the field's offset, so its layout must be ``TableLayout.DEFAULT``.

        A builder must have all its fields set. ``finalize()`` writes it
        straight into this table, without bytes of its own. It can still be
        finalized or nested elsewhere too, since a complete builder doesn't
        change. A builder that was finalized already, or whose layout has a
        header or another ``offset_type``, is finalized and copied instead.

        The nested table's arrays are aligned from its own start, so it's
        padded to start at a multiple of ``alignment``. For a builder, the
        default is the largest alignment of its arrays, of scalars and of
        structs, and of its nested tables, or 1 if it has neither. For bytes,
        the default of 4 suits tables of 8-, 16- and 32-bit elements; pass 8
        for a table with 64-bit arrays.

        Raises ``BuildError`` if the builder has fields left to set.
        """
        if isinstance(table, TableBuilder):
            byte_length = TableBuilder.__length_of(table)
            default_alignment = table.__alignment
        else:
            byte_length = byte_view(table).nbytes
            default_alignment = SIZEOF_32

        if alignment is None:
            alignment = default_alignment

        padding = padding_to(self.__offset, alignment)
        self.__add_field(_SET_TABLE, table, byte_length, padding, alignment)
        self.__align_to(alignment)

    def set_vector(self, vector: Sequence[TableBuilder | Buffer]) -> None:
        """Writes a vector of tables, from their builders or their bytes, after
        the end of each, which lets readers find any item without reading the
        others. Builders must have all their fields set, and are written
        straight into this table as ``set_table()`` writes them, except for
        those finalized already and those whose layout has a header or another
        ``offset_type``, which are finalized and copied. Items aren't padded.

        Raises ``BuildError`` if a builder has fields left to set.
        """
        # Each item is counted here, rather than by __length_of(), and bytes
        # by their length, rather than by a view of them: in CPython 3.14,
        # with the native classes, recording and writing a vector of 5,000
        # tables of 32 B took 0.36 of the time so given as bytes, and 0.95
        # given as builders. Checking for builders first made bytes take 0.43
        items = tuple(vector)
        byte_length = self.__size * (1 + len(items))
        for item in items:
            if type(item) is bytes:
                byte_length += len(item)
            elif isinstance(item, TableBuilder):
                item.__assert_complete()
                byte_length += item.__offset
            else:
                byte_length += byte_view(item).nbytes

        self.__add_field(_SET_VECTOR, items, byte_length)

    # The in-place setters record a nested table's fields in a list of their
    # own, which becomes the table's record, so that leaving the builder as
    # it was restores the slots that count the table being recorded, and no
    # builder is created: creating one alone took 0.23 µs. They save, set and
    # restore those slots inline, and check and record the table's field as
    # __add_field() does, since calls for those made writing the vector of
    # 100 nested tables 12% slower with the native classes, and 9% with the
    # pure-Python ones. set_table_in_place() checks its field inline too,
    # since it records every item's nested table there: through
    # __check_room(), the vector took 2.5% longer, and with max() rather than
    # an if for its alignment 1% to 3% longer.
    #
    # fill() is given the builder itself, whose setters record the nested
    # table's fields. Writing it there would write the nested table as this
    # one, and leave it written, so a builder written within fill() is
    # unwritten and raises once fill() returns. A flag that made it raise
    # from the write instead, and from nesting it, took every builder a slot
    # and made the vector of 100 nested tables from builders 1% slower.

    def set_table_in_place[*Args](
        self,
        fill: Callable[[TableBuilder, *Args], object],
        *args: *Args,
        fields: int,
    ) -> None:
        """Records a table of ``fields`` fields nested in this one, as
        ``set_table()`` records a builder of it, but without a builder of its
        own: ``fill(builder, *args)`` sets its fields in order on this
        builder, which records them as the nested table's while ``fill``
        runs. The table is padded to start at a multiple of its largest
        alignment, as ``set_table()`` pads a builder by default, and the two
        write the same bytes.

        Until ``fill`` returns, the builder holds the nested table's fields
        rather than its own, so ``fill`` mustn't write it or nest it in
        another table.

        ``fill`` runs within this call, so tables that it records in place in
        turn recurse through it, two Python frames per level, and raise
        ``RecursionError`` at Python's recursion limit, about 500 levels deep
        under CPython's default. Once recorded, they're written at any depth.

        Raises ``BuildError`` if ``fill`` leaves fields of the table unset,
        ``ValueError`` if it wrote the builder, or as the setters do, and passes on what ``fill``
        raises, leaving the builder as it was either way.
        """
        if self.__written is not None:
            raise _finalized_error()

        index = len(self.__records)
        if index == self.__fields:
            raise _field_count_error(index)

        parent = (
            self.__records,
            self.__fields,
            self.__offset,
            self.__alignment,
        )
        table: list[_Record] = []
        self.__records = table
        self.__fields = fields
        self.__offset = fields * self.__size
        self.__alignment = _UNALIGNED
        try:
            fill(self, *args)
            if len(table) != fields:
                raise _unset_fields_error(len(table), fields, "the nested table's")

            byte_length, alignment = self.__offset, self.__alignment
        finally:
            (
                self.__records,
                self.__fields,
                self.__offset,
                self.__alignment,
            ) = parent
            if self.__written is not None:
                self.__written = None
                raise _written_in_place_error()

        # Padded from its parent's length, as a nested builder is
        offset = self.__offset
        length = offset + (-offset % alignment) + byte_length
        if length > self.__max_length:
            raise self.__length_error(index, length)

        self.__records.append((_SET_TABLE, alignment, table))
        self.__offset = length
        if alignment > self.__alignment:  # noqa: PLR1730
            self.__alignment = alignment

    def set_vector_in_place[T](
        self,
        values: Collection[T],
        fill: Callable[[TableBuilder, T], object],
        *,
        fields: int,
    ) -> None:
        """Records a vector of tables of ``fields`` fields each, one for each
        of ``values``, as ``set_table_in_place()`` records a table:
        ``fill(builder, value)`` sets the fields of the value's item in order
        on this builder. Items aren't padded, as ``set_vector()`` doesn't pad
        them, and the two write the same bytes. Tables recorded in place in
        turn, in items or in their fields, recurse through ``fill`` as
        ``set_table_in_place()`` describes, and are written at any depth.

        Raises ``BuildError`` if the vector's count makes the table too long,
        before any item is recorded, or if ``fill`` leaves an item's fields
        unset, ``ValueError`` if it wrote the builder or if iterating ``values`` gives more or
        fewer than their ``len()``, or as the setters do, and passes on what
        ``fill`` raises, leaving the builder as it was either way.
        """
        count = len(values)
        byte_length = self.__size * (1 + count)
        index = self.__check_room(byte_length)

        parent = (
            self.__records,
            self.__fields,
            self.__offset,
            self.__alignment,
        )
        header = fields * self.__size
        items: list[list[_Record]] = []
        self.__fields = fields
        try:
            # Each item counts its length and alignment from its own start,
            # as a builder does
            for value in values:
                if len(items) == count:
                    raise _count_error(count)

                item: list[_Record] = []
                self.__records = item
                self.__offset = header
                self.__alignment = _UNALIGNED
                fill(self, value)
                if len(item) != fields:
                    raise _unset_fields_error(len(item), fields, f"item {len(items)}'s")

                byte_length += self.__offset
                items.append(item)

            if len(items) != count:
                raise _count_error(count)
        finally:
            (
                self.__records,
                self.__fields,
                self.__offset,
                self.__alignment,
            ) = parent
            if self.__written is not None:
                self.__written = None
                raise _written_in_place_error()

        length = self.__offset + byte_length
        if length > self.__max_length:
            raise self.__length_error(index, length)

        self.__records.append((_SET_VECTOR, SIZEOF_8, items))
        self.__offset = length

    def __check_room(self, byte_length: int) -> int:
        """Checks that a field of at least ``byte_length`` bytes can be set, as
        ``__add_field()`` does, before an in-place setter records it, and
        returns its index"""
        if self.__written is not None:
            raise _finalized_error()

        index = len(self.__records)
        if index == self.__fields:
            raise _field_count_error(index)

        length = self.__offset + byte_length
        if length > self.__max_length:
            raise self.__length_error(index, length)

        return index

    def __add_array(
        self, item_size: ElementSize, set_array: _Write, elements: Buffer
    ) -> None:
        """Records an array of the elements that the writer's conversion
        returned, padded so that they're aligned, after the length"""
        byte_length = memoryview(elements).nbytes
        padding = padding_to(self.__offset + self.__size, item_size)

        self.__add_field(
            set_array, elements, self.__size + byte_length, padding, item_size
        )
        self.__align_to(item_size)

    def __align_to(self, alignment: ElementSize) -> None:
        self.__alignment = max(self.__alignment, alignment)

    def __add_field(
        self,
        write: _Write,
        value: Any,
        byte_length: int,
        padding: int = 0,
        alignment: ElementSize = 1,
    ) -> None:
        """Records a field of ``byte_length`` bytes after ``padding`` bytes,
        which pad it to ``alignment``: 1 for a field that isn't padded.
        Checking the table's length here, rather than in finalize(), reports a
        field too long for the layout from its own setter and leaves the
        builder as it was. Every offset and length is shorter than the table,
        so the table's length is the one value to check.

        Raises ``BuildError`` if the table already holds all its fields, or the
        field would make it longer than the layout addresses. Raises
        ``TypeError`` if the table is already written.
        """
        if self.__written is not None:
            raise _finalized_error()

        records = self.__records
        index = len(records)
        if index == self.__fields:
            raise _field_count_error(index)

        length = self.__offset + padding + byte_length
        if length > self.__max_length:
            raise self.__length_error(index, length)

        records.append((write, alignment, value))
        self.__offset = length

    def __length_error(self, index: int, length: int) -> BuildError:
        return BuildError.too_long(
            index=index, length=length, offset_type=self.__layout.offset_type()
        )

    def __assert_complete(self) -> None:
        if self.__written is None and len(self.__records) != self.__fields:
            raise _unset_fields_error(len(self.__records), self.__fields, "the table's")

    @staticmethod
    def __length_of(table: TableBuilder | Buffer) -> int:
        """The byte length of a table to nest, which a builder knows once all
        its fields are set. Raises ``ValueError`` if it has fields left to set.
        """
        if not isinstance(table, TableBuilder):
            return byte_view(table).nbytes

        table.__assert_complete()
        return table.__offset

    def __write(self) -> memoryview[int]:
        """Writes the table through a writer, and then releases the values.

        Raises ``ValueError`` if fewer fields were set than the table holds, or
        the fields wrote another length than they counted when they were set.
        """
        self.__assert_complete()

        writer = _checked_writer(self.__fields, self.__layout)
        try:
            self.__write_fields(writer, self.__records)
        except RecursionError:
            # Nested too deep to recurse: the loop below writes it all again.
            # It runs once this block ends, which frees the recursion's
            # traceback, and with it the writer that the recursion filled,
            # which would otherwise stay alive while the loop writes the
            # table again, and be the context of the loop's own errors.
            pass
        else:
            # __finish(), inlined: the call took 1% of the time to write the
            # record
            data = writer.bytes()

            # The writer writes each offset as it reaches its field, so a
            # buffer whose length changed since it was set shows in the
            # table's length
            if len(data) != self.__offset:
                raise self.__length_changed_error(len(data))

            # Release the values, which may be large arrays
            self.__records = []
            self.__written = data

            return data

        writer = _checked_writer(self.__fields, self.__layout)
        self.__write_deep(writer, self.__records)
        return self.__finish(writer)

    def __finish(self, writer: TableWriter) -> memoryview[int]:
        """Takes the table's bytes from the writer that wrote its fields, and
        releases the values, as ``__write()`` does"""
        data = writer.bytes()
        if len(data) != self.__offset:
            raise self.__length_changed_error(len(data))

        self.__records = []
        self.__written = data

        return data

    def __length_changed_error(self, length: int) -> ValueError:
        return ValueError(
            f"The fields wrote {length} bytes rather than the "
            f"{self.__offset} they counted when they were set"
        )

    def __writes_in_place(self, size: OffsetSize) -> bool:
        """Whether a writer of offsets of ``size`` writes this builder, nested
        in its table, in place: unless it was written already, or its layout
        has a header or another offset size, which a nested table doesn't"""
        return (
            self.__written is None
            and self.__size == size
            and not self.__layout.header_size()
        )

    # __write_fields() writes the tables nested in this one by recursion, one
    # to three Python frames per level, which is CPython's cheapest stack: a
    # loop with a list of levels, as C++'s write_fields() has, took 5% to 20%
    # longer to write the benchmarks' nested tables, since each level appended
    # and popped one, and counting the levels to switch to the loop below a
    # depth still took 1% to 4% longer. So __write() catches the
    # RecursionError of a table nested too deep for the stack, under
    # CPython's default limit about 330 to 1,000 levels, and __write_deep()
    # writes it again in that loop. Those tables cost the time of the
    # recursion that failed, in place of the error that they raised.
    # Nothing that the recursion changes is kept but the bytes of builders
    # that it finished, which the loop copies, so it fails cleanly.
    #
    # A RecursionError that a caller's buffer raises is retried too. The
    # limit stops whichever frame reaches it, a buffer's __buffer__()
    # included, with the same message and a traceback that ends in the
    # builder's frame, so only the message of an error raised on purpose
    # could tell the two apart, and none is worth tying to CPython's wording.
    #
    # The loops over a table's fields count their index rather than
    # enumerate(), whose iteration Python 3.14 doesn't specialize: building
    # the record took 3% less time, and the vector of 100 nested tables 4.5%
    # less.
    #
    # A table nested in place is a list of its fields' records, which isn't
    # a buffer, so a list that a caller nests is rejected when it's set.
    # Writing its records here rather than through __write_table(), whose
    # call and checks those tables don't need, made writing the vector of 100
    # nested tables 5% to 7% faster with the native classes, and 3% to 5%
    # with the pure-Python ones.

    def __write_fields(self, writer: TableWriter, records: list[_Record]) -> None:
        """Writes the fields of a table in order, each with its index in that
        table: this one, or a table nested in it"""
        index = 0
        for write, alignment, value in records:
            if write is _SET_TABLE:
                writer.set_table(index, alignment)
                if type(value) is list:
                    parent = writer.start_table(len(value))
                    self.__write_fields(writer, value)
                    writer.end_table(parent)
                else:
                    self.__write_table(writer, value)
            elif write is _SET_VECTOR:
                self.__write_vector(writer, index, value)
            elif write is _SET_STRUCT_ARRAY:
                data, size = value
                writer.set_struct_array(index, data, size, alignment)
            else:
                write(writer, index, value)

            index += 1  # noqa: SIM113

    def __write_vector(
        self,
        writer: TableWriter,
        index: int,
        items: tuple[TableBuilder | Buffer, ...] | list[list[_Record]],
    ) -> None:
        """Writes a vector of tables nested from builders or bytes, or of
        tables nested in place, from their records"""
        vector = writer.set_vector(index, len(items))

        item = 0
        if isinstance(items, list):
            for records in items:
                parent = writer.start_table(len(records))
                self.__write_fields(writer, records)
                writer.end_table(parent)
                writer.set_item_end(vector, item)
                item += 1
        else:
            # Bytes are copied without __write_table()'s call, which made
            # recording and writing the vector of 100 items given as bytes
            # take 22 µs, where it takes 11 µs so
            for table in items:
                if type(table) is bytes:
                    writer._copy_table(table)
                else:
                    self.__write_table(writer, table)
                writer.set_item_end(vector, item)
                item += 1

    def __write_table(self, writer: TableWriter, table: TableBuilder | Buffer) -> None:
        """Writes a builder straight into the writer, between ``start_table()``
        and ``end_table()``, unless it was finalized already or its layout has
        a header or another offset type, which a table nested in the writer's
        doesn't. Those tables, and bytes, are copied, and a builder that
        wasn't written is written first, by a writer of its own, without
        catching the RecursionError that the outermost ``__write()`` catches.
        """
        if not isinstance(table, TableBuilder):
            writer._copy_table(table)
        elif (
            table.__written is None
            and table.__size == self.__size
            and not table.__layout.header_size()
        ):
            parent = writer.start_table(table.__fields)
            table.__write_fields(writer, table.__records)
            writer.end_table(parent)
        elif table.__written is None:
            own = _checked_writer(table.__fields, table.__layout)
            table.__write_fields(own, table.__records)
            writer._copy_table(table.__finish(own))
        else:
            writer._copy_table(table.bytes())

    def __write_deep(self, writer: TableWriter, records: list[_Record]) -> None:
        """Writes the fields of this table, from its records, as
        ``__write_fields()`` writes them, with the tables nested in them, in a
        loop rather than by recursion, so that it writes a nesting of any
        depth. Tables nested as bytes, and builders that
        were written already, are copied. Builders that weren't, but that
        ``__writes_in_place()`` excludes, are written by a writer of their
        own, and then copied.

        ``levels`` holds the tables, vectors and writers that the loop is
        within, outside the table whose fields it's writing, as ``_Level``
        describes them. A nested table's level is pushed when it starts, and
        popped to go on where it left off once the table ends."""
        levels: list[_Level] = []
        size = self.__size
        # The table whose fields are written: an iterator at the next of its
        # records, that field's index, and what end_table() takes once they
        # end, or None for the table that the loop started with, or that a
        # writer of its own writes
        fields: Iterator[_Record] = iter(records)
        index = 0
        parent: int | None = None
        # A vector whose items are to be written, if the last field started
        # one or the last item ended: an iterator at the next item, the
        # vector's position, and that item's index
        items: Iterator[_Nested] | None = None
        vector = item = 0
        # A builder to write with a writer of its own
        own: TableBuilder | None = None

        while True:
            if own is not None:
                levels.append((_WRITER, own, writer, size))
                writer = _checked_writer(own.__fields, own.__layout)
                size = own.__size
                fields = iter(own.__records)
                index = 0
                parent = None
                own = None
            elif items is not None:
                # Items given as bytes, or as builders written already, are
                # copied, up to the next one that's written here
                for table in items:
                    if _is_recorded_in_place(table):
                        records = table
                    elif not isinstance(table, TableBuilder):
                        writer._copy_table(table)
                        writer.set_item_end(vector, item)
                        item += 1
                        continue
                    elif table.__writes_in_place(size):
                        records = table.__records
                    elif table.__written is not None:
                        writer._copy_table(table.bytes())
                        writer.set_item_end(vector, item)
                        item += 1
                        continue
                    else:
                        levels.append((_ITEMS, items, vector, item))
                        own = table
                        break

                    levels.append((_ITEMS, items, vector, item))
                    parent = writer.start_table(len(records))
                    fields = iter(records)
                    index = 0
                    break
                else:
                    # The vector ended, in the table that holds it
                    _, fields, index, parent = levels.pop()

                items = None
                if own is not None:
                    continue

            for write, alignment, value in fields:
                if write is _SET_TABLE:
                    writer.set_table(index, alignment)
                    index += 1

                    if _is_recorded_in_place(value):
                        records = value
                    elif not isinstance(value, TableBuilder):
                        writer._copy_table(value)
                        continue
                    elif value.__writes_in_place(size):
                        records = value.__records
                    elif value.__written is not None:
                        writer._copy_table(value.bytes())
                        continue
                    else:
                        levels.append((_TABLE, fields, index, parent))
                        own = value
                        break

                    levels.append((_TABLE, fields, index, parent))
                    parent = writer.start_table(len(records))
                    fields = iter(records)
                    index = 0
                    break
                elif write is _SET_VECTOR:
                    vector = writer.set_vector(index, len(value))
                    index += 1
                    levels.append((_TABLE, fields, index, parent))
                    items = iter(value)
                    item = 0
                    break
                elif write is _SET_STRUCT_ARRAY:
                    data, struct_size = value
                    writer.set_struct_array(index, data, struct_size, alignment)
                else:
                    write(writer, index, value)

                index += 1
            else:
                # The table's fields are written. A nested table ends, and a
                # builder with a writer of its own is finished and copied.
                if parent is not None:
                    writer.end_table(parent)
                elif levels:
                    _, table, outer, size = levels.pop()
                    data = table.__finish(writer)
                    writer = outer
                    writer._copy_table(data)
                else:
                    return

                # Then the loop goes on in the level that held the table:
                # after its field, or after the end of the item that it was
                kind, state, position, next_index = levels.pop()
                if kind == _TABLE:
                    fields, index, parent = state, position, next_index
                else:
                    items, vector, item = state, position, next_index
                    writer.set_item_end(vector, item)
                    item += 1


def _is_recorded_in_place(table: object) -> TypeIs[list[_Record]]:
    """Whether a nested table is the records of one recorded in place, which
    the builder holds in lists of its own: a subclass of ``list`` that a
    caller nests is a buffer, as ``__write_fields()`` takes it"""
    return type(table) is list


def _set_absent(writer: TableWriter, index: int, _value: None) -> None:
    """Writes an absent field as the builder writes every other field that
    takes its index and value alone, as a setter of the two, though it has no
    value, so that writing the others checks for none more"""
    writer.set_absent(index)


def _finalized_error() -> TypeError:
    return TypeError("The table was already finalized")


def _field_count_error(fields: int) -> BuildError:
    return BuildError.too_many_fields(fields=fields)


def _unset_fields_error(set_fields: int, fields: int, whose: str) -> BuildError:
    return BuildError.incomplete(fields_set=set_fields, fields=fields, whose=whose)


def _count_error(count: int) -> ValueError:
    return ValueError(f"Iterating the values gave other than the {count} of len()")


def _written_in_place_error() -> ValueError:
    return ValueError("The builder was written while it recorded a nested table")
