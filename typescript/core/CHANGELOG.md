# Changelog

The changes in each release of `tafla` on npm, tafla's runtime for TypeScript.
Each of tafla's packages has a version and a changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. The format is that of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release. Changed, Removed and Fixed list what changed since the
repository's first commits, for code built from its source before the release.

### Added

- `schemaLayout()`, `newTableReader()` and `newTableSizer()` in
  `tafla/generated` let generated readers, including readers of nested tables,
  leave the checks and build errors of `TableLayout.create()` out of a bundle.
  The same applies to a reader or builder that uses the default layout. The
  public constructors still take a `TableLayout`.
- `readVersion(bytes, position, size)` in `tafla/generated` reads a message's
  version directly from its header. Generated version queries can now leave
  `TableLayout` and `TableReader` out of a bundle.
- Nested offset types: a nested table without a header can have another offset
  type than its parent, as `SPEC.md` describes under "Reading nested tables".
  - `TableSizer.startTable(fields, offsetType)` and
    `TableWriter.startTable(fields, offsetType)` start a nested table with its
    own offset type, `'uint8'`, `'uint16'` or `'uint32'`. Without the second
    argument they start a table of its parent's offset type, as before. They
    throw `RangeError` for any other value.
  - `endTableWithOffsetType(writer, parent)`, of the new entry
    `tafla/generated`, ends such a table on a sizer or a writer in place of
    `endTable(parent)`, with what that `startTable()` returned. It throws a
    `BuildError` of kind `'too-long'` if the table is longer than its offset
    type addresses, and gives the parent its offset type back.
  - `TableBuilder.setTable()`, `setVector()` and `finalize()` write a headerless
    builder of another offset type than its parent's straight into the parent,
    as they write one of the parent's, rather than finalizing and copying it.
    The bytes are the same.
  - `TableReader.view()` exposes the raw `DataView` over the reader's bytes,
    shared with generated getters. It keeps its original length and uses
    `DataView`'s own errors. Checked reads still throw `DecodeError`.
  - The entry `tafla/generated` exports the reads of such tables for generated
    code, which take the parent's `TableReader`:
    `getTableReader(reader, position, layout)` reads a table field of its own
    layout up to its parent's end, and
    `getVectorItemReader(reader, position, count, index, layout)` an item up to
    its own end.
    `getVectorItemBounds(reader, position, count, index, offsetSize?)` returns
    an item's start and end, and `getVectorItemBounds8()`,
    `getVectorItemBounds16()` and `getVectorItemBounds32()` the same for a
    vector whose own offset type is known.
    `getVectorItemEnd(reader, position, index, start)` reads one end in a
    forward scan. `fieldOffset8()`, `fieldOffset16()` and `fieldOffset32()`,
    each `(reader, table, index, end, size?)`, find a field of a table of that
    offset type. They check the slot and the `size` bytes of a scalar or struct
    against the supplied end, even when a nested table shares its parent's
    reader and uses a different offset type. An index outside the vector throws
    `RangeError`, and bytes that leave the item or the table throw
    `DecodeError`.
  - The package has a second entry, `tafla/generated`, for those functions. Both
    entries re-export their names from one runtime per platform. Code that
    imports `tafla` is unchanged. Code generated with `--runtime` imports both
    entries' names from the module it names. Use `dist/runtime.js` for a
    portable vendored copy.
- Aligned vectors of tables: a vector's items can be padded so that each starts
  at a multiple of an alignment from the start of the table that holds the
  vector, as `SPEC.md` describes under "Alignment of nested tables", so that the
  items' typed arrays are read in place when the message is aligned. A vector
  written without an alignment has the bytes that it had.
  - `TableBuilder.setVector(vector, alignment)` takes the alignment as an
    optional second argument, 1, 2, 4 or 8: the largest element size of the
    arrays that the items and their nested tables hold. It throws `RangeError`
    for any other value. Without it, or with 1, the items aren't padded.
  - `setVectorAligned(writer, index, count, alignment)`, of the entry
    `tafla/generated`, writes such a vector's offset and count on a
    `TableWriter` in place of `setVector(index, count)`, after the padding that
    aligns the first item, and returns the vector's position. It throws
    `RangeError` for an invalid count or alignment, and when the padding, the
    count and the ends don't fit the writer's bytes, before writing any of them.
  - `setItemEndAligned(writer, vector, item, count, alignment)`, of the same
    entry, ends an item in place of `setItemEnd(vector, item)`, after the
    padding that aligns the next item, which the last item doesn't take.
  - A `TableSizer` sizes such a vector with `addVector(count)` and then
    `addTable(alignment)` before each item, the first included, which
    `setVectorAligned()` documents. Neither method changed.
  - `TableWriter.position()`, internal to the package, returns where the next
    field is written, for `setVectorAligned()`'s check.
