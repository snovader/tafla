// Package tafla writes and reads binary tables of scalars, strings, vectors
// of strings, arrays, structs and nested tables, in tafla's format, which the
// TypeScript, Python, Java and Rust runtimes write and read too.
//
// [TableBuilder] writes a table at its exact size, copying arrays in bulk,
// and [TableReader] reads fields back by offset, sharing arrays, strings and
// structs with the bytes. Every read checks that it stays within the bytes
// it was given, and fails with a [*DecodeError] otherwise, so tables can come
// from untrusted sources.
//
// [TableSizer] and [TableWriter] write a table whose fields are known before
// it's written, as the code that tafla-gen generates writes its tables: the
// sizer counts the table's length from its fields, and its writer writes the
// same fields, in the same order, into bytes of that length, without
// recording them first as TableBuilder does. Fields whose sizes a schema
// fixes, the generated code lays out itself: the sizer and the writer take
// them together, and [AppendTable] appends a table that its caller lays out
// entirely.
//
// # Format
//
// All values are little-endian. A table is its header, one offset per field
// and then the fields in the order they were set:
//
//   - The header holds the table's byte length when the layout is sized, and
//     then the layout's version when it has one.
//   - Header slots, offsets, counts and vector item ends are all of the
//     layout's offset type, [Uint8], [Uint16] or [Uint32], whose offset size
//     is 1, 2 or 4 bytes. It limits the table to 255 bytes, 64 KiB or 4 GiB.
//   - Offsets count from the table's start. A table nested with
//     [TableBuilder.SetTable] has no header, and its offsets count from its
//     own start. It can have an offset type of its own, which limits its own
//     length: its parent writes the field's offset, or a vector's count and
//     ends, in the parent's offset type.
//   - A struct is its scalars, one after another without padding.
//   - Arrays, strings and arrays of structs start with their count. Arrays
//     are padded so that their elements are aligned to their size from the
//     table's start, and arrays of structs to the size of their largest
//     scalar.
//   - An array of bools is a uint8 array of 1 and 0, which
//     [TableBuilder.SetBoolArray] writes from bools and
//     [TableReader.GetBoolArray] reads into new bools, true where a byte
//     isn't 0. [TableReader.GetUint8Array] reads its bytes in place.
//   - A float16 is an IEEE 754 binary16, which Go has no type of:
//     [TableBuilder.SetFloat16] takes a float32 and rounds it to the nearest
//     float16, as [Float16FromFloat32] does, and [TableReader.GetFloat16]
//     widens it to a float32, which holds it exactly. An array of float16s
//     is aligned to 2, and is read and written as [Float16]s, their bits,
//     which [TableReader.GetFloat16Array] reads in place, as other arrays.
//   - A vector starts with its item count, then the end of each item, counted
//     from the vector's start, and then the items, so [Vector.Get] finds any
//     item from two ends without reading the others. [Vector.GetTable]
//     reads a headerless item in place if its offset type is its parent's,
//     and within its own end otherwise. [TableBuilder.SetVectorAligned] pads
//     each item to start at a multiple of an alignment from the table's
//     start, so that its arrays are read in place wherever the table's are.
//   - A vector of strings is laid out as a vector is, with its strings' UTF-8
//     as its items, one after another without padding. [StringVector.Get]
//     finds any string from two ends, and [StringVector.Strings] reads every
//     string. Each string must be valid UTF-8 on its own.
//   - A field that the format lets be absent is left out with
//     [TableBuilder.SetAbsent]: its offset is 0, and it takes no bytes. Its
//     reader compares its offset with 0, or a nested table's with the
//     table's position, before it reads it.
//
// SPEC.md, at the root of the repository, describes the format in full.
//
// # Sharing and copying
//
// Builders keep their values: a setter of an array, a string or a struct's
// bytes keeps the slice or string, and nesting a builder keeps the builder,
// until the table is written, so their elements must not change in between.
// Nesting a builder rather than bytes writes it straight into its parent,
// so that the outermost table allocates and writes all the bytes once.
// [TableBuilder.SetTableFunc] and [TableBuilder.SetVectorFunc] record a
// nested table, or each item of a vector, among the builder's own fields,
// without a builder of its own.
//
// Readers share the bytes: [ArrayView] reads an array's elements in place,
// at any alignment and in any host byte order, and [ArrayView.AsSlice]
// returns them as a slice of the bytes when the host is little-endian and
// they're aligned to their type in memory, as TableBuilder aligns them
// within an aligned table. A slice that Go allocates for a table usually
// is, though Go doesn't promise it, and a subslice or a slice from
// elsewhere may not be. A string, and each string of a [StringVector],
// shares the bytes too, which Go's strings otherwise don't, so the bytes
// must not change while it's in use. Byte arrays, structs and vector items
// are slices of the bytes.
//
// # For generated code
//
// [AppendTable], [TableSizer.AddFields], [TableSizer.AddTableBytes],
// [TableWriter.ReserveFields], [TableWriter.ReserveTableBytes] and
// [TableWriter.ReserveFixedVector] are for the code that tafla-gen generates,
// which lays out the fields and vector items whose sizes the schema fixes,
// and the numeric arrays after them, whose elements [PutElements] writes.
// Its getters use [Uint32FieldOffset], [Uint16FieldOffset] or
// [Uint8FieldOffset], by the table's offset type, since they know a field's
// slot, and its arrays of structs use [StructsInPlace] and [CopyStructs] when they know
// the structs' layouts in memory. These functions and methods are exported
// because the generated code lies in its user's package. They fall outside
// the rest of the API's compatibility promise and may change with the
// generator in any release.
//
// # Errors and panics
//
// Every getter returns its value and an error, which is a *DecodeError when
// the bytes can't be read, whatever they hold: no bytes make a read panic.
// Builders return a *[BuildError] for a table that they can't write, such as
// one too long for its offset type, and leave the builder as it was.
//
// Functions panic only for mistakes of the code that calls them, which no
// bytes can cause: an index past an [ArrayView]'s, a [Vector]'s or a
// [StringVector]'s length, as indexing a slice does, an offset type or alignment that isn't one of the
// constants, a negative number of fields or of a vector's items, a negative
// field index or struct size, the [Uint32Offsets] of a layout whose offsets
// aren't uint32s, the version of a layout without one, or a nil nested
// table. A [TableWriter] given other fields than its
// sizer counted panics for a write past the table's bytes, rather than
// writing past them.
package tafla
