# tafla for Swift

`Tafla` is tafla's runtime for Swift, a Swift package in this directory. It
writes and reads binary tables of scalars, strings, arrays, structs, nested
tables and vectors of tables and of strings in tafla's format, which the
TypeScript, Python, Java, Rust, Go and C++ runtimes write and read too.
`TableBuilder` writes a table at its exact size, copying arrays in bulk, and
`TableReader` reads fields back by offset, with arrays, structs and vector
items as views of the bytes. Every read checks that it stays within the bytes
it was given. `TableSizer` and `TableWriter` write the tables of the code
that tafla-gen generates from a schema. It depends only on Swift's standard
library, without Foundation.

It needs Swift 6.2 or later, and runs on macOS 12, iOS 15, tvOS 15, watchOS 9
and visionOS 1 or later, and on Linux. Each release is tagged `<version>`, and
[CHANGELOG.md](CHANGELOG.md) lists the changes that it brings. SwiftPM resolves
the package from the repository, whose root holds a manifest that declares
this directory's library alone, so a package depends on a release by the
repository's URL:

```swift
dependencies: [
    .package(url: "https://github.com/snovader/tafla.git", from: "0.1.0")
],
targets: [
    .target(name: "App", dependencies: [.product(name: "Tafla", package: "tafla")])
]
```

```swift
import Foundation
import Tafla

// A format's header, shared by its writer and its readers
let formatVersion: UInt32 = 1
let layout = TableLayout(sized: true, version: formatVersion)

var series = try TableBuilder(fields: 2)
try series.setUInt32Array([0, 86_400])
try series.setFloat32Array([21.75, 18.5])

var builder = try TableBuilder(fields: 3, layout: layout)
try builder.setFloat64(59.3293)
try builder.setString("Europe/Stockholm")
try builder.setTable(.builder(series))  // written straight into the table
let data = Data(try builder.bytes())

let reader = TableReader(data.bytes, layout: layout)  // a view of data's bytes
let version = try reader.version
guard version == formatVersion else {
    throw DecodeError.unsupportedVersion(version: version, supported: formatVersion)
}

let timeZone = try reader.string(at: reader.rootOffset(1))  // "Europe/Stockholm"
let table = try reader.rootOffset(2)
let values = try reader.float32Array(at: reader.fieldOffset(1, inTableAt: table))
values[1]  // 18.5, read in place
values.span  // a Span<Float> of the bytes, when they're aligned on a little-endian host
let copy = Array(values)  // [21.75, 18.5], which can outlive data
```

`Tests/TaflaTests/ExampleTests.swift` runs this example. Records at fixed
offsets without a header or offsets, such as stream frames, are better read
with `RawSpan.unsafeLoadUnaligned(fromByteOffset:as:)`.

## Format

All values are little-endian. A table is its header, one offset per field and
then the fields in the order they were set:

- The header holds the table's byte length when the layout is `sized`, and
  then the layout's `version` when it has one.
- Header slots, offsets, counts and vector item ends are all of the layout's
  offset type, `.uint8`, `.uint16` or `.uint32`, whose offset size is 1, 2 or
  4 bytes. It limits the table to 255 bytes, 64 KiB or 4 GiB.
  `TableLayout.default` has no header and `uint32` offsets.
- Offsets count from the table's start. A table nested with `setTable()` has no
  header, and its offsets count from its own start. It can have an offset
  type of its own, which its own offsets, counts and vector item ends are
  of, and which limits its length. Its offset in its parent, or the end of a
  vector's item, is of the parent's offset type. A reader of the parent's
  bytes in the nested table's layout reads it from its position, up to its
  parent's end.
- A struct is its scalars, one after another without padding, which
  `setStruct()` writes from their bytes and `struct(at:size:)` returns.
- Arrays, strings and arrays of structs start with their count. Arrays are
  padded so that their elements are aligned to their size from the table's
  start, and arrays of structs to the size of their largest scalar.
  `setTable()` aligns a nested table to the largest alignment of its arrays
  when given its builder, and to 4 bytes by default when given bytes.
- An array of bools is a `uint8` array, which `setBoolArray()` writes as 1
  for true and 0 for false, and whose bytes are true where they aren't 0.
- A `float16` is an IEEE 754 binary16, 2 bytes, and an array of them is
  aligned to 2. `setFloat16()` and `setFloat16Array()` take `Float`s, which
  they round to float16s, and `float16(at:)` widens one to a `Float`.
- A vector starts with its item count, then the end of each item, counted from
  the vector's start, and then the items, so `Vector.item(at:)` finds any item
  from two ends without reading the others. An item without a header and with
  its parent's offset type is read in place, from the bytes that
  `Vector.itemInPlace(at:)` returns, which run on to the end of its parent's.
  A headerless item with an offset type of its own is read from
  `Vector.item(at:offsetType:)`, which returns those bytes when the type is
  the vector's, and otherwise `item(at:)`'s, which end where the item does.