- Typed views such as `Float32View` read individual elements of multibyte scalar
  arrays without copying unaligned bytes. `length()` returns the checked count
  and `get(index)` reads an element. `TableReader.offsetSize()` and
  `getArrayLength(position, size)` give the offset width and the array length in
  elements.
- `TableWriter.forward(bytes, fields, layout)`, a writer that writes a table
  into the start of bytes that hold the most that its fields may take, without a
  sizer, and its `finish(layout)`, which writes the header and returns the view
  of the bytes that holds the table, with `arrayRoom()` and
  `stringVectorRoom()`, which work out the most that an array and a vector of
  strings may take. They're for the code that tafla-gen generates, whose
  `serializeInto()` writes forward when the caller's bytes have room, and may
  change with the generator.
- `readString(bytes, offset)` reads a UTF-8 string prefixed with its byte length
  as a little-endian uint32, with the same checks as `TableReader.getString()`.
- The string scratch, bytes that the runtime keeps between calls, into which the
  code that tafla-gen generates encodes a message's strings once, so that a
  table's length follows from its strings as they're encoded, rather than from a
  count of each one's UTF-8 before it's encoded: `takeStringScratch()`,
  `encodeScratchString()`, `encodeScratchUtf8()`, `holdsScratchStrings()` and
  `copyScratchStrings()`, with `TableSizer.addStringRun()` and
  `TableWriter.reserveStringRun()`, which add and move past a run of strings
  that follow one another, encoded as they lie in the table. They're for the
  generated code, and may change with the generator. The scratch starts at 256
  bytes and keeps up to 64 KiB, with room for 3 bytes for each UTF-16 code unit:
  strings that may need more are counted and encoded as before. Generated code
  writes tables of 16 strings of 8 to 32 characters in 0.50–0.80 times the time,
  of 33 to 1,024 in 0.59–0.95, and the comparison's record in 0.90–0.98, in Node
  24, 26 and 27. `TableBuilder` and hand-written code write as before.
- `TableSizer.withStringScratch(fields, layout, take, position)` and
  `stringScratchWriter()`, with which the code that tafla-gen generates encodes
  a message's vectors of strings once too, its own and those of its nested
  tables and vectors' items, into the string scratch after the message's own
  strings. The sizer that it makes encodes each vector with its count and ends
  as it's added, if the most that it may take, 3 bytes for each code unit, fits
  in what's left of the scratch's 64 KiB, lengthening the scratch for it, and
  the writer that its `stringScratchWriter()` returns copies the vectors into
  the table from `setStringVector()`, in the same order, while the scratch holds
  them. `writer()` hands nothing over, and takes the bytecode that it did. Each
  `setStringVector()` copies the next vector that the sizer encoded if it's
  given the same array, and otherwise encodes it and every vector after it, so
  the table holds the vectors that the writer is given, and the take is the
  caller's, for one sizer. The first vector that may not fit, and every vector
  after it, is counted and encoded as before, as is every vector once the
  scratch was taken since, by the sizer and by the writer. Strings are counted
  as before, and a take of 0, or a position that isn't a non-negative integer,
  leaves the sizer counting every vector. Generated code writes the lists
  suite's vectors of 10 and 100 strings that fit in 0.53–0.97 times the time, in
  Node 24, 26 and 27, and vectors too long for the scratch in 0.99–1.02, against
  A/A copies of 0.96–1.01.
- `TableLayout.maxLength()`, the longest table that the layout's offset type
  addresses: 255, 65,535 or 4,294,967,295 bytes. The layout works it out once,
  and the checks of a table's header and length, and `TableBuilder`'s
  constructor, read it rather than working it out again. Writes took as long as
  before in Node 24, 26 and 27.
- `TableBuilder.setAbsent()` and `TableWriter.setAbsent()`, which leave a field
  out of a table with the offset 0 and no value, for a format that lets it be
  absent, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describes. The cases of absent fields and of tables of later revisions lie in
  `conformance/presence/`.
