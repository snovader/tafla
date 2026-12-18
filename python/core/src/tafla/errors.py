from enum import StrEnum
from typing import Self, override

from .types import OffsetType


class DecodeErrorKind(StrEnum):
    """What a ``DecodeError`` failed to read, named as the conformance suite
    names it"""

    OUT_OF_RANGE = "out-of-range"
    """A read of bytes outside the supplied bytes: ``position``,
    ``byte_length`` and ``available`` describe it"""

    INVALID_UTF8 = "invalid-utf8"
    """A string that isn't valid UTF-8: ``position`` is where its length
    lies, or where a string of a vector of strings starts"""

    ITEM_ENDS_BEFORE_START = "item-ends-before-start"
    """A vector item, or a string of a vector of strings, whose end lies
    before its start: ``position`` is where it starts, and ``end`` where its
    end says that it ends"""

    UNSUPPORTED_VERSION = "unsupported-version"
    """A header that carries format ``version``, which a reader of version
    ``supported`` can't read. ``TableReader`` doesn't compare versions: a
    reader raises it when ``TableReader.version()`` isn't its own."""

    VERSION_OUTSIDE_RANGE = "version-outside-range"
    """A header that carries format ``version``, which a reader of the
    versions from ``first`` to ``last`` can't read: a reader of a format
    whose later versions append fields, as tafla-gen generates for a message
    with a ``since`` attribute, which reads the tables of its earlier
    versions too"""


class DecodeError(ValueError):
    """Raised when bytes can't be read as the table, array, string or value
    that a read expects. Every read checks its range against the supplied bytes
    before it returns, so a truncated or corrupted buffer raises this rather
    than returning values from outside them. Strings must also be valid UTF-8.

    ``kind`` says what failed, and the attributes that its documentation names
    describe it; the others are ``None``. An error built from a message
    alone has no kind.

    Checks can't tell a value that was corrupted within range from a real one,
    such as an offset that points at another field. Formats that need that
    guarantee can add a checksum.

    It's a ``ValueError``, so existing handlers of that keep catching it.
    """

    def __init__(
        self,
        message: str,
        *,
        kind: DecodeErrorKind | None = None,
        position: int | None = None,
        byte_length: int | None = None,
        available: int | None = None,
        end: int | None = None,
        version: int | None = None,
        supported: int | None = None,
        first: int | None = None,
        last: int | None = None,
    ) -> None:
        super().__init__(message)
        self.__kind = kind
        self.__position = position
        self.__byte_length = byte_length
        self.__available = available
        self.__end = end
        self.__version = version
        self.__supported = supported
        self.__first = first
        self.__last = last

    @property
    def kind(self) -> DecodeErrorKind | None:
        """What failed, or ``None`` for an error built from a message alone"""
        return self.__kind

    @property
    def position(self) -> int | None:
        """Where the read, the string or the vector item starts"""
        return self.__position

    @property
    def byte_length(self) -> int | None:
        """The bytes that a read outside the supplied bytes reads"""
        return self.__byte_length

    @property
    def available(self) -> int | None:
        """The supplied bytes' length, for a read outside them"""
        return self.__available

    @property
    def end(self) -> int | None:
        """Where a vector item that ends before it starts ends"""
        return self.__end

    @property
    def version(self) -> int | None:
        """The format version that the header carries, which the reader
        doesn't read"""
        return self.__version

    @property
    def supported(self) -> int | None:
        """The format version that the reader reads, for
        ``UNSUPPORTED_VERSION``"""
        return self.__supported

    @property
    def first(self) -> int | None:
        """The first format version that the reader reads, for
        ``VERSION_OUTSIDE_RANGE``"""
        return self.__first

    @property
    def last(self) -> int | None:
        """The last format version that the reader reads, for
        ``VERSION_OUTSIDE_RANGE``"""
        return self.__last

    @classmethod
    def out_of_range(cls, position: int, byte_length: int, available: int) -> Self:
        """Returns the error of a read of ``byte_length`` bytes at
        ``position`` that leaves the ``available`` bytes, as every read of
        tafla and of the code that tafla-gen generates raises it. Building it
        doesn't fail for any position or length, however large. Its
        arguments are positional, as generated code has always passed them,
        unlike those of the factories that follow.
        """
        return cls(
            "Read exceeds the supplied buffer: "
            f"{describe_int(byte_length)} bytes at {describe_int(position)} "
            f"of {available}",
            kind=DecodeErrorKind.OUT_OF_RANGE,
            position=position,
            byte_length=byte_length,
            available=available,
        )

    @classmethod
    def invalid_utf8(cls, *, position: int) -> Self:
        """Returns the error of a string that isn't valid UTF-8, whose length
        lies at ``position``, or of a string of a vector of strings that
        starts there"""
        return cls(
            f"The string at {position} isn't valid UTF-8",
            kind=DecodeErrorKind.INVALID_UTF8,
            position=position,
        )

    @classmethod
    def item_ends_before_start(cls, *, position: int, end: int) -> Self:
        """Returns the error of a vector item that starts at ``position`` and
        ends before it, at ``end``"""
        return cls(
            f"The vector item at {describe_int(position)} ends before it starts, "
            f"at {describe_int(end)}",
            kind=DecodeErrorKind.ITEM_ENDS_BEFORE_START,
            position=position,
            end=end,
        )

    @classmethod
    def unsupported_version(cls, *, version: int, supported: int) -> Self:
        """Returns the error of a header that carries format ``version``,
        which a reader of version ``supported`` can't read, for a reader to
        raise when ``TableReader.version()`` isn't its own"""
        return cls(
            f"Unsupported format version {version}; "
            f"the reader reads version {supported}",
            kind=DecodeErrorKind.UNSUPPORTED_VERSION,
            version=version,
            supported=supported,
        )

    @classmethod
    def version_outside_range(cls, *, version: int, first: int, last: int) -> Self:
        """Returns the error of a header that carries format ``version``,
        which a reader of the versions from ``first`` to ``last`` can't read,
        for a reader to raise when ``TableReader.version()`` isn't one of
        them"""
        return cls(
            f"Unsupported format version {version}; "
            f"the reader reads versions {first} to {last}",
            kind=DecodeErrorKind.VERSION_OUTSIDE_RANGE,
            version=version,
            first=first,
            last=last,
        )