- A vector's items follow one another without padding, unless it's aligned:
  `setVector(_:alignment:)` starts each item at a multiple of the alignment,
  1, 2, 4 or 8 bytes, from the start of the table that holds the vector, so
  that the items' arrays are aligned where that table is. Zeroed padding
  before the vector's count aligns the first item, and padding after each
  item but the last, which the item's end includes, aligns the next. An
  empty vector has none. The padding counts towards the length of the table
  that holds the vector, rather than the item's, and a table with an aligned
  vector is aligned to at least the vector's alignment in turn.
- A vector of strings is a vector whose items are the strings' UTF-8, one
  after another, without a count or padding of their own, so
  `StringVector`'s subscript finds any string from two ends without reading
  the others. Each string must be valid UTF-8 on its own.

The runtime writes the same bytes as the other runtimes for the same fields,
and reads their tables: `ConformanceTests.swift` reads and rebuilds the
repository's conformance suite, which covers the whole format.

## Views of the bytes

`TableReader` reads a `RawSpan`, the standard library's view of bytes that
something else owns, such as an array or `Data`, and it's nonescapable, as a
`RawSpan` is: its lifetime depends on the bytes', so the compiler keeps it
from outliving them, and from being stored where it could. The views that it
returns depend on the same bytes, so they can't outlive them either:

- **Arrays are read in place.** The array getters return an `ArrayView<T>`,
  which reads elements from the bytes at any alignment and in any host byte
  order, by index. Its `span` returns them as a `Span<T>` when the host is
  little-endian and the elements are aligned to their type in memory, and
  `nil` otherwise; bytes, and empty arrays, are always in place.
  `TableBuilder` aligns arrays from the table's start, so they're aligned in
  memory when the table is. `Array(view)` copies the elements into an array
  of their own, in one copy where the host is little-endian.
- **Structs and vector items are bytes.** `struct(at:size:)`,
  `structArray(at:size:)`, `Vector.item(at:)` and `Vector.itemInPlace(at:)`
  return a `RawSpan` of the bytes, from which a `TableReader` reads a vector
  item.
- **Strings are copied.** `string(at:)` validates the UTF-8 and returns a
  `String` of its own, since a `String` owns its bytes.
  `stringVector(at:)` returns a `StringVector`, a view of a vector of
  strings, whose subscript copies one string, and `Array(_:)` every string
  into an array of their own.
- **float16s are their bits.** `float16Array(at:)` returns an
  `ArrayView<Float16Bits>` in place, whose elements `Float(_:)` widens, since
  Swift's `Float16` isn't available on macOS on x86_64. Where it is, a
  `Float16Bits` and a `Float16` convert by their `bitPattern`.
- **Bools are copied.** `boolArray(at:)` reads an array of bools into a
  `[Bool]` of its own, true where a byte isn't 0, since a byte other than 0
  and 1 isn't a `Bool`. `uint8Array(at:)` reads its bytes in place, as the
  getter of a generated array of bools does.
- **The bytes come from their owner.** `Data.bytes` and `ArraySlice.span.bytes`
  are a `RawSpan` on every system that the package runs on, and
  `Array.span.bytes` from macOS 26 and iOS 26 on, and on Linux, so
  `let all = bytes[...]` and then `TableReader(all.span.bytes)` reads an
  array on older systems. Bytes in memory that something else manages are
  read through `RawSpan(_unsafeBytes:)`, within the scope where they stay
  valid.

A function that reads a table, such as an item of a vector, takes the
table's bytes and makes its `TableReader` where it reads, of the table's
layout, as the views that tafla-gen generates do: `TableReader(item)` for the
default layout, and a layout of its parent's offset type and no header for an
item read in place. There the layout is a constant, and the compiler reads
each offset at its width. A reader passed to a function that isn't inlined
holds a layout that each read checks the offset type of, which is slower.

The views are nonescapable types of the package's own, which Swift 6.2 to 6.4
declare with the experimental feature `Lifetimes` and the attribute
`@_lifetime`. The package enables the feature for its own target only: code
that uses the views needs nothing, and SwiftPM builds the package as a
dependency, as it does Apple's `swift-binary-parsing`, which needs the same
feature. Views are nonescapable, rather than structs of unsafe pointers, so
that the compiler, rather than the caller, keeps them within the bytes'
lifetime, without retaining the bytes as an array would, and without copying
`Data` into storage of the runtime's own. `RawSpan` and `Span` are part of
the standard library from Swift 6.2 on, and back-deployed to every system
above.

