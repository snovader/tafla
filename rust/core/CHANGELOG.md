# Changelog

The changes in each release of `tafla` on crates.io, tafla's runtime for
Rust. Each of tafla's packages has a version and a changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. The format is that of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release. Changed and Fixed list what changed since the repository's
first commits, for code built from its source before the release.

### Added

- `TableReader::get_struct_bytes::<N>(position)` returns a borrowed
  `&[u8; N]` after checking that the struct fits at `position`. Generated
  readers can pass it directly to the struct's `from_bytes()`.
- A nested table or vector item can have an offset type of its own,
  `uint8`, `uint16` or `uint32`, whatever its parent's, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#reading-nested-tables)
  describes:
  - `TableBuilder::set_table()` and `set_vector()` write a headerless
    builder of any offset type straight into its parent, rather than only
    one of the parent's offset type. Each builder limits its own length by
    its own offset type, and its parent's by the parent's.
  - `TableWriter::start_table_with_offset_type(fields, offset_type)` starts
    a nested table or vector item whose offsets, counts, lengths and ends
    are of `offset_type`, and returns the `WriterParent` that
    `TableWriter::end_table(parent)` takes back, as for a table that
    `start_table()` started, to return to the parent's offset type. The
    writer doesn't check the table's length against `offset_type`: the
    table is sized by a `TableSizer` of its own, of a headerless layout of
    `offset_type`, whose `byte_length()` does, and added to its parent's
    sizer with `add_table_bytes()`.
  - `Vector::get_table(index, offset_type)` and
    `Vector::tables(offset_type)` return the bytes to read a headerless
    item of `offset_type` offsets from: in place, as `get_in_place()` and
    `iter_in_place()` return them, when it's the vector's own offset type,
    and within the item's end, as `get()` and `iter()` return them, when
    it's another.
  - `BuildError::TooLong` names a nested table that is too long for an
    offset type of its own, with that offset type, as it names the root.
- A vector of tables can pad its items so that each starts at a multiple
  of an alignment, 1, 2, 4 or 8, from the start of the table that holds it,
  as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#alignment-of-nested-tables)
  describes, so that a reader borrows the items' typed arrays in place. The
  padding of the first item lies before the vector's count, that of each
  later item is part of the end of the item before it, and the last item
  has none after it. It counts towards the length of the table that holds
  the vector, not the items'.
  - `TableBuilder::set_vector_aligned(items, alignment)` and
    `InPlaceTable::set_vector_aligned(items, alignment)` write such a
    vector, from builders or bytes, as `set_vector()` writes one without
    padding. A builder then needs the alignment itself, as it does for an
    array of such elements, when it's nested.
    `set_vector()` and the bytes that it writes stay as they were.
  - `TableWriter::set_vector_aligned(index, count, alignment)` starts such
    a vector, as `set_vector()` starts one without padding, and
    `TableWriter::set_item_end_aligned(vector, item, alignment)` ends each
    item, after the padding that the next one needs. The sizer takes no
    call of its own: the vector is added with `TableSizer::add_vector()`,
    and `TableSizer::add_table(alignment)` is called before each item, the
    first included. A vector whose padding, count and ends don't fit in
    the bytes sized fails before any of them is written.
- `ArrayView::values()` reads the same elements as `iter()` through a
  slice iterator, for collecting transformed elements or combining arrays
  with `zip()`. The named `Iter` and both `IntoIterator` implementations
  stay the same.
- `TableWriter::set_fixed_vector()` writes the ends and bodies of a
  vector of fixed-size tables together, for generated code.
- `TableBuilder::with_field_capacity()` takes an estimate of the total
  field count, including fields of tables nested in place.
