# Changelog

The changes in each release of `io.github.snovader.tafla:tafla` on Maven
Central, tafla's runtime for Java. Each of tafla's packages has a version and
a changelog of its own, as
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
- Bounds-checked reads, which fail on malformed input with
  `DecodeException`.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
- `TableReader.getVectorItemOffset()`, which finds a vector item from the count
  that `getVectorLength()` read, so that a reader of several items reads and
  checks the count once.
- `TableReader.getVectorItemsStart()`, where a vector's items start, and
  `getVectorItemEnd()`, which reads where a vector item ends after checking it
  against where it starts, so that a reader of the items in order carries each
  item's end to the next and reads one end for each item, as
  `getVectorOffsets()` does, where `getVectorItemOffset()` reads two. The
  benchmarks' generated view summed every item of a vector of 100 tables so
  in 0.427 µs, against 0.490 µs with `getVectorItemOffset()`.
- `TableSizer.writer(byte[])`, which writes a table into the start of bytes
  that the caller owns and reuses rather than into new bytes.
- `TableWriter.setStructs(int, int, int, int, StructFill)`, which writes an
  array of a count of structs straight into the table, each with a fill that
  writes struct `index` at an offset in the table's bytes, without an array
  of the structs. The generated code of the benchmarks' array of 100
  structs wrote it so in 0.109 µs rather than 0.338 µs from records.
- `TableBuilder.setTable(int, Consumer)` and
  `setVector(int, int, ObjIntConsumer)`, which record a nested table, or each
  item of a vector, straight among the builder's own fields, through the
  `TableBuilder.Item` that the fill sets its fields on, rather than from a
  builder of its own. They write the bytes that nested builders write, and
  leave the builder as it was if the fill throws or leaves fields unset. The
  benchmarks' vector of 100 nested tables took 3.8 µs so, against 4.3 µs
  from a builder per item, and allocated 13.0 KB rather than 29.1 KB.
- `TableBuilder.finish()`, which returns a read-only, little-endian
  `ByteBuffer` view of the table in the builder's buffer, without copying it,
  and `writeTo(OutputStream)`, which writes the table to a stream from the
  buffer. `bytes()` still copies the table. From a new builder, the
  benchmarks' record took 0.48 times as long to write as the recording
  builder took with `finish()`, the document of 100 rows 0.95 times, and of
  100,000 rows 1.04 times.
- `TableBuilder.reset()`, which starts the next table in the same buffer,
  whatever state the builder is in, so that a builder that writes many
  tables allocates its buffer once, and `TableBuilder.withCapacity()`, which
  starts a builder with room for a table known to be large. A builder reset
  for each table, whose table `finish()` viewed, wrote the benchmarks' record
  in 0.43 times the recording builder's time, the document of 100 rows in
  0.88 and of 100,000 rows in 0.62, and the vector of 100 nested tables in
  0.33, allocating only the view. With room for the document,
  `withCapacity()` and `bytes()` took 1.05 and 1.91 times.
