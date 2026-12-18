"""The conversion of floats to float16s, which ``SPEC.md`` fixes for every
implementation: a value is rounded to the nearest float16, ties to even, a
magnitude of 65,520 or more to the infinity of its sign, and one below the
smallest normal float16 to its subnormals and the zeros of its sign. A NaN is
written as the quiet NaN ``0x7e00``, with its sign.

Python's float is a float64, which is rounded once, straight to a float16, as
``struct``'s format ``e`` rounds it. That format raises for a magnitude that
rounds past the largest float16, 65,504, rather than writing an infinity:
``OverflowError`` for a float and ``struct.error`` for an int. It keeps the
top bits of a NaN's payload too, so both are handled here. Reads need none
of this: ``struct`` widens a float16 to a float exactly.
"""

import sys
from array import array
from collections.abc import Buffer, Iterable
from math import copysign
from struct import Struct, error as StructError

from . import structs

# Assigned rather than imported, as in table_writer.py, so that its calls
# specialize
float16, float64 = structs.float16, structs.float64

# The bytes of the infinities and of the quiet NaNs, little-endian, by their
# sign: positive first
_INFINITIES = (b"\x00\x7c", b"\x00\xfc")
_NANS = (b"\x00\x7e", b"\x00\xfe")

_UINT16 = structs.uint16

# The index of a float16's high byte in the host's byte order, which holds its
# sign, its exponent and the top 2 bits of its fraction, and of its low byte,
# which holds the rest of the fraction
_HIGH_BYTE = 1 if sys.byteorder == "little" else 0
_LOW_BYTE = 1 - _HIGH_BYTE

# By the high byte: 1 for an exponent of all ones, an infinity's or a NaN's,
# the top bits of the fraction of such a float16, and the mask of its low
# byte, whose fraction makes it a NaN too
_EXPONENTS_ALL_ONES = bytes(high & 0x7C == 0x7C for high in range(256))
_FRACTIONS_HIGH = bytes(
    high & 0x03 if high & 0x7C == 0x7C else 0 for high in range(256)
)
_FRACTION_LOW_MASKS = bytes(0xFF if high & 0x7C == 0x7C else 0 for high in range(256))


def float16_bytes(value: float) -> bytes:
    """Returns the bytes of ``value`` rounded to the nearest float16,
    little-endian, as ``TableWriter.set_float16()`` writes them. ``value`` is
    converted to a float as ``struct`` converts it, which raises
    ``struct.error`` for one that isn't a real number, whatever the error."""
    try:
        packed = float16.pack(value)
    except (OverflowError, StructError) as error:
        return _overflow(value, error)

    # An exponent of all ones with a fraction, which only a NaN has: its
    # payload's top bits are dropped, and its sign kept
    high = packed[1]
    if high & 0x7C == 0x7C and packed not in _INFINITIES:
        return _NANS[high >> 7]

    return packed


def _overflow(value: float, error: Exception) -> bytes:
    """Returns the infinity of the sign of ``value``, a magnitude of 65,520 or
    more, for which ``struct`` raised ``error``, and raises ``error`` for
    any other value, which ``struct`` can't convert to a float"""
    try:
        double = float64.unpack(float64.pack(value))[0]
    except StructError:
        double = 0.0
    if not abs(double) >= 65520.0:
        raise error

    return _INFINITIES[copysign(1.0, double) < 0]


def float16_bits(value: float) -> int:
    """Returns the bits of ``value`` rounded to the nearest float16, ties to
    even, as ``TableWriter.set_float16()`` writes it: a magnitude of 65,520 or
    more rounds to the infinity of its sign, one below the smallest normal
    float16, 2^-14, to its subnormals and the zeros of its sign, and a NaN is
    the quiet NaN ``0x7e00``, or ``0xfe00`` when its sign bit is set.

    ``value`` is converted to a float as ``struct`` converts it, so a value
    that isn't a real number, or an int too large for a float, raises
    ``struct.error``. The structs that tafla-gen generates pack their
    float16s' bits with it, as a ``uint16``.

    >>> from tafla import float16_bits
    >>> hex(float16_bits(1.5)), hex(float16_bits(65520.0)), hex(float16_bits(-0.0))
    ('0x3e00', '0x7c00', '0x8000')
    """
    return _UINT16.unpack(float16_bytes(value))[0]