- `TableBuilder::into_bytes()`, which writes the table as `to_bytes()`
  does and consumes the builder. Unless a field owns its values, it frees
  the builder's records of its fields as a whole, rather than dropping each
  one, which only found that it owned nothing. `TableBuilder` has no `Drop`
  of its own, so what it borrows still needs to outlive only its last use.
  Written with it, the benchmarks' record took 62 ns rather than 71 ns,
  their document of 100 rows 119 ns rather than 133 ns, the vector of 100
  nested tables recorded in place 3.2 µs rather than 3.9 µs, and tables of
  16 strings 0.82 to 0.92 of the time. The array of 100 structs, which owns
  its field, and the document of 100,000 rows took as long as before.
- `TableBuilder::set_absent()`, `InPlaceTable::set_absent()` and
  `TableWriter::set_absent()`, which leave a field out of a table with the
  offset 0 and no value, for a format that lets it be absent, as
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
  describes. The sizer adds nothing for such a field.
- `DecodeError::VersionOutsideRange`, which a reader of a range of versions
  returns for a version outside it, as the code that tafla-gen generates for
  a message with a `since` attribute does.
- The runtime reads and rebuilds the conformance suite's cases of absent
  fields and of tables of later revisions, in `conformance/presence/`.
- The runtime, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` and
  `TableWriter` write tables, and `TableReader` reads them.
- Bounds-checked reads, which fail on malformed input with `DecodeError`.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
- The runtime's `DecodeError` of each invalid table of the conformance suite
  has the kind and numbers that the suite describes, and so do those of its
  reads at the limits of each getter's bytes. Its `BuildError` of each of the
  suite's rejections does too, and the largest table next to each builds.
- `TableBuilder::set_table_with()` and `set_vector_with()` record a nested
  table, or each item of a vector of them, in place among the builder's own
  fields, rather than from a builder of its own: a closure sets the fields on
  an `InPlaceTable`, whose setters are the builder's. They write the bytes
  that nested builders write, and leave the builder as it was if the closure
  returns an error, leaves fields unset or panics. The benchmarks' vector of
  100 nested tables took 4.4 µs so, rather than 8.8 µs from a builder per
  item, in 4 allocations rather than 208.
- Vectors of strings, which `SPEC.md` adds to the format: a count, the end
  of each string and the strings' UTF-8, one after another.
  `TableReader::get_str_vector()` returns a `StringVector`, which reads one
  string from its ends with `get()`, each in turn with `iter()`, and every
  string into a `Vec<&str>` with `to_vec()`, borrowed from the bytes.
  `to_vec()` checks the strings' run of bytes as UTF-8 at once, and read
  lists of ASCII in 0.34–0.92 times the time of reading each string.
  `TableReader::get_str_vector_item()` reads one string from a count that
  the caller keeps. Each string is checked as UTF-8 on its own, so an end
  that splits a character fails both strings around it.
  `TableSizer::add_str_vector()`, `TableWriter::set_str_vector()` and
  `TableBuilder::set_str_vector()` write them from a list of strings.
- `TableSizer::add_table_bytes()`, a public `TableWriter::copy_table()`, and
  `TableWriter::table_bytes()` and `versioned_table_bytes()`, for the code
  that tafla-gen generates: they add and copy whole a table whose length its
  schema fixes, and start a message's bytes with its header, so that a
  message of such fields is written at constant positions. They're outside
  the compatibility promise of the rest of the API, as Go's
  `AddTableBytes()` and `AppendTable()` are.
- Arrays of bools, stored as `u8` arrays of 1 and 0:
  `TableBuilder::set_bool_array()`, `TableSizer::add_bool_array()`,
  `TableWriter::set_bool_array()` and `TableReader::get_bool_array()`, which
  reads each byte into a new `Vec<bool>`, true where it isn't 0.
  `get_u8_array()` reads the bytes in place.
- float16s, which `SPEC.md` adds to the format, as scalars, arrays and the
  scalars of structs. `F16` holds one as its bits, since Rust's own `f16`
  isn't stable in the crate's minimum Rust version: `F16::from_f32()` rounds
  an `f32` to the nearest float16, ties to even, to infinity from 65,520,
  to subnormals and zeros of its sign, and a NaN to the quiet NaN `0x7e00`
  of its sign, and `F16::to_f32()` widens it back exactly.
  `TableBuilder::set_f16()`, `TableSizer::add_f16()` and
  `TableWriter::set_f16()` write an `f32` so, and
  `TableReader::get_f16()` reads one. `set_f16_array()` and
  `add_f16_array()` write arrays of `F16`s as their bits, aligned to 2, and
  `TableReader::get_f16_array()` reads them in place as an
  `ArrayView<F16>`. `F16::f32_from_le_bytes()` and `f32_to_le_bytes()`
  convert the bytes of structs' float16s for the code that tafla-gen
  generates. The builder records an array of `F16`s as the `u16`s of their
  bits, so its writing of other fields is unchanged.

### Changed

- The minimum Rust version for `tafla` rises from 1.88 to 1.101.
- `Vector::iter()`, `iter_in_place()` and their iterators' `next()` methods
  can be inlined into another crate. So can `StringVector::iter()` and
  `into_iter()` for both vectors, by value and by reference. At Cargo's
  release defaults, summing the benchmarks' 100 nested tables through
  tafla-gen's view took 159 ns instead of 270 ns on an Apple M2 Pro.
- `TableReader::version()` can be inlined into generated code, where the
  layout fixes the position and width of the version slot.
- `TableSizer::byte_length()` can be inlined into generated code, where
  the layout fixes the limit on the table's length. The sizer saturates
  only the running total when adding a string. The writer skips copying
  a string after an earlier error. Together these changes made the
  benchmarks' generated string writer smaller and faster on an Apple M2 Pro.
- `TableWriter`'s record of a write that differs from what was sized can
  be inlined into another crate. Without link-time optimization, the
  compiler had to assume that the call changed the writer, and generated
  `serialize()` functions of tables with fixed fields had up to twice the
  instructions. They now take 0.70 to 0.90 of the time in such a build.
  A build with link-time optimization, as the benchmarks', is unchanged.
- The README's Performance section names the release profile that its
  figures are of, `lto = true` with `codegen-units = 1`, and what Cargo's
  default profile costs: in one comparison, the code that tafla-gen generates
  took 88 ns to write the benchmarks' document of 100 rows rather than 42 ns.
- `TableWriter::set_structs()` fills each struct's bytes in place,
  avoiding iterator calls that could remain in the inner loop.
- Scalar reads check the exact byte range of the value. Positions
  whose end would overflow still return `DecodeError::OutOfRange`.
- A layout holds its table's version, `TableLayout::DEFAULT.with_version(1)`,
  rather than only whether the header has a slot for one, and `versioned()`
  is gone. `TableBuilder::new()`, `TableSizer::new()` and
  `TableWriter::table_bytes()` take a layout with or without a version and
  write the one it has, in place of `TableBuilder::versioned()`,
  `TableSizer::versioned()` and `TableWriter::versioned_table_bytes()`. They
  return `BuildError::VersionTooLarge` for a version that doesn't fit the
  layout's offset type, as before. The layout's type parameter still says
  whether it has a version, so `TableLayout::version()` and
  `TableReader::version()` exist only where there is one, and readers read
  tables of any version, as before. A reader keeps what it reads with, not
  the layout, so `TableReader::is_sized()` and `offset_type()` replace its
  `layout()`.
- The project is named tafla rather than buffy.
- The type that reads a table is `TableReader` rather than `ByteBuffer`.
- A layout's offset width is its offset type, `uint8`, `uint16` or `uint32`,
  in the API and its errors.
- `TableReader` reads a vector item in place within its message, as the format
  now specifies, including an item whose offsets point past its end.
- `TableWriter::set_structs()` takes each struct by reference, so it needn't
  be `Copy`.
- `TableReader::get_str()` checks whether a string is ASCII, a word at a time
  at any address, before it checks its UTF-8 with `str::from_utf8()`, which
  checks a string's bytes one at a time but for whole pairs of aligned words.
  The benchmarks' record, whose 16-byte name isn't aligned, read in 6.3 ns
  rather than 11.8 ns, and a 1 KiB ASCII string in 11 ns rather than 26 ns.
  A string that's ASCII until near its end is checked twice, up to the first
  other character: 1 KiB of it took 37 ns rather than 29 ns. Its values and
  errors are unchanged.
- `TableReader::get_str()`, `StringVector::get()` and `to_vec()` check a
  string that isn't ASCII with a UTF-8 validator of their own on aarch64
  and x86-64, rather than with `str::from_utf8()`: from 16 bytes, with
  NEON on aarch64 and SSSE3 on x86-64 where the CPU has it, Keiser and
  Lemire's lookups, 16 bytes at a time, which skip chunks of 64 bytes of
  ASCII, and shorter strings a character at a time, with a table of the
  bytes that start characters. Every string on other targets is still
  checked with `str::from_utf8()`. On an M2 Pro, tables of 16 strings that
  aren't ASCII, of 18 to 1,026 bytes, were read in 0.16 to 0.73 of the
  time, of 6 to 15 bytes in 0.81 to 0.94, a list of 10,000 strings of 8
  characters of 3 bytes with `to_vec()` in 0.22, and strings of 256 and
  1,024 bytes of ASCII with one character of 2 bytes in 0.64 to 0.82.
  ASCII and the benchmarks' record took as long as before, and strings of
  3 bytes 1.03 to 1.06 times as long. Its values and errors are unchanged:
  a string that it rejects is read again by `str::from_utf8()`, for its
  error.
- `TableReader::get_str()` is inlined into its callers. With several of
  them, as a schema's generated getters are, LLVM called it out of line,
  which `#[inline]` didn't change. tafla-gen's record was read in 4.9 ns
  rather than 6.7 ns, and its document of 100 rows in 15.3 ns rather than
  16.5 ns. A table of 16 strings of 8 ASCII characters was read in 51 ns
  rather than 76 ns. Its values and errors are unchanged.
