# Changelog

The changes in each release of `Tafla`, tafla's runtime for Swift, whose
releases are tagged `<version>`. Each of tafla's packages has a version and a
changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. The format is that of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release.

### Added

- A nested table or vector item can have an offset type of its own,
  `uint8`, `uint16` or `uint32`, as SPEC.md's "Reading nested tables"
  describes: its own offsets, counts and item ends are of that type, which
  limits its length, and its offset in its parent, or its end in a vector,
  stays of the parent's. `TableBuilder.setTable(_:alignment:)` and
  `setVector(_:)` take builders of any offset type.
  `TableSizer.startTable(fields:offsetType:)` and
  `TableWriter.startTable(fields:offsetType:)` start such a table in place,
  and return a `SizerOffsetTypeParent` and a `WriterOffsetTypeParent`, which
  overloads of `TableSizer.endTable(_:)` and `TableWriter.endTable(_:)`
  take, to go back to the parent's offset type. The sizer's then checks the
  table's length against its own offset type, so that `byteLength` and
  `bytes(_:)` throw `BuildError.tooLong` for a nested table longer than 255
  bytes, 64 KiB or 4 GiB, with its last field, its length and its offset
  type.
  `startTable(fields:)` and the `endTable(_:)` of a `SizerParent` or
  `WriterParent` still start and end a table in its parent's offset type.
- `Vector.item(at:offsetType:)` returns the bytes of an item without a
  header whose offset type is `offsetType`: in place, as
  `itemInPlace(at:)` does, where that's the vector's own offset type, and up
  to the item's end, as `item(at:)` does, where it's another, so that such
  an item is never read past its end. A table field of another offset type
  than its parent's is read from its position, up to its parent's end.
- A vector of tables can be aligned, as SPEC.md's "Alignment of nested
  tables" describes: each item then starts at a multiple of the vector's
  alignment, 1, 2, 4 or 8 bytes, from the start of the table that holds the
  vector, so that the arrays of its items are aligned where that table is.
  Zeroed padding before the vector's count aligns the first item, and
  padding after each item but the last, which the item's end includes, the
  next. A vector of no items has none, and an alignment of 1 writes the
  bytes of a vector that isn't aligned. The padding counts towards the
  length of the table that holds the vector, not the item's.
  - `TableBuilder.setVector(_:alignment:)`, and
    `TableBuilder.Item.setVector(_:alignment:)` for a table recorded in
    place, write such a vector from builders or bytes. The builder's own
    alignment, which a parent pads it to by default, is then at least the
    vector's.
  - `TableWriter.setVector(_:count:alignment:)` starts one in place, and
    `TableWriter.setItemEnd(_:item:count:alignment:)` ends each of its
    items, with the same count and alignment.
  - `TableSizer` has no new method: it adds such a vector with
    `addVector(count:)`, and then `addTable(alignment:)` before each item,
    the first too.
  - `setVector(_:)`, `setVector(_:count:)` and `setItemEnd(_:item:)` are
    unchanged, and write vectors without padding.
- `ArrayTableWriter.storeArray(_:padding:offsetAt:offsets:)` and
  `storeFloat16Array(_:padding:offsetAt:offsets:)` take the integer of the
  table's offset type, `UInt8.self`, `UInt16.self` or `UInt32.self`, the
  default, and store the array's offset and count as it, so that
  `TableWriter.writeArrayTable(fixed:arrays:)` writes a nested table that
  ends in arrays in one reservation whatever its offset type and its
  parent's. The code that tafla-gen generates writes such tables of `uint8`
  and `uint16` offsets so, which it wrote field by field. The sizer checks
  the length of one whose offset type differs from its parent's between
  `startTable(fields:offsetType:)` and `endTable(_:)`, as before. The bytes
  and the errors are unchanged, and so are the calls for tables of `uint32`
  offsets.
- `TableSizer.addVector(count:tableSize:)` counts a whole vector of
  fixed-size tables, including each table's offsets.
- `StructWriter.bytes(of:size:_:)` writes a collection of fixed-size
  structs into a single byte array, with zeroes for any unwritten bytes.
