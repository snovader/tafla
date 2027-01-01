# tafla conformance suite

Golden tables written by TypeScript tafla, the reference implementation. Every
implementation of tafla reads each table back, compares its values with the
table's description in `cases.json`, and rebuilds it with its own
`TableBuilder`, byte for byte. Corrupted and truncated tables must fail with a
decode error, and tables that differ from a valid one only in bytes that
readers accept, such as a bool's, must read its values. Reads of bytes that
aren't a table's give the value or error of each getter at the limits of its
bytes, and rejections the tables that builders can't write, with the largest
neighbour that they can. That makes "one format, several implementations" a
checked claim.

| Implementation | Test                                                                         |
| -------------- | ---------------------------------------------------------------------------- |
| TypeScript     | `typescript/core/test/conformance/conformance.test.ts`                       |
| Python         | `python/core/tests/test_conformance.py`                                      |
| Java           | `java/core/src/test/java/io/github/snovader/tafla/test/ConformanceTest.java` |
| Rust           | `rust/core/tests/conformance.rs`                                             |
| Go             | `go/tests/conformance_test.go`                                               |
| C++            | `cpp/tests/conformance_test.cpp`                                             |
| Swift          | `swift/Tests/TaflaTests/ConformanceTests.swift`                              |
| C#             | `csharp/tests/Tafla.Tests/ConformanceTests.cs`                               |

Each language's CI runs its test when this directory changes.

## Files

- `cases.json`: the description of every case, described below
- `valid/<name>.bin`: the table of each valid case
- `equivalent/<name>.bin`: the changed table of each equivalent case
- `invalid/<name>.bin`: the corrupted table of each invalid case
- `presence/`: the cases of absent fields and of tables read by a later
  revision of their format, described below, which every implementation
  reads too
- `generated/`: the tables that the code generated from the example schema
  `schemas/shapes.tafla` writes in every language, which
  [`generated/README.md`](generated/README.md) describes

The TypeScript runtime's `test/conformance` writes them:

- `cases.ts`: the cases
- `tables.ts`: builds tables from descriptions and reads them back
- `files.ts` and `generate.ts`: write `cases.json` and the tables

To change a case or add one, edit `cases.ts` and regenerate the files from
`typescript/`:

```sh
yarn conformance:generate
```

`conformance.test.ts` fails when the checked-in files no longer match what the
generator writes. Run the other implementations' tests after regenerating.
A change to the bytes of an existing case is a change to the format, which
every implementation has to follow.

## Descriptions

`cases.json` holds
`{ "valid": [...], "equivalent": [...], "invalid": [...], "conversions": [...], "reads": [...], "rejections": [...] }`,
and is ASCII: every
other character in a string is a `\u` escape, with characters outside the
Basic Multilingual Plane as surrogate pairs, which JSON parsers combine.

### Valid cases

```json
{
    "name": "vector-item-layouts",
    "description": "A vector of a table read in place and then tables of other layouts, ...",
    "file": "valid/vector-item-layouts.bin",
    "table": {
        "layout": { "sized": false, "versioned": false, "offsetType": "uint32" },
        "fields": [
            {
                "type": "vector",
                "items": [
                    {
                        "from": "builder",
                        "table": {
                            "layout": { "sized": false, "versioned": false, "offsetType": "uint32" },
                            "fields": [{ "type": "uint8", "value": 1 }]
                        }
                    },
                    ...
                ]
            }
        ]
    }
}
```

`file` is relative to `cases.json`. A table has:

- `layout`: `sized`, `versioned` and `offsetType`, the offset type: `uint8`,
  `uint16` or `uint32`, as `SPEC.md` defines it. A `TableLayout` takes these.
  Every layout is written out in full.
- `version`: the version in the header, present only when `versioned`.
- `fields`: in the order that they're set, which is the order of their
  offsets in the header.

Each field has a `type`:

