import builtins
from collections.abc import Buffer, Iterable, Iterator, Sequence
from itertools import accumulate
from struct import error as StructError, pack
from typing import Any, Self, cast

from . import structs
from .constants import SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64
from .elements import (
    as_elements,
    as_float16_elements,
    bool_bytes,
    little_endian_bytes,
    str_vector_error,
    struct_count,
)
from .errors import BuildError, describe_int
from .fixed_fields import FixedFields
from .float16 import float16_bytes
from .layout import (
    ALIGNMENTS,
    MAX_LENGTHS,
    OFFSET_SIZES,
    OFFSET_TYPES,
    TableLayout,
    alignment_error,
    header_length,
)
from .structs import OFFSET_CODES, OFFSET_STRUCTS
from .types import ElementSize, OffsetSize, OffsetType, TypeCode

# The scalars' Structs, assigned rather than imported, as in table_reader.py,
# so that their methods' calls specialize
int8, uint8 = structs.int8, structs.uint8
int16, uint16 = structs.int16, structs.uint16
int32, uint32 = structs.int32, structs.uint32
int64, uint64 = structs.int64, structs.uint64
float32, float64 = structs.float32, structs.float64

# Zeros by their number: those that pad a field to its alignment, and those
# that hold the offsets of a nested table of up to 16 fields until they're
# written. Appending them rather than a new bytes() made writing a vector of
# 100 tables that each nest another 5% faster.
_ZEROS = tuple(bytes(length) for length in range(16 * SIZEOF_32 + 1))

# What struct raises for a value or slot that it can't write: struct.error for
# an integer out of range or a slot past the bytes, OverflowError for a float
# too large for a float32, and for a slot beyond a C ssize_t, which
# pack_into() raises as IndexError in Python 3.14. A value's own __index__()
# may raise one of them too, which the setters can't tell from struct's, so
# they raise ValueError for it as well, and the native ones do the same.
_PACK_ERRORS = (StructError, OverflowError, IndexError)

# What set_fields() and write_table() fall back to the setters for: what
# struct raises, and the UnicodeEncodeError of a lone surrogate in a string
_FIELD_ERRORS = (*_PACK_ERRORS, UnicodeEncodeError)