- `TableReader::root_offset()` and `field_offset()`, and the reads of
  lengths and offsets that they and the getters share, are inlined into
  their callers. With several of them, as in a reader written by hand, LLVM
  called them out of line, which `#[inline]` didn't change, and each read
  the layout from memory and branched on its offset size. The comparison
  suite's versioned document of 100 rows, read with `TableReader` by hand,
  was read in 12.7 ns rather than 27.1 ns, its record in 5.4 ns rather than
  6.8 ns, and the last table of its vector in 6.3 ns rather than 7.9 ns.
  tafla-gen's code, whose reads were already inlined, is unchanged. Their
  values and errors are unchanged.
- `ArrayView::to_cow()` is inlined into its callers, and only its copy of
  elements that aren't in place is called out of line. LLVM called the whole
  of it out of line, with the copy. tafla-gen's document of 100 rows was read
  in 12.5 ns rather than 15.3 ns, and with `TableReader` by hand in 10.3 ns
  rather than 12.9 ns. Its values are unchanged.
- `ArrayView::to_vec()`, and `to_cow()` for elements that aren't in place,
  copy the elements from the slice of their bytes, whose iterator has an
  exact length, rather than collecting them from `Iter`, which pushed them
  one at a time and checked the capacity for each. The copy is one
  allocation and a `memcpy` on a little-endian host, at any alignment, and
  one loop of byte swaps on a big-endian host. Measured locally, with the
  benchmarks' documents read from bytes at an odd address, so that their
  columns are copied, tafla's and tafla-gen's reads took 78 ns rather than
  181 ns for 100 rows, and 16.6 µs rather than 110 µs for 100,000 rows.
  Aligned arrays are still read in place, and the values are unchanged.
