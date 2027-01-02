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

- Nested tables of an offset type of their own, written in place and read
  within their bytes, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#reading-nested-tables)
  describes, natively too:
  - `TableWriter.start_table_with_offset_type(fields, offset_type)` and
    `end_table_with_offset_type(parent)` start and end a nested table or
    vector item of another offset type than its parent's, in place of
    `start_table()` and `end_table()`. The table's offsets, counts and item
    ends are of `offset_type`, and its offset in its parent, or its end in
    the vector, of its parent's. The first returns what the second takes
    back, and raises `ValueError` for what isn't an offset type, as
    `TableLayout` does. The writer has no sizer, so a setter raises
    `BuildError` for an offset, count or item end that doesn't fit the
    table's offset type, and `end_table_with_offset_type()` for a last field
    that makes the table longer than it addresses. The error's `length` is
    that table's, counted from its own start, with its `offset_type`, rather
    than the message's length. `bytes()` follows the end of every such
    table.
  - `TableBuilder.set_table()` and `set_vector()` write a builder of another
    offset type than its parent's in place, between those calls, rather
    than into bytes of its own that they copy. The bytes are the same.
  - `TableReader.get_vector_item(position, count, index)` returns the bytes
    of a vector's item, from its start to its end, which a `TableReader` of
    the item's own layout reads, so that no read of an item of another
    offset type passes the item's end. `TableReader.offset_size()` returns
    the width of the reader's offsets, which a view of a vector compares
    with its items'.
  - `FixedFields` takes the `layout` of a vector's items, without a header,
    when their offset type is their own. `TableWriter.set_vector_tables()`
    then writes each item with that offset type and checks its length
    against it, and `TableReader.get_vector_fields()` and
    `iter_vector_fields()` read each item up to its end. With
    `by_index=True`, `iter_vector_fields()` passes the index of an item
    that its getters must read, rather than the item's position, from which
    a view finds both of its ends.
  - `TableWriter.write_table_with_offset_type(fields, values, string="")`
    and `write_array_table_with_offset_type(fields, values)` write a nested
    table or vector item of an offset type of its own whole, as
    `write_table()` and `write_array_table()` write one of its parent's,
    from a `FixedFields` that was created with the table's `layout`, which
    has no header: in place of `start_table_with_offset_type()`, the
    fields' setters or `set_fields()`, and `end_table_with_offset_type()`.
    They write the same bytes and raise the same `BuildError`, with the
    table's own length and offset type, and `TypeError` for fields whose
    layout has a header. A table or string that's too long doesn't cause
    the pure-Python writer to convert the preceding fixed fields twice.
    The code that tafla-gen generates calls them for
    a table of another offset type than a parent's that is of fixed fields,
    with or without a string, or ends in arrays of numbers.
    `write_table()` and `write_array_table()` are unchanged.
- Aligned vectors of tables, whose items each start at a multiple of an
  alignment from the start of the table that holds the vector, so that
  readers in every language can read the items' arrays in place, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#alignment-of-nested-tables)
  describes, natively too:
  - `TableWriter.set_vector_aligned(index, count, alignment)` starts a
    vector in place of `set_vector()`, and
    `TableWriter.set_item_end_aligned(vector, item, count, alignment)` ends
    each of its items in place of `set_item_end()`. The first pads before
    the vector's count, so that the first item is aligned, and the second
    after every item but the last, whose end counts the zeros. An empty
    vector isn't padded, and an alignment of 1 writes the bytes of
    `set_vector()` and `set_item_end()`. The writer has no sizer: it appends
    the padding, and a setter or `bytes()` raises `BuildError` where the
    padding makes the table too long for its offset type. Both raise
    `ValueError` for an alignment other than 1, 2, 4 or 8.
  - `TableBuilder.set_vector(items, alignment=...)` takes the alignment of a
    vector's items, 2, 4 or 8, counts their padding in the table's length,
    and writes them with those calls. The builder is then aligned to it in
    turn where `set_table()` nests it. Without `alignment`, or with 1, it
    records and writes the vector as before. The alignment must be one of
    the `int` values 1, 2, 4 or 8. Other values, including `True` and `1.0`,
    raise `ValueError`.
  - Readers read an aligned vector as any other. The code that tafla-gen
    generates for a vector that a schema declares `(aligned)` makes the
    writer's two calls.
