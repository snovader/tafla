"""Conversions between the array-likes that callers pass and the little-endian
elements that tables store, and the checks of the buffers that they pass as
bytes and structs, and of the strings that they pass as a vector of
strings."""

from array import array
from collections.abc import Buffer, Iterable
from struct import Struct, calcsize, error as StructError
from typing import Any, cast

from .constants import IS_LITTLE_ENDIAN
from .errors import describe_int
from .float16 import float16_elements
from .types import TypeCode


def _host_formats(type_code: TypeCode) -> frozenset[str]:
    """Returns the buffer formats of elements of the same kind and size as
    ``type_code``'s, in the host's byte order. They include other letters of
    that size, such as ``l`` for ``q`` where a C long has 8 bytes, which is the
    format of numpy's int64 arrays."""
    if type_code in "efd":
        letters = type_code
    elif type_code.islower():
        letters = "bhilqn"
    else:
        letters = "BHILQN"

    byte_order = "<" if IS_LITTLE_ENDIAN else ">"
    formats: set[str] = set()

    for letter in letters:
        for prefix in ("", "@", "=", byte_order):
            try:
                if calcsize(prefix + letter) == calcsize(type_code):
                    formats.add(prefix + letter)
            except StructError:
                pass  # n and N have native sizes only

    return frozenset(formats)


_HOST_FORMATS: dict[str, frozenset[str]] = {
    type_code: _host_formats(type_code) for type_code in "bBhHiIqQefd"
}
_ITEM_SIZES: dict[str, int] = {
    type_code: calcsize(type_code) for type_code in "bBhHiIqQefd"
}

# The array type code that swaps the bytes of a type code's elements: its
# own, but for float16s, which the array module has only from Python 3.15,
# and whose bytes are swapped as a uint16's
_SWAPPED_CODES: dict[str, str] = {"e": "H"}


def as_elements(type_code: TypeCode, values: Buffer | Iterable[float]) -> Buffer:
    """Returns ``values`` if they're a one-dimensional, contiguous buffer of
    ``type_code``'s elements in the host's byte order, such as an ``array`` of
    that type code or a numpy array of that type. Anything else is converted as
    ``array(type_code, values)`` converts an iterable, which raises
    ``OverflowError`` for a value out of range and ``TypeError`` for one of
    another type. A ``memoryview`` in a format it can't iterate, such as one
    with a byte order, raises ``TypeError`` too.

    Float16s, of the format ``e``, which the array module has only from
    Python 3.15, are converted by ``as_float16_elements()`` first, whose
    elements this returns as they are.
    """
    if type(values) is array and values.typecode == type_code:
        return values

    if isinstance(values, Buffer):
        view = memoryview(values)
        if (
            view.ndim == 1
            and view.c_contiguous
            and view.format in _HOST_FORMATS[type_code]
            and view.itemsize == _ITEM_SIZES[type_code]
        ):
            return values

        # An iterator, since array() takes a bytes or bytearray initializer as
        # raw bytes rather than converting its elements. The values rather
        # than the view, since a view iterates native formats only.
        try:
            return array(type_code, iter(cast(Iterable[float], values)))
        except NotImplementedError as error:
            raise _format_error(view, type_code) from error

    return array(type_code, values)


def as_float16_elements(values: Buffer | Iterable[float]) -> Buffer:
    """Returns ``values`` if they're a one-dimensional, contiguous buffer of
    float16s in the host's byte order, such as a numpy float16 array, which
    are written as their bits. Anything else is converted as
    ``array("d", values)`` converts an iterable, and each float then rounded
    to a float16 as ``SPEC.md`` describes, into a view of the format ``e``,
    with the errors of ``as_elements()``.

    It's ``as_elements()`` for float16s apart, so that the conversion of every
    other array makes no comparison for them: one made converting a list of
    4 float32s take 4% longer.
    """
    if isinstance(values, Buffer):
        view = memoryview(values)
        if view.ndim == 1 and view.c_contiguous and view.format in _HOST_FORMATS["e"]:
            return values

        try:
            return float16_elements(iter(cast(Iterable[float], values)))
        except NotImplementedError as error:
            raise _format_error(view, "e") from error

    return float16_elements(values)