## Builders

`TableBuilder` is a value. A setter of an array, a string, a vector of
strings or a struct's bytes keeps the array or string, and `setTable()` and
`setVector()` keep the nested builder or the bytes, until `bytes()` writes
the table. Swift shares them rather than copies them until either side
changes, so changing a value, or a nested builder, after it's set changes
neither the builder nor its table. A table's length is counted when each
field is set.

A builder nested with `setTable(.builder(_:))` or `setVector()` is written
straight into its parent, in its own layout, so the outermost table allocates
and writes all the bytes once. `bytes()` allocates an array of the table's
exact length and writes every byte of it once.

A builder records up to four fields within itself, and a builder nested with
`setTable(.builder(_:))` records its fields among its parent's, so a small
table, nested or not, allocates nothing until it's written. A table of more
fields keeps them in an array, which a parent shares rather than copies.

## Recording nested tables in place

`setTable(fields:_:)` records a nested table straight among its parent's
fields, rather than from a builder of its own that its parent then copies,
and `setVector(count:fields:_:)` records each item of a vector so. The closure
sets the table's fields, in order, on the `TableBuilder.Item` that it's given,
whose setters are the builder's, and can record the tables nested in it in
place too. The bytes are those that nesting builders of the same fields
writes, so the example's table can be written so:

```swift
var builder = try TableBuilder(fields: 3, layout: layout)
try builder.setFloat64(59.3293)
try builder.setString("Europe/Stockholm")
try builder.setTable(fields: 2) { series throws(BuildError) in
    try series.setUInt32Array([0, 86_400])
    try series.setFloat32Array([21.75, 18.5])
}
```

The closure throws a `BuildError`, as the item's setters do, and says so,
since Swift infers that a closure that throws throws `any Error`. A vector's
closure is given each item's index:

```swift
let readings: [(time: UInt32, value: Float)] = [(0, 21.75), (86_400, 18.5)]

var list = try TableBuilder(fields: 1)
try list.setVector(count: readings.count, fields: 2) { index, item throws(BuildError) in
    try item.setUInt32(readings[index].time)
    try item.setFloat32(readings[index].value)
}
```

The item counts the table's own fields and length, as a builder of it would,
so its setters throw as that builder's would. A table recorded in place has no
header and its parent's offset type, and is padded as `setTable(_:alignment:)`
pads a builder, to the largest alignment of its arrays and nested tables. The
items of a vector recorded in place aren't padded: an aligned vector takes
builders or bytes, with `setVector(_:alignment:)`, which an item has too. An
item can't be copied, so it can't outlive its
closure, and Swift's exclusive access to the builder keeps the closure from
using the builder itself. Whatever the closure throws is passed on, and the
builder is left as it was, as it is when the errors below are thrown.

## Absent fields

`setAbsent()` sets the next field as absent, on a builder or an item: its
offset is 0, and it takes no bytes, as `SPEC.md`'s absent fields describe.
`TableWriter.setAbsent(_:)` writes field `index` so, for which the sizer
adds nothing. A reader finds an absent field by comparing its offset with 0,
or one from `fieldOffset(_:inTableAt:)` with the nested table's position,
before it reads the field, so only a format whose readers make that check for
the field can leave it out, as the code generated from a schema's optional
fields does:

```swift
var builder = try TableBuilder(fields: 2)
try builder.setFloat64(59.3293)
try builder.setAbsent()  // the time zone, left out
let data = Data(try builder.bytes())

let reader = TableReader(data.bytes)
let field = try reader.rootOffset(1)  // 0
let timeZone = try field == 0 ? nil : reader.string(at: field)  // nil
```

## Errors and preconditions

Each API throws its own error, with typed throws, so a caller catches a
`DecodeError` or a `BuildError` without casting, and no error is boxed:

- **Every getter throws a `DecodeError` when the bytes can't be read.** Every
  read checks its range against the bytes the `TableReader` was given, and
  throws `outOfRange` if it would leave them, with the read's position and
  length and the bytes available. Strings must be valid UTF-8, or they throw
  `invalidUTF8`, and so must each string of a vector of strings, on its own.
  A vector item, or a string of a vector of strings, that ends before the one
  before it throws `itemEndsBeforeStart`. No bytes make a read trap,
  overflow, or allocate more than they hold.
- `TableReader` doesn't compare versions. A reader throws
  `DecodeError.unsupportedVersion` when `version` isn't one it reads, as the
  example does, so that every decoding failure is a `DecodeError`, and one
  that reads a range of versions throws `versionOutsideRange`, as the code
  generated from a message with a `since` attribute does.