- The runtime, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` and `TableWriter`
  write tables, and `TableReader` reads them.
- Bounds-checked reads, which fail on malformed input with `DecodeError`.
- The runtime reads and rebuilds the golden tables of tafla's conformance suite
  byte for byte, as every implementation of the format does.
- `DecodeError.detail`, the kind of a decode error and its numbers, as the
  conformance suite names them: `'out-of-range'` with the read's `position`,
  `byteLength` and the bytes `available`, `'invalid-utf8'` with the string's
  `position`, `'item-ends-before-start'` with the item's `position` and `end`,
  `'unsupported-version'` with the header's `version` and the reader's
  `supported` one, and `'version-outside-range'` with the header's `version` and
  the reader's `first` and `last`, of the `DecodeErrorDetail` type.
  `DecodeError`'s constructor takes a detail, and builds the message from it, or
  a message, which leaves `detail` undefined. The code that tafla-gen generates
  throws the version kinds for a table of a version that its reader doesn't
  read.
- `BuildError`, which extends `RangeError`, and its `detail` of the
  `BuildErrorDetail` type, for a table that can't be written in its layout:
  `'version-too-large'`, `'header-too-long'`, `'too-many-fields'`, `'too-long'`,
  `'incomplete'`, `'not-whole-structs'` and `'not-as-sized'`. The errors are
  built out of line, so the functions that throw them are no larger: their
  bytecode shrank by 13 to 30 bytes in Node 26.
- The runtime's `DecodeError` of each invalid table of the conformance suite has
  the kind and numbers that the suite describes, and so do those of its reads at
  the limits of each getter's bytes. Its `BuildError` of each of the suite's
  rejections does too, and the largest table next to each builds.
- `TableReader.getVectorItemOffset()`, which finds a vector item from the count
  that `getVectorLength()` read, so that a reader of several items reads and
  checks the count once.
- `TableSizer.writer(bytes)`, which writes a table into the start of the
  caller's bytes rather than new ones.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.setBoolArray()`, `TableSizer.addBoolArray()`,
  `TableWriter.setBoolArray()` and `TableReader.getBoolArray()`.
- `float16Bits()` returns the bits of a number rounded to a float16, with every
  NaN written as `0x7e00`, for generated code writing through a `DataView`.
- `float16`, which `SPEC.md` adds to the format: `TableBuilder.setFloat16()` and
  `setFloat16Array()`, `TableSizer.addFloat16()` and `addFloat16Array()`,
  `TableWriter.setFloat16()` and `setFloat16Array()`, `TableReader.getFloat16()`
  and `getFloat16Array()`, which reads a `Float16Array`,
  `StructWriter.setFloat16()`, `readFloat16()` and `writeFloat16()`. A number is
  rounded to the nearest float16, ties to even, and a NaN written as the quiet
  NaN `0x7e00`, whatever its sign and payload, in every engine. A `Float16Array`
  is copied as its bytes.
- A vector of strings, which `SPEC.md` adds to the format:
  `TableBuilder.setStringVector()`, `TableSizer.addStringVector()` and
  `TableWriter.setStringVector()` write one from an array of strings,
  `TableReader.getStringVector()` returns a `StringVector` that views one,
  `TableReader.getStrings()` reads every string at once, and
  `TableReader.getStringVectorItem()` reads one from its ends.
- API for the code that tafla-gen generates, which lays out the fields whose
  sizes the schema fixes itself, and may change with it:
  `TableSizer.addTableBytes()`, which adds a nested table or a vector's items of
  fixed length in one call; `TableWriter.reserveTableBytes()`,
  `reserveTableVector()` and `reserveStructArray()`, which write a field's
  offset, and a vector's count and item ends or an array's count, and return
  where in `target()`, the writer's bytes, the caller writes the table, the
  items or the structs; `TableWriter.tableBytes()`, the bytes of a message
  written without a sizer and a writer, with its header, which checks it as a
  sizer does; `utf8Length()` and `writeUtf8()`, for a string after such fields;
  and `viewOf()`, a `DataView` of a range of bytes, for a long run of structs or
  tables.
- `TableBuilder.setTableInPlace(fields, fill)` and
  `setVectorInPlace(count, fields, fill)`, which record a nested table, or each
  item of a vector, among the builder's own fields, through the `TableItem` that
  `fill` sets its fields on, rather than from a builder of its own. They write
  the bytes that nested builders write, and leave the builder as it was if
  `fill` throws or leaves fields unset. The comparison suite's vector of 100
  nested tables took 11.5 µs rather than 13.7 µs, and allocated 31 KB on V8's
  heap rather than 47 KB.

### Changed

- **Breaking.** Bulk reads, sizing and writes are named exports. Pass the
  reader, sizer or writer first, as in `getString(reader, position)`,
  `addFloat32Array(sizer, count)` and `setFloat32Array(writer, index, values)`.
  Scalar and offset methods and the checked `TableBuilder` API stay on their
  classes. Bundlers can leave out operations the caller never imports.
- **Breaking.** Import the string scratch, room, reservation and forward writing
  helpers from `tafla/generated`. Regenerate TypeScript and JavaScript with the
  matching tafla-gen. Both entries share the same classes and scratch storage.