- `Vector::get_in_place()` is inlined into its callers. With two of them,
  LLVM called it out of line, which `#[inline]` didn't change. tafla-gen's
  view read the last of a vector's 100 tables in 3.8 ns rather than 6.5 ns,
  and `TableReader` by hand in 4.0 ns rather than 6.4 ns. Its values and
  errors are unchanged.
- Iterating a `Vector` or a `StringVector` reads each end from the ends that
  `TableReader::get_vector()` checked, rather than checking its slot within
  the bytes again. The ends' values are checked as before. The benchmarks'
  vector of 100 nested tables was summed in 179 ns rather than 212 ns, and
  deserialized in 0.83 of the time, by hand and through tafla-gen's code;
  lists of tables of one string each were deserialized in 0.92 to 0.98 of
  the time, and lists of strings read with `iter()` in 0.83 to 0.98. Their
  values and errors are unchanged.
- `Vector::get()` is inlined into its callers, as `get_in_place()` is.
  Called out of line, it read the vector's offset type from memory and
  branched on its size at every call. The last of a vector's 100 sized
  tables, which `get()` returns as tables of their own, was read with
  `TableReader` by hand in 4.1 ns rather than 6.1 ns. Its values and errors
  are unchanged.
- `StringVector::get()` and `Strings::next()`, which `StringVector::iter()`
  reads with, are inlined into their callers, as `Vector::get()` is. LLVM
  called `get()` out of line from two callers and `next()` from any, which
  `#[inline]` didn't change, and each read the vector's offset type from
  memory and branched on its size at every call. Through tafla-gen's code,
  with two callers of `get()`, the last of 100 strings of 16 characters of
  ASCII was read in 3.8 ns rather than 6.7 ns, of 256 characters in 5.3 ns
  rather than 8.2 ns, and of 8 characters of 3 bytes in 0.84 of the time.
  Reading every string with `iter()` took 0.47 to 0.59 of the time for
  strings of ASCII, and 0.86 for strings of 3-byte characters.
  `StringVector::to_vec()` reads each string out of line, as it does only
  when a check of their run fails, so that its read of a valid run doesn't
  grow. Their values and errors are unchanged.
