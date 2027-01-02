# Changelog

The changes in each release of tafla-gen, tafla's schema compiler: the crate
`tafla-gen` on crates.io, `@tafla/gen` on npm, which runs its WebAssembly
module, `io.github.snovader.tafla:tafla-gen` on Maven Central, a jar of the
module, and `tafla-gen` on PyPI and `Tafla.Gen` on NuGet, which hold its
command. Each of tafla's packages has a version and a changelog of its own, as
[RELEASING.md](https://github.com/snovader/tafla/blob/main/RELEASING.md)
describes. When the code that tafla-gen generates for a language needs a
newer release of that language's runtime, its entry names the release. The
format is that of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first release. Changed and Fixed list what changed since the repository's
first commits, for code built from its source before the release.

### Added

- C++ structs can be read and written in constant expressions, including
  structs nested in other structs. Regenerated code needs the C++ runtime
  with `constexpr` `load_le()` and `store_le()` for compile-time use.
- A nested table takes `offset_type: uint8`, `uint16` or `uint32`, with
  `uint32` still the default. Messages and tables of any offset type can
  nest it. The parent writes a vector's count and ends, and each table
  must fit its own offset type. Generated code that changes offset types
  needs the matching runtime changes in this release: each target starts
  such a table with its runtime's call that takes the offset type, as
  `API.md` lists, and reads a vector's item of another offset type within
  the item's end. TypeScript and JavaScript keep reading fixed fields
  and writing variable-size tables in place when the parent's offset
  type matches, even if another parent uses a different type. A read
  inside a bounded item keeps its end through every nested table.
  Rust's whole-table writes take every offset type, and so do the
  one-call writers of Go, C#, Swift, Python and Java, as the entries
  below describe. Generated C++ keeps `TableVector<T>` for items that
  always have the vector's offset type, so regenerating an existing
  schema still works with the earlier runtime.
- The Go target reserves a nested table that ends in numeric arrays in one
  call at `uint8` and `uint16` offsets too, under a parent of any offset
  type, with the sizer's check of its length against its own offset type.
  It lays out the several strings that end a message without a header in
  one `AppendTable()` at any offset type, and reads the offset of each
  field of a table of narrow offsets with the runtime's
  `Uint16FieldOffset()` or `Uint8FieldOffset()`, which inline, as
  `Uint32FieldOffset()` does. The bytes are unchanged. The Go generated for
  a table or message of `uint8` or `uint16` offsets needs the release of
  the Go runtime with those two functions.
- The C# target reserves a nested table that ends in numeric arrays whole
  at every offset type: a table of `uint8` or `uint16` offsets, or one
  nested in a table of another offset type, writes its arrays with the
  overload of `TableWriter.WriteArray()` that takes the offset type, which
  needs the runtime of this release. The bytes are unchanged.
- The Swift target's writers of array tables take every offset type. They
  store offsets and counts as wide as the table's own, and their sizer
  checks the length of a table that a parent of another offset type holds
  against its own, with the error of a table written field by field. As in
  Go and C#, a table too long even with empty arrays uses the ordinary
  field setters. The writers need the `offsets` argument of
  `ArrayTableWriter`'s stores in this release of the Swift runtime. The
  bytes are unchanged.
- The Python target writes a nested table of another offset type than a
  parent's in one call too, when it's a table that it writes in one call
  with its parent's offset type: one of fixed fields, with or without a
  string after them, with `TableWriter.write_table_with_offset_type()`, in
  place of `start_table_with_offset_type()`, `set_fields()` and
  `end_table_with_offset_type()`, and one that ends in arrays of numbers
  with `write_array_table_with_offset_type()`, in place of those calls
  around a setter for each field. Such a table's `FixedFields` has its
  layout, which the call takes the offset type from, and describes its
  arrays. The bytes are the same, and so is the `BuildError` of a table too
  long for its offset type. The generated code needs the runtime of this
  release. The code for a schema whose tables have their parents' offset
  types is unchanged. A table with other fields is still started and ended
  with its offset type, and a nested table of fixed fields isn't described
  with the fields of a parent of another offset type, whose `FixedFields`
  packs offsets of one width: it's written by its own call.
- A vector field of tables takes `(aligned)`, as `pages: [Page] (aligned)`.
  Its items are then padded so that each starts at a multiple of the item
  table's alignment from the start of the table that holds the vector, as
  `SPEC.md` describes under "Alignment of nested tables", so that their
  arrays can be read in place when the message is aligned. The item's
  alignment is the largest element size of its arrays, of the tables nested
  in it and of its own aligned vectors, counting fields that may be absent.
  Every target writes such a vector with its runtime's aligned calls, as
  `API.md` lists under "Writing for generated code", and sizes it with the
  sizer's `addVector()` and an `addTable(alignment)` before each item, or
  `add_item_padding(alignment)` in C++. They need the matching runtime
  changes in this release. A vector without `aligned` keeps its bytes, and
  the code for a schema without it is unchanged.
- The checker rejects `aligned` on a field that isn't a vector of tables,
  with a value, or given twice, and on a vector whose item table has an
  alignment of 1. This includes items whose arrays need only one-byte
  alignment. Adding an array with a larger alignment later would otherwise
  change the vector's bytes without a change to the field that asks for it.
- TypeScript and JavaScript offer `<field>View()` for arrays of multibyte
  scalars. The view reads the count once and individual elements without
  copying an unaligned array. A missing field has no view. These getters
  require the runtime's typed views. The checker also rejects a presence
  method that would clash with a view, such as `hasValuesView()` for
  `values_view: int16?` beside `has_values: [uint32]`.
- Optional fields, `name: string?`, which a writer may leave out, and fields
  appended by a later version of a message or revision of a table,
  `label: string (since: 2)`, whose getters return `undefined` for a table
  that doesn't hold them, or a scalar's default, zero or the value after
  `=`, as `count: uint16? = 1`, beside `hasCount()`, which tells whether the
  table holds it. A message's `since` attribute names the first
  version that its reader reads, as `version: 2, since: 1`. Every target
  generates them, in its language's idiom, as the README's "Optional fields"
  describes. The code that each generates needs the release of its runtime
  with `setAbsent()`. Schemas can no longer declare `NotRequired`, `Long`,
  `Double`, `Float`, `Boolean`, `Nullable` or `FirstVersion`, which the
  generated code names, nor, in Go, a `<Message>FirstVersion`.
- tafla-gen, a schema compiler written in Rust, which generates code that
  writes and reads a schema's messages, tables and structs in TypeScript,
  JavaScript, Python, Java, Rust, Go, C++, Swift and C#, with lazy views of vectors and
  arrays of structs, views in place of arrays of scalars in Java, whose
  getters copy them, and a WebAssembly module of it for other hosts.
- `@tafla/gen` on npm, which runs the command, as `npx @tafla/gen` or the
  `tafla-gen` of a project that depends on it, and generates a schema's files
  with `compile()`, through the WebAssembly module and without a Rust
  toolchain.
- The package `Tafla.Gen` on NuGet, which holds tafla-gen for Linux, macOS
  and Windows on x64 and Arm64, and generates C# from a .NET project's
  `TaflaSchema` items when the project builds, with the command of the host
  that builds it.
- `io.github.snovader.tafla:tafla-gen` on Maven Central, a jar that runs the
  command, as `java -jar` or a build's task does, on Java 21 or later and
  without a Rust toolchain. It holds the WebAssembly module compiled to
  classes of the JVM, and depends on nothing.
- The `cli` module, which parses the command's arguments and generates from
  the schemas that its caller reads, and the WebAssembly module's
  `tafla_command` and `tafla_generate` exports of it, so that a host of the
  module only reads schemas, writes files and prints.
- `tafla-gen` on PyPI, which holds the command built for Linux, macOS and
  Windows, so that `uvx tafla-gen` and `pipx run tafla-gen` run it without a
  Rust toolchain. Its source distribution builds the command with cargo on
  other platforms.
- [SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#evolution)
  describes how a format's messages evolve: each version fixes its fields and
  keeps the same layout, and a new version appends fields to the previous
  version's.
- A `bool` scalar, one byte that writers write as 0 or 1 and readers read as
  true when it isn't 0, in tables and structs, which tafla-gen generates as
  each language's boolean, and arrays of bools, `[bool]`, which are `uint8`
  arrays of 0 and 1, whose getter returns the bytes and whose fields hold
  the language's bools.
- A `float16` scalar, an IEEE 754 binary16, which `SPEC.md` adds to the
  format, in tables, structs and arrays, `[float16]`, which are aligned to 2.
  Each target writes it from a wider float, rounded to the nearest float16,
  ties to even, and a NaN as the quiet NaN of its sign, as every runtime
  does, and reads it as the language's float, or its own float16 type where
  it has one, as the README lists. Arrays read in place where the language
  can, as the runtime's type of the bits in Rust, Go, C++ and Swift, whose
  names `F16` and `Float16Bits` declarations can't take.
- Enums, such as `enum Priority: int8 { low = -1; high = 1; }`, which name
  integers of an integer type, `int8` to `uint64`, and are stored as it, in
  fields, structs and arrays, without changing the format. A field of an
  enum reads any integer of its type, named or not, as cheaply as the
  integer, and an array of an enum is the view in place of an array of its
  integer. tafla-gen declares each enum in every target, as a frozen object
  and a type alias in TypeScript and JavaScript, an `IntEnum` in Python, a
  class of constants in Java, a newtype of the integer with constants in
  Rust, a defined type and constants in Go, an `enum class` in C++, a
  `RawRepresentable` struct in Swift and an `enum` in C#, and checks that
  each value fits the type and has a name and an integer of its own, and
  that an enum has no more values than the constant pool of its Java class
  holds.
- `[string]`, a vector of strings, which `SPEC.md` adds to the format, in
  every target. Its getter returns the runtime's `StringVector`, which reads
  one string from its ends or every string, and the code writes it from a
  list of strings: a `readonly string[]` in TypeScript and JavaScript, a
  `Sequence[str]` in Python, a `List<String>` in Java, a `&[&str]` in Rust,
  a `[]string` in Go, a `std::span<const std::string_view>` in C++, a
  `[String]` in Swift and a `ReadOnlyMemory<string>` in C#. Whole reads,
  where a target has them, give a list of strings. `StringVector` is a
  reserved name in the targets that name it unqualified: TypeScript,
  JavaScript, Python, Java, Rust and Swift. The checker rejected `[string]`
  before.
- A static `versionOf()` on every versioned message that tafla-gen generates
  (`version_of()` in Python and Rust), which reads the version in the header
  so that an application can choose the reader of that version.
- Generated views of vectors in Java, TypeScript, JavaScript and Python find
  each item with the runtime's `getVectorItemOffset()`
  (`get_vector_item_offset()` in Python), from the count that they read and
  check once.
- A generated static `write(bytes, offset, ...)` on Java's structs, which
  writes a struct's values without creating its record, and a generated
  `serialize(count, fill)` on Java's messages of an array of structs alone,
  whose fill writes each struct straight into the table with it, from what
  the caller holds, rather than from an array of records. Java's comparison
  suite wrote its array of 100 structs so in 0.109 µs rather than 0.338 µs,
  allocating 1.2 KB rather than 4.0 KB.
- A generated `serializeInto(fields, bytes)` on Java's messages, which writes
  the message into the start of bytes that the caller owns and reuses, and
  returns the message's length.
- A static `serializeInto()` on every message that tafla-gen generates in
  TypeScript and JavaScript, which writes the message into the start of the
  caller's bytes and returns the view of the bytes that holds it, saving the
  allocation of new bytes for each table.
- A `csharp` target, abbreviated `cs`, which generates C# 14 for .NET 10:
  `readonly ref struct` readers of spans whose properties read fields lazily,
  `readonly record struct`s of each message's and table's fields with
  `required` properties, which `Serialize()` and `SerializeInto(byte[])`
  write, structs as `readonly record struct`s read from and written into
  spans, and views of vectors and arrays of structs. It names the runtime and
  the standard library from `global::`, so declarations can't take only the
  names of the members that their own C# types declare, such as `Size` and
  `Write`, and `Enumerator`. It writes tables of fields of fixed sizes whole,
  and a message of such fields and a string after them, with the C# runtime's
  `TableSizer.AddTableBytes()`, `TableWriter.ReserveTableBytes()` and
  `TableWriter.CreateTableBytes()`, which come with it. The file's
  `<auto-generated>` header keeps a project's analyzers off it.
- A generated `serialize_into(bytes)` on C++'s messages, which writes the
  message into the start of bytes that the caller owns and reuses, and
  returns the message's length.
- Generated C++ declares `generic::<Name>Fields` beside the `<Name>Fields` of
  each message and table with vectors or arrays of structs, a template that
  takes each of them as a view of any items that convert into the item's
  fields or struct, such as `std::views::transform()` of the caller's items,
  through a type parameter that defaults to a span of the generated type, so
  that an application writes the items it holds without collecting them
  first. It needs the C++ runtime's `tafla::ViewOf` and its
  `TableWriter::set_structs()` of any range, which come with it.
- Generated Python declares `<Struct>Fields` beside each struct, a protocol
  of its fields, which an array of the struct is written from, so that any
  objects with those attributes write it, rather than only the struct's
  dataclass.
- Generated Go declares `Fields()` on each message and table, which reads
  every field at once into the `<Name>Fields` that it's written from, nested
  tables and the items of vectors included, in one function rather than a
  getter's call for each field, except where a vector holds tables that
  allocate when they're read whole, so that what it allocates stays in
  proportion to the bytes. A field named `fields` is renamed `Fields_`.
- Generated TypeScript and JavaScript messages with `fields()` also have
  `read(bytes)`. A small message of required scalars and strings in the
  default layout reads the stored offsets and values without making a
  reader. Reading strings this way needs the runtime with `readString()`.
- Generated TypeScript and JavaScript declare `fields()` on each message and
  table whose vectors hold tables of scalars, structs and such tables, which
  reads every field at once into the `<Name>Fields` that it's written from,
  nested tables and the items of vectors and arrays of structs included,
  without a reader for each, a static `read(buffer, position)` on each such
  nested table, `fields()` on the views of their vectors and of arrays of
  structs, and a static `read(bytes, offset)` on each struct, which reads its
  fields without creating it. A field named `fields` takes a `_`.
- Generated TypeScript and JavaScript views of arrays of structs have a
  getter of each field of their structs, such as `triples.value(i)`, which
  reads that field of struct `i` without creating the struct. A field named
  `length`, `get` or `fields` takes a `_` there.
- Generated Python declares `fields()` on each message and table whose
  fields are all scalars, structs and tables of them, and a string last,
  which reads every field at once into the `TypedDict` that it's written
  from, through `TableReader.get_fields()`. It reads them through the getters
  when the table's offsets aren't those that its writer writes, so its values
  and errors are theirs. The getters stay lazy.
- A generated `Read<Struct>()` beside each Go struct, which reads it from
  the start of bytes and returns it, so that the compiler can keep it in
  registers, where `UnmarshalBinary()` reads into a struct in memory. The
  checker keeps declarations from taking its name. The Go comparison suite
  reads its fixed-size record with it.
- A generated Go `<Struct>Array` declares `AsSlice()` and `Slice()`, which
  return its structs at once, as `tafla.ArrayView` returns arrays:
  `AsSlice()` in place, through the Go runtime's `StructsInPlace()`, where
  the struct's Go struct lies in memory as its bytes do on every platform,
  with no bool, and the bytes are aligned to it on a little-endian host, and
  `Slice()` in place where it can, and otherwise a copy. `Fields()` reads
  arrays of structs with `Slice()`, so they share the bytes, as its arrays
  do. The Go comparison suite reads its array of 100 structs with it.
- Generated Python declares `field_values()` on every message and table,
  which reads every field's value into a tuple in one call, typed by the
  alias `<Name>FieldValues` that's declared beside `<Name>Fields`: the leading
  fields of fixed size through `TableReader.get_fields()`, and the others
  after them, those of nested tables without such fields included, in the
  order that the getters read them, so that its values and errors are
  theirs. A nested table's values are in place of it when they're all of
  fixed size, as `get_fields()` reads them, and in a tuple of their own
  otherwise. Vectors and arrays of structs are their views. `fields()` is
  declared too on every table whose vectors are of tables of fixed size,
  which hold no vectors, so that it reads in proportion to the bytes. Views
  of vectors have `field_values()` and `item_field_values(index)`, which
  read the items' values without creating their readers.
- Generated Python views of vectors have `iter_field_values()`, which
  iterates over the items' values: for a table of fixed size without
  structs, through the runtime's `TableReader.iter_vector_fields()`, which
  reads each item's end when it reaches the item, without creating the
  items' readers, nor a list of their values.
- Generated Python messages of only fields of fixed size, and a string
  after them, are written in one call into bytes of their own, through the
  runtime's `TableWriter.write_fields()`: their `serialize()` and
  `serialize_values()` return `bytes` rather than a view of a writer's
  `bytearray`, which other messages' still return.
- Every generated Python message has a static `read_values(data)`, which
  reads every field's value as `field_values()` reads them, without creating
  a reader, and raises the reader's `DecodeError` for another format
  version: a message of only fields of fixed size in one call, through
  `TableReader.read_fields()`, and any other from a `TableReader` of its own.
- Generated Python messages of scalars, strings, arrays and vectors of
  tables of fixed size without structs have `serialize_values()`, which
  writes the message from its fields' values as positional arguments, each
  vector's as a sequence of its items' values, the tuples that its view's
  `field_values()` reads, which `TableWriter.set_vector_tables()` writes in
  one call. Before, only messages of scalars and a string had it.
- Generated Python views of arrays of structs of scalars have
  `iter_field_values()`, which iterates over the structs' values as tuples,
  and `item_field_values(index)`, which reads one struct's, without creating
  their dataclasses. A view reads a struct by index with one unpack, whose
  check of the offset is the check of the index.
- A `swift` target, which generates Swift for the Swift runtime, `Tafla`:
  messages and tables as nonescapable views of a `RawSpan` with throwing
  getters, views of vectors and arrays of structs, `<Name>Fields` structs
  that write them through the runtime's `TableSizer` and `TableWriter`, and
  structs read and written at their offsets. The target that holds the code
  enables the experimental feature `Lifetimes` in Swift 6.2 to 6.4, as the
  runtime's does. The checker keeps declarations from taking the names that
  it relies on, such as `Int`, `RawSpan` and `Swift`, and fields named
  `serialize` or `self` take a `_` in Swift.
- A generated `SerializeTo(IBufferWriter<byte>)` on C#'s message fields,
  which writes the message into the memory of a caller's buffer writer,
  such as an `ArrayBufferWriter<byte>` or a `PipeWriter`, advances the
  buffer writer past it, and returns its length. It asks the buffer writer
  for the most bytes that the message can take, from its fields' lengths, 3
  bytes for each UTF-16 code unit of a string, and writes the message
  forward into them through the runtime's `BufferWriterTable`, each string
  encoded once, without a `TableSizer`. A nested table's room is its
  internal `MaxByteLength()`. A message whose room is more than an array
  holds is written by `Serialize()` and copied. The bytes and the errors
  are those of `Serialize()`, for fields that don't change while they're
  written, and a message that's rejected leaves the buffer writer as it
  was, as does a buffer writer that can't give the room, which throws as
  its `GetMemory()` does, or an `ArgumentException` for one that returns
  fewer bytes than it was asked for, which `IBufferWriter<T>` doesn't
  allow. Fields named `serialize_to` or `max_byte_length` are
  the properties `SerializeTo_` and `MaxByteLength_`, and the checker keeps
  declarations from taking the name `SerializeTo`. C#'s buffer writers suite, on an Apple M2
  Pro with .NET 10, wrote the record into a kept `ArrayBufferWriter<byte>`
  in 0.76 of the time that `Serialize()` took, the document of 100 rows in
  0.60, the document of 100,000 rows in 0.20, and tables of 16 strings in
  0.55 to 0.88, without allocating. It needs
  the runtime with `BufferWriterTable` and `StringScratch.VectorRoom()`.

### Changed

- Readers in all nine targets skip version comparisons guaranteed by the
  width of the unsigned header slot. A message that reads every version
  still requires the slot and uses it to find fields added later. For
  versioned messages, regenerated Python code needs the matching `tafla`
  runtime in this release with `TableReader._version_slot()`. Custom
  Python runtimes still use `TableReader.version()`.
- C# and Java check that a struct fits once when reading it, including
  any structs nested in it. Rust getters pass the fixed-size array from
  the runtime's new `TableReader::get_fixed_struct()` to `from_bytes()`
  without checking its length again.
- In TypeScript, JavaScript and Python, `fields()` reads vectors of tables
  without constructing temporary vector views or checking their counts twice.
  TypeScript and JavaScript also skip the view for arrays of structs.
- In TypeScript, JavaScript, Java, C#, Go, Rust and Swift, sizers skip the
  padding call for a nested table with one-byte alignment. The bytes are
  unchanged.
- **Breaking for TypeScript and JavaScript.** Serializers, whole-message
  readers and constants are module exports. For example, replace
  `Point.serialize(fields)` with `serializePoint(fields)` and
  `Point.read(bytes)` with `readPoint(bytes)`. Whole-message reads no longer
  construct message and collection views. Keep `new Point(bytes)` for lazy
  access. Regenerate with this tafla-gen and use the matching `tafla`
  runtime on npm, which exports bulk operations as functions.
- In TypeScript and JavaScript, `versionOfDocument(bytes)` and other
  version queries read the version slot without constructing a
  `TableReader`. Regenerating a versioned message needs the matching
  runtime in this release, which exports `readVersion` from `tafla/generated`.
- TypeScript and JavaScript now call `schemaLayout()` from `tafla/generated`
  for private layouts of messages and nested tables. A reader's bundle can
  leave out the public factory and its option checks even when the module
  exports a nested layout. Exported layouts and layouts from a custom
  runtime still use `TableLayout`. Regenerated code needs the matching runtime.
- TypeScript and JavaScript reserve function endings independently of the
  other declarations. For example, `serializeRowInto` always writes a
  `Row` into a buffer and `serializeRowInto_` writes a `RowInto` to new
  bytes. Adding either message leaves calls to the other unchanged.
- Generated TypeScript and JavaScript getters reuse a local reader for
  the offset and value of a required field when both need the reader.
  Getters still read the field on demand.
- The C++ target and the header-only runtime now require C++23, up from
  C++20. The CMake target `tafla::tafla` carries that requirement to its
  users. Generated writers use `std::to_underlying()` to write enums.
  Unnamed values still round-trip and the format is unchanged.
- Building `tafla-gen` from source now requires Rust 1.101 or later, up
  from 1.88. This includes `cargo install` and builds from the PyPI source
  distribution. The prebuilt wheels still run without Rust.
- Generated Java writes a vector of fixed-size tables in one call, with
  `TableWriter.setFixedVector()`, whatever the offset types of the table
  that holds it, of its items and of the tables nested in them are: the
  item's `writeItems()` writes each end in the offset type of the vector's
  table, and `write()` each offset in the table's own. It used to write
  such a vector field by field unless all of them had `uint32` offsets. The
  bytes are the same, and so is the code of a schema whose tables all have
  `uint32` offsets. To limit class size and JVM warm-up time, the generator
  writes an item field by field if any table in it, including the item
  itself, has narrow offsets and more than 128 fields. It also writes an
  item field by field if tables of two offset types hold vectors of it.
- The Rust target writes the fields of fixed size of a whole table and of a
  whole message with one function, rather than with a loop in each. The
  generated code is unchanged.
- Swift writers reserve a nested table with one call when only required
  numeric arrays follow its fixed fields and the schema determines their
  padding, as Go's and C#'s do, rather than set each of its fields with the
  writer. The tables' bytes and the errors are unchanged. In Swift 6.4 on an
  Apple M2 Pro, the benchmarks' document of 100 rows takes about 88 ns to
  write rather than 121, and one of 100,000 as long as before. A message of
  4 such tables of 3 arrays, of 10 elements each, takes 0.64 of the time, and
  one of 20 takes 0.49. Regenerated code needs the release of the Swift
  runtime with `TableWriter.writeArrayTable(fixed:arrays:)`.
- Python writers write a nested table in one call when only required numeric
  arrays follow its fixed fields, of any element sizes, rather than set each
  of its fields with the writer. The tables' bytes and the exceptions are
  unchanged. In CPython 3.14 on an Apple M2 Pro, the benchmarks' document of
  100 rows takes about 875 ns to write rather than 1,088 with the native
  classes, and 3,395 rather than 3,659 with the pure-Python ones. Regenerated
  code needs the release of the Python runtime with
  `TableWriter.write_array_table()`.
- The README gives the size of the WebAssembly module built with Rust
  1.101.0 and how to measure it before and after gzip compression.
- The `tafla-gen` command in the wheels on PyPI and in `Tafla.Gen` on NuGet
  is built for size, and to abort on a panic rather than unwind, with the
  workspace's new `command` profile, which the wheels, a build from the
  source distribution and `Tafla.Gen`'s commands use. When the profile was
  introduced on macOS arm64, it cut the command from 1,543 KB to 869 KB.
  Running it over the example schemas took about 6.3 ms, up from 5.4 ms. A panic
  prints its message as before, and then ends the process with an abort
  rather than with exit code 101. The code that the command generates is
  unchanged, and so are the WebAssembly module, which was already built for
  size, and a build with `cargo install`.
- The `tafla-gen` wheels on PyPI now use a Rust standard library built for
  size. On macOS arm64 this cuts the download from 488 KB to 361 KB and the
  installed command from 885 KB to 652 KB. Generating Python for the five
  example schemas on an Apple M2 Pro takes about 7.5 ms, up from 6.9 ms.
  A panic still prints its message and location, but `RUST_BACKTRACE` can
  no longer add a backtrace. Building from the source distribution still
  works with the crate's minimum supported Rust version.
- The `tafla-gen` command in Windows' wheel on PyPI links the C runtime
  statically, as the one in `Tafla.Gen` on NuGet does, so it runs on a host
  without Visual C++'s `vcruntime140.dll`.
- Go writers reserve a nested table with one call when only required numeric
  arrays follow its fixed fields and the schema determines their padding, as
  C#'s do, rather than set each of its fields with the writer. The tables'
  bytes and the errors are unchanged. In Go 1.27 on an Apple M2 Pro, the
  benchmarks' document of 100 rows takes about 143 ns to write rather than
  167, and one of 100,000 as long as before. Regenerated code needs the
  release of the Go runtime with `PutElements()`. The generator plans such
  tables once for both languages, and the C# that it generates is unchanged.
- C# writers group a message's leading fixed fields, also in the
  `SerializeInto()` of a message that `Serialize()` writes whole, and
  reserve a nested table in one step when only required numeric arrays
  follow its fixed fields and the schema determines their padding. Each
  array keeps its own count. Regenerated code uses the new `Tafla` runtime
  helpers.
- The TypeScript and JavaScript that tafla-gen generates mark the call that
  freezes an enum's object as removable, with a `/* @__PURE__ */`
  annotation, so that a consumer's bundle leaves out the enums that it
  doesn't read, which most bundlers kept for the call's possible side
  effects. The annotation doesn't depend on `--runtime`, since the call
  isn't the runtime's. With rolldown 1.5, a minified bundle of `Sample`
  alone from the code generated from `schemas/shapes.tafla`, which has two
  enums, shrank from 3,558 bytes to 3,441, 1,359 to 1,285 with gzip, and one
  of every export grew by 32 bytes. An enum whose name takes 23 characters
  or more is broken over lines as oxfmt breaks it.
- The generator writes statements that fit on one line directly into the
  output, avoiding temporary strings and lists of lines. The generated
  files are unchanged.
- The tests generate the Go, C# and Rust of one schema of fixed-size
  vector items, `tests/fixed_vectors.tafla`, with items of 32, 33, 128 and
  129 bytes on either side of each target's limit, and a `Pair` of 264
  bytes of items, just past the 256 from which C#'s serializers share
  loops, and check them in
  `tests/fixed_vectors.rs`, in place of a schema of each language's limit
  and `tests/go_vectors.rs`. The generated code is unchanged.
- Generated Rust writes a fixed-size vector item of up to 16 bytes with
  narrow offsets as four-byte words when a field straddles words. This
  applies to items of whole words that contain nested tables and fields of
  four or eight bytes. Combining offsets and field bits in each word lets
  LLVM vectorize writes across 16-byte items on arm64. When a field
  crosses the first word boundary, one eight-byte store writes both
  words on WebAssembly, and on x86-64 for 16-byte items.
  Larger items keep their field-by-field writes.
  The bytes are unchanged.
- TypeScript and JavaScript import the runtime's functions for changes of
  offset type and for aligned vectors only where needed, from
  `tafla/generated`, or with `--runtime`, from that one module. The
  generated code
  saves the parent's start and offset size without an object per child.
  A vector of fixed tables with explicit bounds reads its fields in one pass.
  Each table reads its offsets with the getter for its declared type.
  When the vectors of a fixed table all use one offset type different
  from the table's, indexed access reads the item's ends with the getter
  for that vector type.
  A variable-size vector item reuses its parent's reader when their offset
  types match, even if another parent uses a different offset type.
  Use the matching TypeScript runtime when regenerating these schemas.
- Generated Java writes a vector of tables of up to 1,024 bytes whose fields'
  sizes the schema fixes in one call, with the runtime's
  `TableWriter.setFixedVector()`, rather than field by field: the table's
  `writeItems()` writes each item at the positions that the schema fixes, and
  then its end. The sizer adds all the items at once, with
  `TableSizer.addFixedVector()`, without reading them. The bytes are the
  same. On JDK 25, the benchmarks' 100 nested tables took 0.24 µs to write
  from their fields rather than 0.47, 8 of them 26 ns rather than 42, and
  one 10 ns rather than 13. The code needs the Java runtime with these
  methods.
- C# asks the JIT to inline `PutTo()` for fixed-size vector items
  of up to 128 bytes so it can see which stores fit the span. For wide
  tables the serializers share one loop per item type to limit code size.
- C# uses `TableWriter.ReserveFixedVector()` for vectors of fixed-size
  tables up to 128 bytes each. Larger and variable-size tables still
  use the per-item writer. The new code needs the runtime with
  `ReserveFixedVector()`.
- Python message constructors and `read_values()` omit the layout argument
  to `TableReader` for messages with 32-bit offsets and no header.
- Generated C# copies arrays of nonempty structs of equally wide ordinary
  integers and floats as bytes on little-endian hosts. These array elements
  have explicit field offsets and size. Their `ToArray()` can share an
  empty result. Structs with bools, float16s, enums, mixed widths or nested
  structs keep their field-by-field conversion.
- C# readers use the default `TableReader` constructor for messages with
  `uint32` offsets and no length or version in their header.
- The C# that tafla-gen generates for a message with strings of its own
  that isn't written whole adds and writes its fields once, in private
  `AddTo()` and `WriteTo()` methods of its fields, which `SerializeInto()`
  and `SerializeCounted()` both call, rather than in a copy in each. The
  generated code is 163 lines shorter in the example schemas and the suites.
  Neither method branches on the bytes that it writes into, since a branch
  gives a method data for the JIT's dynamic PGO: one body for both, which
  took `null` for new bytes, made .NET 10 inline the nested tables'
  `AddTo()` and `WriteTo()` into `SerializeInto()`, whose code grew from
  1,448 to 4,472 bytes, and wrote the document of 100 rows in 1.09 to 1.23
  of the time. With the two methods, C#'s buffer-writers suite, on an Apple
  M2 Pro with .NET 10, wrote it with `SerializeInto()` in 0.94 of the time,
  tables of 16 strings in 0.98 to 0.99, and every other row within the
  noise of an A/A pair. The bytes and the errors are unchanged.
- When a call needs line breaks, the generator reuses the arguments it
  has already formatted to decide which ones fit on a line.
- Generating calls and object literals uses one output string for the
  expression on a single line. This saves temporary strings when calls
  are nested.
- The checker skips searching for names that clash with presence methods
  when a definition has none.
- The checker indexes possible clashes with generated view names once per
  definition. It reports every clash in the same order, including names
  that differ only by an underscore before a digit.
- The checker and generators build each camelCase or PascalCase name in
  one string, without allocating a string for each word.
- A message, table, struct or enum can take the name of one of the 14
  macros of C's headers, such as `EOF`, `NULL`, `NAN` and `SIGINT`, which
  the checker rejected for every target. Generated C++ names such a type
  with a `_` after it, as `EOF_`, as it already did, and no other target's
  code clashes with them.
- Generated Go writes a schema's docs as they are, each line after `// `,
  as the other targets write theirs, rather than as gofmt would reformat
  them, which the generator did with about 700 lines of its own copy of
  `go/doc/comment`'s parser and printer. The repository's schemas generate
  the same Go. Docs that gofmt reformats, with indented lines, two backticks
  or single quotes, runs of blank lines, a line alone between paragraphs or
  link definitions before other text, generate Go that needs gofmt to pass
  `gofmt -l`, as the README says.
- The crate `tafla-gen` has no Cargo feature for each target: every build
  generates every target, as the WebAssembly module and every package of
  tafla-gen already did. A build of one target's generator alone, which a
  crate generating one language from its build script could depend on,
  was a third to a half of the size, 270 to 344 KB of WebAssembly rather
  than 816 KB, and its release build took about a third of the time, but
  every test and lint had to hold in each of the eight builds. An unknown
  target's error now reads "the targets are" rather than "this build
  generates" before the list of targets.
- Generated Go's `Fields()` of a message of `uint8` or `uint16` offsets
  reads on the fast path that a message of `uint32` offsets and a table
  read on, rather than through `readFields()`, a reader of every field that
  checked each read. In Go 1.27 on an Apple M2 Pro, `Fields()` of the
  schemas' messages of narrow offsets takes 0.20 to 0.55 of the time:
  `schemas/fixed_fields.tafla`'s `Header` 5.4 ns rather than 15.6, `Pixel`
  2.3 rather than 11.2, and `Strip` 9.0 rather than 20.2, and
  `schemas/layouts.tafla`'s `Uint8OffsetsVersioned` and
  `Uint16OffsetsSized` 12.9 and 13.2 rather than 23.5 and 24.1. Where a
  read on the fast path fails, `checkedFields()` reads each field through
  its getter, and a nested table through that table's own
  `checkedFields()`, rather than through `readFields()`, which is gone. It
  returns the same values, and the same error, the getters' first. Messages
  of `uint32` offsets, and the Go comparison suite's rows, take the same
  time.
- Generated C++ includes `<tafla/generated.hpp>`, the C++ runtime but
  `TableBuilder`, which it doesn't call, rather than `<tafla/tafla.hpp>`,
  which still includes the whole runtime. A translation unit that writes
  and reads the comparison suite's `Record` compiled in 0.75 of the time
  with Apple Clang 21 at `-O3`, 505 rather than 671 ms, and 148 rather than
  189 MiB, and in 0.82 of the time with GCC 16, into the same code. Code
  that builds tables with `TableBuilder` beside generated code includes
  `<tafla/tafla.hpp>` or `<tafla/table_builder.hpp>` itself, rather than
  through the generated header, and `--runtime tafla/tafla.hpp` generates
  the code as before, which C++ headers without `tafla/generated.hpp` need.
  The code needs the C++ runtime with `tafla/generated.hpp`.
- The TypeScript and JavaScript that tafla-gen generates create a message's
  layout in an arrow function that they call at once, marked as removable
  with a `/* @__PURE__ */` annotation, rather than with
  `TableLayout.DEFAULT` or `TableLayout.create()` alone, whose reads and call
  a bundler kept for their possible side effects, and with them every
  message's class and the runtime's code that it reads. A consumer's bundle
  that imports one class of a module now leaves out the messages that it
  doesn't import. With rolldown 1.5, a minified bundle of `Sample` alone from
  the code generated from `schemas/shapes.tafla` shrank from 42,128 bytes to
  18,636, 10,711 to 5,486 with gzip, of `Point` alone from 41,509 to 28,428,
  and of `Document` alone from 41,506 to 32,589. A bundle of every export
  grew by 16 bytes, and by 176 for the 16 messages of `layouts.tafla`. A
  class that a bundle keeps creates its layout as it's defined, as before,
  with the same layout, and the code that imports another `--runtime`
  creates its layouts as before, since only tafla's runtime promises that
  they have no side effects.
- The code generated for TypeScript, JavaScript, Python and Java reads a
  message's version with the runtimes' `version()`, rather than
  `getVersion()` and `get_version()`, and the `fields()` of TypeScript and
  the values of Python read every string of a `[string]` field with
  `getStrings()` and `get_strings()`, which the runtimes' `getStringVector()`
  and `get_string_vector()` were renamed to. Its getters of a `[string]`
  field still return a `StringVector`, and `fields()` an array or a list.
- The decode errors that the code generated for TypeScript, JavaScript,
  Python and Java builds carry their kinds and numbers, from the runtimes'
  factories, rather than a message alone. A message's reader of another
  format version throws `'unsupported-version'`, with the header's `version`
  and the reader's `supported` one, and a reader of a `since` range
  `'version-outside-range'`, with its `first` and `last`. Their messages are
  the runtimes', as in Rust, Go and C#: `Unsupported format version 3; the
  reader reads version 2`, rather than `Expected format version 2 of
  Document, got 3`. A Python or Java struct's read past its bytes throws
  `out-of-range`: from `DecodeException.outOfRange()` in Java, and in
  Python, for bytes that aren't a whole number of structs, from
  `DecodeError.out_of_range()` at the struct that they end within. The code
  needs the runtimes with the version kinds. The checks' functions are
  smaller, since the runtimes build the errors: a JavaScript constructor's
  bytecode shrank from 103 to 97 bytes in Node 26, and from 140 to 127 for a
  `since` range, and in Java a constructor's by 8 bytes, 31 for a `since`
  range, and a struct's `read()` by 29.
- The `serialize()` that tafla-gen generates for a TypeScript or JavaScript
  message with string fields of its own encodes those strings once, into the
  runtime's string scratch, which gives the table's length, and copies them
  into the table, the strings of fields that follow one another in one copy,
  rather than counting each string's UTF-8 and then encoding it. The bytes and
  the errors are the same. Strings that may need more than the 64 KiB that the
  scratch keeps, at 3 bytes for each UTF-16 code unit, are counted and encoded
  as before, by a private `#serializeSized()`, which also writes a message
  whose field's getter serialized another message while the table was sized.
  It reads the fields again, so their getters run once more than before.
  `serializeInto()`, `byteLength()`, and the strings of nested tables and of
  vectors' items are generated as before.
  Tables of 16 strings of 8 to 32 characters are written in 0.50–0.80 times
  the time, of 33 to 1,024 in 0.59–0.95, and of 16 empty strings in
  0.77–0.99, in Node 24, 26 and 27. The code needs the runtime that has the
  string scratch.
- The `serialize()` that tafla-gen generates for a TypeScript or JavaScript
  message encodes its vectors of strings once too, its own and those of its
  nested tables and vectors' items: it gives its sizer the string scratch
  after its own strings, with the runtime's `TableSizer.withStringScratch()`,
  and takes its writer from `stringScratchWriter()`. The sizer encodes each
  vector as it's added, if the most that it may take fits in what's left of
  the scratch's 64 KiB, after which the vectors are counted and encoded as
  before. The writer copies each that it's given as the sizer was, and encodes
  it and the vectors after it if a getter returns another array for it, or
  took the scratch since. The strings of nested tables are
  counted as before, the nested tables' `size()` and `write()` are unchanged,
  and the bytes and the errors are the same. The lists suite writes vectors
  of 10 and 100 strings that fit in 0.53–0.97 times the time, in Node 24, 26
  and 27, and vectors too long for the scratch in 0.99–1.02, against A/A
  copies of 0.96–1.01. It needs the runtime that
  has `withStringScratch()`. Messages without vectors of strings make their
  sizer and writer as before.
- The `serializeInto()` that tafla-gen generates for a TypeScript or
  JavaScript message writes the message forward into the caller's bytes,
  without sizing it first, when they hold the most bytes that its fields may
  take: 3 bytes for each UTF-16 code unit of its strings, and each array's
  elements with the most padding before them, worked out from the fields'
  lengths and the nested tables' own `room()`. The offset type must reach
  past that room too, so that the table can't be too long for its layout.
  Other bytes, such as bytes only as long as the table, are written as
  before, by the private `#serializeSized()` of a message with strings,
  which now takes the caller's bytes too, or by `#serializeIntoSized()`, so
  bytes shorter than the table still throw the `RangeError` before any of
  them is written, and a table too long for its offset type the
  `BuildError`. A message written whole encodes its string straight into
  the caller's bytes when they have room, rather than counting its UTF-8
  first. The bytes, the view returned and the bytes past the table are as
  before. A message written field by field reads its fields' getters once
  for the room and again to write them, and, in bytes without the room,
  twice more, so getters are to return the same values each time; the room
  is counted in a `u64`, so that the WebAssembly module, whose `usize` is 32
  bits, doesn't wrap it for nested tables that are long together. In Node 24, 26 and 27, the record is written in 0.77–0.81 times
  the time, 16 strings of 8 to 256 characters in 0.55–0.84, vectors of 10
  and 100 strings in 0.55–0.71 and the document of 100 rows in 0.91–0.96,
  while bytes only as long as the table take 0.98–1.07 times the time,
  against A/A copies of 0.99–1.03. It needs the runtime with
  `TableWriter.forward()`, `arrayRoom()` and `stringVectorRoom()`.
- `@tafla/gen`'s `runCommand()` takes a `string[]` rather than a
  `readonly string[]`, and the members of `CompileOptions` and
  `GeneratedFile` are no longer `readonly`.
- The generated TypeScript declares a class's fields as `declare private
  readonly`, named with a `_`, and the generated JavaScript assigns them in
  the constructor without declaring them, rather than as `#` fields, which V8
  holds as mutable and of any type. Reading every item of a vector of nested
  tables takes 7 to 17% less time in Node 24, 26 and 27.
- The TypeScript and JavaScript that tafla-gen generates for a versioned
  message gives the version to the message's `TableLayout`, as
  `TableLayout.create({ version: Document.FORMAT_VERSION })`, rather than to
  each sizer and to `TableWriter.versionedTableBytes()`, which the runtime
  no longer has. It needs the runtime that takes the version so.
- The Go that tafla-gen generates for a versioned message gives the version
  to the message's layout, as `WithVersion(DocumentFormatVersion)`, rather
  than to `NewVersionedTableSizer()` and `AppendVersionedTable()`, which the
  runtime no longer has. It needs the runtime that takes the version so.
- The Java that tafla-gen generates for a versioned message gives the
  version to the message's layout, as `.version(FORMAT_VERSION)`, rather
  than to each `TableSizer`, which no longer takes one. It needs the runtime
  that takes the version so.
- The C++ that tafla-gen generates for a versioned message gives the
  version to the message's layout, as `with_version(FORMAT_VERSION)`, rather
  than to its `TableSizer`, which no longer takes one. It needs the runtime
  that takes the version so.
- The C++ that tafla-gen generates writes a plain fields struct through its
  `TableSizer`'s `unchecked_writer()`, without checking each field's room,
  index and slot, which the sizer's count of the same fields guarantees.
  A string field takes 12 or 13 instructions rather than 22 in Clang's
  code. Writing 16 strings of up to 64 bytes takes up to 12% less time, a
  vector of 100 strings 10 to 12%, and a document of 100 rows 7 to 9%. A
  generic fields struct, whose views and conversions run again when it's
  written, still writes through a `TableWriter`, which checks each write. A
  plain fields struct that another thread changes while it's written now
  writes past its bytes, rather than throwing a `BuildError`. It needs the
  runtime with `unchecked_writer()`.
- The C# that tafla-gen generates for a versioned message gives the version
  to the message's layout, as `Version = FormatVersion`, rather than to each
  `TableSizer` and to `TableWriter.CreateTableBytes()`, which no longer take
  one. It needs the runtime that takes the version so.
- The C# that tafla-gen generates encodes a message's own strings once: its
  `Serialize()` encodes them into the scratch bytes that the runtime's
  `StringScratch` keeps for each thread, which gives the table's length,
  and copies them into the table, the strings of adjacent fields at once,
  rather than counting their UTF-8 with a `TableSizer` and then encoding it
  with a `TableWriter`. A message whose strings may take more than a
  scratch's 64 KiB, at 3 bytes a UTF-16 code unit, is counted and encoded as
  before, by its fields' private `SerializeCounted()`, as are
  `SerializeInto()` and the strings of nested tables and of vectors' items.
  The bytes and the errors are unchanged, and a field named
  `serialize_counted` is the property `SerializeCounted_`. C#'s suites, on
  an Apple M2 Pro with .NET 10, wrote tables of 16 strings of up to 1,025
  characters in 0.50 to 0.83 of the time, the record, with its string of 16
  bytes, in 0.86, and the document of 100 rows in 0.90. The document of
  100,000 rows, whose one string is 16 of its 1.2 MB, took 1.01 of the
  time, within the run's noise. It needs the runtime with `StringScratch`.
- The C# that tafla-gen generates encodes a message's vectors of strings
  once too, its own and those of its nested tables and vectors' items: its
  `Serialize()` continues the scratch after the message's own strings with
  the runtime's `StringCursor`, or makes one with `StringCursor.Lazy()`,
  which a table that holds vectors of strings, in itself or in the tables
  nested in it, takes by `ref` in its `AddTo()` and `WriteTo()`. It encodes
  each vector as the sizer adds it, if the most that it may take fits in
  what's left of the scratch's 64 KiB, and copies it as the writer writes
  it, after which the vectors are counted and encoded as before. The strings
  of nested tables are counted as before. `SerializeInto()` and
  `SerializeCounted()` pass a cursor that counts every vector. The bytes and
  the errors are unchanged. C#'s lists suite, on an Apple M2 Pro with .NET
  10, wrote vectors of 10 and 100 strings that fit in 0.68–0.87 of the time,
  and those of 10,000 strings, which don't, in 0.98–1.03. It needs the
  runtime with `StringCursor`.
- The Swift that tafla-gen generates for a versioned message gives the
  version to the message's layout, as `version: formatVersion`, rather than
  to each `TableSizer`, which no longer takes one. It needs the runtime that
  takes the version so.
- Swift writes a fixed-size vector item directly into its reserved
  bytes, using the offsets known from the schema. The item writer is
  `@usableFromInline` so that Swift 6.3 and later can compile an inlined
  table writer that calls it. The vector counts as a single field towards
  the parent's limit of eight fields for inlining.
- Swift sizes a vector of fixed-size tables in one call, with the
  runtime's new `TableSizer.addVector(count:tableSize:)`.
- Swift structs write their standalone bytes with the same stores as
  structs in a table. This requires a runtime with
  `StructWriter.bytes(of:size:_:)`.
- The Swift that tafla-gen generates writes a struct with one
  `writeStruct(size:)`, which checks the table's length once, and stores its
  scalars into the `StructWriter` that it returns at constant offsets, whose
  checks the compiler folds, rather than with a `writeScalar(_:)` of each,
  which checked each. A struct nested in another stores its scalars into its
  parent's. It needs the runtime with `StructWriter`.
- The Rust that tafla-gen generates for a versioned message gives the
  version to the message's layout, as `with_version(Self::FORMAT_VERSION)`,
  rather than to `TableSizer::versioned()` and
  `TableWriter::versioned_table_bytes()`, which the runtime no longer has.
  It needs the runtime that takes the version so.
- The Python that tafla-gen generates for a versioned message gives the
  version to the message's layout, as `version=FORMAT_VERSION`, rather than
  to each `TableWriter` and to `TableWriter.write_fields()`, which no longer
  take one. It needs the runtime that takes the version so.
- The command prints the error of a file that it can't write after the errors
  of schemas that write the same file, rather than before them, as every
  host of the `cli` module does.
- The project is named tafla rather than buffy.
- Generated code reads tables with the runtimes' `TableReader` rather than
  `ByteBuffer`, and names it `reader`. A declaration can't be named
  `TableReader`, nor `ByteBuffer` still, which the generated Java imports from
  `java.nio`.
- Schemas set a layout's offset type with `offset_type: uint16` rather than
  `offset_size: 16`.
- Generated tables are written with a sizer and a writer rather than with
  `TableBuilder`, and each generated Rust table reads its layout as a constant.
- Generated Rust fields of vectors and arrays of structs take a slice of any
  type whose reference converts into the item's fields or struct, through a
  type parameter that defaults to the generated type, so that an application
  writes the items it holds without collecting them first.
- A generated Rust getter of a vector or an array of structs returns the view
  of its items, a `<Table>Vector` or a `<Struct>Array`, which reads each item
  when it's asked for, rather than a `Vec` of every item's reader or an
  iterator over the structs, and the `<field>_view()` getter beside it is
  gone. An item whose bytes are corrupt fails when it's read, rather than
  when the getter is called. A caller that wants every item at once collects
  the view's `iter()`.
- Rust uses `TableWriter::set_fixed_vector()` for vectors of tables
  whose size is fixed and at most 128 bytes. Code generated for these
  vectors needs the Rust runtime with this method.
- Generated Rust writes a nested table whose fields' sizes the schema fixes
  whole, from the array that its `to_bytes()` returns, and sizes a vector of
  them in one call, as Go and C++ do. A message of such fields, with or
  without a string after them, is written whole too, at constant positions,
  into the bytes that the runtime's `TableWriter::table_bytes()` returns. The
  benchmarks' vector of 100 nested tables took 0.15 µs to write rather than
  0.83 µs, and the record 20 ns rather than 30 ns.
- Generated Rust getters are `#[inline(always)]`, as the runtime's reads that
  they call are, so that each compiles where it's called, to the read that
  `TableReader`'s getters make by hand. LLVM called some out of line where a
  function called several, returning each `Result` through memory. The
  benchmarks' document of 100 rows read in 10.3 ns rather than 12.6 ns, a
  table of 16 strings in 0.64 to 0.97 of the time, and a vector of tables of
  a string each in 0.67 to 0.92. Reading the vector of 100 nested tables
  into the workload's items took 296 ns rather than 277 ns. The record read
  took 5.5 ns rather than 5.0 ns, as by hand, until the runtime checked
  short strings for ASCII where it reads them, which brought both to 5.0 ns.
- A generated Rust `serialize()` is `#[inline(never)]`, but for a message
  that's written whole, so that it reads each field from `self` where it
  sizes it and again where it writes it. Inlined into a caller that held the
  fields as values, LLVM kept every field live from its size to its write,
  across the calls to `memcpy()` that copy strings, and spilled the bytes'
  pointer and length. The benchmarks' tables of 16 strings were written in
  0.69 to 0.97 of the time, 0.69 for those of 256 bytes, and tables of 15
  strings of 8 bytes and one of 256 in 0.93; lists of 100 strings or names
  took 1.01 to 1.02 times as long.
- In generated TypeScript and JavaScript, `serializeArray()` now uses
  `writeAt()` for up to 16 structs that together fit in 64 bytes. Longer
  standalone arrays still use one `StructWriter`. Arrays and vectors inside
  tables keep their existing choice of writer.
- Generated TypeScript and JavaScript write a nested table whose fields'
  sizes the schema fixes whole, with its `writeAt()`, where its parent's
  writer reserves its `SIZE` bytes, and size a vector of them in one call, as
  Go, C++ and Rust do. A message of such fields, with or without a string
  after them, is written whole too, at constant positions, into the bytes
  that the runtime's `TableWriter.tableBytes()` returns. Arrays of structs,
  and vectors of such tables, are written where the writer reserves them,
  rather than into bytes of their own: a run of fewer than 128 bytes with the
  runtime's write functions, and a longer one through a `DataView`.
- Generated C++ writes a vector of nested tables whose fields' sizes the
  schema fixes whole, with the runtime's `TableWriter::set_fixed_vector()`,
  which checks once that the table has room for the vector and writes each
  table with its `to_bytes()`, rather than field by field, and sizes it in
  one call, with `TableSizer::add_fixed_vector()`. It writes at most the
  count that it takes as it starts, and fails if a generic fields struct's
  view yields fewer or more tables. The bytes are the same. The benchmarks'
  vector of 100 nested tables took 0.108 µs to write rather than 0.364 µs.
  The code needs the C++ runtime with `set_fixed_vector()`.
- Generated TypeScript and JavaScript import the runtime's functions, then
  its classes, then its types, each in natural order, as the TypeScript
  project's oxlint configuration checks.
- A message that generated TypeScript and JavaScript write whole leaves out
  the zero bytes of its offsets in `serialize()`, whose new bytes are zero
  already, and writes them in `serializeInto()`, whose bytes needn't be.
  They were 12 of a record's 20 stores, and 96 of the 317 bytes of bytecode
  of its `serialize()`, which V8 counts against the bytecode that it inlines
  into the function that calls it.
- Generated C++ readers of tables nested in a message hold the bytes from the
  table's start, 16 bytes rather than 24, and read its offsets at constant
  positions, so their decode errors report positions from the table's start,
  as a vector item's do.
- Go writes a vector of fixed-size tables of up to 32 bytes into two
  slices reserved once for the vector. Regenerated code that uses this
  path needs the Go runtime with `TableWriter.ReserveFixedVector()`.
- The Go iterator over a vector of tables forwards the caller's decision to
  continue to the runtime's iterator. This saves an extra loop state check
  per item.
- Generated Go writers write the field offsets of a fixed-size nested table
  with at least three fields in one array assignment. This keeps more table
  writes small enough for Go to inline in their parent.
- Generated Go getters of vectors and arrays of structs return the views
  that read each item when it's asked for, a `<Table>Vector` or a
  `<Struct>Array`, rather than a slice of every item, and the separate
  `<Field>View()` getters are gone. So a corrupt item fails with the decode
  error when it's read rather than when the getter is called. Collect a view
  with its `All()` for every item at once. The Go comparison suite reads its
  vector of 100 nested tables in 1 allocation rather than 2.
- Generated Go getters and views read structs by value too, a struct's
  `MarshalBinary()` allocates exactly its size rather than appending to
  empty bytes, and a `<Struct>Array`'s `All()` steps through its bytes,
  without a bounds check for each struct.
- Generated Go getters read uint32 offsets with the Go runtime's
  `Uint32FieldOffset()`, which the compiler inlines, at the slot of each
  field, rather than through `TableReader.FieldOffset()` or `RootOffset()`, so
  that a getter is one call rather than two.
- Generated Go writes a message with 2 to 32 trailing required strings
  after zero or more fixed fields in the default layout with `AppendTable()`.
  One loop counts the strings' bytes and another writes them into new or
  reused storage.
- Generated Go writes an array of structs that lie in memory as their bytes
  do on every platform, those that `AsSlice()` can return in place, as one
  copy on a little-endian host, through the Go runtime's `CopyStructs()`,
  which regenerated code needs, rather than each struct's scalars in turn.
  The bytes are the same. Structs with a bool or a float16, or whose scalars
  Go would pad, are still written one by one, as every struct is on a
  big-endian host.
- Generated Go readers share one return through `checkedFields()` in each
  `Fields()` method. This shrinks the compiled code for the bounds and read
  checks while preserving the error of the first invalid field.
- Generated Go's `Fields()` reads a nested table's fields into the member of
  its parent's struct of fields, in place, through an unexported
  `readFields()` that the nested table's own `Fields()` calls too, rather
  than returning a struct of them that its parent copies. A message or table
  that holds a nested table reads into a pointer the same way, except an
  item of a vector, whose small struct is faster returned. In Go 1.27 on an
  Apple M2 Pro, the Go comparison suite's generated reader deserializes the
  document of 100 rows in 0.86 of the time, and the vector of 100 nested
  tables in the same time.
- Generated Go's `Fields()` of a message or table with uint32 offsets reads
  every offset, scalar and struct itself, after one comparison of each with
  the bytes past its table, rather than through a getter's call for each,
  and its nested tables and the items of its vectors inline, from the
  items' uint32 ends, which the vector's reader has checked. A nested table
  or item that would read more than 16 fields inline is read through its own
  `Fields()`. Where any read fails, `Fields()` reads the table again through
  an unexported `checkedFields()`, which reads it as before, so that it
  fails with the same error. In Go 1.27 on an Apple M2 Pro, a vector of
  nested tables reads each item in 60 instructions rather than 212, and the
  Go comparison suite's generated reader deserializes the vector of 100
  nested tables in 0.66–0.68 of the time, sums every item in 0.62–0.63, and
  deserializes the record in 0.93–0.95 and the document of 100 rows in
  0.92.
- The fast path of generated Go's `Fields()` reads each field, and each field
  of a nested table that it reads inline, into a local, and returns them in
  one composite literal, rather than assigning each to a struct of fields as
  it reads it. Go returns a struct that doesn't fit in registers from the
  stack, in loads of 16 bytes, and stored each field where it was assigned,
  a scalar or a slice's capacity in 8 bytes, so that a load straddled two
  stores, which a store can't forward to. Go stores the composite literal in
  the pairs that it loads. In Go 1.27 on an Apple M2 Pro, the Go comparison
  suite's generated reader deserializes the document of 100 rows in 0.94–0.95
  of the time, with 16 instructions more, which the Go runtime's faster check
  of short strings had made slower than before it.
- The generated C++ getter of a vector or an array of structs returns its
  view, a `<Table>Vector` or a `<Struct>Array`, which reads each item when
  it's asked for, rather than a `std::vector` of every item, and
  `<field>_view()` is removed. The view's `to_vector()` reads every item, as
  the getter did. A corrupt item of a vector fails when it's read, rather than
  when the getter is called.
- Generated C++ throws its errors through the runtime's cold functions,
  `tafla::throw_out_of_range()`, `throw_unsupported_version()` and
  `throw_too_long()`, rather than building them where it checks: a struct's
  `read()`, a versioned message's constructor, and the `serialize()` and
  `serialize_into()` of a message written whole. The errors and their
  messages are the same. The gain is in code size: in the C++ comparison
  suite, the functions that check are 2–12% shorter, and the one that sums
  a versioned document's column no longer saves registers. Their times are
  the same, within code-placement noise. It needs the runtime with those
  functions.
- Generated C++ getters are `TAFLA_ALWAYS_INLINE`, as the runtime's getters
  are, and the getter of a nested table reads it through the runtime's
  `TableReader::get_table()`, so it throws a `tafla::DecodeError` when the
  table's offset leads past the bytes, rather than returning a reader whose
  reads all fail.
- A C++ message that's written whole copies its string with the runtime's
  `tafla::copy_bytes()`, as `TableWriter` copies a string: up to 16 bytes by
  their ends, inline, rather than with a call to `std::memcpy()`. Its
  `serialize()` and `serialize_into()` are `TAFLA_ALWAYS_INLINE`, since
  Clang called the longer `serialize()` out of line. The benchmarks' record
  was written in 19.0 ns rather than 21.2 ns, and its name of 0 to 256 bytes
  otherwise as fast as before. The generated code needs the C++ runtime with
  `copy_bytes()`, and no longer includes `<cstring>`.
- Generated fields that clash with the generated code's members, or that are
  named `then` in TypeScript, are renamed.
- Generated Java getters of vectors and arrays of structs return their views,
  `<Table>Vector` and `<Struct>Array`, which read each item when it's asked
  for, rather than a `List` or an array of every item, and `<field>View()` of
  them is gone. An item whose bytes are corrupt throws a `DecodeException`
  when it's read rather than from the getter. `List.copyOf()` or `toArray()`
  reads every item at once. Java's comparison suite read its vector of 100
  tables in 0.64 µs rather than 1.13 µs, and its array of 100 structs in
  0.20 µs rather than 0.53 µs, allocating 2.9 KB rather than 6.4 KB and
  5.7 KB.
- Generated Java views of arrays of structs read a struct with its
  package-private `readUnchecked()`, after checking its index, rather than
  with `read()`, which checked its bounds again. `read()` checks them as
  before. Java's comparison suite read every struct of its array of 100
  through the view 3% faster, in 0.066 µs rather than 0.068 µs.
- Generated Python getters of vectors and arrays of structs return their
  views, `<Table>Vector` and `<Struct>Array`, which read each item when it's
  asked for, rather than a list of every item, and `<field>_view()` is gone.
  A list of the items is `list(view)`. An item whose bytes are corrupt raises
  `DecodeError` when it's read, rather than when the getter is called.
- Generated Java views of vectors iterate their items with
  `TableReader.getVectorItemEnd()`, carrying each item's end to the next, so
  that a loop over a view reads one end for each item rather than two.
  Java's comparison suite summed every item of its vector of 100 tables so
  in 0.427 µs rather than 0.490 µs.
- tafla-gen exits with 2 on wrong arguments, and 1 on a schema's errors, and
  rejects an unknown option rather than reading it as a schema. It has
  `--help`, `--version` and `--`, takes options anywhere, and reports every
  schema it can't read or write rather than stopping at the first.
- Generated TypeScript and JavaScript getters of vectors and arrays of
  structs return their views, a `<Table>Vector` or a `<Struct>Array`, which
  read each item when it's asked for, rather than an array of every item, and
  the views' own getters, `<field>View()`, are gone. A corrupt item then
  fails with `DecodeError` when it's read, rather than when the getter is
  called.
- Generated TypeScript and JavaScript views of arrays of structs check an
  index only by reading within their bytes, rather than checking it in each
  getter, which took 12% longer to sum an array's structs: an index outside
  the array throws `DecodeError`, which is a `RangeError`, rather than a
  plain `RangeError`, and it must be an integer.
- Generated TypeScript and JavaScript declare each class after the classes
  that its code reads, rather than in the schema's order: a table after its
  nested tables and structs and its vectors' views and items, and a view
  after its items, except in a cycle of tables, where a vector's view comes
  before its items. V8 reads an exported class in a method declared before
  it through a check that it's initialized, which kept the method's receiver
  on the heap: summing a vector of 100 nested tables through `get(i).pair()`
  allocated each item's reader, 4,280 bytes, and took 0.908 µs in Node 27,
  against 280 bytes and 0.825 µs now, with the runtime's inlined vector item
  reads.
- Generated Swift views are `@inlinable`, with `@usableFromInline` stored
  properties, as are structs' readers, so that a release build inlines their
  getters into the module that calls them rather than calling into the
  generated module for each field. Swift's comparison suite summed every item
  of its vector of 100 nested tables in 1.21 µs rather than 2.21 µs, and
  every struct of its array of 100 in 61 ns rather than 181 ns, as fast as
  `TableReader`'s getters by hand. The views and structs are `@frozen`, so
  that the code still compiles with library evolution.
- Generated Swift views of arrays of structs read a struct from its own
  bytes, which the check of its index keeps within the array's, so that the
  compiler folds the checks of its scalars' loads. Before, each load was
  checked against the array's length, which the compiler can't prove it
  within where it can't see where the bytes came from, such as in a function
  that takes the view: a loop there checked every struct and wasn't
  vectorized. Summing an array of 100 structs in such a function took 66 ns
  rather than 114 ns, and reading the comparison suite's last struct 7.2 ns
  rather than 7.9 ns.
- A generated Swift message's `layout` is an inlinable computed property
  rather than a `static let`, which a caller in another module reads through
  an accessor that it can't see into. The layout is then built in the code
  that reads with it, as the runtime's `TableLayout.default` is, so that the
  getters inlined into a caller know its offset type, rather than loading it
  and switching on it at each of the message's fields. The comparison suite
  then read the last struct of its array of 100 in 4.1 ns rather than 7.1 ns,
  the last item of its vector of 100 nested tables in 21.8 ns rather than
  25.3 ns, and its record in 115 ns rather than 122 ns.
- Generated Swift getters, a versioned message's initializer and a vector
  view's subscript are `@inline(__always)`, as the runtime's reads are, so
  that they're inlined into the caller, whose layout folds the switches on
  the offset type away, rather than judged by their size before it. A
  message or table holds its bytes, rather than a `TableReader`, and each
  getter makes the reader of its type's layout, so that the layout is a
  constant even in a function that takes the message or table as a
  parameter. Swift's comparison suite read a vector of 100 nested tables in
  0.241 µs rather than 0.423 µs, its last item in 6.9 ns rather than
  21.6 ns, summed every item, through a function that takes each one, in
  0.327 µs rather than 0.353 µs, and summed a document's column in 35 ns
  rather than 52 ns.
- Generated Swift forces a nested table's `write(to:)` inline into its
  parent's, with `@inline(always)` from Swift 6.3 and `@inline(__always)` in
  Swift 6.2, so that the root's layout is a constant in the writes of the
  tables nested in it too, rather than loaded from the writer and switched
  on at each field. Swift 6.4 weighs `@inline(__always)` against the
  function's size. `@inline(always)` makes the public methods `@inlinable`.
  The `add(to:)` of a table that a vector holds, or that is nested in one,
  is forced inline too, since its parent sizes it for each item; that of a
  table sized once is left to the optimizer, since a document's columns
  forced inline made its serialization some 5% slower. A table that holds
  itself, or whose methods write more than 8 fields with those of the tables
  inlined into them, is left to the optimizer, as C++'s are past 64, so that
  the code of tables nested many levels deep grows linearly. Swift's
  comparison suite wrote a vector of 100 nested tables in 0.60 µs rather
  than 0.93 µs, and lists of 100 and 10,000 name tables in 5–6% less time.
- Generated TypeScript and JavaScript modules are named in kebab-case,
  rather than in camelCase: the schema's file name with a `-` for each `_`,
  such as `point-cloud.ts` of `point_cloud.tafla` rather than
  `pointCloud.ts`. Its other characters stay as they are. This breaks the
  imports of code generated before: an application that regenerates its
  modules imports them by their new names.
- tafla-gen works out the rooms of C#'s `SerializeTo()` and `MaxByteLength()`
  and of TypeScript's and JavaScript's `serializeInto()` and `room()` with
  one calculation, from the sizes that it lays out fixed fields with: each
  field's fixed bytes, counts and most padding, the strides of arrays and
  vectors, and the vectors whose items' rooms vary. It counts them in a
  `u64` that saturates, on every host, as both targets did since their
  WebAssembly fixes. The code that it generates is the same.
- tafla-gen checks the names of a definition's fields and of an enum's
  values with one check: each is `snake_case` and declared once, and no two
  valid names are one name in camelCase. Each passes its own help for a
  camelCase collision. The errors, their order and their positions are the
  same.
- tafla-gen finds the tables that a definition holds, nested or as a
  vector's items, with one iterator over its fields, which TypeScript's
  order of classes, Go's `Fields()`, C++'s and Swift's inlining and
  Python's missing fields share. Go, C++ and Swift no longer copy each
  definition's tables into a vector to search them. The code that it
  generates is the same.
- Go: a message's sizes add nothing for an absent optional field, rather
  than calling `TableSizer.AddAbsent()`, which the runtime deprecates, since
  the sizer no longer counts the root's fields. The code builds with the
  runtime before and after this change, as the code generated before does.
  The Go, Rust and Swift runtimes' sizers check a table's length once, so a
  message too long for its offset type fails naming its last field, with
  the length of all its fields, as Java's and C#'s did. C++'s still name
  the field that makes it too long.

### Fixed

- Generated Python imports the runtime's `FixedFields` as `_FixedFields`.
  The fields of a message, table or struct named `Fixed` are a class
  named `FixedFields` too, which hid the runtime's, so that the module
  failed to load with a `TypeError`. A schema can now declare `Fixed`,
  and `FixedFields`, which the checker used to reject for every target.
  Regenerate to get the import; code generated before still runs.
- Generated TypeScript and JavaScript write every float16 NaN as `0x7e00`
  in arrays of structs and vectors of fixed-size tables, including nested
  fields. The `DataView` used for long runs could keep a sign or payload.
  Regenerate with a runtime that exports `float16Bits()`.
- Generated Rust puts the `{` of a method whose parameters lie on lines of
  their own on a line of its own when the line of its result is wider than
  rustfmt allows it to share, as for the `iter()` of a vector of a table
  whose name has 20 to 32 characters, so that `cargo fmt` leaves it as it
  is. From 33 characters, rustfmt breaks the result's type too, which
  tafla-gen doesn't. `tests/fixed_vectors.tafla`'s `Past128ByteItemLimit`
  checks it.
- Generated Rust writes a call whose last argument is a closure as rustfmt
  does: when the call is too long for its line, or its arguments are wider
  than rustfmt's `fn_call_width`, the others stay on the call's line and the
  closure's body takes a block, as in
  `writer.set_fixed_vector(2, self.items, |item| {`, so that `cargo fmt`
  leaves the code that writes a vector of small tables alone. A closure
  that doesn't fit on a line of its own takes a block too. The vectors of
  `tests/fixed_vectors.tafla`'s `Pair`, now `optional_items` and
  `required_items`, check it.
- A declaration named `Infinity` no longer hides the numeric infinity that
  generated TypeScript and JavaScript return when a nested table's size
  estimate exceeds its offset limit. The generated code now type-checks
  and `room()` returns a number for these schemas.
- tafla-gen keeps declarations from taking the names of the constants of the
  generated Java classes, `ALIGNMENT`, `LAYOUT`, `SIZE` and those of the
  `VarHandle`s, such as `INT32`. A constant hid a table or struct of its name
  within the class, so that the code of a table that nested it didn't compile.
- tafla-gen keeps declarations from taking the names `SerializeInto` and
  `SerializeCounted`, the methods of a C# message's fields, which a type of
  that name hid within them, so that its code didn't compile.
- Generated TypeScript structs are written into bytes of their own.
- The `fields()` of generated JavaScript's vectors of tables and arrays of
  structs casts its new array to the type of its items in `JSDoc`, so that
  it returns the type its `@returns` tag names rather than `any[]`.
- Generated Python structs reject negative offsets and out-of-range values.
- tafla-gen rejects fields whose names are the same in camelCase, names that
  clash with generated code, definitions too wide for a Java record, and
  definitions that nest too deeply, rather than generating code that doesn't
  compile or overflowing its stack. It checks for cycles in linear time, keeps
  generated files within `--out`, and lines up the carets of its errors under
  tabs.
- In generated TypeScript and JavaScript, a schema's names no longer hide the
  built-ins that the code refers to. The view of an array of a struct named
  after a typed array, such as `Uint8`, hid the built-in `Uint8Array`, so
  that `Uint8.serialize()` threw a `TypeError`, and a declaration named
  `DataView` or `Float16Array`, or the view of an array of `Float16`s, kept
  code that names the built-in from type-checking. A module that declares
  such a name now refers to the built-in through `globalThis`, as
  `globalThis.Uint8Array`, and still declares and exports the schema's name.
- In generated TypeScript and JavaScript, a struct's `read()`,
  `serialize()` and `serializeArray()` break the lines that a long name makes
  wider than 80 characters, as oxfmt does.
- tafla-gen finds which Python messages and tables hold a field that may be
  missing, in themselves or in a table nested in them or a vector's item, in
  one pass over the schema, rather than by a search from each table, which
  took time quadratic in the length of a chain or cycle of vectors of tables.
  On an Apple M2 Pro, the command generates Python for 2,048 tables that each
  hold a vector of the next in 49 ms rather than 323 ms, and for a cycle of
  them in 49 ms rather than 662 ms. The generated code is unchanged.
- tafla-gen skips a byte-order mark at the start of a schema, points at the
  first bytes of a schema that aren't UTF-8, and rejects doc comments that
  hold control characters, rather than generating Rust that doesn't compile.
  Javadoc writes `&`, `<`, `>` and `@` from doc comments as HTML entities,
  and `JSDoc` writes `@` as one, so that a line such as `@deprecated` can't
  become a tag, and a schema's path in a generated header can't end its
  comment or hold a Unicode escape that Java reads.
- tafla-gen checks every length and position of the fields that it lays out
  itself, which one calculation now gives every target. Its WebAssembly
  module, whose `usize` has 32 bits, wrapped the length of nested tables
  longer than `uint32` offsets address, of a message whose fields were each
  short enough but too long together, and of one that only the count of a
  string after them made too long: generated TypeScript and C# requested too
  few bytes and wrote the fields at wrapped positions, generated C++ did for
  the string's count, and generating C++ trapped for the nested tables. Such
  tables and messages are now written field by field, as the native command
  writes them, and fail at run time as too long. Go, like the other targets,
  counts the count of a string after a message's fixed fields when it
  decides to write the message whole, so a message that can never fit its
  offset type is written field by field, and fails with the same error.

[Unreleased]: https://github.com/snovader/tafla/commits/main/rust/gen
