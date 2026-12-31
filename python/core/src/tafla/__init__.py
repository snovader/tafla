"""Binary tables of scalars, strings and typed arrays. ``TableBuilder`` writes a
table at its exact size, copying typed arrays in bulk, and ``TableReader`` reads
fields back by offset, with arrays as views of the bytes. Every read checks
that it stays within the bytes it was given. ``TableWriter`` writes a table
whose fields are known as it's written, as the code that tafla-gen generates
writes its tables, without recording them first as ``TableBuilder`` does.

>>> from array import array
>>> from tafla import TableReader, TableBuilder, TableLayout

A format's header, shared by its writer and its readers:

>>> FORMAT_VERSION = 1
>>> LAYOUT = TableLayout(sized=True, version=FORMAT_VERSION)

>>> series = TableBuilder(2)
>>> series.set_uint32_array(array("I", [0, 86400]))  # copied as bytes
>>> series.set_float32_array([21.75, 18.5])  # a list is converted first

>>> builder = TableBuilder(3, LAYOUT)
>>> builder.set_float64(59.3293)
>>> builder.set_string("Europe/Stockholm")
>>> builder.set_table(series)  # written straight into the table
>>> data = builder.bytes()

>>> reader = TableReader(data, LAYOUT)
>>> reader.version() == FORMAT_VERSION
True
>>> reader.get_float64(reader.root_offset(0))
59.3293
>>> reader.get_string(reader.root_offset(1))
'Europe/Stockholm'
>>> table = reader.root_offset(2)
>>> reader.get_float32_array(reader.field_offset(table, 1)).tolist()
[21.75, 18.5]

Structs are bytes that the standard library's ``struct`` packs and unpacks
little-endian, without padding:

>>> from struct import Struct
>>> POINT = Struct("<hf")  # an int16 and a float32, so aligned to 4
>>> shape = TableBuilder(2)
>>> shape.set_struct(POINT.pack(0, 1.5))
>>> shape.set_struct_array(POINT.pack(1, 2.5) + POINT.pack(2, -0.5), POINT.size, 4)
>>> reader = shape.finalize()
>>> POINT.unpack(reader.get_struct(reader.root_offset(0), POINT.size))
(0, 1.5)
>>> points = reader.get_struct_array(reader.root_offset(1), POINT.size)
>>> list(POINT.iter_unpack(points))
[(1, 2.5), (2, -0.5)]

A nested table, or each item of a vector, can be recorded in place, among its
parent's fields, by a function that sets its fields on the parent's builder,
rather than from a builder of its own:

>>> def set_reading(item, reading):
...     item.set_uint32(reading[0])
...     item.set_float32(reading[1])
>>> log = TableBuilder(1)
>>> log.set_vector_in_place([(0, 21.75), (86400, 18.5)], set_reading, fields=2)
>>> reader = log.finalize()
>>> items = reader.get_vector_offsets(reader.root_offset(0))
>>> [reader.get_float32(reader.field_offset(item, 1)) for item in items]
[21.75, 18.5]

A vector of strings holds each string's UTF-8 after the end of each, so a
``StringVector`` reads any string without reading the others, or every string
at once:

>>> from tafla import StringVector
>>> tags = TableBuilder(1)
>>> tags.set_string_vector(["north", "Ö", "東"])
>>> reader = tags.finalize()
>>> vector = StringVector(reader, reader.root_offset(0))
>>> len(vector), vector[1], vector[-1]
(3, 'Ö', '東')
>>> vector.tolist()
['north', 'Ö', '東']

Records at fixed offsets without a header or offsets, such as stream frames,
are better written and read with ``struct`` alone.

Format
------

All values are little-endian. A table is its header, one offset per field and
then the fields in the order they were set:

- The header holds the table's byte length when the layout is ``sized``, and
  then the layout's ``version`` when it has one.
- Header slots, offsets, counts and vector item ends are all of the layout's
  offset type, ``offset_type``: ``uint8``, ``uint16`` or ``uint32``, whose
  offset size is 1, 2 or 4 bytes. It limits the table to 255 bytes, 64 KiB or
  4 GiB.
- Offsets count from the table's start. A table nested with ``set_table()`` has
  no header, and its offsets count from its own start. It can have an offset
  type of its own, which limits its own length: its offset in its parent, or
  the vector's count and ends, are of its parent's.
- A field that the format lets be absent is left out with ``set_absent()``:
  its offset is 0, and it takes no bytes, nor padding. A reader of such a
  field compares its offset from ``root_offset()`` with 0, or one from
  ``field_offset()`` with the nested table's position, before it reads it,
  as the code that tafla-gen generates for an optional field does. A reader
  of any other field reads its value at its offset, whatever it is.
- Arrays and strings start with their element count. Typed arrays are padded so
  that their elements are aligned to their size from the table's start.
- A ``float16`` is an IEEE 754 binary16, which ``set_float16()`` rounds a
  float to, straight from its float64, and ``get_float16()`` widens exactly.
  An array of them is aligned to 2, and ``get_float16_array()`` reads it as
  a view of the format ``e``, whose elements read as floats.
- An array of bools is a ``uint8`` array of 1 and 0, which
  ``set_bool_array()`` writes from bools and ``get_bool_array()`` reads into
  a list of bools, true wherever a byte isn't 0. ``get_uint8_array()`` reads
  its bytes in place.
- A struct is its scalars, one after another without padding, and isn't
  aligned. An array of structs starts with their count, and is padded so that
  the structs are aligned to the size of their largest scalar.
- ``set_table()`` aligns a nested table to the largest alignment of its
  arrays, of its nested tables and of its aligned vectors when given its
  builder, and to 4 bytes by default when given bytes.
- A vector starts with its item count, then the end of each item, counted from
  the vector's start, and then the items. An item starts where the one before
  it ends, so ``get_vector_offset()`` finds any item from two ends. An item
  without a header and of its parent's offset type is read in place, with
  ``field_offset()``. One of another layout is read by a ``TableReader`` of
  that layout, of the item's bytes, which ``get_vector_item()`` returns, so
  that no read of it passes its end.
- A vector's items follow one another without padding, unless it's aligned:
  ``set_vector(items, alignment=8)`` starts each item at a multiple of 8
  from the table's start, with zeros before the vector's count and after
  every item but the last, whose end counts them. An item's own arrays are
  then aligned in the message's bytes wherever the table that holds the
  vector is, which lets readers in other languages read them in place.
  ``TableWriter`` writes one with ``set_vector_aligned()`` and
  ``set_item_end_aligned()``, and readers read it as any other vector.
- A vector of strings lays out its count and ends as a vector of tables does,
  and then each string's UTF-8, one after another, without a count of its
  own. ``get_string_vector()`` returns a ``StringVector``, which reads each
  string when it's asked for, from its two ends, as
  ``get_string_vector_item()`` does, so a string raises only when it's read.
  ``get_strings()`` reads every string at once, and raises for the first that
  doesn't read.

Implementations
---------------

The classes that the code that tafla-gen generates calls, ``TableLayout``,
``FixedFields``, ``TableWriter``, ``TableReader`` and ``StringVector``, have two
implementations with the same API, conversions and errors: a native one, written in Rust,
which the platform wheels hold, and a pure-Python one, which the pure
``py3-none-any`` wheel holds alone. ``tafla`` uses the native classes when
they're installed, and the pure-Python ones otherwise or when the environment
variable ``TAFLA_PUREPYTHON`` is set to anything but the empty string, which
is read once, at import. Native classes that are installed but fail to
import, such as ones built for another Python, warn with ``RuntimeWarning``
before the pure-Python ones are used. ``IMPLEMENTATION`` says which:
``"native"`` or ``"python"``. ``TableBuilder`` is Python in both, and writes through the chosen
``TableWriter``, so the implementations never mix.
``tafla`` imports it when it's first used, so a program that only uses
generated code doesn't load it.

A native method does in one call what the pure-Python one does in several
Python calls, so the tables that generated code writes and reads take about
half the time with the native classes. Both implementations' docstrings
describe the same behavior. For the calls that generated code makes, with
positions, indices and counts from 0 to ``sys.maxsize``, though a vector
item's index may be any int, and values of each field's type or listed in
Conversions, they write the same bytes, read the same values and raise an
exception of the same class for each failure that the docstrings describe,
which the tests check call by call. Beyond that, such as for a negative
field index or a value whose ``__index__()`` raises, each raises
``TypeError``, ``ValueError``, ``OverflowError`` or the argument's own error,
or writes undefined bytes within the table, as a field index outside its
table does, and they may differ. ``tests/test_implementations.py`` states the
contract in full. They differ also in these ways:

- A ``TableWriter`` is for one thread at a time. Free-threaded Python runs
  threads in parallel, and a native writer then raises ``RuntimeError`` for a
  call while another thread's call to it runs, where the pure-Python one
  writes undefined bytes. With the GIL, each writes an array from a list of
  numbers as the list is at one moment, while another thread changes it. On
  a free-threaded build, the native one locks the list while it reads it,
  and the pure-Python one reads it item by item, as ``array()`` does there,
  so that it may write items of several moments, or raise ``IndexError`` for
  one that's gone. A ``TableReader`` can be read by several threads at
  once, except that CPython's free-threaded builds, 3.14 and 3.15 at least,
  release a ``memoryview`` that threads slice at once, which each
  implementation's array reads do, and the pure-Python one's string reads,
  so that they raise ``ValueError``: python/cpython#127716. The native
  string reads don't slice it.
- The iterator that ``TableReader.iter_vector_fields()`` returns is for one
  thread at a time too: a native one raises ``RuntimeError`` for a call
  while another thread's call to it runs, where the pure-Python one, a
  generator, raises ``ValueError``.
- An error's message may be worded differently, and its ``__cause__`` may
  differ, though its class is the same.
- The native classes can't be subclassed: Python raises ``TypeError`` for a
  class derived from one.

The classes are public as ``tafla`` exports them. The submodules that hold
the pure-Python ones, such as ``tafla.layout`` and ``tafla.table_reader``,
aren't, and ``tafla._native`` isn't either. The native classes take a
pure-Python ``TableLayout`` as they take their own, and raise ``TypeError``
for anything else, so a layout created from ``tafla.layout`` serves both. A
``StringVector`` reads through a ``TableReader`` of its own implementation,
and the native one raises ``TypeError`` for another.

Performance
-----------

Measured in CPython 3.14 on an Apple M2 Pro, with the garbage collector off,
and the pure-Python classes:

- **Buffers of the field's element type are copied as bytes.** That includes
  an ``array`` of the type code and a numpy array of the type. Anything else,
  such as a list or an array of another type, is converted as ``array()``
  converts an iterable, at about 14 ns per element: a table of 27,028 floats
  took 3.9 µs to write from an ``array("f")`` and 0.38 ms from a list. The
  native classes convert an exact list or tuple of ints, floats and bools
  themselves, at about 0.5 ns per element: they wrote that table in 18 µs
  from the list, and in 3.2 µs from the ``array("f")``.
- **Array reads return views.** A view shares the bytes' storage, so it's free
  and reflects later changes to the bytes. Unlike typed arrays in JavaScript,
  a ``memoryview`` reads elements at any alignment, so arrays received at an
  odd offset are views too. On a big-endian host, arrays of multi-byte
  elements are copies, with each element's bytes swapped to the host's order.
- **Read arrays whole.** Each scalar getter is a call with a range check:
  summing a 27,028-element float32 array with ``get_float32()`` took 2.2 ms,
  against 0.23 ms with ``sum()`` of the array's view.
- **Nest builders rather than bytes.** ``set_table()`` and ``set_vector()``
  write a ``TableBuilder`` straight into its parent when the parent is
  finalized, so the outermost table allocates and writes all the bytes once.
  A table nested as bytes was built into a buffer of its own and is copied, as
  is a builder that was finalized already or whose layout has a header. A
  vector of 100 tables that each nest another took
  0.25 ms to build from builders and 0.36 ms from bytes, and a table nesting
  27,028 rows of three columns took 15 µs and 23 µs.
- **Record vectors of small tables in place.** ``set_vector_in_place()`` and
  ``set_table_in_place()`` record nested tables among their parent's fields,
  from a function that sets them, rather than from a builder for each. The
  vector of 100 tables that each nest another took 0.20 ms so, against
  0.25 ms from builders, and held 18 KB at its peak rather than 37 KB. A
  table built elsewhere, or nested more than once, still needs a builder.
- **Small tables cost their calls.** Each field is a few Python calls to set
  and to write, so a table of two float64s, an int64 and a 16-byte string took
  2.1 µs, far more than allocating and copying its 60 bytes.

Conversions
-----------

``TableBuilder`` and ``TableWriter`` convert each value to its field's type
as ``struct`` and ``array`` convert it, and raise for one they can't write. A
scalar's error comes from ``TableWriter``'s setter, and from
``TableBuilder.finalize()`` or ``bytes()``; an array's from its setter:

==========================================  ===================================
Value                                       Written as
==========================================  ===================================
An integer outside its field's range        ``ValueError`` from a scalar,
                                            ``OverflowError`` from an array
A fraction or NaN for an integer field      ``ValueError`` from a scalar,
                                            ``TypeError`` from an array
A float too large for a float32             ``ValueError`` from a scalar, and
                                            infinity of its sign in an array,
                                            as ``array("f")`` converts it.
                                            Other floats round to the nearest
                                            float32.
A float for a float16 field                 The nearest float16, ties to even,
                                            from the float64 itself: infinity
                                            of its sign from 65,520, subnormals
                                            and zeros of its sign below 2^-14,
                                            and a NaN as the quiet NaN of its
                                            sign, ``0x7e00`` or ``0xfe00``. A
                                            buffer of float16s is written as
                                            its bits. ``float16_bits()``
                                            rounds a float so.
A lone surrogate in a string                ``UnicodeEncodeError``, a
                                            ``ValueError``
A value in an array of bools                1 if it's true, as ``bool()``
                                            takes it, and 0 if it's false,
                                            or its error from the setter if
                                            its truth raises
A value whose ``__index__()`` or            Its error from an array, and from
``__float__()`` raises                      a scalar its error or
                                            ``ValueError``, which the
                                            implementations needn't agree on
==========================================  ===================================

Validation and errors
---------------------

Validation is always on:

- Every read checks its range against the bytes the ``TableReader`` was given
  and raises ``DecodeError`` if it would leave them, at any position from 0 to
  ``sys.maxsize``. Strings must be valid UTF-8, and so must each string of a
  vector of strings, on its own, which is checked when it's read, and vector
  items must start no later than they end. A truncated or corrupted buffer
  therefore raises rather than returning values from outside it.
- ``DecodeError`` is a ``ValueError``. Its message gives the read's position
  and length and the bytes available, and an invalid string's error has the
  ``UnicodeDecodeError`` as its cause. Positions, lengths and indices of more
  than 64 bits are given by their bit length, such as ``<15001-bit integer>``,
  since Python converts at most ``sys.get_int_max_str_digits()`` digits to a
  string. So no error fails to build, whatever that limit is.
  ``DecodeError.out_of_range()`` builds the error of a read outside the bytes,
  as the structs that tafla-gen generates raise it.
- A ``DecodeError``'s ``kind``, a ``DecodeErrorKind``, says what failed, as
  the conformance suite names it: ``out-of-range``, with the read's
  ``position`` and ``byte_length`` and the bytes ``available``,
  ``invalid-utf8``, with the ``position`` of the string's length, or of a
  string of a vector of strings, ``item-ends-before-start``, with the
  item's ``position`` and ``end``, ``unsupported-version``, with the
  header's ``version`` and the version that the reader reads, ``supported``,
  and ``version-outside-range``, with the header's ``version`` and the
  ``first`` and ``last`` versions that the reader reads. ``TableReader``
  doesn't compare versions: the code that tafla-gen generates raises the
  last two, built by ``DecodeError.unsupported_version()`` and
  ``DecodeError.version_outside_range()``. An error built from a message
  alone has no kind.
- Checks can't tell a value that was corrupted within range from a real one,
  such as an offset that points at another field. A format that needs that
  guarantee can add a checksum.

A table that a builder or writer can't write raises ``BuildError``, a
``ValueError``. A ``TableBuilder`` is left as it was. Its ``kind``, a
``BuildErrorKind``, says why, as the conformance suite names it, and its
attributes describe it:

- ``version-too-large``, from ``TableLayout``, for a ``version`` too large
  for the header slot of its ``offset_type``.
- ``header-too-long``, from ``TableBuilder()`` and ``TableWriter()``, for a
  header of ``fields`` offsets longer than ``offset_type`` addresses.
- ``too-many-fields``, from a setter, for a field past the builder's
  ``fields``.
- ``too-long``, from a setter, for the field at ``index`` that makes the
  table ``length`` bytes, too long for its ``offset_type``. A
  ``TableWriter``, which doesn't count fields, gives no ``index``.
- ``incomplete``, from ``finalize()``, ``bytes()`` and the setters that nest
  a builder, for a table with ``fields_set`` of its ``fields`` set.
- ``not-whole-structs``, from ``set_struct_array()``, for bytes of
  ``length`` that aren't a whole number of structs of ``size``, or a size
  less than 1.

Using the API wrongly raises other errors, whatever the bytes:

- A buffer that isn't C-contiguous, such as a slice with a step, raises
  ``TypeError`` where it's taken as bytes: by ``TableReader()``, whose reads
  return views of the bytes rather than of a copy, and as a struct, or a table
  or vector item, by a builder's setter. Array setters convert it instead.
- ``TableLayout`` raises ``ValueError`` for a negative version, and
  ``TypeError`` for one that isn't an integer.
- ``TableBuilder`` raises ``ValueError`` for arrays, structs or tables given
  as buffers whose lengths changed before ``finalize()`` so that the
  table's did, which leaves it unfinalized. A value that its field's type
  can't hold raises as Conversions lists. A field set after ``finalize()``
  raises ``TypeError``.
- ``TableWriter`` raises the errors of ``TableBuilder`` for the same values,
  but from the setter that writes them, and ``BuildError`` for a table too
  long for its ``offset_type`` from the setter whose offset or count doesn't
  fit, or from ``bytes()``. It doesn't check the order of its calls, as the
  next section describes.
- An alignment other than 1, 2, 4 or 8 raises ``ValueError`` from
  ``set_struct_array()`` and ``set_table()``.
- A struct size less than 1 raises ``ValueError`` from
  ``get_struct_array()``.
- ``get_vector_offset()`` raises ``IndexError`` for an item outside the
  vector, and so do ``get_vector_item_offset()`` and
  ``get_string_vector_item()``, and a ``StringVector`` for a string outside
  it.
- ``set_string_vector()`` raises ``TypeError`` for a ``str``, which is a
  sequence of its characters.
- ``version()`` raises ``TypeError`` when the layout has no version.

TableWriter's contract
----------------------

``TableWriter`` is the target of the generated code, whose calls follow from
the schema, so it doesn't check them again. Its contract:

- Every field is set, in index order, each once, an absent one with
  ``set_absent()``, and each vector item is followed by its
  ``set_item_end()``.
- The items of a vector that ``set_vector_aligned()`` started are each
  followed by ``set_item_end_aligned()`` instead, with the vector's count
  and alignment. The writer appends the padding that they write, and has
  no sizer to count it with first.
- A nested table or vector item of another offset type than its parent's
  lies between ``start_table_with_offset_type()`` and
  ``end_table_with_offset_type()``, which takes what the first returned, as
  ``end_table()`` takes what ``start_table()`` returned.
  ``write_table_with_offset_type()`` and
  ``write_array_table_with_offset_type()`` write such a table whole, as
  ``write_table()`` and ``write_array_table()`` write one of its parent's
  offset type, from a ``FixedFields`` that was created with the table's
  layout.
- ``set_fields()`` and ``write_table()`` take the ``FixedFields`` of the
  table's leading fields, and those fields' values in order, with a nested
  table's in place of it. ``write_array_table()`` takes the ``FixedFields``
  of a whole nested table that ends in arrays of numbers, and each array's
  values after those.
- A field index outside its table, or an item outside its vector, writes an
  offset or item end over another slot or field, so the table's bytes are
  undefined. Every write still stays within the writer's bytes: one whose slot
  lies past them raises ``ValueError``.
- The TypeScript, Java and Rust writers write into bytes that a sizer counted,
  and so fail for fields that differ from those counted. Python's appends
  without a sizer, so a field that wasn't set isn't caught: ``bytes()``
  returns a table without it, whose offset is 0. Checking the root's offsets
  in ``bytes()`` made writing the record 18% slower, so it's left to the
  caller.

Rust's writer also reports an index past its table's fields, since the parent
that the generated code hands back already carries the count. The others don't
keep that count for each nested table, so the contract doesn't promise it.
Hand-written tables use ``TableBuilder``, which checks every field.
"""