- `TableBuilder.set_absent()` and `TableWriter.set_absent()`, natively too,
  which leave a field out of a table with the offset 0 and no value, for a
  format that lets it be absent, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describes. The runtime reads and rebuilds the cases of absent fields and
  of tables of later revisions in `conformance/presence/`.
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
- `DecodeError.kind`, a `DecodeErrorKind`, and the numbers that describe the
  error: `position`, `byte_length`, `available` and `end`, which
  `DecodeError.invalid_utf8()` and `item_ends_before_start()` build, as
  `out_of_range()` does. An error built from a message alone has no kind.
- The decode error kinds `UNSUPPORTED_VERSION`, with the header's `version`
  and the reader's `supported` one, and `VERSION_OUTSIDE_RANGE`, with the
  header's `version` and the reader's `first` and `last`, which
  `DecodeError.unsupported_version()` and `version_outside_range()` build,
  with the messages of the other runtimes, for the code that tafla-gen
  generates to raise for a table of a version that its reader doesn't read.
  `TableReader` doesn't compare versions, so the native classes, which raise
  the same `DecodeError`, raise neither.
- `BuildError`, a `ValueError`, which builders, writers and `TableLayout`
  raise for a table that they can't write, in place of the `ValueError`
  they raised before, with the same messages: `kind`, a `BuildErrorKind`,
  says why, and `version`, `offset_type`, `fields`, `fields_set`, `index`,
  `length` and `size` describe it. A `TableWriter`, which doesn't count
  fields, gives no `index` for a table too long. A message describes a
  length longer than 64 bits by its bits, as a decode error's does, so
  that a count of more digits than `sys.get_int_max_str_digits()`, which
  the pure-Python classes take, raises the build error rather than the
  conversion's `ValueError`. A negative version or struct size of a reader
  still raises `ValueError`. The native classes raise errors of the same
  class, kind and numbers for the arguments that the classes share, up to
  `sys.maxsize`.
- The runtime's decode error of each invalid table of the conformance suite
  has the kind and numbers that the suite describes, and so do those of its
  reads at the limits of each getter's bytes. Its build error of each of the
  suite's rejections does too, and the largest table next to each builds.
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
- `TableWriter.write_array_table()` and the `arrays` of `FixedFields`, which
  write a nested table of fixed fields, if any, and then only arrays of
  numbers in one call, for the code that tafla-gen generates. They write the
  bytes that the setters write, and raise what they raise. The native writer
  makes room for the whole table at once, rather than for each array.
- `TableReader.iter_vector_fields()`, which iterates over the values of a
  vector's items as `get_fields()` reads each, reading each item's end when
  it reaches the item, so that the code that tafla-gen generates iterates
  over a vector's values without reading them all at once.