- `TableReader::get_str()` and `StringVector`'s reads of one string check a
  string shorter than 64 bytes for ASCII where they're inlined, a word at a
  time as the standard library's `is_ascii()` does, and call `is_ascii()`
  for longer ones. LLVM called `is_ascii()` out of line from larger callers,
  such as a read of a record's fields. The benchmarks' record was read in
  5.0 ns rather than 5.6 ns, by hand and through tafla-gen's getters, their
  document of 100 rows in 0.94 to 0.97 of the time, and a table of 16
  strings shorter than 64 bytes, through tafla-gen's getters, in 0.86 to
  0.95. 16 strings of 64 bytes or more took 1.02 to 1.10 times as long
  through tafla-gen's getters, whose read grew by 16 inlined checks, and 16
  empty strings 1.06 times as long by hand. Their values and errors are
  unchanged.
- That check reads the bytes of a string shorter than 64 bytes that don't
  fill a word as words that overlap the others, rather than one at a time:
  up to 16 bytes, its first and last 8 bytes, from 4 bytes, its first and
  last 4, and below that, its first, middle and last bytes. Tables of 16
  ASCII strings of 7, 12, 15 and 31 bytes were read in 0.58 to 0.79 of the
  time, of 16 bytes in 0.88 to 0.94, and of empty strings in 0.82 to 0.97.
  Strings of 8 and 64 bytes and the benchmarks' record were read in as long
  as before, their versioned document by hand in 0.97 of the time, and
  short strings that aren't ASCII, which `str::from_utf8()` checks after it,
  in 1.03 to 1.06 times as long. Each inlined check is larger: tafla-gen's
  read of 16 strings grew from 1,452 to 2,115 instructions on aarch64. Its
  values and errors are unchanged.
