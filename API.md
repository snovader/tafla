# The runtimes' API

tafla's eight runtimes read and write one format, which [SPEC.md](SPEC.md)
describes, with APIs that share their domain names: table, field, layout, offset
type, offset size, vector, builder, reader and decode error. Each spells them as
its language does. This file lists where the runtimes' readers and builders
differ beyond spelling, which of those differences are intended, and why, so
that a difference that isn't listed here is a bug to fix rather than a choice to
keep.

The tables give each runtime's name for a method. Where a name differs only in
case, as `getStrings()` and `get_strings()` do, it's the same method.

## Header reads

A table's header holds its length when its layout is sized, and its version when
it's versioned, as `SPEC.md` describes.

| Runtime    | Length                           | Version                       | Layout's flags                   |
| ---------- | -------------------------------- | ----------------------------- | -------------------------------- |
| TypeScript | `size(): number`                 | `version(): number`           | `isSized()`, `isVersioned()`     |
| Python     | `size() -> int`                  | `version() -> int`            | `is_sized()`, `is_versioned()`   |
| Java       | `size(): long`                   | `version(): long`             | `isSized()`, `isVersioned()`     |
| Rust       | `size() -> Result<usize, _>`     | `version() -> Result<u32, _>` | `is_sized()`, `is_versioned()`   |
| Go         | `Size() (int, error)`            | `Version() (uint32, error)`   | `IsSized()`, `IsVersioned()`     |
| C++        | `size() -> std::size_t`          | `version() -> std::uint32_t`  | `is_sized()`, `is_versioned()`   |
| Swift      | `size: Int`, a throwing property | `version: UInt32`, likewise   | `isSized`, `isVersioned`         |
| C#         | `GetSize(): uint`                | `GetVersion(): uint`          | `Sized`, `Versioned`, properties |

The length of a table whose layout isn't sized is the length of the bytes that
the reader was given. Reading the length of a sized table fails with the decode
error when the bytes can't hold it. Reading the version of a layout without one
is a mistake of the caller's, rather than of the bytes: it fails with
`TypeError` in TypeScript and Python, `IllegalStateException` in Java,
`InvalidOperationException` in C#, a panic in Go, and a precondition in Swift.
Rust and C++ offer `version()` only on a reader of a versioned layout.

A layout's flags say what a layout is. A layout's `version()` is the version
that writers write, which `TableReader`'s `version()` reads back from a table.
The options that make a layout, such as TypeScript's
`TableLayout.create({ sized })`, Python's `TableLayout(sized=...)` and Java's
`TableLayout.builder().sized(boolean)`, name what they set, as do Rust's, Go's
and C++'s `sized()`, which return a sized layout.

- C# reads the length and the version with `GetSize()` and `GetVersion()`,
  methods, since .NET's design guidelines keep properties from throwing, and its
  layout's flags, which can't fail, are properties. Swift's `size` and `version`
  are properties whose getters throw.

## Vectors of tables

