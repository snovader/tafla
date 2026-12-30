# Changelog

The changes in each release of `Tafla` on NuGet, tafla's runtime for .NET.
Each of tafla's packages has a version and a changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. The format is that of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release. Changed lists what changed since the repository's first
commits, for code built from its source before the release.

### Added

- Nested tables with an offset type of their own, as "Reading nested
  tables" in
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes
  them: a headerless table nested in a table of another offset type, which
  is limited by its own offset type, 255 or 65,535 bytes for `uint8` and
  `uint16`, and read within its bounds, a vector's item within its end and
  a field's table within its parent's bytes. `TableBuilder` nests a
  builder or bytes of any layout, as before.
  - `TableWriter.StartTable(int fields, OffsetType offsetType)` starts a
    nested table or vector item whose offsets, counts, lengths and item
    ends are of `offsetType`. `TableWriter.EndTable()` returns to the
    parent's offset type after such a table, and changes nothing but the
    table after one that `StartTable(int fields)` started, which has its
    parent's offset type. The writer doesn't check the table's length
    against its offset type: a `TableSizer` of the table's own does, in a
    headerless layout of that offset type, whose `GetByteLength()` the
    parent's sizer adds with `AddTableBytes()`.
  - `Vector.GetTable(int index, OffsetType offsetType)` and
    `Vector.Tables(OffsetType offsetType)` return the bytes of a headerless
    item of `offsetType`: in place, on to the end of its parent's bytes,
    for the vector's own offset type, and up to the item's end for another.
  - `TableWriter.WriteArray<T>(Span<byte> table, OffsetType offsetType,
    int slot, int position, ReadOnlySpan<T> values, int padding = 0)`
    writes a numeric array of a nested table that's reserved whole, as the
    overload without an offset type does, with an offset and a count of
    `offsetType`. Generated code calls it for a table of `uint8` or
    `uint16` offsets that ends in arrays, whatever its parents' offset
    types, so that such a table is reserved whole like one of `uint32`
    offsets, into the same bytes that `TableBuilder` writes. It doesn't
    check the table's length: the sizer of a table whose parent has
    another offset type does, as before, and adds the table's bytes with
    `AddTableBytes()`, and otherwise the parent's. The overload without an
    offset type is unchanged, and tables of `uint32` offsets keep calling
    it.
  - A generated `SerializeTo()` takes its buffer writer's memory for the
    most bytes that the message can take, 3 for each UTF-16 code unit of a
    string. Where that passes what a nested table's own `uint8` or
    `uint16` offsets address, as from 80 or so code units in a table of
    `uint8` offsets, the table may still fit, which only counting its
    strings tells, so the message is written by `Serialize()` and copied,
    and the buffer writer is asked for the message's length alone.
- Aligned vectors of tables, as "Alignment of nested tables" in
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes
  them: a vector's items can be padded so that each starts at a multiple of
  an alignment from the start of the table that holds the vector, so that
  the items' arrays are read in place wherever the message is aligned. The
  first item's padding lies before the vector's count, each later item's
  after the item before it, within that item's end, and the last item has
  none after it. A vector set or written without an alignment has the bytes
  that it had.
  - `TableBuilder.SetVector(ReadOnlySpan<NestedTable> items, int alignment)`,
    and the same overload of `TableBuilder.Item`, set an aligned vector from
    builders or bytes. The alignment is 1, 2, 4 or 8, the largest element
    size of the arrays that the items and their nested tables hold, and
    anything else throws `ArgumentOutOfRangeException`. The padding counts
    towards the table that holds the vector. A vector that makes the table
    too long throws `BuildException` and leaves the builder unchanged, even
    when an item in external memory exceeds `int.MaxValue` with its padding.
    The item's own length excludes that padding. An alignment of 1 writes
    the bytes of `SetVector(items)`, which is unchanged, as is
    `SetVector(count, fields, fill)`, whose items aren't padded.
  - `TableWriter.SetVectorAligned(int index, int count, int alignment)`
    writes such a vector's offset and count in place of
    `SetVector(index, count)`, after the padding that aligns the first
    item, and returns the vector's position. It throws
    `ArgumentOutOfRangeException` for a negative count or an alignment that
    isn't 1, 2, 4 or 8, and `BuildException` when the padding, the count and
    the ends end past the table, before writing any of them.
  - `TableWriter.SetItemEndAligned(VectorPosition vector, int item, int count, int alignment)`
    ends an item in place of `SetItemEnd(vector, item)`, after the padding
    that aligns the next item, which the last item doesn't take. It takes
    the vector's count and alignment, and throws as `SetVectorAligned()`
    does.
  - A `TableSizer` sizes such a vector with `AddVector(count)` and then
    `AddTable(alignment)` before each item, the first included, as
    `SetVectorAligned()` documents. Neither method changed.
  - The code that tafla-gen generates for a vector declared `(aligned)`
    makes these calls, and the room that its `SerializeTo()` asks a buffer
    writer for counts the most padding that each item of such a vector can
    take, 7 bytes for an alignment of 8.
    Code generated for other vectors is unchanged.