| `type`                                                | Holds                                                                  | Set with                       |
| ----------------------------------------------------- | ---------------------------------------------------------------------- | ------------------------------ |
| `int8`, `uint8`, `int16`, `uint16`, `int32`, `uint32` | `value`: a number                                                      | `setInt8()`, `setUint8()`, ... |
| `int64`, `uint64`                                     | `value`: a decimal string                                              | `setInt64()`, `setUint64()`    |
| `float16`, `float32`, `float64`                       | `value`: a number, or `"NaN"`, `"Infinity"`, `"-Infinity"` or `"-0"`   | `setFloat16()`, ...            |
| `bool`                                                | `value`: `true` or `false`                                             | `setUint8()`, with 1 or 0      |
| `bool[]`                                              | `value`: an array of `true` and `false`                                | `setBoolArray()`               |
| `int8[]`, `uint8[]`, ..., `float16[]`, ..., `float64[]` | `value`: an array of values as the scalar type holds them              | `setInt8Array()`, ...          |
| `string`                                              | `value`: a string                                                      | `setString()`                  |
| `string[]`                                            | `value`: an array of strings                                           | `setStringVector()`            |
| `struct`                                              | `fields`: `{ "type", "value" }` for each scalar, as a scalar field     | `setStruct()`                  |
| `struct[]`                                            | `fields`: the scalars' types, and `items`: each struct's values        | `setStructArray()`             |
| `table`                                               | `from` and `table`, a nested table, and `alignment` when one is passed | `setTable()`                   |
| `vector`                                              | `items`: `{ "from", "table" }` for each item, and `alignment` if any | `setVector()`                  |

- A bool is the uint8 1 or 0, since the runtimes have no getters or setters
  of bools; the code that tafla-gen generates writes and reads them so. Its
  value is true when the byte read isn't 0. It's a field only, and never a
  struct's scalar.
- A `bool[]` is the uint8 array of its bools' bytes, 1 and 0, which
  `setBoolArray()` writes as `setUint8Array()` would write those bytes, and
  `getBoolArray()` reads each byte as true when it isn't 0.
- A `string[]` is a vector of strings, read at once with `getStrings()`. Each
  of its strings is also found from its ends alone, with
  `getStringVectorItem()`, and compared with the string that reading every
  string finds, as a vector's items are.
- 64-bit integers are strings, since JSON numbers lose precision past 2^53 in
  JavaScript and in other parsers.
- Floats that JSON has no number for are named. Their bytes are what
  JavaScript writes: NaN is the quiet NaN, `0x7e00` as a float16,
  `0x7fc00000` as a float32 and `0x7ff8000000000000` as a float64.
- A float16 or float32 is written as the float64 that equals it, such as
  `0.0999755859375` or `0.10000000149011612`, so that it parses and narrows
  to a float16 or float32 exactly. Every float16 is exact as a float32, so
  a runtime whose float16 setters take a float32 writes the same bytes.
- A struct's scalars lie one after another, in the order of `fields`, so a
  struct within a struct is described by its scalars. `setStruct()` takes the
  struct's bytes, and `setStructArray()` the bytes of every struct, the size
  of one, which is the sum of its scalars' sizes, and its alignment, which is
  the largest of them. `getStruct()` and `getStructArray()` return the bytes
  that hold the structs, whose scalars the test reads at their offsets.
- `from` is `"builder"` for a nested table passed to `setTable()` or
  `setVector()` as its `TableBuilder`, and `"bytes"` for the bytes that the
  builder writes. They're written alike, except that `setTable()` aligns a
  builder to the largest alignment of its arrays, nested tables and aligned
  vectors by default, and bytes to 4.