The parent writes a vector's count and ends in its own offset type. A
headerless item of the same offset type reads in place. Otherwise the
item's end limits all reads of its fields, including those of further nested
tables, as [`SPEC.md`](SPEC.md#reading-nested-tables) describes. A reader can
enforce that limit with a slice of the bytes or an explicit end position.

| Runtime    | Count                         | One item                                                                       | Every item                                                                                 | A view                             |
| ---------- | ----------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | ---------------------------------- |
| TypeScript | `getVectorLength(position)`   | `getVectorOffset(position, i)`, `getVectorItemOffset(position, count, i)`      | `getVectorOffsets()`: `number[]`; `getVectorItemBytes()`: `Uint8Array[]`, views            | Generated `<Item>Vector`           |
| Python     | `get_vector_length(position)` | `get_vector_offset(position, i)`, `get_vector_item_offset(position, count, i)` | `get_vector_offsets()`: `array[int]`; `get_vector_item_bytes()`: `list[memoryview]`, views | Generated `<Item>Vector`           |
| Java       | `getVectorLength(position)`   | `getVectorOffset(position, i)`, `getVectorItemOffset(position, count, i)`      | `getVectorOffsets()`: `int[]`; `getVectorItemBytes()`: `byte[][]`, copies                  | Generated `<Item>Vector`, a `List` |
| Rust       | `Vector::len()`               | `Vector::get(i)`, `get_in_place(i)`: `&[u8]`                                   | `iter()`, `iter_in_place()`, lazy                                                          | `get_vector(position)`: `Vector`   |
| Go         | `Vector.Len()`                | `Get(i)`, `GetInPlace(i)`: `[]byte`                                            | `Items()`, `ItemsInPlace()`, lazy                                                          | `GetVector(position)`: `Vector`    |
| C++        | `Vector::size()`              | `get(i)`, `get_in_place(i)`: `std::span`                                       | `items()`, `items_in_place()`, lazy                                                        | `get_vector(position)`: `Vector`   |
| Swift      | `Vector.count`                | `item(at:)`, `itemInPlace(at:)`: `RawSpan`                                     | `indices`, lazy                                                                            | `vector(at:)`: `Vector`            |
| C#         | `Vector.Count`                | `Get(i)`, `GetInPlace(i)`: `ReadOnlySpan<byte>`                                | `Items()`, `ItemsInPlace()`, lazy                                                          | `GetVector(position)`: `Vector`    |

Reading the count checks that the count, and the slots that hold the items'
ends, lie within the bytes, so a count that the bytes can't hold fails before
anything is allocated for it. The ends' values are checked when the items that
they bound are read: a view, or a lazy iteration, fails at the first item that
ends before it starts or past the bytes, and a read of every item at once fails
before it returns any. In Python, iterating a generated view checks every item's
end before it returns the first item. For a table of fixed size without structs,
the view's `iter_field_values()` instead checks each item's end as it reaches
the item; for any other table, it iterates the view, and so checks every end
first.

- **Items as positions or as bytes.** In TypeScript, Python and Java, an item is
  a position, which the reader of the whole buffer reads, and in the other
  runtimes it's the item's bytes. Each language allows both. A slice of bytes is
  a value without an allocation in Rust, Go, C++, Swift and C#, and a reader of
  a slice is too; in TypeScript and Python, a view of the item's bytes and a
  reader of them are objects, and Java has no slice of a `byte[]`. Reading a
  vector of 100 nested tables in Node 26.13, the comparison suite's workload,
  took 1.27 µs through the generated view of positions, and 8.69 µs reading each
  item's bytes with a reader of its own. That measures one way of reading the
  bytes, which creates a view and a reader for each item, rather than every way;
  it's the reason to keep positions while no faster way to read bytes is
  measured.
- **No runtime view of positions in TypeScript, Python and Java.** Each
  generated view reads and checks the vector's count once. Its
  `get(i)` passes that count to the function that finds the item, such as
  `getVectorItemOffset()`. A runtime `Vector` of positions, wrapped by the
  generated view, read the same vector in 1.61–1.64 µs against 1.27, as one
  prototype in Node 26.13. It measures that prototype rather than every design
  of one, and a runtime view can be added as `getVector()` if a design measures
  as fast.
- The methods that take a vector's `count` exist for the views that hold it:
  `getVectorItemOffset()` for the generated views, `getStringVectorItem()` for
  `StringVector`, and Java's `getVectorItemsStart()` and `getVectorItemEnd()`
  for its views' iterators, which read one end for each item. Python's
  `get_vector_fields()` and `iter_vector_fields()` read each item's values in
  one call, for its generated code.

### Choosing an item's layout and alignment

The generated code knows the offset types from the schema. For a table
shared between different parents, the view can choose the right bounds for
each parent. The following calls read a headerless item whose offset type
may differ from its parent's, and write a vector of builders or bytes whose
items start at multiples of 8 from the start of the parent.

| Runtime    | Reading an item when its offsets may differ                 | Aligning a vector                                |
| ---------- | ----------------------------------------------------------- | ------------------------------------------------ |
| TypeScript | `getVectorItemReader(reader, position, count, i, layout)`   | `setVector(items, 8)`                            |
| Python     | `get_vector_item(position, count, i)` for a new reader      | `set_vector(items, alignment=8)`                 |
| Java       | `getVectorItemRange(position, count, i)`, `forVectorItem()` | `setVector(items, 8)`                            |
| Rust       | `get_table(i, offset_type)`, `tables(offset_type)`          | `set_vector_aligned(items, Alignment::Eight)`    |
| Go         | `GetTable(i, offsetType)`, `Tables(offsetType)`             | `SetVectorAligned(tafla.Align8, items...)`       |
| C++        | `TableVector<T, ItemOffsetSize>`                            | `set_vector(std::move(items), Alignment::eight)` |
| Swift      | `item(at: i, offsetType: offsetType)`                       | `setVector(items, alignment: .eight)`            |
| C#         | `GetTable(i, offsetType)`, `Tables(offsetType)`             | `SetVector(items, alignment: 8)`                 |

In TypeScript, import `getVectorItemReader` from `tafla/generated`, the
entry that holds the functions for generated code, which re-exports them
from the runtime's one module. For fixed fields, generated code can keep
the parent's reader and pass the item's end to each field getter. The
vector's `fields()` reads one end per item in a forward pass. The functions
for nested offset types and for aligned vectors are separate exports so a
bundler can leave out the ones the generated code doesn't use.

In Python, use `get_vector_item()` for a different offset type and
`get_vector_item_offset()` with the parent reader for the same type.
In Java, `getVectorItemRange(position, count, i)` returns an item's start
and end in one `long`, reading each end once. `forVectorItem(offsetType,
end)` returns the reader itself for an item of its own offset type, and
otherwise a reader that shares the array and its positions and reads
nothing at or past the end. A table field of another offset type is read
by the reader from `withOffsetType(offsetType)`. In C++, pass 1, 2 or 4 for
`ItemOffsetSize` when the item's offset type can differ from its parent's.
The default, `tafla::kItemsInPlace`, assumes they always match.

By default, items follow each other without padding. Use alignment when a
consumer needs typed slices and the message can start on that boundary in
memory. Padding before the next item belongs to the preceding item's range.
When rebuilding a vector from bytes, supply the tables without that padding.
The [in-place callbacks](#building-tables-in-place) use their parent's offset
type and write items back to back.

## Vectors of strings

A vector of strings lays out its count and ends as a vector of tables does, and
then each string's UTF-8. In every runtime, the reader's `getStringVector()`, in
its language's form of the name, returns a `StringVector`, which reads each
string when it's asked for, from its two ends, without reading the others.

| Runtime    | The view                                                      | One string                      | Every string, at once                                         |
| ---------- | ------------------------------------------------------------- | ------------------------------- | ------------------------------------------------------------- |
| TypeScript | `getStringVector(position)`: `StringVector`                   | `get(i)`                        | `getStrings(position)`, `toArray()`: `string[]`               |
| Python     | `get_string_vector(position)`: `StringVector`                 | `view[i]`                       | `get_strings(position)`, `tolist()`: `list[str]`              |
| Java       | `getStringVector(position)`: `StringVector`, a `List<String>` | `get(i)`                        | `getStrings(position)`: `String[]`; the view's iterator, lazy |
| Rust       | `get_str_vector(position)`: `StringVector`                    | `get(i)`: `&str`, borrowed      | `to_vec()`: `Vec<&str>`, borrowed                             |
| Go         | `GetStringVector(position)`: `StringVector`                   | `Get(i)`, borrowed              | `Strings()`: `[]string`, borrowed                             |
| C++        | `get_string_vector(position)`: `StringVector`                 | `get(i)`: `std::string_view`    | `to_vector()`: `std::vector<std::string_view>`                |
| Swift      | `stringVector(at:)`: `StringVector`                           | `view[i]`, a throwing subscript | `[String](view)`                                              |
| C#         | `GetStringVector(position)`: `StringVector`                   | `view[i]`                       | `ToArray()`: `string[]`                                       |

Viewing the vector checks that its count, and the slots that hold its strings'
ends, lie within the bytes, and fails with the decode error otherwise. The ends'
values are checked when the strings that they bound are read, and so is each
string's UTF-8: through the view's index, a string that ends before it starts or
past the bytes, or isn't valid UTF-8, fails when it's read, and the strings
before it read. Reading every string at once fails with the error of the first
string that fails, before it returns any. Python's `iter(view)` reads every
string at once, as `tolist()` does, and then iterates over them, so it fails
before it returns any string; its index reads one string. Java's iterator, and
Rust's, C++'s and C#'s iteration, read each string as it's reached.

A view reads the bytes that its reader was given, and how long they stay
readable follows each language's rules for memory:

- In TypeScript, Python and Java, a view holds its reader, which holds the
  bytes, so they stay alive while the view is held.
- In Go, a view holds a slice of the bytes, which keeps them alive, and the
  strings that it returns share them, so the bytes must not change while the
  strings are in use.
- In Rust, a view and its strings borrow the bytes, and the borrow checker keeps
  them from outliving the bytes.
- In Swift, a view is nonescapable, and in C#, a `ref struct` over the reader's
  span, so neither can outlive the bytes. The strings that they return are new
  strings, the caller's to keep.
- In C++, a view and its `std::string_view`s borrow the bytes, and the caller
  must keep the bytes alive, and unchanged, while they're used.

Reading every string at once can take less time than reading each, since the
strings lie one after another: TypeScript decodes runs of strings of ASCII at
once, and the other runtimes but Swift read each end once, as the next string's
start. It isn't faster for every workload: `yarn bench:lists`, which
`typescript/benchmarks/README.md` describes, measures some where TypeScript's
reads at once take longer than its reads of each. Swift's `[String](view)` reads
each string through the view's subscript, from its two ends, since a Swift
`String` validates its UTF-8 as it's copied, which leaves no saving in reading
the strings as one run. Rust's, Go's and C++'s strings are views of the bytes,
and the other runtimes' are new strings.

`getStringVectorItem(position, count, index)`, in TypeScript, Python and Java,
and Rust's `get_str_vector_item()`, read one string with the count that a caller
has read, as `StringVector` does in TypeScript, Python and Java, and as a
binding of Rust's reader to another language does.

## Reserving field records in Rust

Rust's `TableBuilder::with_field_capacity(fields, layout, capacity)` can
reserve the field records that the builder collects before writing the
table. The estimate includes the root fields and the fields of tables and
vector items recorded in place. It doesn't change the number of fields
to set. Use a trusted count because a field record can be larger than its
value. An estimate past the layout's field limit or a failed reservation
falls back to the usual allocation.

## Building tables in place

Each builder can record a nested table, or each item of a vector, among its
parent's fields, through a function that sets its fields, rather than from a
builder of its own.

| Runtime    | A table                                    | A vector                                     | The function's argument |
| ---------- | ------------------------------------------ | -------------------------------------------- | ----------------------- |
| TypeScript | `setTableInPlace(fields, fill)`            | `setVectorInPlace(count, fields, fill)`      | `TableItem`             |
| Python     | `set_table_in_place(fill, *args, fields=)` | `set_vector_in_place(values, fill, fields=)` | The builder             |
| Java       | `setTable(fields, fill)`                   | `setVector(count, fields, fill)`             | `Item`                  |
| Rust       | `set_table_with(fields, fill)`             | `set_vector_with(count, fields, fill)`       | `InPlaceTable`          |
| Go         | `SetTableFunc(fields, fill)`               | `SetVectorFunc(count, fields, fill)`         | `Item`                  |
| C++        | `set_table(fields, fill)`                  | `set_vector(count, fields, fill)`            | `Item`                  |
| Swift      | `setTable(fields:_:)`                      | `setVector(count:fields:_:)`                 | `Item`                  |
| C#         | `SetTable(fields, fill)`                   | `SetVector(count, fields, fill)`             | `Item`                  |

Java, C++, Swift and C# overload `setTable()` and `setVector()`, whose arguments
tell a nested builder from a function, and the other runtimes give the in-place
calls names of their own. TypeScript could declare overloads, and Python could
dispatch on its arguments' types, but each would then check its arguments' types
at run time, on a builder's hot path, and document two contracts under one name.
Rust's `_with` and Go's `Func` are their languages' usual suffixes for a call
that takes a function. Python's `set_vector_in_place()` takes the values to
write, and calls the function with the builder and each value, where the others
take a count and call it with each index.

## Reserving and borrowing a C# builder's bytes

C#'s `TableBuilder` writes into a growing array. For example,
`new TableBuilder(100, payloadCapacity: 4096)` reserves 4,096 bytes for
the values of 100 fields. A custom layout goes between the field count
and `payloadCapacity`. The builder allocates the estimated space after
the header and field offsets, up to the layout's limit. Use a trusted
estimate because the allocation is immediate.

Once every field is set, `WrittenBytes()` returns a `ReadOnlySpan<byte>` of
the finished table. Further setters throw, so its bytes stay unchanged.
The span keeps the entire array alive, including spare capacity. `ToArray()`
returns an independent copy of the exact length.

## Writing for generated code

Every runtime's `TableWriter` shares the calls that write fields, in each
language's case: `startTable()` and `endTable()` around a nested table, a setter
of each type that takes the field's index, and `setVector()` and `setItemEnd()`
around a vector's items. Its `TableSizer`, which counts a table's length before
the writer is made, has an adder for each setter, such as `addString()` for
`setString()` and `addVector()` for `setVector()`, and its own `startTable()`
and `endTable()`. Python has no `TableSizer`: its writer appends each field as
it's set.

A nested table whose offset type isn't its parent's starts with the call
that takes the offset type, and never a layout, since such a table has no
header. Its end returns to the parent's offset type, and the sizer's end,
or Python's writer's, checks the table's length against its own offset
type. Rust's and C#'s sizers have no such start: there the table is sized
by a `TableSizer` of its own, of a headerless layout of its offset type,
whose length the parent's sizer adds with `add_table_bytes()` or
`AddTableBytes()`. A start and an end in the parent's sizer took 1.11 to
1.15 times as long to write 100 such tables in Rust, and up to 1.25 times
in C#.

| Runtime    | Start                                                | End                              |
| ---------- | ---------------------------------------------------- | -------------------------------- |
| TypeScript | `startTable(fields, offsetType)`                     | `endTableWithOffsetType(writer, parent)`, from `tafla/generated` |
| Python     | `start_table_with_offset_type(fields, offset_type)`  | `end_table_with_offset_type(parent)` |
| Java       | `startTable(fields, offsetType)`                     | `endTableWithOffsetType(parent)` |
| Rust       | `start_table_with_offset_type(fields, offset_type)`  | `end_table(parent)`              |
| Go         | `StartTableWithOffsetType(fields, offsetType)`       | `EndTable(parent)`               |
| C++        | `start_table(fields, offset_type)`                   | `end_table(parent)`              |
| Swift      | `startTable(fields:offsetType:)`                     | `endTable(_:)`                   |
| C#         | `StartTable(fields, offsetType)`                     | `EndTable(parent)`               |

Where the parent that a start returns is a number, in TypeScript, Python and
Java, the end has a name of its own, and each start is ended only by its
own end. Elsewhere one name ends both. In C++ and Swift the start with an
offset type returns a parent type of its own, which chooses the end by
overload: a parent that held the offset type for both starts cost the
tables of one offset type time, up to 3% of a generated C++ writer's
instructions.

A vector whose schema declares it `(aligned)` is written with the calls
below in place of `setVector()` and `setItemEnd()`, with the alignment of
its item table, which the generated code knows from the schema. The first
pads before the vector's count, so that the first item, which follows the
ends, starts at a multiple of the alignment from the table's start. The
second pads after an item for the next one, and writes the end past that
padding. It takes the vector's count, or holds it in the position that the
first returned, since the last item takes no padding.

The sizer has no call of its own for such a vector: it's sized with
`addVector(count)`, and then `addTable(alignment)` before each item, the
first included, each in its language's case. The sizer so pads the first
item after the count and the ends, and the writer before them, which is
the same number of bytes, since both make the first item's start a
multiple of the alignment. Each runtime documents the pairing on the call
that starts the vector. Python, which has no sizer, calls only the two:
its writer appends the padding, and its checks of lengths reject a table
that the padding makes too long. C++'s sizer has `add_item_padding()`
for the padding, since its `add_table()` counts a field of the root, for
the index that a root too long for its offset type is reported with, and
an item of a vector in the root isn't one.

| Runtime    | Start                                           | End of an item                                         | Sizer, before each item |
| ---------- | ----------------------------------------------- | ------------------------------------------------------ | ----------------------- |
| TypeScript | `setVectorAligned(writer, index, count, alignment)`, from `tafla/generated` | `setItemEndAligned(writer, vector, item, count, alignment)`, from `tafla/generated` | `addTable(alignment)` |
| Python     | `set_vector_aligned(index, count, alignment)`   | `set_item_end_aligned(vector, item, count, alignment)` |                         |
| Java       | `setVectorAligned(index, count, alignment)`     | `setItemEndAligned(vector, item, count, alignment)`    | `addTable(alignment)`   |
| Rust       | `set_vector_aligned(index, count, alignment)`   | `set_item_end_aligned(vector, item, alignment)`        | `add_table(alignment)`  |
| Go         | `SetVectorAligned(index, count, alignment)`     | `SetItemEndAligned(vector, item, count, alignment)`    | `AddTable(alignment)`   |
| C++        | `set_vector(index, count, alignment)`           | `set_item_end(vector, item, alignment)`                | `add_item_padding(alignment)` |
| Swift      | `setVector(_:count:alignment:)`                 | `setItemEnd(_:item:count:alignment:)`                  | `addTable(alignment:)`  |
| C#         | `SetVectorAligned(index, count, alignment)`     | `SetItemEndAligned(vector, item, count, alignment)`    | `AddTable(alignment)`   |

The calls keep `Aligned` in their names, and C++ and Swift overload
`set_vector()` and `setVector()`, whose alignment argument tells the two
apart. In TypeScript they're functions of `tafla/generated`, as
`endTableWithOffsetType()` is, so that a bundler leaves them out of code
that writes no aligned vector. An unaligned vector is written with
`setVector()` and `setItemEnd()` as before, in every runtime, and never
through the aligned calls.

Each runtime's writer has paths of its own for the code that tafla-gen
generates, such as Go's `ReserveFields()`, C#'s `SetEncodedStrings()` and
TypeScript's `reserveStringRun()`, which write a table's fields or strings in
bulk where that runtime measured them faster. Their documentation says that
they're for generated code and may change with the generator. They're part of no
runtime's stable API, and don't need to match.

## Accepted differences of spelling

These differ in name or shape without differing in meaning, and are left as they
are: the names of the bytes that a builder returns, such as `bytes()`,
`to_bytes()`, `Bytes()` and `ToArray()`; TypeScript's `addStringRun()` and C#'s
`AddEncodedStrings()`, which size the strings that generated code encoded once;
and the type of an item built in place, which is `TableItem` in TypeScript, the
builder itself in Python, `InPlaceTable` in Rust and `Item` in the others.