- The writer skips empty padding and zeros gaps of one to seven bytes in a loop.
  Writing 100 tables with aligned float64 arrays takes about a quarter less time
  on Node 26. Padding in reused buffers is still zeroed.
- Moving alignment error construction out of the check lets V8 inline
  `setItemEndAligned()` on Node 27 alpha. Writing 100 tables with aligned
  float64 arrays took 6.24 µs instead of 6.60 µs in a focused comparison.
- **Breaking.** The Node build now requires `^24.13.1 || >=26`. These versions
  support `Buffer.prototype.write` on plain `Uint8Array` instances. Both entries
  share `dist/runtime.node.js`, which reads the global `Buffer` and its
  prototype once. Neither build imports Node built-ins, and a reader-only bundle
  can drop both reads. The portable `dist/runtime.js` has no dependency on
  `Buffer`. Both builds share the counter for long strings, which uses
  `TextEncoder.encodeInto()` when `Buffer.byteLength()` doesn't apply. They use
  the same generated code and return a plain `Uint8Array` from serializers such
  as `serializeDocument()`. A separate TypeScript project checks the Node
  companions against their portable counterparts. The package includes only the
  declarations reachable from its two entries and needs no Node types. CI tests
  both builds on Node and the latest stable Bun, including UTF-8 replacement of
  lone surrogates.
- In Node, `copyScratchStrings()` copies a run a byte at a time when the
  destination has at most 64 bytes. This avoids an extra allocation for some
  small messages that tafla-gen writes into new bytes.
- The tests' conformance code sets, adds and writes each integer and float type
  with `TableBuilder`, `TableSizer` and `TableWriter`, and each array of them,
  through a map from the type to its call, rather than a case of a switch for
  each in each of them. The builder's map writes the scalars of structs too. The
  runtime, and the tables that the tests build, are unchanged.
- The tests of the conformance suite, of the cases of presence and of the
  generated code's cases read and check their checked-in files with one helper,
  which reads every file in their directories of tables and names any that the
  generator doesn't write or that is missing, and the suite and the cases of
  presence read and rebuild their valid and invalid tables with one runner. An
  invalid case of presence checks its DecodeError's detail too, as the suite's
  do. The runtime and the checked-in files are unchanged.
- `TableReader.getStrings()` and `StringVector.toArray()` stop as soon as the
  last string is read, even when it ends a pair of ASCII strings. Within a run
  read one string at a time, equal ends identify empty strings without another
  range check.
- `TableReader.getStrings()` and `StringVector.toArray()` read where the next
  chunk of strings starts only when there is one, rather than after the last
  chunk too.
- `TableReader`'s names follow the other runtimes', which `API.md` lists:
  `getSize()` and `getVersion()` are `size()` and `version()`, and
  `getVector()`, which returns each item's bytes, is `getVectorItemBytes()`.
  `getStringVector()` returns a `StringVector`, which reads each string when
  it's asked for, as the other runtimes' readers do, rather than every string at
  once: a string that doesn't read fails when it's read, rather than when the
  vector is. `getStrings()` reads every string at once, as `getStringVector()`
  did. `TableLayout`'s `sized()` and `versioned()` are `isSized()` and
  `isVersioned()`, as in Rust, Go and C++, whose `sized()` returns a sized
  layout.
- `readInt8()` to `readFloat64()` each check their own range. All but the 8-bit
  reads do so through one helper that the build inlines, as the write functions
  do, and the 64-bit reads check all 8 bytes at once rather than each 32-bit
  word again. They return the same values and throw the same `DecodeError`.
- The numeric setters in `TableBuilder` and `TableWriter`, scalar and multibyte
  array getters in `TableReader`, array element writers and standalone scalar
  reads and writes share helpers within each group. The 64-bit stores also share
  the code that copies each value's two 32-bit words. The build inlines these
  helpers into their callers with `rolldown-plugin-inline-functions`.
- `TableBuilder`, `TableSizer`, `TableWriter` and `TableLayout` throw a
  `BuildError`, which extends `RangeError`, with the same message as before, for
  a version too large for its slots, a header too long for its offset type, a
  field beyond the table's count, a table too long, fields left to set, bytes
  that aren't a whole number of structs, or fields that didn't fill the bytes
  that the sizer counted. A struct size of 0 for an array of structs, which no
  bytes are a whole number of, throws one too. Misuse, such as a count that
  isn't an integer, still throws a `RangeError` or a `TypeError`.
