# tafla for C#

`csharp/` is tafla's runtime for .NET, the namespace `Tafla` in `Tafla.dll`,
for .NET 10. It writes and reads binary tables of scalars, strings, arrays,
structs and nested tables in tafla's format, which the TypeScript, Python,
Java, Rust, Go and C++ runtimes write and read too. `TableBuilder` writes a
table, copying arrays in bulk, `TableSizer` and `TableWriter` write one whose
fields are known in advance into bytes of its exact length, and
`TableReader` reads fields back by offset from a span of any memory, with
arrays, structs and vector items as spans of the bytes. Every read
checks that it stays within the bytes it was given. It depends only on
.NET's base class library, and is marked compatible with trimming and
ahead-of-time compilation, whose analyzers its build runs.

```csharp
using Tafla;

// A format's header, shared by its writer and its readers
static readonly TableLayout Layout = new() { Sized = true, Version = FormatVersion };
const uint FormatVersion = 1;

var series = new TableBuilder(2);
series.SetUInt32Array([0, 86_400]); // copied when it's set
series.SetFloat32Array([21.75f, 18.5f]);

var builder = new TableBuilder(3, Layout);
builder.SetFloat64(59.3293);
builder.SetString("Europe/Stockholm");
builder.SetTable(series); // copied into the table, aligned for its arrays
byte[] bytes = builder.ToArray();

var reader = new TableReader(bytes, Layout);
if (reader.GetVersion() != FormatVersion)
{
    throw DecodeException.UnsupportedVersion(reader.GetVersion(), FormatVersion);
}

double latitude = reader.GetFloat64(reader.RootOffset(0));
string timeZone = reader.GetString(reader.RootOffset(1)); // a new string
int table = reader.RootOffset(2);
ReadOnlySpan<float> values = reader.GetFloat32Array(reader.FieldOffset(table, 1)); // in place
```

`tests/Tafla.Tests/ExampleTests.cs` runs the example. The names are the
other runtimes' in C#'s case: table, field, layout (`TableLayout`), offset
type (`OffsetType`) and offset size, vector, builder (`TableBuilder`) and
decode error (`DecodeException`, as Java names it).

The runtime is released to NuGet as the package `Tafla`, whose page shows
`src/Tafla/README.md`, as [RELEASING.md](../RELEASING.md) describes. It
hasn't been released yet. Nor has `Tafla.Gen`, the package of
[tafla-gen](../rust/gen/README.md) for .NET projects, which generates a
project's schemas' code when the project builds, as
[its README](src/Tafla.Gen/README.md) describes.

`benchmarks/` compares tafla, and the code that tafla-gen generates, with
FlatBuffers, protobuf, MessagePack and MemoryPack, on the same workloads as
the other languages' comparisons. Its
projects are their own, so that the runtime depends on none of their
packages, and its [README](benchmarks/README.md) describes the method and
has results.

## Format

All values are little-endian. A table is its header, one offset per field
and then the fields in the order they were set:

- The header holds the table's byte length when the layout is `Sized`, and
  then the layout's `Version` when it has one.
- Header slots, offsets, counts and vector item ends are all of the layout's
  offset type, `OffsetType.UInt8`, `UInt16` or `UInt32`, whose offset size is
  1, 2 or 4 bytes. It limits the table to 255 bytes, 65,535 bytes, or for
  `UInt32`, to as long as a .NET array can be, `Array.MaxLength` bytes, about
  2 GiB rather than the offsets' 4 GiB. The default `TableLayout` has no
  header and `UInt32` offsets, and `OffsetType.UInt32` is 0 so that it does.
- Offsets count from the start of their own table. A nested table can
  use a different offset type. Its parent writes the field offset or the
  vector's count and ends in the parent's offset type.
- A struct is its scalars, one after another without padding, which
  `SetStruct()` writes from their bytes and `GetStruct()` returns.
- Arrays, strings and arrays of structs start with their count. Arrays are
  padded so that their elements are aligned to their size from the table's
  start, and arrays of structs to the size of their largest scalar.
  `SetTable()` aligns a nested builder to the largest alignment of its arrays
  and nested tables, and nested bytes to `TableBuilder.DefaultTableAlignment`,
  4, unless it's given another.
- A vector starts with its item count, then the end of each item, counted
  from the vector's start, and then the items, so `Vector.Get()` finds any
  item from two ends without reading the others. An item without a header and
  with its parent's offset type is read in place, from the bytes that
  `Vector.GetInPlace()` returns, which run on to the end of its parent's.
  `Vector.GetTable(i, offsetType)` chooses between these bytes and
  `Get(i)`'s for a headerless item with another offset type.
  By default the items follow one another without padding, so their arrays
  are read in place only where they happen to be aligned.
  `SetVector(pages, alignment: 8)` sets an aligned vector, whose items each
  start at a multiple of the alignment from the table's start: the largest
  element size of the arrays that the items and their nested tables hold.
  The first item's padding lies before the vector's count, and each later
  item's after the item before it, within that item's end. The last item has
  no padding after it. The padding counts towards the table that holds the
  vector, and not towards an item with an offset type of its own.
- A vector of strings is a vector whose items are strings' UTF-8, without a
  count of their own, one after another without padding, so a
  `StringVector`'s indexer finds any string from two ends too. It takes each
  string's end, where a vector of tables of one string each takes the
  string's count and the table's offset too.
- An absent field, which `TableBuilder.SetAbsent()` and
  `TableWriter.SetAbsent()` leave out, has the offset 0 and no bytes, for a
  format that lets it be absent. Its reader compares the offset from
  `RootOffset()` with 0, or the position from `FieldOffset()` with the nested
  table's, before it reads the field.

`ConformanceTests` reads and rebuilds the repository's conformance suite,
which covers the whole format, byte for byte, and its cases of absent fields
and of tables that a later revision of their format reads.

## Copying and sharing

- **Builders copy their values.** Each setter writes its field into the
  builder's bytes when it's called, so an array, a struct's bytes or a nested
  builder may change once it's set, and a builder may be nested several
  times. Setters take spans, such as a `ReadOnlySpan<int>` of an array, a
  slice of one or a collection expression. `ToArray()` copies the finished
  table, at its exact length, out of the builder's bytes, which grow as
  fields are set. For immediate use, `WrittenBytes()` returns a
  `ReadOnlySpan<byte>` over the same completed table without copying it.
  Once the table is complete, further setters throw and the bytes stay
  unchanged for the lifetime of the span.
  The span keeps the whole backing array alive, including spare capacity.
  Both methods require every field to have been set.
- **An initial capacity can save copies.** For a table of 100 fields,
  `new TableBuilder(100, payloadCapacity: 4096)` reserves 4,096 bytes
  after the field offsets. With a custom layout, use
  `new TableBuilder(100, layout, payloadCapacity: 4096)`. The builder
  reserves at most what fits after the header and offsets, and the buffer
  can grow as usual. The allocation happens immediately, so use a
  nonnegative estimate from trusted inputs.
- **Nested tables are copied, or recorded in place.** `SetTable()` and
  `SetVector()` copy the bytes of a complete builder or of a table's bytes.
  `SetVector()` takes `NestedTable`s, which convert implicitly from a
  `TableBuilder`, a `byte[]` or a `ReadOnlyMemory<byte>`, so a vector can mix
  them. Their overloads that take a `fill` record a nested table, or each item
  of a vector, in place instead, as the next section describes.