- `TableBuilder` makes room to record at least 8 fields when it starts, its
  own and those of the tables that it records in place, rather than only its
  own. Recording a table in place grew a small table's record by a
  reallocation, which took 40 ns more on macOS than room for 8 from the
  start. The benchmarks' document of 100 rows, whose columns are recorded
  in place, was written in 149 ns rather than 188 ns, in 1,680 bytes in 2
  allocations rather than 1,872 bytes in 3. The record was written in the
  same time, in 444 bytes rather than 252.
- `TableBuilder`'s setters record their field inline, with the checks of its
  padding and length, which then fold for the setter's kind of field. LLVM
  called the recording out of line, which took each field through memory and
  matched its kind. The benchmarks' record was written in 69 ns rather than
  84 ns, their document of 100 rows in 129 ns rather than 169 ns, the vector
  of 100 nested tables recorded in place in 3.8 µs rather than 4.7 µs, and
  tables of 16 strings in 0.89 to 0.94 of the time. The array of 100 structs
  and the document of 100,000 rows took as long as before. Its bytes and
  errors are unchanged.
- `TableBuilder` and `TableWriter` pad to an alignment that isn't a constant,
  such as a nested table's, with a mask of its low bits rather than a
  remainder, and `TableBuilder` divides by an offset size that isn't one with
  a shift, as alignments and offset sizes are powers of two. LLVM divided
  for them, with `udiv`. The benchmarks' document of 100 rows was written by
  hand in 116 ns rather than 119 ns, the vector of 100 nested tables in 0.99
  of the time, and the builder suite's padded nestings and vector of 5,000
  tables of a string in 0.97 to 0.99. Its bytes and errors are unchanged.
- `StringVector::to_vec()` checks every end in the strings' run before it
  slices any string, and then slices them without checks into a `Vec` of
  their number. It pushed each string in turn, which kept the `Vec` in
  memory and checked its capacity for each string, since a later one could
  fail. Through tafla-gen's code, lists of 10 to 10,000 strings of 16
  characters of ASCII were read in 0.46 to 0.94 of the time, of 256
  characters in 0.76 to 0.95, and of 8 characters of 3 bytes in 0.95 to
  0.98. Its values and errors are unchanged.
- `TableSizer::writer()` and the `TableWriter` methods that its writes go
  through, `new()`, `start_array()`, `set_vector()` and the arrays'
  setter, are inlined into their callers, and a little-endian host copies
  an array's elements as bytes rather than element by element. Called out of
  line, they kept the writer in memory rather than in registers, and every
  field read the offset type and branched on its size, though the layout is
  a constant of the code that tafla-gen generates. With that code, the
  benchmarks' document of 100 rows was written in 45 ns rather than 67 ns,
  the vector of 100 nested tables in 121 ns rather than 151 ns, the array of
  100 structs in 34 ns rather than 38 ns, tables of 16 strings of up to 16
  bytes in 0.82 to 0.90 of the time, and lists of 10 to 10,000 names in 0.54
  to 0.74. Tables of 16 strings of 256 bytes took 1.23 to 1.25 times as
  long, in builds with functions aligned to 64 and to 128 bytes: the bytes'
  pointer and length stay in memory around each string's call to
  `memcpy()`.
  `TableBuilder`, which writes through a `TableWriter`, wrote the record and
  the document of 100 rows in 0.96 to 0.99 and 0.92 to 0.95 of the time. Its
  bytes and errors are unchanged.