- In Node, strings are written and counted with `Buffer` where it takes less
  time than a loop or `TextEncoder`. `Buffer.prototype.write()` writes ASCII of
  more than 32 characters, a string with more than 16 UTF-16 code units after
  its ASCII, the first of them below U+0100, and any string with more than 32
  units after its ASCII, and `Buffer.byteLength()` counts a string of 22 to 256
  units. Tables of 16 strings of 33 to 256 characters of ASCII are written in
  0.49–0.70 times the time in Node 26 and 27, and in 0.64–0.93 in Node 24, of
  1,024 characters in 0.81–0.98, and of 256 characters of 3 bytes in 0.66–0.74.
  Other strings of up to 32 units are written as before, as are all strings in
  the portable build. The bytes and the errors are the same.
- The classes hold their fields as TypeScript's `private` fields, named with a
  `_`, rather than as `#` fields, which V8 holds as mutable and of any type,
  since they're defined before the constructor assigns them. Reads of nested
  tables, strings and typed arrays, and writes of scalars, take 4 to 17% less
  time in Node 24, 26 and 27. The declarations still mark the fields private,
  but JavaScript can reach them: they aren't part of the API.
- `TableReader` holds its layout, and asks it whether the table has a length and
  a version, rather than keeping a field for each. A reader takes 160 bytes
  rather than 168 in Node 24 and 26, and opening one takes 1 to 2% less time.
- A layout holds its table's version, `TableLayout.create({ version: 1 })`,
  rather than only whether the header has a slot for one, and the option
  `versioned` is gone. `TableBuilder`, `TableSizer` and `TableWriter` take the
  version from the layout rather than as an argument of their own,
  `TableWriter.tableBytes()` writes it too, in place of `versionedTableBytes()`,
  and `TableLayout` has no type parameter. A version that doesn't fit the offset
  type throws from `TableLayout.create()`, so a version missing from or given
  for a layout can no longer be written. `withVersion()` returns a layout for
  another version of the same format, and `version()` the layout's own. Readers
  read tables of any version, as before.
- The project is named tafla rather than buffy, and the package is `tafla`
  rather than `@buffy/core`.
- The class that reads a table is `TableReader` rather than `ByteBuffer`.
- A layout's offset width is its offset type, `uint8`, `uint16` or `uint32`, in
  the API and its errors.
- `TableReader` reads a vector item in place within its message, as the format
  now specifies, including an item whose offsets point past its end.
- `TableReader.getVectorOffsets()` returns a `number[]` rather than a
  `Uint32Array`, so that positions past 4 GiB are exact.
- `TableReader` reads the slice's length directly in its range check. This saves
  22 bytes in the minified reader.
- `TableReader` checks each read against its bytes' length at the time of the
  read, so bytes made over a resizable buffer without a length follow the buffer
  as it's resized. A read past them still throws a `DecodeError`.
- Reading nested tables through `TableReader` takes less time on Node 26 in a
  process that reads only uint32 offsets. Projecting 100 items of a vector
  through a generated view also allocates about 4 kB less there.
- `TableReader` reads offsets, field offsets and vector items in less bytecode,
  with their failures out of line, so that V8 inlines them into their callers: a
  loop that reads a vector's nested tables through a generated view's `get(i)`
  inlines every read. It throws the same errors. In the comparison suite in Node
  27, `TableReader`'s getters summed the vector of 100 nested tables in 0.75 µs
  rather than 1.19, and tafla-gen's view in 0.91 µs rather than 1.85.
  `getVectorLength()` and `getVectorItemOffset()` check a vector's ends with one
  comparison, which takes the vector's position to be an integer, as
  `rootOffset()` and `fieldOffset()` find it.
- Reading a string of up to 32 bytes with characters outside ASCII reuses space
  for its UTF-16 code units across reads, saving an array per string, and makes
  one of up to 8 units from the arguments of one `String.fromCharCode()`. Tables
  of 16 strings of 8 characters, one or two of them accented, took 0.71–0.84
  times as long to read in Node 24, 26 and 27, of 16 such characters 0.96–1.02
  times, and of 8 characters of ASCII 1.02–1.10 times. Bundlers can drop that
  space from an application that imports only numeric reads, such as
  `readUint32()`.
- `TableReader.getString()` reads a string of up to 32 bytes of ASCII a byte at
  a time, without a view of its bytes or a `TextDecoder`, and any other string
  with the fatal decoder as before, so it reads the same strings and throws the
  same `DecodeError`. The comparison suite read its record, whose name is 16
  bytes, in 0.116 µs rather than 0.159 in Node 26, and 0.108 µs rather than
  0.158 in Node 27, and the document of 100 rows in 0.222 µs rather than 0.261
  in Node 26. A string of 32 bytes that ends in a character outside ASCII takes
  about 37 ns longer, and one that starts with one 8 ns.