- The runtime, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` writes tables,
  and `TableReader` reads them.
- `TableReader`, `ArrayView` and `Vector` are nonescapable views of a
  `RawSpan`, such as `Data.bytes`, whose lifetimes the compiler keeps within
  the bytes'. `ArrayView.span` returns an array's elements as a `Span` in
  place, where the host is little-endian and they're aligned.
- `TableLayout.default`, which `TableReader`, `TableBuilder` and
  `TableSizer` take by default, is an inlinable computed property, so that
  a reader built with it, such as
  `TableReader(vector.itemInPlace(at: index))`, reads with a constant offset
  type in the code that its getters are inlined into.
- `TableReader`'s getters, and `Vector`'s and `StringVector`'s reads of an
  item, are `@inline(__always)`, down to the reads of slots that they're
  made of, so that the optimizer inlines them into the caller, where the
  layout folds the switches on its offset type away. Inlined at only some
  levels, the larger levels stayed calls, which switched on the offset type
  at run time: each item of a vector was a call to find its bounds. Their
  `DecodeError`s, with the same values, are thrown by functions that are
  never inlined, rather than built and thrown inline at each check, and an
  item's or array's bytes are taken from a range that its checks have already
  ordered, without checking it again. Each check that bytes lie within the
  reader's is a single comparison, after one of the length, which a function
  that reads with a constant length makes once. Swift's comparison suite
  read the last of a vector's 100 nested tables in 7.5 ns rather than
  18.3 ns, summed a document's column in 35 ns rather than 46 ns, and read
  its record in 58 ns rather than 61 ns. A function that takes a
  `TableReader` whose layout it can't see grows by the switches, so the
  optimizer may no longer inline it into its caller: the suite's sum of
  every nested table, through such a function, took 382 ns rather than
  361 ns.
- `TableReader.fieldOffset(_:inTableAt:)` checks a table's position that
  the optimizer can't see, such as the one that a view that tafla-gen
  generates holds, with the checks of a constant position and a sign check.
  The slot's position wraps past `Int.max` to a negative position, which
  the check of the bytes rejects, rather than saturating, and with a 64-bit
  `Int` the offset is added to the position without an overflow check,
  since no bytes reach `Int.max - UInt32.max`. Its errors carry the same
  values. Swift's comparison suite summed every nested table through a
  function that takes a generated view in 247 ns rather than 335 ns, as
  fast as the same function that takes the item's bytes, and read the last
  one in 6.1 ns rather than 7.0 ns.
- A layout holds its table's version, `TableLayout(sized: true, version: 1)`,
  which `TableBuilder` and `TableSizer` write to the header, and throw
  `BuildError.versionTooLarge` for when it doesn't fit the layout's offset
  type. `withVersion(_:)` returns the layout of another version of the same
  format, and `isVersioned` says whether a layout has one. A `TableReader`
  reads tables of any version, whatever its layout's.
- Bounds-checked reads, which throw a `DecodeError` on malformed input, with
  typed throws, and builders that throw a `BuildError` for a table that they
  can't write.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
- The runtime's `DecodeError` of each invalid table of the conformance suite
  has the kind and numbers that the suite describes, and so do those of its
  reads at the limits of each getter's bytes. Its `BuildError` of each of the
  suite's rejections does too, and the largest table next to each builds.
- A release build for Apple's platforms leaves out what an app doesn't use of
  the runtime, such as `TableBuilder` where only tafla-gen's code writes
  tables: the package's manifest passes Swift 6.2 to 6.4 the compiler's flag
  `-internalize-at-link`. An app of the benchmarks' workloads grows by 87 KB on
  macOS, rather than by 168 KB, with tafla-gen's code, and by 110 KB, rather
  than by 146 KB, with `TableBuilder`.
- The app size example shows how an app that links its generated Swift
  statically can also leave out unused serializers. This is a setting on
  the app's own target.
- SwiftPM resolves the package from the repository's URL,
  `https://github.com/snovader/tafla.git`, and its releases from tags such as
  `0.1.0`.
