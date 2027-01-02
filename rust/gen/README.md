# tafla-gen

Compiles a schema of messages, tables, structs and enums into code that
writes and reads them with tafla's runtime for TypeScript, JavaScript, Python, Java,
Rust, Go, C++, Swift or C#. It runs as a command, as a Rust library, and as a
WebAssembly module without imports, which the packages for the other
languages run.

```text
/// A document, whose header holds its length and version, with a nested
/// table of columns of the same length
message Document (sized, version: 1) {
    x: float64;
    y: float64;
    name: string;
    columns: Columns;
}

/// Columns with a value per key
table Columns {
    /// The value that `keys` count from
    base: int64;
    keys: [uint32];
    a: [float32];
    b: [float32];
}
```

`schemas/` at the root of the repository holds example schemas, which use
every part of the language.

## Schemas

A schema declares messages, tables, structs and enums, in any order:

- A **message** is a table that's sent on its own and read from its bytes.
  Its attributes set its layout, as the
  [format](https://github.com/snovader/tafla/blob/main/SPEC.md) describes
  it: `sized` puts the table's length in its header, `version: <n>` puts a
  version there, which readers check, and `offset_type: uint8`, `uint16` or
  `uint32`, the default, sets the offset type, the unsigned integer type of
  its offsets and lengths, which limits the table to 255, 65,535 or
  4,294,967,295 bytes.
- A **table** is nested in a message or another table, as a field of its type
  or in a vector of them. It has no header. Its `offset_type` defaults to
  `uint32`, independently of the table or message that holds it.
- A **struct** holds scalars and other structs at fixed offsets, without a
  header, offsets or padding. It's read and written on its own, such as the
  frames of a stream, and tables hold it in place, like a scalar, and in
  arrays, which store its values one struct after another, aligned to its
  largest scalar.
- An **enum** names some of the integers of an integer type, which stores
  it. A field of an enum is a field of that type, in tables and structs, and
  an array of an enum is an array of it.

Each field is `name: type;`, of one of these types:

| Type                                                                     | Field                     |
| ------------------------------------------------------------------------ | ------------------------- |
| `int8`, `uint8`, `int16`, `uint16`, `int32`, `uint32`, `int64`, `uint64` | An integer                |
| `float16`, `float32`, `float64`                                          | A float                   |
| `bool`                                                                   | A bool, in one byte       |
| `[int8]` … `[float64]`, `[float16]`                                      | An array of a scalar type |
| `[bool]`                                                                 | An array of bools         |
| `string`                                                                 | A UTF-8 string            |
| `[string]`                                                               | A vector of strings       |
| A struct's name                                                          | A struct, in place        |
| `[` a struct's name `]`                                                  | An array of structs       |
| A table's name                                                           | A nested table            |
| `[` a table's name `]`                                                   | A vector of tables        |
| An enum's name                                                           | An integer of the enum    |
| `[` an enum's name `]`                                                   | An array of the enum      |

A `bool` is written as 0 or 1 and read as true when its byte isn't 0, as the
format describes it, so that any byte reads as a value. It's `boolean` in
TypeScript, JavaScript and Java, `bool` in Python, Rust, Go, C++ and C#, and
`Bool` in Swift, and the generated code reads and writes it with the runtime's
`uint8` getters and setters. It's a scalar, in structs too.

An array of bools is an array of `uint8` in the format, written as 0 and 1
and read as true where a byte isn't 0. Its getter returns the bytes, as a
`[uint8]` field's getter does: a `Uint8Array` in TypeScript and JavaScript,
a `memoryview` in Python, a `&[u8]` in Rust, a `[]byte` in Go, a
`std::span<const std::uint8_t>` in C++, an `ArrayView<UInt8>` in Swift and a
`ReadOnlySpan<byte>` in C#. Java's getter copies them into a `boolean[]`, as
its getters copy arrays, and `<field>View()` views the bytes. The fields that
a message is written from, and that `fields()` reads, hold the language's
bools, which the runtime's `setBoolArray()` writes and `getBoolArray()`
reads, under each language's names.

A `float16` is an IEEE 754 binary16, which the generated code writes from a
wider float, rounded to the nearest float16, ties to even, to infinity from
65,520, and a NaN as the quiet NaN of its sign, as
[SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#float16)
describes, in every target. Few languages have a float16, so a field of it is
the language's float, in tables and structs, but in C#, which has one. An
array of float16s is aligned to 2, and its getter reads it in place where the
language's float16, or the runtime's type of its bits, lets it:

| Target                 | `float16`             | `[float16]` getter                                     | `[float16]` written from            |
| ---------------------- | --------------------- | ------------------------------------------------------ | ----------------------------------- |
| TypeScript, JavaScript | `number`              | `Float16Array`                                         | `ArrayLike<number> \| Float16Array` |
| Python                 | `float`               | `memoryview[float]` of format `e`                      | `Buffer \| Iterable[float]`         |
| Java                   | `float`               | `float[]`, and `<field>View()`'s `ShortBuffer` of bits | `float[]`                           |
| Rust                   | `f32`                 | `ArrayView<'a, F16>`                                   | `&'a [F16]`                         |
| Go                     | `float32`             | `tafla.ArrayView[tafla.Float16]`                       | `[]tafla.Float16`                   |
| C++                    | `float`               | `::tafla::ArrayView<::tafla::Float16>`                 | `std::span<const ::tafla::Float16>` |
| Swift                  | `Float`               | `ArrayView<Float16Bits>`                               | `[Float]`                           |
| C#                     | `global::System.Half` | `ReadOnlySpan<Half>`                                   | `ReadOnlyMemory<Half>`              |

Rust's `F16`, Go's `tafla.Float16`, C++'s `::tafla::Float16` and Swift's
`Float16Bits` hold a float16's bits, which they widen exactly to the
language's float. Rust, Go and C++ write a `[float16]` from them unchanged,
as TypeScript writes a `Float16Array` and C# a `Half`, and their runtimes
round floats to them, as each runtime's README describes. The other targets
round the floats that the fields hold.

A `[string]` is a vector of strings: a count, the end of each string and
the strings' UTF-8, one after another, as `SPEC.md` lays it out. Its
getter returns the runtime's view of the strings, which reads one string
from its ends, without reading the others, or every string, and the
generated code writes it from a list of strings:

| Target                 | Getter                                                                                    | Every string                                     | Written from                         |
| ---------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------ | ------------------------------------ |
| TypeScript, JavaScript | `StringVector`, with `length()` and `get(i)`                                              | `toArray()`, and a `string[]` in `fields()`      | `readonly string[]`                  |
| Python                 | `StringVector`, with `len()` and `view[i]`                                                | `tolist()`, and a `list[str]` in `fields()`      | `Sequence[str]`                      |
| Java                   | `StringVector`, a random-access, unmodifiable `List<String>`                              | Its iterator, which reads each string's end once | `List<String>`                       |
| Rust                   | `Result<StringVector<'a>, DecodeError>`, with `len()`, `get(i)` and `iter()`              | `to_vec()`, a `Vec<&'a str>`                     | `&'a [&'a str]`                      |
| Go                     | `(tafla.StringVector, error)`, with `Len()` and `Get(i)`                                  | `Strings()`, and a `[]string` in `Fields()`      | `[]string`                           |
| C++                    | `::tafla::StringVector`, with `size()`, `get(i)` and iteration                            | `to_vector()`, a `std::vector<std::string_view>` | `std::span<const std::string_view>`  |
| Swift                  | `StringVector`, a nonescapable view that throws, with `count` and a throwing subscript    | `Array(view)`, a `[String]`                      | `[String]`                           |
| C#                     | `global::Tafla.StringVector`, a `ref struct` with `Count`, an indexer and an enumerator    | `ToArray()`, a `string[]`                        | `ReadOnlyMemory<string>`             |

Reading every string returns what reading each string returns, and fails
where any of them fails. Rust, Go and C++ check the strings' run of bytes
as UTF-8 once and then that each end falls between characters, TypeScript
and Python decode runs of ASCII at once, and the others decode each string
on its own. The strings borrow the bytes in Rust, Go and C++, and are
copies elsewhere. As with strings and arrays, `fields()` doesn't read a
table whole when its vector's items hold a `[string]`, since corrupted ends
could point every item at the same vector.

An enum gives its integer type after its name, and an integer to each of
its values:

```text
/// How soon to do a task
enum Priority: int8 {
    low = -1;
    normal = 0;
    /// Before the others
    high = 1;
}
```

An enum is its integer in the format: a field of `Priority` is stored as an
`int8`, in the same bytes, and an array of it as an array of `int8`, so
changing a field from `int8` to `Priority` changes no bytes, and a reader
without the enum reads the integer. A field of an enum holds any integer of
its type, not only those that the enum names, as a `bool` reads any byte, so
that a reader never rejects a value that a newer schema names, and corrupted
bytes still read as values: the generated code reads and writes an enum
exactly as it does its integer, without a check, and an array of an enum is
the view in place of an array of its integer. A value's integer is part of
the format, so it's given rather than counted, and a value that's renamed
keeps its integer. The generated code declares each value as a constant, in
each language's form, as [enums](#enums) describes.

A field is read by its index, so its position is part of the format. A
field is required unless its type ends with `?`, as `name: string?`: an
optional field, which a writer may leave out, with the offset 0, as the
format's
[absent fields](https://github.com/snovader/tafla/blob/main/SPEC.md#absent-fields)
describe, and whose getter returns the language's missing value for it.
A message that changes its fields appends them in a later version, each
with the version that added it, as `label: string (since: 2)`, and a table
in a later revision, from 2, as the format's
[evolution](https://github.com/snovader/tafla/blob/main/SPEC.md#evolution)
describes: the getter of such a field returns the missing value for a table
written before. A message's reader reads the versions from its `since`
attribute to its own, and rejects every other, as [versions](#versions)
shows.

A scalar that may be missing, optional or added `since` a version, reads as
its default where the table lacks it, rather than as the missing value:
zero, false, or the value after `=`, as `weight: float32? = 1;`, and
`has_<field>()`, in each target's case, tells whether the table holds it.
A field of an enum reads its default as a value of the enum. A string, an
array, a table or a struct reads as the missing value. In
JavaScript, a getter that returned a number or `undefined` took 1.5 times as
long as one of a required number, since V8 boxes a number that it merges
with another type, and one that returns a literal default as long. A field
that's always written, such as a count, reads its default as any value; a
caller that needs to know reads `has_<field>()` too.

Each target reads and writes them in its language's idiom, as
[optional fields](#optional-fields) shows.

`///` comments document the declaration or field after them, and the
generated code carries them, with Markdown's code spans in each language's
markup. Javadoc and `JSDoc` read the rest as text: Javadoc's HTML writes `&`,
`<`, `>` and `@` as entities, and `JSDoc` writes `@` as one, so that a line
such as `@deprecated` can't become a tag. A doc comment can't hold a control
character other than a tab, a line or paragraph separator, or a control of
the direction of text, which would end or garble the generated comments.
`//` comments are left out.

A schema is UTF-8. It may start with a byte-order mark, which is skipped, and
its lines may end with `\r\n`.

The grammar, where `NAME` is ASCII letters, digits and `_` that don't start
with a digit, `INTEGER` is decimal digits, and `DECIMAL` is decimal digits
with a fraction, `.` and digits, or an exponent, `e` or `E`, a sign and
digits, or both:

```text
schema      = (declaration | enum)*
declaration = doc* ("message" | "table" | "struct") NAME attributes? "{" field* "}"
attributes  = "(" (attribute ("," attribute)* ","?)? ")"
attribute   = NAME (":" (INTEGER | NAME))?
field       = doc* NAME ":" type "?"? ("=" literal)? attributes? ";"
type        = NAME | "[" NAME "]"
literal     = "-"? (INTEGER | DECIMAL) | NAME
enum        = doc* "enum" NAME ":" NAME "{" value* "}"
value       = doc* NAME "=" "-"? INTEGER ";"
```

### Choosing offsets and alignment

```text
message Batch (sized, offset_type: uint16) {
    tag: uint8;
    pages: [Page] (aligned);
    tail: uint8;
}

table Page (offset_type: uint8) {
    values: [float64];
    label: string? (since: 2);
    children: [Page]? (aligned, since: 2);
}
```

In this example from `schemas/layouts.tafla`, the batch has two-byte
offsets, including its length, the number of pages and the ends of the
pages. Every page has one-byte offsets, including the lengths of its array
and string and the count and ends of its children. The same page nested
in a message of another offset type has the same bytes. Each page must
fit in 255 bytes, including all its children. The batch with all its pages
must fit in 65,535 bytes. Leave room for fields added in later revisions.
Changing an offset type requires readers and writers to agree on a new
layout.

Choose a struct array for fixed rows that don't need their own revisions,
optional fields or variable-length values. A struct has neither field
offsets nor an end per item. For rows that do need them, choosing the
offset type of the row separately lets a large message hold many small
tables. No reader has to discover their width from the bytes.

By default, the items of a vector follow one another without padding.
Use `(aligned)` when the message starts at a known alignment and a consumer
needs typed slices of the arrays in each item. It aligns the pages above
to 8, including pages with an empty array, whatever the lengths of the
labels. It counts even arrays that may be absent, tables nested as fields
and further aligned vectors. The checker rejects `(aligned)` when the
item's alignment is one byte, as when its only array is a `[uint8]`.
Add the attribute when an array first needs a larger alignment.
See the format's
[alignment rules](https://github.com/snovader/tafla/blob/main/SPEC.md#alignment-of-nested-tables).

Alignment costs up to seven bytes per item. It can save a copy when a
getter returns typed storage, at the cost of retaining the message while
a borrowed slice lives. Views that read one element at a time can already
read unaligned bytes. If a transport shifts the whole message, even the
aligned pages can need copies. A sized message's length doesn't include
padding to align the next message in a stream.

### Rules

The checker rejects a schema that breaks a rule, since tafla couldn't write
or read its tables, or a target couldn't generate its code:

- Declarations are `PascalCase` and fields and enums' values `snake_case`,
  in ASCII. Each name is declared once, by a message, table, struct or enum,
  and a declaration can't take a built-in type's name.
- A declaration can't take a name that a target's generated code imports or
  relies on, which it would clash with or hide, in any target, so that a
  schema generates code for every target. These are the runtime's classes,
  such as `TableReader` and `TableWriter`, the names of each language's
  standard library that the code names, such as `Number` in TypeScript,
  `TypedDict` and `NotRequired` in Python, `List`, `String`, `Override`,
  the boxes `Boolean`, `Long`, `Float` and `Double`, and `JSpecify`'s
  `Nullable` in Java, `Option` in Rust and `Int`, `RawSpan`, `Hashable` and
  `RawRepresentable` in Swift, `Fields`, the record of a Java class's
  fields, and its constants, such as `SIZE` and `INT32`, the types of a
  float16's bits, `F16` in Rust and `Float16Bits` in Swift, keywords, such
  as `None` in Python and `Self` in Rust and Swift,
  and the members that C#'s generated types declare, which a type of the
  same name can't, such as a struct's `Size` and `Write()`, a record's
  `ToString()` and the `ToArray()` of the view of an array of `To`s,
  `FirstVersion`, which a message that reads earlier versions declares,
  `Enumerator`, which its views nest, and the `SerializeInto()`,
  `SerializeTo()` and `SerializeCounted()` of a message's fields, which name
  its reader; C++ and C# name everything else in full, and Swift names
  `Swift.Range`, so that a schema can declare `Range`. Go names what it
  imports by its package, so it adds no names, and C++ renames a type named
  after a macro of C's headers itself, such as `EOF` to `EOF_`.
  `src/generate/reserved.rs` lists them.
- A definition's fields have distinct names in `camelCase` too, which
  TypeScript, JavaScript, Java and Swift name them in. It drops the
  underscores, so `a_1` and `a1` are both `a1`.
- Messages, tables and structs hold at least one field, and enums at least
  one value.
- An enum's type is an integer type, `int8` to `uint64`. Each of its values
  is an integer of that type, and no two values share a name, in
  `camelCase` too, or an integer, so that each integer has at most one name.
  An enum can't take the name of a variant of Rust's prelude, `Ok`, `Err`,
  `Some` or `None`, which the function of its tuple struct would hide.
- An enum has at most 32,750 values, or 21,833 of `uint32`, `int64` or
  `uint64`, since the generated Java declares a constant of each value. A
  constant's name takes a slot of the class's constant pool, and its integer
  one more, or two as a `long`, and tafla-gen allows them 65,500 of the
  pool's 65,534.
- A value of an enum can't take a name that the generated Go declares
  beside the enum, `<Enum><Value>` in `PascalCase`, such as `PriorityHigh`
  for `high` of `Priority`, where a declaration, a function or constant of
  the generated Go, or a value of another enum takes it.
- Each attribute can occur at most once on a declaration or field.
  A table takes only `offset_type`, with the same choices as a message.
  Structs have no attributes.
- A message's attributes are `sized`, `version: INTEGER`, `since: INTEGER`
  and `offset_type: NAME`, where the name is `uint8`, `uint16` or `uint32`.
  `since` is the first version that the reader reads, and needs a `version`
  no earlier than it.
- A vector of tables takes `aligned`, without a value, if its item table
  has an alignment above 1: an array of elements wider than a byte in
  itself, in a table nested in it, or in the items of an aligned vector of
  its own. A vector of strings always stores its strings back to back.
- A field can take `since: INTEGER`, the version of its message
  that added it, after the message's `since` and up to its `version`, or the
  revision of a table or a message without a version, from 2. Every field
  after one with `since` has one too, no earlier, so that versions only
  append fields, and the first field has none. A struct's fields have no
  attributes and aren't optional, since a struct holds each scalar at a
  fixed offset. In a table with fields added `since` a revision, and no
  version, the first field isn't optional either, since a reader finds which
  fields the table holds from its first field's offset.
- Only a scalar that may be missing has a default, after `=`: `true` or
  `false` for a `bool`, an integer within an integer type's range, or a
  number that's finite as a float of the field's type, which a `float16` or
  a `float32` rounds to the nearest, ties to even. No field takes the name of the method that tells
  whether such a scalar is there, `has_<field>`, in `camelCase` too.
- A version fits in the message's offset type: 255 for `uint8`, 65,535 for
  `uint16` and 4,294,967,295 for `uint32`.
- Messages can't be nested; declare a table to nest it.
- A table can't contain itself, except in a vector, which can be empty.
- Structs hold scalars and structs only, and a struct can't contain itself,
  even within another struct.
- A definition's fields fit in a Java constructor, which takes at most 254
  slots of parameters, since the generated Java reads a struct into a record
  of its fields and writes a message or table from a record of them. A
  `uint32`, `int64`, `uint64` or `float64` takes two slots, as a `long` or
  `double`, and every other field one, an optional scalar too, which the
  record holds boxed.
- A struct takes at most 65,536 bytes, since the generated code reads and
  writes each of its scalars in place.
- The paths from a struct to its scalars take at most 1,024 fields in all: a
  struct whose field `start` holds a struct of `x` and `y` reaches them as
  `start.x` and `start.y`, through 4 fields. The generated Python and Rust
  read and write each scalar through its path, indented as deep as it lies,
  so that 17 lines of structs that each hold two of the one before would
  otherwise generate 70 MB of Python. A struct at the limit, such as one of
  32 structs of 16 scalars, generates about 75 KB. It holds at most 1,024
  scalars, and a struct that nests others 64 deep holds its scalars in the
  innermost.
- Messages and tables nest in place at most 64 deep, one within another and
  the outermost included, and structs too, since the generated code writes
  nested tables by calling their writers, and nests the reads and writes of
  a struct in those of the structs that hold it, as deep as they nest. A
  struct in a table adds nothing to the table's depth, and vectors nest
  tables without a limit.
- A declaration can't take the name of a function or constant that the
  generated Go declares beside a message, in the package of the schema's
  declarations: `New<Message>`, which reads it, a versioned message's
  `<Message>VersionOf` and `<Message>FormatVersion`, and the
  `<Message>FirstVersion` of one that reads earlier versions.
- A field or a scalar's presence method can't take the name of the view
  of a vector or an array of structs beside it, `<field>_view`, in
  `camelCase` too. The same applies to the views of scalar arrays in Java
  and, for multibyte elements, TypeScript and JavaScript. For example,
  `has_values: [uint32]` beside `values_view: int16?` would give two
  `hasValuesView()` methods. A declaration can't take
  the name of a view that the schema's vectors and arrays of structs need,
  `<Table>Vector` or `<Struct>Array`, nor another declaration's
  `<Name>Fields`, which the generated code below declares, nor a message's
  or a table's `<Name>FieldValues`, which Python declares.

Fields named after a member of the generated code are renamed instead, as
the generated code below describes.

Errors point at their cause, as compilers print them, and the checker reports
every error it finds, after the first syntax error if there's one:

```text
error: unknown type `flaot64`
 --> point.tafla:2:8
  |
2 |     x: flaot64;
  |        ^^^^^^^ did you mean `float64`?
```

## Generated code

Messages and tables read their fields lazily from the bytes, and are written
from their fields in one call, without the runtime's `TableBuilder`: the
generated code adds each field to the runtime's `TableSizer`, which counts the
table's length, and then writes them into bytes of that length with its
`TableWriter`, with nested tables in place in their parent. C++ writes them
with its sizer's unchecked writer, which skips the checks of each write that
the sizer's count makes needless, but for a generic fields struct, whose
items the caller's code converts again as they're written. Python appends
the fields to its `TableWriter`'s bytes instead, without sizing them first,
since a call there costs more than the bytes' growth. For the same reason,
it writes a table's leading fields of fixed size, whose offsets depend on no
value, and a string after them, in one call that packs them with a `struct`,
from a `FixedFields` that describes them: a nested table of only those fields
is written whole, in its parent's call or in one of its own, and a vector of
such tables in one call. A nested table whose fields of fixed size, if any,
are followed only by required numeric arrays is written in one call too,
`TableWriter.write_array_table()`, from a `FixedFields` that also names the
type of each array's elements. The runtime pads the arrays as it writes them,
so their elements can be of any sizes in any order. A table whose offset type
differs from a parent's is written in one call as well, under every parent,
when it's one of those two: `TableWriter.write_table_with_offset_type()` or
`write_array_table_with_offset_type()`, which take the offset type from the
layout of its `FixedFields` and check the table's length against it. Any
other such table is written between
`TableWriter.start_table_with_offset_type()` and
`end_table_with_offset_type()`. Every table has `field_values()`, which reads its
fields' values into a tuple, `<Name>FieldValues`, each as its getter returns
it, but a nested table's: its values, in place of it when they're all of
fixed size, and in a tuple of their own otherwise. It reads the leading fields of fixed size in
one call, and the others after them in the same call, nested tables'
included, or every field through the getters when the table's offsets
aren't the ones that its writer writes, so that its values and errors are
the getters'. A table whose vectors are of tables of only those fields also
has `fields()`, which reads them into the `TypedDict` that it's written
from, with the items of its vectors and arrays of structs. A message of
scalars, strings, arrays and vectors of tables of fixed size without
structs has `serialize_values()`, which writes it from its values as
positional arguments, each vector's as its items' values, as its view's
`field_values()` reads them. A struct of scalars has
`read_values()`, `read_array_values()` and `serialize_values()`, which do
the same for its values without creating its dataclass. A message of only
fields of fixed size, and a string after them, is written in one call into
bytes of its own, which its `serialize()` and `serialize_values()` return
rather than a view of a writer's, through the runtime's
`TableWriter.write_fields()`. Every message has a static
`read_values(data)`, which reads its values as `field_values()` does without
creating a reader: those of a message of only such fields in one call,
through `TableReader.read_fields()`. A view of a vector
has `field_values()`, which reads every item's values, at once when the
table is of fixed size, `iter_field_values()`, which iterates over them,
reading each item when it reaches it, and `item_field_values(index)`, which
reads one item's, and a vector of tables of fixed size `fields()`. A view of an array
of structs of scalars has `field_values()`, `iter_field_values()`, which
iterates over their values, and `item_field_values(index)`. Go's messages
and tables have `Fields()`, which reads every field at once into the
`<Name>Fields` that writes it. It reads them in one function rather than a
getter's call for each field, nested tables and the items of vectors
included, and where a read fails, it reads them again through its getters,
for the error of the first field that fails. A table has none when a vector
of it holds tables that allocate when they're read whole, with arrays,
arrays of structs or vectors, which corrupted offsets could lead every item
to, so that what `Fields()` allocates stays in proportion to the bytes; no
table that holds itself has one. Go lays out the same fields itself, at positions that
the generator works out, since Go's compiler keeps a sizer's and a writer's
fields in memory at every call: its sizer and writer take a table's leading
fields of fixed size together, and a nested table of only those fields
whole, and a message of only those fields and a string after them is
written into the bytes that the runtime's `AppendTable()` returns, without a
sizer and a writer. A nested table whose fields of fixed size, if any, are
followed only by required numeric arrays of non-increasing element size has
constant padding, so its writer reserves it once too, for a length that it
adds up from the arrays', and writes each array's elements with the runtime's
`PutElements()`. `ArrayTail` in `src/generate/fixed.rs` works out which tables
those are, and their padding, for Go, C# and Swift. All three reserve the
table with its own offset type, even when its parent uses another. They
use the ordinary field setters if the table's offsets, fixed fields, padding
and array counts already exceed that type's limit with every array empty.
In Go, a message without a header can end in 2 to 32 required strings after
zero or more fixed fields at any offset width. The writer counts their bytes
together and writes their offsets, counts and bytes in a loop. The limit
bounds the string headers on the stack to 512 bytes on 64-bit hosts.

C++ also writes fixed fields and a trailing string whole, each field at a
constant position, without a sizer and a writer, into new bytes or, from
`serialize_into()`, the start of the given bytes, which the runtime's
`room_for_table()` checks hold it, and copies the string with its
`copy_bytes()`, as `TableWriter` copies a string. A nested table of only those fields has a
`SIZE` and a `to_bytes()`, with which such a message writes it, and with
which the runtime's `TableWriter::set_fixed_vector()` writes a vector of
them, one table after another, after checking once that the table has room
for them all; its sizer adds the vector's tables at once with
`add_fixed_vector()`. Rust writes
such a message whole too, into the bytes that the runtime's
`TableWriter::table_bytes()` returns with its header, and its nested tables
of only those fields have a `SIZE` and a `to_bytes()` too. The sizer counts
all items of a vector of them at once. For items of up to 128 bytes,
`TableWriter::set_fixed_vector()` reserves the ends and the tables together
and writes each `to_bytes()` result into its slot. For larger items the
writer copies each table and records its end separately.
TypeScript and JavaScript also write such a message whole. The runtime's
`newTableBytes()` supplies bytes with the header in place. For a fixed-size
nested table such as `Pair`, the parent reserves `PAIR_SIZE` bytes and
calls `writePairAt()` at their offset. The parent's sizer adds the size
of all items in a vector of pairs at once. The writer reserves the items
of a vector or the structs of an array together and writes them in place.
For a run of at least 128 bytes, the writer uses a `DataView`. That makes
each scalar faster to write and pays for the cost of making the view.

For example, `serializeDocument()` encodes the message's own strings once,
into scratch space shared by the runtime. Each run of consecutive strings
includes the counts that the table stores. `addStringRun()` records where
a run goes, `copyScratchStrings()` moves it, and `reserveStringRun()`
advances the writer. A message written whole encodes just the UTF-8 of its
final string and writes the count separately. If the strings could take
more than 64 KiB, or a getter serializes another message and takes the
scratch space, the serializer counts the strings first and then encodes
them into the table.

A message that holds vectors of strings, directly or in a nested table,
uses `withStringScratch()` and `stringScratchWriter()`. Its sizer encodes
the vectors after the message's own strings, with counts and ends. It
counts the first vector that might exceed the remaining space and every
vector after it. The writer copies the encoded vectors in order as long
as the scratch space still holds them and the caller supplies the same
arrays. If a getter supplies a different array, the writer encodes that
vector and all subsequent vectors into the table. Both paths write the
same bytes and report the same errors.

C# writes such a message whole too, into the bytes that the runtime's
`TableWriter.CreateTableBytes()` returns with its header, once its string's
length in UTF-8 is known, and a nested table of only
those fields with its fields' `PutTo()`, at constant positions in the bytes
that the runtime's `TableWriter.ReserveTableBytes()` reserves for it, whose
length its parent's sizer adds with `TableSizer.AddTableBytes()`, for every
item of a vector of them at once. For items of up to 128 bytes,
`ReserveFixedVector()` reserves the ends and the tables together. The
writer asks the JIT to inline the item's `PutTo()` so it can see which
stores fit. For a table with many such vectors, the serializers share one
loop per item type to limit the size of the compiled methods. The generator
counts one item and its end in the parent's offset type per eligible
vector and shares the loops at 256 bytes in all. Larger items keep their
per-item reservations.
Where a message isn't written whole, as `SerializeInto()` never writes one,
its first fixed fields, when there are two or more, are written with a
private `PutTo()` into the bytes that `TableWriter.ReservePrefix()` returns,
at constant positions, which the JIT inlines to drop the bounds checks.
A nested table whose fixed fields are followed only by required numeric
arrays of non-increasing element size has constant padding. Its `WriteTo()`
reserves it whole and calls `TableWriter.WriteArray()` for each array at
the position that the previous one returned, with the table's offset type
when that's `uint8` or `uint16`, whatever offset types its parents have. A
table whose parent has another offset type still checks its length with a
sizer of its own, which adds its bytes in the same calls. A table with an
optional field, an array of bools or increasing element alignment keeps the
field-by-field array writes, and so does one that is longer than its offset
type addresses while its arrays are empty, which no writer can write.
Java writes a vector of tables of only fixed fields in one call, the
runtime's `TableWriter.setFixedVector()`, to which it passes the table's
`writeItems()`. That loops over the items once, and writes each at the
positions that the schema fixes in the writer's bytes, with `VarHandle`s, as
a struct writes itself, and then its end. The sizer adds the table's `SIZE`
for every item at once, with `addFixedVector()`. The loop is in the generated
code, rather than in the runtime with a call for each item, so that the JIT
compiles it for one type of item: a shared loop was slower than writing the
items field by field once a program wrote vectors of several types.
Items longer than 1,024 bytes are written field by field to keep the extra
`write()` within `HotSpot`'s default compilation limit. With uint32 offsets,
at most 204 fields fit in that space. Narrow offsets allow more fields, so
to limit class size and JVM warm-up time the generator also writes an item
field by field if it or any table nested in it has narrow offsets and more
than 128 fields.
`writeItems()` writes each end in the offset type of the table that holds
the vector, and an item's `write()` each offset in the item's own, so a
vector is written this way whatever the offset types of its parent, of its
items and of the tables nested in them are. If tables of two offset types
hold vectors of the same item, they write it field by field because its one
`writeItems()` can only write ends of one width.
A C# message's `Serialize()` encodes the message's own strings once,
as [C#'s strings](#c-strings) describes, rather than counting their UTF-8
for the table's length and then encoding them. Each nested
table has an `ALIGNMENT`, which its parent pads it to: the largest alignment
of its arrays and nested tables. Structs are read and written whole, and
arrays of
them are read into a struct each, and written from them into one run of
bytes. A versioned message's reader fails with the runtime's decode error
when the bytes are in another version.

A table with an optional field is written field by field, and a table with
a field that may be missing isn't read whole, as
[optional fields](#optional-fields) describes.

| Target     | Files                                    | Messages and tables                                                      | Structs                                              |
| ---------- | ---------------------------------------- | ------------------------------------------------------------------------ | ---------------------------------------------------- |
| TypeScript | `<schema>.ts`, in kebab-case             | Lazy views and functions that read and write fields                     | Eager values and functions to write at any offset   |
| JavaScript | `<schema>.js`, an ES module with `JSDoc` | As in TypeScript, with `@typedef`s of their fields                       | As in TypeScript                                     |
| Python     | `<schema>.py`                            | Classes, written from `TypedDict`s of their fields as keyword arguments  | Frozen dataclasses, read and written with `struct`   |
| Java       | `<package>/<Name>.java`                  | Final classes, written from a nested `Fields` record                     | Records, read and written in place with `VarHandle`s |
| Rust       | `<schema>.rs`                            | `Copy` views that borrow strings and arrays, written from `<Name>Fields` | Plain structs, read and written as arrays of bytes   |
| Go         | `<package>.go`, a package of its name    | Readers that hold their bytes, written from `<Name>Fields` structs       | Plain structs, read and written at fixed offsets     |
| C++        | `<schema>.hpp`, a header of C++23        | Views of their bytes, written from aggregates, `<Name>Fields`            | Aggregates, read and written at their offsets        |
| Swift      | `<schema>.swift`                         | Nonescapable views of their bytes, written from `<Name>Fields` structs   | Structs, read and written at their offsets           |
| C#         | `<Schema>.cs`, of C# 14 for .NET 10      | `readonly ref struct`s over a span, written from `<Name>Fields` records  | `readonly record struct`s, read and written as spans |

A table's getter of a vector or an array of structs returns a view of its
items, which reads an item only when it's asked for, as [Views](#views)
describes, and a caller that wants every item at once collects the view, as
with `iter().collect()` in Rust or `to_vector()` in C++. Every target uses the
[same bounds](https://github.com/snovader/tafla/blob/main/SPEC.md#reading-nested-tables)
for a vector's items, even where a corrupted item's offsets lead past its
end. Each struct writes an array of them with `serializeArray()`,
`serialize_array()` or `array_to_bytes()`.

### TypeScript and JavaScript exports

Import the operations you need. A bundler can discard each unused
function, class and constant independently. When upgrading, regenerate
the modules and use a matching `tafla` runtime.
For example, the following exports replace the former static members of
the classes in `shapes`.

| Operation | Import and call |
| --- | --- |
| Write a message to new bytes | `serializeDocument(fields)` |
| Write into a buffer | `serializeDocumentInto(fields, bytes)` |
| Read every field | `readDocument(bytes)` |
| Read selected fields | `new Document(bytes)` and its getters |
| Inspect the header | `versionOfDocument(bytes)` and `DOCUMENT_FORMAT_VERSION` |
| Read a nested table | `readColumns(reader, position)` |
| Write a struct or an array of structs | `serializeSample(fields)` or `serializeSampleArray(items)` |
| Read or write a struct in place | `readSample(bytes, offset)` or `writeSampleAt(bytes, offset, fields)` |
| Find a struct's size and alignment | `SAMPLE_SIZE` and `SAMPLE_ALIGNMENT` |

A whole-message reader is available for each message with `fields()`.
It checks the same bounds and versions as the view and reads nested
values directly, without constructing generated views. For one to eight
required scalars and strings in the default layout it reads offsets and
values from the bytes without creating a runtime reader either. A struct
read defaults to offset zero.

`versionOfDocument(bytes)` reads just the version slot, even for a
version that `Document` can't read. An application can import it alone
to choose a reader without bundling the readers for every version.

When a fixed table's offset type differs from its parent's, pass its
end as the third argument to its reader, as in `readPair(reader, position,
end)`. Omit the end only where the schema lets the table read to the end of
the reader's bytes. A table used both ways accepts both forms.

Constants put an underscore before each capital after the first. For
example, `ItemList` gives `ITEM_LIST`.

The generator emits some functions, such as `writePairItemsAt`, only
when the schema needs them. Adding a declaration never renames an
existing export. The generator reserves operation endings even when
only one name is present.

- If a name ends in `Into` or `Array`, its serializer for new bytes takes
  a trailing underscore. `serializeRowInto(fields, bytes)` writes a `Row`
  into a buffer. `serializeRowInto_(fields)` writes a `RowInto` to new
  bytes. Likewise, `serializePairArray(items)` writes an array of `Pair`
  and `serializePairArray_(fields)` writes one `PairArray`.
- If a name ends in `At` or `View`, its function for writing through a
  writer takes a trailing underscore. For example,
  `writePairAt_(writer, fields)` writes a `PairAt` and
  `writePairView_(writer, fields)` writes a `PairView`.
- If a name ends in `Items`, its byte-offset writer takes an underscore
  before `At`. `writePairItems_At(bytes, offset, fields)` writes one
  `PairItems`, `writePairItemsAt(bytes, offset, items)` writes a run of
  `Pair` and `writePairItemsAt_(writer, fields)` writes a `PairItemsAt`.

The private helpers for nested tables use `_InPlace` and `_Within`.
For example, the reader for a table named `RowWithin` is always
`readRowWithin`.

The instance method `fields()` reads every field of a message or table into
the `<Name>Fields` that it's written from, including nested tables and the
items of its vectors and arrays of structs. A view's `fields()` reads every
item's fields.

One call reads each nested table once and allocates in proportion to the
bytes. A table has `fields()` only when its vectors hold tables of scalars,
structs and such tables. An item that holds a string, an array or a vector
would read it again for each item that corrupted offsets point at it. A
recursive vector could point back at itself. The view of an array of structs also
has a getter of each field of its structs, such as `triples.value(i)`, which
reads that field of struct `i` without creating the struct; one named after
the view's own members, `length`, `get` or `fields`, takes a `_`. The view of
a vector has none, since each would find the item again, which takes longer
than finding it once for `get(i)`.

In TypeScript and JavaScript, the view and the functions that need a layout
share a private module constant. tafla-gen checks the options before
emitting the call to `schemaLayout()`. The helpers that open a reader or
construct a sizer accept this layout, so a reader's bundle can omit the
option checks and build errors of `TableLayout.create()`.

A nested table that needs its own reader also exports a `TableLayout`.
For example, importing `Batch` alone lets a bundler drop `PAGE_LAYOUT`
even though `Batch` reads pages with a different offset type. Importing
both keeps two layouts for `Page`, one for the reader and one with the
public API, including `withVersion()`.

For tafla's own runtime, the initializer is marked `/* @__PURE__ */` so a
bundler can drop an unused layout, even a property read such as
`TableLayout.DEFAULT`. With a custom `--runtime`, the generator still
uses that module's `TableLayout.DEFAULT` and `TableLayout.create()` for
every layout and leaves them unmarked, since they can have side effects.

`yarn package:check` measures minified consumers of `schemas/shapes.tafla`
against a bundle that keeps every export. With Rolldown 1.6, the shares
round to the same percentages for both targets. Reading and writing a
`Sample` takes 5%, a `Point` 36% and a versioned `Document` 61%. Reading
alone takes 10% for `Point` and 24% for `Document`. Reading just the
version takes 3%. For `ItemList`, a whole-message read takes 15%,
a view 17% and both together 18%.

### Enums

Each enum is declared before the messages, tables and structs, with its
values in the order of the schema and their documentation. Where a language
has a type that holds any integer of the enum's type at no cost, the getters
of a field of the enum return it and its fields take it; elsewhere they
return the integer, as they do for a field of that type, and the enum holds
the values as constants of it. Arrays of an enum are those of its integer
type in every language, the views in place that a field of that type
returns, since no language reads a run of integers as a run of another
type without a copy. Nothing checks that an integer has a name: a value
that the enum doesn't name reads as itself.

| Target                 | Enum `Priority: int8`                                                 | Value `high`              | A field of the enum          |
| ---------------------- | --------------------------------------------------------------------- | ------------------------- | ---------------------------- |
| TypeScript, JavaScript | A frozen object, and a type of its name, an alias of `number`         | `Priority.High`           | `Priority`, that is a number |
| Python                 | A class of `enum.IntEnum`                                             | `Priority.HIGH`           | `int`, which a member is     |
| Java                   | A final class of constants, in a file of its own                      | `Priority.HIGH`, a `byte` | The integer's type, `byte`   |
| Rust                   | `pub struct Priority(pub i8)`, `Copy`, `Eq`, `Ord` and `Hash`         | `Priority::HIGH`          | `Priority`                   |
| Go                     | `type Priority int8`                                                  | `PriorityHigh`            | `Priority`                   |
| C++                    | `enum class Priority : std::int8_t`                                   | `Priority::high`          | `Priority`                   |
| Swift                  | A `RawRepresentable` struct of its `rawValue`, `Hashable`, `Sendable` | `Priority.high`           | `Priority`                   |
| C#                     | `enum Priority : sbyte`                                               | `Priority.High`           | `Priority`                   |

A value in upper case or `PascalCase`, or after its enum's name as in Go,
can't be a keyword. C++ gives a value named after one of its keywords, or
after a macro that a field takes a `_` after, a `_`, as `class_` and
`linux_`, and Swift escapes a value's name as a field's, as `` `class` ``
and `self_`. In Python, a field of an enum is an `int`, which a member is,
so a struct written from members holds them as given, and one read from
bytes holds integers; the generated code never calls the enum, which would
reject an integer that it doesn't name.

In TypeScript and JavaScript, the call that freezes an enum's object is
marked with a `/* @__PURE__ */` annotation, as a message's layout is, so a
bundler leaves out an enum that a consumer doesn't read. Freezing the object
has no side effects whichever `--runtime` the code imports, so the
annotation is always there.

### Views

In TypeScript and JavaScript, an array of multibyte scalars such as
`values: [float32]` has `valuesView()` beside `values()`. This also applies
to enums with a multibyte integer type. Use the view for the number of
elements or a few reads without copying the array, even when the bytes
are unaligned. Use the typed array from `values()` for a scan.

```ts
const values = message.valuesView();
if (values != null && values.length() > 0) {
    return values.get(values.length() - 1);
}
```

Both getters return `undefined` for an absent field. A present empty array
has a view of length zero. The view checks that the entire array fits when
it's created and throws `DecodeError` if it doesn't. Its `get(index)`
throws `RangeError` for a non-integer or out-of-range index. It keeps its
reader alive, so take a new view after rewriting the bytes.

A view of a vector or an array of structs reads an item only when it's asked
for: a `<Table>Vector` or a `<Struct>Array`, which the generated code
declares for each table that a vector holds and each struct that an array
holds. The field's getter returns it. A view finds item `i` without reading the
others. In an array the item starts at `i` times its struct's size. In a
vector the count and the ends give the item's start and end. A table with
its parent's offset type reads in place within its parent's bytes. With a
different offset type, its reads, including those of any nested tables, stop
at the item's end. The same view can serve both kinds of parent.

When it's made, it checks that the bytes hold the vector's count and an
end for each item, or the array's structs, so that its length is never more
than the bytes can hold. It reads each item when it's asked for, which fails
with the decode error if the item's bytes are corrupt. So a getter that
returns a view succeeds although an item's bytes are corrupt, and the item
fails when it's read. In TypeScript and JavaScript, an array of structs
checks an index only by reading within its bytes, so an index outside the
array throws `DecodeError`, which is a `RangeError`, and the index must be an
integer. A Go `<Struct>Array` also returns all of its structs at once, as the
runtime's `ArrayView` returns arrays: `AsSlice()` in place, where the struct
lies in memory as its bytes do, without a bool or a float16, and the bytes are aligned to
it on a little-endian host, and `Slice()` in place where it can, and
otherwise a copy. The writer copies an array of such structs at once on a
little-endian host, whatever the bytes' alignment.

Since a view reads an item without the items before it, it reads an item
that corrupted ends start at the vector's count, where reading every item in
order fails at an item before it. Such an item can hold itself,
when its table holds a vector of its own type, as
[SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md#validation)
describes, so a caller that walks a tree recursively through views bounds
how deep it walks.

| Target                 | Length                | Item `i`                                                                                    | Every item                                             |
| ---------------------- | --------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| TypeScript, JavaScript | `length()`            | `get(i)`, or a `RangeError`, a `DecodeError` outside an array of structs                    | A loop of `get(i)`, or `fields()`                      |
| Python                 | `len(view)`           | `view[i]`, from the end if `i` is negative, or an `IndexError`                              | `for item in view`, which reads every item's end first |
| Java                   | `size()`              | `get(i)`, or an `IndexOutOfBoundsException`: a view is a random-access, unmodifiable `List` | `for (var item : view)`, reading each item's end once  |
| Rust                   | `len()`, `is_empty()` | `get(i)`, or `None`, as a `Result` for a vector's table                                     | `iter()`, which reads each item's end once             |
| Go                     | `Len()`               | `Get(i)`, with an error for a vector's table, or a panic past the end, as indexing a slice  | `range view.All()`, which reads each item's end once   |
| C++                    | `size()`, `empty()`   | `get(i)` of a vector, `at(i)` of an array, or a `std::out_of_range`                         | `for (auto item : view)`, reading each item's end once |
| Swift                  | `count`, `isEmpty`    | `view[i]`, which throws for a vector's table, and stops the program past the end            | `for i in view.indices`, or `Array(view)` of structs   |
| C#                     | `Count`               | `view[i]`, or an `ArgumentOutOfRangeException`, from a `ref struct` view                    | `foreach (var item in view)`, reading each end once    |

A view creates the reader of each item that it reads, but not those of the
items it skips, nor an array of them. TypeScript's views aren't iterable,
since a loop of `for...of` over them took twice as long as a loop of `get(i)`
in V8. The comparison suites time reading the last item and every item
through views, against `TableReader` by hand.

Java's getter of an array of scalars returns a copy, a Java array, where the
other targets return the array in place. So beside it, `<field>View()`
returns the runtime's read-only, little-endian view of the elements in place,
such as a `java.nio.FloatBuffer`. Unsigned elements are in the signed type of
their size, with the same bits, such as a `uint32[]` in an `IntBuffer`, which
`Integer.toUnsignedLong()` widens.

```rust
# mod shapes {
#     include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/shapes/rust/shapes.rs"));
# }
use shapes::{ItemFields, ItemList, ItemListFields, PairFields};

let item = |value| ItemFields { value, pair: PairFields { first: 0.5, second: 1.5 } };
let bytes = ItemListFields { items: &[item(1.0), item(2.0), item(3.0)] }.serialize()?;

let items = ItemList::new(&bytes).items()?; // an ItemVector
let last = items.get(items.len() - 1).ok_or("no items")??; // reads the last item alone
assert_eq!(last.value()?, 3.0);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Field names that are keywords in a target take a `_` after them, such as
`class_` in Python and Java, or are raw identifiers, such as `r#type` in Rust,
or escaped, such as `` `class` `` in Swift, where `self` takes a `_`, since
an initializer's parameter of its name would hide the instance.
So do names that would clash, in a target, with a member that the generated
code defines or inherits, or with a local that it reads fields beside, such as
`constructor_`, `toString_` and `fields_` in TypeScript, `serialize_`, `int_`, `bool_`
and `version_of_` in Python, `hashCode_` and `serialize_` in Java, `new_` and
`version_of_` in Rust, `MarshalBinary_` in Go, as Go exports every name of a
schema in `PascalCase`, which keywords don't clash with, `serialize_` in
Swift, and `serialize_`,
`serialize_into_`, `size_`, `write_`, `read_`, `to_bytes_` and `version_of_`
in C++, `Serialize_`, `Size_`, `Write_`, `ToString_` and `VersionOf_` in C#,
whose `PascalCase` names keywords don't clash with either, and where a field
named after its own definition or its definition's fields, such as `point`
in `Point`, takes a `_` too, since C# reserves a type's name for its
constructors, and C++, which also
renames macros in `snake_case`: the C standard library's, such as `errno_`,
those that compilers predefine outside strict ISO modes, such as `linux_` and
`unix_`, and `min_`, `max_`, `major_` and `minor_`, which glibc's and Windows'
headers define. So do the names of the Go methods whose signatures `go vet`
checks, such as `Format_`. So does `then` in TypeScript and JavaScript, since a
`then()` method would make a reader a thenable, which `await` calls and never settles. `MEMBERS` in each
target's generator lists them; other targets keep the name.

A schema may name a declaration `DataView` or `Float16Array`, or a struct
after a typed array, such as `Uint8`, whose array's view is a `Uint8Array`. In
TypeScript and JavaScript, the module declares and exports such a class or
enum by its name, and refers to the built-in that it hides through
`globalThis`, as `globalThis.Uint8Array`.

Each target's code is formatted as its formatter in this repository leaves
it: oxfmt for TypeScript and JavaScript, Ruff for Python, rustfmt for Rust,
gofmt for Go, clang-format for C++, swift-format for Swift, and
`dotnet format` for C#, with Java at 100 columns. Every target writes a
schema's docs as they are, line by line, which gofmt also reformats where
`go/doc/comment` parses them otherwise: indented lines, as code or lists,
two backticks or single quotes, as “ and ”, runs of blank lines, a line
alone between paragraphs, as a heading, and link definitions before other
text. Go generated from such docs needs gofmt to pass `gofmt -l`. Go's files start with the comment that Go's
tools take as generated code, `// Code generated ... DO NOT EDIT.`, and C#'s
with an `// <auto-generated>` header, which keeps the analyzers and
`dotnet format` of the projects that compile them off them; this repository
checks them with its own, as `csharp/README.md` describes.

A TypeScript or JavaScript module is named after the schema's file name in
kebab-case, as those languages name modules: with a `-` for each `_`, and
its other characters as they are, such as `point-cloud.ts` of
`point_cloud.tafla`. With the schema above, from `schemas/shapes.tafla`, the
generated code reads and writes a document like this:

```ts
import { readDocument, serializeDocument, Document } from './shapes.ts';

const bytes = serializeDocument({
    x: 1.5,
    y: 2,
    name: 'a',
    columns: { base: 0n, keys: [1, 2], a: [0.5, 1.5], b: [2.5, 3.5] }
});
const fields = readDocument(bytes); // checks the version and reads all fields
const document = new Document(bytes); // checks the version, defers field reads
document.columns().a(); // a Float32Array
```

```python
from shapes import Document

data = Document.serialize(
    x=1.5,
    y=2,
    name="a",
    columns={"base": 0, "keys": [1, 2], "a": [0.5, 1.5], "b": [2.5, 3.5]},
)
document = Document(data)  # checks the version
document.columns().a()  # a memoryview of floats
```

```java
var columns = new Columns.Fields(
    0, new long[] {1, 2}, new float[] {0.5f, 1.5f}, new float[] {2.5f, 3.5f});
byte[] bytes = Document.serialize(new Document.Fields(1.5, 2, "a", columns));
var document = new Document(bytes); // checks the version
document.columns().a(); // a float[]
document.columns().aView(); // a FloatBuffer of the bytes
```

```rust
# mod shapes {
#     include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/shapes/rust/shapes.rs"));
# }
use shapes::{ColumnsFields, Document, DocumentFields};

let columns = ColumnsFields { base: 0, keys: &[1, 2], a: &[0.5, 1.5], b: &[2.5, 3.5] };
let bytes = DocumentFields { x: 1.5, y: 2.0, name: "a", columns }.serialize()?;

let document = Document::new(&bytes)?; // checks the version
assert_eq!(document.columns()?.a()?.to_vec(), [0.5, 1.5]); // from an ArrayView<f32>
# Ok::<(), Box<dyn std::error::Error>>(())
```

```go
bytes, err := shapes.DocumentFields{X: 1.5, Y: 2, Name: "a", Columns: shapes.ColumnsFields{
	Base: 0, Keys: []uint32{1, 2}, A: []float32{0.5, 1.5}, B: []float32{2.5, 3.5},
}}.MarshalBinary()

document, err := shapes.NewDocument(bytes) // checks the version
columns, err := document.Columns()
a, err := columns.A() // a tafla.ArrayView[float32] of the bytes
```

```cpp
#include "shapes.hpp"

const std::vector<std::uint32_t> keys{1, 2};
const std::vector<float> a{0.5F, 1.5F};
const std::vector<float> b{2.5F, 3.5F};
const auto bytes = shapes::DocumentFields{
    .x = 1.5, .y = 2, .name = "a", .columns = {.base = 0, .keys = keys, .a = a, .b = b},
}.serialize();

const shapes::Document document(bytes);  // checks the version
document.columns().a();  // a tafla::ArrayView<float> of the bytes
```

```swift
let fields = DocumentFields(
    x: 1.5,
    y: 2,
    name: "a",
    columns: ColumnsFields(base: 0, keys: [1, 2], a: [0.5, 1.5], b: [2.5, 3.5])
)
let bytes = try fields.serialize()

let all = bytes[...]
let document = try Document(all.span.bytes)  // checks the version
let a = try document.columns.a  // an ArrayView<Float> of the bytes
```

```csharp
using Shapes;

byte[] bytes = new DocumentFields
{
    X = 1.5,
    Y = 2,
    Name = "a",
    Columns = new() { Base = 0, Keys = new uint[] { 1, 2 }, A = new[] { 0.5f, 1.5f }, B = new[] { 2.5f, 3.5f } },
}.Serialize();

var document = new Document(bytes); // checks the version
ReadOnlySpan<float> a = document.Columns.A; // in place, on a little-endian host
```

Rust's getters are `#[inline(always)]`, as the runtime's reads that they
call are, so that a release build reads each field where its getter is
called, as `TableReader`'s getters do by hand, rather than calling the getter
and returning its `Result` through memory, as LLVM did with `#[inline]` where
a function called several. Their `impl` blocks allow clippy's pedantic
`inline_always`.

C++'s namespace is the schema's file name, or `--package`'s, each of whose
names takes a `_` for a run of other characters than ASCII letters and
digits, starts with `schema_` when it doesn't start with a letter, and takes
a `_` after a keyword or a macro's name, such as `EOF_`, so that it's never a
name that C++ reserves. Its fields
structs view their strings, arrays and items as `std::string_view`s and
`std::span`s, which must outlive `serialize()`. A reader of a table nested in
a message holds the bytes from the table's start, 16 bytes on a 64-bit host,
and reads its offsets at constant positions from there, so the positions of
its decode errors count from the table's start too, as a vector item's do.
Its parent's getter throws a `tafla::DecodeError` if the table's offset leads
past the bytes, through the runtime's `TableReader::get_table()`.
It also has a default constructor, of no bytes, whose getters throw a
`tafla::DecodeError`, so that `to_vector()` of a vector's view can size its
`std::vector` before reading the items into it.

Keep the bytes alive while using a C++ reader or a view from it. With
`__cpp_range_based_for >= 202211L`, a range-based `for` keeps the temporary
bytes in its range expression alive through the loop. This loop reads the
tags of `all_types::StringVectorsFields fields` from `schemas/all_types.tafla`.

```cpp
for (const auto tag : all_types::StringVectors(fields.serialize()).tags()) {
    // Use tag here, or copy it into a std::string to keep it.
}
```

Saving `tags()` in a variable instead doesn't extend the bytes' lifetime.
In that case, or on an older compiler, save `fields.serialize()` first.

Swift's messages and tables are nonescapable views of a `RawSpan`, as the
runtime's `TableReader` is, so the compiler keeps them, and the arrays and
views that their getters return, within the lifetime of the bytes that
they're read from. Their getters are throwing properties, which throw a
`DecodeError`, and a nested table's getter returns its view, so that
`try document.columns.a` reads an array of a nested table. Swift 6.2 to 6.4
declare such views with the experimental feature `Lifetimes` and the
attribute `@_lifetime`, so the target that holds the generated code enables
the feature, as `swift/Package.swift` does for the example schemas' modules,
and code that only uses the views, in other targets, needs nothing:

```swift
.target(
    name: "Schemas",
    dependencies: [.product(name: "Tafla", package: "tafla")],
    swiftSettings: [.enableExperimentalFeature("Lifetimes")]
)
```

A schema's types are declared at the top level of its module, so two schemas
that declare the same name, such as `Point`, generate code for a module each.
The views' initializers, getters and subscripts, and structs' readers, are
`@inlinable`, as the runtime's getters are, so that a release build inlines a
read into the module that calls it, rather than calling into the generated
module for each field. The getters, a versioned message's initializer and a
vector's subscript are `@inline(__always)`, as the runtime's reads are, so
that the optimizer inlines them whatever their size before the caller's
layout makes them small. A message's `layout` is a computed property, built
where it's read rather than stored, and a view holds its bytes and makes its
reader in each getter, so that the inlined getters know its offset type, even
in a function that takes the view as a parameter. The views and structs are `@frozen`, so that the code compiles
with library evolution too, as a binary framework's does.
A message's `<Name>Fields` writes it with `serialize()`, which sizes it with
the runtime's `TableSizer` and writes it with its `TableWriter`. For a vector
of fixed-size tables, the sizer counts all items in one call. Each item's
`write(to:at:)` writes its fields at the offsets known from the schema.
It's `@usableFromInline` so an inlinable parent can call it. A nested table
that ends in numeric arrays whose padding the schema fixes, which `ArrayTail`
works out, is reserved whole with the runtime's `writeArrayTable()`, for a
length that its `write(to:)` adds up from the arrays', in a statement for
each: Swift's type checker took some 6 s for one expression of 8 arrays. The
fields before the arrays are stored at the offsets known from the schema too,
and each array where the one before it ends. A table of any offset type is
written so: the offsets and counts stored are as wide as its own, which each
array's store names, and the sizer checks the length of a table whose offset
type differs from a parent's between its `startTable(fields:offsetType:)` and
`endTable(_:)`. A nested table's `write(to:)` is
forced inline into its parent's, with `@inline(always)` from Swift 6.3, which
makes it `@inlinable` too, and `@inline(__always)` in Swift 6.2, so that the
message's layout is a constant in the writes of the tables nested in it,
rather than loaded from the writer at each field. Its `add(to:)` is forced
inline too if it's a variable-size vector item or a table nested in such an
item. This applies at every call to the method, even where the same table
occurs once. For tables only ever sized once, the optimizer decides. Forcing a
document's columns inline made its serialization some 5% slower, before their
arrays were reserved together. A table that holds itself, or whose methods
write more than 8 fields with those of the tables inlined into them, is left
to the optimizer, so the code of deeply nested tables grows linearly. A vector
of fixed-size tables counts as one field because its item writer isn't forced
inline. A struct reads itself from the start of bytes with `init(_:)`, writes
itself with `serialize()` and writes an array of structs with
`serializeArray(_:)`.

C#'s namespace is `--package`, or the schema's file name in `PascalCase`:
its runs of ASCII letters and digits, each from a capital letter, after
`Schema` when it doesn't start with a letter, such as `PointCloud` of
`point_cloud.tafla`, which also names its file. A name of `--package` that's
a C# keyword is a verbatim identifier, such as `@event`. The code names the
runtime and the standard library in full, from `global::`, and never names
one of the schema's types where a property of a field could hide it, so that
a field may take the name of any declaration but its own. A message's reader
is a `ref struct` over the `ReadOnlySpan<byte>` that it reads, as the
runtime's `TableReader` is, so it, its nested tables and the views of its
vectors live no longer than the bytes, and `foreach` reads a view without a
collection interface. A reader's default value wraps the runtime's default
`TableReader`, which reads no bytes, so its getters throw a
`DecodeException`, and a view's default value is empty. Its getters are
properties, which read the field each time they're read: a string into a new
`string`, and an array as a `ReadOnlySpan<T>` of the bytes on a little-endian
host. Its fields are a `readonly record struct` with a `required` property of
each field, so that the compiler rejects fields left out, whose arrays,
arrays of structs and vectors are `ReadOnlyMemory<T>`s, which an array
converts into and which are empty by default, and whose nested tables are
their `<Name>Fields`. A struct is a `readonly record struct` with `required`
properties, its `Size` and `Alignment`, a constructor that reads it from the
start of a `ReadOnlySpan<byte>`, and throws a `DecodeException` if the span
is shorter than it, `Write(Span<byte>)`, `Serialize()` and
`SerializeArray()`. The view of an array of structs is a `ref struct` over
its bytes, as an array of scalars is a `ReadOnlySpan<T>`, and its
`ToArray()` reads every struct.

For an array of nonempty structs of equally wide integer or floating-point
scalars, C# gives the struct its wire size and each field its wire offset.
On little-endian hosts, a writer can then copy the structs as bytes, and
`ToArray()` copies the bytes into a new, aligned array. An empty result
may be shared. The wire bytes may be unaligned. Bools, float16s, enums, nested structs, mixed widths and
big-endian hosts keep the field-by-field conversion.

### Writing into reused bytes

In TypeScript and JavaScript, `serializeDocumentInto(fields, bytes)`
writes a document into the start of the caller's bytes and returns the
view that holds it. When a message needs sizing first, the code uses
`TableSizer.writer(bytes)` or `newTableBytes()` for a whole message. The
bytes stay the caller's, so the view, and what's read from it, change when
they're written again, as by the next message written into them. Reusing
bytes saves allocating and zeroing new ones: in Node 27, about 0.2 µs for a
table of a few KB, a third of the write of a document of 100 rows, and 12 µs
for one of 1.2 MB, but nothing for a table of up to 64 bytes. Bytes shorter
than the table throw a `RangeError` before any of them is written.

When the bytes hold the most that the message's fields may take, and its
offset type reaches past that, `serializeDocumentInto()` writes the message
forward with `forwardWriter()`. It allows 3 bytes per UTF-16 code unit, 4
spare bytes, the arrays' elements with the most padding before each, and
the same for nested tables, computed by functions such as `roomColumns()`.
A buffer of a few KiB or 64 KiB can skip counting each string's UTF-8
and the sizer's pass over the fields. In Node 24, 26 and 27, that wrote the
comparison's record in 0.77–0.81 times the time, 16 strings of 8 to 256
characters in 0.55–0.84, vectors of 10 and 100 strings in 0.55–0.71, and the
document of 100 rows in 0.91–0.96, against A/A copies of 0.99–1.03. Shorter
bytes, such as bytes only as long as the table, are written as before, by
a helper that sizes the message first. This path with the
count of the room took 0.98–1.07 times the time. The bytes written are the
same either way, and those past the table keep their values. A message
written field by field reads its fields' getters for the room and again to
write them, and, in bytes without the room, for the sizer and its writer
too, so how many times a getter is read depends on the bytes' length:
getters are to return the same values each time. Bytes that start at an
offset of their `ArrayBuffer` that isn't a multiple of 8 make readers copy
the arrays that are then unaligned, as for any bytes received at such an
offset.

Java's messages also declare `serializeInto(fields, bytes)`, which writes the
message into the start of a `byte[]` that the caller owns, rather than into
new bytes, and returns its length. The bytes after it keep their values. It
throws an `IllegalArgumentException` if the bytes are shorter than the
message, before writing any of them, rather than falling back to new bytes,
so that its result always lies in the caller's bytes. The message stays there
until the bytes are written again, by the next `serializeInto()` too, which
also changes what a reader of them reads. So the caller sends or copies it
first, such as with `out.write(bytes, 0, length)` or
`Arrays.copyOf(bytes, length)`:

```java
var bytes = new byte[1 << 20]; // as long as the longest message
int length = Document.serializeInto(fields, bytes);
out.write(bytes, 0, length);
```

Reusing bytes saves allocating, zeroing and collecting new ones for each
message. In Java's comparison suite, on JDK 25, writing into reused bytes took
34% less time than into new bytes for a document of 1.2 MB, 27% less for one
of 1.3 KB, and 17% less for a record of 60 bytes. Where creating the fields'
values costs more than the bytes, it saves little: 1.5% for a vector of 100
nested tables, and nothing for an array of 100 structs.

C++'s messages declare `serialize_into(bytes)`, which writes the message
into the start of a `std::span<std::uint8_t>` that the caller owns, through
the runtime's `TableSizer::writer(bytes)`, and returns its length, as Java's
`serializeInto()` does. Bytes shorter than the message throw a
`std::invalid_argument` before any of them is written. Arrays are viewed in
place, through `as_span()`, only when the message starts at an address
aligned to 8, as a `std::vector`'s bytes do:

```cpp
std::vector<std::uint8_t> bytes(1 << 20);  // as long as the longest message
const auto length = fields.serialize_into(bytes);
send(std::span(bytes).first(length));
```

On the workloads of C++'s comparison suite, on an Apple M2 Pro with Apple
Clang, writing into reused bytes took 75% less time than into new bytes for the record of 60
bytes, 37% less for the document of 1.3 KB, and 22% less for the array of 100
structs, but only 5% less for the vector of 100 nested tables and 2% less for
the document of 1.2 MB, whose columns' copies take most of its time.

C#'s message fields declare `SerializeInto(byte[] bytes)`, which writes the
message into the start of bytes that the caller owns, through the runtime's
`TableSizer.CreateWriter(bytes)`, and returns its length, as Java's
`serializeInto()` does. Bytes shorter than the message throw an
`ArgumentException` before any of them is written.

### C# strings

A table's length depends on the length of its strings in UTF-8, which .NET
knows only by counting it or by encoding it. A C# message's `Serialize()`
encodes the message's own strings once, into scratch bytes that the runtime's
`StringScratch` keeps for each thread, which gives their lengths, allocates
the table at its exact length, writes every other field straight into it,
and copies the strings in. Strings of adjacent fields lie in the scratch as
they do in the table, each after its count, so one copy writes all of them,
and an optional string that's null takes no bytes there either:

```csharp
public byte[] Serialize()
{
    var room =
        global::Tafla.StringScratch.Room(Key, global::Tafla.OffsetType.UInt32)
        + global::Tafla.StringScratch.Room(Name, global::Tafla.OffsetType.UInt32);
    if (room <= global::Tafla.StringScratch.MaxRoom)
    {
        // The strings are encoded once, into the thread's scratch, and copied into the table
        var strings = global::Tafla.StringScratch.Rent(room);
        var end0 = strings.Encode(0, Key, global::Tafla.OffsetType.UInt32);
        end0 = strings.Encode(end0, Name, global::Tafla.OffsetType.UInt32);

        var sizer = new global::Tafla.TableSizer(3, Entry.TableLayout);
        sizer.AddEncodedStrings(end0);
        sizer.AddUInt32Array(Values.Length);

        var writer = sizer.CreateWriter();
        writer.SetEncodedStrings(0, count: 2, strings.Encoded(0, end0));
        writer.SetUInt32Array(2, Values.Span);
        strings.Return();

        return writer.Bytes;
    }

    // Strings that may take more room than a scratch has are counted, and then encoded
    return SerializeCounted();
}
```

The strings' room in the scratch is the most that their UTF-8 can take, 3
bytes for each UTF-16 code unit, and their counts, which the code adds up
from their lengths without reading them. A thread keeps at most 64 KiB of
scratch, `StringScratch.MaxRoom`, so a message whose strings may take more,
such as one string of more than 21,844 code units, is counted with a
`TableSizer` and then encoded into the table by its `TableWriter`, as
`SerializeInto()` writes every message, and as `Serialize()` wrote every
message before. That is the fields' private `SerializeCounted()`, a method
of its own that the JIT doesn't inline, so that the code of `Serialize()`
holds only the path that nearly every message takes. A field named
`serialize_counted` is the property `SerializeCounted_`. Either way the
bytes and the errors are the same: a null string throws an
`ArgumentNullException`, and a message too long for its offset type a
`BuildException` that names its length, before the table is allocated.

A message's vectors of strings, its own and those of its nested tables and
vectors' items, are encoded into the scratch too, after its own strings, by
a `StringCursor` that `Serialize()` makes there, or with
`StringCursor.Lazy()` for a message without strings of its own, which rents
the thread's scratch only once a vector is encoded. A table that holds
vectors of strings, in itself or in the tables nested in it, takes the
cursor by `ref` in its `AddTo()` and `WriteTo()`, beside the sizer and the
writer: the cursor's `AddStringVector()` encodes each vector whole, with its
count and ends, as the sizer adds it, and after `Rewind()`, its
`SetStringVector()` copies it into the table:

```csharp
internal void AddTo(ref global::Tafla.TableSizer sizer, ref global::Tafla.StringCursor strings)
{
    var parent = sizer.StartTable(2);
    sizer.AddString(Key);
    strings.AddStringVector(ref sizer, Aliases.Span);
    sizer.EndTable(parent);
}
```

Their number is known only as they're added, so the cursor encodes a vector
only if the most that it may take, 3 bytes for each code unit, fits in
what's left of the scratch's 64 KiB, doubling the scratch for it, and the
first vector that may not fit, and every vector after it, is counted and
encoded into the table, as `SetStringVector()` writes it. A nested table's
strings are counted: encoding each into the scratch and copying it took
longer than encoding it into the table. `SerializeInto()` and
`SerializeCounted()` pass a cursor's default value, which counts every
vector, so no method is generated twice. A message that's written while
another is, on the same thread, such as by the `MemoryManager<T>` of a
field's memory, rents a scratch of its own.

### C# buffer writers

A C# message's fields also declare `SerializeTo(IBufferWriter<byte>)`, which
writes the message into the memory of a caller's buffer writer, such as an
`ArrayBufferWriter<byte>` or a `PipeWriter`, advances the buffer writer past
it, and returns its length. It asks the buffer writer for the most bytes
that the message can take, its room, and writes the message forward into
them through the runtime's `BufferWriterTable`, each string encoded once,
straight into the buffer writer's memory, with no `TableSizer` and no
`StringScratch`:

```csharp
public int SerializeTo(global::System.Buffers.IBufferWriter<byte> bufferWriter)
{
    var room =
        19L
        + global::Tafla.StringScratch.Room(Key, global::Tafla.OffsetType.UInt32)
        + global::Tafla.StringScratch.Room(Name, global::Tafla.OffsetType.UInt32)
        + 4L * Values.Length;
    if (room > global::Tafla.BufferWriterTable.MaxRoom)
    {
        // A message whose room is more than an array's is written into new bytes, and copied
        return global::Tafla.BufferWriterTable.Write(bufferWriter, Serialize());
    }

    var table = global::Tafla.BufferWriterTable.Get(bufferWriter, room);
    var writer = table.CreateWriter(3, Entry.TableLayout);
    writer.SetString(0, Key);
    writer.SetString(1, Name);
    writer.SetUInt32Array(2, Values.Span);

    return table.Finish(in writer, 3, Entry.TableLayout);
}
```

The room adds up the header and offsets, each fixed field's size, each
array's length times its items' size and the padding before it, and each
string's `StringScratch.Room()`, 3 bytes for each UTF-16 code unit and its
count, from the fields' lengths without reading the strings. A vector of
strings takes `StringScratch.VectorRoom()`, its ends among it, and a nested
table, or each table of a vector, its internal `MaxByteLength()`, which
adds up its own fields so and its padding. A message that's written whole,
of fixed fields and a string after them, is written as `Serialize()` lays
it out, with `table.Bytes` and `table.Encode()`, and one of fixed fields
alone asks for its length. A message whose room is more than an array
holds, `BufferWriterTable.MaxRoom`, is written into new bytes by
`Serialize()` and copied, with `BufferWriterTable.Write()`, which asks for
its length alone.

The bytes and the errors are those of `Serialize()`, for fields that don't
change while they're written; fields that do may be written otherwise, but
never past the room, as a field that would end past it throws a
`BuildException` of kind `NotAsSized`. A message that's rejected, as too
long for its offset type or for an invalid field, leaves the buffer writer
as it was. The room counts 3 bytes for each code unit, so a message of
ASCII strings asks for about 3 times its length, which a buffer writer that
grows, as an `ArrayBufferWriter<byte>` or a `PipeWriter` does, gives at
once. A buffer writer that can't give it, such as one of a fixed buffer
that's nearly full, throws an `ArgumentException`, even for a message that
its memory would hold, and is left as it was: copy `Serialize()`'s bytes
into it instead, with `BufferWriterTable.Write()`. Fields named
`serialize_to` or `max_byte_length` are the properties `SerializeTo_` and
`MaxByteLength_`.

On an Apple M2 Pro with .NET 10, C#'s buffer writers suite wrote the record
into a kept `ArrayBufferWriter<byte>` in 0.76 of the time that `Serialize()`
took, the document of 100 rows in 0.60, the document of 100,000 rows in
0.20, and tables of 16 strings in 0.55 to 0.88, without allocating, and into
a kept `PipeWriter` in 0.21 to 1.20 of the time, where copying
`Serialize()`'s bytes into it took 1.15 to 1.73, as
`csharp/benchmarks/README.md` describes. Counting the strings first, to ask
for the message's exact length, took 1.34 to 1.56 times as long as asking
for the room, but for the document of 100,000 rows, whose one string is
short.

### Items of the caller's types

In Rust, a `<Name>Fields` takes the items of each of its vectors and arrays
of structs as a slice of any type whose reference converts into the vector's
`<Table>Fields` or the array's struct, with `From`. So a caller writes the
items it holds without collecting them into the generated types first, and
the generated code converts each one as it writes it. Each of these fields
has a type parameter, `T`, `U` and so on in the order of the fields, which
defaults to the generated type, so a slice of that type is taken as before.

A conversion makes a `<Table>Fields` with its own defaults, and so does a
nested table's field, so the vectors and arrays of structs within them take
the generated types. A vector of a table that can hold the vector's own
table again through vectors, such as a tree's children, takes its
`<Table>Fields` only, since its default type would name itself.

```rust
# mod shapes {
#     include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/shapes/rust/shapes.rs"));
# }
use shapes::{ItemFields, ItemList, ItemListFields, PairFields};

/// An item as the application holds it, with its pair's values in place
struct Row {
    value: f32,
    first: f32,
    second: f32,
}

impl From<&Row> for ItemFields {
    fn from(row: &Row) -> Self {
        let pair = PairFields { first: row.first, second: row.second };
        Self { value: row.value, pair }
    }
}

let rows = [Row { value: 1.0, first: 0.5, second: 1.5 }];
let bytes = ItemListFields { items: &rows }.serialize()?; // a slice of Row
let item = ItemList::new(&bytes).items()?.get(0).ok_or("no item")??;
assert_eq!(item.pair()?.second()?, 1.5);
# Ok::<(), Box<dyn std::error::Error>>(())
```

In C++, beside the `<Name>Fields` of a message or table with such vectors or
arrays of structs, which takes spans of the generated types, a template,
`generic::<Name>Fields`, takes each of them as a view of any items that
convert into the vector's `<Table>Fields` or the array's struct:
`std::views::transform()` of the caller's items, say, or a `std::span` of
items that convert themselves. Each has a type parameter, `T`, `U` and so on,
as in Rust, whose default is a span of the generated type. A view knows its
size and can be iterated more than once, since the items are sized before
they're written, which `tafla::ViewOf` checks, so a `std::vector`, which the
fields struct would hold a copy of, fails to compile. The templates lie in
the namespace `generic`, so that their names can't clash with the schema's,
which are `PascalCase`. Their items convert into the plain `<Table>Fields`,
and their nested tables' fields are plain too, so that no template names
another, whose iterators' functions Clang looks up through every type in
their template arguments: tables that held the next one's views twice, as
deep as tables nest, took time that doubled with each level to compile. So
unlike Rust's, they take every vector as a view, a tree's children too,
since their defaults never name themselves.

```cpp
/// An item as the application holds it, with its pair's values in place
struct Row {
    float value;
    float first;
    float second;
};

const std::vector<Row> rows{{.value = 1, .first = 0.5, .second = 1.5}};
const auto fields_of = [](const Row& row) {
    return shapes::ItemFields{.value = row.value, .pair = {.first = row.first, .second = row.second}};
};
const auto items = rows | std::views::transform(fields_of);
const auto bytes = shapes::generic::ItemListFields{.items = items}.serialize();
```

For data held in columns, `std::views::zip_transform` can supply the items
as they're written, without an intermediate vector. Keep the columns alive
through `serialize()`. The view stops at the shortest column, so check the
lengths first if the columns can differ.

```cpp
const float values[]{1, 2};
const float first[]{0.5F, 1.5F};
const float second[]{1.5F, 2.5F};
const auto item = [](float value, float a, float b) {
    return shapes::ItemFields{.value = value, .pair = {.first = a, .second = b}};
};
const auto items = std::views::zip_transform(item, values, first, second);
const auto bytes = shapes::generic::ItemListFields{.items = items}.serialize();
```

TypeScript's and JavaScript's fields are interfaces, which any object with
their properties satisfies, so they take the caller's objects as they are.

In Java, a struct also has a static `write(bytes, offset, ...)` of its
values, unless they take more than 253 of a method's parameter slots, and a
message whose only field is an array of such structs also has
`serialize(count, fill)`, named after `TableBuilder.setVector(count, fields,
fill)`. Its fill writes each struct straight into the table with the static
`write()`, from the items that the caller holds, without creating a record
of each struct and an array of them, such as for a message `Triples` of an
array `items` of `Triple`s of three floats:

```java
var bytes = Triples.serialize(items.size(), (index, bytes, offset) -> {
    var item = items.get(index);
    Triple.write(bytes, offset, item.value(), item.first(), item.second());
});
```

### Optional fields

The getter of an optional field, or of one that a later version or revision
added, returns the language's missing value where the table lacks it, or a
scalar's default, beside a method that tells whether the table holds the
scalar. The fields that a message is written from hold an optional field in
the language's idiom, and a missing value writes it as absent, with the
runtime's `setAbsent()`; a field added `since` a version is required there,
since a writer writes its own version:

| Target                 | A missing string, array, table or struct                                    | A scalar that may be missing    | An optional field to write              |
| ---------------------- | --------------------------------------------------------------------------- | ------------------------------- | --------------------------------------- |
| TypeScript, JavaScript | `undefined`                                                                 | Its default, and `hasX()`       | `x?: T \| undefined`                    |
| Python                 | `None`                                                                      | Its default, and `has_x()`      | `NotRequired[T \| None]`                |
| Java                   | `null`, `@Nullable`, and so does an array's `xView()`                       | Its default, and `hasX()`       | `@Nullable`, a scalar boxed             |
| Rust                   | `Ok(None)`, of a `Result<Option<T>, DecodeError>`                           | `Ok` of its default, `has_x()`  | `Option<T>`                             |
| Go                     | `false` in a comma-ok `(T, bool, error)`                                    | Its default, and `HasX()`       | `tafla.Optional[T]`, as `tafla.Some(v)` |
| C++                    | `std::nullopt`, of a `std::optional<T>`                                     | Its default, and `has_x()`      | `std::optional<T>`                      |
| Swift                  | `nil`, of a `T?`, the nonescapable views too                                | Its default, and `hasX`         | `T?`, `nil` by default                  |
| C#                     | `null` for a string or struct; an empty span or view, or a default reader, which `HasX` tells apart | Its default, and `HasX` | `T?`, not `required`                    |

For a C++ `presence::Record record` from `schemas/presence.tafla`,
`record.origin().and_then(&presence::Point::label)` reads the label of the
origin. A missing origin or label gives `std::nullopt`. A present label,
even an empty one, gives a string view that borrows the record's bytes.
Invalid UTF-8 still throws `tafla::DecodeError`.

A message that reads earlier versions has `FIRST_VERSION`, as
[versions](#versions) describes, `<Message>FirstVersion` in Go and
`FirstVersion` in C# and `firstVersion` in Swift. A version outside them
fails with the runtime's decode error, which names the versions that the
reader reads in Rust, C++ and Swift. A table that holds an optional field isn't of fixed
size, since its writer may leave the field out, so no target writes it, or a
message that holds it, whole at constant positions; a field added `since` a
version leaves a table of fixed size, since writers write every field. And
no target reads such a table's fields all at once, as TypeScript's and
JavaScript's `fields()`, Python's `field_values()`, `read_values()` and
`fields()`, and Go's `Fields()` do, nor a table or a view that holds it,
since those reads skip the getters' checks.

### Versions

A versioned message has a format version that its writer writes and its
reader checks, and a function that returns the version in the header
of bytes without checking it, which fails with the decode error when the
bytes don't hold the header:

| Target                 | Version of bytes                                             |
| ---------------------- | ------------------------------------------------------------ |
| TypeScript, JavaScript | `versionOfDocument(bytes)`, a `number`                      |
| Python                 | `Document.version_of(data)`, an `int`                        |
| Java                   | `Document.versionOf(bytes)`, a `long`                        |
| Rust                   | `Document::version_of(&bytes)`, a `Result<u32, DecodeError>` |
| Go                     | `DocumentVersionOf(bytes)`, a `uint32` and an `error`        |
| C++                    | `Document::version_of(bytes)`, a `std::uint32_t`             |
| Swift                  | `Document.version(of: bytes)`, a `UInt32` that throws        |
| C#                     | `Document.VersionOf(bytes)`, a `uint`                        |

A message with a `since` attribute reads every version from it to its own:
its `FIRST_VERSION` is the first, its constructor rejects a version before it
or after `FORMAT_VERSION`, and the getter of a field that a later version
added returns the missing value for a table of an earlier version, from the
version that the constructor read. So one message reads both versions of a
document, without a message for each:

```text
message Document (sized, version: 2, since: 1) {
    x: float64;
    y: float64;
    name: string;
    /// Added by version 2
    label: string (since: 2);
}
```

```ts
const document = new Document(bytes); // reads version 1 or 2
document.label(); // undefined in version 1
```

The reader skips comparisons that the width of the version slot makes
unnecessary. For example, with `offset_type: uint8, version: 255, since: 0`,
it accepts every byte. It still rejects a missing version slot and uses
the version to tell which fields the message holds.

An application whose versions differ in other ways than appended fields,
declared with the same header as `message DocumentV1 (sized, version: 1)`
and `message Document (sized, version: 2)`, so that their versions lie in
the same slot, dispatches on the version without constructing a reader of
the wrong fields:

```ts
switch (versionOfDocument(bytes)) {
    case DOCUMENT_V1_FORMAT_VERSION:
        return fromV1(new DocumentV1(bytes));
    case DOCUMENT_FORMAT_VERSION:
        return fromV2(new Document(bytes));
    default:
        throw new Error('Unknown document version');
}
```

A table that a field or a vector nests has no version, so a later revision
of it appends fields with `since: 2` and later, and its reader finds them
missing from the offset of its first field, which every revision holds. A
message without a version does the same.

## Command

```sh
tafla-gen <typescript|javascript|python|java|rust|go|cpp|swift|csharp> <schema>... [--out <dir>] [--runtime <module>] [--package <package>]
```

`cargo install tafla-gen` installs the command from crates.io with Rust
1.101 or later. On npm, `@tafla/gen` holds the same command, which
`npx @tafla/gen` runs without a Rust toolchain, as
[its README](https://github.com/snovader/tafla/tree/main/typescript/gen#readme)
describes.

`ts`, `js`, `py`, `rs` and `cs` abbreviate the targets. Options may come before,
between or after the schemas, and `--` ends them, so that every argument
after it is a schema. The command writes each schema's files under `--out`,
which is the current directory by default, and names the schema by its path
in their header. It prints the errors of the schemas that have any to stderr
and writes none of their files, but writes the files of the others, and then
fails. `-h` or `--help` prints the usage, the targets and the options, and
`-V` or `--version` the version, both to stdout.

| Exit code | When                                                                                                                                                                                            |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0         | Every schema generated its files                                                                                                                                                                |
| 1         | A schema has errors, can't be read or isn't UTF-8, two schemas write the same file, or a file can't be written                                                                                  |
| 2         | The arguments are wrong, such as an unknown target or option, an option without its value or given twice, no schema, or a `--package` that isn't a Java package, or more than one schema for Go |

With wrong arguments, the command prints the error and its usage to stderr,
and writes nothing.

A file is named after its schema up to the schema's first dot, so schemas can
write the same file, such as `a/shapes.tafla` and `b/shapes.tafla`, or
`shapes.v1.tafla` and `shapes.v2.tafla`. Two Java schemas can declare the same
class, and paths that differ only in case are one file on macOS and Windows.
The command writes neither of such schemas, and prints an error for each file
they share.

- `--runtime` names the module, package or crate that the generated code
  imports tafla's runtime from, by default:

  | Target                               | Runtime                         |
  | ------------------------------------ | ------------------------------- |
  | TypeScript, JavaScript, Python, Rust | `tafla`                         |
  | Java                                 | `io.github.snovader.tafla`      |
  | Go                                   | `github.com/snovader/tafla/go`  |
  | C++                                  | `tafla/generated.hpp`, a header |
  | Swift                                | `Tafla`, the module             |
  | C#                                   | `Tafla`, a namespace            |

  Go imports it as `tafla`, whatever its path's last element.

  TypeScript and JavaScript import `tafla` and use `tafla/generated` for
  private layouts, version queries, scratch storage, reservations,
  sizing, forward writes and nested layouts.
  With `--runtime` they import every name from that one module,
  so a vendored runtime is a copy of the package's `dist/runtime.js`,
  which exports both entries' names.

  C++ includes `tafla/generated.hpp`, the runtime but `TableBuilder`, which
  the generated code doesn't call, so that a translation unit compiles
  without it. Code that writes tables with `TableBuilder` beside the
  generated code includes `<tafla/table_builder.hpp>` or
  `<tafla/tafla.hpp>`, the whole runtime, itself. `--runtime` names any
  other header, such as `tafla/tafla.hpp` for code that expects the
  generated header to bring `TableBuilder`, or for headers of the runtime
  older than `tafla/generated.hpp`. A schema of only enums includes
  `<cstdint>` and no runtime.

- `--package` names the package of the Java classes, which is `generated` by
  default, since they belong in a package of the project that uses them,
  which the generator can't know. It's identifiers in ASCII separated by
  dots, such as `com.example.shapes`, which are the directories of the
  classes' files under `--out` too. C++ takes it as its namespace, such as
  `com::example::shapes`, rather than the schema's file name, with a `_` after
  a C++ keyword, `std` or `tafla`, and C# as its namespace, rather than the
  schema's file name in `PascalCase`, with a C# keyword as a verbatim
  identifier, such as `@event`. Other targets ignore it. Go's package is
  named after the schema's file name, in lowercase ASCII letters and digits,
  and so is its file: `all_types.tafla` generates `alltypes.go`, of
  `package alltypes`, which no suffix such as `_test` or `_windows` makes a
  test or constrains to a platform. A keyword or `main` takes a `_` after it.
  Go takes one schema at a time, since each is a package of its own, which
  needs a directory of its own.

From this repository, `cargo run -p tafla-gen --` runs the command.

## Library

`compile()` generates a schema's files, and `parse()` only checks it. Both
return the schema's errors as `Diagnostic`s, which `Diagnostic::render_all()`
renders as the command prints them. `Options` name the runtime and the Java
package, which is a `JavaPackage` parsed from its name, as `--package` takes
it. Every generated file's path is relative to the output directory and
within it.

```rust
use tafla_gen::{Diagnostic, Options, Target, compile};

let source = "message Point { x: float64; y: float64; }";
let files = compile("point.tafla", source, Target::Python, &Options::default())
    .expect("the schema is valid");
assert_eq!(files[0].path, "point.py");

let source = "message Point { x: flaot64; }";
let errors = compile("point.tafla", source, Target::Rust, &Options::default())
    .expect_err("the schema has an error");
assert!(Diagnostic::render_all(&errors, "point.tafla", source)
    .starts_with("error: unknown type `flaot64`\n --> point.tafla:1:20\n"));
```

The `cli` module is the command without its files, for a program that runs
it on files of its own, as the command's binary and the hosts of the
WebAssembly module do. `Command::parse()` takes the arguments, and returns
what to print and the exit code, for the help, the version and wrong
arguments, or a `Generation`. Its `generate()` takes a function that reads
each of its `schemas()`, and returns the files of each schema to write under
its `out()`, and the errors, as the command prints them, of the others.

```rust
use tafla_gen::cli::{Command, USAGE_ERROR};

let Command::Generate(generation) = Command::parse(["rs", "point.tafla"].map(Into::into)) else {
    panic!("the arguments ask for code");
};
let generated = generation.generate(|_schema| Err("No such file".to_owned()));
assert!(generated.file_sets.is_empty());
assert_eq!(generated.errors, ["point.tafla: No such file\n"]);

let Command::Print(output) = Command::parse(["cobol".into()]) else {
    panic!("the target is unknown");
};
assert_eq!(output.code, USAGE_ERROR);
assert!(output.stderr.starts_with("error: unknown target `cobol`"));
```

## WebAssembly

```sh
rustup target add wasm32-unknown-unknown
cargo build -p tafla-gen --lib --target wasm32-unknown-unknown --profile wasm
```

The `wasm` profile in the workspace's `Cargo.toml` optimizes for size and
aborts on a panic. With Rust 1.101.0 the module is about 918 KB, or 305 KB
gzipped. These commands give both sizes in bytes for your build.

```sh
module=target/wasm32-unknown-unknown/wasm/tafla_gen.wasm
wc -c < "$module"
gzip -9n < "$module" | wc -c
```

The module has no imports, so any host runs it with an empty import object,
without WASI or bindings.

| Export                                             | Does                                                                |
| -------------------------------------------------- | ------------------------------------------------------------------- |
| `memory`                                           | The module's memory, which holds requests and responses             |
| `tafla_alloc(length: i32) -> i32`                  | Allocates `length` bytes for a request, and returns their address   |
| `tafla_compile(request: i32, length: i32) -> i32`  | Compiles a schema, as the library's `compile()` does                |
| `tafla_command(request: i32, length: i32) -> i32`  | Parses the command's arguments, and names the schemas to read       |
| `tafla_generate(request: i32, length: i32) -> i32` | Runs the command on the schemas that the host read                  |
| `tafla_free(pointer: i32, length: i32)`            | Frees a response, whose length is in its first 4 bytes              |

`tafla_compile`, `tafla_command` and `tafla_generate` each take a request,
free it, and return the address of a response, which the host frees. Every
count, length and status is a little-endian `u32`, and every string is its
byte length and then its UTF-8 bytes. A response is its own length, a
status, and then what the status says.

`tafla_compile` generates one schema's files from its source:

- Its request is five strings: the target's name, the schema's file name,
  its source, the runtime and the Java package. An empty runtime or package
  takes the default.
- Its response is, for status 0, a count of files and each file's path and
  contents, or, for status 1, the errors as the command prints them. An
  unknown target, a package that isn't a Java package and a malformed
  request are errors too.

`tafla_command` and `tafla_generate` are the command, as the library's `cli`
module runs it, for a host that reads the schemas, writes the files and
prints. A host calls the first with the command's arguments, reads the
schemas that it names, and calls the second with the same arguments and what
it read:

- `tafla_command`'s request is the arguments, without the command's own
  name, each a string, up to the request's end. Its response is, for status
  0, a string of the directory to write under, a count of schemas, and each
  schema's path. For status 1, the command is over, with the help, the
  version or wrong arguments: an exit code, a string to print to stdout, and
  a string to print to stderr.
- `tafla_generate`'s request is a count of arguments and the same arguments,
  and then each of those schemas, in their order: a `u32` of 0 and the
  schema's bytes as a string, which needn't be UTF-8, or a `u32` of 1 and a
  string of why it can't be read, such as the I/O error's message. Its
  response is, for status 0, a count of the schemas that have files to
  write, for each a count of files and each file's path and contents, and
  then a count of errors and each error as a string. For status 1, it's as
  `tafla_command`'s, for arguments that don't generate, and for a malformed
  request, such as one without each of the schemas, with exit code 2.

The host writes each file at its path under the directory, and makes the
path's directories. It writes a schema's files up to the first that fails,
and adds that file's error, `<path>: <why>` and a line feed, to the errors,
and then writes the other schemas' files. It prints the errors to stderr with
a line feed between them, so that an empty line separates them, and exits
with 1 if there are any and 0 otherwise.

Allocating and compiling may grow the memory, which detaches a host's views
of it, so a host makes its views after each call. `tests/wasm/check.mjs`
runs the module in Node, and `@tafla/gen`, the npm package in
`typescript/gen`, and the jar in `java/gen` are hosts of the command.

## Development

Run the commands of `rust/README.md` from `rust/`. The tests are:

- `tests/golden.rs`: the code generated from each example schema in
  `schemas/`, for each target that keeps it, matches its golden files, and
  no golden directory is left of a schema or target that's gone or not
  kept.
- `tests/benchmarks.rs`: the code generated from each of the benchmarks'
  shared schemas in `benchmarks/schemas/`, for each language's suites that
  run it, matches the files in the suite. So do the code generated from the
  TypeScript suite of optional fields' schema, from the TypeScript tests'
  schema of runs of strings,
  `typescript/core/test/string-runs/string-runs.tafla`, and from their
  schema of names that hide built-ins,
  `typescript/core/test/built-ins/views.tafla`, whose generated code lies
  beside them and is run by the tests there.
- `tests/diagnostics.rs`: each invalid schema in `tests/diagnostics/` fails
  with the errors in the `.stderr` file beside it, chains of 10,000 tables or
  structs fail with an error on the WebAssembly module's stack, structs whose
  paths to their scalars take 1,024 fields generate code for every target,
  no declaration can take a name that the generated code imports, and no
  name of a schema can hide what the generated TypeScript and JavaScript
  refer to.
- `tests/properties.rs`: any input parses or fails with errors that render,
  any schema that the checker accepts generates code for every target,
  structs that contain themselves, take more than 65,536 bytes or reach their
  scalars through more than 1,024 fields and chains of tables or structs
  more than 64 deep fail with errors that point at them, and the command writes and prints what the library generates and
  finds.
- `tests/go_strings.rs` checks the Go writers on either side of the
  trailing string limit and the code generated from `go/tests/string_fields.tafla`
  in `go/tests/stringfields`. The Go suite runs the message properties on it.
- `tests/go_arrays.rs` checks which nested tables the Go writers reserve with
  their arrays, and the code generated from `go/tests/array_tails.tafla` in
  `go/tests/arraytails`, whose tests write it.
- `tests/python_arrays.rs` checks the code generated from
  `python/core/tests/array_tables.tafla` in `python/core/tests/array_tables`,
  whose nested tables end in numeric arrays. The Python tests run the message
  properties on it.
- `tests/fixed_vectors.rs` checks the code generated from
  `tests/fixed_vectors.tafla` for the targets whose writers reserve a
  vector of fixed-size tables in one call: the Rust beside it, the Go in
  `go/tests/fixedvectors`, the C# in `csharp/tests/fixed_vectors` and the
  Java in the package `fixed_vectors` of Java's test module, whose tests run
  it. Its items of 32, 33, 128 and 129 bytes lie on either side of Go's
  limit and of C#'s and Rust's, and its `Pair` of two vectors of
  128-byte items, 264 bytes, lies just past the 256 from which C#'s
  serializers share one loop per item type. It runs the Rust, whose
  conversions from borrowed rows write every vector of `Batch`. It also
  checks the Java of `tests/java_item_limit.tafla`, in the package
  `item_limit` of Java's test module, whose items of 1,024 and 1,025 bytes
  lie on either side of Java's limit, far past the others', and the Java of
  `tests/java_narrow_vectors.tafla`, in the package `narrow_vectors`, whose
  vectors have ends and items of each offset type. It checks the 128-field
  limit for narrow tables both as items and nested in them, and that a
  table of 204 fields with uint32 offsets is still written at once.
- `tests/cli.rs` and `tests/compile.rs`: the command, its arguments,
  output and exit codes, and the library's options. The tests of
  `typescript/gen` run the command's cases that a host of the WebAssembly
  module could get wrong, through `@tafla/gen`.
- `tests/members.rs`: fields named after the generated code's members take a
  `_` in the targets where the names clash.
- `tests/swift_arrays.rs` checks the code generated from
  `swift/Tests/array_tails.tafla` in `swift/Tests/array_tails`, whose nested
  tables end in numeric arrays. The Swift tests run the message properties on
  it.
- `tests/swift_inlining.rs` checks the inlining limit and the output of
  `swift/Tests/inlining.tafla`. The Swift tests compile and run its nested
  vector writer in a separate module.
- `tests/generated/`: the golden Rust of every example schema, compiled
  against `tafla` so that clippy and rustfmt check it. `messages.rs` lists
  every message in one table, and `structs.rs` every struct, and each checks
  every property once over its table: a message writes the tables that
  `TableBuilder` writes by hand, reads back what it writes, reads its version
  and rejects other versions, and reads corrupted and arbitrary bytes as
  values or decode errors, through its views as through its getters. Each
  schema's module holds its entries in the tables and the tests of what
  holds for one message, struct or enum alone, and `main.rs` checks that the
  tables list every message and struct that the schemas declare.
- `tests/shapes_cases.rs`: the golden Rust of `shapes.tafla` writes and reads
  the tables of `conformance/generated`, as the code generated in every
  language does.
- `tests/csharp_schemas.rs` checks the C# generated from four schemas in
  `csharp/tests/`. The C# build compiles and runs `names.tafla` for names
  that would clash, `cursor.tafla` for vectors of strings,
  `struct_arrays.tafla` for arrays of structs of different layouts and
  `array_positions.tafla` for nested tables that end in numeric arrays.

The golden files lie in the test tree of their target's language, whose
checks type-check, lint and format-check them and whose tests run them with
its runtime, in the same ways as the Rust. JavaScript keeps only the code of
`all_types.tafla`, `presence.tafla` and `shapes.tafla`, since the JavaScript
of each schema is its TypeScript without the types, which the tests of
`@tafla/gen` check:

| Target                 | Golden files, from the root of the repository                               |
| ---------------------- | --------------------------------------------------------------------------- |
| TypeScript, JavaScript | `typescript/core/test/generated/<schema>/<target>/`                         |
| Python                 | `python/core/tests/generated/<schema>/`                                     |
| Java                   | `java/core/src/test/java/io/github/snovader/tafla/test/generated/<schema>/` |
| Rust                   | `rust/gen/tests/golden/<schema>/rust/`                                      |
| Go                     | `go/tests/generated/<schema>/`                                              |
| C++                    | `cpp/tests/generated/<schema>/`                                             |
| Swift                  | `swift/Tests/Generated/<schema>/`, a module of each                         |
| C#                     | `csharp/tests/Tafla.Generated/<schema>/`, a library of its own              |

The Java is generated with the package
`io.github.snovader.tafla.test.generated.<schema>`, so that it's part of the
test module. The tests of the generated code lie beside the directories of
the schemas, and in Java in the test module's package.

The comparison suites' generated codecs lie in each suite, which runs them
against the hand-built `TableBuilder` codecs, and whose checks check them as
they check the suite. Every language's suites generate them from the same
schemas, which lie in `benchmarks/schemas/` at the root of the repository,
apart from the example schemas: `workloads.tafla` of the workloads that
every comparison suite runs, `strings.tafla` of the strings suites' table,
and `lists.tafla` of the lists suites' lists, which compare vectors of
strings with vectors of tables of one string each. Building or running a
suite doesn't run tafla-gen. `BENCHMARK_SCHEMAS` in `tests/common/mod.rs`
lists each schema and where its generated code lies, under each suite's
directory from the root of the repository:

| Target     | Under                                                                | `workloads.tafla`             | `strings.tafla`             | `lists.tafla`              |
| ---------- | -------------------------------------------------------------------- | ----------------------------- | --------------------------- | -------------------------- |
| TypeScript | `typescript/benchmarks/`                                             | `comparison/generated/tafla/` | `strings/generated/tafla/`  | `strings/lists/generated/` |
| Python     | `python/benchmarks/src/tafla_benchmarks/`                            | `generated/tafla/`            | none                        | `generated/lists/`         |
| Java       | `java/benchmarks/src/main/java/io/github/snovader/tafla/benchmarks/` | `generated/tafla/`            | `generated/strings/`        | `generated/lists/`         |
| Rust       | `rust/benchmarks/src/`                                               | `codecs/tafla_gen/`           | `codecs/tafla_gen_strings/` | `lists/generated/`         |
| Go         | `go/benchmarks/generated/`                                           | `tafla/`                      | `strings/`                  | `lists/`                   |
| C++        | `cpp/benchmarks/generated/`                                          | `tafla/`                      | `strings/`                  | `lists/`                   |
| C#         | `csharp/benchmarks/Tafla.Benchmarks/Generated/`                      | `TaflaGen/`                   | `Strings/`                  | `Lists/`                   |
| Swift      | `swift/benchmarks/Sources/`, a module of each                        | `GeneratedTafla/`             | `GeneratedStrings/`         | `GeneratedLists/`          |

The Java is generated in the package of its directory under
`java/benchmarks/src/main/java/`. Only TypeScript has the suite of optional
fields and versions, whose schema,
`typescript/benchmarks/presence/presence.tafla`, lies beside its generated
code in `typescript/benchmarks/presence/generated/tafla/`.

The Rust suite in `rust/benchmarks/benches/packed_items/` compares the
usual writer of `packed_items.tafla` in `generated/` with the same schema
written field by field in `unpacked/`. The Rust target's unit tests
generate the second copy. The command below updates both.

After a change to the generator or the schemas, rewrite the golden files,
the suites' generated code and the expected errors, review their diff, and
run every language's tests:

```sh
TAFLA_GEN_UPDATE=1 cargo test -p tafla-gen
```

CI also builds the WebAssembly module, and checks that it has no imports,
generates the golden files and the expected errors, and runs the command:

```sh
node gen/tests/wasm/check.mjs target/wasm32-unknown-unknown/wasm/tafla_gen.wasm
```
