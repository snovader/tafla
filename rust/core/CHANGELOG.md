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

- The runtime, which writes and reads tables in the format that
  [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) describes:
  tables of scalars, strings, typed arrays, nested tables, vectors of tables,
  structs and arrays of structs, with a layout that sets the header and the
  offset type (`uint8`, `uint16` or `uint32`). `TableBuilder` and
  `TableWriter` write tables, and `TableReader` reads them.
- Bounds-checked reads, which fail on malformed input with `DecodeError`.
- The runtime reads and rebuilds the golden tables of tafla's conformance
  suite byte for byte, as every implementation of the format does.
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

### Changed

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
- `Vector::get_in_place()` is inlined into its callers. With two of them,
  LLVM called it out of line, which `#[inline]` didn't change. tafla-gen's
  view read the last of a vector's 100 tables in 3.8 ns rather than 6.5 ns,
  and `TableReader` by hand in 4.0 ns rather than 6.4 ns. Its values and
  errors are unchanged.
- `Vector::get()` is inlined into its callers, as `get_in_place()` is.
  Called out of line, it read the vector's offset type from memory and
  branched on its size at every call. The last of a vector's 100 sized
  tables, which `get()` returns as tables of their own, was read with
  `TableReader` by hand in 4.1 ns rather than 6.1 ns. Its values and errors
  are unchanged.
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
- `TableBuilder` copies each field into one buffer when it's set, with its
  offset, rather than recording the field and writing every field through
  a `TableWriter` in `to_bytes()`. The buffer then holds the table:
  `finish()` lends it, `into_bytes()` returns the buffer itself, and
  `to_bytes()` still returns a copy of its exact length. `with_buffer()`
  starts a builder in the caller's `Vec`, keeping the room that it has,
  and `reset()` starts the next table in the same buffer, so a loop that
  writes many tables allocates once. `set_table_with_alignment()` writes a
  table in place padded before its fields are set, for the alignment that
  they need, rather than moving it once they're set, as
  `set_table_with()` does. Since the builder borrows nothing, `TableBuilder` has no lifetime
  parameter, and `InPlaceTable` has only its builder's; the setters take
  the same values as before, and a value can change once it's set. The
  bytes and errors are unchanged, and a setter that fails still leaves the
  builder as it was. The buffer starts with room for 64 bytes a field
  beyond the header, up to 64 KiB more and at least 256 bytes, and grows
  fourfold below 64 KiB and twofold above. A builder is 96 bytes rather
  than 48, with the builders that it keeps, as the next entry says. On an Apple M2 Pro, against the builder that recorded its fields
  with their recording inlined, with each table taken with `into_bytes()`,
  the benchmarks' record took 36 ns rather than 68 ns, in one allocation
  rather than two; the vector of 100 nested tables, written in place,
  1.22 µs rather than 3.83 µs; tables of 16 strings of up to 256 bytes 0.29
  to 0.69 times as long; tables of 32 strings and arrays of 64 to 192 bytes
  0.63 and 0.68 times; and the vector from a builder per table 6.3 µs
  rather than 7.3 µs. Into the buffer of a builder reused with `reset()`,
  and lent with `finish()`, every table but those nested in place many
  deep took 0.24 to 0.82 times as long. Some tables take longer from a new
  builder, whose buffer grows for them: the document of 100 rows took
  179 ns rather than 130 ns, an array of 100 structs 1.10 times as long,
  tables of 5 to 33 columns of 100 `float64` 1.09 to 1.24 times, and 16
  strings of 1,024 bytes 1.12 times; and the document of 100,000 rows took
  1.04 times as long in the fastest of its rounds and 1.40 times in the
  median one, but as long into a buffer with room for it. A table nested in
  place that's padded is moved by its padding once its fields are set, and
  again with each padded table in place that holds it: tables nested in
  place 10, 100 and 1,000 deep, each padded, took 2.1, 11 and 30 times as
  long, and a document of 100,000 rows whose columns are padded 2.6 times.
- An owned `TableBuilder` nested with `set_table()` or `set_vector()`, of a
  table of 256 bytes or more, is kept by its parent rather than copied into
  the parent's buffer, and its table written once, with those that it kept
  in turn, into the outermost builder's buffer when that builder's table
  is finished, by `finish()`, `into_bytes()` or `to_bytes()`. A chain of
  builders, each moved into the next, is so written in linear time rather
  than quadratic: 2,000 builders of a 100-byte string took 148 µs rather
  than 5.15 ms, and 1.12 times as long as with the builder that recorded
  its fields, and allocated 1.1 MB rather than 225 MB for a table of
  224 KB, holding 1.0 MB at once rather than 0.45 MB. A borrowed builder,
  and bytes, are still copied, so a chain of borrowed builders still takes
  quadratic time; move builders in, or nest tables in place, to nest
  deeply. A shorter table is copied too, which costs less than keeping it.
  A builder is 96 bytes rather than 64, which made vectors of 100,000
  builders of one to four `uint32` 1.25 times as long to write, trees of
  builders 1.08 to 1.13 times, and vectors of builders of 300 bytes 1.06
  to 1.11 times. The bytes and errors are unchanged.

### Fixed

- `TableSizer` accepts a struct of 0 bytes and rejects an array of 0-byte
  structs, as the builders and writers do.

[Unreleased]: https://github.com/snovader/tafla/commits/main/rust/core
