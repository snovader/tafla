import sys
from collections.abc import Callable
from functools import partial
from operator import itemgetter
from struct import Struct, calcsize, error as StructError
from typing import Any, cast

from .errors import describe_int
from .layout import MAX_LENGTHS, TableLayout
from .types import OffsetSize, TypeCode

# The struct format code of each offset size
_OFFSET_CODES: dict[OffsetSize, str] = {1: "B", 2: "H", 4: "I"}

# The element size of each type code of an array of numbers
_ARRAY_SIZES: dict[str, int] = {code: calcsize("<" + code) for code in "bBhHiIqQefd"}

# A function that packs the values of a table's fixed fields
type Packer = Callable[..., bytes]

# What TableReader.get_fields() reads a table's fixed fields with: the Struct,
# the header before the slots, a getter of the offsets from what the Struct
# unpacks and the offsets that it expects, a getter of the values, and
# whether a string's length follows them
type Reader = tuple[Struct, int, itemgetter[Any], object, itemgetter[Any], bool]


class FixedFields:
    """The leading fields of a table whose offsets don't depend on any value,
    which ``TableWriter.set_fields()`` and ``write_table()`` pack with the
    table's offsets in one call to a ``struct.Struct``, rather than with a
    setter for each field, and ``TableReader.get_fields()`` unpacks. The code
    that tafla-gen generates creates one for each table that starts with such
    fields.

    Those fields are scalars, structs and nested tables whose own fields are
    all such fields, since none of them is aligned, and then a string, whose
    length is packed with them and whose bytes follow. ``fields`` is the
    number of fields of the table, and each of ``formats`` describes one of
    its leading fields, in order:

    - a scalar's ``struct`` format code, such as ``"d"`` for a float64,
      ``"e"`` for a float16, which is rounded as ``TableWriter.set_float16()``
      rounds it, or ``"?"`` for a bool, which is written as 1 or 0, as it's
      truthy;
    - ``"{size}s"`` for a struct of ``size`` bytes, written from its bytes;
    - the ``FixedFields`` of a nested table that ``formats`` describe whole,
      whose values follow in place of it.

    ``string`` adds the string that follows them. ``arrays`` holds the
    ``array`` type code of each array of numbers that follows them instead, up
    to the table's last field, which ``TableWriter.write_array_table()``
    writes with them. ``layout`` is a message's layout, whose header its
    offsets follow, or a nested table's headerless layout when it has its own
    offset type. Without it, the table is prepared for each offset type and
    uses its parent's.

    Like ``TableWriter``, it's the target of generated code, which describes
    a table's fields as the schema declares them, so it checks only that it
    can describe them: it raises ``ValueError`` for fewer ``fields`` than it
    describes, and ``struct.error`` for fields whose bytes from the first slot
    pass a C ``ssize_t``, as ``struct`` does.
    """

    __slots__ = (
        "_arrays",
        "_fields",
        "_formats",
        "_header",
        "_item_room",
        "_layout",
        "_packers",
        "_readers",
        "_string",
    )

    def __init__(
        self,
        fields: int,
        *formats: str | FixedFields,
        string: bool = False,
        layout: TableLayout | None = None,
        arrays: str = "",
    ) -> None:
        leading = len(formats) + (1 if string else 0)
        if fields < leading:
            raise ValueError(
                f"A table of {describe_int(fields)} fields can't start with "
                f"{leading} of them"
            )
        # Slots that no Struct describes, raised before their count is
        # formatted, which may have more digits than Python converts
        if fields > sys.maxsize:
            raise StructError("total struct size too long")

        if arrays and (string or fields != leading + len(arrays)):
            raise ValueError(
                f"A table of {describe_int(fields)} fields can't end with "
                f"{len(arrays)} arrays after {leading} fields"
            )

        self._fields = fields
        self._formats = formats
        self._string = string
        try:
            self._arrays = tuple(
                (cast(TypeCode, code), _ARRAY_SIZES[code]) for code in arrays
            )
        except KeyError as error:
            raise ValueError(
                f"{error} isn't the type code of an array of numbers"
            ) from error

        # A packer and a reader for each offset size, indexed by it: the
        # root's for its layout's, after its header, and a nested table's for
        # each
        header = 0 if layout is None else layout.header_size()
        sizes = (1, 2, 4) if layout is None else (layout.offset_size(),)
        packers: list[Packer | None] = [None] * 5
        readers: list[Reader | None] = [None] * 5
        self._item_room: int | None = None
        for size in sizes:
            codes: list[str] = []
            arguments: list[int | None] = []
            self.__describe(size, header, codes, arguments)
            struct = Struct("<" + "".join(codes))
            float16s = _float16_positions(codes)

            packers[size] = _packer(struct, arguments, float16s)
            readers[size] = _reader(struct, arguments, header, string)

            # Only a vector item with its own layout has a length to check.
            # The Struct includes the string's count. The room left for its
            # bytes is negative if the fixed fields alone are too long.
            if layout is not None and not header:
                self._item_room = MAX_LENGTHS[size] - struct.size

        self._packers = cast(tuple[Packer, ...], tuple(packers))
        self._readers = cast(tuple[Reader, ...], tuple(readers))

        # A message's layout, which TableWriter.write_fields() and
        # TableReader.read_fields() write and read its header in
        self._layout = layout
        self._header = None if layout is None else _header(layout)

    def _item_size(self, parent: OffsetSize) -> OffsetSize:
        """The offset size of a vector item. The count and ends use the parent's."""
        if self._layout is None:
            return parent
        if self._layout.header_size():
            raise TypeError("Fixed vector items must have a headerless layout")
        return self._layout.offset_size()

    def __describe(
        self,
        size: OffsetSize,
        start: int,
        codes: list[str],
        arguments: list[int | None],
    ) -> int:
        """Appends the format codes of the table, and its arguments: an offset
        for each of its packed fields' slots, and ``None`` for each value.
        Returns the position after them, up to the string's bytes, from the
        table's start, which lies ``start`` bytes before its slots."""
        code = _OFFSET_CODES[size]
        position = start + self._fields * size
        offsets: list[int] = []
        value_codes: list[str] = []
        value_arguments: list[int | None] = []

        for format in self._formats:
            offsets.append(position)
            if isinstance(format, FixedFields):
                position += format.__describe(size, 0, value_codes, value_arguments)
            else:
                value_codes.append(format)
                value_arguments.append(None)
                position += calcsize("<" + format)

        if self._string:
            offsets.append(position)
            value_codes.append(code)
            value_arguments.append(None)
            position += size

        # The slots of the fields that follow are written by their setters
        codes.append(f"{len(offsets)}{code}{(self._fields - len(offsets)) * size}x")
        codes.extend(value_codes)
        arguments.extend(offsets)
        arguments.extend(value_arguments)

        return position