- **A reader is a view of the bytes.** `TableReader` is a `ref struct` over a
  `ReadOnlySpan<byte>`, which can be an array's, which converts to it, a
  slice's, a `ReadOnlyMemory<byte>`'s `Span`, or stack or native memory. It
  lives on the stack, as a span does: it can't be stored in a class, captured
  by a lambda or kept across an `await`. Code that keeps a table keeps its
  bytes, and creates a reader, which is cheap, where it reads them. Holding a
  span saves each read the conversion of a `ReadOnlyMemory<byte>` to one.
- **Arrays are read in place.** The array getters return a `ReadOnlySpan<T>`
  of the table's bytes, at any alignment, where the host reads them so: on a
  little-endian host other than 32-bit Arm, such as x64 and Arm64. A span in
  place shows writes made to the bytes later, so copy it with `ToArray()` to
  keep the values. Elsewhere the getters return a span of a copy, as the
  section on byte orders describes.
- **Bools are copied.** An array of bools is a `uint8` array of 1 and 0,
  which `SetBoolArray()` writes from a span of bools, as 1 for a bool that
  unsafe code makes of another byte too, and `GetBoolArray()` reads into a
  new `bool[]`, true where a byte isn't 0, since a .NET bool of a byte other
  than 1 or 0 misbehaves. `GetUInt8Array()` reads its bytes in place.
- **float16s are Halfs.** A `float16` is .NET's `System.Half`, which
  `GetFloat16()` returns and `GetFloat16Array()` reads in place as a
  `ReadOnlySpan<Half>`, as other arrays are read. `SetFloat16()` and
  `SetFloat16Array()` write a `Half` as its bits, or round a `float` to one,
  as the section on conversions describes.
- **Structs and vector items share the bytes too.** `GetStruct()` and
  `GetStructArray()` return a `ReadOnlySpan<byte>` of the structs, whose
  scalars `BinaryPrimitives` reads at their offsets. A `Vector` and its
  enumerator are `ref struct`s too, and its items are `ReadOnlySpan<byte>`s,
  which a `TableReader` of the item's layout reads. To nest an item in
  another vector, copy it with `ToArray()`, since a `NestedTable` holds
  memory rather than a span.
- **Strings are decoded.** `GetString()` checks that the bytes are valid
  UTF-8 and decodes them into a new `string`. For up to 32 bytes it decodes
  directly into characters on the stack. For longer strings it checks for
  ASCII first. Each ASCII byte maps to one character, so the reader can
  widen those bytes directly into the string.

  Other UTF-8 still decodes on the stack up to 128 bytes. From 129 to
  1,024 bytes the reader decodes into a buffer of 1,024 characters that
  each thread allocates once, then copies the characters into the string.
  The buffer can retain sensitive text after the string is collected,
  until another read overwrites it or the thread ends.

  For longer strings the reader counts characters after any leading
  1,024-byte chunks of ASCII and decodes into a string of the resulting
  length. Invalid UTF-8 can cause it to allocate up to two bytes per input
  byte before it detects the error and throws.

  The reader checks and decodes strings in a vector the same way.
  `GetStringVector()` returns the vector as a `StringVector`, a `ref struct`
  over the bytes, as a `Vector` is: its indexer decodes one string from its
  two ends, and `ToArray()` and its enumerator decode every string, in
  order. Each string is checked on its own, so an end that splits a
  character fails both strings around it, and reading every string fails
  where reading any one of them fails, with its error. The setters take a
  `ReadOnlySpan<string>`, such as an array's.

## Recording nested tables in place

`SetTable(fields, fill)` records a nested table straight among its parent's
bytes, rather than from a `TableBuilder` of its own that's then copied, and
`SetVector(count, fields, fill)` records each item of a vector so. `fill`
sets the table's fields, in order, on the `TableBuilder.Item` that it's
given, whose setters are the builder's, and can record the tables nested in
it in place too. The bytes are those that nesting builders of the same fields
writes, so the example's table can be written so:

```csharp
var builder = new TableBuilder(3, Layout);
builder.SetFloat64(59.3293);
builder.SetString("Europe/Stockholm");
builder.SetTable(2, static series =>
{
    series.SetUInt32Array([0, 86_400]);
    series.SetFloat32Array([21.75f, 18.5f]);
});
byte[] bytes = builder.ToArray();
```

A lambda that captures variables allocates whenever it's created, so the
overloads that take a `state` pass it to a `static` lambda instead, which
allocates nothing. The vector's `fill` is given each item's index:

```csharp
(uint Time, float Value)[] readings = [(0, 21.75f), (86_400, 18.5f)];

var list = new TableBuilder(1);
list.SetVector(readings.Length, 2, readings, static (item, index, readings) =>
{
    item.SetUInt32(readings[index].Time);
    item.SetFloat32(readings[index].Value);
});
```

The item counts the table's own fields and length, as a builder of it would,
so its setters throw as that builder's would. A table recorded in place has
no header and its parent's offset type, and is padded as `SetTable()` pads a
builder, to the largest alignment of its arrays and nested tables. That's
known once its fields are set, so a table that needs padding is moved by those
few bytes once `fill` returns. Items set through `fill` follow one another
without padding, so they're never moved: an aligned vector takes its items
as `NestedTable`s, with `SetVector(items, alignment)`.

`TableBuilder.Item` is a `ref struct`, valid only while `fill` runs, which
keeps a lambda from capturing it. The builder is used only through it
meanwhile. `WrittenBytes()`, `ToArray()` and nesting the builder throw
`InvalidOperationException` until `fill` returns. Whatever `fill` throws is
passed on, and the builder is left as it was, as it is when the errors below
are thrown.

## Writing tables of known fields

Code that knows a table's fields before it writes them, such as the code
that tafla-gen generates, counts the table's bytes
with a `TableSizer` and then writes it with the sizer's `TableWriter`, field
by field, into bytes of exactly its length. The writer writes nested tables
and vector items in place among their parent's fields, rather than copying
them, so the table is the one allocation, and with
`TableSizer.CreateWriter(byte[])` it writes into the start of bytes that the
caller reuses, which it leaves as they were after the table. The bytes are
those that a `TableBuilder` of the same fields writes:

```csharp
var sizer = new TableSizer(3, Layout);
sizer.AddFloat64();
sizer.AddString("Europe/Stockholm");
sizer.AddTable(4); // aligned for its arrays of 4-byte elements
var nested = sizer.StartTable(2);
sizer.AddUInt32Array(2);
sizer.AddFloat32Array(2);
sizer.EndTable(nested);

var writer = sizer.CreateWriter();
writer.SetFloat64(0, 59.3293);
writer.SetString(1, "Europe/Stockholm");
writer.SetTable(2, 4);
var series = writer.StartTable(2);
writer.SetUInt32Array(0, [0, 86_400]);
writer.SetFloat32Array(1, [21.75f, 18.5f]);
writer.EndTable(series);
byte[] written = writer.Bytes; // the builder's bytes, of the table's length
```