- `TableWriter.ReservePrefix()` and `TableWriter.WriteArray()` let generated
  code write a group of fixed fields and numeric arrays at known positions.
- `TableWriter.ReserveFixedVector()` writes a vector's count and
  reserves its ends and its fixed-size tables in two spans.
- `TableBuilder.WrittenBytes()` returns a read-only span over the finished
  table without the copy that `ToArray()` makes.
- `TableBuilder(int fields, int payloadCapacity)` and
  `TableBuilder(int fields, TableLayout layout, int payloadCapacity)`
  reserve an initial number of bytes for the fields, up to the layout's
  limit. The buffer can grow if the fields need more.
- The runtime, for .NET 10, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` writes tables,
  and `TableReader` reads them, with arrays as `ReadOnlySpan<T>`s of the bytes
  on a little-endian host, and structs and vector items as spans of the
  bytes. `TableReader` and `Vector` are `ref struct`s over a
  `ReadOnlySpan<byte>` of any memory, such as an array's, a slice's, or stack
  or native memory, so that no read converts the bytes to a span.
- A layout holds its table's version, `new TableLayout { Version = 1 }`, which
  `TableBuilder`, `TableSizer` and `TableWriter.CreateTableBytes()` write to
  the header, and throw a `BuildException` for when it doesn't fit the
  layout's offset type. `layout with { Version = 2 }` is the layout of
  another version of the same format, and `Versioned` says whether a layout
  has one. A `TableReader` reads tables of any version, whatever its
  layout's, and has the `Sized` and `OffsetType` that it reads with.
- The package, which is trimmable and compatible with Native AOT, with its
  symbols in a `.snupkg`, whose Source Link finds the sources of its commit
  on GitHub.
- `TableSizer` and `TableWriter`, which write a table whose fields are known
  in advance into bytes of its exact length, or into the start of bytes that
  the caller reuses, with nested tables, vector items and structs written in
  place, as the other runtimes' generated code writes tables. The bytes are
  those that `TableBuilder` writes.
- `TableBuilder.SetTable(fields, fill)` and `SetVector(count, fields, fill)`,
  which record a nested table, or each item of a vector, in place among the
  builder's own bytes through a `TableBuilder.Item`, without a builder of its
  own for each, as the other runtimes' builders do, and write the bytes that
  nested builders write. Their overloads that take a `state` pass it to a
  `static` lambda, so that recording them allocates nothing.
- Bounds-checked reads, which fail on malformed input with a
  `DecodeException`, and builders that reject what they can't write with a
  `BuildException`. A `TableWriter` whose fields differ from those that its
  `TableSizer` counted throws one of kind `NotAsSized`, as Go's, Rust's and
  C++'s writers report it, and never writes past the table, even into
  reused bytes longer than it.
- `TableSizer.AddTableBytes()`, `TableWriter.ReserveTableBytes()`,
  `TableWriter.CreateTableBytes()` and `TableSizer.Utf8Length()`, with which
  code that lays out a table of fields of fixed sizes itself, such as
  tafla-gen's, writes it whole rather than field by field: a vector's items
  and nested tables in the bytes that the writer reserves for them, and a
  message of such fields and a string after them in new bytes with its
  header, without a sizer and a writer.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.SetBoolArray()`, `TableSizer.AddBoolArray()`,
  `TableWriter.SetBoolArray()`, which writes a bool that unsafe code makes of
  another byte as 1 too, and `TableReader.GetBoolArray()`, which reads them
  into a new `bool[]`, true where a byte isn't 0.