# What TableWriter.write_fields() and TableReader.read_fields() read of a
# message's layout: its offset size, the Struct of its header's slots, the
# length's and then the version's, whether it has a length, and its version
type Header = tuple[OffsetSize, Struct, bool, int | None]


def _header(layout: TableLayout) -> Header:
    size = layout.offset_size()
    sized, version = layout.is_sized(), layout.version()
    slots = Struct("<" + _OFFSET_CODES[size] * (sized + (version is not None)))

    return size, slots, sized, version


def _packer(
    struct: Struct, arguments: list[int | None], float16s: tuple[int, ...]
) -> Packer:
    """Returns a function that packs the fields' values, followed by the
    string's length, with the offsets that ``arguments`` holds, as ``struct``
    takes them, and the float16s at ``float16s`` in the packed bytes as
    ``TableWriter.set_float16()`` writes them"""
    # The Struct takes the offsets and the values in the order of their
    # bytes, which interleaves them for a nested table. Its offsets are
    # constants, which a partial() passes before the values when they all
    # come first.
    offsets = tuple(argument for argument in arguments if argument is not None)
    order = _order(arguments, len(offsets))
    if order is None:
        pack: Packer = partial(struct.pack, *offsets)
    else:
        pack_values, arrange = struct.pack, itemgetter(*order)

        def pack_nested(*values: Any) -> bytes:
            return pack_values(*arrange(offsets + values))

        pack = pack_nested

    if not float16s:
        return pack

    # struct raises for a float16 of 65,520 or more, OverflowError for a
    # float and struct.error for an int, for which the writer falls back to
    # its setters, which round it to infinity, but it keeps the top bits of a
    # NaN's payload, which are cleared here
    def pack_float16s(*values: Any) -> bytes:
        packed = pack(*values)
        for at in float16s:
            if packed[at + 1] & 0x7C == 0x7C:
                return _canonical_nans(packed, float16s)

        return packed

    return pack_float16s


def _float16_positions(codes: list[str]) -> tuple[int, ...]:
    """The position of each float16, of the format code ``e``, in what the
    Struct of ``codes`` packs"""
    return tuple(
        calcsize("<" + "".join(codes[:index]))
        for index, code in enumerate(codes)
        if code == "e"
    )


def _canonical_nans(packed: bytes, float16s: tuple[int, ...]) -> bytes:
    """Returns ``packed`` with each float16 at ``float16s`` that's a NaN as
    the quiet NaN ``0x7e00`` of its sign, as ``TableWriter.set_float16()``
    writes it"""
    canonical = bytearray(packed)
    for at in float16s:
        bits = int.from_bytes(canonical[at : at + 2], "little")
        # An exponent of all ones with a fraction, which only a NaN has
        if bits & 0x7FFF > 0x7C00:
            canonical[at : at + 2] = (bits & 0x8000 | 0x7E00).to_bytes(2, "little")

    return bytes(canonical)


def _reader(
    struct: Struct, arguments: list[int | None], header: int, string: bool
) -> Reader:
    """Returns what reads the fields that ``struct`` unpacks, whose
    ``arguments`` are offsets or values in its order, with the string's length
    last"""
    offsets = [
        index for index, argument in enumerate(arguments) if argument is not None
    ]
    values = [index for index, argument in enumerate(arguments) if argument is None]
    if string:
        values.pop()

    check = _tuple_getter(offsets)
    expected = check(
        tuple(0 if argument is None else argument for argument in arguments)
    )
    return struct, header, check, expected, _tuple_getter(values), string


def _tuple_getter(indices: list[int]) -> itemgetter[Any]:
    """Returns a getter of the items at ``indices``, which returns a tuple
    even of one item or none, through a slice when they're consecutive"""
    first = indices[0] if indices else 0
    if indices == list(range(first, first + len(indices))):
        return itemgetter(slice(first, first + len(indices)))

    return itemgetter(*indices)


def _order(arguments: list[int | None], offsets: int) -> tuple[int, ...] | None:
    """Returns the index of each argument in the offsets followed by the
    values, or ``None`` when that's their order already"""
    order: list[int] = []
    offset = value = 0
    for argument in arguments:
        if argument is None:
            order.append(offsets + value)
            value += 1
        else:
            order.append(offset)
            offset += 1

    return None if order == list(range(len(order))) else tuple(order)