The sizer adds the fields in order, each with what decides its length, and
the writer takes the same fields in the same order, each with its index in
its table. A nested table's fields follow its parent's `AddTable()` and
`SetTable()`, between `StartTable()` and `EndTable()`, and a vector's items
follow its `AddVector()` and `SetVector()` the same way, each followed by the
writer's `SetItemEnd()`. Such a table has its parent's offset type. The
writer's `StartTable(fields, offsetType)` starts one with an offset type of
its own, in which it writes the table's offsets, counts and item ends until
`EndTable()`, which returns to the parent's. The table is limited by its own
offset type, which a sizer of its own checks, in a headerless layout of that
offset type: the parent's sizer adds its `GetByteLength()` with
`AddTableBytes()`, in place of `StartTable()` and `EndTable()`.

An aligned vector is written with `SetVectorAligned(index, count, alignment)`
in place of `SetVector()`, and each of its items is ended with
`SetItemEndAligned(vector, item, count, alignment)` in place of
`SetItemEnd()`, which pads every item but the last. The sizer has no call of
its own for one: it adds the vector with `AddVector(count)` and then
`AddTable(alignment)` before each item, the first included. The sizer so
counts the first item's padding after the count and the ends, where the
writer writes it before the count, and the two are equal.

A table with an offset type of its own, written by the writer:

```csharp
var city = new TableSizer(1, new TableLayout { OffsetType = OffsetType.UInt8 });
city.AddString("Stockholm");

var sizer = new TableSizer(2, Layout);
sizer.AddFloat64();
sizer.AddTable(1);
sizer.AddTableBytes(1, city.GetByteLength()); // throws past 255 bytes

var writer = sizer.CreateWriter();
writer.SetFloat64(0, 59.3293);
writer.SetTable(1, 1);
var parent = writer.StartTable(1, OffsetType.UInt8);
writer.SetString(0, "Stockholm");
writer.EndTable(parent);
byte[] written = writer.Bytes;
```

`ReserveStruct()` and `ReserveStructArray()` return
the bytes of structs for the caller to write in place. An absent field isn't
added to the sizer at all, and the writer's `SetAbsent()` writes its offset,
0, even into reused bytes that aren't zero.

A table whose fields' sizes are fixed, of scalars, structs and such tables,
has a fixed length, and code that lays it out itself, as tafla-gen's does,
writes it whole rather than field by field. `AddTableBytes()` adds tables of
one length in place of their fields, every item of a vector of them at once,
and `ReserveTableBytes()` returns each one's bytes, for the caller to write
its offsets and its fields at the positions that it works out. For a
vector of small fixed-size tables, generated code instead uses
`ReserveFixedVector()` to write the count and reserve two spans, one for
the ends and another for the tables. The caller fills both spans, including
the ends relative to the start of the vector.

Generated code lays out two more shapes itself. A message's first fixed
fields, when there are two or more, are added together with
`AddTableBytes()`, and `ReservePrefix()` returns the table's
bytes through the last of them, for the caller to write their offsets and
values and leave the header and the other offsets alone.

A nested table whose fixed fields are followed only by required numeric
arrays of non-increasing element size has padding that its schema fixes.
Generated code adds its fixed bytes and each array's elements with
`AddTableBytes()`, then reserves the whole table with
`ReserveTableBytes()`. The static `WriteArray()` writes each array's
padding, four-byte offset and count, and elements. It returns the position
after the elements and throws an `ArgumentOutOfRangeException` for an array
that the table's bytes don't hold. Its overload that takes an `OffsetType`
writes the offset and the count of a table of `uint8` or `uint16` offsets,
one or two bytes each, and doesn't check the table's length against the
offset type. The sizer does: the parent's, where it has the table's offset
type, and otherwise a sizer of the table's own, in the table's headerless
layout, which takes the same `AddTableBytes()` calls after its offsets,
and whose `GetByteLength()` the parent's sizer adds.

A message of fixed-size fields followed by a string is written whole,
without a sizer and a writer. Once `TableSizer.Utf8Length()` has counted
the string's bytes, `TableWriter.CreateTableBytes()` returns the bytes for
the message with its header already written. On an Apple M2
Pro with .NET 10, tafla-gen's code wrote a vector of 100 tables of a
`float32` and a nested table of two `float32`s in 0.31 of the time that
writing each field took, and a table of three 8-byte scalars and a 16-byte
string, counted, in 0.67 of the time.

A sizer's `AddString()` counts a string's UTF-8, and the writer's
`SetString()` then encodes it, so each string is read twice. A
`StringScratch` encodes a table's strings once instead: `Rent()` takes the
thread's scratch bytes, of up to 64 KiB, `StringScratch.MaxRoom`, with room
for the most bytes that the strings can take, the sum of each string's
`Room()`, its count and 3 bytes for each UTF-16 code unit; `Encode()`
writes each string where the one before it ended, as it lies in the table,
its count and then its UTF-8, and returns where it ends; the sizer's
`AddEncodedStrings()` adds the strings by their length there; and the
writer's `SetEncodedStrings()` copies the strings of adjacent fields into
the table at once, and writes their offsets. `Return()` then gives the
scratch back to the thread:

```csharp
string timeZone = "Europe/Stockholm";
string city = "Stockholm";

var room = StringScratch.Room(timeZone, OffsetType.UInt32) + StringScratch.Room(city, OffsetType.UInt32);
var strings = StringScratch.Rent(room); // at most StringScratch.MaxRoom
var end = strings.Encode(0, timeZone, OffsetType.UInt32);
end = strings.Encode(end, city, OffsetType.UInt32);

var sizer = new TableSizer(3, Layout);
sizer.AddFloat64();
sizer.AddEncodedStrings(end);

var writer = sizer.CreateWriter();
writer.SetFloat64(0, 59.3293);
writer.SetEncodedStrings(1, count: 2, strings.Encoded(0, end));
strings.Return();
byte[] encoded = writer.Bytes; // the bytes of SetString() for each string
```

It's for the code that tafla-gen generates, whose messages' `Serialize()`
writes their own strings this way, and counts strings that may take more
room than a scratch has. A scratch is the renter's alone until it's
returned: code that runs on the thread in between and writes a table of its
own rents another, which is allocated, and a scratch that isn't returned, as
when the table is too long and the sizer throws, is left to the collector.
The scratch is never shortened, so a thread that writes tables with strings
keeps up to 64 KiB for them.

The generated code encodes a message's vectors of strings into the scratch
too, its own and those of its nested tables and vectors' items, after the
message's own strings, with a `StringCursor` that it passes by `ref` beside
the sizer and the writer. The number of such vectors is known only as
they're added, so the cursor encodes each only if the most that it may
take, 3 bytes for each code unit, fits in what's left of
`StringScratch.MaxRoom`, doubling the scratch for it, and counts the first
vector that may not fit and every vector after it, which the writer then
encodes. `StringCursor.Lazy()` rents the thread's scratch only once a vector
is encoded, and the default value counts every vector, as `SerializeInto()`
does. A nested table's strings are counted: encoding each into the scratch
and copying it took longer than encoding it into the table.

