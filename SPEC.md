# tafla format

This document describes tafla's binary format. Every implementation writes
and reads it, and the conformance suite in `conformance/` checks them against
it byte for byte. Until the first release, the format may still change.

## Overview

A tafla table holds a fixed number of fields, read by their index. The bytes
don't describe themselves: the reader knows each field's type from the format
it reads, such as code generated from a schema. A table has no magic number,
schema identifier or checksum; a format that needs one can add it as a field
or around the table.

All multi-byte values are little-endian. Integers are two's complement and
floats are IEEE 754 binary16, binary32 and binary64: `float16`, `float32`
and `float64`.

## Layout

A table's layout is fixed by its format, and the reader must know it:

- **Offset type**: `uint8`, `uint16` or `uint32`, the unsigned integer type
  of the table's header slots, field offsets, counts, lengths and item ends.
  Its width in bytes, 1, 2 or 4, is the table's **offset size**. A table
  can't be longer than the largest value of its offset type: 255 bytes,
  65,535 bytes or 4,294,967,295 bytes.
- **Sized**: whether the header holds the table's length.
- **Versioned**: whether the header holds a version.

The default layout has the offset type `uint32` and no header slots.

Each nested table has its own layout, fixed independently of its parent's.
The parent writes the offset of a table field, or the count and ends of a
vector, in the parent's offset type. The nested table writes its own slots
in its own offset type. Neither width is tagged in the bytes. For example,
a vector can have four-byte ends and hold tables of at most 255 bytes each
with one-byte offsets. The entire vector must still fit in the parent.

## Table

A table is its header, then one offset per field, then the fields' values:

```text
[length]? [version]? offset[0] … offset[n-1] value … value
```

- **Length**, present when the layout is sized, is the byte length of the
  table.
- **Version**, present when the layout is versioned, is an unsigned integer
  chosen by the format, so that readers can reject versions they don't read.
