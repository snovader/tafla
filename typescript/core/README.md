# tafla

Binary tables of scalars, strings and typed arrays. `TableBuilder` writes a
table at its exact size, copying typed arrays in bulk, and `TableReader` reads
fields back by offset, with arrays as views of the bytes where it can. Every
read checks that it stays within the bytes it was given.

```ts
import {
    getFloat32Array,
    getString,
    TableBuilder,
    TableLayout,
    TableReader
} from 'tafla';

// A format's header, shared by its writer and its readers
const FORMAT_VERSION = 1;
const LAYOUT = TableLayout.create({ sized: true, version: FORMAT_VERSION });

const series = new TableBuilder(2);
series.setUint32Array(timestamps); // a Uint32Array is copied as bytes
series.setFloat32Array(values); // a number[] would be converted first

const builder = new TableBuilder(3, LAYOUT);
builder.setFloat64(59.3293);
builder.setString('Europe/Stockholm');
builder.setTable(series); // written straight into the table
const bytes = builder.bytes();

const reader = new TableReader(bytes, LAYOUT);
if (reader.version() !== FORMAT_VERSION) {
    throw new Error('Unsupported format version');
}

const latitude = reader.getFloat64(reader.rootOffset(0));
const timeZone = getString(reader, reader.rootOffset(1));
const table = reader.rootOffset(2);
const read = getFloat32Array(reader, reader.fieldOffset(table, 1));
```

Import only the operations your code uses. A `TableReader` holds the bytes and
the layout. Its scalar and offset methods, such as `getFloat64()` and
`rootOffset()`, are always available. Reads of strings, arrays, structs and
vectors are separate functions. A bundler can drop the others even when you use
the reader. The same applies to sizing and writing.

```ts
import { addFloat32Array, setFloat32Array, TableSizer } from 'tafla';

const sizer = new TableSizer(1);
addFloat32Array(sizer, values.length);
const writer = sizer.writer();
setFloat32Array(writer, 0, values);
const tableBytes = writer.bytes();
```

When migrating, move the receiver to the first argument of each bulk operation.
For example, `reader.getString(offset)` becomes `getString(reader, offset)`. The
checked `TableBuilder` keeps its methods, including `builder.setString(value)`.
Regenerate TypeScript and JavaScript with the matching tafla-gen.

`StructWriter`, and the read and write functions, one of each per scalar type,
such as `readUint32()` and `writeFloat64()`, read and write records at fixed
offsets, such as stream frames, without a header or offsets. The write functions
write into a `Uint8Array` at an offset, and throw a `RangeError` for a value
that doesn't lie within it, before converting the value and without writing any
of it.

`TableSizer` and `TableWriter` write a table whose fields are known before it's
written, as the code that tafla-gen generates writes its tables. The sizer
counts the table's length from its fields, and its writer writes the same
fields, in the same order, into bytes of that length. `TableBuilder` records its
fields and counts their length as they're set, and then writes them through a
`TableWriter` too, so the two write the same bytes.