class TableWriter:
    """Writes a table forward, appending each field to its bytes as it's set,
    for code that knows a table's fields as it writes them, such as the code
    that tafla-gen generates. Unlike ``TableBuilder``, it doesn't record the
    fields first, which takes most of a small table's time.

    Fields are set in order, each with its index in its table. A nested table
    follows its parent's ``set_table()``, between ``start_table()`` and
    ``end_table()``; the items of a vector follow its ``set_vector()`` the same
    way, each followed by ``set_item_end()``, which writes where it ends. A
    vector whose items are aligned starts with ``set_vector_aligned()``
    instead, and each item is followed by ``set_item_end_aligned()``, which
    pad the items. A nested table or item of another offset type than its
    parent's lies between ``start_table_with_offset_type()`` and
    ``end_table_with_offset_type()`` instead, or is written whole by
    ``write_table_with_offset_type()`` or
    ``write_array_table_with_offset_type()``. Each field's offset is written
    as the writer reaches the field. ``TableBuilder`` writes through a writer
    too, once it has recorded its fields and counted their length, so the two
    write the same bytes for the same fields, and convert arrays, strings and
    structs the same way, with the same errors: a struct that isn't a
    C-contiguous buffer raises ``TypeError``.

    An array from a list or tuple of ``int``, ``float`` and ``bool`` values
    holds them as they are at one moment, whatever another thread does to the
    list meanwhile, except from the pure-Python writer on a free-threaded
    build, as ``tafla``'s documentation describes. Values of other types,
    such as a subclass of ``float``, may run Python code as they're
    converted, while another thread changes the list.

    ``set_fields()`` writes a table's leading fields whose offsets depend on no
    value, which a ``FixedFields`` describes, in one call: scalars, structs,
    tables nested with only those, and a string after them. ``write_table()``
    writes a nested table of only those fields whole, and
    ``write_array_table()`` one of such fields, if any, and then only arrays
    of numbers. They write the bytes that the setters would, and raise what
    they would.

    It's the target of the code that tafla-gen generates, whose calls follow
    from the schema, so it doesn't check them again: every field is set, in
    index order, each once, and each vector item is followed by its
    ``set_item_end()``. A field index outside its table, or an item outside its
    vector, writes an offset or end over another slot or field, so the table's
    bytes are undefined, though never outside them: a slot past them raises
    ``ValueError``. Without a sizer, the writer can't tell a field that wasn't
    set: ``bytes()`` returns a table without it, whose offset is 0. Nor can
    it tell an item or a count given to ``set_item_end_aligned()`` that isn't
    the item's or the vector's, which pads where the vector isn't padded, or
    doesn't where it is, so the table's length is another.
    Hand-written tables use ``TableBuilder``, which checks every field.

    The bytes grow as fields are appended, and ``bytes()`` returns a view of
    them, without copying them. While the view is held, a call that would
    change their length raises ``BufferError``, as a ``bytearray``'s does,
    and one that wouldn't writes as it would without the view, such as
    ``start_table(0)``, an empty struct's ``set_struct()``, or
    ``set_fields()`` for no leading fields. ``set_fields()`` and
    ``write_table()`` pack every value before they write any, and raise
    ``BufferError`` only once they have, so for values that can't be
    written they raise what the calls that they replace would.

    A table too long for the layout's ``offset_type`` raises ``BuildError``,
    from the setter whose offset or count doesn't fit, from ``start_table()``
    for slots that don't, or from ``bytes()``. A scalar setter that raised
    wrote nothing, but another setter that raised may have written part of
    its field, after which the writer is of no further use.
    """

    __slots__ = [
        "__data",
        "__header_size",
        "__length",
        "__max_length",
        "__origin",
        "__size",
        "__sized",
        "__slots",
        "__table",
    ]

    __size: OffsetSize

    def __init__(self, fields: int, layout: TableLayout = TableLayout.DEFAULT) -> None:
        """``fields`` is the number of fields of the table, and ``layout`` its
        header and offset type, which its readers must use too, with the
        version to write to the header when it has one.

        Raises ``BuildError`` if the header alone is longer than the layout
        addresses.
        """
        size = layout.offset_size()
        data = bytearray(header_length(fields, layout))

        # The offset size, the width of offsets, lengths and header slots
        self.__size = size
        self.__length = OFFSET_STRUCTS[size]
        self.__max_length = MAX_LENGTHS[size]
        self.__sized = layout.is_sized()
        self.__header_size = layout.header_size()
        self.__data = data
        # The start of the table being written, which its offsets count from,
        # and the position of its first offset, after the root's header
        self.__table = 0
        self.__slots = self.__header_size

        version = layout.version()
        if version is not None:
            self.__length.pack_into(data, size if self.__sized else 0, version)

    @classmethod
    def _checked(cls, fields: int, layout: TableLayout, capacity: int) -> Self:
        """Returns a writer as the constructor does, for arguments that
        ``TableBuilder``'s constructor checked already, without checking them
        again. The native writer reserves ``capacity`` bytes for the table.
        A ``bytearray`` has no reserve operation, so this one grows as it
        writes."""
        # The constructor's assignments, repeated, since a helper that both
        # called would add a call to the public constructor, which generated
        # code makes for every message. Without the checks, the builder wrote
        # its record 4% faster.
        writer = cls.__new__(cls)
        size = layout.offset_size()
        sized = layout.is_sized()
        header_size = layout.header_size()
        data = bytearray(header_size + fields * size)

        writer.__size = size
        writer.__length = OFFSET_STRUCTS[size]
        writer.__max_length = MAX_LENGTHS[size]
        writer.__sized = sized
        writer.__header_size = header_size
        writer.__data = data
        writer.__table = 0
        writer.__slots = header_size

        version = layout.version()
        if version is not None:
            writer.__length.pack_into(data, size if sized else 0, version)

        return writer

    # The conversions of arrays that TableBuilder makes when it records them,
    # as the array setters convert them. The native writer's convert an exact
    # list or tuple of ints, floats and bools natively, as its setters do,
    # and anything else through these.
    _as_elements = staticmethod(as_elements)
    _as_float16_elements = staticmethod(as_float16_elements)
    _bool_bytes = staticmethod(bool_bytes)

    @staticmethod
    def write_fields(
        fields: FixedFields,
        values: tuple[Any, ...],
        string: str = "",
    ) -> builtins.bytes:
        """Writes a table of only the fields that ``fields`` describes, a
        message's, in the layout that it was created with, from their
        ``values`` as ``set_fields()`` takes them, and ``string`` when they
        end with one, and returns its bytes, in one call. They're the bytes
        that ``TableWriter(fields, layout)``, ``set_fields()`` and ``bytes()``
        write, and it raises as they do.

        Raises ``TypeError`` if ``fields`` has no layout, as a nested table's
        doesn't.

        Generated code calls it to write a message of only such fields."""
        header = fields._header
        if header is None:
            raise TypeError("A nested table's fields have no layout to write")

        size, slots, sized, version = header
        # Packed in one call, then the string's bytes, after the header,
        # unless a value doesn't fit, which the writer's calls raise for
        try:
            if fields._string:
                encoded = string.encode()
                packed = fields._packers[size](*values, len(encoded))
            else:
                encoded = b""
                packed = fields._packers[size](*values)

            length = slots.size + len(packed) + len(encoded)
            if length <= MAX_LENGTHS[size]:
                if sized and version is not None:
                    packed = slots.pack(length, version) + packed
                elif sized:
                    packed = slots.pack(length) + packed
                elif version is not None:
                    packed = slots.pack(version) + packed
                return packed + encoded if encoded else packed
        except _FIELD_ERRORS:
            pass

        writer = TableWriter(fields._fields, cast(Any, fields._layout))
        writer.set_fields(fields, values, string)
        return builtins.bytes(writer.bytes())

    def bytes(self) -> memoryview[int]:
        """Returns a view of the table's bytes, without copying them. While
        it's held, a field that would change their length raises
        ``BufferError``, as a ``bytearray``'s does. ``memoryview(writer)``
        returns the same view.

        Raises ``BuildError`` if the table is longer than its layout addresses.
        """
        data = self.__data
        if len(data) > self.__max_length:
            raise self.__too_long(len(data))

        if self.__sized:
            self.__length.pack_into(data, 0, len(data))

        return memoryview(data)

    def __buffer__(self, flags: int, /) -> memoryview[int]:
        """Exports the view that ``bytes()`` returns, so that
        ``memoryview(writer)`` is ``writer.bytes()``"""
        return self.bytes()

    def _copy_table(self, table: Buffer) -> None:
        """Writes a table that was written already, from its bytes as they
        are, in place of the fields that ``start_table()`` and ``end_table()``
        would enclose: after its parent's ``set_table()``, or as a vector item
        before its ``set_item_end()``. ``TableBuilder`` copies the tables that
        it can't write in place with it: tables nested as bytes, builders that
        were written already, and builders whose layout has a header.
        Generated code writes every nested table in place, so it isn't
        public."""
        self.__data += table

    def start_table(self, fields: int) -> int:
        """Starts the fields of a nested table or vector item of ``fields``
        fields, after its parent's ``set_table()`` or ``set_vector()``, and
        returns the parent's start, which ``end_table()`` takes back.

        Raises ``BuildError`` if the table's slots alone are longer than the
        layout addresses, as the constructor raises for the root's header,
        rather than allocating them.
        """
        parent = self.__table
        data = self.__data

        self.__table = self.__slots = len(data)
        slots = fields * self.__size
        data += _ZEROS[slots] if slots < len(_ZEROS) else self.__zeros(slots)

        return parent

    def start_table_with_offset_type(
        self, fields: int, offset_type: OffsetType
    ) -> tuple[int, OffsetSize, int]:
        """Starts the fields of a nested table or vector item as
        ``start_table()`` does, for a table of ``offset_type``, which may be
        another than its parent's: its offsets, counts and item ends, and
        those of the tables that ``start_table()`` starts within it, are of
        that offset type until ``end_table_with_offset_type()`` ends it. It
        returns the parent's start and offset type, which that call takes
        back. The parent's own slots keep its offset type: the table's offset
        from ``set_table()``, and its end from ``set_item_end()``. The
        writer's offset type is the table's until that call, which
        ``bytes()`` follows.

        The writer has no sizer, so a setter raises ``BuildError`` when an
        offset, count or item end doesn't fit in ``offset_type``, and
        ``end_table_with_offset_type()`` when the table's last field makes it
        longer than ``offset_type`` addresses. The error holds the length of
        this table rather than the message's, and its offset type.

        Raises ``ValueError`` if ``offset_type`` isn't ``"uint8"``,
        ``"uint16"`` or ``"uint32"``, and ``BuildError`` if the table's slots
        alone are longer than it addresses.
        """
        try:
            size = OFFSET_SIZES[offset_type]
        except KeyError, TypeError:
            raise ValueError(f"{offset_type!r} isn't an offset type") from None

        parent = (self.__table, self.__size, self.__origin_of())
        self.__origin = len(self.__data)
        self.__use_offset_size(size)
        self.start_table(fields)

        return parent

    def end_table_with_offset_type(self, parent: tuple[int, OffsetSize, int]) -> None:
        """Ends the fields of the table that
        ``start_table_with_offset_type()`` started, and restores its parent's
        offset type.

        Raises ``BuildError`` if the table is longer than its offset type
        addresses, which only its last field's bytes can make it, since each
        setter checks the offset or count that it writes.
        """
        data = self.__data
        if len(data) - self.__table > self.__max_length:
            raise self.__too_long(len(data))

        table, size, origin = parent
        self.__origin = origin
        self.__use_offset_size(size)
        self.end_table(table)

    def __use_offset_size(self, size: OffsetSize) -> None:
        self.__size = size
        self.__length = OFFSET_STRUCTS[size]
        self.__max_length = MAX_LENGTHS[size]

    def __origin_of(self) -> int:
        """Where the length of a ``BuildError`` counts from: the start of the
        nearest table that was started with an offset type, or 0, the
        root's. Only ``start_table_with_offset_type()`` assigns it, so that
        a constructor, which every message calls, doesn't."""
        try:
            return self.__origin
        except AttributeError:
            return 0

    def __zeros(self, slots: int) -> builtins.bytes:
        """The zeros of ``slots`` bytes of a table's slots, more than
        ``_ZEROS`` holds, unless they're longer than the offset type
        addresses. Without the check, how bytes() fails for a count that
        no offset type addresses depends on the allocator and the count."""
        if slots > self.__max_length:
            raise self.__too_long(len(self.__data) + slots)

        return bytes(slots)

    def end_table(self, parent: int) -> None:
        """Ends the fields of the table that ``start_table()`` started"""
        self.__table = parent
        # Only the root starts at 0, and only its offsets follow a header
        self.__slots = self.__header_size if parent == 0 else parent

    # set_fields() and write_table() pack fields of fixed offsets in one call,
    # and fall back to the setters for a value that the Struct can't pack, so
    # that they raise what the setters raise, for the first field that can't
    # be written, after writing those before it. A lone surrogate in the
    # string falls back too, so that a scalar before it raises first. Each
    # packs and falls back itself, rather than through a shared helper, whose
    # call every table that they write would make.

    def set_fields(
        self, fields: FixedFields, values: tuple[Any, ...], string: str = ""
    ) -> None:
        """Writes the leading fields that ``fields`` describes, from their
        ``values`` in order, with a nested table's values in place of it, and
        ``string`` when they end with a string, as their setters would. It's
        called first, after the constructor or ``start_table()``, in place of
        those fields' setters, and the table's other fields follow with
        theirs.

        Generated code calls it for the messages and tables that start with
        such fields, and ``write_table()`` for nested tables of only those.
        Code written by hand calls the setters, or uses ``TableBuilder``."""
        pack = fields._packers[self.__size]
        try:
            if fields._string:
                encoded = string.encode()
                packed = pack(*values, len(encoded))
            else:
                encoded = b""
                packed = pack(*values)
        except _FIELD_ERRORS:
            self.__set_each(fields, iter(values), string)
            return

        # The packed fields start with the table's slots, which the
        # constructor or start_table() wrote as zeros
        data = self.__data
        data[self.__slots :] = packed
        data += encoded

    def write_table(
        self, fields: FixedFields, values: tuple[Any, ...], string: str = ""
    ) -> None:
        """Writes a nested table whose fields ``fields`` describes whole, from
        their ``values`` as ``set_fields()`` takes them, in place of
        ``start_table()``, their setters and ``end_table()``: after its
        parent's ``set_table()``, or as a vector item before its
        ``set_item_end()``."""
        pack = fields._packers[self.__size]
        try:
            if fields._string:
                encoded = string.encode()
                packed = pack(*values, len(encoded))
            else:
                encoded = b""
                packed = pack(*values)
        except _FIELD_ERRORS:
            parent = self.start_table(fields._fields)
            self.__set_each(fields, iter(values), string)
            self.end_table(parent)
            return

        data = self.__data
        data += packed
        data += encoded

    def write_array_table(self, fields: FixedFields, values: tuple[Any, ...]) -> None:
        """Writes a nested table of the fields that ``fields`` describes and the
        arrays after them, which are all its fields, from the fixed fields'
        values, as ``write_table()`` takes them, followed by each array, in
        place of ``start_table()``, their setters and ``end_table()``, and
        raises what they raise."""
        size = self.__size
        arrays = fields._arrays
        index = len(values) - len(arrays)
        data = self.__data
        table = len(data)
        try:
            data += fields._packers[size](*values[:index])
        except _FIELD_ERRORS:
            parent = self.start_table(fields._fields)
            self.__set_each(fields, iter(values[:index]), "")
            self.end_table(parent)

        # Each array as __set_array() writes it, with that method's steps
        # repeated here: calling it for each array, in a table that this
        # method would start and end for it, takes the time that one call for
        # the table saves. test_array_tables.py compares the two.
        max_length = self.__max_length
        pack, pack_into = self.__length.pack, self.__length.pack_into
        slot = table + len(fields._formats) * size
        for type_code, item_size in arrays:
            array = values[index]
            index += 1
            if type_code == "e":
                array = as_float16_elements(array)
            source = little_endian_bytes(type_code, as_elements(type_code, array))
            length = len(source)

            offset = len(data) - table
            padding = -(offset + size) % item_size
            if padding:
                data += _ZEROS[padding]
                offset += padding
            count = length // item_size
            if offset > max_length:
                raise self.__too_long(len(data))
            if count > max_length:
                raise self.__too_long(len(data) + size + length)

            pack_into(data, slot, offset)
            slot += size
            data += pack(count)
            data += source

    # The two calls below write a table of an offset type of its own whole.
    # They're methods of their own, rather than an argument of write_table()
    # and write_array_table(), so that a table of its parent's offset type,
    # as every table of a schema without narrow offset types is, runs what
    # it ran before them.

    def write_table_with_offset_type(
        self, fields: FixedFields, values: tuple[Any, ...], string: str = ""
    ) -> None:
        """Writes a nested table whose fields ``fields`` describes whole, as
        ``write_table()`` does, for a table of the offset type of the layout
        that ``fields`` was created with, which may be another than its
        parent's: in place of ``start_table_with_offset_type()``,
        ``set_fields()`` and ``end_table_with_offset_type()``. It writes the
        bytes that they write, and raises ``BuildError`` as they do, for a
        table longer than its offset type addresses, with that table's
        length and offset type. The writer's offset type is its parent's
        again when it returns.

        Raises ``TypeError`` if the layout of ``fields`` has a header, which
        only a message's has. Fields without a layout are a table of this
        table's offset type, as ``write_table()`` writes them, but checked
        against it.

        Generated code calls it to write such a table of an offset type of
        its own."""
        size = fields._item_size(self.__size)
        pack = fields._packers[size]
        limit = MAX_LENGTHS[size]
        encoded = b""
        count = 0
        try:
            if fields._string:
                encoded = string.encode()
                count = len(encoded)
                # An oversized count would fail after converting the values.
                packed = pack(*values, count) if count <= limit else None
            else:
                packed = pack(*values)
        except _FIELD_ERRORS:
            packed = None

        if packed is None:
            # The setters identify the field that couldn't be packed.
            parent = self.start_table_with_offset_type(
                fields._fields, OFFSET_TYPES[size]
            )
            self.__set_each(fields, iter(values), string)
            self.end_table_with_offset_type(parent)
            return

        # Packing has already converted the values, which may be single-use.
        length = len(packed) + count
        if length > limit:
            raise BuildError.too_long(
                index=None, length=length, offset_type=OFFSET_TYPES[size]
            )

        data = self.__data
        data += packed
        data += encoded

    def write_array_table_with_offset_type(
        self, fields: FixedFields, values: tuple[Any, ...]
    ) -> None:
        """Writes a nested table of the fields that ``fields`` describes and
        the arrays after them, as ``write_array_table()`` does, for a table
        of the offset type of the layout that ``fields`` was created with,
        which may be another than its parent's: in place of
        ``start_table_with_offset_type()``, the fields' setters and
        ``end_table_with_offset_type()``. It writes the bytes that they
        write, and raises what they raise: ``BuildError`` for an offset or
        count that doesn't fit the table's offset type, or for a last array
        that makes the table longer than it addresses, with that table's
        length and offset type. The writer's offset type is its parent's
        again when it returns, and the table's when it raises.

        Raises ``TypeError`` if the layout of ``fields`` has a header.

        Generated code calls it to write such a table of an offset type of
        its own."""
        size = fields._item_size(self.__size)
        data = self.__data
        parent, origin = self.__size, self.__origin_of()

        # The table's offset type and origin, as
        # start_table_with_offset_type() takes them, around the call that
        # writes a table of the writer's offset type
        self.__origin = table = len(data)
        self.__use_offset_size(size)
        self.write_array_table(fields, values)
        if len(data) - table > self.__max_length:
            raise self.__too_long(len(data))

        self.__origin = origin
        self.__use_offset_size(parent)

    def __set_each(
        self, fields: FixedFields, values: Iterator[Any], string: str
    ) -> None:
        """Writes the fields that ``fields`` describes with their setters, from
        ``values``, as they're written without ``FixedFields``"""
        for index, format in enumerate(fields._formats):
            if isinstance(format, FixedFields):
                # A table of fixed-size fields has no arrays to align
                self.set_table(index, 1)
                parent = self.start_table(format._fields)
                self.__set_each(format, values, "")
                self.end_table(parent)
            elif format == "?":
                self.set_uint8(index, 1 if next(values) else 0)
            elif format in _SETTERS:
                _SETTERS[format](self, index, next(values))
            else:
                self.set_struct(index, next(values))

        if fields._string:
            self.set_string(len(fields._formats), string)

    # The scalar setters are written out, with the offset's write, since a
    # shared helper's call made writing a Point a fifth slower. struct raises
    # _PACK_ERRORS, none of which is a ValueError, and __scalar_error() turns
    # them into ValueError. It's the offset that doesn't fit when the table
    # is longer than its offset type addresses. Each packs its value before
    # it writes the offset, so a setter that raises writes nothing.

    def set_int8(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = int8.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_uint8(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = uint8.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_int16(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = int16.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_uint16(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = uint16.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_int32(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = int32.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_uint32(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = uint32.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_int64(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = int64.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_uint64(self, index: int, value: int) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = uint64.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_float16(self, index: int, value: float) -> None:
        """Writes ``value`` rounded to the nearest float16, ties to even, as
        ``SPEC.md`` describes: a magnitude of 65,520 or more as the infinity of
        its sign, and a NaN as the quiet NaN of its sign. The float is rounded
        once, straight to a float16."""
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = float16_bytes(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_float32(self, index: int, value: float) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = float32.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    def set_float64(self, index: int, value: float) -> None:
        data = self.__data
        offset = len(data) - self.__table
        try:
            packed = float64.pack(value)
            self.__length.pack_into(data, self.__slots + index * self.__size, offset)
        except _PACK_ERRORS as error:
            raise self.__scalar_error(value, offset, error) from error

        data += packed

    # Each array is converted as TableBuilder converts it: a contiguous buffer
    # of the field's element type is copied as bytes, and anything else, such
    # as a list, converted as array() converts an iterable, which raises
    # OverflowError for an integer out of range and TypeError for a value of
    # another type, and converts a float past float32's range to an infinity.

    def set_int8_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "b", SIZEOF_8, values)

    def set_uint8_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "B", SIZEOF_8, values)

    def set_int16_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "h", SIZEOF_16, values)

    def set_uint16_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "H", SIZEOF_16, values)

    def set_int32_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "i", SIZEOF_32, values)

    def set_uint32_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "I", SIZEOF_32, values)

    def set_int64_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "q", SIZEOF_64, values)

    def set_uint64_array(self, index: int, values: Buffer | Iterable[int]) -> None:
        self.__set_array(index, "Q", SIZEOF_64, values)

    def set_float16_array(self, index: int, values: Buffer | Iterable[float]) -> None:
        """Writes an array of float16s. A contiguous buffer of float16s in the
        host's byte order, such as a numpy float16 array, is copied as its
        bytes; anything else is converted as ``array("d", values)`` converts
        it, and each float rounded as ``set_float16()`` rounds it."""
        elements = as_float16_elements(values)
        self.__set_array(index, "e", SIZEOF_16, elements)

    def set_float32_array(self, index: int, values: Buffer | Iterable[float]) -> None:
        self.__set_array(index, "f", SIZEOF_32, values)

    def set_float64_array(self, index: int, values: Buffer | Iterable[float]) -> None:
        self.__set_array(index, "d", SIZEOF_64, values)

    def set_bool_array(self, index: int, values: Iterable[bool]) -> None:
        """Writes an array of bools as a ``uint8`` array: 1 for each value
        that's true, as ``bool()`` takes it, and 0 for each that's false. A
        value whose truth can't be taken raises its error, before anything
        is written."""
        elements = bool_bytes(values)

        self.__start_array(index, len(elements), len(elements), SIZEOF_8)
        self.__data += elements

    def set_string(self, index: int, string: str) -> None:
        """Writes ``string`` as UTF-8. Raises ``UnicodeEncodeError``, a
        ``ValueError``, if it has a lone surrogate, which UTF-8 can't encode."""
        encoded = string.encode()

        self.__set_offset(index)
        self.__set_count(len(encoded), len(encoded))
        self.__data += encoded

    def _set_encoded_string(self, index: int, encoded: builtins.bytes) -> None:
        """Writes a string that's encoded as UTF-8 already, as ``set_string()``
        writes it. ``TableBuilder`` encodes a string outside ASCII when it's
        set, to count its bytes, and writes them with it. Generated code
        writes strings with ``set_string()``, so it isn't public, and this
        repeats its write rather than ``set_string()`` calling it, which would
        add a call to every string that the generated code writes."""
        self.__set_offset(index)
        self.__set_count(len(encoded), len(encoded))
        self.__data += encoded

    def set_string_vector(self, index: int, strings: Sequence[str]) -> None:
        """Writes a vector of strings: its count, the end of each string from
        the vector's position, and then each string as UTF-8, one after
        another, which lets readers find any string without reading the
        others.

        Raises ``UnicodeEncodeError``, a ``ValueError``, if a string has a
        lone surrogate, which UTF-8 can't encode, ``TypeError`` for a
        ``str``, which is a sequence of its characters, and ``ValueError`` if
        iterating ``strings`` gives more or fewer than their ``len()``, each
        having written nothing.
        """
        if isinstance(strings, str):
            raise str_vector_error()

        # The joined strings are ASCII only when each string is, whose UTF-8
        # is then as long as it is, and they're encoded at once. Any other
        # strings are encoded one by one, for their lengths, and so are those
        # whose first string isn't ASCII, without joining them first. Encoding
        # the strings of ASCII at once made writing the benchmarks' lists of
        # 10 to 10,000 of them take 0.58 to 0.88 times as long, in CPython
        # 3.14, and joining those of 3-byte characters first 1.07 to 1.17
        # times, which checking the first string spares them.
        #
        # Encoding one by one raises the error of the first item that can't
        # be encoded, as the native writer does, so an item that isn't a str
        # leaves the strings to it. The first string is found by iterating,
        # as the native writer iterates, rather than by index, which a
        # sequence whose len() isn't its number of items may not have.
        for first in strings:
            break
        else:
            first = ""
        if str.isascii(first):
            try:
                joined = "".join(strings)
            except TypeError:
                joined = None
            if joined is not None and joined.isascii():
                lengths = map(len, strings)
                self.__set_strings(index, len(strings), lengths, joined.encode())
                return

        each = list(map(str.encode, strings))
        self.__set_strings(index, len(strings), map(len, each), b"".join(each))

    def _set_encoded_string_vector(
        self, index: int, strings: list[builtins.bytes]
    ) -> None:
        """Writes a vector of strings that are encoded as UTF-8 already, as
        ``set_string_vector()`` writes it. ``TableBuilder`` encodes strings
        outside ASCII when they're set, to count their bytes, and writes them
        with it, as ``_set_encoded_string()`` writes a string. Generated code
        writes vectors of strings with ``set_string_vector()``, so it isn't
        public."""
        self.__set_strings(index, len(strings), map(len, strings), b"".join(strings))

    def __set_strings(
        self,
        index: int,
        count: int,
        lengths: Iterable[int],
        encoded: builtins.bytes,
    ) -> None:
        """Writes a vector of ``count`` strings of these UTF-8 ``lengths``,
        whose bytes ``encoded`` holds one after another: its offset, its count
        and ends, packed in one call, and the strings. A count or an end that
        doesn't fit raises before anything is written."""
        size = self.__size
        # The ends, after the count in place of the first string's start,
        # which they count from
        head = list(accumulate(lengths, initial=(count + 1) * size))
        if len(head) != count + 1:
            raise _items_error(count, len(head) - 1)
        head[0] = count
        try:
            packed = pack(f"<{count + 1}{OFFSET_CODES[size]}", *head)
        except StructError as error:
            length = len(self.__data) + (count + 1) * size + len(encoded)
            raise self.__too_long(length) from error

        self.__set_offset(index)
        data = self.__data
        data += packed
        data += encoded

    def set_absent(self, index: int) -> None:
        """Writes field ``index`` as absent: an offset of 0 and no value, which
        a reader finds by comparing the field's offset, from
        ``TableReader.root_offset()``, with 0, or one from ``field_offset()``
        with the nested table's position, before it reads the field. Only a
        format whose readers make that check for the field, such as code that
        tafla-gen generates from a schema that declares it optional, can leave
        it out."""
        # The slots are zeros until they're written, but 0 is written as any
        # offset is, so that an index outside the table raises as it does for
        # the other setters
        try:
            self.__length.pack_into(self.__data, self.__slots + index * self.__size, 0)
        except _PACK_ERRORS as error:
            raise self.__slot_error(0, error) from error

    def set_struct(self, index: int, data: Buffer) -> None:
        """Writes a struct field from its bytes: its scalars, little-endian, one
        after another, without padding. A ``struct.Struct`` with a ``<`` format
        packs them."""
        self.__set_offset(index)
        self.__data += data

    def set_struct_array(
        self, index: int, data: Buffer, size: int, alignment: ElementSize
    ) -> None:
        """Writes an array of structs of ``size`` bytes each, from their bytes
        one after another, padded so that they start at a multiple of
        ``alignment`` from the start of the table.

        Raises ``BuildError`` if ``size`` is less than 1 or ``data`` isn't a
        whole number of structs, and ``ValueError`` if ``alignment`` isn't 1,
        2, 4 or 8.
        """
        byte_length = memoryview(data).nbytes
        count = struct_count(byte_length, size)
        if type(alignment) is not int or alignment not in ALIGNMENTS:
            raise alignment_error(alignment)

        self.__start_array(index, count, byte_length, alignment)
        self.__data += data

    def set_table(self, index: int, alignment: ElementSize) -> None:
        """Writes the offset of a nested table, padded to start at a multiple
        of ``alignment``, whose fields then follow between ``start_table()``
        and ``end_table()``.

        Raises ``ValueError`` if ``alignment`` isn't 1, 2, 4 or 8.
        """
        # Checked inline, as in set_struct_array(), rather than by
        # padding_to(), whose call made writing a vector of 100 tables that
        # each nest another 3% slower. The type comes first, since 2.0 is in
        # ALIGNMENTS and a list isn't hashable.
        if type(alignment) is not int or alignment not in ALIGNMENTS:
            raise alignment_error(alignment)

        # Padded and its offset written inline too, as __pad() and
        # __set_offset() do, since every nested table and vector item calls
        # it: the calls made writing the vector of 100 tables 3% slower
        data = self.__data
        table = self.__table
        padding = (table - len(data)) % alignment
        if padding:
            data += _ZEROS[padding]
        try:
            self.__length.pack_into(
                data, self.__slots + index * self.__size, len(data) - table
            )
        except _PACK_ERRORS as error:
            raise self.__slot_error(len(data) - table, error) from error

    def set_vector(self, index: int, count: int) -> int:
        """Writes the offset and count of a vector of ``count`` tables, whose
        items then follow, each between ``start_table()`` and ``end_table()``
        and then ``set_item_end()``. Returns the vector's position, which
        ``set_item_end()`` takes."""
        self.__set_offset(index)

        vector = len(self.__data)
        ends = count * self.__size
        self.__set_count(count, ends)
        self.__data += bytes(ends)

        return vector

    def set_vector_aligned(self, index: int, count: int, alignment: ElementSize) -> int:
        """Writes the offset and count of a vector of ``count`` tables as
        ``set_vector()`` does, for a vector whose items each start at a
        multiple of ``alignment`` from the start of the table that holds it,
        so that the arrays of every item can be read in place. Each item is
        then followed by ``set_item_end_aligned()`` rather than
        ``set_item_end()``. Returns the vector's position, which that call
        takes.

        It pads before the count, so that the first item, which follows the
        count and the ``count`` ends, is aligned, and writes no padding for
        an empty vector. The writer has no sizer to count the padding with,
        as the other runtimes' ``add_vector()`` and ``add_table()`` do: it
        appends the zeros, here and in ``set_item_end_aligned()``, and
        checks the offsets, ends and lengths that follow them as it checks
        any other, so padding that makes the table too long for its offset
        type raises ``BuildError`` from the call whose value doesn't fit.

        Raises ``ValueError`` if ``alignment`` isn't 1, 2, 4 or 8. An
        alignment of 1 writes what ``set_vector()`` does.
        """
        if type(alignment) is not int or alignment not in ALIGNMENTS:
            raise alignment_error(alignment)

        if count:
            self.__pad(len(self.__data) + (count + 1) * self.__size, alignment)

        return self.set_vector(index, count)

    def set_item_end_aligned(
        self, vector: int, item: int, count: int, alignment: ElementSize
    ) -> None:
        """Writes the end of item ``item`` of a vector of ``count`` items that
        ``set_vector_aligned()`` started, which was just written, after the
        zeros that pad the next item to ``alignment``, so that the end is
        where the next item starts. The last item is followed by no padding.

        Raises ``ValueError`` if ``alignment`` isn't 1, 2, 4 or 8.
        """
        if type(alignment) is not int or alignment not in ALIGNMENTS:
            raise alignment_error(alignment)

        if item + 1 < count:
            self.__pad(len(self.__data), alignment)

        self.set_item_end(vector, item)

    def set_item_end(self, vector: int, item: int) -> None:
        """Writes the end of item ``item`` of the vector, which was just
        written"""
        data = self.__data
        try:
            self.__length.pack_into(
                data, vector + (item + 1) * self.__size, len(data) - vector
            )
        except _PACK_ERRORS as error:
            raise self.__slot_error(len(data) - vector, error) from error

    def set_vector_tables(
        self, index: int, fields: FixedFields, items: Sequence[tuple[Any, ...]]
    ) -> None:
        """Writes field ``index`` as a vector of tables whose fields ``fields``
        describes whole, one for each of ``items``, as ``set_vector()``,
        ``write_table()`` for each item and ``set_item_end()`` write it. Each
        item is a table's values as ``write_table()`` takes them, followed by
        its string when ``fields`` ends with one: the tuple that
        ``TableReader.get_fields()`` returns.

        Raises ``ValueError`` if iterating ``items`` gives more or fewer than
        their ``len()``, after which the table is undefined.

        Items whose ``fields`` has a layout are tables of its offset type,
        which each item is checked against as
        ``end_table_with_offset_type()`` checks it, while the vector's count
        and ends are of this table's.

        Generated code calls it to write a vector of such tables."""
        if fields._layout is not None:
            size = fields._item_size(self.__size)
            if size != self.__size:
                self.__set_vector_tables_of(size, index, fields, items)
                return

        count = len(items)
        vector = self.set_vector(index, count)
        has_string = fields._string
        pack = fields._packers[self.__size]
        data = self.__data

        # write_table()'s packing, inline, which saves a call for each item
        item = -1
        for item, values in enumerate(items):
            if has_string:
                table, string = values[:-1], values[-1]
            else:
                table, string = values, ""
            try:
                if has_string:
                    encoded = string.encode()
                    packed = pack(*table, len(encoded))
                else:
                    encoded = b""
                    packed = pack(*table)
            except _FIELD_ERRORS:
                self.write_table(fields, table, string)
            else:
                data += packed
                data += encoded

            self.set_item_end(vector, item)

        # A sequence whose len() isn't its number of items has ends over its
        # items, or ends left at 0, and the table is undefined
        if item + 1 != count:
            raise _items_error(count, item + 1)

    def __set_vector_tables_of(
        self,
        size: OffsetSize,
        index: int,
        fields: FixedFields,
        items: Sequence[tuple[Any, ...]],
    ) -> None:
        """Writes a vector as ``set_vector_tables()`` does, of tables of the
        offset size ``size``, which isn't this table's"""
        count = len(items)
        vector = self.set_vector(index, count)
        has_string = fields._string
        pack = fields._packers[size]
        max_length = MAX_LENGTHS[size]
        data = self.__data

        item = -1
        for item, values in enumerate(items):
            if has_string:
                table, string = values[:-1], values[-1]
            else:
                table, string = values, ""
            encoded = b""
            try:
                if has_string:
                    encoded = string.encode()
                    packed = pack(*table, len(encoded))
                else:
                    packed = pack(*table)
            except _FIELD_ERRORS:
                packed = None

            if packed is not None and len(packed) + len(encoded) <= max_length:
                data += packed
                data += encoded
            else:
                # The setters raise for the value that can't be written, or
                # for the item's length, between the calls that check it
                parent = self.start_table_with_offset_type(
                    fields._fields, OFFSET_TYPES[size]
                )
                self.__set_each(fields, iter(table), string)
                self.end_table_with_offset_type(parent)

            self.set_item_end(vector, item)

        if item + 1 != count:
            raise _items_error(count, item + 1)

    def __set_array(
        self,
        index: int,
        type_code: TypeCode,
        item_size: ElementSize,
        values: Buffer | Iterable[float],
    ) -> None:
        source = little_endian_bytes(type_code, as_elements(type_code, values))

        self.__start_array(index, len(source) // item_size, len(source), item_size)
        self.__data += source

    def __start_array(
        self, index: int, count: int, byte_length: int, alignment: ElementSize
    ) -> None:
        """Pads the array so that its ``byte_length`` bytes of elements, after
        the count, are aligned, and writes its offset and count"""
        self.__pad(len(self.__data) + self.__size, alignment)
        self.__set_offset(index)
        self.__set_count(count, byte_length)

    def __pad(self, position: int, alignment: ElementSize) -> None:
        """Pads so that ``position`` lies at a multiple of ``alignment`` from
        the start of the table. The setters check a caller's alignment, and
        an array's is its element size.
        """
        padding = (self.__table - position) % alignment
        if padding:
            self.__data += _ZEROS[padding]

    def __set_offset(self, index: int) -> None:
        """Writes the offset of field ``index``, which is the table's end"""
        data = self.__data
        try:
            self.__length.pack_into(
                data, self.__slots + index * self.__size, len(data) - self.__table
            )
        except _PACK_ERRORS as error:
            raise self.__slot_error(len(data) - self.__table, error) from error

    def __set_count(self, count: int, byte_length: int) -> None:
        """Appends a count or length, as wide as the offsets, of the
        ``byte_length`` bytes that follow it"""
        try:
            self.__data += self.__length.pack(count)
        except StructError as error:
            length = len(self.__data) + self.__size + byte_length
            raise self.__too_long(length) from error

    def __scalar_error(self, value: float, offset: int, error: Exception) -> ValueError:
        if offset > self.__max_length:
            return self.__too_long(len(self.__data))

        return ValueError(f"Can't write {value!r} at {len(self.__data)}: {error}")

    def __slot_error(self, value: int, error: Exception) -> ValueError:
        """The error of an offset or item end that wasn't written: one too
        large for the offset type, or one whose slot lies outside the bytes,
        which only an index or item that isn't its own has"""
        if value > self.__max_length:
            return self.__too_long(len(self.__data))

        return ValueError(
            f"Can't write {describe_int(value)} in a slot outside the table: {error}"
        )

    def __too_long(self, length: int) -> BuildError:
        """The error of a table whose fields make it ``length`` bytes, too long
        for its offset type, which an offset, count or item end then doesn't
        fit in. The writer doesn't count fields, so it names none."""
        offset_type = OFFSET_TYPES[self.__size]
        return BuildError.too_long(
            index=None, length=length - self.__origin_of(), offset_type=offset_type
        )


def _items_error(length: int, count: int) -> ValueError:
    """The error of items whose ``len()`` was ``length``, but which iterating
    gave ``count`` of"""
    return ValueError(f"The items' len() is {length}, but iterating them gave {count}")


# The setter of each scalar's struct format code, which FixedFields describes
# a field by
_SETTERS = {
    "b": TableWriter.set_int8,
    "B": TableWriter.set_uint8,
    "h": TableWriter.set_int16,
    "H": TableWriter.set_uint16,
    "i": TableWriter.set_int32,
    "I": TableWriter.set_uint32,
    "q": TableWriter.set_int64,
    "Q": TableWriter.set_uint64,
    "e": TableWriter.set_float16,
    "f": TableWriter.set_float32,
    "d": TableWriter.set_float64,
}
