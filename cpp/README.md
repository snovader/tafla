# tafla for C++

A header-only runtime of C++23 in `include/tafla/`, which depends only on the
standard library, and its tests, fuzz targets and benchmarks. `TableBuilder`
writes a table at its exact size, copying arrays in bulk, and `TableReader`
reads fields back by offset, with strings and aligned arrays as views of the
bytes. Every read checks that it stays within the bytes it was given, and
throws a `tafla::DecodeError` otherwise.

Use a C++23 standard library with range constructors for containers
(`__cpp_lib_containers_ranges >= 202202L`). These are available in
[libstdc++ 15.1](https://gcc.gnu.org/onlinedocs/libstdc++/manual/status.html)
and [libc++ 17](https://libcxx.llvm.org/Status/Cxx23.html) and later.

```cpp
#include <tafla/tafla.hpp>

// A format's header, shared by its writer and its readers
constexpr std::uint32_t format_version = 1;
constexpr auto layout = tafla::TableLayout().sized().with_version(format_version);

tafla::TableBuilder series(2, tafla::TableLayout());
series.set_uint32_array(timestamps);  // a std::span, which the builder views
series.set_float32_array(std::move(values));  // a std::vector, which it owns

tafla::TableBuilder builder(4, layout);
builder.set_float64(59.3293);
builder.set_string("Europe/Stockholm");
builder.set_table(std::move(series));  // written straight into the table
builder.set_string_vector({"sensor", "outdoor"});  // a std::vector<std::string>, which it owns
const tafla::Bytes bytes = builder.to_bytes();

const tafla::TableReader reader(bytes, layout);
if (reader.version() != format_version) {
    throw tafla::DecodeError::unsupported_version(reader.version(), format_version);
}

const double latitude = reader.get_float64(reader.root_offset(0));
const std::string_view time_zone = reader.get_string(reader.root_offset(1));
const auto table = reader.root_offset(2);
const tafla::ArrayView<float> read = reader.get_float32_array(reader.field_offset(table, 1));
const tafla::StringVector tags = reader.get_string_vector(reader.root_offset(3));
const std::string_view last_tag = tags.get(tags.size() - 1);  // from its ends alone
```

The names are the other runtimes' in C++'s case: table, field, layout, offset
type, offset size, vector, builder and decode error.

| Header                 | Holds                                                                         |
| ---------------------- | ----------------------------------------------------------------------------- |
| `tafla/tafla.hpp`      | Everything below                                                              |
| `generated.hpp`        | Everything below but `table_builder.hpp`, which tafla-gen's code includes     |
| `layout.hpp`           | `OffsetType`, `Alignment` and `TableLayout<Versioned>`                        |
| `errors.hpp`           | `Error`, and `DecodeError` and `BuildError`, which derive from it             |
| `table_reader.hpp`      | `TableReader<Versioned>`, which reads a table                                  |
| `array_view.hpp`       | `ArrayView<T>`, a random-access range of an array's elements                  |
| `bools.hpp`            | `Bools`, the bools that `TableReader::get_bool_array()` reads                 |
| `float16.hpp`          | `Float16`, a float16's bits, which convert from and to `float`                |
| `vector.hpp`           | `Vector`, a vector of tables, and its ranges of items                         |
| `table_builder.hpp`    | `TableBuilder` and `NestedTable`, which write a table field by field          |
| `table_writer.hpp`     | `TableSizer` and `TableWriter`, which the generated code writes tables with   |
| `table_length.hpp`     | The arithmetic that `TableBuilder` and `TableSizer` count a table's length in |
| `bytes.hpp`            | `Bytes`, the bytes of a written table                                         |
| `structs.hpp`          | The `Struct` concept and `StructArray<T>`, a view of an array of structs      |
| `table_vector.hpp`     | `TableVector<T, ItemOffsetSize>`, a view of a vector of the tables `T` reads  |
| `string_vector.hpp`    | `StringVector`, a view of a vector of strings                                 |
| `element.hpp`          | The `Element` concept, and `load_le()` and `store_le()` of records' scalars   |

The code that tafla-gen generates includes `tafla/generated.hpp`, which
leaves `TableBuilder` out, so that a translation unit that only writes and
reads generated messages doesn't compile it. A translation unit that builds
tables with `TableBuilder` as well includes `<tafla/tafla.hpp>` or
`<tafla/table_builder.hpp>` itself, rather than relying on a generated
header to bring it, and may include either before or after the generated
header. tafla-gen's `--runtime tafla/tafla.hpp` generates code that
includes the whole runtime instead.

## Design

- **Errors are exceptions.** A read throws a `DecodeError` and a setter or
  `to_bytes()` a `BuildError`, which leave a builder as it was. A read that
  succeeds costs nothing for them, and its code is a load after one or two
  compares, where a `std::expected` would carry its error out of every
  getter. A read that fails takes about 4.5 µs on macOS, almost all of it
  unwinding, so arbitrary bytes read as decode errors at about 200,000 a
  second a core. `kind()` and the accessors of each error describe what
  failed, as the other runtimes' errors do.
- **`TableLayout<true>` is a versioned layout**, as Rust's `TableLayout<true>`
  is, so that the layout's `version()` and `TableReader::version()` compile
  only where the header has one, and a layout without a version takes no
  bytes for one. A layout is a `constexpr` value, and a `TableReader` made
  with a constant layout reads its offsets without branching on their type.
- **Views borrow, and owners own.** A getter returns a `std::string_view`, an
  `ArrayView`, a `std::span` of bytes, a `Vector` or a `StringVector` of the
  bytes it was given, which must outlive them. A setter that takes a
  `std::span` or a `std::string_view` views it until `to_bytes()`, and one
  that takes a `std::vector`, a `std::string`, `Bytes` or a builder by rvalue
  owns it: `set_string_vector()` views a span of `std::string_view`s and the
  strings that they view, or owns a `std::vector<std::string>`. A
  temporary that a setter can't own, such as a `std::array` returned by
  value, doesn't compile, rather than leaving the builder a view of it. A
  builder nested by `const` reference is recorded when it's set: the parent
  shares what it owns, or writes it at once, so that it may then change or be
  destroyed, and only what it borrows must outlive the parent's
  `to_bytes()`.
- **A nested table can have its own offset type.** A table writes its
  fields' offsets, and the count and ends of its vectors, in its own offset
  type, and a table nested in it, as a field or a vector's item, may have
  another, as `SPEC.md`'s "Reading nested tables" describes. A nested
  `TableBuilder` of any offset type without a header is written straight
  into its parent, and `TableSizer` and `TableWriter` start such a table
  with `start_table(fields, offset_type)`, whose `end_table()` goes on in
  the parent's offset type, and in the sizer checks that the table's own
  offset type addresses it. They return a parent of another type than
  `start_table(fields)` does, so that tables of their parent's offset type
  neither carry nor restore one. A reader reads a nested table of its
  parent's offset type in place, and one of another within its own bytes: a
  field from the bytes that `TableReader::get_table()` returns, which end
  where its parent's do, and a vector's item from its start to its end, as
  `Vector::get()` returns it. `TableVector<T, ItemOffsetSize>` takes the
  offset size of its items, and compares it with that of the table that
  holds the vector: `TableVector<Page, 1>` reads a page of `uint8` offsets
  in place in a table of `uint8` offsets, and only up to its end in a table
  of `uint16` offsets. `TableVector<Item>` defaults to `tafla::kItemsInPlace`.
  It skips the comparison, so use it only when the items always have
  their parent's offset type.
- **A vector's items can be aligned.** The items of a vector of tables
  follow one another, so that an item's arrays are aligned in the message's
  bytes only by chance, and a reader copies the others. A vector of aligned
  items pads each item to start at a multiple of an alignment from the start
  of the table that holds the vector, as `SPEC.md`'s "Alignment of nested
  tables" describes, so that every array of every item is read in place. The
  padding before an item lies within the end of the item before it, the last
  item has none after it, and a vector of no items has none.
  `TableBuilder::set_vector(items, alignment)` writes one from nested
  tables, and gives the builder at least that alignment, so that a table
  that nests it pads it too. `TableWriter::set_vector(index, count,
  alignment)` and `set_item_end(vector, item, alignment)` are overloads of
  the calls that write an unaligned vector, which they leave as they were,
  and a `TableSizer` counts the padding with `add_item_padding(alignment)`
  before each item's `start_table()`, after `add_vector(count)`. That
  rather than `add_table(alignment)`, which counts a field of the root for
  the index that `BuildError::too_long` names, and an item isn't one.
  tafla-gen writes these calls for a vector that a schema declares
  `(aligned)`. A reader needs none: the items' ends hold the padding, and
  `Vector::get()` returns an item by them. An item of another offset type
  than the table that holds the vector is read up to its end, which for
  every item but the last includes the padding after it, bytes that no
  offset of the item points to.
- **Nested tables can be recorded in place.** `set_table(fields, fill)` and
  `set_vector(count, fields, fill)` record a nested table, or each item of a
  vector, straight among the builder's fields, through the
  `TableBuilder::Item` that `fill` sets the fields on, rather than from a
  builder of its own. They write the bytes that nested builders write, and
  leave the builder as it was if `fill` throws or leaves fields unset. The
  benchmarks' vector of 100 nested tables takes about 2.3 µs so, against
  3.0 µs through FlatBuffers, and took 6.9 µs from a builder per item on
  2026-11-13. A table nested from a builder or bytes, with
  `set_table(table)` and `set_vector(items)`, is still what a table built
  elsewhere, or reused, needs.
- **Absent fields.** `TableBuilder::set_absent()`, and `Item`'s, set the
  next field as absent, and `TableWriter::set_absent(index)` writes field
  `index` so: the offset 0 and no value, which a `TableSizer` adds nothing
  for, as `SPEC.md`'s absent fields describe. A reader compares the field's
  offset, from `root_offset()`, with 0, or one from `field_offset()` with the
  nested table's position, before it reads the field, as tafla-gen's code of
  an optional field does, whose getter returns `std::nullopt`, or a scalar's
  default. Only a format whose readers make that check can leave a field
  out: a reader of a required field reads the bytes at position 0 as its
  value. A reader of a range of versions, such as tafla-gen's of a message
  with a `since` attribute, throws `DecodeError::unsupported_version(version,
  first, supported)` for a version outside it, whose `first_supported()` is
  the first.
- **`Bytes` aren't zeroed.** A writer allocates a table's bytes at its exact
  length, uninitialized, and writes each byte once, which a `std::vector`
  would zero first. `Bytes` convert to a `std::span`, and `to_vector()` copies
  them.
- **Writing into reused bytes.** `TableSizer::writer(bytes)` and a generated
  message's `serialize_into(bytes)` write the table into the start of a
  `std::span<std::uint8_t>` that the caller owns, rather than into new
  `Bytes`, and return its length, as Java's `serializeInto()` does. They
  write every byte of the table, padding included, so reused bytes needn't be
  zeroed, and throw `std::invalid_argument` for bytes shorter than the table
  before writing any of them. A writer's `finish()` and `finish_into()` each
  throw `std::logic_error` for a writer of the other kind of bytes. In the
  comparison suite's workloads, with the fields built as its tafla-gen codec
  builds them, writing into reused bytes took 5.9 ns for the record against
  23.5 ns into new bytes, 28 ns for the document of 100 rows against 45 ns,
  and 61 ns for the array of 100 structs against 79 ns. It saves less where
  the bytes cost little beside the rest: 5% for the vector of 100 nested
  tables, whose codec allocated the items' fields, and nothing for the
  document of 1.2 MB, which copying its columns takes most of: the
  comparison's write of it into reused bytes takes about 19 µs, against 16
  to 19 µs into new bytes. A `serialize()` compiles to the same code as
  before.
- **Arrays of bools are bytes, read into `Bools`.** An array of bools is a
  `uint8` array of 1 for true and 0 for false, which a reader reads as true
  wherever a byte isn't 0. A byte other than 0 or 1 isn't a `bool`, so no
  reader views the bytes as bools: `ArrayView<bool>` doesn't compile,
  `get_uint8_array()` and a generated getter return the bytes in place, and
  `TableReader::get_bool_array()` and `Bools::from_bytes()` read them into
  `Bools`, a `bool` each, one after another, which own them. They convert to
  the `std::span<const bool>` that `TableWriter::set_bool_array()` and
  `TableBuilder::set_bool_array()` take, and the builder owns `Bools` given
  as an rvalue, as it owns a `std::vector`. A `std::vector<bool>` packs its
  bools into bits instead, which no span views, and filling one from 1,000
  bytes took 2.0 µs, where `Bools` took 38 ns. The writers copy a span of
  bools as its bytes, since a `bool` is the byte 0 or 1, as a `static_assert`
  in `table_writer.hpp` checks: a loop that wrote 1 or 0 for each took 19 ns
  for 1,000 bools with GCC 16, where the copy took 12 ns, and 4.9 ns for 100
  with Apple Clang 21, where it took 2.3 ns.
- **A float16 is a `float` as a scalar, and a `Float16` in an array.**
  C++23's `std::float16_t` is optional. `Float16` holds the bits and
  converts them with integer arithmetic, alike on every host and in
  constant expressions. As SPEC.md describes, `Float16(value)` rounds a
  `float` to the nearest float16, ties to even, to infinity from 65,520,
  and a NaN to `0x7e00` or `0xfe00`. The tests check every conversion in
  the conformance suite. The conversion matched arm64's for every float
  except NaNs, whose payload's top bits the hardware keeps.
  A `Float16` widens to a `float`
  exactly and implicitly, as a `std::float16_t` does. The scalars' setters,
  such as `set_float16()`, take a `float`, and `get_float16()` returns one,
  as the generated code's float16 fields do. Arrays are read in place as an
  `ArrayView<Float16>`. Both writers copy the bits of `Float16`s, including
  NaN payloads. Given `float`s, `TableWriter` rounds them as it writes them,
  and `TableBuilder` rounds them into a vector of its own, so the input may
  be a temporary. The generated code's fields structs take a
  `std::span<const Float16>`.

  GCC and Clang can vectorize the integer shifts and additions that round
  an array. On arm64 with NEON, both writers use them from eight floats.
  On x86-64 they round blocks of 16 floats with AVX2. `TableWriter` starts
  at one block and `TableBuilder` at two, to cover the cost of initializing
  its vector. A generic x86-64 build checks for AVX2 at run time, once per
  eligible array. A build targeting AVX2 already, such as with `-mavx2`,
  skips the check.
  On x86-64 without AVX2, when optimizing for size, or when the writer's
  input and output overlap, each float goes through `Float16(value)`, as
  do short arrays and the floats left after the last block. All produce
  the same bytes.
- **`ArrayView::as_span()`** returns a `std::span<const T>` of the elements
  where they're aligned on a little-endian host, as `TableBuilder` aligns
  them within an aligned table. It deliberately reads the table's bytes as
  `T`, as FlatBuffers reads its vectors, relying on C++20's implicit creation
  of objects in the bytes' storage. Its `operator[]`, iterators and
  `to_vector()` read any array, at any alignment, in any byte order, with
  `std::memcpy`.
- **Big-endian hosts** read and write each element with a byte swap. Defining
  `TAFLA_FORCE_BYTE_SWAP`, or configuring with `-DTAFLA_FORCE_BYTE_SWAP=ON`,
  makes a little-endian host take that path, with the same values, so that
  the tests cover it anywhere. CI also runs the tests on s390x under QEMU.
  Every translation unit of a program must define it alike, or none: the
  inline functions that test it would differ otherwise, against the
  one-definition rule.
- **32-bit x86 may quiet signalling NaNs.** Its ABI returns floats and
  doubles on the x87 stack, whose loads quiet a signalling NaN, so a float
  that a getter or `ArrayView::operator[]` returns there may come back
  quieted, depending on the compiler's code. The bytes themselves, and
  `as_span()`'s views of them, keep every bit, and the tests accept either.
- **`TableWriter` checks its calls**, as Rust's does: it never writes past the
  table's length, whatever it's given, and `finish()` throws the `BuildError`
  of fields other than those its `TableSizer` counted, of an index past a
  table's fields, or of an item past its vector's count. It's
  `BasicTableWriter<true>`. `TableBuilder`, whose setters check each field
  as they record it, writes through a `BasicTableWriter<false>`, which skips
  those checks of room, indexes and items, and whose `finish()` still checks
  the length that it wrote. So does tafla-gen's code of a fields struct, from
  `TableSizer::unchecked_writer()`, since it writes the strings, spans and
  nested fields that it sized, without running any of the caller's code
  between. A generic fields struct, which converts its items with the
  caller's code again as it writes them, writes through a `TableWriter`.
  A field that the unchecked writer is given longer than the one sized
  writes past the bytes, so a fields struct mustn't change while it's
  written, as by another thread.
- **Reads and writes inline.** `TableReader`'s, `Vector`'s, `TableSizer`'s and
  `TableWriter`'s functions are `TAFLA_ALWAYS_INLINE`, and their failures
  are values or static functions, so that no call takes a reader's or
  writer's address: a function that did kept the writer of a generated
  `serialize()` in memory rather than in registers, and read its offset type
  from memory rather than folding the constant layout's. So are
  `TableVector`'s `get()` and iterators, so that a generated getter's view
  reads an item with the offset type of the constant layout that read the
  vector: Apple Clang called `get()` out of line otherwise, which branched
  on the offset type, and reading the last of the comparison's 100 nested
  tables took 4.35 ns rather than 3.23 ns. So are the generated getters:
  Apple Clang called the record's and the document's `name()` out of line
  otherwise, which kept their reader in memory, and reading the record took
  6.65 ns rather than 6.25 ns. A generated getter of a nested table reads it
  through `TableReader::get_table()`, which throws if the table's offset leads
  past the bytes. Returning a reader of no bytes instead put a choice on the
  load of each of the nested table's fields, and summing the comparison's
  100 nested tables took 0.258 µs rather than 0.229 µs. The generated code
  inlines the writers of the tables nested in a message while they're short,
  at most 64 fields with those they inline in turn, so that its code grows
  linearly with the schema rather than doubling with each level of tables
  nested in pairs, and never those of tables that hold themselves through
  vectors, whose writers call themselves.
  `TableBuilder`'s setters inline their check of the field and its record,
  with their errors thrown from cold functions, which made the builder
  write the record 12% faster and the vector of 100 nested tables 7% faster
  than calls did. Its `to_bytes()` walks the tables nested in place with a
  stack of its own, rather than a function that calls itself, so that its
  writer stays in registers too, and a writer zeroes up to 16 bytes, such as
  a nested table's offsets, with stores rather than a call to `memset()`.
  Together they made `to_bytes()` of the vector of 100 nested tables 28%
  faster, 1.45 µs against 2.02 µs, and building and writing it 13% faster.
  Writing through a `BasicTableWriter<false>` then made `to_bytes()` of that
  vector a further 13% faster, 1.27 µs against 1.45 µs, with half the
  machine code.
  A builder records each field in one 8-byte word or two: a scalar of up to
  4 bytes, an absent field, and the head of a table recorded in place or of
  a vector in one, and 8-byte scalars and fields of bytes, with their bits
  or their address, in two. It holds 16 words within itself, 128 bytes, as
  many as its four records of 32 bytes took when every field took one, and
  the others in an array that it allocates, to which a field of two words
  is appended with one check of the room for both. A builder of more than
  16 fields reserves two words for each, of up to 256 fields, so that a
  table of 100 strings allocates the array once. Against records of 32
  bytes, the builder shapes that `tafla_builders` timed took 0.45 to 0.98
  times as long, a table of 20,000 uint32s 0.70, and arrays of 1,000
  float64s as long; the comparison's document of 100 rows and vector of
  100 nested tables took 0.70 and 0.78.
- **A chain of moved builders reuses the larger builder's storage.**
  When the parent's array would grow, `set_table()` can take a moved
  child's array. The child must have no header and hold more words than
  both the parent and the 16 held inline. A flat table uses at most three
  words per field, for an array of structs, so only a child above that
  count gets room for more parents. The parent puts its fields and the
  child's head before the child's fields and keeps the larger list of
  owned values. On growth it leaves room at both ends for fields on
  either side of the child. The fields still form one sequence, which
  `to_bytes()` writes as before.
  On an Apple M2 Pro, building and writing the [chain of 2,000 moved
  builders](benchmarks/README.md#chain-of-moved-builders) with a 100-byte
  string view at each level took 65.3 µs, down from 807 µs. It requested
  574 KB in 28 allocations, down from 48.4 MB in 2,009. Both totals
  include the 224 KB of output.
- **Strings are checked for ASCII in words OR-ed together, and then from
  their first byte that isn't.** A read checks that a string is UTF-8, and
  most strings are ASCII, so `valid_utf8()` ORs a string's 8-byte words
  together from the first byte and tests their high bits once: its first
  word and its last, which overlap, for 8 to 16 bytes, its first two and its
  last two for 17 to 32, and blocks of four words for a longer string, the
  last of which overlaps the one before it. A string shorter than 8 bytes is
  checked by two halves of a word, which overlap, or by its first, middle
  and last bytes. Reading the comparison's record, whose name is 16 bytes of
  ASCII, took 3.0 ns rather than 6.2 ns, and its document of 100 rows 7.1 ns
  rather than 9.9 ns, once words were checked from the first byte rather
  than the second, and with a last word rather than single bytes at the end.
  Testing them once rather than a word at a time then took the record to
  2.7 ns and the document to 6.7 to 6.9 ns, and, timed alone, ASCII strings
  of 9 to 40 bytes to 0.7 to 1.5 ns rather than 1.1 to 2.4 ns. Where the
  test fails, the high bits of the words that it OR-ed, taken in turn,
  locate the first byte that isn't ASCII, from which `valid_utf8_from()`
  checks the characters one by one, rather than from the start of the word
  that holds it. Strings of 6 to 40 bytes with ASCII before that byte then
  took as long or up to 55% less time. A string whose first byte isn't
  ASCII, which a branch tests on its own, took up to 0.8 ns longer, such as
  6-byte strings of 2- and 3-byte characters, 14 to 17% longer.
- **Strings of 16 bytes or more that aren't ASCII are checked in blocks of
  16 bytes with NEON or SSSE3**, by John Keiser's and Daniel Lemire's
  algorithm as simdjson implements it, where the target has them: NEON on
  little-endian AArch64, and SSSE3 where the compiler targets it, with
  `-mssse3` or a `-march` that includes it. C++ has no portable way to
  choose an instruction set at run time, so an x86-64 build without either,
  as CMake's default, and every other target, check a character at a time,
  as before. Every translation unit of a program must be compiled for the
  same target, as for `TAFLA_FORCE_BYTE_SWAP`: `valid_utf8()` would differ
  otherwise, against the one-definition rule. The blocks start at the first
  byte that isn't ASCII, or 16 bytes before the end, whichever is first,
  where 8 bytes or more remain from that byte: fewer are checked one by one,
  which took as long as before for the character or two that end a string
  of ASCII, rather than 1.45 times as long for a block. The check is out of
  line, so that the readers that inline `valid_utf8()` don't grow, and with
  Clang it's called with the preserve_most convention: otherwise every
  inlined `get_string()` saved registers for the call in its prologue, and
  reading a string of 16 bytes of ASCII took 1.10 to 1.19 times as long. On
  an Apple M2 Pro, reading the strings benchmark's tables of 16 strings
  then took 0.39 to 0.66 times as long for 18 and 24 bytes of characters
  that aren't all ASCII, 0.21 to 0.32 for 63 to 96 bytes, and 0.16 to 0.20
  for 768 bytes to 1 KiB, and 0.70 to 0.75 for 256 bytes of ASCII after a
  character of 2 bytes. ASCII, empty strings, the comparison's record and
  its document of 100 rows took 0.94 to 1.03 times as long.
- **Short strings and structs are copied by their ends.** A writer copies up
  to 16 bytes as it zeroes them, with two loads and two stores of 8 or 4
  bytes, which overlap, or as the first, middle and last of one to three,
  and longer ones with `memcpy()`. It tests for no bytes first, as before,
  and then for more than 16, as likely with a probability of 0.9: with no
  probability, Apple Clang moved the call out of line, and strings of 17
  bytes and more took 2 to 7% longer, and with `[[likely]]`'s, it moved the
  shorter copies into cold functions, which it called, and empty strings
  took 1.24 to 1.58 times as long. Serializing the strings benchmark's
  tables of 16 strings of 1 to 16 bytes then took 0.50 to 0.91 times as
  long, a builder's tables of strings of 8 bytes 0.85 to 0.94, tables of
  empty strings 1.01 to 1.05, and strings of 17 bytes and more 0.98 to
  1.03.
- **Vector iterators read an item's end when it's dereferenced.** The
  iterators of `Vector::Items`, `TableVector` and `StringVector` keep the
  item's start, read its end when they're dereferenced, and read it again as
  the next item's start when they step. Only an iterator before the end
  steps, so that end exists, and `TableReader::get_vector()` checked that it
  lies within the bytes. When they read the next item's end as they stepped,
  that read needed a test that the next item exists, beside the loop's own:
  Apple Clang's loop over the comparison's vector of 100 nested tables took
  20 instructions an item besides the reads of its fields, rather than 11.
  Summing every item now takes 0.93 to 0.94 times as long, reading the
  vector 0.94 to 0.98, and reading every string of the lists benchmark's
  vectors of tables of one string each 0.90 to 0.96.
- **A vector of strings is checked as one run.** Its strings lie one after
  another, without counts, between the ends that delimit them, and each must
  be valid UTF-8 on its own. `StringVector::get()` finds a string from its
  two ends and checks it alone. `to_vector()` checks the strings' bytes as
  one run, from the end of the ends to the last string's end, and that each
  end within the run doesn't fall on a continuation byte, which, for ends in
  order within the bytes, is what checking each string finds. Otherwise it
  reads each string with `get()`, and throws the error of the first that
  fails.

Structs are the generated code's, or any type that the `Struct` concept
accepts: a `SIZE`, an `ALIGNMENT`, `from_bytes()` and `to_bytes()`. The
writer's `set_struct()` and `set_structs()` write them, and `StructArray`
reads an array of them. `set_structs<T>()` also writes a range of any items
that convert into `T`, converting each as it writes it, with which a
generated `generic::<Name>Fields` writes a view of the caller's items, a view
that `tafla::ViewOf` accepts.

`load_le()` and `store_le()` read and write a record's scalars at fixed
offsets, without bounds, at any alignment, a float16 as a `Float16`. These
calls and a generated struct's `read()`, `from_bytes()` and `to_bytes()` work
in constant expressions. So does `array_to_bytes()` when its vector is
destroyed in the same expression. For example, a `Sample` from
`schemas/shapes.tafla` can be read at compile time.

```cpp
constexpr std::array<std::uint8_t, shapes::Sample::SIZE> bytes{
    0x78, 0x56, 0x34, 0x12, 0, 0, 0, 0x80, 0, 0, 0xc0, 0x3f};
constexpr auto sample = shapes::Sample::read(bytes);
static_assert(sample.key == 0x1234'5678 && sample.b == 1.5F);
static_assert(std::bit_cast<std::uint32_t>(sample.a) == 0x8000'0000U);
```

## Development

CMake 3.25 or later builds the tests in ISO C++23, without GNU's extensions,
which predefine macros such as `linux`. CI tests the compilers that the
runtime supports: GCC and Clang on 64-bit Linux, GCC for 32-bit x86 and for
s390x, and Apple Clang on macOS. Other C++23 compilers, such as MSVC, aren't
tested yet. Run the commands below from this directory. CMake fetches the
tests' dependencies, GoogleTest, RapidCheck and nlohmann/json, at their
pinned versions when it configures the build.

```sh
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DTAFLA_WARNINGS_AS_ERRORS=ON
cmake --build build
ctest --test-dir build --output-on-failure
```

clang-format 23.1.5, with the style in `.clang-format`, formats the sources,
tafla-gen's golden files among them; `pipx run clang-format==23.1.5` runs
that version:

```sh
git ls-files -z '*.hpp' '*.cpp' | xargs -0 clang-format --dry-run --Werror
```

The options of the build:

| Option                           | Does                                                                     |
| -------------------------------- | ------------------------------------------------------------------------ |
| `-DTAFLA_WARNINGS_AS_ERRORS=ON`  | Compiles tafla's own targets with `-Werror`, as CI does                  |
| `-DTAFLA_SANITIZERS=<list>`      | Builds everything with sanitizers, such as `address,undefined`           |
| `-DTAFLA_FORCE_BYTE_SWAP=ON`     | Reads and writes arrays as a big-endian host does                        |
| `-DTAFLA_BUILD_FUZZERS=ON`       | Builds the libFuzzer targets in `fuzz/`                                  |
| `-DTAFLA_BUILD_BENCHMARKS=ON`    | Builds the comparison in `benchmarks/`, as its README describes          |

CI builds the tests with AddressSanitizer and UndefinedBehaviorSanitizer,
on x86-64 and on arm64, with the byte-swapping path, for 32-bit x86, with
`-DCMAKE_CXX_FLAGS=-m32`, on s390x, a big-endian host, under QEMU, and with
SSSE3, with `-DCMAKE_CXX_FLAGS=-mssse3`, with GCC and with the sanitizers, so
that both the check of UTF-8 in blocks and the check of a character at a
time run on x86:

```sh
cmake -S . -B build-sanitized -G Ninja -DCMAKE_BUILD_TYPE=Debug -DTAFLA_SANITIZERS=address,undefined
cmake -S . -B build-swapped -G Ninja -DTAFLA_FORCE_BYTE_SWAP=ON
cmake -S . -B build-ssse3 -G Ninja -DCMAKE_CXX_FLAGS=-mssse3
```

To test the run-time choice of float16 conversion, CI also runs the same
GCC Release binary under QEMU with AVX2 (`max`) and without it (`Nehalem`).
It cross-compiles the test for baseline x86-64 on arm64 and links it
statically, since the x86-64 runner's own libraries can require AVX2.

### Tests

The tests in `tests/` are GoogleTest's, with RapidCheck's properties, which
run 256 cases each under `ctest`. `RC_PARAMS="max_success=10000"` runs more,
and a failure prints the `RC_PARAMS` that reproduces it.

- `conformance_test`: the conformance suite in `conformance/`: valid tables
  read back their values and rebuild byte for byte, also through
  `TableSizer` and `TableWriter`, equivalent tables read their valid case's
  values, and invalid tables fail with a `DecodeError` at their field, of
  the kind and numbers that the suite describes. So do its cases of
  presence in `conformance/presence/`, whose absent fields have the offset
  0, and whose tables lack the fields that a reader of a later revision
  knows. Every float16 setter writes each of the suite's conversions as its
  bytes, each of its reads at the limits of a getter's bytes returns its
  value or error, and builders reject each of its rejections with its
  `BuildError` and build the neighbour beside it.
- `presence_test`: tables generated as the others' are, with fields left out
  at every depth: they read back at any address, the sizer and writer write
  what the builder writes, into new bytes and into given ones, a reader of
  an earlier or a later revision finds the fields that the table lacks, and
  corrupted tables read as values or decode errors.
- `round_trip_test`, `format_test`, `decode_error_test`, `table_builder_test`
  and `table_writer_test`: properties of tables generated from the
  conformance suite's descriptions, by `tests/common/strategy.cpp`, as Rust's
  tests generate them: they read back their values at any address, follow
  the format's rules, read as values or decode errors cut short, overwritten
  or arbitrary, and fail with a `BuildError` where they can't be written.
  In a chain of moved builders, `table_builder_test` compares each parent's
  bytes, length and alignment with those of a parent that nests the
  child's bytes between the same generated fields.
  Examples document the messages of the errors and the limits of `size_t`
  that the suite can't describe.
- `nested_offset_types_test`: tables nested in tables of other offset
  types, narrower and wider, two levels down, among fields of every type:
  they read back their values, and `TableBuilder`, from builders and in
  place, and `TableSizer` with each writer, through
  `start_table(fields, offset_type)`, write the same bytes or fail alike. A
  vector's item of another offset type than its table's, with any of its
  bytes overwritten, reads each field as the same value or the same decode
  error whatever follows it, as `generated_layouts_test` checks of the
  generated code's pages. Examples hold a nested table of exactly the 255 or
  65,535 bytes that its offset type addresses, and fail with one more, also
  where the nested table fits and the table that holds it doesn't.
- `table_reader_test`, `array_view_test`, `bools_test`, `float16_test`,
  `utf8_test`, `layout_test` and `compatibility_test`: every getter at every
  position of arbitrary bytes, views at every alignment, bools read from
  bytes, float16s rounded from any float and widened from every float16,
  UTF-8 at its limits, at every position of strings of any length to 104
  bytes, and across the boundaries of the blocks that NEON and SSSE3 check
  it in, from every start, layouts, and tables that the TypeScript runtime
  wrote.
- `string_vector_test`: vectors of strings read back every string, at once
  and each from its ends alone, take the bytes of a vector of tables whose
  bytes are the strings' UTF-8, are written alike by every writer, and read
  corrupted bytes as reading each string reads them, failing with the error
  of the first string that fails.
- `exception_safety_test`: each allocation of each setter fails in turn,
  through a replaced `operator new`, and leaves its builder as it was, and a
  vector recorded in place whose first item is far longer than the others
  allocates in proportion to the fields that it records, rather than to its
  count of items as long as the first: the test's table of 1.15 MB is
  recorded and written within allocations of 4 times its bytes in all, a
  budget for that table rather than a bound of the builder's. A chain of
  2,000 moved builders, each with an owned string before the nested table
  and a scalar after it, must fit in 8 times its output bytes in all.
  Copying either the fields or the owners at each level exceeds that budget.
- `nesting_test` and `macros_test`: the C++ that tafla-gen generates from the
  tests' own schemas, `nesting.tafla` and `macros.tafla`, into a directory of
  each one's name: tables nested 32 deep, each in three fields, whose code
  compiles in a time linear in their depth, and names that macros take,
  which the test defines before it includes the code. 32 levels are half as
  deep as tables nest, and deep enough that code whose compile time doubled
  with each level would outlast CI.
- `include_test`: the headers' contracts of inclusion. `tafla/generated.hpp`,
  included first, declares the readers and writers without `TableBuilder`
  or `NestedTable`, which a name of the test's own would otherwise make
  ambiguous, and a translation unit that includes generated code and
  `tafla/tafla.hpp`, in either order, writes with `TableBuilder` and reads
  with the generated code. The library `tafla_first_include` compiles each
  header that tafla-gen generated in the repository, the benchmarks' among
  them, as the only include of a translation unit.
- `scripts/check-error-messages.sh`, a script rather than a test: only
  `detail::error_message()` builds text with `std::string`'s operations or
  the standard library's formatting, out of line. Compilers inline the
  concatenation of strings wherever it's written, which once took half of the
  code that tafla-gen's writers and readers add to a program. It compiles the
  headers with GCC, which `CXX=g++-16` names where `g++` is Clang, and lists
  the functions that build text themselves, such as an error whose message
  joins strings with `+`. It doesn't find text that's built without them, as
  with `snprintf()`. A function that returns text to its caller would need an
  exception in the script. CI runs it on Linux.
- `package/`: a project that finds the installed package with
  `find_package(tafla)`, which CI builds after `cmake --install`, and which
  compiles the generated code of `shapes.tafla` against the installed
  `tafla/generated.hpp` alone.
- `tests/generated`: the C++ that tafla-gen generates from the example schemas
  in `schemas/`, in a directory of each schema, and the tests that run it: it
  writes the tables of `conformance/generated` byte for byte, writes every
  table as `TableBuilder` does, reads back what it writes through its getters
  and its views, rejects other versions, and reads corrupted bytes as values
  or decode errors. `presence/` holds the C++ of `presence.tafla`, whose
  optional fields are written as absent, and whose readers read earlier
  versions and revisions with the fields that later ones added missing. They're the generator's golden files, which
  `rust/gen/README.md` describes: rewrite them with the generator rather than
  by hand.

### Fuzzing

`fuzz/` holds libFuzzer's targets, which mirror `rust/fuzz`'s. They need a
Clang with libFuzzer, such as Homebrew's `llvm` or a Linux distribution's,
since Apple's Clang has none. A crash, a sanitizer's report or a failed check
is a finding:

- `fuzz_table_reader` reads the rest of its input with every getter of
  `TableReader` at a position, in an offset type and header, which the input's
  first four bytes choose, and reads every array, struct array, vector and
  vector of strings there. Each read must return the bytes that lie where the
  format puts them, exactly when they lie within the input, and are valid
  UTF-8 for a string, and the decode error otherwise.
  Rust's target reads at every position of every input instead, which ran 6
  inputs a second in C++, where most reads of arbitrary bytes throw.
- `fuzz_conformance` reads its input as every valid case of the conformance
  suite describes it, as the conformance test reads them.

```sh
cmake -S . -B build-fuzz -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo \
    -DCMAKE_CXX_COMPILER=/opt/homebrew/opt/llvm/bin/clang++ \
    -DTAFLA_BUILD_FUZZERS=ON -DTAFLA_SANITIZERS=address,undefined
cmake --build build-fuzz --target fuzz_table_reader fuzz_conformance
mkdir -p build-fuzz/corpus/table_reader
build-fuzz/fuzz/fuzz_table_reader build-fuzz/corpus/table_reader \
    ../conformance/valid ../conformance/equivalent ../conformance/invalid -max_total_time=300
```

The C++ workflow runs each target for a minute, and the fuzz workflow for
five minutes every week, uploading what fails, both as x86-64 is built by
default and with `-DCMAKE_CXX_FLAGS=-mssse3`, so that they fuzz the check of
UTF-8 a character at a time and in blocks. A finding becomes a regression
test in `tests/`.

### Benchmarks

`benchmarks/` compares tafla with FlatBuffers, protobuf and MessagePack, on
the workloads of the other languages' comparisons, as its
[README](benchmarks/README.md) describes, with results.

## Releases

The runtime isn't published yet. `cmake --install` installs its headers and
a CMake package, which `find_package(tafla)` finds. Linking to
`tafla::tafla` sets the minimum C++ standard of the target to C++23.
A release would add a port to vcpkg or Conan.