A table can also be written straight into the memory of a caller's
`IBufferWriter<byte>`, such as an `ArrayBufferWriter<byte>` or a
`PipeWriter`, without a sizer and without bytes of its own, with a
`BufferWriterTable`. `BufferWriterTable.Get()` asks the buffer writer for
the table's room, the most bytes that it can take, without advancing it:
its header and offsets, its fields' sizes, the padding of its arrays and
nested tables, and the `StringScratch.Room()` of each string, 3 bytes for
each UTF-16 code unit and its count. `CreateWriter()` returns a writer that
writes the fields forward into that memory, each string encoded once,
straight into it, and `Finish()` writes the header, advances the buffer
writer past the table, and returns its length:

```csharp
// The layout's header of 8 bytes, 3 offsets of 4 bytes each, and then the fields
var room =
    8
    + 3 * sizeof(uint)
    + sizeof(double)
    + StringScratch.Room(timeZone, OffsetType.UInt32)
    + StringScratch.Room(city, OffsetType.UInt32);
var table = BufferWriterTable.Get(bufferWriter, room); // at most BufferWriterTable.MaxRoom
var writer = table.CreateWriter(3, Layout);
writer.SetFloat64(0, 59.3293);
writer.SetString(1, timeZone);
writer.SetString(2, city);
int length = table.Finish(writer, 3, Layout); // the buffer writer advanced past the table
```

It's for the code that tafla-gen generates, whose messages' `SerializeTo()`
writes them this way. The room may be up to `BufferWriterTable.MaxRoom`,
the most bytes of an array. It's the most that the table can take, so a
table of ASCII strings asks for about 3 times its length, in one block of
memory, though the buffer writer advances by the table's length alone. A
buffer writer that grows, as an `ArrayBufferWriter<byte>` or a `PipeWriter`
does, gives it at once, and holds more memory for what it's written:

| 1,000 messages of 16 strings |  Message |             Room | `ArrayBufferWriter<byte>` | `Pipe`, `SerializeTo()`    | `Pipe`, copied            |
| ---------------------------- | -------: | ---------------: | ------------------------: | -------------------------- | ------------------------- |
| 16 chars of ASCII            |    384 B |    896 B (2.33×) |                     1.19× | 1.19×, 112 blocks of 4 KiB | 1.00×, 94 blocks of 4 KiB |
| 1,024 chars of ASCII         | 16,512 B | 49,280 B (2.98×) |                     1.53× | 3.97×, 1,000 of 64 KiB     | 1.00×, 4,032 of 4 KiB     |
| 342 chars of 3 bytes         | 16,544 B | 16,544 B (1.00×) |                     1.02× | 1.98×, 1,000 of 32 KiB     | 1.00×, 4,040 of 4 KiB     |

The buffer writers' columns are the bytes of their memory for each byte
written: an `ArrayBufferWriter<byte>`'s capacity, and the blocks that a
`Pipe` of the default options rents of `MemoryPool<byte>.Shared` before its
reader takes them. A pipe's writer gives the room from the block that it's
writing into when the block has that many bytes left, and otherwise rents a
block of the room, which the shared pool rounds up to a power of 2. Each
table of 16,512 bytes of ASCII therefore takes a block of 64 KiB of its
own, and even one whose room is its length takes a block of twice its
length, since the next table doesn't fit in what's left. A message copied
into the pipe, from `SerializeInto()` into bytes kept for it or from
`Serialize()`, fills blocks of 4 KiB, but lies across them, while each
table that `SerializeTo()` writes lies in one block, which a reader can read
in place. Where the memory matters more than the time, as for a pipe of
large messages of ASCII that its reader doesn't take at once, write them
with `SerializeInto()` and copy them: `SerializeTo()` wrote into the pipe in
0.22 to 0.78 of the time that `SerializeInto()` into kept bytes and a copy
took, in the buffer writers suite.

A buffer writer that can't give the room, such as one of a fixed buffer
that's nearly full, throws as its `GetMemory()` does when it can't give the
size asked for, which `IBufferWriter<T>` allows: a `PipeWriter` throws an
`OutOfMemoryException`, and another buffer writer may throw an exception of
its own. It does so even for a table that its memory would hold: write such
a table into new bytes, and copy it with `BufferWriterTable.Write()`, which
asks for its length alone. `BufferWriterTable` throws an `ArgumentException`
only for a buffer writer that returns fewer bytes than it was asked for,
which `IBufferWriter<T>` doesn't allow. Counting the strings first, to ask
for the exact length, took 1.35 to 1.53 times as long in the buffer writers
suite, but for the document of 100,000 rows, whose strings are a small part
of it, and falling back to a copy when the buffer writer can't give the room
took 1.06 to 1.12 times as long for messages that fit, so neither is done. A
field that ends past the room throws a `BuildException` of kind
`NotAsSized`, and `Finish()` one of kind `TooLong` for a table too long for
its offset type, as a sizer does. A field that throws, or a table that's too
long, leaves the buffer writer as it was, but for its memory past what it
holds, and nothing else may write into the buffer writer while the table is
written.

The room of a nested table with `uint8` or `uint16` offsets of its own can
pass what they address, 255 or 65,535 bytes, though the table fits: 3 bytes
for each UTF-16 code unit make that of a table of `uint8` offsets with 80
ASCII characters 256 bytes or more. A `BufferWriterTable` has no sizer to
count such a table, so the generated `SerializeTo()` of a message that
holds one writes the message with `Serialize()`, which counts every string,
and copies it with `BufferWriterTable.Write()`, which asks the buffer writer
for the message's length alone. A message whose nested tables' rooms are
within their offset types is written straight into the buffer writer's
memory, as any other, and a table that's too long for its offset type
throws the `BuildException` that `Serialize()` throws for it.

Memory that isn't an array's, such as native memory, is written into an
array of `ArrayPool<byte>.Shared`, and `Finish()` asks the buffer writer for
memory of the table's length, a second time, copies the table into it and
gives the array back, as it does when it rejects the table as too long. A
table that isn't finished leaves the array to the collector. A
`BufferWriterTable` is a value, whose copies share the array, so finishing
it again, or a copy of it, throws an `InvalidOperationException`, and the
array is given back once. Finish a table once in any memory: in an array's,
a table finished again would advance the buffer writer again. Writing into
the memory as a `Span<byte>` instead, with no pooled array or copy, made
`SerializeTo()` 0.84 to 0.92 of the time, but `TableWriter` would have to be
a `ref struct`, which lambdas can't capture, and in that build
`SerializeInto()` wrote the document of 100 rows in 1.13 times the time.

The writer's calls follow from a schema, so it doesn't check them again: a
field index outside its table, or an item outside its vector, leaves the
table's bytes undefined, though every write stays within the writer's bytes,
which for a `BufferWriterTable` are the array that it's written into, bytes
that the buffer writer held before the table among them.
Fields that differ from those that the sizer counted, in their lengths or
number, never write past the table, even in reused bytes longer than it.
Hand-written tables use `TableBuilder`, which checks every field. Both are
mutable structs, so that sizing and writing a table allocates only its
bytes: use them as locals, or pass them by `ref`.

## Errors

Every read of a `TableReader`, a `Vector` or a `StringVector` checks its
range against the bytes that it was given, and throws a `DecodeException` if
it would leave them, whose `Kind` says why and whose properties describe the
read:

- `OutOfRange`: a read of `ByteLength` bytes at `Position` that would leave
  the `Available` bytes. An array's count is checked against the bytes
  before anything is allocated for it. An offset past the largest `int`
  leads past any bytes, since no span is that long, and fails when it's
  read, as a position can't hold it. Code that reads bytes without a
  `TableReader`, as tafla-gen's structs read theirs, throws
  `DecodeException.OutOfRange()`.
- `InvalidUtf8`: a string that isn't valid UTF-8, such as one with an
  overlong encoding or a surrogate, or a string of a vector of strings, whose
  `Position` is where it starts.
- `StringTooLong`: a string of `ByteLength` bytes that hold more characters
  than a .NET `string` can, 1,073,741,791. A table of `UInt32` offsets can
  hold a longer string, so the bytes may be valid, but .NET can't decode it.
  Only a string of more bytes than that can fail so, and its characters are
  counted before anything is allocated for it.
- `ItemEndsBeforeStart`: a vector item, or a string of a vector of strings,
  that ends before the item before it.
- `UnsupportedVersion`: `TableReader` doesn't compare versions. A reader
  throws `DecodeException.UnsupportedVersion()` when `GetVersion()` isn't its
  own, as the example does, so that every failure to decode is a
  `DecodeException`.

No bytes make a read throw any other exception: not an
`IndexOutOfRangeException`, an `ArgumentException`, an `OverflowException`
nor an `OutOfMemoryException`, as the fuzz targets check.

`TableBuilder` throws a `BuildException` when it can't write a table, whatever
the values, and leaves the builder as it was:

- A constructor throws `VersionTooLarge` for a version that doesn't fit in
  the header's slot, and `HeaderTooLong` for a header too long for the offset
  type.
- A setter throws `TooManyFields` for a field beyond the number the table was
  created with, and `TooLong` for one that would make the table too long for
  its offset type, with the length that it would make it, before writing any
  of it. `SetStructArray()` throws `NotWholeStructs` for bytes that aren't a
  whole number of structs, or a struct size of 0, which no bytes are a whole
  number of.
- `WrittenBytes()`, `ToArray()` and nesting a builder throw `Incomplete`
  while fields are left to set.
- `SetTable(fields, fill)` and `SetVector(count, fields, fill)` throw
  `TooManyFields` as the other setters do, and `HeaderTooLong` when the
  nested table's offsets alone are too long for the offset type, before
  `fill` runs. They throw `Incomplete` when `fill` leaves fields of the
  nested table unset, and `TooLong` when the table, with its padding, makes
  its parent too long. A vector checks its count, its items' ends and the
  offsets that every item holds before calling `fill`, so a vector that they
  alone make too long throws `TooLong` first, with the length that they make.
  The item's setters throw as the builder's do, for the nested table's own
  fields and length, and so do their tables recorded in place.

`TableSizer`'s constructors check the version and the header as
`TableBuilder`'s do, and `GetByteLength()` and `CreateWriter()` throw
`TooLong` for a table too long for its offset type, before anything is
allocated, with the table's length and its last field's index.
`TableWriter.SetStructArray()` throws `NotWholeStructs` as the builder does.
A writer whose fields differ from those that its sizer counted throws
`NotAsSized`, with the bytes that the fields wrote, `Written`, and the
table's `Length`: a field that would end past the table throws it without
writing past it, even in longer bytes, after which the writer mustn't be
used, and `Bytes` and `ByteLength` throw it when the fields didn't fill the
table.

Mistakes of the code that calls the runtime, which no bytes or values cause,
throw the argument exceptions of .NET's own APIs:

| API                                             | Throws                                                                                    |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------- |
| `RootOffset()`, `FieldOffset()`                 | `ArgumentOutOfRangeException` for a negative field index                                  |
| `GetStruct()`, `GetStructArray()`               | `ArgumentOutOfRangeException` for a negative size, or a size of 0 of an array of structs  |
| `GetVersion()`                                  | `InvalidOperationException` for a layout without a version                                |
| `Vector.Get()`, `Vector.GetInPlace()`           | `ArgumentOutOfRangeException` for an index that isn't an item's                           |
| `StringVector`'s indexer                        | `ArgumentOutOfRangeException` for an index that isn't a string's                          |
| `TableLayout.OffsetType`                        | `ArgumentOutOfRangeException` for a value that isn't an offset type                       |
| `new TableBuilder()`                            | `ArgumentOutOfRangeException` for a negative number of fields or payload capacity |
| `SetTable()`, `SetStructArray()`                | `ArgumentOutOfRangeException` for an alignment other than 1, 2, 4 or 8, or a negative struct size |
| `SetString()`, `SetStringVector()`, `SetTable()`, `NestedTable` | `ArgumentNullException` for a null string, builder or array                 |
| `SetTable()` and `SetVector()` with a `fill`    | `ArgumentOutOfRangeException` for a negative number of fields or count, `ArgumentNullException` for a null `fill`, and while `fill` runs, `WrittenBytes()`, `ToArray()` and nesting the builder throw `InvalidOperationException` |
| `new TableSizer()`                              | `ArgumentOutOfRangeException` for a negative number of fields |
| `TableSizer`'s and `TableWriter`'s methods      | `ArgumentOutOfRangeException` for a negative count, number of fields, table size or struct size, a size of 0 of an array of structs that a method takes the count of, or an alignment other than 1, 2, 4 or 8, and `ArgumentNullException` for a null string |
| `TableWriter`'s field indices, `SetItemEnd()`, `SetItemEndAligned()` | `ArgumentOutOfRangeException` for an offset or item end that lies outside the writer's bytes. Within them, it writes over another slot or field |
| `TableSizer.CreateWriter(byte[])`               | `ArgumentException` for bytes shorter than the table, before any of them is written      |
| `StringScratch.Room()`, `Rent()`                | `ArgumentNullException` for a null string, and `ArgumentOutOfRangeException` for more room than `StringScratch.MaxRoom` |
| `StringScratch.Encode()`, `Encoded()`           | `ArgumentOutOfRangeException` for a position outside the scratch. Strings encoded past the room that it was rented with are cut short |
| `StringScratch.VectorRoom()`                    | `ArgumentNullException` for a null string                                                 |
| `BufferWriterTable.Get()`, `Write()`            | `ArgumentNullException` for a null buffer writer, `ArgumentOutOfRangeException` for a negative room or one more than `BufferWriterTable.MaxRoom`, and `ArgumentException` for a buffer writer that returns fewer bytes than were asked for, which `IBufferWriter<T>` doesn't allow, and which leaves it as it was. A buffer writer that can't give that many throws an exception of its own, such as a `PipeWriter`'s `OutOfMemoryException` |
| `BufferWriterTable.CreateWriter()`, `Finish()`, `Encode()` | As `new TableSizer()` and its writer, and `BuildException` of kind `NotAsSized` for a header, field or string that ends past the room, or of kind `TooLong` for a table too long for its offset type, before the buffer writer advances. `Encode()` throws `ArgumentOutOfRangeException` for a value that isn't an offset type, or a count outside the room, as at a negative position, and `Finish()` for a length outside the room or shorter than the header and offsets, or a negative number of fields, before anything is written, and `InvalidOperationException` for a table in pooled memory that was finished before |

