from collections.abc import Buffer, Callable, Collection, Iterable, Iterator, Sequence
from itertools import chain, repeat
from typing import Any, Final

from .constants import SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64
from .elements import byte_view, str_vector_error, struct_count
from .errors import BuildError
from .implementation import TableLayout, TableReader, TableWriter
from .layout import ALIGNMENTS, MAX_LENGTHS, alignment_error, header_length, padding_to
from .types import ElementSize, OffsetSize

type _Write = Callable[..., object]

# A field as the builder records it: the TableWriter setter that writes it,
# the alignment that it's padded to, and its value
type _Record = tuple[_Write, ElementSize, Any]

# TableBuilder.MAX_IN_PLACE_DEPTH, read as a global where it's checked.
# Writing a table recurses through one to three Python frames for each table
# that it lies within: one for a table recorded in place, two for an item of
# a vector recorded in place or a builder nested with set_table(), and three
# for a builder that is a vector's item. So writing tables 128 deep takes at
# most 384 frames. Recording them in place takes at most as many, counting
# the setter, the caller's fill and, for long vectors of one-field items,
# __record_single_fields(). CPython allows 1,000 by default.
_MAX_DEPTH = 128

# The writer's setters of the fields that take more than their index and
# value, which __write_fields() and __write_vector() recognize by identity
_SET_STRUCT_ARRAY = TableWriter.set_struct_array
_SET_TABLE = TableWriter.set_table
_SET_VECTOR = TableWriter.set_vector

# The alignment that a table recorded in place starts from, as a builder's
# does, before any field needs one. It's declared rather than inferred, so
# that a type checker takes the table's alignment after fill() sets its
# fields for any of them, rather than for 1.
_UNALIGNED: ElementSize = SIZEOF_8

# The writer's constructor for arguments that the builder's own constructor
# checked, bound once. The native writer reserves the length that the
# builder counted, including the fields.
_checked_writer = TableWriter._checked

# The writer's conversions of arrays, which the array setters make when
# they're called, bound once. The native writer's convert an exact list or
# tuple of ints, floats or bools natively, into bytes that the builder owns,
# as its setters write one, and with the pure-Python ones, as array() does.
_as_elements = TableWriter._as_elements
_as_float16_elements = TableWriter._as_float16_elements
_bool_bytes = TableWriter._bool_bytes