- float16s, which are .NET's `Half`: `TableReader.GetFloat16()` and
  `GetFloat16Array()`, which reads them in place as a `ReadOnlySpan<Half>`
  where other arrays are, `TableSizer.AddFloat16()` and `AddFloat16Array()`,
  and the setters of `TableBuilder`, its `Item` and `TableWriter`,
  `SetFloat16()` and `SetFloat16Array()`, which write a `Half` as its bits,
  and round a `float` to the nearest float16 as SPEC.md fixes it, with a NaN
  as the quiet NaN `0x7e00` of its sign. Arrays are aligned to 2.
- A public `DecodeException.OutOfRange()`, beside `UnsupportedVersion()`,
  with which code that reads bytes without a `TableReader`, such as the
  structs that tafla-gen generates, fails as the runtime's reads do.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
- The runtime's `DecodeException` of each invalid table of the conformance
  suite has the kind and numbers that the suite describes, and so do those
  of its reads at the limits of each getter's bytes. Its `BuildException` of
  each of the suite's rejections does too, and the largest table next to
  each builds.
- `TableBuilder.SetAbsent()`, `TableBuilder.Item.SetAbsent()` and
  `TableWriter.SetAbsent()`, which leave a field out of a table with the
  offset 0 and no value, for a format that lets it be absent, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describes. The runtime reads and rebuilds the cases of absent fields and of
  tables of later revisions in `conformance/presence/` too.
- Vectors of strings, which `TableBuilder.SetStringVector()`,
  `TableSizer.AddStringVector()` and `TableWriter.SetStringVector()` write
  from a span of strings, and which `TableReader.GetStringVector()` reads as a
  `StringVector`, a `ref struct` over the bytes, as a `Vector` is, whose
  indexer reads one string from its two ends without reading the others, and
  whose `ToArray()` and enumerator read every string, in order. Each string
  is decoded as `GetString()` decodes a string, and checked as UTF-8 on its
  own, so an end that splits a character fails both strings around it.
- `StringScratch`, `TableSizer.AddEncodedStrings()` and
  `TableWriter.SetEncodedStrings()`, with which code that knows a table's
  fields, such as tafla-gen's, encodes the table's strings once, rather than
  counting their UTF-8 with `AddString()` and then encoding it with
  `SetString()`. `StringScratch.Rent()` takes the scratch bytes that each
  thread keeps, of up to 64 KiB, `StringScratch.MaxRoom`, `Encode()` writes
  each string there as it lies in the table, its count and its UTF-8, which
  gives the sizer its length, and the writer copies the strings of adjacent
  fields into the table at once. `Return()` gives the scratch back, so a
  table written while another is, on the same thread, rents one of its own.
  The bytes are those that `SetString()` writes. tafla-gen's code wrote
  tables of 16 strings of up to 1,025 characters in 0.50 to 0.83 of the
  time that it took to count them first, on an Apple M2 Pro with .NET 10.
