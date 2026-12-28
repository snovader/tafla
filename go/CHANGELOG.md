# Changelog

The changes in each release of the module `github.com/snovader/tafla/go`,
tafla's runtime for Go, whose releases are tagged `go/v<version>`. Each of
tafla's packages has a version and a changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. The format is that of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release. Changed and Fixed list what changed since the repository's
first commits, for code built from its source before the release.

### Added

- Nested tables with an offset type of their own, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#reading-nested-tables)
  describes them, written in place and read within their bounds:
  - `TableWriter.StartTableWithOffsetType(fields, offsetType)` starts a
    nested table or vector item whose offsets, counts and item ends are of
    `offsetType`, which may differ from its parent's. The parent's own slots,
    the field's offset or the vector's count and ends, keep the parent's
    offset type. `StartTable()` still starts a table of its parent's offset
    type, in the instructions that it took before.
  - `TableWriter.EndTable()` ends a table that either call started, and
    returns to the parent's offset type after one of its own. It restores
    that only for a parent that `StartTableWithOffsetType()` returned, so
    that the code generated for a schema of `uint32` offsets alone compiles
    to the instructions that it did.
  - `TableSizer.StartTableWithOffsetType(fields, offsetType)` mirrors the
    writer's call, and `TableSizer.EndTable()` then checks the table's length
    against its own offset type, which the writer doesn't check, and returns
    to the parent's. `ByteLength()`, `Writer()` and `AppendWriter()` fail
    with `TooLong` for the first such table that's too long, naming its last
    field, the length of all its fields and its own offset type, whether or
    not its parent has room for it. `TableSizer.StartTable()` is unchanged.
    `EndTable()` costs the inliner 70 of its budget of 80 rather than 5: its
    check folds away where it's inlined after `StartTable()`, but a function
    that calls it and was within the budget, as the code that sizes a nested
    table of one string, no longer inlines into its caller.
  - `Vector.GetTable(index, offsetType)` and `Vector.Tables(offsetType)`
    return a headerless item of `offsetType`: in place, running on to the end
    of the table's bytes, as `GetInPlace()` and `ItemsInPlace()` return it,
    where that's the offset type of the vector's table, and bounded by the
    item's own end, as `Get()` and `Items()` return it, where it's another.
    `TableBuilder` already wrote a nested builder of another offset type,
    from its bytes.
  - The code that tafla-gen generates reserves a nested table that ends in
    numeric arrays whole, with one `ReserveTableBytes()`, in a table of any
    offset type, whichever its parent's is, with the bytes that the writer's
    setters write. Its sizer starts and ends a table of another offset type
    than its parent's with `StartTableWithOffsetType()` and `EndTable()`
    around the table's `AddTableBytes()`, for the check of its length.
    `CopyStructs()` isn't limited by the offset type either: an array of
    structs is copied whole in a table of any.
- `Uint16FieldOffset()` and `Uint8FieldOffset()` read the offset of a field
  of a table whose offsets are uint16s or uint8s, as `Uint32FieldOffset()`
  reads a uint32 one, with the positions and errors of
  `TableReader.FieldOffset()` and `RootOffset()`. They inline, at 54 and 42
  of the compiler's budget of 80, into the getters that tafla-gen generates
  for such tables, which called `FieldOffset()` or `RootOffset()` before.
  `check-inlining.sh` lists them.
- Aligned vectors of tables, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#alignment-of-nested-tables)
  describes them: each item starts at a multiple of an alignment from the
  start of the table that holds the vector, so that the arrays in every item
  are read in place wherever that table's are. The first item's padding lies
  before the vector's count, each later item's within the end of the item
  before it, and the last item has none after it:
  - `TableBuilder.SetVectorAligned(alignment, items...)` and
    `Item.SetVectorAligned(alignment, items...)` write a vector as
    `SetVector()` does, with its items aligned to 1, 2, 4 or 8 bytes, and
    align the table that holds it in turn, where it's nested from its
    builder. They fail with `TooLong` where the padding makes the table too
    long for its offset type, and panic for another alignment. An alignment
    of 1 writes what `SetVector()` writes.
  - `TableWriter.SetVectorAligned(index, count, alignment)` writes the
    padding before the count, and the offset and count as `SetVector()`
    does, and `TableWriter.SetItemEndAligned(vector, item, count, alignment)`
    writes the padding after each item but the last, and its end, as
    `SetItemEnd()` does. The code that tafla-gen generates calls them for a
    vector that its schema declares `(aligned)`.
  - `TableSizer` has no new call: an aligned vector is added with
    `AddVector(count)`, and each of its items with `AddTable(alignment)`
    before its fields, which pads after the ends as many bytes as the writer
    pads before the count.
  - `SetVector()`, `SetItemEnd()` and `AddVector()` are unchanged, and write
    every other vector in the instructions that they took before.
    `Vector`'s reads are unchanged too: an item's end includes the padding
    after it, which no read of the item reaches.