class _SingleFields:
    """One field per vector item. Keep just the values while the setter and
    alignment stay the same. From the first change on, keep flat triples
    of setter, alignment and value, so even a change on the last item
    leaves the earlier items as they are.
    """

    __slots__ = ("__alignment", "__rest", "__values", "__write")

    def __init__(
        self, write: _Write, alignment: ElementSize, values: list[Any], rest: list[Any]
    ) -> None:
        self.__write = write
        self.__alignment = alignment
        self.__values = values
        self.__rest = rest

    def __len__(self) -> int:
        return len(self.__values) + len(self.__rest) // 3

    def __iter__(self) -> Iterator[_Record]:
        same = zip(repeat(self.__write), repeat(self.__alignment), self.__values)
        if not self.__rest:
            return same

        # Each step of zip takes three consecutive entries of one iterator.
        rest = iter(self.__rest)
        return chain(same, zip(rest, rest, rest))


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

    Builders nest in one another at any depth. Writing recurses into each
    table that a table lies within, so a builder nested where it would make
    more than ``MAX_IN_PLACE_DEPTH`` tables one within another, counting its
    own nested tables and the table that it's set in, is written into its
    bytes when it's set, and they're copied as they are. Tables recorded in
    place, whose depth is the caller's own recursion through their fills,
    nest at most that deep: a table recorded deeper raises ``BuildError``.
    """

    MAX_IN_PLACE_DEPTH: Final = _MAX_DEPTH
    """The most tables that a builder and the tables recorded in place in it
    nest one within another, the builder's own included: its own table is
    level 1, a table recorded in it with ``set_table_in_place()``, or the
    items of a vector with ``set_vector_in_place()``, level 2, and each table
    recorded in place in one of them another level. A builder nested in a
    table at level ``n`` adds the levels of its own tables to ``n``, and is
    written into its bytes when it's set if that makes more than this many.
    Writing then recurses into at most this many tables, three Python frames
    each at most, within CPython's default recursion limit of 1,000 frames.
    """

    __slots__ = [
        "__alignment",
        "__depth",
        "__fields",
        "__layout",
        "__level",
        "__max_length",
        "__offset",
        "__records",
        "__size",
        "__written",
    ]

    __size: OffsetSize
    __alignment: ElementSize
    # The level of the table whose fields are recorded: 1 for the builder's
    # own, and one more for each table recorded in place that it lies within
    __level: int
    # How many tables writing this one recurses into, one within another,
    # this one included: the level of the deepest table nested in it, where a
    # builder nested in a table at level n adds its own depth to n, and bytes,
    # and builders written already, add none, since they're copied as they
    # are. It's at most MAX_IN_PLACE_DEPTH, since a nested builder that would
    # make it deeper is written when it's set, and nested as its bytes.
    __depth: int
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
        check it with ``TableReader.version()`` before reading any field.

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
        self.__level = 1
        self.__depth = 1

    def finalize(self) -> TableReader:
        """Writes the table, once, and returns a ``TableReader`` that reads
        it; later calls return the same reader.

        Raises ``BuildError`` if fewer fields were set than the table holds,
        and ``ValueError`` if an array, struct or table given as a buffer
        changed its length since it was set so that the table's changed. A
        failed write leaves the builder unfinalized, with its fields set.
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
        prefix. Readers read a table without a header and of this table's
        offset type in place, with ``TableReader.field_offset()`` from the
        field's offset. One of another layout is read by a ``TableReader`` of
        its own, of the bytes from the field's position to its parent's end.

        A builder must have all its fields set. ``finalize()`` writes it
        straight into this table, without bytes of its own, with its own
        offset type. It can still be finalized or nested elsewhere too, since
        a complete builder doesn't change. A builder that was finalized
        already, or whose layout has a header, is finalized and copied
        instead.

        The nested table's arrays are aligned from its own start, so it's
        padded to start at a multiple of ``alignment``. For a builder, the
        default is the largest alignment of its arrays, of scalars and of
        structs, and of its nested tables, or 1 if it has neither. For bytes,
        the default of 4 suits tables of 8-, 16- and 32-bit elements; pass 8
        for a table with 64-bit arrays.

        A builder that would make more than ``MAX_IN_PLACE_DEPTH`` tables one
        within another, its own and this table's levels counted, is written
        into its bytes here rather than by ``finalize()``, once the field is
        known to fit, so its buffers are read now, and raise from here what
        they raise as it's written.

        Raises ``BuildError`` if the builder has fields left to set.
        """
        deep = None
        if isinstance(table, TableBuilder):
            byte_length = TableBuilder.__length_of(table)
            default_alignment = table.__alignment

            # The depth that nesting the builder makes this one, if deeper.
            # One written already is copied, as one written here is.
            depth = self.__level + table.__depth
            if depth <= self.__depth or table.__written is not None:
                depth = 0
            elif depth > _MAX_DEPTH:
                deep = table
                depth = 0
        else:
            byte_length = byte_view(table).nbytes
            default_alignment = SIZEOF_32
            depth = 0

        if alignment is None:
            alignment = default_alignment

        padding = padding_to(self.__offset, alignment)
        if deep is not None:
            # Written once it's known to fit, so that a setter that fails
            # leaves the builder unwritten
            self.__check_room(padding + byte_length)
            deep.bytes()
        self.__add_field(_SET_TABLE, table, byte_length, padding, alignment)
        self.__align_to(alignment)
        if depth:
            self.__depth = depth

    def set_vector(
        self,
        vector: Sequence[TableBuilder | Buffer],
        *,
        alignment: ElementSize = _UNALIGNED,
    ) -> None:
        """Writes a vector of tables, from their builders or their bytes, after
        the end of each, which lets readers find any item without reading the
        others. Builders must have all their fields set, and are written
        straight into this table as ``set_table()`` writes them, except for
        those finalized already and those whose layout has a header, which
        are finalized and copied. Items aren't padded by default.
        A builder that would make the tables nest too deep is written into
        its bytes here, as ``set_table()`` writes one, once every item is
        checked and the vector is known to fit.

        With an ``alignment`` of 2, 4 or 8, the vector is aligned: each item
        starts at a multiple of it from this table's start, so that readers
        can read the items' arrays of elements of up to that size in place.
        The vector is padded before its count, and each item but the last
        after its end, with zeros that count in the table's length, and this
        table is aligned to ``alignment`` in turn where ``set_table()`` nests
        its builder. Readers read the vector as any other.

        Raises ``BuildError`` if a builder has fields left to set, and
        ``ValueError`` unless ``alignment`` is one of the ``int`` values 1, 2,
        4 or 8.
        """
        # Skip validation only for the default object. True and 1.0 also
        # compare equal to 1. A distinct int of value 1 works through
        # __set_aligned_vector() too.
        if alignment is not _UNALIGNED:
            self.__set_aligned_vector(vector, alignment)
            return

        # Each item is counted here, rather than by __length_of(), and bytes
        # by their length, rather than by a view of them: in CPython 3.14,
        # with the native classes, recording and writing a vector of 5,000
        # tables of 32 B took 0.36 of the time so given as bytes, and 0.95
        # given as builders. Checking for builders first made bytes take 0.43
        items = tuple(vector)
        byte_length = self.__size * (1 + len(items))
        level = self.__level
        depth = self.__depth
        deep: list[TableBuilder] | None = None
        for item in items:
            if type(item) is bytes:
                byte_length += len(item)
            elif isinstance(item, TableBuilder):
                item.__assert_complete()
                byte_length += item.__offset

                # As set_table() nests a builder
                item_depth = level + item.__depth
                if item_depth > depth and item.__written is None:
                    if item_depth <= _MAX_DEPTH:
                        depth = item_depth
                    elif deep is None:
                        deep = [item]
                    else:
                        deep.append(item)
            else:
                byte_length += byte_view(item).nbytes

        if deep is not None:
            # As set_table() writes one, once every item is checked
            self.__check_room(byte_length)
            for item in deep:
                item.bytes()
        self.__add_field(_SET_VECTOR, items, byte_length)
        self.__depth = depth

    def __set_aligned_vector(
        self, vector: Sequence[TableBuilder | Buffer], alignment: ElementSize
    ) -> None:
        """Records a vector as ``set_vector()`` does, whose items each start
        at a multiple of ``alignment`` from the table's start"""
        if type(alignment) is not int or alignment not in ALIGNMENTS:
            raise alignment_error(alignment)

        items = tuple(vector)
        byte_length = self.__size * (1 + len(items))
        level = self.__level
        depth = self.__depth
        deep: list[TableBuilder] = []
        for item in items:
            # The padding before the item. The first item's is written before
            # the vector's count instead, which takes as many bytes, since
            # the count and the ends lie between the two.
            byte_length += -(self.__offset + byte_length) % alignment
            byte_length += TableBuilder.__length_of(item)

            # As set_vector() nests a builder
            if isinstance(item, TableBuilder) and item.__written is None:
                item_depth = level + item.__depth
                if item_depth > _MAX_DEPTH:
                    deep.append(item)
                elif item_depth > depth:
                    depth = item_depth

        if deep:
            self.__check_room(byte_length)
            for item in deep:
                item.bytes()
        self.__add_field(
            TableBuilder.__write_aligned_vector,
            (alignment, self.__size, items),
            byte_length,
            alignment=alignment,
        )
        self.__align_to(alignment)
        self.__depth = depth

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

        This call and ``fill`` together use two Python frames per level.
        Tables recorded in place nest at most ``MAX_IN_PLACE_DEPTH`` tables
        deep, this builder's own included. Recording a table any deeper
        raises ``BuildError`` before ``fill`` runs. Builders nested in them
        are written at any depth, as ``set_table()`` describes.

        Raises ``BuildError`` if the table would nest too deep, or if ``fill``
        leaves fields of the table unset, ``ValueError`` if it wrote the
        builder, or as the setters do, and passes on what ``fill`` raises,
        leaving the builder as it was either way.
        """
        if self.__written is not None:
            raise _finalized_error()

        index = len(self.__records)
        if index == self.__fields:
            raise _field_count_error(index)

        level = self.__level
        if level == _MAX_DEPTH:
            raise _too_deep_error(index)

        # Builders that fill nests may deepen the table: a failure restores
        # the depth, which nests builders set later
        depth = self.__depth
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
        self.__level = level + 1
        try:
            fill(self, *args)
            if len(table) != fields:
                raise _unset_fields_error(len(table), fields, "the nested table's")

            byte_length, alignment = self.__offset, self.__alignment
        except BaseException:
            self.__depth = depth
            raise
        finally:
            (
                self.__records,
                self.__fields,
                self.__offset,
                self.__alignment,
            ) = parent
            self.__level = level
            if self.__written is not None:
                self.__written = None
                self.__depth = depth
                raise _written_in_place_error()

        # Padded from its parent's length, as a nested builder is
        offset = self.__offset
        length = offset + (-offset % alignment) + byte_length
        if length > self.__max_length:
            self.__depth = depth
            raise self.__length_error(index, length)

        self.__records.append((_SET_TABLE, alignment, table))
        self.__offset = length
        if self.__depth <= level:
            self.__depth = level + 1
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
        them, and the two write the same bytes.

        Each item lies one level deeper than the table that holds the
        vector, with the same depth limit as ``set_table_in_place()``.
        This call and ``fill`` use two Python frames per level. Recording
        a long vector of one-field items takes a third frame.

        Raises ``BuildError`` if the vector's count makes the table too long,
        or if it has items and they would nest too deep (an empty vector
        nests no table), before any item is recorded, or if ``fill`` leaves
        an item's fields unset, ``ValueError`` if it wrote the builder or if
        iterating ``values`` gives more or fewer than their ``len()``, or as
        the setters do, and passes on what ``fill`` raises, leaving the
        builder as it was either way.
        """
        count = len(values)
        byte_length = self.__size * (1 + count)
        index = self.__check_room(byte_length)

        level = self.__level
        if level == _MAX_DEPTH and count:
            raise _too_deep_error(index)

        # Builders that fill nests may deepen the table: a failure restores
        # the depth, which nests builders set later
        depth = self.__depth
        parent = (
            self.__records,
            self.__fields,
            self.__offset,
            self.__alignment,
        )

        # Each item counts its length from its own start. Its fields can
        # raise __alignment, but the vector doesn't pad its items, so only
        # the parent's alignment needs restoring, once after the last item.
        self.__fields = fields
        self.__level = level + 1
        try:
            items: list[list[_Record]] | _SingleFields
            # Setting up the compact representation took 12% longer for 8
            # tables of one uint8 each in CPython 3.14 with the native
            # classes. At 64 it was 4% faster in 3.14 and about even in 3.15.
            if count >= 64 and fields == 1:
                items, length = self.__record_single_fields(values, fill, count)
                byte_length += length
            else:
                items = []
                header = fields * self.__size
                for value in values:
                    if len(items) == count:
                        raise _count_error(count)

                    item: list[_Record] = []
                    self.__records = item
                    self.__offset = header
                    fill(self, value)
                    if len(item) != fields:
                        raise _unset_fields_error(
                            len(item), fields, f"item {len(items)}'s"
                        )

                    byte_length += self.__offset
                    items.append(item)

                if len(items) != count:
                    raise _count_error(count)
        except BaseException:
            self.__depth = depth
            raise
        finally:
            (
                self.__records,
                self.__fields,
                self.__offset,
                self.__alignment,
            ) = parent
            self.__level = level
            if self.__written is not None:
                self.__written = None
                self.__depth = depth
                raise _written_in_place_error()

        length = self.__offset + byte_length
        if length > self.__max_length:
            self.__depth = depth
            raise self.__length_error(index, length)

        self.__records.append((_SET_VECTOR, SIZEOF_8, items))
        self.__offset = length
        if count and self.__depth <= level:
            self.__depth = level + 1

    def __record_single_fields[T](
        self,
        values: Collection[T],
        fill: Callable[[TableBuilder, T], object],
        count: int,
    ) -> tuple[_SingleFields, int]:
        """The fields of a long vector of one-field tables and the sum of
        their lengths. Reuse the list that fill() records into. A loop of
        its own keeps short vectors and tables of several fields from
        checking the representation for every item.
        """
        item: list[_Record] = []
        self.__records = item
        header = self.__size
        length = 0
        seen = 0

        first: _Write | None = None
        first_alignment: ElementSize = _UNALIGNED
        same: list[Any] = []
        rest: list[Any] = []

        for value in values:
            if seen == count:
                raise _count_error(count)

            self.__offset = header
            fill(self, value)
            if len(item) != 1:
                raise _unset_fields_error(len(item), 1, f"item {seen}'s")
            length += self.__offset

            record = item.pop()
            write, alignment, data = record
            if first is None:
                first, first_alignment = write, alignment

            if not rest and write is first and alignment == first_alignment:
                same.append(data)
            else:
                rest += record
            seen += 1

        if seen != count or first is None:
            raise _count_error(count)

        return _SingleFields(first, first_alignment, same, rest), length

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
        # Calling max() for each item made building and writing a vector
        # of 2,000 byte arrays 3% slower with the native classes in CPython 3.14.
        if alignment > self.__alignment:  # noqa: PLR1730
            self.__alignment = alignment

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
        # The table is unwritten here. Checking its field count directly
        # saved enough time on the small record to share __finish() below.
        if len(self.__records) != self.__fields:
            raise _unset_fields_error(len(self.__records), self.__fields, "the table's")

        writer = _checked_writer(self.__fields, self.__layout, self.__offset)
        self.__write_fields(writer, self.__records)

        return self.__finish(writer)

    def __finish(self, writer: TableWriter) -> memoryview[int]:
        """Checks the length before releasing the values, so that a buffer
        whose length changed since it was set can be restored and the write
        retried."""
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

    # __write_fields() writes the tables nested in this one by recursion, one
    # to three Python frames per level, which is CPython's cheapest stack: a
    # loop with a list of levels, as C++'s write_fields() has, took 5% to 20%
    # longer to write nested tables, since each level appended and popped
    # one. The setters bound the depth that it recurses to instead, at
    # MAX_IN_PLACE_DEPTH, by writing a nested builder that would go deeper
    # into its bytes when it's set, and rejecting a table recorded in place
    # deeper.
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
        items: tuple[TableBuilder | Buffer, ...] | list[list[_Record]] | _SingleFields,
    ) -> None:
        """Writes a vector of tables nested from builders or bytes, or of
        tables nested in place, from their records"""
        vector = writer.set_vector(index, len(items))

        # The setters create exact lists and tuples. Using isinstance() for
        # both took up to 4% longer on vectors of small vectors with the
        # native writer on CPython 3.14.
        item = 0
        if type(items) is list:
            for records in items:
                parent = writer.start_table(len(records))
                self.__write_fields(writer, records)
                writer.end_table(parent)
                writer.set_item_end(vector, item)
                item += 1
        elif type(items) is tuple:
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
        else:
            # The exact checks above leave subclasses in the inferred type.
            assert isinstance(items, _SingleFields)

            # As in __write_fields(), always at index 0. Calling it once per
            # item took 11% longer than the old representation for 2,000
            # uint8s. Checking for a vector in its loop slowed ordinary
            # records and the vector of 100 nested tables by 2% to 3%.
            for write, alignment, value in items:
                parent = writer.start_table(1)
                if write is _SET_TABLE:
                    writer.set_table(0, alignment)
                    if type(value) is list:
                        outer = writer.start_table(len(value))
                        self.__write_fields(writer, value)
                        writer.end_table(outer)
                    else:
                        self.__write_table(writer, value)
                elif write is _SET_VECTOR:
                    self.__write_vector(writer, 0, value)
                elif write is _SET_STRUCT_ARRAY:
                    data, size = value
                    writer.set_struct_array(0, data, size, alignment)
                else:
                    write(writer, 0, value)
                writer.end_table(parent)
                writer.set_item_end(vector, item)
                item += 1

    # An aligned vector is written by a function of its own, which
    # __write_fields() calls as it calls a setter of an index and a value, so
    # that writing the other fields, and a vector that isn't aligned, checks
    # for none more. Its value holds the offset size of the table that holds
    # the vector rather than the builder, which would otherwise be in a
    # reference cycle with its records.

    @staticmethod
    def __write_aligned_vector(
        writer: TableWriter,
        index: int,
        value: tuple[ElementSize, OffsetSize, tuple[TableBuilder | Buffer, ...]],
    ) -> None:
        """Writes a vector of tables nested from builders or bytes whose
        items are aligned, in a table of the offset size that ``value``
        holds between the alignment and the items"""
        alignment, size, items = value
        count = len(items)
        vector = writer.set_vector_aligned(index, count, alignment)

        for item, table in enumerate(items):
            if isinstance(table, TableBuilder):
                table.__write_as_item(writer, size)
            else:
                writer._copy_table(table)
            writer.set_item_end_aligned(vector, item, count, alignment)

    def __write_as_item(self, writer: TableWriter, size: OffsetSize) -> None:
        """Writes this builder into the writer of a table of the offset size
        ``size``, as ``__write_table()`` writes a builder into its own"""
        if self.__written is not None:
            writer._copy_table(self.bytes())
        elif self.__layout.header_size():
            own = _checked_writer(self.__fields, self.__layout, self.__offset)
            self.__write_fields(own, self.__records)
            writer._copy_table(self.__finish(own))
        elif self.__size == size:
            parent = writer.start_table(self.__fields)
            self.__write_fields(writer, self.__records)
            writer.end_table(parent)
        else:
            offsets = writer.start_table_with_offset_type(
                self.__fields, self.__layout.offset_type()
            )
            self.__write_fields(writer, self.__records)
            writer.end_table_with_offset_type(offsets)

    def __write_table(self, writer: TableWriter, table: TableBuilder | Buffer) -> None:
        """Writes a builder straight into the writer, between ``start_table()``
        and ``end_table()``, or between the calls that take and restore an
        offset type when its own is another than its parent's, unless it was
        finalized already or its layout has a header, which a table nested in
        the writer's doesn't. Those tables, and bytes, are copied, and a
        builder that wasn't written is written first, by a writer of its own.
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
        elif table.__written is not None:
            writer._copy_table(table.bytes())
        elif table.__layout.header_size():
            own = _checked_writer(table.__fields, table.__layout, table.__offset)
            table.__write_fields(own, table.__records)
            writer._copy_table(table.__finish(own))
        else:
            parent = writer.start_table_with_offset_type(
                table.__fields, table.__layout.offset_type()
            )
            table.__write_fields(writer, table.__records)
            writer.end_table_with_offset_type(parent)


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


def _too_deep_error(index: int) -> BuildError:
    return BuildError.too_deep(index=index, max_depth=_MAX_DEPTH)


def _written_in_place_error() -> ValueError:
    return ValueError("The builder was written while it recorded a nested table")