- On a 32-bit host, such as watchOS's arm64_32, an offset or length past the
  largest `Int`, 2 GiB, throws `outOfRange` before it's read, since no bytes
  reach it.
- **`TableBuilder` throws a `BuildError`, whatever the values, when it can't
  write a table, and leaves the builder as it was.** A setter throws
  `tooManyFields` for a field beyond the number the table was created with,
  and `tooLong` for one that would make the table too long for its offset
  type, or for an `Int`, and `setStructArray()` throws `notWholeStructs` for
  bytes that aren't a whole number of structs. `bytes()`, and nesting a
  builder, throw `incomplete` while fields are left to set, as recording a
  table in place does when its closure leaves them unset. A version that
  doesn't fit, or a header too long for its offset type, fails the
  initializer, as a table recorded in place whose offsets alone are too long
  fails its setter. A vector recorded in place whose count and the ends of
  its items alone make its table too long throws `tooLong` before any item
  is recorded.

A precondition stops the program only for a mistake of the code that calls the
runtime, which no bytes can cause, as `Array` stops it for an index out of
range: an index past an `ArrayView`'s, a `Vector`'s or a `StringVector`'s
count, or negative; a negative field index or struct size; `version` of a
layout without one; and a negative number of fields, or of a vector's items
recorded in place.

## Writing without a builder

`TableSizer` and `TableWriter` write a table whose fields are known before
it's written, as the code that tafla-gen generates writes its tables. The
sizer counts the table's length from its fields, each added with its type's
method, which takes what decides its length: nothing for a scalar, the count
of an array, the string itself, or the strings of a vector of strings.
`bytes(_:)` then allocates bytes of that length, and gives its writer to a
closure that sets the same fields, in the same order, each by its index,
without recording them first as `TableBuilder` does:

```swift
var sizer = try TableSizer(fields: 2)
sizer.addFloat64()
sizer.addString("Europe/Stockholm")

let bytes = try sizer.bytes { writer in
    writer.setFloat64(0, 59.3293)
    writer.setString(1, "Europe/Stockholm")
}
```

A nested table's fields follow its `addTable(alignment:)` and
`setTable(_:alignment:)`, between `startTable(fields:)` and `endTable(_:)`,
and so do each vector item's, after the vector's `addVector(count:)` and
`setVector(_:count:)`, followed by the writer's `setItemEnd(_:item:)`.
For a vector of tables of fixed size, `addVector(count:tableSize:)` counts
the entire vector in one call, including all its tables.

An aligned vector is started with `setVector(_:count:alignment:)`, which
pads before the count, and each of its items is followed by
`setItemEnd(_:item:count:alignment:)`, which pads before the next item, with
the same count and alignment. The sizer has no call of its own for it: it
adds the vector with `addVector(count:)`, and then `addTable(alignment:)`
with the vector's alignment before each item's fields, the first too. That
pads after the ends where the writer pads before the count, by the same
number of bytes.

```swift
var sizer = try TableSizer(fields: 1)
sizer.addVector(count: series.count)
for values in series {
    sizer.addTable(alignment: .eight)
    let parent = sizer.startTable(fields: 1)
    sizer.addFloat64Array(count: values.count)
    sizer.endTable(parent)
}

let bytes = try sizer.bytes { writer in
    let vector = writer.setVector(0, count: series.count, alignment: .eight)
    for (index, values) in series.enumerated() {
        let parent = writer.startTable(fields: 1)
        writer.setFloat64Array(0, values)
        writer.endTable(parent)
        writer.setItemEnd(vector, item: index, count: series.count, alignment: .eight)
    }
}
```

A nested table or vector item has its parent's offset type, unless the sizer
and the writer both start it with `startTable(fields:offsetType:)`, which
gives it an offset type of its own until the `endTable(_:)` that takes what
the call returned. The sizer then checks its length against that type too:
`byteLength` and `bytes(_:)` throw `BuildError.tooLong` for a nested table
longer than the 255 bytes, 64 KiB or 4 GiB that its own offset type
addresses, naming its last field, its length and its offset type.

A struct's scalars follow its `setStruct(_:)`, and an array's structs its
`setStructArray(_:count:alignment:)`. `writeStruct(size:)` reserves a
struct's bytes, zeroed, after a check of the table's length, and its `StructWriter`
stores each scalar at its offset in them, so that the generated code writes
its structs without collecting their bytes first, and checks each struct's
length once rather than each scalar's. An absent field isn't added to the sizer, and
the writer's `setAbsent(_:)` writes its offset, 0. The writer writes into the
bytes that `bytes(_:)` returns, rather than into bytes of its own that it
copies, so it lives only while the closure runs, and can't be copied.

