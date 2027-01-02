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

- Nested tables and vector items with an offset type of their own, which may
  differ from that of the table that holds them, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#reading-nested-tables)
  describes. The parent writes the offset of the field, or the count and
  ends of the vector, that holds such a table in its own offset type.
  - `TableWriter.startTable(int fields, OffsetType offsetType)` starts a
    nested table or vector item in `offsetType`, and returns a `long` that
    holds the parent's start and offset size, which
    `TableWriter.endTableWithOffsetType(long parent)` takes back. Nothing is
    allocated for it. `startTable(int)` and `endTable(int)` are unchanged, and
    write a table in its parent's offset type.
  - `TableSizer.startTable(int fields, OffsetType offsetType)` and
    `TableSizer.endTableWithOffsetType(long parent)` count the same table,
    and throw a `BuildException` of the kind `TOO_LONG` when it ends if it's
    longer than its own offset type addresses, 255 bytes or 64 KiB, with the
    nested table's `offsetType()`, its length, and its last field as
    `index()`.
  - `TableReader.withOffsetType(OffsetType)` returns a reader of the nested
    tables of another offset type in the same bytes, for a table field,
    which reads as far as the reader that it comes from.
    `TableReader.forVectorItem(OffsetType, int end)` returns the reader of a
    vector item: the reader itself for an item of its own offset type, which
    is read in place, and otherwise one that reads nothing at or past the
    item's end, neither the item's fields nor the tables nested in it.
    `size()` of either is the position where its reads end.
  - `TableReader.getVectorItemRange(int position, int count, int index)`
    returns an item's start and end in one `long`, reading each of its two
    ends once, for `forVectorItem()`.
  - `TableReader.structOffset(int position, int size)` checks a struct
    against the end of the reader's bytes, which is the item's end in a
    reader from `forVectorItem()`, for the code that tafla-gen generates to
    read the struct straight from `bytes()`.
  - `TableBuilder.setTable()` and `setVector()` write a builder without a
    header whose layout has another offset type than its parent's straight
    into the parent, in its own offset type, as they write one of the
    parent's. It used to be written to bytes of its own, which were copied.
    A builder whose layout has a header is still copied.
  - `TableWriter.setFixedVector()` and `TableSizer.addFixedVector()` write
    and count a vector's count and ends in the offset type of the table
    that holds it, as `setVector()` and `addVector()` do, so the code that
    tafla-gen generates writes a vector of tables of fixed size together
    whatever the offset types of that table, of the items and of the tables
    nested in them are. A `TableWriter.VectorWrite` writes the ends in that
    table's offset type.
- Vectors of tables whose items are padded to an alignment, so that each
  item starts at a multiple of it from the start of the table that holds the
  vector, and the arrays of every item lie aligned in the table's bytes, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#alignment-of-nested-tables)
  describes. The padding before the first item precedes the vector's count,
  the end of each other item includes the padding after it, and none follows
  the last item. A vector without items has no padding, and an alignment of 1
  writes the bytes of a vector without one.
  - `TableWriter.setVectorAligned(int index, int count, int alignment)`
    writes the padding before the count, and then the offset and the count
    as `setVector()` does. `TableWriter.setItemEndAligned(int vector, int
    item, int count, int alignment)` writes the padding after an item that
    isn't the last, and then its end as `setItemEnd()` does. `setVector()`
    and `setItemEnd()` are unchanged, and write a vector whose items aren't
    padded.
  - `TableSizer` has no call of its own for it: `addVector(count)`, and then
    `addTable(alignment)` before each item's `startTable()`, the first too,
    count the same bytes, as `setVectorAligned()` documents.
  - `TableBuilder.setVector(List<TableBuilder> tables, int alignment)` and
    `TableBuilder.setVector(byte[][] tables, int alignment)`, and its
    `Item`'s, write a vector of builders or of bytes with each item padded
    to `alignment`, and make it the builder's own alignment, which
    `setTable(TableBuilder)` pads it to. The padding counts towards the
    length of the table that holds the vector, and not towards the items',
    so an item as long as its own offset type addresses still fits.
    `setVector(tables)` is unchanged, and doesn't pad.
  - The code that tafla-gen generates writes a vector that its schema
    declares `(aligned)` with these calls, item by item, and never with
    `setFixedVector()`. Readers read an aligned vector as any other: an
    item's end includes the padding after it, which nothing reads.