def _format_error(view: memoryview, type_code: TypeCode) -> TypeError:
    """The error of a buffer whose elements a ``memoryview`` can't iterate,
    such as one whose format has a byte order"""
    return TypeError(
        f"Can't convert elements of format {view.format!r} to {type_code!r}"
    )


def bool_bytes(values: Iterable[bool]) -> bytes:
    """Returns the bytes of an array of bools: 1 for each of ``values`` that's
    true, as ``bool()`` takes it, and 0 for each that's false. A value whose
    truth can't be taken raises its error.

    A ``Struct`` of the values' count packs them, whose ``?`` packs a value's
    truth as 1 or 0: it took 3.7 µs to pack 1,000 bools, where
    ``bytes(map(bool, values))`` took 11.6 µs and a loop 21 µs, in CPython
    3.15, but 0.24 µs to pack 4, where a list comprehension took 0.14 µs.
    """
    # A tuple, whose count is the Struct's, and which the call then unpacks
    # without copying it again
    items = tuple(values)
    return Struct(f"<{len(items)}?").pack(*items)


def little_endian_bytes(type_code: TypeCode, elements: Buffer) -> memoryview:
    """Returns the bytes of elements that ``as_elements()`` returned, in
    little-endian order: a view of them on a little-endian host, and a copy
    with each element's bytes swapped on a big-endian host."""
    view = memoryview(elements).cast("B")
    if IS_LITTLE_ENDIAN:
        return view

    swapped = array(_SWAPPED_CODES.get(type_code, type_code))
    swapped.frombytes(view)
    swapped.byteswap()

    return memoryview(swapped).cast("B")


def from_little_endian(type_code: TypeCode, view: memoryview) -> memoryview[Any]:
    """Returns little-endian bytes as elements of ``type_code``: a view of them
    on a little-endian host, at any alignment, and a copy in the host's byte
    order on a big-endian host."""
    # typeshed's memoryview.cast() has no overload of float16s' format e, so
    # its casts are unchecked here and below
    if IS_LITTLE_ENDIAN:
        return view.cast(type_code)  # ty: ignore[no-matching-overload]

    swapped_code = _SWAPPED_CODES.get(type_code, type_code)
    swapped = array(swapped_code)
    swapped.frombytes(view)
    swapped.byteswap()

    elements = memoryview(swapped)
    if swapped_code != type_code:
        return elements.cast("B").cast(type_code)  # ty: ignore[no-matching-overload]

    return elements


def check_struct_size(size: int) -> None:
    """Raises ``ValueError`` if ``size`` is less than 1, which no struct's
    size is. ``get_struct_array()`` checks the size it's given with it, and so
    do the writers' ``set_struct_array()``."""
    if size < 1:
        raise ValueError(
            f"A struct's size must be a positive integer, not {describe_int(size)}"
        )


def byte_view(buffer: Buffer) -> memoryview:
    """Returns the bytes of a C-contiguous buffer, as a one-dimensional view.

    Raises ``TypeError`` for a buffer that isn't C-contiguous, such as a slice
    with a step, as ``memoryview.cast()`` does, and as ``bytearray`` does when
    ``TableWriter`` appends it. A one-dimensional view of bytes needs no cast,
    so it's checked here.
    """
    view = memoryview(buffer)
    if not view.c_contiguous:
        raise not_contiguous()

    return view if view.format == "B" and view.ndim == 1 else view.cast("B")


def not_contiguous() -> TypeError:
    return TypeError(
        "Can't view the bytes of a buffer that isn't C-contiguous, such as a "
        "slice with a step"
    )


def str_vector_error() -> TypeError:
    """The error of a ``str`` given as a vector of strings, which the writers
    reject, since it's a sequence of strings too: its characters"""
    return TypeError(
        "Can't write a str as a vector of strings, which would be a string of "
        "each of its characters"
    )


def struct_count(byte_length: int, size: int) -> int:
    """Returns the number of structs of ``size`` bytes in ``byte_length``
    bytes. Raises ``ValueError`` if ``size`` is less than 1, or the bytes
    aren't a whole number of structs."""
    check_struct_size(size)
    if byte_length % size != 0:
        raise ValueError(
            f"{byte_length} bytes aren't a whole number of "
            f"{describe_int(size)}-byte structs"
        )

    return byte_length // size