- Empty strings take less time to read.
- Short strings with characters outside ASCII, ASCII strings of up to 8 bytes,
  and long strings take less time to read, write and count, with the same
  strings, bytes and errors as before. `TableReader.getString()` reads up to 32
  bytes of any valid UTF-8 a byte at a time, and up to 8 bytes of ASCII as the
  arguments of one `String.fromCharCode()`, and leaves the rest, and what isn't
  valid, to the fatal decoder: a table of 16 strings of 8 to 16 characters with
  characters outside ASCII took 0.32–0.48 times as long to read in Node 24, 26
  and 27, and one of 16 strings of 8 characters of ASCII 0.74–0.86.
  `TableWriter.setString()`, `TableBuilder` and `writeUtf8()` write up to 32
  UTF-16 code units of any string a unit at a time, rather than only ASCII:
  `writeUtf8()` took 0.34–0.45 times as long for 8 characters, and
  `TableBuilder` 0.48–0.82 for up to 32. `utf8Length()`, and so
  `TableSizer.addString()` and `TableBuilder.setString()`, count a string of
  more than 32 code units by encoding it into 4,096 bytes that the module keeps,
  rather than a unit at a time: 1,024 characters of ASCII took 54 ns rather than
  1,205 to count in Node 27, and 0.14 times as long to build a table of, and a
  table of 16 strings of 64 characters about 0.75 times as long. Strings of
  ASCII of 9 to 32 characters, and the comparison suite's record, took as long
  as before. `writeUtf8()` takes 3–6 ns longer for 33 to 64 characters of ASCII,
  and in Node 24, whose `TextEncoder` is slower, a string of more than 32
  characters outside Latin-1 takes longer to count: a table of 16 strings of 48
  characters of 3 bytes took 1.18 times as long to build, and of longer ones
  1.09–1.22, where Node 26 and 27 take 0.47–0.97. A string of up to 32 code
  units that doesn't fit in the bytes still throws its `RangeError`, with what
  fits of it written, which may now end with the first bytes of a character,
  where `TextEncoder` stopped before it.
- The module allocates the 4 KiB buffer for counting UTF-8 bytes only when it
  first needs to encode a string to count it. Together with the smaller initial
  string scratch this saves 7,936 bytes on import.
- A string of up to 48 UTF-16 code units that starts with ASCII is written a
  byte at a time up to its first character outside ASCII, and from there a unit
  at a time when no more than 32 units are left, rather than written again from
  its start by the loop of up to 32 units or by `TextEncoder`. `TableBuilder`
  and the code that tafla-gen generates wrote tables of 16 strings of 24
  characters, the last of 2 bytes, in 0.70–0.73 times the time in Node 24, 26
  and 27, of 15 characters with one of 4 bytes in 0.86–0.90, of 8 with one of 2
  bytes in 0.91–0.94, and of 40 characters of ASCII in 0.91–0.96. A short string
  that starts with a character outside ASCII takes longer: tables of 16 strings
  of 8 to 48 characters of 3 bytes took 1.00–1.07 times as long, up to 11 ns a
  string.
- `TableReader.getString()` reads a short string of 9 to 32 bytes into an array
  of its length that the module keeps, rather than a new one, which it also
  allocated for a string that it then left to another read at its first
  character outside ASCII. Tables of 16 strings of 16 and 32 characters of ASCII
  took 0.84–0.96 times as long to read in Node 24, 26 and 27, of 8 to 16
  characters with characters outside ASCII 0.86–0.94, and the comparison suite's
  record 0.96–0.98. A string of more than 32 bytes is still read by the decoder:
  reading ASCII of up to 40 or 48 bytes a byte at a time made strings of 33
  bytes that end in a character of 2 bytes take 1.14–1.20 times as long.
- Each build is one module, which rolldown bundles with the value of each
  constant, such as `SIZEOF_64`, written where it's used. V8 loads an imported
  binding from its module at every use, even in optimized code. `StructWriter`'s
  setters write 100 scalars in 0.45–0.55× the time, and `TableBuilder` writes
  the comparison suite's vector of 100 nested tables in 0.91–0.93×.
- Bundlers can drop unused layout, string and numeric setup from
  `dist/index.js`. With Rolldown, importing only `readUint32` takes 1,043
  minified bytes, down from 4,300. The full module grows by 436 bytes to keep
  the `@__PURE__` annotations and mark the property reads that are safe to skip.