- `TableBuilder.setAbsent()`, its `Item`'s, and `TableWriter.setAbsent()`,
  which leave a field out of a table with the offset 0 and no value, for a
  format that lets it be absent, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describes. The runtime reads and rebuilds the cases of absent fields and of
  tables of later revisions in `conformance/presence/` too.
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
- `DecodeException.kind()`, which says what a read found wrong with the bytes,
  as the conformance suite names the decode errors: `OUT_OF_RANGE`,
  `INVALID_UTF8` or `ITEM_ENDS_BEFORE_START`, and `position()`,
  `byteLength()`, `available()` and `end()`, its numbers. An exception created
  from a message alone has no kind. `DecodeException.outOfRange()` creates one
  of a read past the bytes.
- The decode error kinds `UNSUPPORTED_VERSION`, with the header's `version()`
  and the reader's `supported()` one, and `VERSION_OUTSIDE_RANGE`, with the
  header's `version()` and the reader's `first()` and `last()`, which
  `DecodeException.unsupportedVersion()` and `versionOutsideRange()` create,
  with the messages of the other runtimes, for the code that tafla-gen
  generates to throw for a table of a version that its reader doesn't read.
- `BuildException`, an `IllegalArgumentException` that builders, sizers and
  layouts throw for a table that they can't write, with a `kind()` and its
  numbers: `VERSION_TOO_LARGE`, `HEADER_TOO_LONG`, `TOO_MANY_FIELDS`,
  `TOO_LONG`, `INCOMPLETE` and `NOT_WHOLE_STRUCTS`. Its messages are those of
  the exceptions that it replaces.
