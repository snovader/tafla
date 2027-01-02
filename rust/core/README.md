# tafla

Binary tables of scalars, strings, arrays and structs, in tafla's format.
`TableBuilder` writes a table at its exact size, copying arrays in bulk,
and `TableReader` reads fields back by offset, borrowing arrays, strings and
structs from the bytes. Every read checks that it stays within the bytes it was
given. The crate requires Rust 1.101 or later.

```rust
use tafla::{TableReader, DecodeError, TableBuilder, TableLayout};

// A format's header, shared by its writer and its readers
const FORMAT_VERSION: u32 = 1;
const LAYOUT: TableLayout<true> = TableLayout::DEFAULT.sized().with_version(FORMAT_VERSION);

let timestamps = vec![0_u32, 86_400];
let values = vec![21.75_f32, 18.5];

let mut series = TableBuilder::new(2, TableLayout::DEFAULT)?;
series.set_u32_array(&timestamps)?; // borrowed until the table is written
series.set_f32_array(values.clone())?; // or owned

let mut builder = TableBuilder::new(3, LAYOUT)?;
builder.set_f64(59.3293)?;
builder.set_str("Europe/Stockholm")?;
builder.set_table(series)?; // written straight into the table
let bytes = builder.into_bytes()?;

let reader = TableReader::new(&bytes, LAYOUT);
let version = reader.version()?;
if version != FORMAT_VERSION {
    let supported = FORMAT_VERSION;
    return Err(DecodeError::UnsupportedVersion { version, supported }.into());
}

let latitude = reader.get_f64(reader.root_offset(0)?)?;
let time_zone = reader.get_str(reader.root_offset(1)?)?;
let table = reader.root_offset(2)?;
let times = reader.get_u32_array(reader.field_offset(table, 0)?)?;
let read = reader.get_f32_array(reader.field_offset(table, 1)?)?;
let rows: Vec<_> = times.values().zip(read.values()).collect();

assert_eq!((latitude, time_zone), (59.3293, "Europe/Stockholm"));
assert_eq!(read.to_vec(), values);
assert_eq!(rows, [(0, 21.75), (86_400, 18.5)]);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Records at fixed offsets without a header or offsets, such as stream frames,
are better written and read with the standard library's `to_le_bytes()` and
`from_le_bytes()`.

`TableSizer` and `TableWriter` write a table whose fields are known before
it's written, as the code that tafla-gen generates writes its tables. The
sizer counts the table's length from its fields, and its writer writes the
same fields, in the same order, into bytes of that length, without recording
them first as `TableBuilder` does. The builder then writes its fields through
a `TableWriter` too, so the two write the same bytes, and the sizer's
`writer()` returns `TableBuilder`'s errors. Since the sizer checks the
table's length once, with every field added, its `BuildError::TooLong` names
the root's last field and the length of all its fields, where the builder's
names the field that made the table too long and the length after it.

`TableWriter` is the target of the generated code, whose calls follow from
the schema, so it doesn't check them again. Its contract:

- Fields are set in index order, each once, as the sizer added them, and
  each vector item is followed by its `set_item_end()` unless
  `set_fixed_vector()` writes the whole vector. An absent field, which
  the sizer adds nothing for, is set with `set_absent()`.
- A field index outside its table, or an item outside its vector, writes an
  offset or item end over another slot or field, so the table's bytes are
  undefined. Every write still stays within the writer's bytes: one whose
  slot lies past them writes nothing, and `into_bytes()` returns an error.
- Fields that differ from those the sizer counted, in their lengths or
  number, write nothing past the bytes, and `into_bytes()` returns
  `BuildError::NotAsSized`.
- `into_bytes()` reports the first error the writer found. After a failed
  write, `set_structs()` and `set_fixed_vector()` can still call `to_bytes`.
  Which conversions run then depends on the room left in the table.
- A nested table or vector item with an offset type of its own is written
  between `start_table_with_offset_type(fields, offset_type)` and
  `end_table()`, which returns to its parent's offset type. The writer
  doesn't check such a table's length against its offset type: it's sized
  by a `TableSizer` of its own, of a headerless layout of that offset type,
  whose `byte_length()` returns `BuildError::TooLong` for a table too long
  for it, and whose length the parent's sizer adds with `add_table_bytes()`.
- A vector whose items are aligned is started with
  `set_vector_aligned(index, count, alignment)`, and each item ends with
  `set_item_end_aligned(vector, item, alignment)`, rather than with
  `set_vector()` and `set_item_end()`. The sizer has no call of its own for
  it: it adds the vector with `add_vector(count)`, and calls
  `add_table(alignment)` before each item, the first included. It then
  counts the first item's padding after the count and the ends, where the
  writer puts it before them, which is the same number of bytes.

Rust's writer also reports an index past its table's fields, as
`BuildError::TooManyFields`, and an item past its vector's count, as
`BuildError::NotAsSized`, since the `WriterParent` and `VectorPosition` that
the generated code hands back already carry the counts: it cost nothing
measurable. The others don't keep a count for each nested table, so the
contract doesn't promise it. Hand-written tables use `TableBuilder`, which
checks every field.

The generated code writes a table of fields whose sizes the schema fixes
whole, at positions that it works out: a nested one from its bytes, which
the sizer's `add_table_bytes()` adds and the writer's `copy_table()` copies,
and a message of such fields, and a string after them, into the bytes that
`TableWriter::table_bytes()` returns with its header, without a sizer and a
writer. For a vector of small fixed-size tables, `set_fixed_vector()`
writes all the ends and tables into the space the sizer counted.
Like Go's `AppendTable()`, these are for the generated code, outside
the compatibility promise of the rest of the API, and may change with the
generator.

## Format

All values are little-endian. A table is its header, one offset per field
and then the fields in the order they were set:

- The header holds the table's byte length when the layout is `sized`, and
  then the version that `with_version()` gave it.
- Header slots, offsets, counts and vector item ends are all of the
  layout's offset type, `OffsetType::Uint8`, `Uint16` or `Uint32`, whose
  offset size is 1, 2 or 4 bytes. It limits the table to 255 bytes, 64 KiB or
  4 GiB.
- Offsets count from the table's start. A table nested with `set_table()`
  or in a vector has no header, unless its layout gives it one, and its
  offsets count from its own start. It can have an offset type of its own:
  its parent writes the offset of the field, or the vector's count and
  ends, in the parent's offset type, and a table field of another offset
  type than its parent's is read from its offset to the end of its parent.
- A field that a format lets be absent has the offset 0 and no bytes, so
  that the values of the others follow one another as usual.
  `TableBuilder::set_absent()`, and `InPlaceTable`'s and `TableWriter`'s,
  write it, and a reader of the field compares its offset with 0, or a
  nested table's field offset with the table's position, before it reads
  the field. Only the format decides which fields may be absent: a field
  read without the comparison reads the bytes at the table's start.
- A struct is its scalars, one after another without padding, which
  `set_struct()` writes from their bytes and `get_struct()` returns.
  When the size is known at compile time, `get_fixed_struct::<N>(position)`
  borrows the same bytes as a `&[u8; N]`.
- Arrays, strings and arrays of structs start with their count. Arrays are
  padded so that their elements are aligned to their size from the table's
  start, and arrays of structs to the size of their largest scalar.
  `set_table()` aligns a nested table to the largest alignment of its arrays
  when given its builder, and to 4 bytes by default when given bytes.
- An array of bools is a `u8` array of 1 and 0, which `set_bool_array()`
  writes from bools and `get_bool_array()` reads into a new `Vec<bool>`,
  true where a byte isn't 0. `get_u8_array()` reads its bytes in place,
  which aren't viewed as bools, since a `bool` of any byte but 0 or 1 is
  undefined behavior.
- A float16 is an IEEE 754 binary16, which `F16` holds as its bits, since
  Rust's own `f16` isn't stable in the crate's minimum Rust version.
  `set_f16()` rounds an `f32` to it and `get_f16()` widens it back exactly.
  Arrays of them are aligned to 2: `set_f16_array()` writes `F16`s as their
  bits, and `get_f16_array()` reads them in place as an `ArrayView<F16>`,
  whose elements `F16::to_f32()` widens.
- A vector starts with its item count, then the end of each item, counted
  from the vector's start, and then the items, so `Vector::get()` finds any
  item from two ends without reading the others. An item without a header
  and with its parent's offset type is read in place, from the bytes that
  `Vector::get_in_place()` returns, which run on to the end of its parent's,
  since its offsets may lead past its end. Any other item is read from its
  own bytes, which `Vector::get()` returns. `Vector::get_table()` and
  `Vector::tables()` take the item's offset type and choose between the
  two, for a headerless table that is an item of vectors in parents of
  several offset types.
- A vector's items follow one another without padding, unless the vector
  is written with an alignment, 2, 4 or 8, with
  `TableBuilder::set_vector_aligned()`. Each item then starts at a multiple
  of it from the start of the table that holds the vector: the padding of
  the first item lies before the vector's count, and that of each later
  item after the item before it, whose end includes it. The last item has
  none after it, and an empty vector none at all. The padding counts
  towards the length of the table that holds the vector, so an item as long
  as its own offset type addresses still fits. A reader finds the items as
  it finds those of any vector.
- A vector of strings is laid out as a vector is, with each string's UTF-8
  as an item, without a count of its own, and the strings one after another
  without padding. `TableBuilder::set_str_vector()` and
  `TableWriter::set_str_vector()` write it from a list of strings.

The crate writes the same bytes as the TypeScript runtime, `tafla` on
npm, for the same fields, and reads its tables; `tests/compatibility.rs` checks
tables that it wrote, and `tests/conformance.rs` reads and rebuilds the
repository's conformance suite, which covers the whole format.

## Borrowing and copying

- **Builders borrow or own their values.** Array setters take anything that
  converts into a `Cow` of the element type: a slice or `&Vec` is borrowed
  until the table is written, and a `Vec` is owned. `set_str()` takes a
  `&str` or a `String` the same way. The borrow checker keeps borrowed values
  from changing before the table is written.
- **Write a table with `into_bytes()` once the builder is done.** It writes
  the table and frees the builder, and frees the builder's records of its
  fields as a whole when none of them owns its values, rather than dropping
  each one. `to_bytes()` writes the same bytes and keeps the builder, to
  write or nest again.
- **Nest builders rather than bytes.** `set_table()` and `set_vector()` take
  a `TableBuilder`, owned or borrowed, and write it straight into its parent,
  so the outermost table allocates and writes all the bytes once. A table
  nested as bytes was written into an allocation of its own and is copied,
  and so is a builder with a header. A headerless builder writes directly
  even with an offset type of its own.
- **Align a vector's items to borrow their arrays.** `set_vector()` saves
  the padding, and leaves an item's arrays wherever the items before it
  end, so an `ArrayView` of one borrows a slice, with `as_slice()` or
  `to_cow()`, only when it happens to be aligned.
  `set_vector_aligned(items, Alignment::Eight)` starts each item at a
  multiple of 8 from the table's start, so that an item's array of `f64`s,
  or of any smaller element, is borrowed from a table that starts at a
  multiple of 8 in memory, on a little-endian host. Give it the largest
  element size of the arrays that the items hold. An `ArrayView` reads
  either vector's arrays in place through `get()`, `iter()` and `values()`.
- **Record nested tables in place.** `set_table_with()` and
  `set_vector_with()` record a nested table, or each item of a vector of
  them, straight among the builder's own fields, rather than from a builder
  of their own: a closure sets the fields on the `InPlaceTable` that it's
  given, whose setters are the builder's. The builder is borrowed meanwhile,
  so only the `InPlaceTable` sets fields. They write the bytes that nested
  builders write, and leave the builder as it was if the closure returns an
  error, leaves fields unset or panics. A table nested from a builder or
  bytes, with `set_table()` and `set_vector()`, is still what a table built
  elsewhere, or reused, needs.

  If you know the total number of fields to record, construct the
  builder with `with_field_capacity()` to save reallocations. Count the
  root's fields, each vector item's fields and those of any other tables
  recorded in place. Only use a count from trusted inputs. The builder
  allocates the space immediately, and an underestimate can cost more
  than letting the builder grow on its own.

  ```rust
  # use tafla::{BuildError, TableBuilder, TableLayout};
  let items = [(1.0_f32, [2.0_f32, 3.0]), (4.0, [5.0, 6.0])];

  // Items of a float32 and a nested table of two
  let records = 1 + 4 * items.len();
  let mut builder = TableBuilder::with_field_capacity(1, TableLayout::DEFAULT, records)?;
  builder.set_vector_with(items.len(), 2, |index, item| {
      let (value, pair) = items[index];
      item.set_f32(value)?;
      item.set_table_with(2, |nested| {
          nested.set_f32(pair[0])?;
          nested.set_f32(pair[1])
      })
  })?;
  let bytes = builder.into_bytes()?;
  # Ok::<(), BuildError>(())
  ```
- **Arrays are read in place.** `TableReader`'s array getters return an
  `ArrayView`, which reads elements from the bytes at any alignment and in
  any host byte order. `as_slice()` returns them as a slice when the host is
  little-endian and the elements are aligned to their type in memory, and
  `to_cow()` falls back to a copy otherwise. `TableBuilder` aligns arrays
  from the table's start, so they're aligned in memory when the table is, as
  a `Vec<u8>` from the system allocator typically is but isn't guaranteed to
  be. To collect transformed elements or combine columns, use `values()`
  with `map` or `zip`, as in the example above. It reads the same elements
  as `iter()` and lets the standard library specialize collection. Byte
  arrays, strings, structs and vector items are always slices.
- **Vectors of strings are read a string at a time or whole.**
  `get_str_vector()` returns a `StringVector`, whose `get()` reads one
  string from its end and the end of the one before it, without reading the
  others, and whose `iter()` reads each in turn. `to_vec()` reads every
  string into a `Vec<&str>`, checking their run of bytes as UTF-8 at once,
  which read lists of ASCII in 0.34–0.92 times the time of reading each
  string. Every string is a `&str` borrowed from the bytes.
  `TableReader::get_str_vector_item()` reads one string from a count that
  the caller keeps, rather than the view, as a binding to another language
  does.

  ```rust
  # use tafla::{TableBuilder, TableLayout, TableReader};
  let tags = ["small", "größer", "最大"];

  let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
  builder.set_str_vector(tags.as_slice())?; // borrowed, or a Vec<&str> owned
  let bytes = builder.to_bytes()?;

  let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
  let read = reader.get_str_vector(reader.root_offset(0)?)?;
  assert_eq!(read.get(1), Some(Ok("größer")));
  assert_eq!(read.to_vec()?, tags);
  # Ok::<(), Box<dyn std::error::Error>>(())
  ```

## Performance

`benchmarks/` compares the runtime with the flatbuffers, prost, rmp-serde
and rkyv crates on the workloads that every language's benchmarks run, as
its README describes. Its fastest samples, on an Apple M2 Pro:

- **Arrays are written in bulk.** A document of 100,000 rows of three
  columns, 1.2 MB, took 16 µs to write, about as long as rkyv, which copies
  arrays whole too, and 7 to 51 times faster than flatbuffers, prost and
  rmp-serde, which write them element by element. The builder writes the
  table at its exact size, appending to reserved capacity rather than zeroing
  it first.
- **Arrays are read in place.** Reading the document, with its columns as
  slices from `ArrayView::to_cow()`, took 9.7 ns at 100 rows and at
  100,000. rkyv took 15 µs to copy the large document's columns out of its
  archive, and the others 0.2 to 1.3 ms.
- **Read arrays whole.** An `ArrayView`'s iterator reads each element
  without a check of its own: summing the document's 100,000 floats through
  it took 86 µs, bound by the additions, as long as through flatbuffers' and
  rkyv's accessors. `get_f32()` at each position would check every read and
  return early from the loop on an error.
- **Small tables are quick to write and read.** A table of two `f64`s, an
  `i64` and a 16-byte string took 59 ns to write, including allocating the
  builder's record of fields and the table, and 5.0 ns to read.
- **Record nested tables in place.** A vector of 100 tables that each nest
  another, recorded in place with `set_vector_with()` and
  `set_table_with()`, took 3.1 µs to write, in 4 allocations, against
  1.4 µs through prost, 2.8 µs through rmp-serde and 3.7 µs through
  flatbuffers. A builder for each of its 200 tables took 8.8 µs, in 208
  allocations, on 2026-11-13, since each allocated its record of fields. It
  took 0.23 µs to read.

These figures are of a release profile with link-time optimization across
crates and one codegen unit, which an application sets in its `Cargo.toml`:

```toml
[profile.release]
lto = true
codegen-units = 1
```

Cargo's default release profile is slower. In one comparison of the
profiles, each built once, the code that tafla-gen generates took 88 ns to
write the benchmarks' document of 100 rows with the default profile, and
42 ns with this one. The two settings gain most together: `lto = true` alone
took 77 ns and `lto = "thin"` 67 ns, and `codegen-units = 1` alone 85 ns,
which is within what the placement of the code moves this row.

## Conversions

Each setter takes its field's own Rust type, such as `u8` for a `uint8` and
`f32` for a `float32`, so the caller converts a value to it, with `as` or
`TryFrom`, and the runtime writes it as it is, but for a `float16`, which
Rust has no stable type for, so its setter takes an `f32` and rounds it:

| Value                                    | Written as                                                                                                          |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| An integer outside its field's range     | Not expressible. `as` keeps the low bits (`300_i32 as u8` is 44), and `u8::try_from()` returns an error.            |
| A fraction or NaN for an integer field   | Not expressible. `as` truncates and saturates (`1.5_f64 as u8` is 1, and `f64::NAN as u8` is 0).                    |
| An `f64` too large for an `f32`          | `as f32` makes it infinity of its sign, and rounds other values to the nearest `f32`, which the setter writes.      |
| An `f32` for a `float16`                 | `set_f16()` and `F16::from_f32()` round it to the nearest float16, ties to even, as `SPEC.md` describes: a magnitude of 65,520 or more to infinity of its sign, one below 2^-14 to subnormals and at most 2^-25 to zero of its sign, and a NaN to the quiet NaN `0x7e00` of its sign, without its payload. An `f64` that's converted to an `f32` first is rounded twice, which can differ from rounding it once. |
| A lone surrogate in a string             | Not expressible: a `&str` is always UTF-8.                                                                          |

## Validation and errors

Validation is always on:

- Every read checks its range against the bytes the `TableReader` was given
  and returns a `DecodeError` if it would leave them. Strings must be valid
  UTF-8. A truncated or corrupted buffer therefore returns an error rather
  than values from outside it, and no bytes make a read panic.
- `DecodeError::OutOfRange` gives the read's position and length and the
  bytes available, and `DecodeError::InvalidUtf8` has the `Utf8Error` as its
  source.
- `get_vector()` checks the vector's count and ends, and each item is checked
  when `Vector::get()` or the iterator reads it, which returns a `Result`. An
  item that ends before the one before it is
  `DecodeError::ItemEndsBeforeStart`.
- `get_str_vector()` checks a vector of strings' count and ends as
  `get_vector()` does, and each string is checked when it's read, as UTF-8
  on its own: an end that splits a character fails the strings on both
  sides of it, with `DecodeError::InvalidUtf8` at the position of each
  one's first byte. `to_vec()` returns what reading each string returns,
  or the error of the first that fails.
- `TableReader` doesn't compare versions. A reader returns
  `DecodeError::UnsupportedVersion` when `version()` isn't one it reads, as
  the example does, so that every decoding failure is a `DecodeError`. A
  reader of a format whose later versions append fields, which reads its
  earlier versions too, returns `DecodeError::VersionOutsideRange` for a
  version before its first or after its own.
- Checks can't tell a value that was corrupted within range from a real one,
  such as an offset that points at another field. A format that needs that
  guarantee can add a checksum.

`TableBuilder` returns a `BuildError`, whatever the values' bytes, rather
than panicking, since WebAssembly builds abort on panic:

- A setter returns an error for a field beyond the number the table was
  created with, or one that would make the table too long for its offset
  type, and leaves the builder as it was, as `set_struct_array()`
  does for bytes that aren't a whole number of structs. `into_bytes()`,
  `to_bytes()` and nesting a builder return an error while fields are left to set. A version
  that doesn't fit, or a header too long for its offset type, is an error
  from the constructor.
- Writing a table, and dropping a builder that owns those nested in it,
  takes the thread's stack for each level that tables nest, and a stack
  overflow aborts the process. Builders nest in one another at any depth: a
  builder that would make more than `TableBuilder::MAX_IN_PLACE_DEPTH`, 256,
  tables one within another, its parent's own included, is written into its
  bytes when it's set, so writing and dropping recurse into at most 256
  tables. Tables recorded in place, whose depth is the caller's own
  recursion, nest at most 256 deep, the builder's own table included, as
  tafla-gen counts tables nested in place: `set_table_with()` and
  `set_vector_with()` return `BuildError::TooDeep` for one deeper, before
  its `fill` runs, so a fill that recurses stops there. A builder set in
  the deepest of them is written into its bytes while every `fill` around
  it runs, and the 512 tables then on the stack fit in 2 MiB, Rust's
  default for a spawned thread, in a debug build.
- The compiler offers a layout's `version()` and `TableReader::version()`
  only for a layout with a version, through `TableLayout`'s `VERSIONED`
  parameter.