- `dist/index.js` leaves out the JSDoc, which the declarations still carry, and
  has no character outside Latin-1. V8 keeps a module's source on its heap, at
  two bytes per character if one is outside Latin-1, as three en dashes in
  comments made it. Importing the package grows the heap by 184 KB rather than
  331 KB in Node 26, and by 183 KB rather than 330 KB in Node 27. The module is
  56,203 bytes rather than 101,602, and 9,817 gzipped rather than 22,384.
- `TableWriter.tableBytes()`, the write functions, `writeUtf8()` and
  `utf8Length()` take less bytecode on their common paths, so that V8 inlines a
  serializer that tafla-gen generates whole: TurboFan inlines up to 920 bytes of
  bytecode into a function, and a record's serializer and what it calls took
  about 2,100. Their checks are one condition each, which finds the error to
  throw out of line, a string's characters outside ASCII and strings past 32
  characters are encoded and counted out of line, a table without header slots
  doesn't call the function that writes them, and a write of 8 bytes copies two
  32-bit words in a loop that V8 unrolls. They throw the same errors, in the
  same order. In the comparison suite, with the package bundled, tafla-gen's
  record took 0.062 µs to write rather than 0.088 in Node 26, and 0.060 µs
  rather than 0.080 in Node 27. Records that aren't constants, which V8 can't
  fold into the benchmark's loop, took 0.094 µs rather than 0.112 in Node 26,
  and 0.087 µs rather than 0.108 in Node 27. `writeFloat64()`, `writeInt64()`
  and `writeUint64()` took 3% to 4% less, and `TableBuilder`'s setters 4% to 9%
  less.
- `readFloat32()` uses the same eight-byte buffer as the other standalone
  floating-point and 64-bit integer reads. This saves one `ArrayBuffer` per copy
  of the runtime.
- `readInt64()` and `readUint64()` copy a value's bytes to a scratch `DataView`
  and read it from there, as `readFloat64()` does, rather than adding its two
  32-bit words as bigints, which allocated a bigint for each. They return the
  same values and throw the same `DecodeError`. With the package bundled in Node
  26, 100 reads at unaligned offsets took 4.8 ns each rather than 26.2 for
  `readInt64()`, and 9.7 ns rather than 26.3 for `readUint64()`. `readFloat64()`
  took 2.75 ns, as before. The code that tafla-gen generates for a struct of
  every scalar type, which has one field of each, read its fields in 0.050 µs
  rather than 0.089.
- The write functions, `writeInt8()` to `writeFloat64()`, and `TableWriter`'s
  scalar setters, offsets and lengths write through one set of little-endian
  stores, and write the same bytes. A write that doesn't fit now throws its
  `RangeError` before converting its value, so a value of the wrong type at an
  offset outside the bytes throws a `RangeError` rather than a `TypeError`, and
  its `valueOf()` isn't called. `TableWriter`'s int64 and float setters copy
  their value's 32-bit words, as the write functions do, rather than its bytes.
  In Node 26 and 27, 100 integers of up to 32 bits took 0.55–0.89 times as long
  to write with the write functions, and 0.85–0.99 with `TableWriter`; 100
  float32s took 0.89–1.02 with `writeFloat32()`, and 100 int64s and floats
  0.95–1.02 with `TableWriter`. `TableBuilder`'s setters, which write through
  `TableWriter`, took 0.86–1.06 by median, and its int8 setter up to 1.15: V8
  inlines only some of `TableWriter`'s setters into the function that writes
  `TableBuilder`'s fields, and the others are now small enough to fit ahead of
  it. Main's int64 setter took 1.2–1.3 times as long as its uint64 setter for
  the same reason. The 64-bit write functions check their offset in a function
  of their own, so that V8 inlines them into tafla-gen's serializers without
  counting them against its budget. In Node 26 the comparison suite's record
  then took as long to write as before, 78 ns, and 100 64-bit writes in a loop
  1.04–1.07 times as long; in Node 27 the record took 0.99–1.02, and the 64-bit
  writes as long as before. In Node 26, an integer held as a double could make
  the write functions take 3.7–4.3 times as long for the rest of the process, as
  V8 stopped inlining the `DataView` setter that they called; the stores call
  none.
- `TableBuilder` reads the offset size and maximum table length from its layout.
  This saves 32 bytes per builder in Node 26.
- `TableBuilder` writes its scalars with less bytecode, so that V8 inlines the
  write of every type into its loop over the fields, rather than only some of
  the ten `TableWriter` setters that it called. One internal step of the
  writer's reserves a scalar of any type, as a setter does: it checks that the
  scalar fits and writes its offset. The builder then stores the value with the
  store of its type. It writes the same bytes and throws the same errors as the
  setters, in the same order. With the package bundled, tables of 100 scalars of
  one type took 0.80–0.96 times as long to build in Node 26 and 27, whether
  their integers were held as Smis or as doubles: 100 `setInt32()`s took 1.60 µs
  rather than 1.98 in Node 26, and 1.40 µs rather than 1.76 in Node 27.