- `StringCursor`, with which tafla-gen's code encodes a message's vectors of
  strings once too, its own and those of its nested tables and vectors'
  items, into a `StringScratch`, after the message's own strings. It's
  passed by `ref` beside the sizer and the writer: its `AddStringVector()`
  encodes a vector with its count and ends as the sizer adds it, if the
  most that it may take, 3 bytes for each code unit, fits in what's left of
  the scratch's 64 KiB, and after `Rewind()`, its `SetStringVector()` copies
  it into the table. The first vector that may not fit, and every vector
  after it, is counted and encoded into the table as before.
  `StringCursor.Lazy()` rents the thread's scratch only once a vector is
  encoded, since renting it first made lists of 10,000 strings, of 2.6 MB,
  take 1.06–1.12 times as long to write, and its default value counts every
  vector. The bytes and the errors are those of `SetStringVector()`.
  tafla-gen's code wrote the lists suite's vectors of 10 and 100 strings
  that fit in 0.68–0.87 of the time, on an Apple M2 Pro with .NET 10, and
  those of 10,000 strings, which don't, in 0.98–1.03.
- `BufferWriterTable`, which writes a table forward into the memory of an
  `IBufferWriter<byte>`, for code that knows the table's fields, such as
  tafla-gen's `SerializeTo()`, without a sizer. `BufferWriterTable.Get()`
  asks the buffer writer for the table's room, the most bytes that the
  table can take, of up to `BufferWriterTable.MaxRoom`, an array's most,
  without advancing it; `CreateWriter()` returns a `TableWriter` that writes
  the fields forward into that memory, each string encoded once, straight
  into it, `Bytes` and `Encode()` write a table that code lays out itself,
  and `Finish()` writes the header, advances the buffer writer by the
  table's length and returns it. Memory that isn't an array's is written
  through an array of `ArrayPool<byte>.Shared` and copied, which is given
  back once: finishing the table again, or a copy of it, throws an
  `InvalidOperationException`. A field that ends past the room throws a
  `BuildException` of kind `NotAsSized`, and a table too long for its
  offset type one of kind `TooLong`, before the buffer writer advances. A
  buffer writer that can't give the room throws as its `GetMemory()` does,
  even for a table that its memory would hold, and one that returns fewer
  bytes than it was asked for, which `IBufferWriter<T>` doesn't allow,
  throws an `ArgumentException`. A `PipeWriter` gives each table of 16,512
  bytes of ASCII a block of 64 KiB of its own, its room of 49,280 bytes
  rounded up, where a copy of it fills blocks of 4 KiB.
  `BufferWriterTable.Write()` copies a table written otherwise, asking for
  its length alone. tafla-gen's code wrote the record into a kept
  `ArrayBufferWriter<byte>` in 0.76 of the time that it took to write it
  into new bytes, the document of 100 rows in 0.60, the document of 100,000
  rows in 0.20, and tables of 16 strings in 0.55 to 0.88, without
  allocating, on an Apple M2 Pro with .NET 10.
- `StringScratch.VectorRoom()`, the room of a vector of strings in a table
  of an offset type, its count, its ends and 3 bytes for each UTF-16 code
  unit, as `StringScratch.Room()` gives a string's.

### Changed

- The runtime no longer formats `OffsetType` with `Enum.ToString()`, which
  links .NET's formatting of enums, and the reflection behind it, into an app
  compiled with Native AOT. That saves about 70 KB where nothing else links
  that code, as in a small native library: one that writes a message with
  tafla-gen's code takes 770,578 bytes rather than 839,003, on arm64 macOS
  with .NET 10. An app that opens a file, awaits in its `Main`, or uses
  sockets, JSON or `HttpClient` saves next to nothing, since .NET's own
  library links that code for it. Nor does an app that prints or compares
  a `TableLayout`, whose record members still format the enum.
  `OffsetType.Name` and the errors' messages are unchanged. The
  `ActualValue` of the `ArgumentOutOfRangeException` for a value that isn't
  an offset type is now its `byte`, rather than the enum.
- `TableReader.GetString()` and `StringVector` widen ASCII of 33 to 128
  bytes directly into the string, as they do for longer ASCII. Other
  strings still go through the strict UTF-8 decoder.
