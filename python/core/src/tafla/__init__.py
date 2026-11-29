"""Binary tables of scalars, strings and typed arrays. ``TableBuilder`` writes a
table, checking each field as it's set and copying typed arrays in bulk, and
``TableReader`` reads fields back by offset, with arrays as views of the bytes.
Every read checks that it stays within the bytes it was given.
``TableWriter`` writes a table as the code that tafla-gen generates writes its
tables, without ``TableBuilder``'s checks, since the generated calls follow
from the schema.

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
>>> builder.set_table(series)  # copied into the table
>>> data = builder.bytes()

>>> reader = TableReader(data, LAYOUT)
>>> reader.get_version() == FORMAT_VERSION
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

A nested table, or each item of a vector, can be written in place, among its
parent's fields, rather than from a builder of its own: in the ``with`` block
of ``table()``, or of ``vector()`` and a ``table()`` for each item, which set
its fields on the parent's builder,

>>> log = TableBuilder(1)
>>> with log.vector(2) as readings:
...     for time, value in [(0, 21.75), (86400, 18.5)]:
...         with readings.table(2) as reading:
...             reading.set_uint32(time)
...             reading.set_float32(value)
>>> reader = log.finalize()
>>> items = reader.get_vector_offsets(reader.root_offset(0))
>>> [reader.get_float32(reader.field_offset(item, 1)) for item in items]
[21.75, 18.5]

or by a function that sets them, which ``set_table_in_place()`` and
``set_vector_in_place()`` call. ``reset()`` starts the next table in the same
builder, once nothing holds a view of the last one's bytes, such as the
reader, and ``to_bytes()`` returns a copy of them, which a reset doesn't
change:

>>> written = log.to_bytes()
>>> log.reset(1)
Traceback (most recent call last):
  ...
BufferError: Existing exports of data: object cannot be re-sized
>>> del reader
>>> def set_reading(item, reading):
...     item.set_uint32(reading[0])
...     item.set_float32(reading[1])
>>> log.reset(1)
>>> log.set_vector_in_place([(0, 21.75), (86400, 18.5)], set_reading, fields=2)
>>> log.to_bytes() == written
True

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
  no header, and its offsets count from its own start.
- Arrays and strings start with their element count. Typed arrays are padded so
  that their elements are aligned to their size from the table's start.
- An array of bools is a ``uint8`` array of 1 and 0, which
  ``set_bool_array()`` writes from bools and ``get_bool_array()`` reads into
  a list of bools, true wherever a byte isn't 0. ``get_uint8_array()`` reads
  its bytes in place.
- A struct is its scalars, one after another without padding, and isn't
  aligned. An array of structs starts with their count, and is padded so that
  the structs are aligned to the size of their largest scalar.
- ``set_table()`` aligns a nested table to the largest alignment of its arrays
  when given its builder, and to 4 bytes by default when given bytes.
- A vector starts with its item count, then the end of each item, counted from
  the vector's start, and then the items. An item starts where the one before
  it ends, so ``get_vector_offset()`` finds any item from two ends.
- A vector of strings lays out its count and ends as a vector of tables does,
  and then each string's UTF-8, one after another, without a count of its
  own. ``get_string_vector()`` reads every string, and
  ``get_string_vector_item()`` one from its two ends, as a ``StringVector``
  reads it.

Implementations
---------------

tafla's classes, ``TableLayout``, ``FixedFields``, ``TableWriter``,
``TableBuilder``, ``TableReader`` and ``StringVector``, have two
implementations with the same API, conversions and errors: a native one,
written in Rust, which the platform wheels hold, and a pure-Python one, which
the pure ``py3-none-any`` wheel holds alone. ``tafla`` uses the native classes when
they're installed, and the pure-Python ones otherwise or when the environment
variable ``TAFLA_PUREPYTHON`` is set to anything but the empty string, which
is read once, at import. Native classes that are installed but fail to
import, such as ones built for another Python, warn with ``RuntimeWarning``
before the pure-Python ones are used. ``IMPLEMENTATION`` says which:
``"native"`` or ``"python"``. The implementations never mix: a native builder
finalizes into a native ``TableReader``, and a pure-Python one into a
pure-Python one.

A native method does in one call what the pure-Python one does in several
Python calls, so the tables that generated code writes and reads take about
half the time with the native classes, and those that ``TableBuilder``
writes less. Both implementations' docstrings
describe the same behavior, and the tests compare them call by call, errors
and their messages included. They differ only in these ways:

- A ``TableWriter`` or ``TableBuilder`` is for one thread at a time.
  Free-threaded Python runs threads in parallel, and a native one then
  raises ``RuntimeError`` for a call while another thread's call to it runs,
  other than a ``fill`` that the call runs, where the pure-Python one writes
  undefined bytes. A native in-place setter whose ``fill`` returns while
  another thread's call runs waits for that call to end, and an interrupt
  meanwhile, such as Ctrl-C's ``KeyboardInterrupt``, raises from it and
  leaves the nested table unfinished, which an in-place setter that it's
  nested in rolls back. A ``TableReader`` can be read by several threads at
  once, except that CPython's free-threaded builds, 3.14 and 3.15 at least,
  release a ``memoryview`` that threads slice at once, which each
  implementation's array reads do, and the pure-Python one's string reads,
  so that they raise ``ValueError``: python/cpython#127716. The native
  string reads don't slice it.
- The iterator that ``TableReader.iter_vector_fields()`` returns is for one
  thread at a time too: a native one raises ``RuntimeError`` for a call
  while another thread's call to it runs, where the pure-Python one, a
  generator, raises ``ValueError``.
- A ``TypeError`` for using the API wrongly, such as for bytes that aren't
  C-contiguous, may be worded differently.
- The native classes can't be subclassed: Python raises ``TypeError`` for a
  class derived from one.
- The capacity of ``TableBuilder.with_capacity()``, and the capacity of a
  builder's bytes across a ``reset()``, are kept by the native builder
  alone. The pure-Python one
  writes into a ``bytearray``, which grows as CPython grows it, and gives its
  capacity back when the next table truncates it.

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
  converts an iterable, at about 13 ns per element: a table of 27,028 floats
  took 5 µs to write from an ``array("f")`` and 0.36 ms from a list.
- **Array reads return views.** A view shares the bytes' storage, so it's free
  and reflects later changes to the bytes. Unlike typed arrays in JavaScript,
  a ``memoryview`` reads elements at any alignment, so arrays received at an
  odd offset are views too. On a big-endian host, arrays of multi-byte
  elements are copies, with each element's bytes swapped to the host's order.
- **Read arrays whole.** Each scalar getter is a call with a range check:
  summing a 27,028-element float32 array with ``get_float32()`` took 3.4 ms,
  against 0.24 ms through the array's view.
- **Write nested tables in place, especially large ones.** A table nested
  from its builder is copied into its parent as its bytes, as one nested as
  bytes is, so the parent holds and copies a large nested table twice, and
  each builder that it's nested in copies it again: nesting a builder of
  1,000,000 float64s took 0.36 ms and held 16 MB at its peak, and nesting
  that in 7 more builders, one in each, took 1.9 ms. ``set_table_in_place()``
  and ``set_vector_in_place()`` write nested tables among their parent's
  fields instead, from a function that sets them, without a builder for each
  or a copy: the same table took 0.13 ms and held 8 MB, and 0.13 to 0.14 ms
  in the 16th of 16 tables in place, each in the next. A field that raises a
  table's alignment pads it, and the tables in place that it's nested in,
  which moves what they hold so far, so set the arrays of the widest
  elements first, while the tables are small. A table built elsewhere, or
  nested more than once, still needs a builder.
- **Small tables cost their calls.** Each field is a call to set, which
  writes it: one call into native code with the native classes, and several
  Python calls with the pure-Python ones, which take far more than
  allocating and copying a small table's bytes. A ``with`` block of
  ``table()`` is three calls, where ``set_table_in_place()`` and its fill are
  two, which shows for many small tables in pure Python.
- **Reuse a builder for many tables.** ``reset()`` starts the next table in
  the same builder, rather than creating one, and the native builder keeps
  its bytes' capacity, so a loop that resets a builder for each table
  allocates once. Copy each table with ``to_bytes()``, or release its view,
  such as in a ``with builder.bytes() as view:`` block, before the next
  ``reset()``. A native builder reset for each record, copied with
  ``to_bytes()``, took 0.21 µs rather than 0.32 µs for a new builder and
  its ``bytes()``; a pure-Python builder saves only creating itself, 2%.
  ``with_capacity()`` gives the native builder the room for a large table
  at once, rather than as its fields grow it.
- **Declare the alignment of a table in place whose wide arrays follow narrow
  ones.** ``alignment=8`` pads the table for its 64-bit arrays before its
  fields are set, rather than when the first of them is, which moves what's
  written of it so far: 1,000,000 uint32s and then as many float64s took
  0.90 times as long so, in either implementation. In a small table, where
  little moves, it took 1.02 to 1.12 times as long.

Conversions
-----------

``TableBuilder`` and ``TableWriter`` convert each value to its field's type
as ``struct`` and ``array`` convert it, and raise from its setter for one they
can't write:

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
A lone surrogate in a string                ``UnicodeEncodeError``, a
                                            ``ValueError``
A value in an array of bools                1 if it's true, as ``bool()``
                                            takes it, and 0 if it's false,
                                            or its error from the setter if
                                            its truth raises
A value whose ``__index__()`` or            Its error from an array and from
``__float__()`` raises                      an integer scalar, but
                                            ``ValueError`` from a float scalar,
                                            and from an integer scalar for an
                                            error that ``struct`` raises
                                            itself: ``OverflowError``,
                                            ``IndexError`` or ``struct.error``
==========================================  ===================================

Validation and errors
---------------------

Validation is always on:

- Every read checks its range against the bytes the ``TableReader`` was given
  and raises ``DecodeError`` if it would leave them, at any position, however
  large. Strings must be valid UTF-8, and so must each string of a vector of
  strings, on its own, which is checked when it's read, and vector items must
  start no later than they end. A truncated or corrupted buffer therefore
  raises rather than returning values from outside it.
- ``DecodeError`` is a ``ValueError``. Its message gives the read's position
  and length and the bytes available, and an invalid string's error has the
  ``UnicodeDecodeError`` as its cause. Positions, lengths and indices of more
  than 64 bits are given by their bit length, such as ``<15001-bit integer>``,
  since Python converts at most ``sys.get_int_max_str_digits()`` digits to a
  string. So no error fails to build, whatever that limit is.
  ``DecodeError.out_of_range()`` builds the error of a read outside the bytes,
  as the structs that tafla-gen generates raise it.
- Checks can't tell a value that was corrupted within range from a real one,
  such as an offset that points at another field. A format that needs that
  guarantee can add a checksum.

Using the API wrongly raises other errors, whatever the bytes:

- A buffer that isn't C-contiguous, such as a slice with a step, raises
  ``TypeError`` where it's taken as bytes: by ``TableReader()``, whose reads
  return views of the bytes rather than of a copy, and as a struct, or a table
  or vector item, by a builder's setter. Array setters convert it instead.
- ``TableLayout`` raises ``ValueError`` for a version that doesn't fit in its
  offset type, and ``TypeError`` for one that isn't an integer.
- ``TableBuilder`` raises ``ValueError`` for more or fewer fields than it was
  created with, or a table written in place whose slots alone are too long
  for its ``offset_type``, and for a vector of ``vector()`` that holds more or
  fewer items than its count. ``reset()`` raises ``BufferError`` while a view
  of the last table's bytes is held, as a ``bytearray`` does. A field that would make the table too long for its
  ``offset_type`` raises ``ValueError`` from its setter and isn't added. A
  value that its field's type can't hold raises as Conversions lists, and
  isn't added either. A field set after ``finalize()`` raises ``TypeError``.
- ``TableWriter`` raises the errors of ``TableBuilder`` for the same values,
  and ``ValueError`` for a table too long for its ``offset_type`` from the
  setter whose offset or count doesn't fit, or from ``bytes()``. It doesn't check the order of its calls, as the
  next section describes.
- An alignment other than 1, 2, 4 or 8 raises ``ValueError`` from
  ``set_struct_array()`` and ``set_table()``.
- A struct size less than 1 raises ``ValueError`` from
  ``set_struct_array()`` and ``get_struct_array()``, and so do bytes that
  aren't a whole number of structs from ``set_struct_array()``.
- ``get_vector_offset()`` raises ``IndexError`` for an item outside the
  vector, and so do ``get_vector_item_offset()`` and
  ``get_string_vector_item()``, and a ``StringVector`` for a string outside
  it.
- ``set_string_vector()`` raises ``TypeError`` for a ``str``, which is a
  sequence of its characters.
- ``get_version()`` raises ``TypeError`` when the layout has no version.

TableWriter's contract
----------------------

``TableWriter`` is the target of the generated code, whose calls follow from
the schema, so it doesn't check them again. Its contract:

- Every field is set, in index order, each once, and each vector item is
  followed by its ``set_item_end()``.
- ``set_fields()`` and ``write_table()`` take the ``FixedFields`` of the
  table's leading fields, and those fields' values in order, with a nested
  table's in place of it.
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

from .constants import SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64
from .errors import DecodeError
from .implementation import (
    IMPLEMENTATION,
    FixedFields,
    StringVector,
    TableBuilder,
    TableLayout,
    TableReader,
    TableWriter,
)
from .types import OffsetSize, OffsetType

__all__ = [
    "IMPLEMENTATION",
    "TableReader",
    "DecodeError",
    "FixedFields",
    "OffsetSize",
    "OffsetType",
    "StringVector",
    "TableBuilder",
    "TableLayout",
    "TableWriter",
    "SIZEOF_8",
    "SIZEOF_16",
    "SIZEOF_32",
    "SIZEOF_64",
]