- `TableBuilder` shares an empty array among builders that have written their
  bytes. This saves one allocation per written table.
- `TableBuilder`'s scalar setters take 27 bytes of bytecode rather than 31,
  since the step that records a field takes its bytes with their padding rather
  than the two apart, and takes no alignment for a field that isn't padded.
  TurboFan inlines a function of up to 30 bytes in Node 26, and 27 in Node 24,
  without counting it against the 920 bytes that it inlines into a caller, so
  the setters no longer count against it. In the builders suite, run whole with
  the package bundled, the deep and wide trees took 0.74 and 0.65 times as long
  to build from nested builders in Node 26, and 0.75 and 0.65 in place, but
  1.08–1.10 and 1.14 times as long in Node 24, where the setters' size isn't the
  cause. In a process that built only the trees, they took as long as before in
  both, within 3%. The bytes written and the errors thrown don't change.
- A bundler leaves `TableWriter`, `TableSizer` and the writes that they call out
  of a consumer that only reads. A static block of `TableWriter` assigned the
  private methods with which `TableBuilder` and `TableSizer` write into a
  writer's fields to module variables, and kept the class, as a side effect, in
  every bundle of the package. They're static methods of the class now,
  `copyTable()`, `useScratchStrings()` and `reserveScalar()`, marked
  `@internal`, which the declarations leave out with `stripInternal`; JavaScript
  can call them, but they aren't part of the API. Minified with Rolldown, a
  bundle of `readUint32()` alone is 4,330 bytes rather than 16,586, 1,699
  gzipped rather than 4,993, one of `TableReader` 14,150 rather than 25,721, and
  the generated `Sample` 6,660 rather than 18,636; esbuild's bundles shrink
  alike. Bundles that write are 55 to 216 bytes larger with Rolldown, and 12 to
  65 with esbuild, since the class keeps the three methods, and a minifier keeps
  their names. The bytes written, the errors thrown, the private methods' checks
  of their receiver and the exported declarations don't change. Writes take as
  long, and allocate as much: in Node 24 and 26, `TableBuilder`'s record, 16
  scalars, nested table bytes and vector of table bytes took 0.94–1.04 times as
  long, the generated record, document and vector of 100 tables 1.00–1.03, and
  the generated vectors of strings copied from the string scratch 1.01, within
  the noise of an A/A copy, or 1% above it.

### Removed

- `TableReader` only reads tables, and its setters are removed, with `reset()`.
  Tables are written with `TableBuilder`, or with `TableWriter` and
  `TableSizer`, and structs and other records at fixed offsets with
  `StructWriter`.

### Fixed

- `StructWriter.bytes()` returns an independent copy when the writer uses a Node
  `Buffer`. Reusing the writer used to change earlier results.
- Constructing a `TableReader` with an already detached buffer throws a
  `DecodeError` of kind `'out-of-range'`, with the original `TypeError` as its
  `cause`.
- `StringVector.toArray()` and `TableReader.getStrings()` now take time linear
  in the number of strings plus their UTF-8 bytes. Long lists of empty strings
  and lists with an invalid string near the end could take quadratic time, as
  the reader repeatedly scanned the same ends. Lists that alternate pairs of
  strings of ASCII with pairs outside it took linear time, but many times as
  long, since the reader left each run of up to 16 KiB after two strings and
  then scanned and decoded the rest of it again.
- A struct writer whose write threw no longer breaks later writes.
- `TableWriter` writes padding as zeros and never writes past its bytes.
- `TableReader` fails with `DecodeError` on a detached or shrunk buffer.
- The runtime rejects an alignment other than 1, 2, 4 or 8, as Java's does,
  rather than padding to it or dividing by zero.
- `TableSizer` accepts a struct of 0 bytes and rejects an array of 0-byte
  structs, as the builders and writers do.
- `TableWriter.setString()`, `TableBuilder.setString()` and `writeUtf8()` write
  a string that ends their bytes, as a table's last field or the end of a
  message that tafla-gen's code writes, rather than throwing `RangeError` for
  some strings of more than 256 UTF-16 code units that aren't all ASCII. Node
  26.13 and 27's `TextEncoder.encodeInto()` stops a code unit short of about 1%
  of such strings with lone surrogates, and of some well-formed ones, and the
  rest of the string is now written after it.

[Unreleased]: https://github.com/snovader/tafla/commits/main/typescript