The same import works in Node and in a browser. The Node build requires
[Node 24.13.1](https://nodejs.org/en/blog/release/v24.13.1) or later on the 24.x
line, or Node 26 or later. It imports `Buffer` from `node:buffer` to count,
write and copy UTF-8 directly in a `Uint8Array`. The portable build has no Node
dependencies. In both builds, generated serializers such as
`serializeDocument()` return a fresh, plain `Uint8Array` whose backing buffer
holds exactly the serialized bytes.

The sizer's `writer()` writes into new bytes. Pass an existing `Uint8Array` to
`writer(bytes)` to reuse that storage. The writer's `bytes()` returns the view
that holds the table. Reusing the buffer changes the view and any arrays read
from it in place. Start the buffer at a multiple of 8 bytes from the start of
the `ArrayBuffer` to keep arrays aligned.

A generated function such as `serializeDocumentInto(fields, bytes)` writes
directly into the caller's bytes in a single pass when there's room for the
largest possible encoding of the fields. Otherwise it counts the bytes first. If
the table doesn't fit, it throws a `RangeError` before writing anything.

For the length or a few elements of a multibyte scalar array, take a view such
as `new Float32View(reader, position)`. The view checks once that the count and
the entire array fit, even on unaligned input. Its `length()` returns the number
of elements and `get(index)` reads one in place. An index outside the array or
one that isn't an integer throws `RangeError`. Invalid bytes throw
`DecodeError`. The views of 16-, 32- and 64-bit signed integers, unsigned
integers and floats take the same arguments.

Keep the view only as long as needed. It retains the reader and its buffer, and
its count belongs to the table it was created from. Take a new view after
rewriting the table. To read many elements, take the typed array once with
`getFloat32Array(reader, position)`.

`TableWriter` is the target of the generated code, whose calls follow from the
schema, so it doesn't check them again. Its contract:

- Fields are set in index order, each once, as the sizer added them, and each
  vector item is followed by `setItemEnd(writer, vector, item)`.
- A field index outside its table, or an item outside its vector, writes an
  offset or item end over another slot or field, so the table's bytes are
  undefined. Every write still stays within the writer's bytes: one whose slot
  lies past them writes nothing.
- Fields that differ from those the sizer counted, in their lengths or number,
  throw a `RangeError` rather than end past the bytes, and `bytes()` throws a
  `BuildError` when they didn't fill them.

Rust's writer also reports an index past its table's fields, since the parent
that the generated code hands back already carries the count. The others don't
keep that count for each nested table, so the contract doesn't promise it.
Hand-written tables use `TableBuilder`, which checks every field.

## Operations for generated code

The entry `tafla/generated` supplies operations that depend on the generator's
knowledge of a schema. They can change with tafla-gen. Both entries share the
same classes and scratch storage on each platform. A vendored copy of
`dist/runtime.js` exports all the names that `tafla-gen --runtime` needs.

- `schemaLayout(options)` makes a private layout for a message or nested table
  from the options already checked by tafla-gen. Without options it returns the
  shared default. `newTableReader(bytes, layout)` and
  `newTableSizer(fields, layout)` accept that layout. The public constructors
  take a `TableLayout`, such as the exported `PAGE_LAYOUT` or one checked by
  `TableLayout.create()`.
- `readVersion(bytes, position, size)` reads a version slot of `size` bytes at
  position 0, or at `size` after a length slot. It throws `DecodeError` if the
  header doesn't fit in the supplied bytes.
- `addTableBytes(sizer, count, byteLength)` adds a nested table or the items of
  a vector of fixed-length tables in one call.
- `reserveTableBytes()`, `reserveTableVector()` and `reserveStructArray()` take
  a writer first. They write the field's offset and any counts, padding or item
  ends, and return the position in `writer.target()` where the caller writes the
  data.
- A nested table whose offset type differs from its parent's starts with
  `startTable(fields, offsetType)`, on the sizer and on the writer, with
  `'uint8'`, `'uint16'` or `'uint32'`, and ends with
  `endTableWithOffsetType(sizer, parent)` or
  `endTableWithOffsetType(writer, parent)` rather than `endTable(parent)`. The
  end throws a `BuildError` of kind `'too-long'` if the table is longer than its
  offset type addresses, and gives the parent its offset type back. `parent` is
  what that `startTable()` returned, which only this end takes. The tables that
  start within it without an offset type have its offset type.
- A vector whose items are padded to an alignment is written with
  `setVectorAligned(writer, index, count, alignment)` and
  `setItemEndAligned(writer, vector, item, count, alignment)`, of the entry
  `tafla/generated`, in place of `setVector()` and `setItemEnd()`. The sizer
  adds it with `addVector(sizer, count)`, then `addTable(sizer, alignment)`
  before each item, the first included.
- The entry `tafla/generated` exports that end, and the reads of such tables
  through their parent's reader: `fieldOffset8()`, `fieldOffset16()` and
  `fieldOffset32()` find a field of a table of that offset type and check it
  against the end of the bytes that the table may read, `getTableReader()` and
  `getVectorItemReader()` make a `TableReader` of a nested table's or an item's
  own layout, and `getVectorItemBounds()` and its variants and
  `getVectorItemEnd()` find an item's start and end. They're apart from
  `tafla`'s exports so that only code generated from a schema that declares such
  tables names them.
- `newTableBytes()` returns the bytes of a message written whole, without a
  sizer and a writer, with its header written, and checks its header and length
  as the sizer and its `writer()` check them. The public functions
  `utf8Length()` and `writeUtf8()` from `tafla` count and write a string after
  its fields of fixed size.
- `forwardWriter(bytes, fields, layout)` makes a writer that writes a table into
  the start of `bytes` without a sizer, as its fields are set, and
  `finishTable(writer, layout)` writes the header and returns the view of
  `bytes` that holds the table. The caller works out how much room the fields
  may take, from `arrayRoom()`, `stringVectorRoom()` and 3 bytes for each UTF-16
  code unit of a string, and writes forward only where `bytes` holds that many
  and the layout's offset type reaches past them, so that no write falls past
  `bytes` and the table can't be too long for its layout. The bytes past the
  table keep their values. `arrayRoom()` returns NaN for a count that isn't a
  non-negative integer, so that the room fails the comparison and the caller
  sizes the fields, whose sizer rejects the count.
- `takeStringScratch()`, `encodeScratchString()`, `encodeScratchUtf8()`,
  `holdsScratchStrings()` and `copyScratchStrings()` encode a message's strings
  once, into the string scratch, bytes that the package keeps between calls, so
  that a table's length follows from its strings as they're encoded, rather than
  from a count of each one's UTF-8 before it's encoded. The strings of fields
  that follow one another are encoded as they lie in the table, each as its
  count and its UTF-8, so that one copy moves the run.
  `addStringRun(sizer, byteLength)` returns the run's position.
  `reserveStringRun(writer, byteLength)` moves past the run. The caller writes
  each string's offset. The scratch has room for 3 bytes for each UTF-16 code
  unit of the strings and keeps up to 64 KiB. `takeStringScratch()` returns 0
  for strings that may need more, which are then counted and encoded as before.
  A take lasts until the next, so a serializer copies its strings out before it
  runs any code of its caller's, such as a getter of its fields, or asks
  `holdsScratchStrings()` after it.
- `withStringScratch(fields, layout, take, position)` makes a sizer that encodes
  the vectors of strings added to it into the scratch, from `position`, as the
  message and its nested tables and vectors add them.
  `setStringVector(writer, index, strings)` copies them in the same order while
  the scratch holds them when `writer` is `stringScratchWriter(sizer)`. The
  sizer's ordinary `writer()` encodes them from the strings, so messages without
  vectors of strings inline no more bytecode than before. Their number is known
  only as they're added, so the sizer encodes a vector only if the most that it
  may take fits in what's left of the scratch's 64 KiB, lengthening the scratch
  for it, and counts the first that may not fit and every vector after it. Each
  `setStringVector()` copies the next vector that the sizer encoded if it's
  given the same array, and otherwise encodes it and every vector after it, so a
  getter that returns another vector for the writer, or leaves one out for one
  pass, writes the same table as the serializer into caller-owned bytes. The
  take belongs to this sizer alone. If another sizer takes the scratch, the
  first counts the remaining vectors to avoid overwriting it. A take of 0 or a
  position that isn't a non-negative integer, leaves the sizer counting every
  vector.
- `viewOf()` from `tafla` makes a `DataView` through which the generated code
  writes a run of 128 bytes or more of structs or nested tables, and writes
  shorter runs with the write functions, since a `DataView` writes each scalar
  faster but takes longer to create.
- `TableReader.view()` returns the `DataView` the reader shares with generated
  getters. Like `bytes()`, it shares the underlying storage. Its length is fixed
  when the reader is constructed. Raw `DataView` operations can throw
  `RangeError` or `TypeError`. The reader's getters and generated code report
  invalid reads with `DecodeError`.

## Format

All values are little-endian. A table is its header, one offset per field and
then the fields in the order they were set:

- The header holds the table's byte length when the layout is `sized`, and then
  the layout's `version` when it has one.
- Header slots, offsets, counts, lengths and item ends are all of the layout's
  offset type, `offsetType`: `'uint8'`, `'uint16'` or `'uint32'`, whose offset
  size is 1, 2 or 4 bytes. It limits the table to 255 bytes, 64 KiB or 4 GiB.
- Offsets count from the start of their own table. A nested table can use a
  different offset type. Its parent writes the field offset or the vector's
  count and ends in the parent's offset type.
- A struct is its scalars one after another, without padding, and `setStruct()`
  writes its bytes in place, like a scalar.
- Arrays and strings start with their element count. Typed arrays are padded so
  that their elements are aligned to their size from the table's start, and
  arrays of structs, which `setStructArray()` writes, to their largest scalar's
  size. `setTable()` aligns a nested table to the largest alignment of its
  arrays when given its builder, and to 4 bytes by default when given bytes.
- A vector starts with its item count and the end of each item, counted from the
  vector's start, so `getVectorOffset()` finds any item from two ends, without
  reading the items before it. `getVectorItemOffset()` finds it from the count
  that `getVectorLength()` returned, so that reading many items reads and checks
  the count once, as the generated views do.
- An item whose offset type differs from its vector's table is read within its
  own end, as `SPEC.md` describes under "Reading nested tables".
  `getVectorItemBounds(reader, position, count, index)`, of `tafla/generated`,
  returns the start and exclusive end of the item, both relative to the reader's
  bytes. Use the parent reader and the count it checked. When the vector's
  offset type is known, `getVectorItemBounds8()`, `getVectorItemBounds16()` and
  `getVectorItemBounds32()` take the same four arguments. The suffix names the
  width of the **parent's** offsets in bits. The fields inside an item can use a
  different width.
- A `float16` is an IEEE 754 binary16. `setFloat16()` rounds a number to it,
  `setFloat16Array()` writes a `Float16Array` as its bytes and rounds any other
  array-like, and `getFloat16()` and `getFloat16Array()` read a number and a
  `Float16Array`, aligned to 2 like any typed array of 2-byte elements.
  `readFloat16()` and `writeFloat16()` read and write one at an offset, as
  `StructWriter.setFloat16()` writes one in a struct. `float16Bits()` returns
  the bits of the same conversion as a number, including `0x7e00` for every NaN,
  for generated code writing through a `DataView`.
- An array of bools is a `uint8` array of 1 and 0, which `setBoolArray()` writes
  from bools and `getBoolArray()` reads into bools, true where a byte isn't 0.
  `getUint8Array()` reads its bytes in place.
- `readString(bytes, offset)` reads a UTF-8 string prefixed with its byte length
  as a little-endian uint32. Like `getString(reader, position)` it throws
  `DecodeError` on truncated or invalid UTF-8 input. For tables with narrower
  offsets use the reader.
- A vector of strings lays out its count and ends as a vector of tables does,
  and then each string's UTF-8, without a count of its own. `setStringVector()`
  writes one from an array of strings. `getStringVector()` returns a
  `StringVector`, which reads one string from its ends with `get(i)`, so a
  string fails only when it's read, and every string with `toArray()`.
  `getStrings()` reads every string at once, and fails for the first that
  doesn't read.

The repository's `conformance` directory holds golden tables of every part of
the format, which every implementation of tafla reads and rebuilds byte for
byte; its README describes them. This package writes them, and
`yarn conformance:generate` regenerates them.

## Performance

The figures below come from the repository's comparison suite, in
`typescript/benchmarks/`, run on 2026-12-16, and from scripts written for the
measurement and run on 2026-12-11, both on an Apple M2 Pro.

- **Typed arrays of the field's element type are copied as bytes.** Any other
  array-like, such as a `number[]` or a typed array of another type, is
  converted as the typed array's constructor would convert it. Writing 27,028
  floats took 3.3–4.2 µs from a `Float32Array` and 15 µs from a `number[]` in
  Node 26 and 27. Conversion is a built-in rather than a JS loop, so it doesn't
  slow down when a program passes many kinds of input.
- **Array reads return views when they can.** A view shares the bytes' storage,
  so it's free and reflects later changes to the bytes. An array that isn't
  aligned to its element size in the backing `ArrayBuffer` is copied instead,
  because typed arrays can't start there. Tables that `TableBuilder` writes are
  aligned; bytes received at an odd offset aren't. On a big-endian host, arrays
  of multi-byte elements are always copies, with each element's bytes swapped to
  the host's order.
- **Nest builders rather than bytes.** `setTable()` and `setVector()` write a
  `TableBuilder` straight into its parent when the parent is finalized, so the
  outermost table allocates and writes all the bytes once. A table nested as
  bytes was built into a buffer of its own and is copied, as is a builder that
  was finalized already or whose layout has a header. A headerless builder of
  another offset type than its parent's is written in place too, with its own
  offsets. In Node 26 and 27, a vector of 100 tables that each nest another took
  10–11 µs to build from builders and 20 µs from bytes, and a table nesting
  100,000 rows of three columns took 31–40 µs and 80–101 µs.
- **Reuse the bytes of a repeated item.** A headerless builder written in place
  writes its fields once per occurrence. If a vector repeats the same item many
  times, call `item.bytes()` once and pass those bytes for each occurrence. The
  parent then copies the item without writing its fields again.
- **Align vector items for typed arrays.** `setVector(pages, 8)` pads each item
  to start at a multiple of 8 from its parent's start, so that the items'
  `Float64Array`s are views of an aligned message's bytes rather than copies. A
  view keeps the whole message alive: use `.slice()` to keep one array alone.
  `setVector(pages)` writes no padding. Readers find the items of both from the
  same count and ends.
- **Record nested tables in place.** `setTableInPlace(fields, fill)` and
  `setVectorInPlace(count, fields, fill)` record a nested table, or each item of
  a vector, among the builder's own fields, rather than from a builder of its
  own. `fill` sets the fields on the `TableItem` that it's given, which is the
  builder itself, counting the nested table's fields until `fill` returns. They
  write the bytes that nested builders write, and leave the builder as it was if
  `fill` throws or leaves fields unset. A table built elsewhere, or reused, is
  still nested from its builder or its bytes.

  ```ts
  builder.setVectorInPlace(items.length, 2, (item, index) => {
      item.setFloat32(items[index].value);
      item.setTableInPlace(2, pair => {
          pair.setFloat32(items[index].first);
          pair.setFloat32(items[index].second);
      });
  });
  ```

  In Node 26.13.0, on 2026-12-11, the comparison suite's vector of 100 nested
  tables took 8.5 µs so, against 10.8 µs from a builder per item in the same
  process, and allocated 31 KB on V8's heap rather than 54 KB. In the suite's
  own process, the same code took 9.8 µs. V8 optimizes the builder's code for
  every way that a program uses it, so in a program that records tables in
  place, tables built from builders took 2–8% longer than in one that doesn't,
  when recording in place was added.

- **Write records of fixed size as arrays of structs.** An array of 100 structs
  of three float32s took about 1 µs to write and 1,208 bytes, against 11 µs and
  3,208 bytes for a vector of 100 tables that each nest a table of two of them,
  since it's one field of bytes rather than 200 builders.
- **Generated code writes tables directly.** `TableSizer` and `TableWriter`
  write each field once, where `TableBuilder` records it and every nested
  builder first, and then writes them through a `TableWriter`. In Node 27, the
  generated code wrote a vector of 100 nested tables of scalars in 2 µs rather
  than 9 µs, since it creates no builders, and a table of two float64s, an int64
  and a string in 0.07 µs rather than 0.16 µs. `TableWriter` writes scalars as
  bytes, since V8 keeps a `Uint8Array` of up to 64 bytes on its heap until a
  `DataView` or `subarray()` asks for its `ArrayBuffer`, which took 80 to 130
  ns.
- **Reuse bytes for tables that you write again and again.** New bytes of more
  than 64 are allocated outside V8's heap and zeroed, and the pages of large
  ones are new to the process, which faults on the first write of each. In Node
  27, the generated code wrote a table nesting 100,000 rows of three columns,
  1.2 MB, in 33–34 µs into new bytes and in 19 µs into reused ones, with
  `serializeDocumentInto()`, and one of 100 rows, 1.3 KB, in 0.43 µs and 0.27
  µs. A vector of 100 nested tables, 3.2 KB, written from fields that were
  created beforehand, took the same 0.2 µs less, 0.6 µs rather than 0.8 µs, and
  a table of 60 bytes, which V8 allocates on its heap, no less.
- **Small tables cost about the allocation of their bytes.** A table of two
  float64s, a string and an int64 took 0.14 µs from `bytes()` in Node 27, and
  0.28–0.31 µs from `finalize()`, whose `TableReader` asks for the bytes'
  `ArrayBuffer` for its `DataView`. Call `bytes()` for a table that you send or
  store rather than read. A nested builder allocates neither, so in Node 27 the
  comparison's vector of 100 nested tables, recorded in place, took 9.4 µs,
  against 7.0–12.4 µs in protobufjs, msgpackr and flatbuffers, and tafla read it
  4–7 times as fast as they did.

## Conversions

Builders and writers convert each value to its field's type as `DataView`'s
setters and typed arrays convert it:

| Value                                                                   | Written as                                                                                                                                                                |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| An integer outside its field's range                                    | Wrapped, as `DataView`'s setters wrap it: 300 as a `uint8` is 44, and -1 is 255. A `bigint` outside its 64-bit type wraps the same.                                       |
| A fraction or `NaN` for an integer field                                | Truncated: 1.5 is 1, and `NaN` is 0.                                                                                                                                      |
| A number too large for a `float32`                                      | Infinity of its sign. Other numbers round to the nearest `float32`.                                                                                                       |
| A number for a `float16`                                                | Rounded to the nearest `float16`, ties to even, as `Math.f16round()` rounds it: from 65,520 to infinity of its sign, and below 2^-14 to subnormals and zeros of its sign. |
| `NaN` for a `float16`                                                   | The quiet NaN `0x7e00`, whatever its sign bit and payload, in a number, an array or any other typed array. A `Float16Array` is copied as its bytes.                       |
| A lone surrogate in a string                                            | U+FFFD.                                                                                                                                                                   |
| A `number` for an `int64` or `uint64`, or a `bigint` for any other type | Throws a `TypeError`, from a writer's setter or a builder's `finalize()`.                                                                                                 |

## Validation and errors

Validation is always on:

- Every read checks its range against the bytes the `TableReader` was given,
  even when the backing `ArrayBuffer` is larger, and throws a `DecodeError` if
  it would leave them. Strings must be valid UTF-8, and so must each string of a
  vector of strings, which is checked when it's read. A truncated or corrupted
  buffer therefore throws rather than returning values from outside it.
- Constructing a `TableReader` with a detached buffer throws a `DecodeError` of
  kind `'out-of-range'`, with the original `TypeError` as its `cause`. The
  detached slice reports zero offset and length, so `position`, `byteLength` and
  `available` are all zero. Once the bytes' `ArrayBuffer` is detached, or a
  resizable one has shrunk below bytes of fixed length, every read throws a
  `DecodeError`. Bytes made over a resizable buffer without a length track its
  length instead, so once the buffer is resized, a read returns what they then
  hold or throws a `DecodeError`.
- `DecodeError` extends `RangeError`. Its `detail` gives its kind and numbers,
  which a caller narrows by `detail.kind`, as the conformance suite names them:
  `'out-of-range'`, a read of `byteLength` bytes at `position` that leaves the
  `available` bytes; `'invalid-utf8'`, a string at `position`; and
  `'item-ends-before-start'`, a vector item or string that starts at `position`
  and ends at `end`. `'unsupported-version'` and `'version-outside-range'` are
  for readers of a format's versions. Its message says the same in words, and an
  invalid string's error has the `TypeError` from decoding as its `cause`. An
  error built from a message alone has no `detail`.

  ```ts
  try {
      getString(reader, position);
  } catch (error) {
      if (error instanceof DecodeError && error.detail?.kind === 'out-of-range') {
          console.log(error.detail.position, error.detail.byteLength);
      }
  }
  ```

- Tables that can't be written in their layout, whatever their values' bytes,
  throw a `BuildError`, which extends `RangeError` too. Its `detail` gives its
  kind and numbers: `'version-too-large'`, `'header-too-long'`,
  `'too-many-fields'`, `'too-long'`, `'incomplete'`, `'not-whole-structs'` and
  `'not-as-sized'`. A setter that throws one leaves the builder as it was.
- Checks can't tell a value that was corrupted within range from a real one,
  such as an offset that points at another field. A format that needs that
  guarantee can add a checksum.

Using the API wrongly throws other errors, whatever the bytes:

- `TableLayout.create()` throws a `RangeError` for an offset type other than
  `'uint8'`, `'uint16'` and `'uint32'`, or a version that isn't a non-negative
  integer, a `BuildError` for a version too large for its slots, and a
  `TypeError` for an option other than `sized`, `version` and `offsetType`.
- `TableBuilder` throws a `BuildError` for a header too long for its offset
  type, and for more or fewer fields than it was created with. A field that
  would make the table too long for its offset type throws a `BuildError` from
  its setter and isn't added. A field set after `finalize()` throws a
  `TypeError`. `finalize()` and `bytes()` throw a `RangeError` when arrays have
  grown since they were set so that the fields no longer fit the table, and a
  `BuildError` when they have shrunk so that the fields no longer fill it, and
  leave the builder unfinalized.
- `TableSizer` throws as `TableBuilder`'s constructor does for its header, and
  its `byteLength()` and `writer()` throw a `BuildError` for a table too long
  for its offset type, which names no field, and `writer(bytes)` a `RangeError`
  for a table longer than `bytes`, before writing any of them. A `TableWriter`
  throws a `BuildError` from `bytes()` when its fields didn't fill the bytes
  that its sizer counted, and a `RangeError` from `setString()` for a string
  longer than the one counted. It's the target of generated code, and trusts
  each field's index and each item end to be its own; hand-written tables use
  `TableBuilder`.
- A struct size that isn't a non-negative integer, for an array of structs, and
  an alignment other than 1, 2, 4 or 8 throw a `RangeError`, and a struct size
  of 0 for an array of structs a `BuildError`, since no bytes are a whole number
  of such structs.
- `version()` throws a `TypeError` when the layout has no version.
- `getVectorOffset()` throws a `RangeError` for an index outside the vector,
  once its count has been checked against the bytes, and `getVectorItemOffset()`
  for an index outside the count it's given.