- A vector's `alignment` is the alignment of all its items, 1 by default.
  The parent supplies the width of the count and ends, and each item's
  `layout` supplies the width of its fields' offsets. The first item's
  padding precedes the count, and each later item's padding is part of the
  previous end, as [the format](../SPEC.md#alignment-of-nested-tables)
  describes. Even an empty vector contributes its alignment to a builder.

Reading a field starts from its offset, from `rootOffset(index)` for a field of
the root and `fieldOffset(position, index)` for a field of a nested table read
in place. A nested table that has no header and its parent's offset type is
read in place, within its parent's bytes, as `SPEC.md` describes: a vector
item from its position, from `getVectorOffsets()`. Any other is read as a
table of its own, with a reader of its own layout: a vector item from its
bytes, from `getVectorItemBytes()`, and a table field from its position to the end of
its parent, since its length isn't written. The suite only nests tables
without a header with `setTable()`.

A table read from its own bytes, the root or a vector item, has its header
checked too. Its version must equal `version`. When it's sized, its size
must equal its own byte length. For a non-final vector item, round that
length up to the item alignment to get the distance to the next item.
A vector must hold as many items as `items`.

### Equivalent cases

```json
{
    "name": "bool-nonzero",
    "description": "The bytes of the last two bools of bools are 2 and 0x80, which read as true, like 1",
    "file": "equivalent/bool-nonzero.bin",
    "case": "bools",
    "corruption": { "kind": "overwrite", "at": 18, "bytes": [2, 128] }
}
```

Bytes that differ from a valid case's but read the same values, since readers
accept more than writers write. `case` names the valid case, whose table
description reads the bytes as a valid table's, its header included, and
`corruption` records how they differ, as an invalid case's does. They aren't
rebuilt, since a writer writes the valid case's bytes.

### Conversions

```json
{
    "name": "float16-tie-up",
    "description": "1 + 3 × 2^-11, halfway between two float16s, which rounds up to the even one, 1 + 2^-9",
    "type": "float16",
    "value": 1.00146484375,
    "bytes": [2, 60]
}
```

Values that a writer converts to a `type` that doesn't hold them, and the
bytes, little-endian, that it writes, as `SPEC.md`'s
[float16](../SPEC.md#float16) describes the conversion: rounded to the
nearest float16, ties to even, to infinity from 65,520, to subnormals and
zeros of their sign, and NaN to `0x7e00`. A description holds the value that
a table reads back, so the valid cases can't show how a writer rounds. Each
`value` is exact as a float32 and as a float64, so that a runtime converts the
same value from either.

### Invalid cases

```json
{
    "name": "invalid-utf8-continuation",
    "description": "A string starts with a continuation byte, 0x80",
    "file": "invalid/invalid-utf8-continuation.bin",
    "case": "strings",
    "corruption": { "kind": "overwrite", "at": 49, "bytes": [128] },
    "field": 2,
    "error": { "kind": "invalid-utf8", "position": 45 }
}
```

`case` names the valid case whose table description reads the bytes. Each
root field before `field` must read the values that the description gives, and
reading `field`, its offset included, must fail with the implementation's
decode error: `DecodeError` in TypeScript, Python, Rust, C++ and Swift,
`DecodeException` in Java and C#, and a `*DecodeError` in Go. Its header isn't
checked. `corruption` records how the bytes differ from the valid case's: cut
to `length` bytes with `"kind": "truncate"`, or with `bytes` written at `at`
with `"kind": "overwrite"`. Readers read the file rather than apply it.

`error`, when a case has one, is the decode error that reading `field` fails
with, by its kind and numbers, which every implementation reports alike:

| `kind`                   | Numbers                                                                               |
| ------------------------ | ------------------------------------------------------------------------------------- |
| `out-of-range`           | `position`, `byteLength` and `available`: a read of `byteLength` bytes at `position` of `available` |
| `invalid-utf8`           | `position`: where the string's length lies, or where a string of a vector of strings starts |
| `item-ends-before-start` | `position` and `end`: where a vector item or string starts, and where its end says it ends |

An error's message isn't described: each language words its own. A case
without an `error` fails with an error that depends on the host, which the
case's `description` explains: on a 64-bit host, an offset of 2^32 - 1 adds
to a position past the bytes, which fails reading what lies there, and on a
32-bit host, the offset itself fails, since a position can't hold it.

### Reads

```json
{
    "name": "vector-item-ends-before-start",
    "description": "The first of two vector items, which starts after the ends, at 12, and ends at 11",
    "bytes": [2, 0, 0, 0, 11, 0, 0, 0, 12, 0, 0, 0],
    "layout": { "sized": false, "versioned": false, "offsetType": "uint32" },
    "read": "vector",
    "position": 0,
    "index": 0,
    "error": { "kind": "item-ends-before-start", "position": 12, "end": 11 }
}
```

One getter's read of `bytes`, which aren't a table's, with a reader of
`layout`, at `position`: the limits of each getter's bytes, which a table's
fields can't reach without corrupting the fields around them. `read` names
the getter by the field type that it reads, as `getFloat64()` for
`float64`, or is `field-offset`, `fieldOffset(position, index)`. The read
returns `value`, as a field of its type holds it, or fails with `error`, as
an invalid case's. `index` is the vector's item, or the string of a vector of
strings, that the read finds from its ends, and `size` the size of a struct,
or of each struct of a `struct[]`, whose `value` is its bytes. A read of a
vector without an `index` reads only its count and ends.

### Rejections

```json
{
    "name": "too-long-uint8",
    "description": "A uint8 after a uint8[] of 252 bytes, which makes a table of uint8 offsets 256 bytes, ...",
    "table": {
        "layout": { "sized": false, "versioned": false, "offsetType": "uint8" },
        "fields": [
            { "type": "uint8[]", "value": { "fill": 0, "length": 252 } },
            { "type": "uint8", "value": 7 }
        ]
    },
    "fails": { "at": "field", "field": 1 },
    "error": { "kind": "too-long", "index": 1, "length": 256, "offsetType": "uint8" },
    "neighbour": {
        "table": { "layout": { ... }, "fields": [{ "type": "uint8[]", "value": { "fill": 0, "length": 251 } }, ...] },
        "length": 255
    }
}
```

A table that a builder can't write, which must fail at the step `fails`
with the build error `error`, and its `neighbour`, the largest table like it
that a builder writes, which must succeed at that step. A test builds the
`table` with a builder of its `layout`, of `version` when it's versioned,
and of `count` fields, or when it has no `count`, as many as `fields`, and sets
each field in order, up to the step:

- `{ "at": "constructor" }`: creating the builder.
- `{ "at": "field", "field": i }`: setting field `i`. A neighbour of fewer
  fields than `i` sets them all.
- `{ "at": "finish" }`: writing the table's bytes.

A neighbour with a `length` is then finished too, and must be that many
bytes. One without is too long to write in a test, or is only created.

A rejection's fields are a valid case's, except that a large value is
described rather than stored:

- An array's `value`, or a string of a `string[]`, may be
  `{ "fill": value, "length": n }`: `n` copies of `value`, or of the
  one-character string `value`.
- A vector's `items` may be `{ "fill": item, "length": n }`: `n` copies of
  one item, whose builder is built once and nested `n` times.
- A `struct[]` holds its structs as their bytes, `bytes`, with their `size`
  and `alignment`, which may be what no struct has, such as a size of 0.

`error` is the build error, by its kind and numbers, which every
implementation reports alike:

| `kind`              | Numbers                                                                     |
| ------------------- | --------------------------------------------------------------------------- |
| `version-too-large` | `version` and `offsetType`: a version that the header's slot can't hold     |
| `header-too-long`   | `fields` and `offsetType`: a header that the offset type can't address      |
| `too-many-fields`   | `fields`: a field set past the builder's count                              |
| `too-long`          | `index`, `length` and `offsetType`: the field that makes the table `length` bytes, past what the offset type addresses |
| `incomplete`        | `set` and `fields`: a table finished, or nested, with `set` of its `fields` |
| `not-whole-structs` | `length` and `size`: bytes that aren't a whole number of structs of `size`  |

### Cases of presence

`presence/cases.json` describes tables with absent fields and tables that a
later revision reads, as `SPEC.md` describes them, with the files of its
valid and invalid cases under `presence/`, as the suite's own. They lie
apart from it, in a description of their own, since only they hold absent
fields and missing counts; `test/conformance/presence-cases.ts` holds them,
and `yarn conformance:generate` writes them. Their descriptions add:

- A field of `"type": "absent"`, whose offset must be 0, and which is set
  with `setAbsent()`. A nested table or vector item may hold one too.
- A table's `missing`: how many fields a reader of a later revision knows
  after `fields`. Reading the table counts those of them that it finds
  missing, from its first field's offset and their offsets, as `SPEC.md`'s
  Revisions describes, and the count must equal `missing`. A nested table or
  vector item may have one too.

## Tests

An implementation's test loads `cases.json` and:

1. Reads every valid table as described above, and compares what it reads with
   the description. Comparing the description with its values replaced by the
   ones read, as the TypeScript and Python tests do, covers every value. The
   TypeScript test compares floats by value, with NaN and negative zero by
   their names; the Python, Java, Rust, Go, C++, Swift and C# tests compare
   their bits.
2. Builds every valid table from its description and compares its bytes with
   the file.
3. Reads every equivalent table as its valid case describes it, and compares
   what it reads with the description.
4. Reads every invalid table up to `field`, and checks that `field` fails with
   a decode error, which has the case's `error`'s kind and numbers when it
   has one.
5. Writes every conversion's `value` with its setters of `type`, as a field
   and as an array's element, compares the bytes written with `bytes`, and
   reads `bytes` back as the value rounded.
6. Performs every read, and compares what it returns with its `value`, or
   its decode error with its `error`. A read of a vector item finds the item
   in every way that the runtime has, which must agree.
7. Builds every rejection up to its step, which must fail with its `error`,
   and its neighbour, which must succeed, and when it has a `length`, finish
   as that many bytes.

Each test compares its errors' kinds and numbers: TypeScript's
`error.detail`, Python's `kind` and attributes, Java's `kind()` and
accessors, and the kinds and numbers that the other runtimes' errors already
held. Messages aren't compared: each language words its own, and checks them
in its own tests.

## Coverage

| What                                                       | Cases                                                                                               |
| ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Every element type as a scalar                             | `integer-scalars`, `float-scalars`                                                                  |
| Bools, and bytes other than 0 and 1 that read as true      | `bools`, `bool-nonzero`                                                                             |
| Arrays of bools, empty and unpadded, and bytes other than 0 and 1 | `bool-arrays`, `bool-array-nonzero`                                                          |
| Every element type as an array, and empty                  | `integer-arrays`, `float-arrays`, `empty-arrays`                                                    |
| float16s: as scalars at odd positions, in arrays aligned to 2, empty too, and in structs and arrays of structs | `float16-scalars`, `float16-arrays`, `float16-structs`  |
| The rounding of values to float16: ties to even, overflow to infinity, subnormals, signed zero and NaN | `float16-*` in `conversions`                   |
| Offset types, without and with each header slot            | `offset-type-{uint8,uint16,uint32}`, with `-sized`, `-versioned` and `-sized-versioned`             |
| Values of 128 and more in `uint8` offsets and lengths      | `offset-type-uint8-full`                                                                            |
| The padding that aligns arrays                             | `padding`, `empty-arrays`, `integer-arrays` and the offset type cases                               |
| Nested tables from builders and bytes, and alignments      | `nested-tables`, `nested-two-deep`                                                                  |
| Nested builders of other offset types than their parent's  | `nested-narrower-offsets`, `nested-wider-offsets`                                                   |
| Struct fields, unpadded, of every scalar type              | `structs` and the offset type cases                                                                 |
| Arrays of structs of each alignment, empty too             | `struct-arrays` and the offset type cases                                                           |
| Vectors of tables, empty, and of other layouts             | `vectors`, `vector-item-layouts` and the offset type cases                                          |
| Aligned vectors, recursive items and sized items           | `aligned-pages`, `aligned-sized-items`, `aligned-page-cut-short`, `unaligned-pages`                 |
| Vectors aligned to 2 and to 4                              | `aligned-narrow-arrays`                                                                             |
| Three offset widths and the bounds of a nested field       | `mixed-width-readings`, `nested-range-cut-short`                                                       |
| Items wider than their table, and their bounds            | `wide-items-in-narrow-table`, `wide-item-cut-short`                                                 |
| Table fields of other offset types, two deep, and their bounds | `nested-table-widths`, `nested-table-offset-past-end`                                           |
| Missing fields in padding before a vector and an array     | `missing-fields-aligned-vector` in `presence/`                                                      |
| Empty, multi-byte UTF-8 and leading U+FEFF strings         | `strings`                                                                                           |
| Vectors of strings, empty, of empty strings, of one to four bytes a character, in nested tables and vector items, unpadded | `string-vectors` |
| Vectors of strings with ends of 128 and more in `uint8` offsets, and `uint16` ends after both header slots | `string-vector-offset-type-uint8-full`, `string-vector-offset-type-uint16` |
| Tables of no fields                                        | `empty-table`, `empty-table-sized-versioned`                                                        |
| Truncated tables                                           | `truncated-*`, `struct-past-end`                                                                    |
| Offsets, lengths, counts and item ends past the end        | `offset-past-end`, `array-length-*`, `bool-array-length-past-end`, `float16-array-length-*`, `float16-struct-array-count-past-end`, `string-length-past-end`, `struct-array-count-*`, `vector-*`, `string-vector-count-*`, `string-vector-end-*`, `nested-offset-past-end` |
| A vector item or a string that ends before it starts       | `vector-item-ends-before-start`, `string-vector-item-ends-before-start`                             |
| Invalid UTF-8, and an end that splits a character          | `invalid-utf8-*`, `string-vector-invalid-utf8-*`, `string-vector-end-splits-character`              |
| The decode error of each invalid table, by kind and numbers | `error` in `invalid`                                                                               |
| Each getter at the end of its bytes: scalars, float16s, structs, field offsets, arrays, strings, vectors and their items, and counts whose byte length overflows | `*-past-end`, `*-last-bytes`, `*-length-overflows`, `vector-*`, `string-vector-*` in `reads` |
| Invalid UTF-8 of every kind, and vectors of strings whose ends split a character, end before they start, or past the bytes | `string-invalid-utf8-*`, `string-vector-*` in `reads` |
| Tables too long for each offset type, by a field, a string of a vector of strings, or a vector past 4 GiB | `too-long-*`, `string-vector-too-long-*` in `rejections` |
| Headers too long and versions too large for each offset type, sized or not | `header-too-long-*`, `version-too-large-*` in `rejections`                          |
| Fields past the count, tables finished or nested incomplete, and bytes that aren't whole structs | `too-many-fields`, `incomplete*`, `not-whole-structs`, `struct-size-zero*` in `rejections` |
| Absent fields, of every kind and in nested tables           | `presence/absent-*`                                                                                 |
| Fields that a later revision appends, missing from a table | `presence/missing-fields*`                                                                          |

It doesn't cover:

- Offsets and lengths of 2^15 and more in tables of the offset type `uint16`,
  or of 2^31 and more in tables of `uint32`, which would take files of 32 KiB
  and 2 GiB.
- Strings with lone surrogates, which TypeScript and Java write as U+FFFD,
  Python rejects and Rust strings can't hold, and NaNs other than the quiet
  NaN, which JSON has no name for: a float16 writer writes any NaN as
  `0x7e00` or `0xfe00`, which each runtime's own tests check.
- `StructWriter` and the write functions, which write records without a
  table.
- Bools in structs, which are their uint8 to the runtimes. The tests of the
  code that tafla-gen generates from `schemas/all_types.tafla` cover them.
- Positions, counts and sizes that a language's integers hold but the
  suite's can't, such as negative positions, and panics for an index past a
  vector's count, which each runtime's own tests check, with the messages of
  its errors.

## Implementation notes

The tests follow each implementation's API where it differs:

- The Java test reads a vector item of another offset type with the reader
  from `forVectorItem()`, bounded by the item's end, and a table field of
  another offset type with the reader from `withOffsetType()`. Their errors
  count positions from the root's start, so the test subtracts the nested
  table's start before comparing them with a case's error.
- Besides `TableBuilder`, each test writes the valid cases that nest only
  tables without a header with its runtime's sizer and writer, or Python's
  writer, each nested table in its own offset type.
- Java's `TableBuilder.setVector()` takes builders or bytes, but not both, so
  the Java test sets a vector that mixes them from every item's bytes. A
  builder writes the same bytes into a vector as on its own.
- Rust's `Vector` returns its items' bytes rather than their positions. The
  Rust test reads an item in place from the bytes that `iter_in_place()`
  returns, which start where the item does and end where its parent's do,
  with a reader of its parent's offset type, and any other item from the
  bytes that iterating returns.
- Each test also finds every vector item from its ends alone, with
  `getVectorOffset()` or Rust's `Vector::get()` and `Vector::get_in_place()`,
  and compares it with the item that reading the whole vector finds.
- Go's `Vector` returns its items' bytes too, as Rust's does, from
  `ItemsInPlace()` and `GetInPlace()`, and the Go test reads them alike. Go's
  `math.NaN()` isn't the quiet NaN of the cases, `0x7ff8000000000000`, but
  has a payload bit set, so the Go test sets `"NaN"` by its bits.
- JSON parsers can round a float's last digit: the Rust test enables
  `serde_json`'s `float_roundtrip`, and Java's `JsonNumber.doubleValue()`
  converts from a `BigDecimal`, which is exact, as Go's `strconv.ParseFloat`
  is. nlohmann/json, which the C++ test parses with, converts with
  `strtod()`, which is exact too.
- C++'s `Vector` returns its items' bytes, as Rust's does, and its
  `items_in_place()` the bytes from each item to the end of its parent's, which
  the C++ test reads an item in place from, as the Rust test does.
- Swift's `Vector` returns its items' bytes too, as Rust's does, from
  `item(at:)`, and from `itemInPlace(at:)` the bytes from an item to the end
  of its parent's, which the Swift test reads an item in place from. The
  test parses `cases.json` with Foundation's `JSONDecoder`, rather than
  `JSONSerialization`, which drops a leading U+FEFF from a string, as the
  `strings` case holds.
- Every reader's `getStringVector()`, or its language's form of the name,
  returns a `StringVector` of a `string[]`, which holds the count. Go's,
  C++'s, Swift's and C#'s `StringVector` holds it as their `Vector` does, and
  those readers have no getter of one string that takes the count, so their tests
  find each string from its ends with the view's `Get(i)`, `get(i)`,
  subscript or indexer, rather than with a getter that takes the count.
  Java's `getStringVectorItem()`, Python's `get_string_vector_item()` and
  Rust's `TableReader::get_str_vector_item()` take the count, as
  TypeScript's does, and the Java, Python and Rust tests read each string
  through a `StringVector` too. Each test also reads every string through
  its view, in order where the view iterates, and checks that every way
  returns the same strings, or fails with the same error, that of the first
  string that fails.
- An int of 32 bits doesn't hold a count past 2^31 - 1, so on a 32-bit host,
  Go's reader fails for such a vector's count where the count lies, with
  the count as its byte length, rather than where the vector's ends would
  lie, and its builder rejects a table past 2^31 - 1 bytes as too long. The
  Go test expects those errors on a 32-bit host. C++'s lengths are 64-bit,
  so it gives the suite's errors on i686 too.
- A Java array holds up to 2^31 - 9 bytes and a .NET array
  `Array.MaxLength`, so Java's and C#'s builders reject a table longer than
  that as too long, on every host. Their tests, and Go's on a 32-bit host,
  accept that error for a neighbour without a `length`, which is past 2 GiB.
- TypeScript, Python and Java reject a version too large for its slot when
  the layout is created, so their tests create it in the constructor step.
- Python's `BuildError` names `set` `fields_set`, as Java's `fieldsSet()`
  and C#'s `FieldsSet` do, and C#'s names `size` `StructSize`. Swift's
  `itemEndsBeforeStart` names `position` `start`.
- Under Miri, the Rust test skips the rejections with a fill longer than
  1 MiB, which Miri interprets too slowly.