- `TableBuilder`'s strings and structs, and the items of a vector of
  strings, are copied by their ends up to 16 bytes: two loads and two stores
  of 8, 4, 2 or 1 bytes, which overlap, rather than a call to `memcpy()`, as
  C++'s writer does. `TableBuilder` wrote tables of 16 strings of 8 and 16
  bytes in 0.91 and 0.85 of the time, but those of 18 to 256 bytes in 1.03
  to 1.04 times as long, and tafla-gen's code wrote lists of 10 to 10,000
  strings of 16 bytes in 0.48 to 0.64. The string fields of tafla-gen's code
  are copied as before: copied by their ends, each field's copy made its
  tables of 16 strings take 1.11 to 1.44 times as long to write, whatever
  the strings' length. Its bytes and errors are unchanged.
- `TableSizer` checks the table's length once, in `byte_length()` and
  `writer()`, rather than between the root's fields, as Java's and C#'s
  sizers do. A table too long for its offset type returns
  `BuildError::TooLong` naming the root's last field, with the length of all
  its fields, rather than the field that made it too long, with the length
  after it, which `TableBuilder` still returns. An array of 0-byte structs
  returns `BuildError::NotWholeStructs` whether or not the table is too
  long. The message of `TooLong`, which `TableBuilder` returns too, gives
  the table's length at the field, rather than saying that the field makes
  the table that long. Its adders are `const fn`, except `add_str_vector()`,
  which takes strings through `AsRef<str>`, and it is 40 bytes on a 64-bit
  platform, rather than 72, since it keeps only whether an array of 0-byte
  structs was added. tafla-gen's code wrote tables of 16 strings in 0.92 to
  0.97 of the time, and the comparison's other tables in the same time,
  within the measurement's noise.

### Fixed

- `TableBuilder` writes and drops builders nested at any depth. Writing a
  table recurses into each nested table, and dropping a builder into each
  builder that it owns, so a chain of builders nested about 8,000 deep
  overflowed a 2 MiB thread's stack in `to_bytes()` in a release build, and
  about 26,000 deep when it was dropped, which aborts the process. A builder
  that would make more than `TableBuilder::MAX_IN_PLACE_DEPTH`, 256, tables
  one within another, its parent's own included, is now written into its bytes
  when it's set, so writing and dropping recurse into at most 256 tables.
  Tables recorded in place, whose depth is the caller's own recursion, nest at
  most 256 deep, the builder's own table included, as tafla-gen counts tables
  nested in place: `set_table_with()` and `set_vector_with()` return the new
  `BuildError::TooDeep` for one deeper, before its fill runs, and leave the
  builder as it was. An empty vector recorded in place nests no table, and is
  recorded at any level. A builder is written into its bytes only once the
  table is known to take it, so a setter that rejects it as `TooManyFields` or
  `TooLong` allocates nothing for it. A builder set in the deepest table
  recorded in place is written into its bytes while every fill around it runs:
  the 512 tables then on the stack took 1,168 KiB in a debug build, within a
  2 MiB thread, where 512 levels in place and a builder 512 deep overflowed
  it. Each builder keeps its depth in its padding, so it's 48 bytes as before,
  and `InPlaceTable` its level, and only the setters of nested tables check
  them. The suite of nested builders, before its removal, timed its chains and
  trees, with a limit of 512, at 1.00–1.04 times as long, beside an A/A pair
  of 0.98–1.03. A chain of builders with a string of 100 bytes in each, which
  is now written into its bytes every 256 tables, takes 2.0 to 2.2 times as
  long 16,000 deep, and 1.05 to 1.14 times 400 to 1,000 deep.
- `TableBuilder::set_str_vector()` and `TableBuilder::set_vector()` reject
  strings or items whose bytes sum past `u64::MAX`, such as strings that
  share their bytes, with `BuildError::TooLong`, and leave the builder as it
  was, as `TableSizer` rejects them. The table's length wrapped: a release
  build accepted the vector and then failed to write the table, and a debug
  build panicked.
- `TableSizer` accepts a struct of 0 bytes and rejects an array of 0-byte
  structs, as the builders and writers do.

[Unreleased]: https://github.com/snovader/tafla/commits/main/rust/core
