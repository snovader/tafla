# Changelog

The changes in each release of `tafla` on PyPI, tafla's runtime for Python.
Each of tafla's packages has a version and a changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. The format is that of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release. Changed, Removed and Fixed list what changed since the
repository's first commits, for code built from its source before the release.

### Added

- The runtime, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` and
  `TableWriter` write tables, and `TableReader` reads them.
- The classes that generated code uses have a native implementation, written
  in Rust, which the wheels for Linux, macOS and Windows hold, and a
  pure-Python one, which installs on any other platform.
- Bounds-checked reads, which fail on malformed input with `DecodeError`.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
- `TableReader.get_vector_item_offset()`, which finds a vector item from the
  count that `get_vector_length()` read, so that a reader of several items
  reads and checks the count once.
- `TableReader.get_fields()`, which reads every field of a table at once, when
  its offsets are those that `TableWriter` writes, for the code that tafla-gen
  generates.
- `TableWriter.write_fields()` and `TableReader.read_fields()`, which write
  a message of only the fields that a `FixedFields` describes into bytes of
  its own, and read their values back, each in one call and without a
  writer or a reader, for the code that tafla-gen generates.
- `TableReader.iter_vector_fields()`, which iterates over the values of a
  vector's items as `get_fields()` reads each, reading each item's end when
  it reaches the item, so that the code that tafla-gen generates iterates
  over a vector's values without reading them all at once.
- `TableBuilder.set_table_in_place()` and `set_vector_in_place()`, which
  write a nested table, or each item of a vector, among the builder's own
  fields, from a function that sets them on the builder, rather than from a
  builder of its own. They write the bytes that nested builders write, and
  the benchmarks' vector of 100 nested tables took 28% to 30% less time so
  with the native classes, and 23% less with the pure-Python ones, holding
  half the memory at its peak.
- `TableBuilder.table()` and `TableBuilder.vector()`, context managers whose
  `with` blocks write a nested table, or a vector of them, in place, as
  `set_table_in_place()` and `set_vector_in_place()` write them from fills.
  A vector's items are the `table()` blocks within its block, and may each
  hold any number of fields. A block that raises, or leaves fields or items
  unset, is rolled back.
- `TableBuilder.reset()`, which starts the next table in the same builder,
  and `TableBuilder.to_bytes()`, which returns a copy of the table's bytes.
  The native builder keeps its bytes' capacity from one table to the next:
  a native builder reset for each table and copied with `to_bytes()` wrote
  the benchmarks' record in 0.67 of the time of a new builder and its
  `bytes()`, and the 100-row document in 0.70. While the last table's bytes
  are held, by a view such as one that `bytes()` returned or the reader of
  `finalize()`, or by a table that the builder is nested in, `reset()`
  writes the next table in new bytes and leaves them as they are.
- `TableBuilder.with_capacity()`, which creates a builder whose native bytes
  have room for a table expected to take that many, allocated at once.
- `alignment` for a table written in place, by `set_table_in_place()` or
  `table()`, which pads it before its fields are set, rather than as they
  raise its alignment, which moves what's written of it so far.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.set_bool_array()` and `TableWriter.set_bool_array()` write
  each value's truth, as `bool()` takes it, and `TableReader.get_bool_array()`
  reads a list of bools, true wherever a byte isn't 0. The native writer and
  builder convert an exact `list` or `tuple` of bools themselves.
- A vector of strings, which `SPEC.md` adds to the format:
  `TableBuilder.set_string_vector()` and `TableWriter.set_string_vector()`
  write one from a sequence of strings, rejecting a lone surrogate as
  `set_string()` does, `TableReader.get_string_vector()` reads every string
  into a list, `TableReader.get_string_vector_item()` reads one from its ends,
  and `StringVector`, which the code that tafla-gen generates returns for a
  `[string]` field, views one: `len()`, a string by index, and `tolist()`.

### Changed

- A layout holds its table's version, `TableLayout(version=1)`, rather than
  only whether the header has a slot for one, and the argument `versioned` is
  gone. `TableBuilder`, `TableWriter` and `TableWriter.write_fields()` take
  the version from the layout rather than as an argument of their own, so a
  version missing from or given for a layout can no longer be written, and
  `TableLayout` has no type parameter. A version that doesn't fit the offset
  type raises `ValueError` from `TableLayout()`, once, rather than from each
  builder. `with_version()` returns a layout for another version of the same
  format, and `version()` the layout's own. Readers read tables of any
  version, as before, and `TableReader.read_fields()` still takes the version
  to check.
- The project is named tafla rather than buffy.
- The class that reads a table is `TableReader` rather than `ByteBuffer`.
- A layout's offset width is its offset type, `uint8`, `uint16` or `uint32`,
  in the API and its errors.
- `TableReader` reads a vector item in place within its message, as the format
  now specifies, including an item whose offsets point past its end.
- The native `TableWriter` converts an array from an exact `list` or `tuple`
  of `int`s, `float`s and `bool`s itself, straight into the table's bytes,
  rather than into an `array` that it copies, with the values and errors of
  `array()`, which still converts anything else. The benchmarks' documents
  written from lists took 87% less time for 100,000 rows and 69% less for
  100, with the native module built for the Python it runs on, and 55% and
  48% less with the abi3 wheels', whose stable ABI makes a call for each
  element.
