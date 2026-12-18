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

from array import array
from collections.abc import Buffer, Iterable
from math import copysign, isnan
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

    ``struct`` packs every float at once, unless one overflows or is a NaN,
    which it doesn't round as ``SPEC.md`` does, and which are then rounded
    one by one, into an ``array`` of their bits.
    """
    # An exact list or tuple is packed from its items, which struct converts
    # to floats as array() does, rather than from an array of their floats:
    # TableWriter wrote 1,000 floats in 19 µs rather than 41 µs, in CPython
    # 3.15, where it wrote 1,000 float32s from a list in 11 µs. An item that
    # struct can't pack, or that overflows, takes the array's way, which
    # raises array()'s error for it, or rounds it.
    #
    # A list is read once, into a tuple, so that the floats checked for NaNs
    # are the ones packed, whatever another thread does to the list
    # meanwhile. The call then unpacks the tuple without copying it again,
    # as it copied the list.
    if type(values) is list:
        values = tuple(values)
    if type(values) is tuple:
        try:
            packed = Struct(f"={len(values)}e").pack(*values)
        except StructError, OverflowError:
            pass
        else:
            if not any(map(isnan, values)):
                return _float16_view(packed)

    # The tuple of a list is released before the doubles are packed, which
    # makes a tuple of their floats: it held 800 KB more at the peak of
    # writing 100,000 floats with a NaN
    doubles = array("d", values)
    del values
    try:
        packed = Struct(f"={len(doubles)}e").pack(*doubles)
    except OverflowError:
        packed = None
    if packed is not None and not any(map(isnan, doubles)):
        return _float16_view(packed)

    return _float16_view(array("H", map(float16_bits, doubles)))


def _float16_view(elements: Buffer) -> memoryview[float]:
    """A view of the format ``e`` of the float16s that ``elements`` holds"""
    # typeshed's memoryview.cast() has no overload of the format e
    return memoryview(elements).cast("B").cast("e")  # ty: ignore[no-matching-overload]