`writeArrayTable(fixed:arrays:)` reserves a whole nested table that ends in
arrays of numbers, after one check of the message's length. The generated
code uses it where the schema fixes the padding before each array: where no
array has larger elements than the one before it, and only scalars, structs
and tables of fixed size precede them. The `ArrayTableWriter` that it returns
holds the bytes before the arrays as a `StructWriter`, `fixed`, for the
table's offsets and those fields. `storeArray(_:padding:offsetAt:offsets:)`
then stores each array where the one before it ends, with its padding, count
and offset. The sizer adds such a table with `addStruct(size:)`: its length
while its arrays are empty, and then the elements of each array.

The offsets and counts are `uint32`s unless `offsets` names the integer of
the table's own offset type, `UInt8.self` or `UInt16.self`, and the caller
stores the offsets of the fields before the arrays as it. A table of its
parent's offset type is no longer than its parent, whose length the sizer
checks. For one of another offset type, the sizer adds the same lengths
between `startTable(fields:offsetType:)`, which adds the table's offsets, and
`endTable(_:)`, which checks its length against its own type:

```swift
let parent = sizer.startTable(fields: 2, offsetType: .uint8)
sizer.addStruct(size: 5)  // a uint32 and the array's count, after 2 offsets
sizer.addStruct(size: keys.count)
sizer.endTable(parent)

var table = writer.writeArrayTable(fixed: 6, arrays: 1 + keys.count)
table.fixed.store(UInt8(2), at: 0)
table.fixed.store(base, at: 2)
table.storeArray(keys, offsetAt: 1, offsets: UInt8.self)
```

Outside a table, `StructWriter.bytes(of:size:_:)` reserves the bytes for a
collection of structs in one array. Counting the items can take a separate
pass for collections without random access. The closure takes each item
and a `StructWriter` for just that item's bytes. Unwritten bytes are zero.
Generated structs use a single item for `serialize()` and an array for
`serializeArray(_:)`. Both have a constant-time count.

`TableWriter` is the target of the generated code, whose calls follow from
the schema, so it doesn't check them again. Its contract, which the other
runtimes share:

- Fields are set in index order, each once, as the sizer added them, and each
  vector item is followed by its `setItemEnd(_:item:)`. A field index past its
  table's fields, or an item past its vector's count, writes an offset or item
  end over another slot or field, so the table's bytes are undefined.
- Every write still stays within the table's bytes: one past them, such as of
  a longer string than the one sized, is a programming error, which stops the
  program, as a negative index, count or size does.
- Fields that fall short of the table make `bytes(_:)` throw
  `BuildError.notAsSized`. The sizer throws the `BuildError` that
  `TableBuilder` would have, from `byteLength` and `bytes(_:)`, for a table
  too long for its offset type and an array of 0-byte structs, and its
  initializer throws as the builder's does. Since it checks the length once,
  with every field added, `tooLong` names the root's last field and the
  length of all its fields, where the builder names the field that made the
  table too long and the length after it.

## Generated code