- **Offset `i`** is the position of field `i`'s value, counted from the start
  of the table, or 0 when the field is absent, as [absent
  fields](#absent-fields) describes. The offsets of a table of `n` fields
  start right after the header, so field `i`'s offset is at
  `headerSize + i × offsetSize`, where `offsetSize` is the offset size and
  the header is 0, 1 or 2 slots of the offset type.

Writers write the values in field order, each after the previous one, with
only the padding described below between them. Padding bytes are zero, and
readers ignore them.

## Values

| Type                                               | Bytes at the field's offset                                    |
| -------------------------------------------------- | -------------------------------------------------------------- |
| `int8` … `uint64`, `float16`, `float32`, `float64` | The value, in 1, 2, 4 or 8 bytes                               |
| `bool`                                             | One byte, 0 for false, written as 0 or 1 and true if not 0     |
| Array of an integer or float type                  | A count `n`, then `n` elements                                 |
| Array of bools                                     | A count `n`, then `n` bytes, 0 for false and 1 for true        |
| String                                             | A count `n`, then `n` bytes of UTF-8                           |
| Vector of strings                                  | A count `n`, then the end of each string, then the `n` strings |
| Struct                                             | Its scalars, one after another                                 |
| Array of structs                                   | A count `n`, then `n` structs                                  |
| Nested table                                       | The table's bytes, with no length prefix                       |
| Vector of tables                                   | A count `n`, then the end of each item, then the `n` items     |

Counts, lengths and item ends are of the offset type, as offsets are.

- **Scalars**, the integers, floats and `bool`, aren't aligned. Writers
  write a `bool` as 0 or 1, and readers accept any byte, as true when it
  isn't 0, so that corrupted bytes still read as values and a `bool` needs
  no check.
- **`float16`s** are IEEE 754 binary16: a sign bit, 5 bits of exponent and
  10 of fraction, in 2 bytes, read as any other float. An array of them is
  aligned to 2, and a struct of one to at least 2. Their conversion is
  described [below](#float16).
- **Arrays of bools** are arrays of `uint8`, whose bytes are bools as a
  `bool`'s byte is: writers write each as 0 or 1, and readers read each as
  true when it isn't 0. Like any array of bytes, they need no padding, and
  readers can read them in place. Their bytes are those of a `uint8` array of
  the same values, so they add nothing to the format but what a format's
  reader makes of its bytes.
- **Structs** are a fixed sequence of scalars, which the format defines, as
  it defines a table's fields; a struct within a struct adds its scalars in
  its place. A struct has no header, offsets or padding, so its scalars lie
  at fixed offsets from its start. Its size is the sum of its scalars' sizes,
  and its alignment the largest of them. A struct field isn't aligned, like a
  scalar.
- **Arrays** are aligned: writers pad before an array's count so that its
  first element starts at a multiple of its alignment from the start of the
  table, which is the element's size for scalars, and the struct's alignment
  for structs. Readers must accept unaligned arrays too, since tables can
  arrive at any position in memory.
- **Strings** must be valid UTF-8, without a terminator. Readers reject
  invalid UTF-8.
- **Nested tables** as fields are padded to their
  [alignment](#alignment-of-nested-tables). A nested table has no length
  prefix, so its own offsets lead to its fields.
- **Vectors** hold tables of any layout. Each item's end is its offset from
  the vector's position, which is that of its count. Item `i` starts where
  item `i - 1` ends, and item 0 right after the last end, so readers find any
  item from at most two ends, without reading the items before it. Items
  follow one another without padding by default. A format can
  [align the items](#alignment-of-nested-tables) of a vector of tables.
- **Vectors of strings** are vectors whose items are strings rather than
  tables: each item is a string's UTF-8, without a count or a terminator of
  its own, since its ends delimit it. Their count and ends lie as a vector
  of tables' do, so readers find any string from at most two ends, and the
  strings follow one another without padding, so that all of them are one
  run of bytes from the end of the ends to the last string's end. Each must
  be valid UTF-8 on its own, as a string must be.

### Alignment of nested tables

The alignment of a table is the largest of 1, the alignments of its arrays
and table fields, and the item alignments of its vectors of tables. A
schema counts even fields that may be absent and vectors that may be empty.
For recursive vectors, take the largest alignment reachable through table
fields and vectors that align their items. A cycle with no such arrays has
alignment 1.

For a table field, writers pad before the nested table so its start is a
multiple of its alignment from the start of the parent. A builder uses the
alignments of the fields set on it. A table supplied as bytes has alignment
4 by default. Writers can give either an explicit alignment, for example to
count an array left absent.

For a vector of tables, the format chooses one item alignment `a` for the
whole vector, one of 1, 2, 4 or 8. The default is 1. An aligned vector in
a schema uses its item table's alignment. A writer given builders or bytes
uses the vector's item alignment for all of them. There is no alignment slot.

- An empty vector is just its count, with no padding before or after it.
- For `n` items, `n > 0`, pad **before the count** with the fewest zero
  bytes that make `p + (n + 1) × w` a multiple of `a`. Here `p` is the
  position of the count from the parent table's start, after padding, and
  `w` is the parent's offset size. The field offset points to the count.
- After each item except the last, write the fewest zero bytes that align
  the next item's start to `a` from the parent's start. The preceding
  item's end **includes** these bytes. Write no padding after the last item
  for the vector.
- All this padding counts towards the parent's length alone. A sized item's
  length slot holds its own length, before the padding. A 255-byte table
  with one-byte offsets can therefore occupy 256 bytes up to the start of
  the next item. When supplying an item as bytes, pass the table's bytes
  alone. The writer adds any padding.

In the suite's [aligned pages](conformance/valid/aligned-pages.bin), the
previous field ends at 9. Two items need three two-byte slots. One zero
byte puts the count at 10 and the first item at 16. Its 19 bytes and five
padding bytes put the next item at 40. The last item ends at 76, where the
next field starts. The ends in the vector are 30 and 66, counted from 10.

Each table applies these rules from its own start. Readers use the offsets
and ends as written, including when a table or its arrays arrive unaligned.
To preserve the alignment of the arrays in memory, the message itself
must start at a multiple of its alignment in the buffer or stream.

### Absent fields

A format may let a field be absent: a table that doesn't hold it has the
offset 0 for it, and no value, padding or bytes of any kind. No value can
lie at position 0, where a table's header or first offset lies, so 0 is
never the offset of a value in a table of at least one field. The values of
the other fields follow one another as usual, the absent field taking no
room between them, and an array after it is padded from where the previous
value ends.

A reader reads a field that may be absent by comparing its offset with 0
first, and returns the missing value of its language, or a scalar's default
that the format gives, rather than reading a value at position 0. A nested table read in place is absent when its offset
is 0 in its parent, and a field of it when its offset is 0 from the nested
table's start. A vector holds every item; an item's fields may be absent.

Only the format decides which fields may be absent. Its readers of every
other field read it as before, without the comparison, so a field that the
format requires, but whose offset is 0, reads the bytes at position 0 as its
value, as [Validation](#validation) describes. A struct's scalars lie at
fixed offsets, and are never absent.

### Reading nested tables

A nested table that has no header and the offset type of its parent, a
table field or a vector item, is read in place: its offsets count from its own
start, and it reads within the bytes that its parent reads within. A vector
item read in place isn't bounded by its end, so an offset of its own can lead
past it. Any other nested table is read as a table of its own, with its own
layout and within its own bytes: a vector item from its start to its end,
including any padding before the next item, and a table field from its
offset to the end of its parent, since its length isn't written. Nested
reads stay within those bytes, even through further changes of offset type.

Every implementation reads nested tables this way, so that all of them read
the same values from the same bytes, or fail alike. If a vector item's end
leaves it only its offsets, an in-place reader can still read fields after
that end. A reader of an item with another offset type fails when a field
would extend past it.

### float16

Few languages have a float16 of their own, so writers take a value as a wider
float, such as a float32 or a float64, and convert it, the same in every
implementation:

- The value is rounded to the nearest float16, and a value halfway between
  two to the one whose last bit is 0, as IEEE 754's default rounding does.
  Those within a float16's range are exact when it holds them.
- A magnitude of 65,520 or more, halfway from the largest float16, 65,504, to
  2^16, and past it, rounds to the infinity of its sign. The infinities stay
  infinities.
- A magnitude below the smallest normal float16, 2^-14, rounds to its
  subnormals, multiples of 2^-24, and one of at most 2^-25 to the zero of its
  sign. -0 stays -0.
- A NaN is written as the quiet NaN `0x7e00`, with the NaN's sign:
  `0xfe00` for one whose sign bit is set. Its payload isn't kept. A language
  whose NaN has no sign that a program can rely on, such as JavaScript,
  writes every NaN as `0x7e00`.

A writer that takes a float16 of its language, such as a .NET `Half`, or an
array of them, such as JavaScript's `Float16Array`, writes it as its bits,
since it needs no conversion. The value converted is the one that the writer
is given: a writer that takes a float32 rounds a float64 that its caller
converted to a float32 first, which can differ from rounding the float64
once. Readers widen a float16 to the float type that they return, which
holds every float16 exactly, and a NaN as a NaN.

## Evolution

A table carries no count of its fields: the reader knows `n` from its
format. A format whose fields change, such as that of messages that are
stored or sent, appends fields, so that each field keeps its index and type
in every version that has it, and a reader that knows more fields than a
table holds finds which of them it lacks in one of two ways.

Changing a table's offset type changes the positions and interpretation of
its slots. Readers and writers must agree on it across revisions. Changing
the item alignment of a vector can change the bytes a writer produces, but
readers already find the items from the count and ends alone.

### Versions

A versioned table's version names its set of fields:

- A reader reads the versions from the first that its format names to its
  own, and rejects every other version with its decode error. A field that a
  later version appended is missing from a table of an earlier one, and the
  reader returns its language's missing value for it, or a scalar's default,
  from the version alone, without reading its offset. A reader that reads only its own version
  rejects every other, even a newer version that only appends fields.
- A reader rejects a version newer than its own, although it would read the
  fields that it knows from such a table alike, since a newer version may
  change what a table means without changing its fields' types, which only
  its format can say. An application that reads newer tables reads their
  version first, and then the fields that it knows with a reader of the same
  layout that doesn't check the version.
- Every version should keep the same layout, so that the version lies in the
  same slot, with the same width, in each of them, and an application can
  read it before it knows which version a table holds.
- Writers write their own version, with every field that it has, but those
  that the format lets be absent.

### Revisions

A table without a version, such as a nested table, has revisions, each of
which appends fields to the one before it. Its first field is in every
revision, and isn't absent, so its value is the table's first, and its
offset is where the table's offsets end, or where the padding after them
ends, before an aligned array, nested table or vector. A reader of a later
revision finds field `i` missing from a table of an earlier one:

- when the field's offset would end after the first field's value starts,
  `headerSize + (i + 1) × offsetSize > offset[0]`, without reading it, or
- when the field's offset is 0, as it is when it lies in the padding before
  the first value, which is zero, or when the field is absent.

A reader reads a field's offset only when it ends no later than the first
value starts, so it never reads a value's bytes as an offset. A reader of an earlier revision reads
the fields that it knows from a later revision's table alike, and ignores
the fields after them. A reader that reads a field that a later revision
appended, from a table that holds it, makes one more comparison than it
makes for the fields of every revision, which it reads as before.

## Validation

Readers decode untrusted bytes. An implementation:

- Checks every read against the bytes it was given, including offsets,
  counts, lengths and item ends, and fails with its decode error when a read
  would leave them, rather than reading other memory or allocating for a
  count that the bytes can't hold. A vector item must start no later than it
  ends.
- Rejects strings that aren't valid UTF-8 with its decode error, and each
  string of a vector of strings that isn't, when it reads that string. Each
  string is checked on its own, from its own ends: an end that splits a
  character leaves both strings around it invalid, even though their bytes
  together are valid UTF-8. A reader that decodes several strings of a vector
  at once returns what decoding each would, and fails where any would.
- Reports every failure to decode as its decode error, and doesn't crash,
  panic or hang on any input.

Checks can't tell a value corrupted within range from a real one, such as an
offset that points at another field, or one of a vector item's offsets that
points past the item's end, at bytes that the item reads in place. Nor can
they tell an absent field from a present one whose offset was corrupted to
0, or the other way about, nor a required field whose offset is 0 from one
whose value lies at position 0: a reader of a required field doesn't compare
its offset with 0, so it reads the header or first offset there as the
field's value, within the bytes it was given, and fails with its decode
error where those bytes can't hold it. Likewise, a reader of a later
revision takes the first field's offset as given, so a corrupted one makes
fields of the table missing or present, and those present read as any
offset does.

Nor do readers check that a vector item lies after the vector's count and
ends, or that a string of a vector of strings does. Item `i` is found from the
ends of items `i - 1` and `i` alone, so when the end of item `i - 1` points
into the count and ends, item `i` starts there and reads them as its bytes. An
item before it fails to read, since the ends can't lead back from item 0's
start without one of them ending before it starts. Every implementation reads
such an item alike, within the bytes it was given, so checking it would cost
every item read without making any read safer.

Such an item can hold itself. When item `i` starts at the count, its offset
`i` is the end of item `i - 1`, which is 0, so it leads back to the item's
start. Read in place, an item whose field `i` is a vector of its own type,
such as a tree's vector of trees, finds that vector there, and itself as its
item `i`, without end. A reader reads each value when it's asked for, so it
never loops on such bytes, and one that reads every item of the vector fails
at an item before it. A caller that walks nested tables recursively, reading
an item without the items before it, bounds how deep it walks.

## Writers

Writers produce the same bytes for the same fields in every implementation:
header, offsets, values in field order, the padding above and nothing else.
An absent field has the offset 0 and no bytes; a writer leaves out only the
fields that its format lets be absent, and writes 0 for each of them, even
into bytes that aren't zero. A
writer rejects a table longer than its offset type addresses, and a version
that doesn't fit in it, rather than writing a table that readers would misread.
It converts a value to its field's type as its language converts it, which
each runtime documents, but for a `float16`, which it converts as
[float16](#float16) describes, and rejects what it can't write.

## Conformance

`conformance/cases.json` describes valid tables of every part of the format
and corrupted ones, and `conformance/README.md` describes how implementations
check themselves against them. A change to the bytes of an existing case is a
change to this format. The cases of absent fields and of later revisions
lie in `conformance/presence/`, beside the others, which every implementation reads
too.