- `TableSizer` and `TableWriter`, which write a table whose fields are known
  before it's written without recording them, as the code that tafla-gen's
  `swift` target generates writes its tables: the sizer counts the table's
  length, and `TableSizer.bytes(_:)` gives its writer to a closure that sets
  the same fields, in the same order, into new bytes of that length.
  `BuildError.notAsSized` reports fields that don't fill the table, and a
  write past it stops the program.
- `TableBuilder` records up to four fields within itself, and a builder
  nested with `setTable(_:alignment:)` records its fields among its
  parent's, so that a small table, nested or not, allocates nothing until
  `bytes()` writes it.
- `TableBuilder.setTable(fields:_:)` and `setVector(count:fields:_:)`,
  which record a nested table, or each item of a vector, in place among the
  builder's own fields through a `TableBuilder.Item`, without a builder of
  its own for each, as the other runtimes' builders do, and write the bytes
  that nested builders write. The closure throws `BuildError`, and whatever
  it throws, the builder is left as it was.
- `TableBuilder.maxDepth`, 32. A builder writes a table, and releases it,
  by recursion, and records tables in place by the recursion of their
  closures, so a thread of 512 KiB, a secondary thread's stack on Apple
  platforms, overflowed at 524 vectors of builders nested one in another in
  an optimized build, and at 106 tables recorded in place in vectors in a
  debug one. Nested builders and tables of bytes now nest at any depth: a
  builder that would make more than 32 tables one within another is written
  to its bytes when it's set. Recording a table in place that would make
  more throws `BuildError.tooDeep(depth:)` before its closure runs. 32 tables
  recorded in place in vectors, with a chain of 32 vectors of builders in the
  innermost, took 336 KiB of the stack in a debug build.
- `ArrayElement`'s `init(littleEndianBytes:at:)`, which reads a scalar at a
  fixed offset in bytes, as a struct's scalars lie, and which the generated
  structs read themselves with.