- `TableBuilder.set_table_in_place()` and `set_vector_in_place()`, which
  record a nested table, or each item of a vector, among the builder's own
  fields, from a function that sets them on the builder, rather than from a
  builder of its own. They write the bytes that nested builders write, and
  the benchmarks' vector of 100 nested tables took 28% to 30% less time so
  with the native classes, and 23% less with the pure-Python ones, holding
  half the memory at its peak.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.set_bool_array()` and `TableWriter.set_bool_array()` write
  each value's truth, as `bool()` takes it, and `TableReader.get_bool_array()`
  reads a list of bools, true wherever a byte isn't 0. The native writer
  converts an exact `list` or `tuple` of bools itself.
- float16s, IEEE 754 binary16s, which `SPEC.md` adds to the format, as
  fields, in structs and in arrays aligned to 2: `TableBuilder.set_float16()`
  and `TableWriter.set_float16()` round a float, a float64, once and straight
  to the nearest float16, ties to even, to infinity of its sign from 65,520,
  and a NaN to the quiet NaN of its sign, `0x7e00` or `0xfe00`, as `SPEC.md`
  describes. `TableReader.get_float16()` widens one to a float exactly.
  `set_float16_array()` rounds the elements of any iterable as `set_float16()`
  rounds a value, and copies a buffer of float16s, such as a numpy float16
  array, as its bits, and `get_float16_array()` reads a view of the format
  `e`. `FixedFields` describes a float16 as `"e"`, and `float16_bits()`
  rounds a float to a float16's bits, which the structs that tafla-gen
  generates pack. The pure-Python classes convert with `struct`'s format
  `e`, but for a magnitude from 65,520, for which it raises, and a NaN,
  whose payload it keeps, and the native ones on the bits, to the same bits.
- A vector of strings, which `SPEC.md` adds to the format:
  `TableBuilder.set_string_vector()` and `TableWriter.set_string_vector()`
  write one from a sequence of strings, rejecting a lone surrogate as
  `set_string()` does, `TableReader.get_strings()` reads every string into a
  list, `TableReader.get_string_vector_item()` reads one from its ends, and
  `StringVector`, which `TableReader.get_string_vector()` and the code that
  tafla-gen generates for a `[string]` field return, views one: `len()`, a
  string by index, and `tolist()`.
- `TableWriter` documents that an array from a list or tuple of `int`s,
  `float`s and `bool`s holds them as they are at one moment, whatever
  another thread does to the list meanwhile. On a free-threaded build, the
  native writer locks the list while it reads it, and the pure-Python one
  doesn't.

### Changed

- The native `TableReader` converts positions and field indices faster.
  With the abi3 wheel on CPython 3.14 and an Apple M2 Pro, the handwritten
  codec read the benchmarks' vector of 100 nested tables in 26.3 µs, down
  from 29.4 µs. The generated codec reads the fields in bulk and took
  15.5 µs in both builds. Timed separately on the middle item,
  `field_offset()` took 33.1 ns, down from 39.1 ns, and `get_float32()`
  took 31.2 ns, down from 34.1 ns.
- `TableBuilder.set_vector_in_place()` uses less memory for long vectors
  with one field per item. Items can still use different setters and
  alignments. The native writer also reserves the length that the builder
  counted for any table. A vector of 2,000 items, each with a byte array
  of 4 bytes except for the first of 10,000 bytes, makes a table of 42,004
  bytes. On CPython 3.14, `tracemalloc`'s peak while building and writing
  it, including the arrays, fell from 482 KB to 144 KB with the native
  classes and from 468 KB to 149 KB with the pure-Python ones.
- Building the native module from source now requires Rust 1.101 or later,
  up from 1.88, to match the Rust runtime it uses. Installing a wheel
  still requires no Rust toolchain.
- `tafla` imports `TableBuilder` when it's first used, rather than when
  `tafla` is imported, so a program that only uses generated code loads less.
  In CPython 3.14 with the native classes, that left 34 KB of bytecode without
  docstrings rather than 91 KB, or 43 KB once it reads a vector of tables,
  converts an array that isn't a list, a tuple or a buffer of its type, or
  raises a decode error, and with the pure-Python ones 153 KB rather than
  192 KB. With the native classes, `import tafla` took 1.9 ms rather than
  2.4 ms, and 4.5 ms rather than 9.1 ms without cached bytecode. A program
  that uses `TableBuilder` loads what it did, and imports it as before. In
  Python 3.14, though not in 3.15, looking a name up in the module each time,
  as `tafla.TableReader`, takes 15 ns rather than 5 ns until the program
  first uses `TableBuilder`, and 5 ns from then on. A name imported from it,
  as the generated code imports its names, takes no longer.
- With the native classes, `import tafla` also defers loading the module
  that defines `float16_bits`. In CPython 3.14 that leaves 25 KB of bytecode
  without docstrings, down from 34 KB, even after writing and reading a
  generated `Record`. Using `float16_bits` or `TableBuilder` loads the module,
  as does the pure-Python writer on import.
- The native module aborts on a panic rather than unwinding, in the wheels
  and in a build from the source distribution. On macOS arm64 the abi3
  wheel's module is 698 KB rather than 798 KB, and the wheel 346 KB rather
  than 374 KB. The module panics only where an invariant of its own is
  broken: such a panic prints its message as before, and then ends the
  process, rather than raise PyO3's `PanicException`. The errors that the
  classes raise are unchanged.
- The wheels' native module is stripped of its symbols, and built with a
  standard library without the code that prints backtraces, by a nightly
  Rust that the repository pins. On macOS arm64 the abi3 wheel's module is
  360 KB rather than 698 KB, and the wheel 205 KB rather than 346 KB. A
  panic in the module prints its message without a backtrace, whatever
  `RUST_BACKTRACE` is. A build from the source distribution is stripped too,
  and uses the installed Rust toolchain's standard library.
- The pure-Python `TableReader` uses the known offset size and header
  size of `TableLayout.DEFAULT` directly when constructed with it.
- `TableReader`'s names follow the other runtimes', which `API.md` lists, in
  the native and the pure-Python classes: `get_size()` and `get_version()` are
  `size()` and `version()`, and `get_vector()`, which returns each item's
  bytes, is `get_vector_item_bytes()`. `get_string_vector()` returns a
  `StringVector`, which reads each string when it's asked for, as the other
  runtimes' readers do, rather than every string at once: a string that
  doesn't read raises when it's read, rather than when the vector is.
  `get_strings()` reads every string at once, as `get_string_vector()` did.
  `TableLayout`'s `sized()` and `versioned()` are `is_sized()` and
  `is_versioned()`, as in Rust, Go and C++, whose `sized()` returns a sized
  layout.
- The native and pure-Python classes share a narrower contract: for the
  calls that generated code makes, with positions, indices and counts from 0
  to `sys.maxsize`, a vector item's index of any size, and values of each
  field's type, they write the same bytes, read the same values and raise
  the same exception classes, but their messages and causes may differ.
  Outside that domain, such as for a negative field index, a value whose
  `__index__()` raises or a second `set_fields()`, each raises `TypeError`,
  `ValueError`, `OverflowError` or the argument's own error, or writes
  undefined bytes within the table, and they may differ: the native classes
  raise `OverflowError` for a negative position or field index.
  `tests/test_implementations.py` states the contract. The native classes no
  longer reproduce the pure-Python ones' behavior outside it, which took
  about 640 of their 3,830 lines of Rust.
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
- With the native module, `TableBuilder` converts an array from an exact
  `list` or `tuple` of `int`s, `float`s and `bool`s natively too, into bytes
  that it holds until it writes them, with the values and errors of
  `array()`. It still converts when the field is set, so a value that
  doesn't convert raises from its setter, as with the pure-Python classes,
  which convert as before. In CPython 3.14, the benchmarks' documents
  written from lists through `TableBuilder` took 87% less time for 100,000
  rows and 36% less for 100, and the builders suite's tables of 1,000 uint8
  arrays 32% less.
- `TableBuilder.set_vector()` counts and writes items given as `bytes`
  without a view of each. The builders suite's new row of a vector of 5,000
  tables of 32 B from bytes took 65% less time with the native classes, and
  50% less with the pure-Python ones, and its vectors of builders 1% less.

### Removed

- `TableReader` only reads tables, and its setters are removed, with
  `reset()`. Tables are written with `TableBuilder` or `TableWriter`, and
  structs and other records at fixed offsets with the standard library's
  `struct`.

### Fixed

- `TableWriter.set_vector_tables()` reports an oversized item's own
  length when the item declares the same offset type as the parent.
  The error used to include the preceding bytes of the message.
- The native `TableWriter` keeps a sized or versioned message's field
  offsets after its header when it writes a nested table of another offset
  type in one call. Writing the next field could overwrite an earlier
  offset or part of the header.
- `set_float16_array()` finds the NaNs of a list or tuple among the float16s
  that it packed, rather than converting its items to floats again to look
  for them, so that it writes a NaN as the quiet NaN even for an object whose
  conversion returns a NaN with a payload and then a number, natively too. A
  list with an item that overflows a float16 is still converted again, as
  `array("d")` converts it.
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
- `TableBuilder` writes builders nested at any depth, with either
  implementation. It wrote nested tables by recursion, one to five Python
  frames per level, so under CPython's default recursion limit, writing a
  chain of 200 to 1,000 nested tables, by how they were nested, raised
  `RecursionError`. It still recurses, which is CPython's fastest way to
  write them, but at most `TableBuilder.MAX_IN_PLACE_DEPTH`, 128, tables
  deep, three frames each at most: a builder nested where it would make
  more tables one within another, its own and those of the table that it's
  set in counted, is written into its bytes when it's set, which reads its
  buffers then, and they're copied as they are. Tables recorded in place
  with `set_table_in_place()` and `set_vector_in_place()`, whose depth is
  the caller's own recursion through their fills, nest at most that deep,
  the builder's own table included: one recorded deeper raises
  `BuildError` of the new kind `BuildErrorKind.TOO_DEEP` before its fill
  runs, where a chain of them raised `RecursionError` about 500 deep.
- An array of float16s from a list writes each NaN as the quiet NaN, with
  its sign, when the list changes while it's converted, by another thread
  or by the conversion of one of its values. The pure-Python conversion,
  which the native one takes for a list of values other than `int`s,
  `float`s and `bool`s, read the list twice: it packed its floats, and then
  checked it for NaNs, which it rounds one by one. When a NaN was packed and
  the list no longer held it, the NaN's payload was written, against
  `SPEC.md`. It now reads the list once, into a tuple.

[Unreleased]: https://github.com/snovader/tafla/commits/main/python