- The runtime's `DecodeException` of each invalid table of the conformance
  suite has the kind and numbers that the suite describes, and so do those of
  its reads at the limits of each getter's bytes. Its `BuildException` of each
  of the suite's rejections does too, and the table next to each builds,
  except where a Java array can't hold it.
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
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.setBoolArray()`, `TableSizer.addBoolArray()`,
  `TableWriter.setBoolArray()` and `TableReader.getBoolArray()`, which reads
  a `boolean[]`, true where a byte isn't 0. `getUint8Array()` and
  `getUint8ArrayView()` read the same bytes.
- `float16`, the format's IEEE 754 binary16, in fields, arrays aligned to 2
  and structs: `TableBuilder.setFloat16()` and `setFloat16Array()`,
  `TableSizer.addFloat16()` and `addFloat16Array()`, and
  `TableWriter.setFloat16()` and `setFloat16Array()` take `float`s, which
  they round to the nearest float16 with `Float.floatToFloat16()`, ties to
  even, writing a NaN as the quiet NaN `0x7e00` of its sign, without its
  payload. `TableReader.getFloat16()` and `getFloat16Array()` widen them
  exactly to `float`s with `Float.float16ToFloat()`, and
  `getFloat16ArrayView()` views their bits as a `ShortBuffer`.
  `TableWriter.float16Bits()` rounds a `float` to those bits, for the
  generated code's structs.
- Vectors of strings, which the format now has: a count, the end of each
  string and the strings' UTF-8, one after another.
  `TableReader.getStrings()` reads every string into a `String[]`,
  `getStringVector()` returns a `StringVector` that views them, and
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
- `TableWriter.setFixedVector()`, which writes a vector whose items all have
  the same length with one call of a `VectorWrite`, which writes every item
  and its end straight into the table's bytes, and
  `TableSizer.addFixedVector()`, which counts such a vector from its count and
  its items' size, and rejects items longer than a Java array can be before
  it adds them. They're for the code that tafla-gen generates for a vector
  of tables whose fields' sizes the schema fixes, which wrote the
  benchmarks' 100 nested tables from their fields in 0.24 µs rather than
  0.47 on JDK 25.

### Changed

- `TableWriter.setVectorAligned()` checks the count and computes the byte
  length of the count and item ends once per vector. `TableBuilder.setVector()`
  uses the first item's padding to check the alignment of a nonempty vector.
- `StringVector.get()` and `TableReader.getStringVectorItem()` use the string's
  checked end to compute its length, saving one offset read per lookup.
- `TableReader` wraps its bytes in a `ByteBuffer` only when a read needs
  one. Creating a reader and keeping it for later reads saves one buffer.
- `TableReader`'s names follow the other runtimes', which `API.md` lists:
  `getSize()` and `getVersion()` are `size()` and `version()`, and
  `getVector()`, which returns a copy of each item's bytes, is
  `getVectorItemBytes()`. `getStringVector()` returns a `StringVector`, which
  reads each string when it's asked for, as the other runtimes' readers do,
  rather than every string at once into a `String[]`: a string that doesn't
  read throws when it's read, rather than when the vector is. `getStrings()`
  reads every string at once, as `getStringVector()` did. `TableLayout`'s
  `sized()` and `versioned()` are `isSized()` and `isVersioned()`, as in
  Rust, Go and C++, whose `sized()` returns a sized layout;
  `TableLayout.Builder.sized(boolean)` keeps its name.
- `TableBuilder` throws a `BuildException`, an `IllegalArgumentException`, for
  a field past the table's count and for writing a table with fields left to
  set, rather than an `IllegalStateException`, since the table is one that it
  can't write rather than a use of the builder out of order. Writing twice or
  setting a field after writing still throws an `IllegalStateException`.
- An offset that points past the largest `int` throws a `DecodeException` of
  the kind `OUT_OF_RANGE`, at the position of the table whose offset it is,
  and with the offset as its byte length.
- `TableReader` reads an empty string as the constant `""`, rather than
  allocating one with the `String` constructor. In the benchmarks' strings
  suite, a table of 16 empty strings took 0.040 µs to read rather than 0.088
  on JDK 25, and 0.037 rather than 0.079 on JDK 27, and allocated 104 bytes
  rather than 488.
- `TableBuilder.setString()` records an empty string as its count alone,
  without counting its bytes or a lambda that captures it. In the benchmarks'
  strings suite, a table of 16 empty strings took 0.050 µs to write rather
  than 0.080 on JDK 25, and 0.044 rather than 0.083 on JDK 27, and allocated
  224 bytes rather than 480. The bytes written are the same.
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

### Removed

- `TableReader` only reads tables, and its setters are removed, with
  `allocate()`. Tables are written with `TableBuilder`, or with `TableWriter`
  and `TableSizer`, and structs and other records at fixed offsets with the
  standard library's `VarHandle`s.

### Fixed

- `TableSizer` accepts a struct of 0 bytes and rejects an array of 0-byte
  structs, as the builders and writers do.
- `TableBuilder.setTable(TableBuilder)` and `setVector(List<TableBuilder>)`
  reject a builder while a fill records a table in it, with
  `IllegalArgumentException`, as they reject a builder with fields left to
  set. They accepted it once that table's fields were set, and the parent's
  `bytes()` failed later.
- `TableBuilder` writes the tables nested more than 32 deep, from builders or
  recorded in place, in a loop, rather than by recursion, a few calls for each
  table. A chain of 50,000 nested builders threw `StackOverflowError` on a
  256-KiB thread stack, and now writes on it. Shallower tables are written by
  recursion as before, which is faster: in the builder benchmarks, a chain of
  200 nested builders took 9.2 µs rather than 7.6, and one of 200 tables
  recorded in place 11.1 µs rather than 10.2.

[Unreleased]: https://github.com/snovader/tafla/commits/main/java