tafla-gen, tafla's schema compiler, generates Swift from a schema with its
`swift` target, which
[rust/gen/README.md](https://github.com/snovader/tafla/blob/main/rust/gen/README.md)
describes. Its messages and tables are nonescapable views of their bytes,
whose lifetimes it declares with `@_lifetime`, so the target that holds the
generated code enables the experimental feature `Lifetimes`, as this package
enables it for its own targets. Code that only uses the views, such as a
target that imports the generated module, needs nothing:

```swift
.target(
    name: "Schemas",
    dependencies: [.product(name: "Tafla", package: "tafla")],
    swiftSettings: [.enableExperimentalFeature("Lifetimes")]
)
```

A schema's types are declared at the top level of their module, so schemas
that declare the same names generate code for a module each.

A field that may be missing, an optional field, `name: string?`, or one that
a later version or revision added, `label: string (since: 2)`, reads as `nil`
from a table that doesn't hold it: its getter returns an optional, a view of
the bytes too, which keeps the view's lifetime. Swift's `Optional.map` takes
only an escapable value, so a caller unwraps a view with `if let`. A scalar
that may be missing reads as its default instead, and `has<Field>` tells
whether the table holds it. A message with a `since` attribute reads the
versions from its `firstVersion` to its `formatVersion`, and throws
`DecodeError.versionOutsideRange` for others. Its fields' struct has an
optional property for an optional field, `nil` by default, which leaves the
field out. With the code generated from the tests' schema of such fields,
`schemas/presence.tafla`:

```swift
let bytes = try RecordFields(id: 7, label: "a").serialize()  // every optional field left out

let all = bytes[...]
let record = try Record(all.span.bytes)  // reads versions 1 and 2
if let values = try record.values {  // nil, left out
    print(Array(values))
}
let flag = try record.flag  // true, the schema's default
let hasFlag = try record.hasFlag  // false
```

## App size

A release build for Apple's platforms leaves out what an app doesn't use of
the runtime, such as `TableBuilder` where only tafla-gen's code writes tables.
Swift otherwise marks every public symbol of a package to be kept, so the
package's manifest passes the compiler `-internalize-at-link`, which leaves
the marks out and changes none of the runtime's instructions. With Swift 6.4,
that about halved what the runtime adds to an app that only uses tafla-gen's
code, and took a quarter off what it adds to one that uses `TableBuilder`;
`CHANGELOG.md` has the figures.

An app needs no setting for the runtime. SwiftPM accepts unsafe flags from
a dependency of tools version 6.2 or later. A later compiler may drop this
frontend flag, so the manifest passes it to Swift 6.2 to 6.4 only. With a
later version, the package builds without it until a release raises the
limit. Projects of Xcode 26.0.1 to 26.6 and 27.3 that depend on the package
by version were checked to build with it.

The setting applies to `Tafla` alone. An app that links its own `Schemas`
target statically can also let the linker drop unused serializers. In the
example under [Generated code](#generated-code), set `swiftSettings` to
`schemaSettings` as in [`AppSize/Package.swift`](AppSize/Package.swift).
This keeps `Lifetimes` and passes `-Xfrontend -internalize-at-link` only for
release builds on Apple's platforms with the same compiler versions as the
runtime. Use it only when the linker sees all callers. Leave it off a
framework that exports the generated types to other binaries or an app
that looks up their symbols by name at run time.

With Swift 6.4.4 on macOS arm64, this reduced the linked code and data from
156 KB to 140 KB in an app that wrote and read five of the eight workloads
in `benchmarks/schemas/workloads.tafla`.
[`AppSize/check.sh`](AppSize/check.sh) builds and runs a reader on macOS and
checks that the linker left out both `TableBuilder`'s methods and the
generated serializers.

## Conversions

Each setter takes its field's own Swift type, such as `UInt8` for a `uint8`,
`Float` for a `float32` and `Double` for a `float64`, so the caller converts a
value to it, as Swift converts. A `float16`'s setters take a `Float`, which
they round as every runtime does:

| Value                                  | Converted                                                                                                |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| An integer outside its field's range   | `UInt8(300)` stops the program, `UInt8(clamping:)` clamps and `UInt8(truncatingIfNeeded:)` keeps the low bits |
| A fraction or NaN for an integer field | `Int32(1.5)` truncates toward zero, and stops the program for NaN and values out of range, which `Int32(exactly:)` returns as `nil` |
| A `Double` too large for a `Float`     | `Float(_:)` makes it infinity of its sign, and rounds other values to the nearest `Float`                |
| Floats                                 | Written as their bits, so NaNs keep their payloads and signs, and -0 its sign                            |
| A `Float` for a `float16`              | Rounded to the nearest float16, ties to even: from 65,520 to infinity of its sign, and below 2^-14 to subnormals and zeros of its sign. `Float16Bits(_:)` rounds the same. |
| NaN for a `float16`                    | The quiet NaN `0x7e00`, or `0xfe00` for a NaN whose sign bit is set, whatever its payload. `Float16Bits`, which `setArray(_:)` and `setScalar(_:)` take, are written as their bits. |
| A string                               | Written as its UTF-8, which a `String` always holds valid                                                |

## Byte orders and word sizes

On a little-endian host, arrays are read in place and copied in bulk. On a
big-endian one, every array is read and written element by element, byte
swapped, and `ArrayView.span` is `nil` for elements of more than one byte. The
compilation condition `TAFLA_PORTABLE` takes the big-endian path on any host,
and converts float16s without Swift's `Float16`, as on macOS on x86_64,
which `swift test -Xswiftc -DTAFLA_PORTABLE` tests. No big-endian host runs
Swift in CI. On a 32-bit host, offsets and lengths that an `Int` can't hold
throw `outOfRange`, as above; no 32-bit host runs the tests either.

## Development

The package's tests depend on
[PropertyBased](https://github.com/x-sheep/swift-property-based), which runs
the property tests in Swift Testing, and Foundation, which reads the
conformance suite; the library depends on neither. Run the commands below from
this directory:

```sh
swift build
swift test
swift test -c release -Xswiftc -enable-testing
swift test --scratch-path .build/portable -Xswiftc -DTAFLA_PORTABLE
ASAN_OPTIONS=detect_leaks=0 swift test --scratch-path .build/asan --sanitize=address
swift build --scratch-path .build/watchos --target Tafla --triple arm64_32-apple-watchos9.0 --sdk "$(xcrun --sdk watchos --show-sdk-path)"
swift format lint --strict --recursive Package.swift Sources Tests Fuzz/Package.swift Fuzz/Sources AppSize/Package.swift AppSize/Sources
swift format lint --strict --configuration .swift-format ../Package.swift
AppSize/check.sh
```

`swift format --in-place --recursive Package.swift Sources Tests Fuzz/Package.swift Fuzz/Sources AppSize/Package.swift AppSize/Sources`
formats the code as `.swift-format` configures it. LeakSanitizer, which
AddressSanitizer runs on Linux, reports the conformance suite that the tests
keep in a static, whose arrays Swift refers to from enum payloads, so
`detect_leaks=0` turns it off, as it's off on macOS. On macOS, `swift build`
for watchOS's `arm64_32` compiles the paths for hosts whose `Int` is 32 bits,
without running them.
The tests are:

- `ConformanceTests.swift`: reads and rebuilds the conformance suite, at every
  byte offset from an aligned address.
- `RoundTripTests.swift`, `FormatTests.swift`, `DecodeErrorTests.swift` and
  `TableBuilderTests.swift`: properties of tables built from the conformance
  suite's descriptions, which `Tables/` parses, generates, builds and reads,
  as Go's `tests/internal/tables` does, and examples of the errors and of every
  boundary: signed zero, NaN, integer limits, empty arrays, the limits of each
  offset type, strings outside the Basic Multilingual Plane and unaligned
  bytes.
- `NestingDepthTests.swift`: builders write nested builders at any depth
  on a thread of 512 KiB, the bytes that nesting each table's bytes writes,
  record tables in place `TableBuilder.maxDepth` deep, with builders nested
  in the innermost, and reject one more with `BuildError.tooDeep` before its
  closure runs, in exit tests, so that a stack that overflows fails the test
  rather than the run.
- `TableWriterTests.swift`: `TableSizer` and `TableWriter` write the tables
  that `TableBuilder` writes from the same descriptions, whose nested tables
  `Tables/Write.swift` writes in place, each in its own offset type, and fail
  as it fails, with examples of the writer's own errors and of what stops the
  program.
- `NestedOffsetTypeTests.swift`: tables whose nested tables and vector items
  have other offset types than their parents', two deep, are written alike by
  `TableBuilder` and by `TableSizer` and `TableWriter`, and read back; a
  vector's item of another offset type reads the same values or decode error
  whatever follows it, with its own bytes overwritten; a nested table is
  limited to what its own offset type addresses, and to what its parent's
  does, which the sizer checks where the table ends, also past 4 GiB of
  `uint32` offsets; and a chain of forty tables of mixed offset types is
  written and read.
- `AlignedVectorTests.swift`: aligned vectors, of items with offset types of
  their own, are written alike by `TableBuilder` and by `TableSizer` and
  `TableWriter`, and read back; every item starts at a multiple of the
  alignment, and the last has no padding after it; an alignment of 1 writes
  the bytes of a vector that isn't aligned; with examples of alignments of
  2, 4 and 8, of an empty vector, of a table recorded in place that holds
  one, of a table that the padding alone makes too long for `uint8` and
  `uint16` offsets, and of an item at its own offset type's limit, which
  isn't charged for the padding after it. `FormatTests.swift` checks the
  same of the vectors of any description, which draw an alignment or none.
- `StringVectorTests.swift`: reading every string of a vector of strings
  reads what reading each from its ends reads, and fails where the first
  string that fails does, in overwritten and arbitrary bytes, with examples
  of each decode error, of an end that splits a character and of a string
  that starts within the ends.
- `UTF8Tests.swift`: the decoders of strings, each of those that a reader
  chooses among, as a `UTF8Span` where the standard library has one, with
  `String(validating:as:)` where it has no `UTF8Span`, and through a
  validator of its own on Apple's systems before 2024, whose standard
  library can't validate UTF-8, against the standard library's
  `String(validating:as:)`.
- `FieldPresenceTests.swift`: tables of the same descriptions with fields
  left out at every depth, which read back, write the offset 0 for each
  absent field, and are written by `TableSizer` and `TableWriter` as by
  `TableBuilder`; the fields after a table's own, which a reader of a later
  revision finds missing; and the same tables corrupted, which read as
  values or decode errors within their bytes. `ConformanceTests.swift` reads
  and rebuilds the cases of `conformance/presence` too.
- `ExampleTests.swift`: the examples above.
- `Generated/`: the code that tafla-gen generates from the example schemas in
  `schemas/` at the root of the repository, among them the schema of optional
  fields and versions, `presence.tafla`, which lies in
  `Tests/Generated`, a module of each that `Package.swift` declares. It
  writes the tables that `TableBuilder` writes from the same fields, or fails
  as it fails, reads back what it writes at any byte offset, rejects the
  versions that it doesn't read, and reads corrupted and arbitrary bytes as
  values or decode errors, through its getters and views.
  `InliningTests.swift` also compiles and runs the code of
  `Tests/inlining.tafla`, where an inlined table writes a vector of
  fixed-size tables. `ArrayTailsTests.swift` runs that of
  `Tests/array_tails.tafla`, whose nested tables end in arrays: with every
  combination of empty and short arrays, and at the length that the offset
  type's limit rejects, and tables of `uint8` and `uint16` offsets, in tables
  of the same offset type and of others, up to the 255 and 65,535 bytes that
  theirs or their message's addresses and a byte past them.
  `LayoutsTests.swift` writes and reads pages of `uint8`
  offsets in batches of `uint16` offsets, whose vector is aligned, as the
  conformance suite's aligned pages, and of `uint8` offsets, whose vector
  isn't, up to each's limit and 16 deep, and a vector's item of another
  offset type, whose bytes are overwritten, reads the same whatever follows
  it.
  `PresenceTests.swift` reads absent fields as `nil` or their defaults, and a
  table of an earlier version or revision with the fields that later ones
  added missing. `ShapesCasesTests.swift` writes the tables of
  `conformance/generated` byte for byte, and reads their values back, as the
  code generated in every language does. The modules are the generator's
  golden files: rewrite them with the generator rather than by hand, with
  `TAFLA_GEN_UPDATE=1 cargo test -p tafla-gen` from `rust/`.

The property tests run 256 cases each, as proptest does in Rust's. A failing
table shrinks by losing fields and vector items, and the failure gives the
seed that `.fixedSeed()` on the test reproduces. Tables are generated by a
seeded generator of the test target's own, `Draw`, since a table's description
is recursive, so other values than tables don't shrink.

CI runs the checks on macOS, and on Linux with Swift 6.2 and the latest
release. With Docker, the Linux checks run from the repository's root, where
the tests find the conformance suite:

```sh
docker run --rm -v "$PWD":/tafla -w /tafla/swift swift:6.2-noble swift test --scratch-path /tmp/build
```

### Fuzzing

`Fuzz/` holds libFuzzer's targets, which mirror Rust's and Go's, in a
package of their own, so that the runtime's package neither builds nor vends
them. A trap, a report of AddressSanitizer's, or a read that disagrees with
`SPEC.md` is a finding:

- `FuzzTableReader` reads arbitrary bytes with every getter of `TableReader`,
  at every position and past the end, in every offset type and header, and
  reads every array, struct array, vector and vector of strings there. Each
  read must return the bytes that lie where the format puts them, exactly
  when they lie within the input, and the decode error otherwise.
- `FuzzConformance` mutates the conformance suite's tables and reads them as
  every valid case's description, as the conformance test reads them. Its
  `Build.swift`, `Cases.swift`, `Description.swift`, `Read.swift` and
  `Rejections.swift` are links to the test target's in
  `Tests/TaflaTests/Tables/`.

They build only with Linux's toolchain, since Xcode's has no libFuzzer, so
on macOS they run in Docker, from the repository's root. Swift's backtracer
is off, since it held a crash for minutes rather than let libFuzzer report
it, and so is LeakSanitizer, as in the tests:

```sh
docker run --rm -it -v "$PWD":/tafla -w /tafla/swift/Fuzz \
    -e ASAN_OPTIONS=detect_leaks=0 -e SWIFT_BACKTRACE=enable=no swift:6.4-noble bash
swift build -c release --sanitize=fuzzer --sanitize=address
mkdir -p .build/corpus/FuzzTableReader .build/artifacts
.build/release/FuzzTableReader .build/corpus/FuzzTableReader ../../conformance/valid \
    ../../conformance/equivalent ../../conformance/invalid -max_total_time=300 -artifact_prefix=.build/artifacts/
```

Stop it with Ctrl-C or `-max_total_time`. libFuzzer writes an input that
fails to `.build/artifacts/`, and the target reads the files that it's given
instead of fuzzing, which reproduces a finding:

```sh
.build/release/FuzzTableReader .build/artifacts/crash-<sha1>
```

A finding becomes a regression test in `DecodeErrorTests.swift`. CI runs
each target for a minute on every change, and the weekly Fuzz workflow for
five minutes, from the corpus that its earlier runs grew.

### Benchmarks

`benchmarks/` compares the runtime with FlatBuffers, swift-protobuf and a
MessagePack library on the workloads that every language's comparison runs,
in a package of its own, so that the runtime's package depends on none of
them. [benchmarks/README.md](benchmarks/README.md) describes the method and
the results.
