# Benchmarks

`tafla_comparison` compares tafla's C++ runtime with other C++ libraries that
encode small tables and numeric columns. It runs the workloads of the
TypeScript comparison in `typescript/benchmarks/`, with the same values, so
that the languages' numbers compare. Build it from `cpp/` with
`-DTAFLA_BUILD_BENCHMARKS=ON`, as [Running](#running) shows. `tafla_strings`
compares how the same libraries write and read strings, as
[Strings](#strings) describes, `tafla_lists` times how tafla writes and
reads lists of strings, as [Lists of strings](#lists-of-strings) describes,
and `tafla_builders` times how `TableBuilder` writes tables nested from
builders and in place, as [Nested builders](#nested-builders) describes.

## Workloads

- **record**: one table of two float64s, an int64 and a 16-byte string.
- **document of 100 and 100,000 rows**: a sized, versioned table of two
  float64s and a string, with a nested table of an int64 and three columns, a
  uint32 and two float32.
- **vector of 100 nested tables**: a table holding a vector of tables, each a
  float32 and a nested table of two float32s.
- **array of 100 structs**: a table holding the same items as an array of
  structs of their three float32s, 12 bytes each.
- **fixed-size record**: a uint32 and two float32s at fixed offsets.

Each shape is serialized and deserialized into the types of
`src/workloads.hpp`, whose strings and columns are a `Text` and a `Column`:
views of the bytes where a library reads them in place, as `std::string_view`
and `std::span`, and copies otherwise. Column `a` of each document is also
summed through each library's per-element accessor. `src/workloads.hpp` ports
the TypeScript generator, so the inputs are the same values, which
`tests/benchmarks_test.cpp` checks against values that the TypeScript
generator printed. Each of these benchmarks also times tafla's codec again,
as **tafla A/A**, an A/A pair whose ratio to tafla's shows the harness's
noise.

**document of 100,000 rows: serialize into reused bytes** times tafla-gen's
`serialize_into()`, which writes the document into the start of bytes that
the caller keeps, here a `std::vector` that each call writes over, as a
caller that sends each document before writing the next would, rather than
into new bytes, as the serialize rows do. It times it again as **tafla-gen
A/A**. Its time compares with tafla-gen's in the document's serialize row. No
other codec here reuses a buffer: FlatBuffers' builder, protobuf's string and
msgpack-cxx's `sbuffer` are new for each message, though a builder's
`Clear()`, `SerializeToArray()` and an `sbuffer`'s `clear()` would reuse
theirs.

Four more groups time only tafla's bytes of the vector of nested tables and
of the array of structs, read in two ways: **read the last item**, which a
reader can find without reading the others, and **sum every item**. Each way
sums the three float32s of the items it reads as doubles, rather than
collecting items of its own, and `src/item_access.hpp` holds them:

- **tafla** reads with `TableReader`'s getters by hand: each item in place,
  from `Vector::get_in_place()` of the last item or `items_in_place()`, and
  `get_struct_array()`'s bytes with `load_le()`.
- **tafla-gen** reads with the generated getters, `items()`, which return
  views: a vector's `get(i)` reads one item, an array's `operator[]` reads
  one struct without checking its index, as the read by hand does, and their
  iterators read every item. The generated readers are passed by value, as
  `TableReader`'s spans are by hand.
- **tafla-gen A/A** reads with the getters again, an A/A pair that shows the
  harness's noise.

Three groups, the **nested writes**, come after all the others and time
only tafla's writes of the documents of 100 and 100,000 rows and of the
vector of 100 nested tables, into new bytes, in three ways that write the
same bytes. Every language's comparison times them, in groups of the same
names:

- **nested writes: document of 100 rows** and **of 100,000 rows**: one
  nested table, the columns, which times what nesting a table costs, and
  then beside the copies of the large document's columns.
- **nested writes: vector of 100 nested tables**: 100 items that each nest a
  pair, 201 tables with the root, which times what each nested table costs.

Their variants, in `src/codecs/tafla.hpp`:

- **in place**: the tafla codec's `serialize()`, which records each nested
  table among its parent's fields with `set_table(fields, fill)` and
  `set_vector(count, fields, fill)`. The others' ratios compare with it, and
  **in place A/A** runs its compiled loop again, as **tafla A/A** does.
- **separate builders**: `serialize_from_builders<Nesting::moved>()`, a new
  `TableBuilder` of each nested table in each call, the columns, or every
  item and its pair, moved into its parent with `set_table(std::move(...))`,
  and the items into a new `std::vector<NestedTable>` for `set_vector()`.
- **borrowed builders**: `serialize_from_builders<Nesting::borrowed>()`, the
  same builders nested by `const` reference, with `std::as_const()`. The
  vector's pairs and items are kept in two `std::vector<TableBuilder>`s of
  their own, whose room is reserved in each call before the first is
  borrowed, so that none moves until the root is written.

Before timing, each variant must write the bytes of **in place**, which must
read back as the input, with floats compared by their bits.
`tests/benchmarks_test.cpp` checks them on the workloads, and on signed
zeros, infinities, a NaN's payload and empty columns and vectors. The
reporter gives these groups a table of their own, whose first variant is
**in place**. `'nested writes'` runs them alone, as [Running](#running)
shows.

`tafla_encoding` prints each library's encoded sizes and what it does with a
truncated document, as the TypeScript comparison does, and
`tafla_allocation` prints the allocations and bytes of each benchmark's call.

### What differs from TypeScript

- There are no `number[]` inputs. C++'s columns are typed already.
- tafla's columns are read as views of the bytes, through
  `ArrayView::as_span()`, when they're aligned on a little-endian host, and so
  are FlatBuffers', through `Vector::data()`, as C++'s FlatBuffers reads them.
  protobuf's are views of the repeated fields that it decodes them into, and
  its document is returned in a `Kept` with the message, so that only its
  reads pay for keeping what they view. MessagePack copies its columns into
  vectors. Summing a column shows each library's per-element access.
- tafla's C++ runtime has no `StructWriter`. The tafla codec writes the
  fixed-size record with `store_le()` and reads it with `TableReader`'s
  getters. tafla-gen's struct writes and reads it with the generated
  `to_bytes()` and `read()`, and `bit_cast` copies the record as it is, a
  struct of its three fields, with `std::bit_cast`, which C++ code would
  write such a record with.
- MessagePack's columns are arrays of float32s and uint32s, packed and
  unpacked element by element, as serde serializes a `[f32]`. msgpackr's
  typed-array extensions are msgpackr's own.
- FlatBuffers' and protobuf's code is generated at build time by `flatc` and
  `protoc`, from `schemas/`, as their documentation shows, rather than
  written by hand in the shape that they generate, as the Rust, Java and
  Python suites write it.
- `yarn bench`'s benchmarks of each getter and setter aren't ported.

## Libraries

| Library                             | Why it's comparable                                                                                                            |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| tafla (`include/`)                  | The reference that the others are compared with.                                                                               |
| tafla-gen's code                    | tafla's tables, written and read by the code that tafla-gen generates.                                                         |
| FlatBuffers 26.12.11                | Zero-copy tables with offsets and vectors, like tafla.                                                                         |
| protobuf 37.0                       | The most used schema-based codec, with packed repeated floats.                                                                 |
| msgpack-cxx 9.0.0                   | MessagePack's C++ library: a schemaless format, whose tables are maps with their keys.                                         |
| `std::bit_cast`                     | For the fixed-size record only: a struct of its fields at fixed offsets, copied as it is, as C++ code writes such a record.    |

Each library is used as its documentation shows, and as the TypeScript
comparison uses its counterpart:

- **tafla** records nested tables in place among their parent builder's
  fields, with `set_table(fields, fill)` and `set_vector(count, fields,
  fill)`. The builders view the columns and write each array in bulk into a
  table of its exact size. A builder records its first fields within itself,
  so a small table allocates nothing until it's written. Readers check the
  document's version, and read columns as `ArrayView`s, whose `as_span()`
  views them. The array of structs is written with `store_le()` into a
  vector, which the builder views through `set_struct_array()` until it
  writes the table, and read from `get_struct_array()`'s bytes with
  `load_le()`.
- **tafla-gen** is the code that tafla-gen generates from `workloads.tafla`,
  in `generated/tafla/`. A message's `serialize()` counts the table's length
  with a `TableSizer`, and then writes every field, nested tables included,
  into bytes of that length with the sizer's unchecked writer, or with a
  `TableWriter` from a generic fields struct, in one allocation. The
  record, whose fields' sizes are fixed but for a string after them, it writes
  whole instead, each field at a constant position in bytes of its length,
  without a sizer and a writer. Its readers view strings and columns, as
  tafla's do, and read with a `TableReader` in the table's layout, a constant.
  It takes the workloads' types, as the other codecs do, and writes the
  vector's items and the array's structs from `std::views::transform()` of
  the workload's items, with the generated generic fields structs, which
  convert each item as they write it. The generated getters of the vector
  and of the array of structs return views of their items, which the codec
  iterates into the workload's items, reading each item once.
- **FlatBuffers** builds each message with a new `FlatBufferBuilder` of the
  default size, which grows by doubling, and each table with flatc's
  `Create*()` functions. Columns are written from spans with
  `CreateVector()`, and the vector of structs with `CreateVectorOfStructs()`
  from a vector of flatc's structs. A message is the builder's buffer,
  released without a copy. Readers verify the message with a `Verifier`, as
  the generated `Verify*Buffer()` of a root type does, and view strings and
  columns.
- **protobuf** builds messages from the input and writes them with
  `SerializeAsString()`, which sizes the bytes first, and reads them with
  `ParseFromArray()`. Its messages own their strings and repeated fields, so
  building one copies its columns, as a caller that keeps its values would.
  Reading decodes the columns into the message's repeated fields, which the
  document views, as tafla's and FlatBuffers' documents view their bytes,
  and returns it in a `Kept` with a `shared_ptr` to the message. It moves its
  strings. protobuf has no structs, so the array of them is a repeated
  message of the three floats.
- **msgpack-cxx** packs the workloads' values with its `packer` into an
  `sbuffer`, a table as a map with its field names, as msgpackr packs an
  object, and unpacks them into an object, which the codec reads its fields
  from. Unpacking references strings in the bytes rather than copying them.
  The array of structs packs each struct, and the table that holds them, as
  an array of its fields in order, without their names, as every language
  packs that fixed shape.
- **`bit_cast`** writes the fixed-size record with
  `std::bit_cast<std::array<std::uint8_t, 12>>()` of a struct of its fields,
  and reads it with `std::bit_cast` of its first 12 bytes, which are the
  format's little-endian bytes on a little-endian host only.

Every codec collects a list's items into a `std::vector` that it sizes
first, and assigns each item, as `StructArray::to_vector()` and
`TableVector::to_vector()` do. `reserve()` and `push_back()` took five times
as long for 100 items of 12 bytes, 225 ns against 41 ns: Apple Clang
compiled libc++'s `push_back()` into a loop that copies each item through
the stack and stores the vector's end, where the assignments copy 8 items an
iteration.

A field that FlatBuffers' bytes leave out reads as null, which its codec
throws an error for, since every workload has it, as protobuf's and
MessagePack's codecs do for a message that they can't parse.

## Method

`src/harness.hpp` calibrates each variant to about 10 ms and refines the
count after 5 warm-up rounds. It then runs whole rotations of at least 30
rounds. Each variant takes each position and follows each other variant
equally often within rounds.

Each group has an A/A copy of its reference. If the suite supplies none,
the harness copies the reference's loop. In the comparison's serialize and
deserialize rows, `tafla` and `tafla A/A` use the same compiled loop for
each operation. Both serialize the same input object. Each deserializes
its own buffer of identical bytes, so buffer placement can affect the
ratio. These pairs show noise within a process while keeping the code at
the same address. The item reads also retain their second control,
`tafla-gen A/A`.

The [shared reporter](../../typescript/benchmarks/README.md#reporting)
launches five processes. It reports the median time per call and median
paired ratio within each process, then the median times and ratios across
processes and each ratio's range. The published figures below used fastest
rounds from the previous alternating harness.

- Each codec is a separate type. The compiler specializes the timing loop
  for the lambda that calls that codec.
- Inputs pass through an empty `asm` statement, so that the compiler can't
  fold the constant record and fixed-size record into the code, and each
  call's result is kept alive by another and destroyed within the loop, as a
  caller frees its bytes.
- Before timing, every benchmark checks that its codec reads back exactly
  what it wrote, with floats compared by their bits, and that it sums column
  `a` to the same bits. `ctest` runs `benchmarks_test`, which builds every
  benchmark, and so checks every codec on every workload, and runs each of
  its calls once.
- The release build compiles with `-O3` and without `-march=native`. tafla
  and tafla-gen are headers, which inline into each call; FlatBuffers and
  msgpack-cxx are headers too, and protobuf a shared library.
- The `allocation` binary counts what each benchmark's call allocates: the
  allocations and reallocations, and the bytes they ask for, over 100 calls
  after one, divided among them. It replaces the global `operator new`, which
  counts what the libraries allocate in C++, and defines `malloc()`,
  `calloc()` and `realloc()`, which count what code compiled into the program
  allocates with them, as msgpack-cxx's header-only zone and `sbuffer` do. On
  macOS, protobuf's shared library allocates its own `malloc()`s past them,
  but it allocates through `operator new`. A reallocation counts its new size,
  and freeing isn't counted.

## Running

Every timing run waits until the machine is quiet: check `uptime` first.

```sh
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DTAFLA_BUILD_BENCHMARKS=ON
cmake --build build --target tafla_comparison tafla_strings tafla_encoding tafla_allocation benchmarks_test
uptime
build/benchmarks/tafla_comparison --markdown
build/benchmarks/tafla_comparison --markdown 'nested writes'
build/benchmarks/tafla_encoding
build/benchmarks/tafla_allocation
```

Arguments select benchmarks by a part of
their name, such as `'document of 100,000'` or `item`, and `--rounds`,
`--warmup-rounds` and `--sample-ms` set the method's numbers. `--quick` runs at least 3
rounds of 1 ms, which checks that every benchmark works in a few seconds; CI
runs it, with the encoding and allocation reports. `--markdown` prints
one process's fastest rounds. `--json path` keeps every round and position,
using the tests' pinned nlohmann/json library. Allocation counts remain
in the separate `tafla_allocation` executable.

For a comparison across processes, build from `cpp/` as above, then run
from `typescript/`. Replace `tafla_comparison` with `tafla_strings`,
`tafla_lists` or `tafla_builders` for the other suites.

```sh
yarn install --immutable
uptime
yarn bench:report --out runs -- ../cpp/build/benchmarks/tafla_comparison
yarn bench:report --lead fastest runs/*.json
yarn bench:report --out nested-runs -- ../cpp/build/benchmarks/tafla_comparison 'nested writes'
```

## Code checks

The benchmarks compile with the warnings of tafla's own targets, as errors in
CI, and clang-format formats them with the rest of `cpp/`. flatc's and
protoc's generated code is compiled as the libraries' own, with their
headers as system headers, and tafla-gen's is checked as the golden files of
`tests/generated` are.

## Limitations

- The Apple M2 Pro has 6 performance and 4 efficiency cores, and macOS can
  move the benchmark's thread to an efficiency core when others are busy.
- Only a little-endian host was timed. On a big-endian host, tafla's
  `as_span()` returns nothing, so its columns are copied, swapping their
  bytes, and the comparison leaves `bit_cast` out, since its record isn't
  the format's bytes there.
- Only macOS's allocator was timed, which every library's allocations depend
  on.
- FlatBuffers' builder starts at 1 KiB and doubles by copying, and
  msgpack-cxx's `sbuffer` starts at 8 KiB. A builder or buffer reused for
  each message would make writing cheaper, but the TypeScript comparison
  doesn't reuse its builder either.
- protobuf copies the input's columns into its message, which a caller that
  builds its values in protobuf's messages wouldn't. tafla-gen's codec
  converts the vector's and the array's items from the workload's as it
  writes them, and views the columns.
- A failed read throws, which takes about 4.5 µs to unwind on macOS, so a
  stream of corrupted messages reads at about 200,000 a second a core. The
  benchmarks time valid bytes only, which reading never throws for.

## Results

These runs predate the nested writes, which have no published results yet.

Four full runs, interleaved with the strings and lists suites' runs below,
on 2026-12-15, of main at 1ca5d4a, on an Apple M2 Pro with 32 GB in macOS
27.0.1, compiled by Apple clang 21.0.0 (clang-2100.5.3.3) with Homebrew's
FlatBuffers 26.12.11, protobuf 37.0 and msgpack-cxx 9.0.0, through the
machine's benchmark lock. Each took 36 seconds. The 1-minute load average
was between 1.67 and 3.10 at the runs' starts and ends, on the 10 cores,
with a browser and other sessions open. The median round was within 3% of
the fastest for 388 of the 400 codecs' runs of a benchmark, and more than
5% above it only for protobuf's writes of the small document and the
fixed-size record, by 6%, and for one of msgpack-cxx's reads of the small
document, by 9%. The four runs' fastest rounds were within 2% of each other
for 71 of the 100, within 5% for 84, and within 8% for 93. The rest are
rows that take one of two times in each process: tafla's, its A/A pair's
and tafla-gen's writes of the large document took 19.0 µs in the first run
and 16.0 to 16.5 µs in the others, tafla's and its A/A pair's writes of the
array of structs 96 ns in the last and 80 to 81 ns in the others,
tafla-gen's write of the record 20 to 22 ns, and the A/A pair's write of
the fixed-size record 0.49 ns in one run.

Fastest round of the four runs in µs per call, and its ratio to tafla's:

| Benchmark                                          |    tafla |        tafla-gen |     flatbuffers |       protobuf |          msgpack |         bit_cast |        tafla A/A |
| -------------------------------------------------- | -------: | ---------------: | --------------: | -------------: | ---------------: | ---------------: | ---------------: |
| record: serialize                                  |   0.0351 |   0.0201 (0.57×) |  0.0530 (1.51×) | 0.0778 (2.22×) |   0.0538 (1.53×) |                  |   0.0353 (1.01×) |
| record: deserialize                                |  0.00240 |  0.00240 (1.00×) | 0.00837 (3.49×) | 0.0564 (23.5×) |    0.152 (63.3×) |                  |  0.00239 (1.00×) |
| document of 100 rows: serialize                    |   0.0746 |   0.0374 (0.50×) |   0.157 (2.10×) |  0.469 (6.29×) |    0.651 (8.73×) |                  |   0.0744 (1.00×) |
| document of 100 rows: deserialize                  |  0.00608 |  0.00580 (0.95×) |  0.0203 (3.34×) |   0.622 (102×) |     1.760 (289×) |                  |  0.00606 (1.00×) |
| document of 100 rows: sum a column per element     |   0.0344 |   0.0343 (1.00×) |  0.0570 (1.66×) |  0.641 (18.6×) |    1.806 (52.5×) |                  |   0.0345 (1.00×) |
| document of 100,000 rows: serialize                |   16.041 |   15.975 (1.00×) |  44.651 (2.78×) |  353.8 (22.1×) |    642.6 (40.1×) |                  |   16.017 (1.00×) |
| document of 100,000 rows: deserialize              |  0.00617 |  0.00587 (0.95×) |  0.0205 (3.32×) | 416.1 (67439×) | 1227.5 (198947×) |                  |  0.00617 (1.00×) |
| document of 100,000 rows: sum a column per element |   85.545 |   85.575 (1.00×) |  85.561 (1.00×) |  488.4 (5.71×) |   1291.7 (15.1×) |                  |   85.575 (1.00×) |
| vector of 100 nested tables: serialize             |    2.305 |   0.107 (0.046×) |   2.965 (1.29×) |  4.870 (2.11×) |    2.631 (1.14×) |                  |    2.313 (1.00×) |
| vector of 100 nested tables: deserialize           |    0.208 |    0.175 (0.84×) |   0.997 (4.79×) |  5.772 (27.8×) |    5.375 (25.8×) |                  |    0.208 (1.00×) |
| array of 100 structs: serialize                    |   0.0802 |   0.0307 (0.38×) |   0.144 (1.80×) |  2.739 (34.2×) |    0.816 (10.2×) |                  |   0.0804 (1.00×) |
| array of 100 structs: deserialize                  |   0.0374 |   0.0402 (1.07×) |  0.0424 (1.13×) |  3.354 (89.7×) |    1.946 (52.0×) |                  |   0.0373 (1.00×) |
| fixed-size record: serialize                       | 0.000393 | 0.000392 (1.00×) |   0.0438 (111×) | 0.0179 (45.5×) |    0.0405 (103×) | 0.000393 (1.00×) | 0.000392 (1.00×) |
| fixed-size record: deserialize                     | 0.000390 | 0.000393 (1.01×) | 0.00552 (14.2×) | 0.0235 (60.3×) |     0.137 (351×) | 0.000392 (1.01×) | 0.000393 (1.01×) |

- tafla reads a document in 6.1 ns, at 100 rows and at 100,000 alike,
  checking its version and viewing its columns, and tafla-gen in 5.8 to
  5.9 ns. FlatBuffers views its columns too, in 20 ns, which include its
  `Verifier`'s check of the message. Their columns are views with no owner.
  protobuf decodes every element into its message's repeated fields, which
  its document views and keeps in a `Kept`, and msgpack-cxx copies every
  element, in 0.42 and 1.23 ms for 100,000 rows.
- tafla and tafla-gen write the large document in 16.0 µs, copying its
  columns whole into a table of its exact length: 16.0 to 16.5 µs in three
  of the four runs, and 19.0 µs in the first. FlatBuffers copies them whole
  too, in 45 µs, into a builder that grows by copying, through 3.5 MB in 4
  allocations. protobuf and msgpack-cxx write each element, in 354 and
  643 µs.
- tafla-gen's `serialize_into()` writes the large document into reused bytes
  in 18.7 to 18.8 µs in each of the four runs, more slowly than into new
  bytes, though it writes the same bytes with the same writer. In µs, and
  its ratio to tafla-gen's write into new bytes:

  | Benchmark                                             |      tafla-gen |  tafla-gen A/A |
  | ----------------------------------------------------- | -------------: | -------------: |
  | document of 100,000 rows: serialize into reused bytes | 18.744 (1.17×) | 18.743 (1.17×) |

  Copying the columns takes most of the write. A standalone program of this
  write took 18.7 µs on this machine whether its bytes were new or reused,
  as the suite's write into new bytes did in its first run, so the
  exception is the suite's 16 µs into new bytes, which hasn't been
  explained.
- Summing 100,000 floats takes 86 µs through tafla's, tafla-gen's and
  FlatBuffers' accessors alike, bound by the additions, each of which waits
  for the one before. Summing 100 takes tafla and tafla-gen 34 ns and
  FlatBuffers 57 ns, whose extra 23 ns doesn't grow with the rows.
- tafla-gen writes the record in 20 ns and the small document in 37 ns, each
  in one allocation of the table's exact length, against 35 and 75 ns
  through tafla's builder and 53 and 157 ns through FlatBuffers'.
  msgpack-cxx writes the record in 54 ns, into a new `sbuffer` of 8 KiB, and
  protobuf in 78 ns.
- tafla and tafla-gen read the record in 2.4 ns and FlatBuffers in 8.4 ns,
  against protobuf's 56 ns and msgpack-cxx's 152 ns, whose zone allocates
  8.8 KB for it.
- tafla's builder writes the vector of 100 nested tables in 2.3 µs, against
  msgpack-cxx's 2.6 µs, FlatBuffers' 3.0 µs and protobuf's 4.9 µs. It
  records the items in place, with `set_vector(count, fields, fill)`, which
  reserves the words of the vector and of its first item's fields, and then
  as many again for each other item as the first recorded: 501 words, a
  word for each item's table, its float32, its nested table and that
  table's two float32s, and one for the vector, 4 KB, which `to_bytes()`
  writes from. tafla-gen writes it in 0.11 µs, the fastest, in one
  allocation of the table: the items are tables whose fields all have fixed
  sizes, so it sizes the vector once and writes each item whole with its
  generated `to_bytes()`, converting each of the workload's items as it
  writes it.
- tafla reads the vector in 0.21 µs and tafla-gen in 0.18 µs, whose getter
  returns a view that the codec iterates, reading each item in place,
  against FlatBuffers' 1.00 µs and protobuf's and msgpack-cxx's 5.8 and
  5.4 µs.
- tafla writes the 100 structs in 80 ns, against 2.3 µs for the same items as
  nested tables, and reads them in 37 ns, against 208 ns. tafla-gen writes
  them in 31 ns, converting each of the workload's items into the table's
  bytes as it writes it, and FlatBuffers in 144 ns, from a vector of flatc's
  structs. tafla, tafla-gen and FlatBuffers read them in 37 to 42 ns, about
  as long as filling the vector of 100 items took alone, 41 ns. protobuf and
  msgpack-cxx write and parse each struct's three fields, in 0.82 to 2.7 µs
  and 1.9 to 3.4 µs.
- tafla, tafla-gen and `bit_cast` write and read the fixed-size record in
  0.39 ns alike, about one and a half cycles of a performance core at
  3.5 GHz, which is the harness's loop around a few loads or stores.
  FlatBuffers takes 44 ns to write it, allocating its builder's 1 KiB,
  protobuf 18 ns and msgpack-cxx 41 ns, allocating its 8 KiB `sbuffer`.
  Reading it takes FlatBuffers 5.5 ns, with its `Verifier`, protobuf 24 ns
  and msgpack-cxx 137 ns.

Bytes allocated per call, and the allocations and reallocations that ask for
them, which `tafla_allocation` counts:

| Benchmark                                             |         tafla |     tafla-gen |   flatbuffers |      protobuf |         msgpack | bit_cast |
| ----------------------------------------------------- | ------------: | ------------: | ------------: | ------------: | --------------: | -------: |
| record: serialize                                     |        60 (1) |        60 (1) |     1,024 (1) |        72 (2) |       8,192 (1) |          |
| record: deserialize                                   |         0 (0) |         0 (0) |         0 (0) |        24 (1) |       8,768 (4) |          |
| document of 100 rows: serialize                       |     1,296 (1) |     1,296 (1) |     2,560 (2) |     2,584 (6) |       8,192 (1) |          |
| document of 100 rows: deserialize                     |         0 (0) |         0 (0) |         0 (0) |     1,416 (6) |       9,968 (7) |          |
| document of 100 rows: sum a column per element        |         0 (0) |         0 (0) |         0 (0) |     1,336 (5) |       9,968 (7) |          |
| document of 100,000 rows: serialize                   | 1,200,096 (1) | 1,200,096 (1) | 3,500,000 (4) | 2,387,640 (6) |   4,186,112 (9) |          |
| document of 100,000 rows: deserialize                 |         0 (0) |         0 (0) |         0 (0) | 1,200,216 (6) | 13,791,704 (10) |          |
| document of 100,000 rows: sum a column per element    |         0 (0) |         0 (0) |         0 (0) | 1,200,136 (5) | 13,791,704 (10) |          |
| document of 100,000 rows: serialize into reused bytes |               |         0 (0) |               |               |                 |          |
| vector of 100 nested tables: serialize                |     7,216 (2) |     3,208 (1) |     8,720 (5) |   9,912 (202) |       8,192 (1) |          |
| vector of 100 nested tables: deserialize              |     1,200 (1) |     1,200 (1) |     1,200 (1) |  10,416 (207) |      26,368 (7) |          |
| array of 100 structs: serialize                       |     2,408 (2) |     1,208 (1) |     4,200 (3) |   6,512 (102) |       8,192 (1) |          |
| array of 100 structs: deserialize                     |     1,200 (1) |     1,200 (1) |     1,200 (1) |   7,216 (107) |      18,168 (6) |          |
| fixed-size record: serialize                          |         0 (0) |         0 (0) |     1,024 (1) |         0 (0) |       8,192 (1) |    0 (0) |
| fixed-size record: deserialize                        |         0 (0) |         0 (0) |         0 (0) |         0 (0) |       8,768 (4) |    0 (0) |

- tafla-gen allocates each table once, at its exact length, and the codecs
  allocate the vectors that they read items into. tafla's builder records up
  to 16 words within itself, one or two a field, and the words of more,
  nested tables' included, in an array that it allocates: none for the
  document's 8 fields, which allocate nothing but the table, and 4,008
  bytes for the vector's 501. The array of structs allocates the structs'
  bytes, 1,200, which the builder views, and the table.
- Reading never allocates in tafla, tafla-gen or FlatBuffers, but for the
  vectors that the codecs read items into, 1,200 bytes for 100 items.
  protobuf allocates its messages, and msgpack-cxx a zone of at least 8 KiB
  for each message.

`tafla_encoding` printed:

```
Encoded size (bytes)
                    record     doc 100  doc 100000      vector     structs       fixed
  tafla                 60        1296     1200096        3208        1208          12
  tafla-gen             60        1296     1200096        3208        1208          12
  flatbuffers           72        1328     1200128        2832        1224          32
  protobuf              47        1243     1187503        1900        1700          16
  msgpack               53        1573     1499239        3510        1604          24
  bit_cast                                                                          12

Truncated document of 100000 rows: deserialize()
  tafla          600048 B  threw: Read exceeds the supplied buffer: 400000 bytes at 400092 of 600048
  tafla              24 B  threw: Read exceeds the supplied buffer: 8 bytes at 24 of 24
  tafla-gen      600048 B  threw: Read exceeds the supplied buffer: 400000 bytes at 400032 of 599988
  tafla-gen          24 B  threw: Read exceeds the supplied buffer: 0 bytes at 60 of 24
  flatbuffers    600064 B  threw: The FlatBuffers message isn't valid
  flatbuffers        24 B  threw: The FlatBuffers message isn't valid
  protobuf       593751 B  threw: The protobuf message isn't valid
  protobuf           24 B  threw: The protobuf message isn't valid
  msgpack        749619 B  threw: insufficient bytes
  msgpack            24 B  threw: insufficient bytes
```

Every library rejects the truncated document with an error. The sizes are
the other languages': tafla's, FlatBuffers' and protobuf's are the same in
every language, and msgpack-cxx's are rmp-serde's in Rust and msgpack-core's
in Java, which pack floats as float32s too. FlatBuffers' `Verifier` and
protobuf's parser return only `false`, which their codecs throw as an error.
tafla-gen's getter of the nested table of columns reads the bytes from that
table's start, 60 bytes into the document, so its error counts the position
and the length from there, and throws for 24 bytes as soon as that start
lies past them.

### Reading items through views

The four groups that read tafla's items, from the same four runs. Fastest
round in µs, and its ratio to `TableReader`'s by hand:

| Benchmark                                       |   tafla |       tafla-gen |   tafla-gen A/A |
| ----------------------------------------------- | ------: | --------------: | --------------: |
| vector of 100 nested tables: read the last item | 0.00282 | 0.00275 (0.98×) | 0.00275 (0.98×) |
| vector of 100 nested tables: sum every item     |   0.190 |   0.184 (0.97×) |   0.185 (0.97×) |
| array of 100 structs: read the last item        | 0.00106 | 0.00102 (0.96×) | 0.00102 (0.96×) |
| array of 100 structs: sum every item            |  0.0563 |  0.0561 (1.00×) |  0.0562 (1.00×) |

None of them allocates. The A/A pair's fastest rounds are within 0.6% of
each other.

- tafla-gen's getters return views, whose `get(i)` and `operator[]` read one
  item and whose iterators read each item in place. They read the last item
  in 2.8 and 1.0 ns, and sum every item in 0.18 µs and 56 ns, as fast as
  `TableReader`'s getters and `load_le()` by hand, or up to 4% faster.
- The view's `get()`, its iterator and the generated getters inline, so a
  getter reads with the offset type of the constant layout that read the
  vector, and the reader of each item's nested pair reads its fields at
  constant positions from the pair's start, which
  `TableReader::get_table()` finds, as the read by hand does. An array's
  `operator[]` doesn't check its index, as the read by hand doesn't.

## Strings

`tafla_strings` compares how tafla and the comparison's libraries write and
read strings, as the TypeScript suite's `yarn bench:strings` does. The
comparison's workloads hold one string, of 16 bytes of ASCII, which reaches
one branch of tafla's UTF-8 check. Each table here holds 16 distinct strings
of one shape and nothing else, so that a call spends most of its time on
their UTF-8. By the length of each string in bytes, they are:

- 16 empty strings, which time what a call takes without any: the table, its
  offsets and lengths, and the library's own work
- ASCII of 3, 7, 8, 16, 17, 32 and 33 bytes, which reach every branch of
  tafla's `valid_utf8()`: strings shorter than 4 bytes, of 4 to 7, of 8 to
  16 and of 17 to 32, and longer ones in blocks of 32
- ASCII of 22 and 23 bytes, either side of the longest string that libc++'s
  `std::string` holds within itself, 22 bytes, which protobuf's strings are
- 8 characters with one of 2 bytes, 16 with two of 2 bytes, 15 with one of 4
  bytes, and 8, 32 and 256 characters of 3 bytes
- 64 bytes of characters of 2, 3 and 4 bytes, and 1,024 bytes of them: 32
  and 512 characters of 2 bytes, 21 and 341 of 3 bytes, which take 63 and
  1,023 bytes, and 16 and 256 of 4 bytes
- 256 bytes of ASCII with a character of 2 bytes first, and with one last
- ASCII of 64, 256 and 1,024 bytes

The characters of 2 bytes are Latin-1 letters, those of 3 bytes CJK
ideographs, and those of 4 bytes emoji. `src/string_workloads.hpp` ports the
TypeScript suite's generator, with its seeds, its alphabets and its lengths
in characters, so that the shapes that both suites have hold the same bytes,
which `tests/benchmarks_test.cpp` checks against a hash of the bytes that the
TypeScript generator made of each shape. The TypeScript suite's 31 and 33
characters with the last of 2 bytes sit on V8's limits, and are left out.
The shapes of 64 and 1,024 bytes, and those with one character of 2 bytes
first or last, part a check of UTF-8 that reads character by character
from one that reads blocks of 16 bytes with SIMD, as protobuf's does, and
tafla's from 16 bytes where the target has NEON or SSSE3.

The codecs are the comparison's, each with an overload for the table of
strings:

- The suite times string fields, so **tafla** writes a table of 16 string
  fields, rather than a vector of strings, which
  [Lists of strings](#lists-of-strings) times, with a `TableBuilder` and
  reads it with `get_string()`, and
  **tafla-gen**'s code of `strings.tafla`, in `generated/strings/`, writes
  the same table from its generated fields, which view the strings, and
  reads each with its getter. `strings.tafla` is a copy of the TypeScript
  suite's schema. Both write the same bytes, which the suite checks.
- **FlatBuffers** writes a vector of strings, of `schemas/strings.fbs`, with
  `CreateString()`, and reads it after its `Verifier` verifies the message.
- **protobuf** writes a repeated string, of `schemas/strings.proto`, with
  `add_items()` and `SerializeAsString()`, and reads it with
  `ParseFromArray()`.
- **msgpack-cxx** packs an array of strings into an `sbuffer`, and unpacks
  it, referencing the strings in the bytes.

Each read returns the 16 strings in a `std::array` of the comparison's
`Text`s. tafla, FlatBuffers and msgpack-cxx return views of the bytes, and
protobuf owned `std::string`s, the copies that it made as it parsed the
message, which the codec moves out of the message. The harness keeps every
result alive and destroys it in its loop, alike for every codec, and nothing
reads the strings' characters after a codec returns them. Before timing,
every codec must read back every string, and each benchmark times tafla's
codec again as an A/A pair.

```sh
cmake --build build --target tafla_strings tafla_allocation
uptime
build/benchmarks/tafla_strings --markdown
build/benchmarks/tafla_allocation --strings
```

`tafla_strings` takes the comparison's options, and prints each codec's
encoded sizes after the timings. `tafla_allocation --strings` counts the
allocations of the strings suite's calls rather than the comparison's.

### Limits of the comparison

- The libraries don't do the same work to read a string. tafla checks that
  each string is UTF-8 as `get_string()` reads it, and checks nothing when it
  writes one. protobuf checks every string of a message as it parses the
  message, whether it's read or not, with utf8_range, which tests 8 bytes at a
  time for ASCII and then checks ranges of 16 bytes with NEON's table lookups,
  and again as it writes one, though it writes a string that fails that check
  anyway. FlatBuffers' `Verifier` checks only that each string lies within the
  bytes and ends in its terminator, and msgpack-cxx checks nothing. So
  FlatBuffers' and msgpack-cxx's reads show what checking costs tafla rather
  than a reader that does the same work, and protobuf's include its parse, its
  check and its copies.
- protobuf copies each string, as it parses the message, into a `std::string`
  that it allocates, and from 23 bytes into a buffer of the string's too.
  The codec moves them out of the message rather than copying them again. An
  arena, which the comparison doesn't use, would allocate them in blocks.
- msgpack-cxx's zone allocates 8 KiB or more for each message it unpacks,
  and its `sbuffer` starts at 8 KiB, as in the comparison, and FlatBuffers'
  builder at 1 KiB, doubling by copying.
- tafla's builder records up to 16 words within itself, and a string field
  takes two, so it allocates an array for the words of the 16 strings, and
  then the table.
  tafla-gen's code counts the table's length first and allocates it alone.

### Results

Two full runs on 2026-12-15, interleaved with the comparison's runs above,
of main at 1ca5d4a, on an Apple M2 Pro with 32 GB in macOS 27.0.1, compiled
by Apple clang 21.0.0 with `-O3 -DNDEBUG`, CMake's Release flags, without
`-march=native`, with Homebrew's FlatBuffers 26.12.11, protobuf 37.0 and
msgpack-cxx 9.0.0. Each took 117 seconds. The 1-minute load average was
between 1.67 and 2.41 at the runs' starts and ends, on the 10 cores. The
median round was within 3% of the fastest for 634 of the 648 codecs' runs
of a benchmark, and more than 5% above it only for msgpack-cxx's writes of
the longest strings that aren't ASCII, whose buffer grows by copying, up to
46%, for FlatBuffers' write of 512 characters of 2 bytes, by 6%, and for
tafla-gen's read of 8 characters with one of 2 bytes, by 8 to 9%. The two
runs' fastest rounds were within 2% of each other for 314 of the 324, and
within 5% for all but FlatBuffers' write of 341 characters of 3 bytes, by
7.3%, and msgpack-cxx's of 256 characters of 4 bytes, by 9.0%. tafla's A/A
pair was within 1.3% of tafla's in every benchmark.

Fastest round of the two runs in µs per call, and its ratio to tafla's, with
the length of each string in bytes:

| Serialize 16 strings of     | Bytes | tafla |      tafla-gen |   flatbuffers |      protobuf |        msgpack |
| --------------------------- | ----: | ----: | -------------: | ------------: | ------------: | -------------: |
| empty                       |     0 | 0.116 | 0.0378 (0.33×) | 0.157 (1.35×) | 0.524 (4.52×) | 0.0703 (0.61×) |
| 3 chars of ASCII            |     3 | 0.132 | 0.0524 (0.40×) | 0.180 (1.36×) | 0.594 (4.50×) |  0.120 (0.91×) |
| 7 chars of ASCII            |     7 | 0.128 | 0.0476 (0.37×) | 0.198 (1.55×) | 0.651 (5.09×) |  0.139 (1.09×) |
| 8 chars of ASCII            |     8 | 0.123 | 0.0449 (0.37×) | 0.182 (1.48×) | 0.555 (4.51×) |  0.103 (0.84×) |
| 8 chars, one of 2 bytes     |     9 | 0.126 | 0.0474 (0.38×) | 0.165 (1.31×) | 0.612 (4.86×) | 0.0991 (0.79×) |
| 16 chars of ASCII           |    16 | 0.124 | 0.0459 (0.37×) | 0.196 (1.58×) | 0.579 (4.67×) |  0.116 (0.94×) |
| 17 chars of ASCII           |    17 | 0.159 | 0.0808 (0.51×) | 0.184 (1.16×) | 0.590 (3.71×) |  0.120 (0.75×) |
| 16 chars, two of 2 bytes    |    18 | 0.156 | 0.0769 (0.49×) | 0.178 (1.14×) | 0.617 (3.96×) |  0.116 (0.74×) |
| 15 chars, one of 4 bytes    |    18 | 0.156 | 0.0770 (0.49×) | 0.177 (1.13×) | 0.680 (4.36×) |  0.116 (0.74×) |
| 22 chars of ASCII           |    22 | 0.191 |  0.113 (0.59×) | 0.215 (1.13×) | 0.684 (3.58×) |  0.152 (0.80×) |
| 23 chars of ASCII           |    23 | 0.196 |  0.117 (0.60×) | 0.218 (1.11×) | 0.973 (4.96×) |  0.157 (0.80×) |
| 8 chars of 3 bytes          |    24 | 0.160 | 0.0798 (0.50×) | 0.200 (1.25×) | 0.961 (6.01×) |  0.120 (0.75×) |
| 32 chars of ASCII           |    32 | 0.168 | 0.0867 (0.52×) | 0.204 (1.21×) | 0.899 (5.35×) |  0.129 (0.77×) |
| 33 chars of ASCII           |    33 | 0.169 | 0.0922 (0.55×) | 0.195 (1.15×) | 0.905 (5.36×) |  0.134 (0.79×) |
| 21 chars of 3 bytes         |    63 | 0.217 |  0.137 (0.63×) | 0.281 (1.29×) | 1.207 (5.56×) |  0.184 (0.85×) |
| 64 chars of ASCII           |    64 | 0.140 | 0.0612 (0.44×) | 0.220 (1.57×) | 0.884 (6.31×) |  0.106 (0.76×) |
| 32 chars of 2 bytes         |    64 | 0.141 | 0.0617 (0.44×) | 0.221 (1.57×) | 0.966 (6.85×) |  0.106 (0.75×) |
| 16 chars of 4 bytes         |    64 | 0.141 | 0.0616 (0.44×) | 0.221 (1.57×) | 0.949 (6.73×) |  0.106 (0.75×) |
| 32 chars of 3 bytes         |    96 | 0.138 | 0.0678 (0.49×) | 0.274 (1.99×) | 1.050 (7.61×) |  0.109 (0.79×) |
| 256 chars of ASCII          |   256 | 0.191 |  0.102 (0.53×) | 0.460 (2.41×) | 1.136 (5.95×) |  0.153 (0.80×) |
| 255 chars, first of 2 bytes |   256 | 0.192 |  0.102 (0.53×) | 0.454 (2.36×) | 1.365 (7.11×) |  0.153 (0.80×) |
| 255 chars, last of 2 bytes  |   256 | 0.192 |  0.102 (0.53×) | 0.457 (2.38×) | 1.193 (6.21×) |  0.153 (0.80×) |
| 256 chars of 3 bytes        |   768 | 0.267 |  0.196 (0.73×) | 0.802 (3.00×) | 2.564 (9.60×) |  0.406 (1.52×) |
| 1,024 chars of ASCII        | 1,024 | 0.306 |  0.242 (0.79×) | 1.129 (3.69×) | 2.317 (7.57×) |  0.775 (2.53×) |
| 341 chars of 3 bytes        | 1,023 | 0.306 |  0.244 (0.80×) | 1.007 (3.29×) | 3.230 (10.6×) |  0.760 (2.48×) |
| 512 chars of 2 bytes        | 1,024 | 0.307 |  0.242 (0.79×) | 1.125 (3.66×) | 3.115 (10.1×) |  0.777 (2.53×) |
| 256 chars of 4 bytes        | 1,024 | 0.306 |  0.242 (0.79×) | 1.095 (3.58×) | 3.095 (10.1×) |  0.767 (2.51×) |

| Deserialize 16 strings of   | Bytes |  tafla |      tafla-gen |     flatbuffers |      protobuf |       msgpack |
| --------------------------- | ----: | -----: | -------------: | --------------: | ------------: | ------------: |
| empty                       |     0 | 0.0238 | 0.0168 (0.71×) |  0.0396 (1.66×) | 0.583 (24.5×) | 0.182 (7.65×) |
| 3 chars of ASCII            |     3 | 0.0282 | 0.0216 (0.77×) |  0.0398 (1.41×) | 0.644 (22.8×) | 0.212 (7.52×) |
| 7 chars of ASCII            |     7 | 0.0263 | 0.0213 (0.81×) |  0.0394 (1.50×) | 0.667 (25.4×) | 0.212 (8.06×) |
| 8 chars of ASCII            |     8 | 0.0262 | 0.0190 (0.73×) |  0.0397 (1.52×) | 0.606 (23.1×) | 0.211 (8.05×) |
| 8 chars, one of 2 bytes     |     9 | 0.0852 | 0.0719 (0.84×) |  0.0396 (0.46×) | 0.667 (7.83×) | 0.213 (2.50×) |
| 16 chars of ASCII           |    16 | 0.0262 | 0.0189 (0.72×) |  0.0395 (1.51×) | 0.615 (23.5×) | 0.214 (8.17×) |
| 17 chars of ASCII           |    17 | 0.0297 | 0.0225 (0.76×) |  0.0397 (1.34×) | 0.620 (20.9×) | 0.212 (7.14×) |
| 16 chars, two of 2 bytes    |    18 | 0.0797 | 0.0717 (0.90×) |  0.0395 (0.50×) | 0.660 (8.28×) | 0.213 (2.67×) |
| 15 chars, one of 4 bytes    |    18 | 0.0801 | 0.0720 (0.90×) |  0.0396 (0.49×) | 0.733 (9.15×) | 0.214 (2.67×) |
| 22 chars of ASCII           |    22 | 0.0297 | 0.0225 (0.76×) |  0.0397 (1.34×) | 0.683 (23.0×) | 0.212 (7.14×) |
| 23 chars of ASCII           |    23 | 0.0296 | 0.0227 (0.77×) |  0.0397 (1.34×) | 0.951 (32.1×) | 0.211 (7.13×) |
| 8 chars of 3 bytes          |    24 | 0.0987 | 0.0870 (0.88×) |  0.0395 (0.40×) | 1.012 (10.3×) | 0.213 (2.16×) |
| 32 chars of ASCII           |    32 | 0.0297 | 0.0226 (0.76×) |  0.0394 (1.33×) | 0.923 (31.1×) | 0.269 (9.06×) |
| 33 chars of ASCII           |    33 | 0.0387 | 0.0311 (0.80×) |  0.0396 (1.02×) | 0.928 (24.0×) | 0.268 (6.93×) |
| 21 chars of 3 bytes         |    63 |  0.143 |  0.128 (0.90×) |  0.0395 (0.28×) | 1.167 (8.16×) | 0.270 (1.89×) |
| 64 chars of ASCII           |    64 | 0.0389 | 0.0313 (0.80×) |  0.0393 (1.01×) | 0.947 (24.3×) | 0.269 (6.92×) |
| 32 chars of 2 bytes         |    64 |  0.152 |  0.145 (0.95×) |  0.0394 (0.26×) | 0.999 (6.57×) | 0.268 (1.76×) |
| 16 chars of 4 bytes         |    64 |  0.153 |  0.145 (0.95×) |  0.0397 (0.26×) | 0.990 (6.47×) | 0.269 (1.76×) |
| 32 chars of 3 bytes         |    96 |  0.189 |  0.176 (0.93×) |  0.0395 (0.21×) | 1.069 (5.66×) | 0.269 (1.42×) |
| 256 chars of ASCII          |   256 | 0.0925 | 0.0793 (0.86×) |  0.0396 (0.43×) | 1.143 (12.4×) | 0.268 (2.90×) |
| 255 chars, first of 2 bytes |   256 |  0.189 |  0.181 (0.96×) |  0.0396 (0.21×) | 1.322 (6.99×) | 0.266 (1.41×) |
| 255 chars, last of 2 bytes  |   256 |  0.120 |  0.110 (0.92×) |  0.0396 (0.33×) | 1.175 (9.79×) | 0.268 (2.23×) |
| 256 chars of 3 bytes        |   768 |  1.075 |  1.065 (0.99×) | 0.0398 (0.037×) | 2.405 (2.24×) | 0.267 (0.25×) |
| 1,024 chars of ASCII        | 1,024 |  0.286 |  0.272 (0.95×) |  0.0397 (0.14×) | 1.976 (6.91×) | 0.267 (0.93×) |
| 341 chars of 3 bytes        | 1,023 |  1.406 |  1.391 (0.99×) | 0.0397 (0.028×) | 2.955 (2.10×) | 0.267 (0.19×) |
| 512 chars of 2 bytes        | 1,024 |  1.409 |  1.399 (0.99×) | 0.0399 (0.028×) | 2.772 (1.97×) | 0.268 (0.19×) |
| 256 chars of 4 bytes        | 1,024 |  1.414 |  1.402 (0.99×) | 0.0400 (0.028×) | 2.758 (1.95×) | 0.268 (0.19×) |

Reads:

- tafla reads every shape faster than protobuf. Where the strings are long
  and not ASCII, it takes 0.45 of protobuf's time for 768 bytes of
  characters of 3 bytes, 1.08 µs against 2.41 µs, and 0.48 to 0.51 for
  1,024 bytes of characters of 2, 3 and 4 bytes, 1.41 µs against 2.76 to
  2.96 µs. Below them protobuf's parse outweighs its check: it takes
  0.58 µs for the 16 empty strings, and tafla reads strings of 9 to 96
  bytes that aren't ASCII in 0.10 to 0.18 of protobuf's time.
- What text that isn't ASCII adds to a read, over ASCII of the same length,
  is mostly what it costs to check. At 1,024 bytes, it adds 1.12 to 1.13 µs
  to tafla's read and 0.78 to 0.98 µs to protobuf's: tafla's
  `valid_utf8_blocks()` checks them in blocks of 16 bytes with NEON, about
  0.07 ns a byte whatever the characters, about 14 GB a second, where tafla
  checks ASCII at about 60 GB a second. At 64 bytes it adds 0.11 µs to
  tafla's and 0.04 to 0.05 µs to protobuf's, and at 24 bytes of characters
  of 3 bytes, over 23 bytes of ASCII, 0.07 µs to tafla's and 0.06 µs to
  protobuf's. 16 characters with two of 2 bytes, or 15 with one of 4 bytes,
  18 bytes, add 0.05 µs to tafla's read over 17 bytes of ASCII and 0.04 to
  0.11 µs to protobuf's, and one character of 2 bytes among 8 adds 0.06 µs
  to each.
- A character of 2 bytes first in 256 bytes of ASCII adds 0.10 µs to tafla's
  read, which then checks the rest in blocks of 16 bytes, and 0.18 µs to
  protobuf's. One last adds 0.03 µs to each.
- tafla reads 16 strings of ASCII in 24 to 39 ns at every length to 64 bytes,
  and 1,024 bytes in 0.29 µs. tafla-gen's getters read ASCII of up to 256
  bytes in 0.72 to 0.86 of tafla's time, unrolled 16 times where the codec by
  hand loops; at 768 bytes and more of characters that aren't ASCII the two
  take the same time. FlatBuffers takes 39 to 40 ns whatever the strings, and
  msgpack-cxx 0.18 to 0.27 µs, neither checking them. Past 22 bytes, protobuf
  allocates each string's buffer, and its read of 23 bytes of ASCII takes
  0.95 µs against 0.68 µs for 22.

Writes:

- tafla-gen writes the table in 0.33 to 0.80 of the time of tafla's
  builder, in one allocation of the table's exact length. The builder
  holds 16 words within itself, and a string field takes two, so it also
  allocates an array of 256 bytes for the words of the 16.
- msgpack-cxx writes strings of up to 256 bytes in 0.61 to 1.09 of tafla's
  time, into the 8 KiB `sbuffer` that it allocates for each message, and
  longer ones in 1.52 to 2.53 of it, reallocating it. FlatBuffers writes in
  1.11 to 1.58 of tafla's time up to 33 bytes, and in 1.29 to 3.69 of it
  from 63 bytes, as its builder doubles from 1 KiB by copying: 67 KB in 8
  allocations for strings of 1,024 bytes. protobuf takes 3.6 to 10.6 times
  as long, copying each string into its message, in 18 allocations, or 34
  past 22 bytes, and checking it again as it writes it.
- Writes don't grow with the strings' length below 256 bytes: tafla,
  tafla-gen and msgpack-cxx write strings of 64 bytes faster than those of
  17 to 33, and among those of up to 33 bytes, those of 22 and 23 bytes
  most slowly. This wasn't investigated.

`tafla_allocation --strings` counts no allocation in a read of tafla,
tafla-gen or FlatBuffers. protobuf's allocates 20 times, or 36 times past 22
bytes, and msgpack-cxx's zone 8,768 bytes in 4. A write allocates twice in
tafla, once in tafla-gen, once to 8 times in FlatBuffers, 18 or 34 times in
protobuf, and once to 3 times in msgpack-cxx. tafla writes 128 bytes for the
16 empty strings, an offset and a length of 4 bytes each for every string,
which its characters follow; FlatBuffers writes 216, protobuf 32 and
msgpack-cxx 19. For strings of 1,024 bytes the four write 16,512, 16,600,
16,432 and 16,435 bytes.

## Lists of strings

`tafla_lists` times how the code that tafla-gen generates from
`lists.tafla`, a copy of the TypeScript suite's schema, into
`generated/lists/` writes and reads lists of 10, 100 and 10,000 distinct
strings of 16 and 256 characters of ASCII and of 8 characters of 3 bytes in
UTF-8. `src/lists.hpp` makes them as the TypeScript suite of lists does, from
its xorshift with the same seeds, which `tests/benchmarks_test.cpp` checks
against values that the TypeScript suite printed. Each list is written two
ways:

- **tafla-gen [string]**, `StringList`, a vector of strings, whose items are
  the strings' UTF-8, written from a span of `std::string_view`s and read
  through its getter's `tafla::StringVector`: every string at once with
  `to_vector()`, which checks the strings' UTF-8 as one run, and the last
  string from its ends alone with `get()`. The suite checks that it writes the
  bytes that `TableBuilder::set_string_vector()` writes.
- **tafla-gen [Name]**, `NameList`, a vector of tables of one string each,
  which is how a schema holds a list of strings without vectors of strings.
  Its generic fields write a `std::views::transform()` of the strings into
  each table's fields as they're written, without allocating them, and each
  string is read through a reader of its table: every string by iterating
  the items, which reads each item's end once, and the last with `get()`.

**tafla-gen [string] A/A** times the vector of strings again, an A/A pair
whose ratio shows the harness's noise. Each list is serialized, deserialized
into a `std::vector<std::string_view>` of its strings, viewed in the bytes,
and read for its last string. Before timing, every variant must read back
every string, and the last one. The method is the comparison's, and the
program takes its arguments. After the timings, it prints each list's
encoded size: a vector of strings takes 4 bytes for each string beside the
strings' UTF-8, and 8 for the table's offset and the vector's count, and a
vector of tables of one string each takes 12 for each string.

```sh
cmake --build build --target tafla_lists
uptime
build/benchmarks/tafla_lists --markdown
```

Use `--quick` for a short check of every list.

### Results

Two full runs on 2026-12-15, interleaved with the comparison's runs above,
of main at 1ca5d4a, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
compiled by Apple clang 21.0.0, through the machine's benchmark lock. Each
took 30 seconds. The 1-minute load average was between 1.88 and 2.05 at
the runs' starts and ends, on the 10 cores. The median round was within 3%
of the fastest for 155 of the 162 variants' runs; the writes of 10,000
strings of 256 characters were 4–11% above it in every variant, of 2.6 MB
tables that each call allocates. The two runs' fastest rounds were within
2% of each other for 75 of the 81, and within 5% for all but the A/A
pair's write of 10,000 strings of 256 characters, by 5.6%, and the vector
of tables' read of 10 strings of 16 characters, by 8.1%. The A/A pair
agreed with the vector of strings within 1.1%.

Fastest round of the two runs in µs per call, and its ratio to the vector
of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.0314 | 0.0510 (1.62×) | 0.0313 (1.00×) |
| 10 × 16 chars of ASCII: deserialize | 0.0326 | 0.0310 (0.95×) | 0.0325 (1.00×) |
| 10 × 16 chars of ASCII: read the last string | 0.00177 | 0.00221 (1.25×) | 0.00178 (1.01×) |
| 10 × 256 chars of ASCII: serialize | 0.0654 | 0.0809 (1.24×) | 0.0654 (1.00×) |
| 10 × 256 chars of ASCII: deserialize | 0.0697 | 0.0700 (1.00×) | 0.0703 (1.01×) |
| 10 × 256 chars of ASCII: read the last string | 0.00558 | 0.00613 (1.10×) | 0.00552 (0.99×) |
| 10 × 8 chars of 3 bytes: serialize | 0.0562 | 0.0707 (1.26×) | 0.0561 (1.00×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.0516 | 0.0808 (1.57×) | 0.0515 (1.00×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.00632 | 0.00662 (1.05×) | 0.00631 (1.00×) |
| 100 × 16 chars of ASCII: serialize | 0.145 | 0.315 (2.17×) | 0.144 (0.99×) |
| 100 × 16 chars of ASCII: deserialize | 0.120 | 0.152 (1.27×) | 0.121 (1.01×) |
| 100 × 16 chars of ASCII: read the last string | 0.00179 | 0.00223 (1.25×) | 0.00179 (1.00×) |
| 100 × 256 chars of ASCII: serialize | 0.515 | 0.658 (1.28×) | 0.515 (1.00×) |
| 100 × 256 chars of ASCII: deserialize | 0.504 | 0.536 (1.06×) | 0.504 (1.00×) |
| 100 × 256 chars of ASCII: read the last string | 0.00553 | 0.00613 (1.11×) | 0.00554 (1.00×) |
| 100 × 8 chars of 3 bytes: serialize | 0.386 | 0.534 (1.38×) | 0.386 (1.00×) |
| 100 × 8 chars of 3 bytes: deserialize | 0.293 | 0.607 (2.07×) | 0.294 (1.00×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.00631 | 0.00666 (1.06×) | 0.00636 (1.01×) |
| 10,000 × 16 chars of ASCII: serialize | 24.490 | 30.239 (1.23×) | 24.523 (1.00×) |
| 10,000 × 16 chars of ASCII: deserialize | 10.425 | 12.994 (1.25×) | 10.341 (0.99×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.00179 | 0.00224 (1.25×) | 0.00180 (1.01×) |
| 10,000 × 256 chars of ASCII: serialize | 76.738 | 82.817 (1.08×) | 76.042 (0.99×) |
| 10,000 × 256 chars of ASCII: deserialize | 49.403 | 52.115 (1.05×) | 49.511 (1.00×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.00556 | 0.00611 (1.10×) | 0.00553 (0.99×) |
| 10,000 × 8 chars of 3 bytes: serialize | 37.663 | 52.164 (1.39×) | 37.536 (1.00×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 27.335 | 58.732 (2.15×) | 27.257 (1.00×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.00630 | 0.00660 (1.05×) | 0.00631 (1.00×) |

- The vector of strings is written in 0.46–0.93 times the time of the
  vector of tables of one string each: 0.46 for 100 strings of 16
  characters of ASCII, and 0.93 for 10,000 of 256.
- Every string is read in 0.47–1.05 times the time: 0.47–0.64 for strings
  of 3 bytes, whose UTF-8 `to_vector()` checks as one run, in blocks of 16
  bytes, 0.79–0.80 for 100 and 10,000 strings of 16 characters of ASCII,
  0.94–1.00 for strings of 256 characters, and 1.05 for 10 strings of 16
  characters, which the vector of tables reads in 31 ns against 33 ns.
- The last string is found in 0.80–0.95 times the time, without a reader of
  a table around it.

A vector of strings takes 4 bytes for each string beside its UTF-8, and a
vector of tables 12: 208 bytes against 288 for 10 strings of 16
characters, and 200,008 against 280,008 for 10,000.

## Nested builders

`tafla_builders` times how `TableBuilder` writes tables nested in other
tables, from a builder of each table and in place. Every language's suite
writes the same shapes with the same values, which `src/nested_builders.hpp`
makes:

- **chain of N tables**, for N of 10, 200 and 400: an innermost table of a
  string of 100 `c`s, nested in N tables of the string and the table before
  it, the last of which is the root.
- **deep tree (depth 12, fanout 2)** and **wide tree (depth 4, fanout 10)**:
  each node holds its level, as a uint32, and a vector of `fanout` nodes of
  the level below, and each of the 4,096 or 10,000 leaves holds a uint32 of
  1, a float64 of 2 and a string of 20 `d`s.
- **vector of 100,000 tables of a uint32**, each the item's index, and
  **vector of 5,000 tables of a string**, each a uint32 of 1 and a string of
  300 `e`s, in a root of the vector.
- **padded nesting of depth D**, for D of 1, 10, 100 and 400: a root of a
  table of level D, where the table of level k holds a uint8 of 1 and the
  table of level k − 1, and that of level 0 the innermost table, an array of
  four float64 and 500 arrays of 200 bytes. The float64 array makes every
  table around it start at a multiple of 8, so each is padded.

The table shapes follow, which `src/table_shapes.hpp` makes: the shapes that
later changes to `TableBuilder` must hold, where a builder could switch
between copying and keeping a value. Each is a table nested in a root of
one field, but for the padded document and the vectors:

- **table of 1,000 uint8 arrays of 63 B** and **of 255 B**: every array the
  same bytes of 9.
- **table of 100 int16 arrays of 1,000**, each element its index − 500, and
  **table of 100 float64 arrays of 1,000**, each element its index + 0.5,
  after a uint8 of 1, so that every array is padded to a multiple of 8.
- **table of 2,000 strings of 63 B**, **64 B**, **255 B** and **256 B**, each
  of `s`s.
- **padded document of 1,000 rows**: a root of a uint8 array of one byte and
  a document of a uint32 of 1,000, an int32 column of each row's index and a
  float64 column of each row's index + 0.5, which is padded to a multiple of
  8.
- **table of 16 strings of 8 B**, **of 100** and **of 20,000**, each of 8
  `h`s.
- **vector of 5,000 tables of 32 B**, each a uint32 of its index and a
  string of 16 `r`s, and **vector of 1,000 tables of 512 B**, each a uint32
  of its index and a float32 array of 124 elements, each its index + 0.25.
- **table of 20,000 uint32s**, each its index.
- **rejected vector of 2,000 tables of 1,000 B**: a root of `uint16` offsets
  and a vector of tables of `uint16` offsets, each a uint8 array of 996
  bytes, which make it far too long for its offsets, so the builder
  rejects it. Each way must throw the `BuildError` of a table too long for
  `uint16` offsets, for the root's field at 2,004,004 bytes, and nothing
  else.

Each shape is written two or three ways, the first of which the others'
ratios compare with:

- **builders**: a builder of each table, moved into its parent with
  `set_table(std::move(builder))`, or into the vector of `NestedTable`s that
  `set_vector()` takes.
- **builders, by reference**: the same builders nested by `const` reference,
  for every shape but the trees and the padded nestings. A chain's builder
  is nested in the next and then replaced by it, and a vector's builders are
  kept in a `std::vector<TableBuilder>` until the root is written.
- **in place**: every table with `set_table(fields, fill)` and
  `set_vector(count, fields, fill)`, from the root down.

Every variant writes its table with `to_bytes()`. Before timing, each
shape's variants must write the same bytes, which read back as the shape:
every level of a chain and its string, every node's level and every leaf of
a tree, every item of a vector, and every level of a padded nesting and the
arrays of its innermost table, whose float64 array must start at a multiple
of 8, and every value of a table shape, whose float64 arrays must start at
a multiple of 8 too. `tests/benchmarks_test.cpp` checks every shape, and
the size of its table. The method is the comparison's, and the program
takes its arguments.

The vector of 100,000 tables of a uint32 is the suite's long shape, which
every language leaves out of a default run. `--long` adds it.

```sh
cmake --build build --target tafla_builders
uptime
build/benchmarks/tafla_builders --long --markdown
```

The full run took about 10 seconds with `--long`, and `--quick` under a
second, before the shapes that later changes to `TableBuilder` must hold
were added, which make both longer.