- `TableBuilder` writes each field into the table's bytes when it's set,
  rather than recording it and writing every field through a `TableWriter`
  in `finalize()`, and has a native implementation, in `tafla._native`, as
  the other classes do, with the pure-Python one elsewhere. With the native
  module, the comparison's vector of 100 nested tables took 83% less time,
  the record 76% less and the 100-row document 78% less, and documents
  written from lists 85% to 88% less, since their lists are converted
  natively too. With the pure-Python classes, the vector took 35% less and
  the 100-row document 43% less. No row of the comparison took longer, but a
  table written in place whose wider arrays follow narrower ones does, as
  below. Its API and the bytes it writes are unchanged, and so are its
  errors, but for when some of them are raised:
  - A scalar that its type can't hold raises `ValueError` from its setter,
    rather than from `finalize()` or `bytes()`, and isn't added.
  - Arrays, structs and tables given as buffers are copied when they're set,
    so a buffer changed after its setter returns doesn't change the table,
    and one whose length changed no longer raises from `finalize()`.
  - A nested builder is copied into its parent's bytes rather than written
    from its fields: when it's set, or, once it's 4 KiB or more natively and
    64 KiB in pure Python, or keeps builders itself, kept and copied once,
    when the outermost table is finished, so that a builder isn't copied
    again at each builder that it's nested in. Nesting a builder of
    1,000,000 float64s takes as long as before, once or in 7 more builders,
    one in each, but peaks at 16 MB rather than 8, since the builder and
    its parent each hold it. A chain of 2,000 builders, each of a 100-byte
    string and the builder before it, took 0.50 ms natively and 2.8 ms in
    pure Python, where `finalize()` raised `RecursionError`. Written in
    place with `set_table_in_place()`, a large table takes as long as
    before, however deep the tables in place around it, and is held once. A
    builder whose layout has a header is no longer finalized by nesting it.
  - A field that raises the alignment of a table written in place pads it,
    and the tables in place that it's nested in, before the field is
    written, which moves what they hold so far: 1,000,000 uint32s and then
    as many float64s took 1.23 times as long as before natively, and 1.15
    times with the pure-Python classes, and columns of 27,028 uint32s,
    float32s and float64s, in that order, 1.14 and 1.20 times. Set the
    widest first, the million of each took 0.57 times as long natively, and
    as long as before with the pure-Python classes, since the widest array
    first moves only what's before it, such as the slots.
  - `finalize()` or `bytes()` within a `fill`, or nesting the builder in
    another table there, raises `ValueError` itself, rather than the
    in-place setter raising once `fill` returns.
  - `set_vector_in_place()` iterates its values with the builder in the
    vector's state, as between items, so a field set or the builder written
    from the values' iterator raises `ValueError`, rather than writing over
    the vector.
  - Arguments of the wrong type raise `TypeError` from the pure-Python
    builder too, as the native one takes them: `set_string()` of anything but
    a `str`, which raised `AttributeError`, and a struct size or a count of
    fields that isn't an integer, which raised `struct.error` or was taken.
    A `str` subclass's own `encode()` isn't called.
  - A table written in place whose slots alone are longer than the offset
    type addresses raises `ValueError` before `fill` runs, as
    `TableWriter.start_table()` does.
  - The native `TableBuilder` can't be subclassed, and is for one thread at a
    time, as the native `TableWriter` is.

### Removed

- `TableReader` only reads tables, and its setters are removed, with
  `reset()`. Tables are written with `TableBuilder` or `TableWriter`, and
  structs and other records at fixed offsets with the standard library's
  `struct`.

### Fixed

- `TableReader` fails with `DecodeError` on huge positions and non-contiguous
  buffers.
- `get_vector_offsets()` returns positions past 4 GiB rather than
  overflowing.
- A scalar setter of `TableWriter` that raises leaves the table as it was,
  rather than pointing the field's offset at the next field's value.
- The runtime rejects an alignment other than 1, 2, 4 or 8, as Java's does,
  rather than padding to it or dividing by zero.
- The runtime raises `ValueError` for a float32 too large for its type.
- While a view of a `TableWriter`'s bytes is held, the native writer raises
  `BufferError` only for a call that would change their length, as the
  pure-Python one does, rather than for any call that appends, even nothing:
  `start_table(0)`, an empty struct's `set_struct()`, or `set_fields()` and
  `write_table()` for no leading fields write in place. `set_fields()` and
  `write_table()` pack their values before the view fails them, so a value
  that can't be written raises the setter's error in both.
- `TableWriter.start_table()` raises `ValueError` for a nested table whose
  slots alone are longer than the offset type addresses, as the constructor
  does for the root's header, rather than `MemoryError` or `OverflowError`
  from allocating them, which differed by the count and the implementation.
- A scalar setter of an integer field raises `ValueError` for a value whose
  `__index__()` raises an error that `struct` raises itself, `OverflowError`,
  `IndexError` or `struct.error`, in both implementations, and so do
  `set_fields()`, `write_table()`, `set_vector_tables()` and `write_fields()`.
  The native ones raised the value's error as it was, where the pure-Python
  ones, which can't tell it from `struct`'s, raised `ValueError`.

[Unreleased]: https://github.com/snovader/tafla/commits/main/python