def float16_elements(values: Iterable[float]) -> memoryview[float]:
    """Returns ``values`` rounded to float16s, as ``float16_bytes()`` rounds
    each, as a view of the format ``e`` of their elements in the host's byte
    order, as an ``array`` holds its elements. They're converted to floats as
    ``array("d", values)`` converts an iterable, which raises ``TypeError``
    for a value that isn't a real number and ``OverflowError`` for an int too
    large for a float.

    ``struct`` packs every float at once, unless one overflows, which it
    doesn't round as ``SPEC.md`` does, and which are then rounded one by one,
    into an ``array`` of their bits. A NaN, whose payload it keeps, is found
    among the float16s that it packed rather than in the values, which are
    not converted again: a value whose conversion returns a NaN and then a
    number is written as the quiet NaN. A list or tuple of a value that
    ``struct`` can't pack, or that overflows, is converted again, every value,
    as ``array("d")`` converts it, and such a value may then be written as its
    second conversion, a NaN as the quiet NaN too.
    """
    # An exact list or tuple is packed from its items, which struct converts
    # to floats as array() does, rather than from an array of their floats:
    # TableWriter wrote 1,000 floats in 19 µs rather than 41 µs, in CPython
    # 3.15, where it wrote 1,000 float32s from a list in 11 µs. An item that
    # struct can't pack, or that overflows, takes the array's way, which
    # raises array()'s error for it, or rounds it.
    #
    # A list is read once, into a tuple, so that the array's way converts the
    # items that struct tried to pack, whatever another thread does to the
    # list meanwhile. The call then unpacks the tuple without copying it
    # again, as it copied the list.
    if type(values) is list:
        values = tuple(values)
    if type(values) is tuple:
        try:
            packed = Struct(f"={len(values)}e").pack(*values)
        except StructError, OverflowError:
            pass
        else:
            # Released before the NaNs are looked for, which copies the
            # float16s' bytes: it held 200 KB more at the peak of writing
            # 100,000 floats, and 500 KB more with a NaN or an infinity
            del values
            return _float16_view(_quiet_nans(packed))

    # The tuple of a list is released before the doubles are packed, which
    # makes a tuple of their floats: it held 800 KB more at the peak of
    # writing 100,000 floats this way
    doubles = array("d", values)
    del values
    try:
        packed = Struct(f"={len(doubles)}e").pack(*doubles)
    except OverflowError:
        return _float16_view(array("H", map(float16_bits, doubles)))

    return _float16_view(_quiet_nans(packed))


def _quiet_nans(packed: bytes) -> Buffer:
    """Returns the float16s that ``struct`` packed into ``packed``, in the
    host's byte order, with each NaN the quiet NaN of its sign. ``struct``
    packs a NaN with an exponent of all ones and a fraction, which it never
    leaves 0, and so as an infinity never."""
    # Found from their bytes rather than from the values that they were
    # packed from, which a second conversion to floats could find different
    high = packed[_HIGH_BYTE::2]
    exponents = high.translate(_EXPONENTS_ALL_ONES)
    if 1 not in exponents or not _has_nans(packed, high):
        return packed

    # Only the infinities and NaNs are read one by one
    elements = array("H", packed)
    index = exponents.find(1)
    while index >= 0:
        bits = elements[index]
        if bits & 0x7FFF > 0x7C00:
            elements[index] = 0x7E00 | bits & 0x8000
        index = exponents.find(1, index + 1)

    return elements


def _has_nans(packed: bytes, high: bytes) -> bool:
    """Whether the float16s of ``packed``, whose high bytes ``high`` holds,
    have a NaN: an exponent of all ones with a fraction. The bytes of their
    fractions are read as ints, so that a list of infinities needs no loop."""
    low = int.from_bytes(packed[_LOW_BYTE::2])
    fractions_high = int.from_bytes(high.translate(_FRACTIONS_HIGH))
    fractions_low = int.from_bytes(high.translate(_FRACTION_LOW_MASKS)) & low
    return bool(fractions_high | fractions_low)


def _float16_view(elements: Buffer) -> memoryview[float]:
    """A view of the format ``e`` of the float16s that ``elements`` holds"""
    # typeshed's memoryview.cast() has no overload of the format e
    return memoryview(elements).cast("B").cast("e")  # ty: ignore[no-matching-overload]