- `FixedVectorTests` runs the code generated from
  `rust/gen/tests/fixed_vectors.tafla`, which C# shares with Go and Rust,
  in `tests/fixed_vectors`, in place of `tests/vectors.tafla`, and checks
  items of 32 and 33 bytes too. Its optional vectors hold other items than
  the required ones, and its `Pair` keeps the case of 264 bytes of items,
  just past the 256 from which the serializers share loops. Its vectors are
  `OptionalItems` and `RequiredItems`, names long enough that tafla-gen's
  Rust test checks a call wider than rustfmt's `fn_call_width`. The runtime
  and the generated code are unchanged.

- The 129-byte table of `rust/gen/tests/fixed_vectors.tafla` is
  `Past128ByteItemLimit`, a name long enough that tafla-gen's Rust test
  checks where rustfmt puts the `{` of a method's broken signature. The
  runtime and the generated code are unchanged.

- `TableReader` checks the end of a scalar against the length of the
  span in one comparison, including for a negative position.
- `TableBuilder.SetStructArray()` and `TableWriter.SetStructArray()` throw a
  `BuildException` of the kind `NotWholeStructs` for structs of 0 bytes, as
  for bytes that aren't a whole number of structs, and as every
  implementation does, rather than an `ArgumentOutOfRangeException`. A
  negative size still throws an `ArgumentOutOfRangeException`, as does a
  size of 0 given to `TableSizer.AddStructArray()` or
  `TableWriter.ReserveStructArray()`, which take a count.
- `TableReader.GetString()` decodes a string of up to 1,024 bytes without
  counting its characters first: up to 128 bytes in one pass into characters
  on the stack, and a longer one, if it's ASCII, widened into the string by
  `Encoding.Latin1`, or else decoded into 1,024 characters that each thread
  allocates once. Longer strings are counted and then decoded, as before.
  Tables of 16 strings were read in 0.68 to 0.84 of the time, but for ASCII
  strings of 8 and 42 bytes, at 0.90 to 1.00, and the benchmarks'
  record, whose 16-byte name is ASCII, in 23.4 ns rather than 24.4 ns. Its
  values and errors are unchanged.
- `TableReader.GetString()` widens ASCII of any length over 128 bytes into
  the string, as it did up to 1,024 bytes, checking it 1,024 bytes at a
  time, and decodes a string of more than 1,024 bytes that isn't ASCII in
  one pass rather than two: it counts the characters after the whole
  1,024-byte chunks of ASCII that it starts with, and decodes them into a
  string of that length. Tables of 16 ASCII strings of 1,025 bytes were
  read in 0.78 of the time, and ASCII strings of 1,025 bytes to 16 KiB
  decoded in 0.79 to 0.86 of it, and those of other UTF-8 of 1 KiB to 1 MiB
  in 0.62 to 0.76. Strings of up to 1,024 bytes decode as before. Its
  values and errors are unchanged, but a read of a string of more than
  1,024 bytes that isn't valid UTF-8 may allocate the string, up to 2 bytes
  for each of its bytes, before it throws. Every other read that throws
  still allocates nothing but its error.
- `TableBuilder.SetString()` and `SetStringVector()` encode each string's
  UTF-8 once, without counting it first. `SetString()` encodes it into room
  for 3 bytes a UTF-16 code unit, or into the room that the bytes have where
  it may fit. Otherwise it grows them for 3 bytes a code unit of a string of
  up to 255 code units, and for 1 byte a code unit of a longer one, and again
  only for the rest of one that isn't ASCII, by 3 bytes a code unit of that
  rest, so that a long string of ASCII takes no more room than its length.
  A vector reserves 1 byte a code unit beforehand. Tables of 16 strings were
  written in 0.57 to 0.88 of the time, allocating as before but for 1% more
  at 64 chars and 11% less at 128 to 129, and vectors of strings in 0.70 to
  0.92. The bytes written and the errors are unchanged.

[Unreleased]: https://github.com/snovader/tafla/commits/main/csharp