- Absent fields, which the format's
  [absent fields](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describe: `TableBuilder.setAbsent()` and `TableBuilder.Item.setAbsent()`
  set the next field as absent, with the offset 0 and no bytes, and
  `TableWriter.setAbsent(_:)` writes field `index` so, for which the sizer
  adds nothing.
- `DecodeError.versionOutsideRange(version:supported:)`, which a reader of a
  range of versions throws for a version outside them, as the code that
  tafla-gen generates from a message with a `since` attribute does.
- The runtime reads and rebuilds the cases of presence of tafla's
  conformance suite, `conformance/presence`, byte for byte.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.setBoolArray(_:)`, `TableSizer.addBoolArray(count:)`,
  `TableWriter.setBoolArray(_:_:)` and `TableReader.boolArray(at:)`, which
  reads a new `[Bool]`, true where a byte isn't 0, without reading any byte
  as a `Bool`. `uint8Array(at:)` reads the same bytes in place.
- `float16`, which `SPEC.md` adds to the format: `TableBuilder.setFloat16(_:)`
  and `setFloat16Array(_:)`, `TableBuilder.Item`'s, `TableSizer.addFloat16()`
  and `addFloat16Array(count:)`, `TableWriter.setFloat16(_:_:)` and
  `setFloat16Array(_:_:)`, which take `Float`s, and `TableReader.float16(at:)`,
  which returns a `Float`, and `float16Array(at:)`, which returns an
  `ArrayView<Float16Bits>` in place. `Float16Bits`, an `ArrayElement`, holds a
  float16's bits: `Float(_:)` widens one exactly, and `Float16Bits(_:)` rounds
  a `Float` to the nearest float16, ties to even, and a NaN to the quiet NaN
  of its sign, as in every runtime. It uses Swift's `Float16` where it's
  available, and converts the bits itself on macOS on x86_64 and with
  `TAFLA_PORTABLE`. The code that tafla-gen generates reads and writes a
  `float16` as a `Float`, and an array of them as an `ArrayView<Float16Bits>`
  and a `[Float]`.
- Vectors of strings, which tafla-gen's schemas declare as `[string]`: a
  count, the end of each string and the strings' UTF-8, one after another.
  `TableBuilder.setStringVector(_:)`, `TableSizer.addStringVector(_:)` and
  `TableWriter.setStringVector(_:_:)` write one from an array of strings,
  and `TableReader.stringVector(at:)` returns a `StringVector`, a
  nonescapable view whose subscript reads one string from its two ends,
  without reading the others, and whose `Array(_:)` reads every string.
  Each string is checked as UTF-8 on its own, and throws
  `DecodeError.invalidUTF8` at its first byte when it isn't valid, so an
  end that splits a character fails both strings around it. The code that
  tafla-gen generates returns a `StringVector` from the getter of a
  `[string]` field.
- Every string that a reader reads, of a string field with
  `TableReader.string(at:)` or of a vector of strings, is validated as a
  `UTF8Span` and copied with `String(copying:)`, where the standard library
  has them, from macOS 26 and iOS 26 on and on Linux, in about half the time
  that `String(validating:as:)`, which older systems use, takes for each
  string. Which of them a reader uses, or its own validator on Apple's
  systems before 2024, is chosen once, with one check of the system's
  version, rather than for each string: since the package's platforms
  precede macOS 15 and 26, the check is a call to the runtime, which took
  about 10 ns of each string's read on macOS 27. The comparison suite's
  record reads in 0.84 of the time it took, its document of 100 rows in
  0.96 to 0.97, and the lists suite's strings in 0.78 to 0.90. Through
  `String(validating:as:)`, the path that macOS 15 takes, timed on macOS 27
  with its first check made to fail, they read in 0.92, 0.98 and 0.90 to
  0.94.
- `TableWriter.writeStruct(size:)`, which reserves a struct's bytes, zeroed,
  after one check of the table's length, and returns a `StructWriter`, a
  nonescapable view of them whose `store(_:at:)` stores a scalar at its
  offset, little-endian, and stops the program for one past the struct. The
  code that tafla-gen generates writes its structs so, at constant offsets,
  whose checks the compiler folds.
- `TableWriter.writeArrayTable(fixed:arrays:)`, which reserves a whole nested
  table that ends in arrays of numbers after one check of the message's
  length, for the code that tafla-gen generates. It returns an
  `ArrayTableWriter`, whose `fixed` is a `StructWriter` of the bytes before
  the arrays, and whose `storeArray(_:padding:offsetAt:)` and
  `storeFloat16Array(_:padding:offsetAt:)` store each array after the one
  before it. A store past the table stops the program, and so do arrays that
  don't fill it.
- `TableSizer` and `TableWriter` are inlined into the code that calls them,
  `TableSizer.init(fields:layout:)` and `byteLength` included, and throw
  their errors from functions of their own, so that the generated code
  counts a table of fixed fields as a constant length, and writes its
  header, offsets and scalars with constant stores. `ByteWriter` holds its
  memory's start and length as fields of their own, rather than a buffer
  pointer whose count it recomputed and whose fields it reloaded after each
  store. A nested table's slots are zeroed with stores of a constant size
  rather than a call to `bzero`, and padding with one store. A native
  string's UTF-8 is copied without copying the string, with its retain and
  release, and from 16 to 64 bytes with overlapping 16-byte loads and
  stores, where `memmove` copies 8 and then 1 byte at a time. The generated
  code writes the comparison suite's record in 0.73 of the time it took,
  its document of 100 rows in 0.79, its vector of 100 tables in 0.70 and
  its array of 100 structs in 0.74, and vectors of short strings in
  0.21–0.25 and of 256-byte strings in 0.42–0.57. `TableBuilder`, which
  writes through `ByteWriter` too, takes 0.60–0.99 of its time on most of
  the builder suite's shapes, and the same on the rest, within the
  measurement's noise.
- `TableBuilder` throws its errors from functions of their own, rather than
  building and throwing a `BuildError` inline in every setter, and its
  `setScalar`, which a caller in another module calls unspecialized,
  converts a scalar's bits with one call rather than about 20 to its
  witnesses: 89 instructions rather than 325. The table's header, slots
  and vectors are written without overflow checks, within the length that
  the setters checked, a field is put in its empty slot without destroying
  the placeholder there, and padding is written with one store. A setter
  of a `Double` is 40 instructions rather than 79. The hand-written codec
  of the comparison suite writes its vector of 100 nested tables in 0.92
  of the time it took, and its record and document of 100 rows in
  0.97–0.98. The builder suite's tables recorded in place take 0.78–0.97
  of their time on 14 of its 26 shapes, and its nested builders 0.90–0.99
  on 19, and both the same on the rest, within the measurement's noise:
  the one that measured 1.04, nested builders of 1,000 arrays of 63 bytes,
  measured 1.01 when timed again.
- `TableBuilder.setScalar(_:)` is always inlined into the setter of each
  scalar type, `setFloat64(_:)` and the others, which called it and then
  rebuilt its typed throw's result: a call and 11 instructions less for each
  scalar. An item's setters still call the builder's. The builder suite's
  table of 20,000 `uint32`s takes 0.89 of the time it took from builders and
  0.92 in place, its trees in place 0.97 and its vectors of tables 0.97–0.99,
  and the rest the same, within the measurement's noise.
- The arrays that `TableSizer.bytes(_:)` and `TableBuilder.bytes()` return,
  and those that `Array(_:)` of an `ArrayView` and `boolArray(at:)` copy,
  are allocated through `Array(_:)` of a collection that leaves them to be
  written in place, rather than with
  `Array(unsafeUninitializedCapacity:initializingWith:)`, whose allocation
  isn't inlinable, and so looks up the metadata of the array's storage at
  every call: 29 ns less for an array of 1,328 bytes on macOS, and 14 ns
  less on Linux. In the comparison suite, tafla-gen writes its record in
  0.63 of the time it took, its document of 100 rows in 0.77–0.82, its
  array of 100 structs in 0.86 and its vector of 100 nested tables in 0.92,
  and the hand-written codec in 0.76, 0.89, 0.84 and 0.98. Both read the
  document of 100 rows, whose columns they copy into arrays, in 0.66–0.67.
  The builder suite's smallest tables take 0.94–0.95 of their time, and the
  rest the same, within the measurement's noise.
- `TableBuilder.bytes()` writes the table with code specialized for its
  offset type, `UInt8`, `UInt16` or `UInt32`, so that each offset is one
  store rather than a switch on the offset type, and each scalar with one
  store of 8 bytes where the table has room. Its fields are recorded as
  before. The hand-written codec of the comparison suite writes its record
  in 0.96 of the time it took, its document of 100 rows in 0.91 and its
  array of 100 structs in 0.96, its vector of 100 nested tables in 1.04,
  and the rest the same, within the measurement's noise. The builder
  suite's tables recorded in place take 0.71–0.97 of their time on 24 of
  its 26 shapes, and the same on the rest, and from nested builders
  0.77–0.97 on 20 shapes and 0.98–1.01 on the rest.
- `TableSizer` checks the table's length once, in `byteLength` and
  `bytes(_:)`, rather than between the root's fields, as Java's and C#'s
  sizers do. A table too long for its offset type throws `tooLong` naming
  the root's last field, with the length of all its fields, rather than the
  field that made it too long, with the length after it, which
  `TableBuilder` still throws, so the index no longer depends on the absent
  fields before it either. An array of 0-byte structs throws
  `notWholeStructs` whether or not the table is too long. The message of
  `tooLong`, which `TableBuilder` throws too, gives the table's length at
  the field, rather than saying that the field makes the table that long.
  tafla-gen's code wrote tables of 16 strings in 0.94 to 0.97 of the time,
  but those of 8 characters in the same time, the document of 100 rows in
  0.95 and the vector of 100 nested tables in 0.97, and the comparison's
  other tables in the same time. The record took 1.03 times as long, with
  the same machine code at another address.

### Changed

- `TableBuilder` inlines the final update of a table or vector recorded
  in place, so the compiler can specialize the padding and length
  calculations for each kind of field.
- Documented how to use `TableWriter.writeStruct(size:)` to write the
  offsets and fields of a fixed-size vector item together.

[Unreleased]: https://github.com/snovader/tafla/commits/main/swift