from typing import TYPE_CHECKING

from .constants import SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64
from .errors import BuildError, BuildErrorKind, DecodeError, DecodeErrorKind
from .implementation import (
    IMPLEMENTATION,
    FixedFields,
    StringVector,
    TableLayout,
    TableReader,
    TableWriter,
)
from .types import OffsetSize, OffsetType

# Generated code never imports TableBuilder, and imports float16_bits only
# for structs with float16 fields. With the native classes, deferring both
# imports leaves the Python modules they need unloaded until their first use.
# Type checkers see plain imports. With __getattr__() they'd take any name
# as an attribute of tafla.
#
# In Python 3.14, a module with a __getattr__() has no specialized lookups, so
# each tafla.TableReader takes 15 ns rather than 5. __getattr__() therefore
# removes itself once it has imported TableBuilder. A name imported from
# tafla, as the generated code imports its names, takes no longer, and
# neither does any lookup in 3.15, whose lazy imports can replace this once
# 3.14 isn't supported.
if TYPE_CHECKING:
    from .float16 import float16_bits
    from .table_builder import TableBuilder
else:

    def __getattr__(name: str) -> object:
        # Threads that call this at once store the same function or class,
        # since the import system has them wait for the module.
        global TableBuilder, float16_bits

        if name not in ("float16_bits", "TableBuilder"):
            raise AttributeError(f"module {__name__!r} has no attribute {name!r}")

        # TableBuilder needs the float16 module too. Bind the function
        # before dropping __getattr__, whichever name was used first.
        if "float16_bits" not in globals():
            from .float16 import float16_bits

        if name == "float16_bits":
            return float16_bits

        from .table_builder import TableBuilder

        # Another thread may have removed it already.
        globals().pop("__getattr__", None)

        return TableBuilder

    def __dir__() -> list[str]:
        # Without these two functions, which help() would list
        return sorted(
            {*globals(), "TableBuilder", "float16_bits"} - {"__getattr__", "__dir__"}
        )


__all__ = [
    "IMPLEMENTATION",
    "TableReader",
    "BuildError",
    "BuildErrorKind",
    "DecodeError",
    "DecodeErrorKind",
    "FixedFields",
    "OffsetSize",
    "OffsetType",
    "StringVector",
    "TableBuilder",
    "TableLayout",
    "TableWriter",
    "float16_bits",
    "SIZEOF_8",
    "SIZEOF_16",
    "SIZEOF_32",
    "SIZEOF_64",
]