## Conversions

Each setter takes its field's own C# type, `sbyte`, `byte`, `short`,
`ushort`, `int`, `uint`, `long`, `ulong`, `Half`, `float` or `double`, so the
caller converts a value to it, as C# converts, but for a `float16`, whose
setters take a `float` too, and convert it as every implementation does:

| Value                                  | Written as                                                                                                     |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| An integer outside its field's range   | A cast keeps the low bits in an unchecked context, C#'s default: `unchecked((byte)300)` is 44. A checked one throws an `OverflowException`, and a constant out of range doesn't compile |
| A fraction or NaN for an integer field | A cast truncates toward zero, and saturates at the type's limits, with NaN as 0, since .NET 9                  |
| A `double` too large for a `float`     | `(float)` makes it infinity of its sign, and rounds other values to the nearest `float`                        |
| A lone surrogate in a string, or in a vector of strings | U+FFFD, as `Encoding.UTF8` writes it, which TypeScript and Java write too                     |
| A bool of a byte other than 1 or 0     | Its byte, which readers read as true. C# makes every bool 1 or 0, which `SetBoolArray()` copies at once; only unsafe code or interop makes another |
| A `float` for a `float16`              | Rounded to the nearest float16, ties to even, from 65,520 to infinity of its sign, and to subnormals and the zero of its sign below 2^-14, as [SPEC.md](../SPEC.md#float16) fixes it. A NaN is the quiet NaN `0x7e00`, or `0xfe00` with its sign bit set |

Floats keep all their bits, a NaN's payload too, in both directions, but for
a `float` written as a `float16`. A `Half` is written as its bits, so a NaN
that `(Half)` converts keeps the top of its payload, such as `0x7f00` for the
`float` `0x7fe00000`, where the `float` overloads write `0x7e00`. They're
there so that a `float` is written as in every other language, as the format
requires; C# picks them over the `Half` overloads for an argument that
converts to both, such as an integer or an empty collection expression, since
otherwise it finds such a call ambiguous. A `Half` widens to a `float` exactly,
and `(Half)` rounds a `double` once, where `SetFloat16((float)value)` rounds
it twice.

## Byte orders and 32-bit hosts

On a little-endian host, arrays are copied into a table in bulk and read in
place. A big-endian host, which .NET runs on as s390x, copies and swaps the
bytes of each element instead, and 32-bit Arm copies the elements that it
reads, since it faults on some unaligned loads of floats and 64-bit integers,
and a byte array's elements are aligned only to 4 bytes there, and may move
to another multiple of 4 when the garbage collector compacts the heap.

Building with `-p:TaflaPortable=true` copies every array that the runtime
reads on any host, so that `dotnet test -p:TaflaPortable=true` tests that
path, without the byte swap, which only a big-endian host runs. CI runs the
tests on s390x as well, emulated by QEMU, so that the byte swap is tested
too, as the Development section describes.

32-bit x86 returns floats on the x87 stack, whose loads quiet a signalling
NaN, so `GetFloat32()` and `GetFloat64()` may return one quieted there, as
may any method that returns a float, such as `BitConverter.UInt32BitsToSingle()`
in unoptimized code. A float passed to a method keeps every bit, so the
setters write every bit of the floats that they're given, and the bytes and
the spans of arrays keep them too: read a signalling NaN's bits with
`GetUInt32()` or `GetUInt64()`, or from an array. `GetFloat16()` returns a `Half`,
which holds its bits as an integer, so it keeps them. The tests make their floats
from bits in memory, and accept a quieted signalling NaN only from the scalar
getters, and only in a 32-bit x86 process.

CI runs the tests in a 32-bit process on both: on x86 with Microsoft's x86
SDK on Windows, and on 32-bit Arm natively, on GitHub's Arm runners, as the
Development section describes. A 32-bit process skips one test, of a string
longer than a .NET string holds, which needs 1 GiB of it.

## Development

The runtime targets .NET 10, the current long-term support release, with
C# 14, and `global.json` asks for its SDK, 10.0.100 or a later feature
band. Run the commands below from this directory:

```sh
dotnet format --verify-no-changes
dotnet format whitespace --folder --include-generated --verify-no-changes --include tests/Tafla.Generated/ tests/names/ tests/cursor/ tests/struct_arrays/ tests/array_positions/ tests/fixed_vectors/ benchmarks/Tafla.Benchmarks/Generated/TaflaGen/ benchmarks/Tafla.Benchmarks/Generated/Lists/
dotnet build
dotnet test
dotnet test -p:TaflaPortable=true
```

`dotnet format` checks the formatting and code style of `.editorconfig`, and
the build treats every warning as an error, with .NET's recommended
analyzers, the code style and the trimming and AOT analyzers, and requires
documentation of every public API. `dotnet test` runs the tests with
Microsoft.Testing.Platform, which `global.json` selects, as xUnit v3 needs,
and the benchmarks' check that every codec reads back what it wrote. The
tests' packages, xUnit v3 and CsCheck, the fuzz targets', SharpFuzz, and the
libraries that the benchmarks compare tafla with, are pinned in
`Directory.Packages.props` and locked in each project's `packages.lock.json`,
which CI restores in locked mode, on one host before its other jobs when a
change touches them. After a change of a version, `dotnet restore
--force-evaluate` updates every lock file that records it, including those
of the projects that reference the one whose package changed, such as the
benchmarks' tests. The runtime and the library of generated
code depend on no package, and have no lock file: the SDK adds its trimming
analyzers' package to them, at the SDK's own version, which a lock file would
tie to one SDK. The build writes
everything under `artifacts/`.

```sh
dotnet pack src/Tafla
scripts/test-package.sh
```

`dotnet pack` packs the runtime into `artifacts/package/release/`, with its
symbols in a `.snupkg`, as the release publishes it, and
`scripts/test-package.sh` tests the package as a project that uses it
would: `tests/package` restores it from there and runs, and then runs
compiled ahead of time with Native AOT, whose analysis of the trimmed package
fails on any warning. It then fails if that app holds .NET's formatting of
enums, about 70 KB, which tafla links into a small app or a native library as
soon as the runtime formats an enum or boxes one, as an exception's value.
`tests/package/Program.cs` calls the code that once did, so add a call there
for new code that could. If no change of tafla's explains a failure, a new
release of .NET may link it by itself: publish the program without its calls
to tafla to see. Native AOT needs a C toolchain, and its packages come
from nuget.org. Homebrew's .NET SDK, which is built from source, links
executables of Native AOT with OpenSSL and Brotli, which
`LIBRARY_PATH="$(brew --prefix openssl@3)/lib:$(brew --prefix brotli)/lib"`
lets the linker find.

```sh
host=$(scripts/build-gen.sh)
dotnet pack src/Tafla
dotnet pack src/Tafla.Gen -p:TaflaGenHosts=$host
scripts/test-gen-package.sh
```

`src/Tafla.Gen` packs tafla-gen for .NET projects: the tafla-gen command of
each host, and the MSBuild targets in `src/Tafla.Gen/build` that generate a
project's schemas' code with the host's. It builds no assembly, so it's
outside `Tafla.slnx`. `scripts/build-gen.sh` builds this host's command from
`rust/gen`, with cargo, into `artifacts/tafla-gen/`, and prints the host's
name, and `-p:TaflaGenHosts` packs that host's command alone, where the
release packs every host's. `scripts/test-gen-package.sh` tests the package
as a project that uses it would: `tests/gen-package` restores it and the
runtime's package, generates the code of an example schema and of a schema of
its own as it builds, and runs it. The script then checks that a build that
changes nothing doesn't generate again, and that a schema's error fails the
build.

The byte swap of a big-endian host runs only there. Microsoft builds no .NET
for s390x, but Red Hat does, so CI runs the tests that `dotnet build` built,
which are IL, in Red Hat's container of the .NET 10 runtime for s390x,
emulated by QEMU. Docker Desktop emulates it already, and Docker on Linux
once `docker run --privileged --rm tonistiigi/binfmt --install s390x` has
registered QEMU:

```sh
docker run --rm --platform linux/s390x -v "$PWD/..:/repo:ro" -w /repo/csharp \
    registry.access.redhat.com/ubi9/dotnet-100-runtime \
    dotnet artifacts/bin/Tafla.Tests/debug/Tafla.Tests.dll
```

CI runs the tests in a 32-bit process too. On Windows, Microsoft's x86 SDK
builds and runs them as x86, as `dotnet test` from its directory does,
`C:\Program Files (x86)\dotnet`. 32-bit Arm runs the same IL in Microsoft's
container of the .NET 10 runtime for it, on a 64-bit Arm host that runs
32-bit Arm natively, as GitHub's Arm runners do. Apple silicon doesn't, and
QEMU's emulation of 32-bit Arm crashes .NET's runtime, in Docker Desktop and
in QEMU 10.0 alike:

```sh
docker run --rm --platform linux/arm/v7 -v "$PWD/..:/repo:ro" -w /repo/csharp \
    mcr.microsoft.com/dotnet/runtime:10.0 \
    dotnet artifacts/bin/Tafla.Tests/debug/Tafla.Tests.dll
```

Some of GitHub's Arm runners have cores without AArch32, such as
Neoverse-V3, and CI can't choose its host. On those a pull request's or a
push's job warns that no test ran, while the release's checks fail, so that
a rerun takes another host. Each of the two containers' jobs writes how many
tests ran, and which were skipped, to its summary, with the message of each
test that failed, where CsCheck names the seed that reproduces it:
`-result-ctrf tests.json` writes the runner's report, and
`scripts/summarize-tests.sh <title> tests.json` reads it.

The tests in `tests/Tafla.Tests` are:

- `ConformanceTests`: the conformance suite in `conformance/`: valid tables
  read back their values and rebuild byte for byte, equivalent tables read
  their valid case's values, and invalid tables fail with a
  `DecodeException` at their field. The cases of presence, in
  `conformance/presence/`, are read and rebuilt alike: their absent fields
  must have the offset 0, and a table that a later revision reads must lack
  the fields that its description counts as missing.
- `AbsentFieldsTests`: properties of tables with absent fields, from the
  conformance suite's descriptions with fields left out at every depth: they
  read back, their absent fields' offsets are 0, a sizer and a writer write
  what the builder writes, in reused bytes too, a reader of a later revision
  finds the fields after a table's own missing, and corrupted bytes read as
  values or a `DecodeException` within the bytes.
- `RoundTripTests`, `FormatTests`, `DecodeExceptionTests`,
  `TableBuilderTests`, `TableWriterTests` and `StringVectorTests`:
  properties of tables built, and sized and written, from the conformance
  suite's descriptions, which `Tables/` parses, generates with CsCheck, builds
  and reads, as Go's `tests/internal/tables` does, and examples of the errors
  and of every boundary: signed zero, NaN, integer limits, empty arrays, the
  limits of each offset type, strings outside the Basic Multilingual Plane
  and unaligned bytes.
- `NestedOffsetTypeTests`: nested tables and vector items of another offset
  type than their parent's: each is limited by its own, at 255 and 65,535
  bytes and a byte past them, in a parent that holds it and in one that
  doesn't; the writer returns to each parent's offset type; and
  `Vector.GetTable()` and `Tables()` read an item in place or within its
  end, so that an item of another offset type, with any of its bytes
  overwritten, reads the same whatever follows it.
- `AlignedVectorTests`: aligned vectors of tables, whose descriptions the
  properties above also draw with each alignment: the bytes that the builder
  and the writer write for alignments of 1, 2, 4 and 8, from the start of the
  table that holds the vector; a table that padding alone pushes past 255 or
  65,535 bytes is rejected, and fits with items shorter by that padding; an
  item of exactly its own offset type's limit isn't charged for the padding
  after it; and a writer whose sizer didn't count the padding throws before
  writing any of it.
- `StringScratchTests`: a table whose own strings are encoded once, into a
  `StringScratch`, holds the bytes that the builder writes, for the
  descriptions' tables with strings of any UTF-16 code units and absent
  fields among them, with room below, at and above a scratch's, and is
  rejected as a sizer that counts its strings rejects it; a scratch rented
  while another is holds its own strings.
- `BufferWriterTableTests`: a table written forward into a buffer writer's
  memory, after the bytes that it holds, in an array's memory or memory
  that isn't an array's, holds the bytes that the builder writes, for the
  descriptions' tables, and is rejected as a sizer rejects it, with a field,
  header or string past its room, as too long for its offset type, or for a
  buffer writer that gives too little, leaving the buffer writer as it was
  and giving the pool's bytes back.
- `TableLayoutTests`: the names of offset types and the error of a value
  that isn't one, which the runtime writes without .NET's formatting of
  enums.
- `ExampleTests`: the examples above.
- `Generated/`: the code that tafla-gen generates from the example schemas
  at the root of the repository, in `tests/Tafla.Generated`, writes what
  `TableBuilder` writes of the same fields, reads them back, writes into the
  caller's bytes as into new ones, reads corrupted and arbitrary bytes as
  values or a `DecodeException`, and writes and reads the cases of
  `conformance/generated` byte for byte, as every language's does.
  `NamesTests` runs the code of `tests/names.tafla`, of names that would
  clash in C#, and `PresenceTests` the code of `schemas/presence.tafla`, of
  optional fields and fields added by later versions and revisions, which its
  readers find missing from older tables. `EncodedStringsTests` checks that
  `Serialize()`, which encodes a message's strings once, writes what
  `SerializeInto()` writes after counting them, and throws what it throws:
  for strings of any code units, with room either side of a scratch's, in
  messages too long for their offset types, and in messages written while
  another is and on two threads at once. `BufferWriterTests` checks that
  `SerializeTo()` writes what `Serialize()` writes, after a buffer writer's
  bytes, and throws what it throws, leaving the buffer writer as it was, for
  strings of any code units, messages longer than a scratch, and a buffer
  writer that holds a message but not its room, and `GeneratedMessageTests`
  checks it for every example message, in an array's memory and in memory
  that isn't an array's.

The property tests run 256 cases each, on every core, and print the seed of
a failing case, which `CsCheck_Seed=<seed> dotnet test` runs again.

### Fuzzing

`fuzz/Tafla.Fuzz` holds the fuzz targets, which mirror `rust/fuzz`'s, and
which libFuzzer runs through [SharpFuzz](https://github.com/Metalnem/sharpfuzz):
SharpFuzz instruments the IL of `Tafla.dll` to record the branches that its
reads take, and [libfuzzer-dotnet](https://github.com/Metalnem/libfuzzer-dotnet)
runs the targets' process for libFuzzer and passes it each input. An exception
that escapes a target is a finding, as are a hang and a run out of memory:

- `table_reader` reads the rest of its input with every getter of
  `TableReader` at a position, in an offset type and header, which the
  input's first four bytes choose, and reads every array, struct array,
  vector and vector of strings there. Each read must return the value or
  bytes that lie where the format puts them, exactly when they lie within
  the input, and otherwise throw a `DecodeException` that describes the very
  read that leaves it.
  Arrays must be spans of the input where the runtime reads them in place,
  and copies outside it where it doesn't. Any other exception, such as an
  `ArgumentOutOfRangeException` or an `IndexOutOfRangeException`, is a
  finding, since the target makes none of the mistakes of a caller that
  those are for. So is a read that allocates more than the string or copy
  that it returns, or, when it throws, more than 4 KiB for its exception,
  where the most measured was 1,672 bytes. Only the read of a string of more
  than 1,024 bytes that isn't valid UTF-8 may allocate more: the `string`
  that its characters were counted for, of at most 2 bytes for each of its
  bytes, besides its exception. Rust's target reads at every
  position of every input instead, which C++'s doesn't either: a .NET
  exception takes about 3 µs to throw and catch, and most reads of arbitrary
  bytes throw.
- `conformance` reads its input as every valid case of the conformance suite
  describes it, with the conformance test's descriptions and reader in
  `tests/Tafla.Tests/Tables/`. A case's own bytes must read as it describes
  them, and a vector's items read in order must agree with its count and
  with those found by index, or the reader throws an
  `InconsistentReadException`, which escapes.

The targets' process runs out of memory at 2 GiB of heap, as libFuzzer's
default `-rss_limit_mb` bounds the other languages' targets, since libFuzzer
can't bound the memory of the process that libfuzzer-dotnet runs.

libfuzzer-dotnet runs on Linux. `fuzz/fuzz.sh` builds it from its source at a
pinned commit with Clang's libFuzzer, builds the targets, instruments the
runtime, and runs a target, with libFuzzer's options, from the corpus that
its earlier runs grew in `artifacts/fuzz/corpus/` and the conformance
suite's tables. It needs the .NET 10 SDK, Clang and Clang's runtime of
libFuzzer, `libclang-rt-<version>-dev` on Debian and Ubuntu, curl and
`sha256sum`, and the network, the first time, for libfuzzer-dotnet's source
and the targets' packages. `TAFLA_PORTABLE=true` builds the runtime to copy
every array that it reads, as `-p:TaflaPortable=true` does, so that the
copies are fuzzed too:

```sh
fuzz/fuzz.sh table_reader -max_total_time=300 -timeout=10
fuzz/fuzz.sh conformance -max_total_time=300 -timeout=10
TAFLA_PORTABLE=true fuzz/fuzz.sh table_reader -max_total_time=300 -timeout=10
```

Elsewhere, Microsoft's container of the .NET 10 SDK, which is Ubuntu, runs
it:

```sh
docker run --rm -v "$PWD/..:/repo" -w /repo/csharp mcr.microsoft.com/dotnet/sdk:10.0 sh -c '
    apt-get update && apt-get install --yes --no-install-recommends clang &&
    apt-get install --yes --no-install-recommends "libclang-rt-$(clang++ -dumpversion | cut -d. -f1)-dev" &&
    fuzz/fuzz.sh table_reader -max_total_time=300 -timeout=10'
```

libFuzzer writes an input that fails to `artifacts/fuzz/<target>/`. The
targets read files too, on any host, without libFuzzer, as
`dotnet artifacts/bin/Tafla.Fuzz/debug/Tafla.Fuzz.dll table_reader <file>`
does after `dotnet build`, and a finding becomes a regression test in
`tests/`. The C# workflow runs each target for a minute, and `table_reader`
again with arrays copied, and the fuzz workflow runs each target with arrays
in place and copied for five minutes every week, from the corpus that its
earlier runs grew, uploading what fails.

## Generated code

tafla-gen's `csharp` target generates a file of C# from a schema, whose
readers read its messages and tables through a `TableReader`, and whose
fields write them with a `TableSizer` and a `TableWriter`, a message's own
strings through a `StringScratch`, or into a caller's buffer writer with a
`BufferWriterTable`, as
[its README](../rust/gen/README.md) describes. The code that it generates
from the example schemas at the root of the repository is its golden output,
which `rust/gen/tests/golden.rs` keeps as it generates it: regenerate it with
`TAFLA_GEN_UPDATE=1 cargo test -p tafla-gen` from `rust/`, rather than edit
it. It lies in `tests/Tafla.Generated`, a library of its own, which compiles
it as a user's project would, without implicit usings, and with the
analyzers of trimming and ahead-of-time compilation. Its
`<auto-generated>` header keeps a project's analyzers and `dotnet format`
off it; here `.editorconfig` turns the build's analyzers back on for it, and
`dotnet format whitespace --folder --include-generated` checks its
formatting, which plain `dotnet format` skips. `tests/names` holds the code
of `tests/names.tafla`, `tests/cursor` that of `tests/cursor.tafla`,
`tests/struct_arrays` that of `tests/struct_arrays.tafla`,
`tests/array_positions` that of `tests/array_positions.tafla` and
`tests/fixed_vectors` that of `rust/gen/tests/fixed_vectors.tafla`, which
C# shares with Go and Rust, whose items of 32, 33, 128 and 129 bytes
`FixedVectorTests` checks with all three serializers, as it checks `Pair`,
whose two vectors of 128-byte items take 264 bytes, just past the 256 from
which the serializers share one loop per item type. The generator tests
`rust/gen/tests/csharp_schemas.rs` and `rust/gen/tests/fixed_vectors.rs`
keep these files up to date.

A field that may be missing from a table, optional or added `since` a
version, reads as `null` where the table lacks it when it's a string or a
struct, and as its default when it's a scalar. Spans, views and nested
tables' readers are `ref struct`s, which can't be nullable, so they read as
empty, or as the default reader, whose reads throw a `DecodeException`, as
every other field reads as a property. A `Has<Field>` property beside a
scalar or a `ref struct` tells whether the table holds it. In the fields that
write a table, an optional field is nullable, and null leaves it out: a
`ReadOnlyMemory<T>?` that holds an empty array writes an empty one, so a
`null` array, which converts to empty memory, isn't left out. A message whose
`since` names its first version reads every version from its `FirstVersion`
to its `FormatVersion`. A message or table with an optional field is written
field by field, through the sizer and the writer, rather than whole.

Not yet part of the runtime: the writer's reservation of a table's leading
fields of fixed sizes among its others, as Go's `ReserveFields()` does, which
wrote the record above, with a sizer and a writer, in 0.89 of the time of
each field's call in a prototype, where writing it whole took 0.56 there.