- `TableWriter.ReserveFixedVector()` returns the ends and the table bytes
  of a vector of fixed-size tables for generated code to write together.
- `TableBuilder.SetAbsent()`, `Item.SetAbsent()` and
  `TableWriter.SetAbsent()`, which leave a field out of a table with the
  offset 0 and no value, for a format that lets it be absent, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describes. The sizer adds nothing for an absent field. The runtime reads
  and rebuilds the cases of absent fields and of tables of later revisions
  in `conformance/presence/`.
- `Optional` and `Some()`, a value that may be absent, as the struct of
  fields that tafla-gen's Go writes a table from holds an optional field:
  the zero `Optional` is absent.
- The runtime, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` and
  `TableWriter` write tables, and `TableReader` reads them.
- Bounds-checked reads, which fail on malformed input with a `*DecodeError`.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
- The runtime's `*DecodeError` of each invalid table of the conformance suite
  has the kind and numbers that the suite describes, and so do those of its
  reads at the limits of each getter's bytes. Its `*BuildError` of each of the
  suite's rejections does too, and the largest table next to each builds,
  except, on a 32-bit host, one longer than an `int` holds.
- `TableBuilder.SetTableFunc()` and `SetVectorFunc()` record a nested table,
  or each item of a vector, in place among the builder's own fields, through
  an `Item` that their function sets the fields on, rather than from a
  builder of its own. They write the bytes that nested builders write, and
  the benchmarks' vector of 100 nested tables takes about 5.8 µs so, in 6
  allocations, rather than 10.3 µs and 204 from a builder per item.
- `Uint32FieldOffset()` reads the offset of a field of a table whose offsets
  are uint32s, as `TableReader.FieldOffset()` does, in a function small enough
  to inline, for the getters that tafla-gen generates, which know each
  field's slot.
- `TableReader.Uint32Offsets()` returns `Uint32Offsets`, whose `RootOffset()`
  and `FieldOffset()` find the fields of a table of uint32 offsets, the
  default, as `TableReader`'s do, with the same results and errors, in
  methods that Go's compiler inlines into their callers. `TableReader`'s read
  every offset type, which makes each a call. `Uint32Offsets()` checks the
  layout's offset type once, and panics if it isn't `Uint32`. In Go 1.27 on
  an Apple M2 Pro, the benchmarks' hand-written readers, which use it, take
  0.55–0.83 of the time on the rows that find fields: the record about
  16.5 ns rather than 22.5, and the vector of 100 nested tables 0.82 µs
  rather than 1.36, against 0.96 µs for tafla-gen's code.
- `StructsInPlace()` returns the bytes of an array of structs as Go structs
  in place, where they're aligned to the struct in memory on a little-endian
  host, for the code that tafla-gen generates, which calls it only for
  structs that lie in memory as their bytes do.
- `CopyStructs()` writes an array of such structs as one copy of their
  memory on a little-endian host, at any alignment, for the code that
  tafla-gen generates, which writes each struct itself on other hosts.
- `PutElements()` writes the elements of a numeric array into bytes, at any
  alignment, for the code that tafla-gen generates, which reserves a nested
  table that ends in numeric arrays with one `TableWriter.ReserveTableBytes()`
  and lays out the arrays in it itself. It copies them in bulk on a
  little-endian host, and stores them one by one on a big-endian one and with
  the build tag `tafla_portable`.
- Arrays of bools, stored as `uint8` arrays of 1 and 0:
  `TableBuilder.SetBoolArray()`, `Item.SetBoolArray()`,
  `TableSizer.AddBoolArray()`, `TableWriter.SetBoolArray()` and
  `TableReader.GetBoolArray()`, which reads them into new bools, true where
  a byte isn't 0.
- `float16`, an IEEE 754 binary16, which `SPEC.md` adds to the format, in
  fields, structs and arrays aligned to 2. Go has no float16, so
  `TableBuilder.SetFloat16()`, `Item.SetFloat16()` and
  `TableWriter.SetFloat16()` take a `float32`, which they round to the
  nearest float16, ties to even, to infinity from 65,520, to subnormals and
  zeros of its sign, and a NaN to the quiet NaN of its sign, and
  `TableReader.GetFloat16()` widens one exactly to a `float32`.
  `TableSizer.AddFloat16()` counts one. Arrays of them are `Float16`s, the
  bits of float16s, which `TableReader.GetFloat16Array()` reads in place as
  an `ArrayView[Float16]`, and `TableBuilder.SetFloat16Array()`,
  `Item.SetFloat16Array()` and `TableWriter.SetFloat16Array()` write
  unconverted, with `TableSizer.AddFloat16Array()`. `Float16FromFloat32()`
  rounds a `float32` to a `Float16`, as the setters do, and
  `Float16.Float32()`, which inlines, widens one.
- Vectors of strings, which `SPEC.md` adds to the format, and which a
  schema declares as `[string]`. `TableReader.GetStringVector()` returns a
  `StringVector`, whose `Get()` reads one string from its ends without
  reading the others, and whose `Strings()` reads every string into a
  `[]string`, checking them as one run of UTF-8. Both return strings that
  share the bytes, and fail with a `*DecodeError` for a string that isn't
  valid UTF-8 on its own. `TableBuilder.SetStringVector()`,
  `Item.SetStringVector()`, `TableSizer.AddStringVector()` and
  `TableWriter.SetStringVector()` write one from a `[]string`.

### Changed

- Clarified that `AppendTable()` reports the last field and the total
  length for a table that's too long, as `TableSizer.ByteLength()` does.
  Generated writers now use it for up to 32 trailing required strings
  after any fixed fields in the default layout.
- The test of vectors of fixed-size tables runs the code generated from
  `rust/gen/tests/fixed_vectors.tafla`, which Go shares with C# and Rust,
  in `tests/fixedvectors`, in place of `tests/vectors.tafla`, and checks
  items of 128 and 129 bytes too. Its `Pair`'s vectors are `OptionalItems`
  and `RequiredItems`, names long enough that tafla-gen's Rust test checks a
  call wider than rustfmt's `fn_call_width`. The runtime and the generated
  code are unchanged.

- The 129-byte table of `rust/gen/tests/fixed_vectors.tafla` is
  `Past128ByteItemLimit`, a name long enough that tafla-gen's Rust test
  checks where rustfmt puts the `{` of a method's broken signature. The
  runtime and the generated code are unchanged.

- A layout holds its table's version, `TableLayout{}.WithVersion(1)`,
  rather than only whether the header has a slot for one, and `Versioned()`
  is gone. `NewTableBuilder()`, `NewTableSizer()` and `AppendTable()` write
  the layout's version, in place of `NewVersionedTableBuilder()`,
  `NewVersionedTableSizer()` and `AppendVersionedTable()`, so a version
  missing from or given for a layout can no longer be written, and those
  panics are gone. They fail with VersionTooLarge for a version that doesn't
  fit the layout's offset type, as before. `TableLayout.Version()` returns a
  layout's version, and readers read tables of any version, as before.
- The project is named tafla rather than buffy.
- The type that reads a table is `TableReader` rather than `ByteBuffer`, and
  `NewTableReader()` creates it.
- A layout's offset width is its offset type, `uint8`, `uint16` or `uint32`,
  in the API and its errors.
- `TableReader` reads a vector item in place within its message, as the format
  now specifies, including an item whose offsets point past its end.
- `TableWriter`'s array setters no longer move the writer to the heap where
  they're inlined into their caller. They passed the writer to a generic
  function, which Go's compiler assumes keeps it when it's called from
  another package. The code that tafla-gen generates writes the Go
  comparison suite's document in 1 allocation rather than 2.
- `TableReader.RootOffset()` and `FieldOffset()` read uint32 offsets as
  `Uint32FieldOffset()` does, in one call rather than two, and leave the
  other offset types to the general case. They return the same positions
  and errors. The benchmarks' hand-written reader of the record takes about
  22.7 ns rather than 28.2, and of the vector of 100 nested tables 1.43 µs
  rather than 1.66.
- `TableReader`'s getters of arrays, strings, structs and arrays of structs
  check an array's byte length with a 64-bit multiplication's high word
  rather than a division, and take its bytes without the bounds checks that
  Go's compiler added after the reader's own. They return the same bytes and
  errors. In Go 1.27 on an Apple M2 Pro, the benchmarks read the last item
  of the array of 100 structs in 0.91 of the time, and the hand-written
  reader of the document of 100 rows takes 0.95 of the time.
- `Vector` and `StringVector` read the ends of items in fewer instructions:
  `Items()` and `ItemsInPlace()` compute the start of the first item and
  the slot of the last end once, rather than multiplying the count by the
  offset size for each item, and keep each item's end as the next one's
  start, an item's errors are
  built outside the loop, and `GetInPlace()` inlines its item. They return
  the same items and errors. In Go 1.27 on an Apple M2 Pro, the benchmarks
  deserialize the vector of 100 nested tables and sum its items in 0.90–0.94
  of the time, and read the lists suite's vectors of tables of a string in
  0.92–0.98.
- `Uint32FieldOffset()` reads the offset without the bounds checks that Go's
  compiler added after its own, and returns the same positions and errors.
- `TableReader.RootOffset()` and `FieldOffset()` read a uint32 offset in
  their own code rather than through `Uint32FieldOffset()`, and leave a slot
  outside the bytes to the general case, which fails with the same error,
  so that reading an offset builds no error and saves nothing to the stack
  for one. They return the same positions and errors. In Go 1.27 on an
  Apple M2 Pro, the benchmarks' hand-written readers take 0.91–0.97 of the
  time on the rows that read offsets: the record about 20.7 ns rather than
  22.4, and the vector of 100 nested tables 1.21 µs rather than 1.34.
- `TableReader.GetString()` and `StringVector`'s `Get()` and `Strings()`
  check a string of up to 256 bytes for ASCII 16 bytes at a time before
  `utf8.Valid()` checks the rest, if any, rather than leave it all to
  `utf8.Valid()`, which in Go 1.27 checks the bytes after its last whole
  word one at a time. They return the same strings and errors. In Go 1.27
  on an Apple M2 Pro, a string of 16 bytes of ASCII is checked in about
  3 ns rather than 13, and the benchmarks deserialize the record in 0.67 of
  the time by hand and 0.83 through tafla-gen's code, the document of 100
  rows by hand in 0.87, and the lists suite's vectors of tables of a string
  of ASCII in 0.64–0.81. A string of characters outside ASCII is checked
  about a nanosecond more slowly, so that the lists of 8 characters of
  3 bytes read in 1.02–1.06 of the time. tafla-gen's code reads the
  document of 100 rows in 1.07 of the time, though it executes 154 fewer
  instructions.
- On arm64, `TableReader.GetString()` and `StringVector`'s `Get()` and
  `Strings()` check the bytes of a string after its run of ASCII 16 at a
  time with NEON, in assembly, by the algorithm that the C++ and Rust
  runtimes use, when 16 or more remain, rather than leave them to
  `utf8.Valid()`, which checks a character at a time. Other architectures,
  shorter rests and builds with the `purego` tag still use `utf8.Valid()`.
  They return the same strings and errors. In Go 1.27 on an Apple M2 Pro,
  the strings suite reads 16 strings of 256 characters of 3 bytes in about
  1.15 µs rather than 6.2, ahead of FlatBuffers' 1.36, and its other shapes
  outside ASCII in 0.30–0.82 of the time; the lists suite reads vectors of
  strings of 8 characters of 3 bytes in 0.33–0.48, and vectors of tables of
  one in 0.63–0.70. A string whose rest is shorter than 16 bytes still goes
  to `utf8.Valid()`, after a choice that the readers make themselves, so
  that it takes no more calls than before: 8 characters with one of 2 bytes,
  and 33 with the last of 2 bytes, read in 1.02–1.03 of the time, and in
  1.01–1.02 on GitHub's Neoverse N2.
- On amd64, the same reads check the rest with SSSE3, in assembly, where
  CPUID finds it, as on every amd64 processor since 2011, and with
  `utf8.Valid()` elsewhere. In Go 1.27 on GitHub's runners, AMD EPYC
  processors of Zen 4 and Zen 5, the strings suite reads 16 strings of 256
  characters of 3 bytes in 0.17–0.18 of the time, about 1.0 µs rather than
  5.6, ahead of FlatBuffers' 1.4, its other shapes outside ASCII in
  0.28–0.79, and 1,024 characters of ASCII in 0.71–0.76. A string whose rest
  is shorter than 16 bytes reads in 0.99–1.00 of the time.
- `TableBuilder` records a scalar without computing its length through the
  general case, keeps its fields in registers rather than copying them
  through the stack, and writes a scalar with its offset in one 8-byte
  store. `SetTableFunc()` reserves the nested table's fields up front, as a
  builder of the table does, so that a table recorded in place no longer
  grows the builder's fields one by one. `TableBuilder.Bytes()` and the
  nested builders that it writes write a scalar straight through
  `TableWriter`, as tables recorded in place do, rather than through the
  code that writes the other kinds of field. `TableWriter` tests for uint32
  offsets first and reads its position once per string, vector and array.
  The bytes written and the errors are the same. The benchmarks'
  hand-written record serializes in about 74 ns rather than 84, and the
  vector of 100 nested tables in 4.4 µs rather than 5.6. In the nesting
  suite, a table of 20,000 uint32s recorded in place takes about 150 µs
  rather than 450, and from builders 140 µs rather than 210.
- A table recorded in place costs less to record and write:
  `SetTableFunc()` and `SetVectorFunc()` compute the nested table's offsets
  without a call, `TableWriter.SetTable()` doesn't set up padding for a
  table that needs no alignment, and the builder writes each table
  recorded in place without a call of its own. The bytes written and the
  errors are the same. The benchmarks' hand-written vector of 100 nested
  tables serializes in about 4.0 µs rather than 4.3, and in the nesting
  suite a chain of 200 tables recorded in place takes about 13.3 µs rather
  than 14.7, as long as from builders.
- `Item`'s setters are `TableBuilder`'s own, promoted from the unexported
  type of the fields that both embed, rather than methods of `Item` that
  call the builder's, so each setter is written once. `Item` has the same
  methods as before, and still has no `Bytes()` and isn't a `NestedTable`.
  The setters inline as before, and the benchmarks build the same tables in
  the same time: code that sets fields on a `*TableBuilder` checks it for
  nil once more, and the functions that fill tables in place no longer copy
  an `Item`'s builder.
- `TableSizer` checks the table's length once, in `ByteLength()` and its
  writers, rather than between the root's fields, as Java's and C#'s sizers
  do. A table too long for its offset type fails with `TooLong` naming the
  root's last field, with the length of all its fields, rather than the
  field that made it too long, with the length after it, which
  `TableBuilder` still names. An array of 0-byte structs fails with
  `NotWholeStructs` whether or not the table is too long. The message of
  `TooLong`, which `TableBuilder` returns too, gives the table's length at
  the field, rather than saying that the field makes the table that long.
  `AddAbsent()`, which only counted an absent field among the root's, is
  deprecated and adds nothing, and `AddFields()`, for the generated code, no
  longer uses its count of fields: both remain so that code generated before
  still builds. tafla-gen's code wrote tables of 16 strings in 0.77 to 0.94
  of the time, and the document of 100 rows in 0.94, and the comparison's
  other tables in the same time, within the measurement's noise.
- The benchmark that compared the getters' errors with a `bool` and with an
  error recorded in the reader, which decided the getters' API, is retired.
  The README keeps its results and links to it at the revision that added
  it. The getters are unchanged.

### Fixed

- `TableSizer` accepts a struct of 0 bytes and rejects an array of 0-byte
  structs, as the builders and writers do.
- `TableBuilder.SetVectorFunc()` and `Item.SetVectorFunc()` stop at the
  item that makes the table too long, and fail then with `TooLong` and the
  length up to that item, without calling the function for the items after
  it. They kept every item, and reserved room for all of them, before
  failing with the length that all of them make it: a vector of 30,000
  tables of 30 strings of 200 bytes, in a table of uint16 offsets, allocated
  28.8 MB, or 171 MB if its first item was short, and now 92 KB at most. An
  error that the function returns for an item after that one no longer
  wins, since it isn't called.

[Unreleased]: https://github.com/snovader/tafla/commits/main/go