class BuildErrorKind(StrEnum):
    """Why a builder or writer rejected a table that it can't write, named as
    the conformance suite names it"""

    VERSION_TOO_LARGE = "version-too-large"
    """A layout's ``version`` too large for the header slot of its
    ``offset_type``"""

    HEADER_TOO_LONG = "header-too-long"
    """A header of ``fields`` offsets longer than ``offset_type`` addresses"""

    TOO_MANY_FIELDS = "too-many-fields"
    """A field set past the builder's ``fields``"""

    TOO_LONG = "too-long"
    """A field, at ``index``, that makes the table ``length`` bytes, longer
    than ``offset_type`` addresses"""

    TOO_DEEP = "too-deep"
    """A table recorded in place, as the field at ``index`` or in it, that
    would nest more tables one within another than ``TableBuilder`` records:
    ``TableBuilder.MAX_IN_PLACE_DEPTH``, the builder's own included"""

    INCOMPLETE = "incomplete"
    """A table written, or nested, with ``fields_set`` of its ``fields``
    set"""

    NOT_WHOLE_STRUCTS = "not-whole-structs"
    """Bytes of ``length`` that aren't a whole number of structs of
    ``size``, or a size less than 1, which no struct has"""


class BuildError(ValueError):
    """Raised when a builder or writer can't write a table: one longer than
    its offset type addresses, or whose fields aren't what the builder was
    created for. A ``TableBuilder`` is left as it was; a ``TableWriter``
    whose setter of anything but a scalar raised may have written part of
    the field. ``kind`` says why, and the attributes that its documentation
    names describe it; the others are ``None``.

    It's a ``ValueError``, which tafla raised for these before it had its own
    class, so existing handlers keep catching it.
    """

    def __init__(
        self,
        message: str,
        *,
        kind: BuildErrorKind,
        version: int | None = None,
        offset_type: OffsetType | None = None,
        fields: int | None = None,
        fields_set: int | None = None,
        index: int | None = None,
        length: int | None = None,
        size: int | None = None,
    ) -> None:
        super().__init__(message)
        self.__kind = kind
        self.__version = version
        self.__offset_type: OffsetType | None = offset_type
        self.__fields = fields
        self.__fields_set = fields_set
        self.__index = index
        self.__length = length
        self.__size = size

    @override
    def __reduce__(self) -> tuple[object, ...]:
        # Pickled with its message and its attributes, since the kind is a
        # keyword argument that unpickling, which calls the class with the
        # message alone, wouldn't pass
        return (_build_error, (type(self), self.args, self.__dict__))

    @property
    def kind(self) -> BuildErrorKind:
        """Why the table can't be written"""
        return self.__kind

    @property
    def version(self) -> int | None:
        """The version that doesn't fit in its header slot"""
        return self.__version

    @property
    def offset_type(self) -> OffsetType | None:
        """The table's offset type, whose largest value the version, header
        or table doesn't fit in"""
        return self.__offset_type

    @property
    def fields(self) -> int | None:
        """The number of fields of the table"""
        return self.__fields

    @property
    def fields_set(self) -> int | None:
        """The number of fields set, of a table that's incomplete"""
        return self.__fields_set

    @property
    def index(self) -> int | None:
        """The field that makes the table too long, or that would record a
        table in place too deep, from 0, or ``None`` when a ``TableWriter``,
        which doesn't count fields, raises the error"""
        return self.__index

    @property
    def length(self) -> int | None:
        """The table's length with the field that makes it too long, or the
        length of bytes that aren't a whole number of structs"""
        return self.__length

    @property
    def size(self) -> int | None:
        """The size of a struct, of bytes that aren't a whole number of them"""
        return self.__size

    @classmethod
    def version_too_large(cls, *, version: int, offset_type: OffsetType) -> Self:
        """The error of a layout whose ``version`` is larger than a slot of
        ``offset_type`` holds"""
        return cls(
            f"Version {describe_int(version)} doesn't fit in a {offset_type} slot",
            kind=BuildErrorKind.VERSION_TOO_LARGE,
            version=version,
            offset_type=offset_type,
        )

    @classmethod
    def header_too_long(cls, *, fields: int, offset_type: OffsetType) -> Self:
        """The error of a table of ``fields`` fields, whose header is longer
        than offsets of ``offset_type`` address"""
        return cls(
            f"A header of {describe_int(fields)} fields doesn't fit in "
            f"{offset_type} offsets",
            kind=BuildErrorKind.HEADER_TOO_LONG,
            fields=fields,
            offset_type=offset_type,
        )

    @classmethod
    def too_many_fields(cls, *, fields: int) -> Self:
        """The error of a field added to a table whose ``fields`` fields are
        all set"""
        return cls(
            f"Can't add field {fields + 1} to a table of {fields}",
            kind=BuildErrorKind.TOO_MANY_FIELDS,
            fields=fields,
        )

    @classmethod
    def too_long(
        cls, *, index: int | None, length: int, offset_type: OffsetType
    ) -> Self:
        """The error of the field at ``index`` that makes a table ``length``
        bytes. A writer, which doesn't count fields, passes ``None``, and
        names the fields as a whole."""
        whose = (
            "The table's fields make it"
            if index is None
            else (f"Field {index + 1} makes the table")
        )
        return cls(
            f"{whose} {describe_int(length)} bytes, too long for {offset_type} offsets",
            kind=BuildErrorKind.TOO_LONG,
            index=index,
            length=length,
            offset_type=offset_type,
        )

    @classmethod
    def too_deep(cls, *, index: int, max_depth: int) -> Self:
        """The error of the field at ``index`` of the table whose fields are
        recorded, which would record a table in place more than
        ``max_depth`` tables one within another"""
        return cls(
            f"Field {index + 1} would record a table in place more than "
            f"{max_depth} tables deep",
            kind=BuildErrorKind.TOO_DEEP,
            index=index,
        )

    @classmethod
    def incomplete(
        cls, *, fields_set: int, fields: int, whose: str = "the table's"
    ) -> Self:
        """The error of a table written or nested with ``fields_set`` of its
        ``fields``. ``whose`` names the table in the message."""
        return cls(
            f"Only {fields_set} of {whose} {fields} fields were set",
            kind=BuildErrorKind.INCOMPLETE,
            fields_set=fields_set,
            fields=fields,
        )

    @classmethod
    def not_whole_structs(cls, *, length: int, size: int) -> Self:
        """The error of ``length`` bytes that aren't a whole number of
        structs of ``size`` bytes, or of a size less than 1"""
        message = (
            f"A struct's size must be a positive integer, not {describe_int(size)}"
            if size < 1
            else f"{describe_int(length)} bytes aren't a whole number of "
            f"{describe_int(size)}-byte structs"
        )
        return cls(
            message,
            kind=BuildErrorKind.NOT_WHOLE_STRUCTS,
            length=length,
            size=size,
        )


def _build_error(
    cls: type[BuildError], args: tuple[object, ...], state: dict[str, object]
) -> BuildError:
    """Unpickles a ``BuildError``, or a subclass of it"""
    error = cls.__new__(cls, *args)
    error.args = args
    error.__dict__.update(state)
    return error


# Integers of up to 64 bits have at most 20 digits, which the least limit of
# sys.set_int_max_str_digits() still converts
_MAX_DECIMAL_BITS = 64


def describe_int(value: int) -> str:
    """Returns ``value`` in decimal for an error's message, or its sign and
    bit length if it's longer than 64 bits. Converting an integer of more
    digits than ``sys.get_int_max_str_digits()``, which callers can set,
    raises ``ValueError``, so an error built from a caller's position, length
    or index would fail to build."""
    bits = value.bit_length()
    if bits <= _MAX_DECIMAL_BITS:
        return str(value)

    sign = "negative " if value < 0 else ""
    return f"<{sign}{bits}-bit integer>"