- `TableBuilder.setTable(int, int, Consumer)`, which pads a table in place
  for an alignment declared before its fill runs, so that it's written where
  it stays rather than moved by its padding once its fields are set, as
  `setTable(int, Consumer)` moves it. If the fields need more, it's moved by
  the rest. The benchmarks' chain of 1,000 tables in place, each padded,
  took 0.55 times the recording builder's time with each table's alignment
  declared, against 4.5 times without.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.setBoolArray()`, `TableSizer.addBoolArray()`,
  `TableWriter.setBoolArray()` and `TableReader.getBoolArray()`, which reads
  a `boolean[]`, true where a byte isn't 0. `getUint8Array()` and
  `getUint8ArrayView()` read the same bytes.
- Vectors of strings, which the format now has: a count, the end of each
  string and the strings' UTF-8, one after another.
  `TableReader.getStringVector()` reads every string into a `String[]`, and
  `getStringVectorItem()` reads one from its ends and the count that
  `getVectorLength()` read, without reading the others. `StringVector`
  views the strings as a random-access, unmodifiable `List`, whose `get()`
  reads a string from its ends and whose iterator reads each string's end
  once. Each string is decoded and checked as UTF-8 on its own, so an end
  that splits a character fails the strings on both sides of it.
  `TableSizer.addStringVector()`, `TableWriter.setStringVector()` and
  `TableBuilder.setStringVector()` write them from a `List<String>`, with
  lone surrogates replaced by U+FFFD, and encode the strings of 64 `char`s
  or more once, as they do a string field. tafla-gen's `[string]` fields
  read and write them.

### Changed

- `TableBuilder` and `TableSizer` encode a string of 32 `char`s or more with
  `String.getBytes` and copy it, rather than from 64, and write a shorter one
  a `char` at a time, in place. In the benchmarks' strings suite on JDK 25, a
  table of 16 strings of 63 ASCII `char`s took 0.27 µs to write with
  `TableBuilder` rather than 0.65, and of 32 ASCII `char`s 0.23 rather than
  0.42; strings of 63 `char`s whose last took 3 bytes took 0.81 µs rather than
  1.15.
- `TableSizer` and `TableBuilder` check a string of 32 `char`s or more for lone
  surrogates in a loop that calls only `charAt()`. The code that tafla-gen
  generates inlines the sizer once for each string field, and C2 stops
  inlining once a method's graph is large, which could leave one field's loop
  calling `length()` and `isSurrogate()` for every `char`. In the strings
  suite on JDK 27, tafla-gen wrote 16 strings of 32 ASCII `char`s in 0.30 µs
  rather than 0.42, of 63 in 0.33 rather than 0.56, and of 1,024 in 1.5 rather
  than 5.3; such slow JVMs were 58 of 72 across its long rows, and none with
  the change.
- A layout holds its table's version, `TableLayout.builder().version(1)`,
  rather than only whether the header has a slot for one, and the builder's
  `versioned()` is gone. `TableBuilder` and `TableSizer` take the version
  from the layout rather than as a constructor argument, so a version
  missing from or given for a layout can no longer be written. A version
  that doesn't fit the offset type throws from the layout's `build()` and
  `withVersion()`, once, rather than from each builder. `withVersion()`
  returns a layout for another version of the same format, and `version()`
  the layout's own. Readers read tables of any version, as before.
- The project is named tafla rather than buffy.
- The class that reads a table is `TableReader` rather than `ByteBuffer`,
  which shared its name with `java.nio.ByteBuffer`.
- `TableBuilder` writes nested builders 5% faster: the benchmarks' vector of
  100 nested tables took 4.4 µs from a builder per item, against 4.6 µs.
- A layout's offset width is its offset type, `uint8`, `uint16` or `uint32`,
  in the API and its errors.
- `TableReader` reads a vector item in place within its message, as the format
  now specifies, including an item whose offsets point past its end.
- `TableReader` reads scalars, offsets and counts from its bytes through
  `VarHandle`s, rather than through a wrapped `java.nio.ByteBuffer`, with
  the same checks and `DecodeException`s. The benchmarks' hand-written read
  of the vector of 100 nested tables takes 0.48 µs rather than 0.54.
- `TableBuilder` copies arrays in bulk inline, as tafla-gen's code did.
  Before any copy compiles, the runtime loads the JDK class that C2 needs in
  order to inline NIO's bulk copies. The JDK loaded it itself after
  `TableBuilder`'s copies had compiled, in every run of the benchmarks'
  document of 100 rows, so that each copy was a call that allocated two
  views. The document took 0.128 µs to write rather than 0.146, and 1,704
  bytes rather than 1,928.
- `TableBuilder` writes each field, and its offset, into one buffer when it's
  set, copying its value, rather than recording each field and writing them
  all in `bytes()`, which copies the table out of the buffer. The bytes and
  the calls are the same. An array, a struct's bytes or a table's bytes is
  copied when its setter is called, so it can change once the setter returns:
  the contract that arrays mustn't change before `bytes()` is gone. A nested
  builder's table is copied too if it's shorter than 512 bytes, and otherwise
  kept, with the tables that it keeps, and written into the outermost table
  once, when that's written, so a chain of nested builders takes time and
  memory that grow with its depth rather than with its square. Either way the
  nested builder can be reset at once: one whose table is kept starts its next
  table in a new buffer. The buffer starts with room for 128 bytes, and when a
  field outgrows it, makes room for the table's other fields, each as long. As
  the fastest of 3 rounds against the recording builder, the benchmarks'
  record took 0.54 times as long to write, the vector of 100 nested tables
  0.40 times, allocating 7.8 KB rather than 13.0, 16 short strings 0.72 to
  0.75 times, and trees of builders of depth 4 and fanout 10, and of depth 12
  and fanout 2, 0.84 and 0.88 times. From a new builder, tables of values of
  hundreds of bytes are slower, since Java zeroes each buffer that the builder
  allocates, and `bytes()` allocates the table again:
  - the document of 100 rows, by 18%, allocating 2,872 bytes rather than
    1,696, and of 100,000 rows, by 1.95 times, allocating 2.4 MB rather than
    1.2;
  - tables of 4 to 1,000 arrays of 100 to 256 bytes, or of 5 to 33
    `float64[100]`s, by 1.38 to 1.76 times;
  - tables of 16 strings of 256 or 1,024 chars, by 12% and 59%;
  - the array of 100 structs, by 9%, allocating 3,808 bytes rather than
    2,440;
  - tables nesting builders: the documents with their columns from a builder,
    by 1.45 times for 100 rows and 2.15 for 100,000, chains of 10, 100 and
    1,000 builders of a string, by 1.41, 1.31 and 1.06 times, and vectors of
    1,000 builders, by up to 2.0 times, since each builder allocates a buffer
    of its own;
  - a chain of 1,000 tables in place, each padded, by 4.5 times, since each
    table is moved by its padding with the tables in it, so that the time
    grows with the square of the depth;
  - the document of 100,000 rows whose columns are moved by their padding, by
    2.4 times.

  `finish()` saves the copy, `reset()` the buffer's allocation and
  `withCapacity()` its growth, and a declared alignment the moves, as their
  entries say. A vector in place whose items make a table of `uint32` offsets
  too long may need 2 GiB of memory before it's rejected, and throw an
  `OutOfMemoryError` first, where the recording builder threw an
  `IllegalArgumentException`.
- `TableBuilder` rejects a builder nested while a fill writes a table in it
  with an `IllegalArgumentException`, rather than writing a table that the
  parent's `bytes()` then failed on. The message of `bytes()` in that state
  says that a fill writes the table, rather than records it.

### Removed

- `TableReader` only reads tables, and its setters are removed, with
  `allocate()`. Tables are written with `TableBuilder`, or with `TableWriter`
  and `TableSizer`, and structs and other records at fixed offsets with the
  standard library's `VarHandle`s.

### Fixed

- `TableSizer` accepts a struct of 0 bytes and rejects an array of 0-byte
  structs, as the builders and writers do.

[Unreleased]: https://github.com/snovader/tafla/commits/main/java
