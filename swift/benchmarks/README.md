# Benchmarks

`swift run -c release Comparison` compares tafla's Swift runtime, the `Tafla`
library of `..`, with other Swift libraries that encode small tables and
numeric columns. It runs the workloads of the TypeScript comparison in
`typescript/benchmarks/`, with the same values, so that the languages'
numbers compare, `swift run -c release Lists` how tafla-gen's code
writes and reads lists of strings, as [Lists of strings](#lists-of-strings)
describes, `swift run -c release Strings` how tafla and the other libraries
write and read strings, as [Strings](#strings) describes, and
`swift run -c release Builders` how `TableBuilder` writes
builders nested in builders, as [Nested builders](#nested-builders)
describes. It's a package of its own, which depends on the runtime's
package at `..`, so that the runtime's package depends on none of the
libraries. Run the commands below from this directory.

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

Each shape is serialized into new bytes and deserialized into the types of
`Sources/Workloads`, which own their strings and columns. Column `a` of each
document is also summed through each library's per-element accessor, which
reads tafla's column in place. `Sources/Workloads` ports the TypeScript
generator, so the inputs are the same values, which its tests check against
values that the TypeScript generator printed.

Four more groups time only tafla's bytes of the vector of nested tables and
of the array of structs, read in two ways: **read the last item**, which a
reader can find without reading the others, and **sum every item**. Each way
sums the three float32s of the items it reads as `Double`s, rather than
collecting items of its own, and `Sources/Codecs/ItemAccess.swift` holds
them:

- **tafla** reads with `TableReader`'s getters by hand: each item in place,
  from `Vector.itemInPlace(at:)`, and the structs from the bytes of
  `structArray(at:size:)`, with `Float(littleEndianBytes:at:)`.
- **tafla-gen** reads with the generated getters, `items`, which return views
  of the vector and of the array, whose subscripts read one item.
- **tafla-gen A/A** reads with the generated getters again, an A/A pair that
  shows the harness's noise.

Three groups after them, **nested writes**, time only tafla's writes of the
tables nested in the workloads, with the documents' and the vector's values,
in two ways that write the same bytes. `Sources/Codecs/TaflaCodec.swift`
holds both:

- **in place**, the reference of these groups, is the tafla codec's
  `serializeDocument(_:)` and `serializeList(_:)`, which record each nested
  table among its parent's fields with `setTable(fields:_:)` and
  `setVector(count:fields:_:)`.
- **separate builders** makes a `TableBuilder` of each nested table in every
  call, and nests it in its parent with `setTable(_:alignment:)`, and the
  vector's items, an array of `NestedTable`s, with `setVector(_:)`.

The groups are **nested writes: document of 100 rows** and **of 100,000
rows**, whose columns' table is the one nested table, and **nested writes:
vector of 100 nested tables**, whose items and their pairs are 200 tables
nested in the root. The small document shows what one nested builder costs,
the large one the copy of its columns, and the vector the cost of each of
many. Every language's comparison has these groups and variants, with these
names. They time what a builder costs, not how often an application nests
one.

`swift run -c release Encoding` prints each library's encoded sizes and what
it does with a truncated document, as the other comparisons do. On macOS, the
comparison prints what each benchmark's call allocates too.

### What differs from TypeScript

- There are no `number[]` inputs. Swift's columns are typed already.
- The workloads' types own their columns, so every codec's read of a
  document copies them out of the bytes, and tafla's isn't the constant time
  of the other languages' views. tafla's `ArrayView`, like the standard
  library's `Span`, is nonescapable: it can't outlive the call that read it,
  nor be stored in a type that can, so a type that holds columns holds
  arrays. tafla copies each column with `Array(_:)` of its `ArrayView`, and
  FlatBuffers with its `withUnsafePointerTo…()`, each in one copy, protobuf's
  decoded arrays move into the output, and MessagePack decodes each element.
  Summing column `a` reads it in place, through `ArrayView`'s subscript.
- Strings are copies in every library, since a `String` owns its bytes: the
  record's 16-byte name, one byte longer than a `String` holds within itself,
  allocates 64 bytes in each read.
- tafla's Swift runtime has no `StructWriter` or `readUint32()`. The tafla
  codec writes the fixed-size record with the standard library's
  `storeBytes(of:toByteOffset:as:)`, as tafla's README recommends for such
  records, and reads it with `TableReader`'s getters, which check each read's
  range. tafla-gen's struct writes it with the generated `serialize()`, which
  appends each scalar's bytes, and reads it with its `init(_:)`, which loads
  them at fixed offsets.
- There's no row of a document serialized into reused bytes, as the Go and
  TypeScript suites have: tafla-gen's Swift writes into new bytes only.
- Each codec returns the bytes of its library's own type: `[UInt8]`, but
  `Data` for MessagePack, whose encoder and decoder take nothing else.
- `yarn bench`'s benchmarks of each getter and setter aren't ported.

## Libraries

| Library                            | Why it's comparable                                                                                        |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `Tafla` (`..`)                     | The reference that the others are compared with.                                                           |
| tafla-gen's code                   | tafla's tables, written and read by the code that tafla-gen generates.                                     |
| `google/flatbuffers` 26.12.11      | Zero-copy tables with offsets and vectors, like tafla.                                                     |
| `apple/swift-protobuf` 1.43.0      | Swift's protobuf, the most used schema-based codec, with packed repeated floats.                           |
| `nnabeyang/swift-msgpack` 1.2.1    | MessagePack through `Codable`: a schemaless format, whose tables are maps with their keys.                 |
| `RawSpan` (the standard library's) | For the fixed-size record only: fields at fixed offsets, which tafla's README recommends for such records. |

Swift has no MessagePack library as widely used as Go's or Rust's. The most
starred, `a2/MessagePack.swift`, was last released in 2020, and
`Flight-School/MessagePack` is archived. `hirotakan/MessagePacker` and
`fumoboy007/msgpack-swift`, which encode through `Codable` too, were last
released in 2023 and 2024. swift-msgpack is the one that's maintained, with
releases through 2026, and it packs the workloads' own `Codable` types, as
Go's msgpack packs them through reflection.

Each library is used as its documentation shows, and as the other
comparisons use their counterparts:

- **tafla** writes with `TableBuilder`, recording the document's columns
  and the vector's items, with their pairs, in place among their parent's
  fields, with `setTable(fields:_:)` and `setVector(count:fields:_:)`, as
  Go's `SetTableFunc()` and C#'s `SetTable(fields, fill)` are given closures,
  and each array in bulk, into a table of its exact size. A builder records
  its first four fields within itself, and more in an array, until `bytes()`
  writes them. Readers check the document's version, and copy columns out of
  their `ArrayView`s with `Array(_:)`. The array of structs is written with
  `storeBytes(of:toByteOffset:as:)` into an array, which the builder keeps
  with `setStructArray(_:size:alignment:)`, and read from the bytes of
  `structArray(at:size:)` with `Float(littleEndianBytes:at:)`.
- **tafla-gen** is the code that tafla-gen generates from `workloads.tafla`,
  in `Sources/GeneratedTafla`. A message's fields' `serialize()` counts the
  table's length with a `TableSizer`, and then writes every field, nested
  tables included, into bytes of that length with a `TableWriter`, in one
  allocation. Its readers are nonescapable views of the bytes, whose getters
  read each field when it's asked for. It takes the workloads' types, as the
  other codecs do, so it collects the generated fields of the vector's items
  and the array's structs into an array in each call, as the protobuf codec
  collects its messages. Every suite has a copy of the schema; after changing
  them, regenerate the code as `rust/gen/README.md` describes.
- **FlatBuffers** builds each message with a new `FlatBufferBuilder` of the
  default 1 KiB, which grows by doubling, and each table with the functions
  that `flatc --swift` generates from `schemas/workloads.fbs`, in
  `Sources/GeneratedFlatBuffers`. Columns are written in bulk with
  `createVector(_:)`, and the vector of structs with
  `createVector(ofStructs:)` from an array of flatc's structs. A message is
  the builder's `sizedByteArray`, a copy of its bytes. Readers read the bytes
  through `ByteBuffer(bytes:)`, which shares the array, verify each message
  with `getCheckedRoot(byteBuffer:)`, as the Rust and TypeScript comparisons
  verify it, and copy columns with `withUnsafePointerTo…()`. That buffer's
  `count` is the column's count of elements rather than of bytes, so the
  codec copies the elements' bytes from its start, which the verifier
  checked.
- **protobuf** builds the messages that protoc-gen-swift generates from
  `schemas/messages.proto`, in `Sources/GeneratedProtobuf`, from the input,
  and writes them with `serializedBytes()`, which sizes the bytes first, and
  reads them with `init(serializedBytes:)`. Its messages hold their strings
  and repeated fields as Swift's values, so building one shares the input's
  columns, and the decoded columns move into the output. protobuf has no
  structs, so the array of them is a repeated message of the three floats,
  which protobuf writes as fixed32s.
- **msgpack** packs the workloads' own `Codable` types with
  `MsgPackEncoder`, which packs a struct as a map with its field names, as
  msgpackr packs an object, and reads them with `MsgPackDecoder`, both kept
  by the codec. The array of structs packs each struct, and the table that
  holds them, as an array of its fields in order, without their names, as
  every language's MessagePack codec packs that fixed shape. It packs each
  integer in the fewest bytes that hold it, as rmp-serde does, so its record
  and documents are a few bytes shorter than Go's msgpack's.
- **RawSpan** writes the fixed-size record into 12 new bytes with
  `UnsafeMutableRawBufferPointer.storeBytes(of:toByteOffset:as:)`, and reads
  it with `RawSpan.unsafeLoadUnaligned(fromByteOffset:as:)`, after checking
  that the bytes hold it, since a load past them would stop the program.

A field that FlatBuffers or protobuf bytes leave out reads as a default, or
`nil`, which their codecs throw as an error, since every workload has it.

## Method

`Sources/Harness` calibrates each variant to about 20 ms, then refines the
count after 3 warm-up rounds. It times each variant, and an A/A copy that
reuses the first variant's loop, once per round for at least 30 rounds. The
copy is the same machine code, so that its ratio shows the harness's noise
and not the placement of the code. Whole Williams rotations
give each variant each position and each predecessor equally often within
rounds. The item reads retain the additional `tafla-gen A/A` control.

The [shared reporter](../../typescript/benchmarks/README.md#reporting)
launches five processes. Within each process it compares median times per
call and the median of paired per-round ratios. It reports the medians of
those times and ratios across processes, each ratio's range and, where
available, median allocation counts and bytes. The published figures below
used fastest rounds from the previous alternating harness.

- Every variant has a timing loop of its own. The comparison makes each
  codec's variants with generic functions that it calls with the codec's own
  type, which the compiler specializes for it, so that each loop is code of
  its own that calls the library directly, rather than through a protocol's
  witness table. The suites' executables and the codecs' module are built
  without Swift's LLVM pass that merges functions,
  `-disable-llvm-merge-functions-pass`, which would fold the loops that
  differ only in the function that they call, such as those of every codec
  whose bytes are `[UInt8]`, into one that calls each codec's function
  through a pointer, and the codecs' closures that are alike, such as those
  that write a tree's nodes in place, into one. Swift has no JIT to share
  feedback between them. The A/A pair is one specialization run twice, so
  it shows the harness's noise rather than the effects of where code lies.
- Every result is passed to `keep(_:)`, a function of another module that is
  neither inlined nor optimized, as package-benchmark's `blackHole(_:)`, so
  that the optimizer can't leave out the work that made it. The allocation
  counts show it: every write allocates its bytes.
- Swift frees what a call allocated when the last reference to it goes,
  within the call or when `keep(_:)`'s argument is released, so no variant's
  garbage is collected in another's round.
- After the rounds, on macOS, the harness counts what each variant's calls
  allocate, through `malloc_logger`, the hook that libmalloc calls with
  every allocation of every zone, which malloc's stack logging and
  Instruments set: the allocations and reallocations, and the bytes they ask
  for, over the same number of calls as a round, the fewest of three
  samples, divided among them. Swift's arrays, strings and class instances
  are allocated through malloc, as `Data` and the libraries' own buffers
  are, and their bytes include the header that Swift's runtime adds to each
  object, 32 bytes for an array. Linux's glibc has no such hook, so there
  the harness counts nothing.
- Before timing, every codec is checked to read back exactly what it wrote,
  with floats compared by their bits, and to sum column `a` to the same bits,
  and each way of reading tafla's items to sum them to the same bits.
  tafla's separate builders must write the complete bytes that it writes in
  place, which must read back as the workload's values.
  `swift test` runs the same checks, in `Tests/CodecsTests`, with the
  workloads' values.
- The suite is built with `-c release`, SwiftPM's optimized build, which
  compiles each module with `-O` and whole-module optimization, and the
  runtime as a package dependency, as an application's release build would.

Before running the comparison, check the machine's load with `uptime`; the
comparison prints the load averages when it starts and ends.

## Running

```sh
uptime
swift run -c release Comparison
swift run -c release Encoding
```

For the comparison across processes, build once in `swift/benchmarks/`,
then run the reporter from `typescript/`. Replace `Comparison` with `Lists`,
`Strings` or `Builders` for the other suites. Each accepts `--json path`
to record a single process's rounds and positions. The standalone command
still prints one process's tables when run without that flag.

```sh
export TAFLA_SWIFT_VERSION="$(swift --version | head -n 1)"
swift build -c release
cd ../../typescript
yarn install --immutable
uptime
yarn bench:report --out runs -- ../swift/benchmarks/.build/release/Comparison
yarn bench:report --lead fastest runs/*.json
```

`TAFLA_SWIFT_VERSION` is a label that you supply: the suite reads it when it
runs, not when it's built, so give it the version of the compiler that built
the executable, which the installed compiler can since have changed from.
Without it, the report records the compiler's version as unknown.

SwiftPM doesn't rebuild a module when only its flags in `Package.swift`
change. A `.build` from before the suites were built without the pass that
merges functions keeps their merged loops, so run `swift package clean`
once before timing with it.

`--run` takes a regular
expression of the benchmarks to run, `--rounds`, `--warmup` and `--sample`,
in milliseconds, change the method, and `--quick` runs every benchmark
briefly, to check that it works. A `--run` that selects no benchmark fails
with a message, in every suite.

```sh
swift run -c release Comparison --run 'document of 100,000 rows'
swift run -c release Comparison --run '^nested writes'
```

The standalone command prints a section of tables for each group's first
variant, whose ratios are to it: tafla's for the libraries and the item
reads, and the writes in place for the nested writes. The shared reporter
does the same.

`swift test -c release` checks that every codec reads back what it wrote, as
CI does on Linux.

After changing `schemas/`, regenerate the libraries' code, with `flatc` of
the FlatBuffers version that `Package.resolved` pins, and `protoc` with the
protoc-gen-swift of the resolved swift-protobuf, which SwiftPM builds from
its checkout. Dependabot's updates of either library need the same, since
each generator's code checks its library's version.

```sh
flatc --swift -o Sources/GeneratedFlatBuffers schemas/workloads.fbs schemas/strings.fbs
swift build -c release --package-path .build/checkouts/swift-protobuf \
    --scratch-path .build/protoc-gen-swift --product protoc-gen-swift
protoc --plugin=protoc-gen-swift=.build/protoc-gen-swift/release/protoc-gen-swift \
    --proto_path=schemas --swift_out=Sources/GeneratedProtobuf \
    --swift_opt=Visibility=Public schemas/messages.proto schemas/strings.proto
```

## Code checks

`swift format` checks the package's own code, as it checks the runtime's,
with the runtime's `.swift-format`. The code that flatc and protoc-gen-swift
generate keeps their generators' style, which they rather than this package
would change:

```sh
swift format lint --strict --recursive Package.swift Tests Sources/Workloads Sources/Codecs \
    Sources/Harness Sources/Reporting Sources/Comparison Sources/Lists Sources/Strings Sources/Builders \
    Sources/Encoding Sources/GeneratedTafla Sources/GeneratedLists Sources/GeneratedStrings
```

## Limitations

- Only a little-endian host was timed. On a big-endian host, tafla reads and
  copies its columns element by element, swapping their bytes, and
  FlatBuffers' Swift builder stops the program.
- Only macOS was timed, on one machine. Linux was only built and checked,
  in CI and in Docker, where the harness counts no allocations, and CI's
  Linux job doesn't compile the macOS harness's counting either.
- Every Swift array that a codec allocates through the standard library's
  generic code costs about 70 ns on this machine, and the runtime's own
  about 40 ns, as [Results](#results) shows, which is most of a small
  write's time in every library. Another system's allocator and Swift
  runtime weigh it differently: in Docker's Linux on the same Mac, a quick
  pass wrote the fixed-size record in 38 to 50 ns rather than about 70 ns.
- The deserialize rows include copying columns out of the bytes, since the
  workloads' types own them. A reader that reads in place, as the rows that
  sum a column and that read items do, copies nothing.
- FlatBuffers' builder starts at 1 KiB and doubles by copying. A builder of
  the message's capacity, or one reused with `clear(keepingCapacity:)`,
  would make writing cheaper, but the other comparisons don't reuse their
  builders either.
- swift-msgpack decodes through `Codable`, which is slower than code
  generated for the types, as Go's `tinylib/msgp` generates it; Swift has no
  maintained library that does that.
- The code that tafla-gen generates is compiled as SwiftPM compiles an
  application's target in a release build. A project with other settings,
  such as Xcode's, or aggressive cross-module optimization, may inline more of
  it.

## Results

The nested writes have no published results yet: the run below predates
them. Time them alone, on a quiet machine, across processes:

```sh
uptime
swift build -c release
cd ../../typescript
yarn bench:report --processes 5 -- ../swift/benchmarks/.build/release/Comparison --run '^nested writes'
```

One full run on 2026-12-16, on `main` at f3f5dace, on an Apple M2 Pro with
32 GB in macOS 27.0.1, with Xcode 27.3's Swift 6.4.4, FlatBuffers 26.12.11,
swift-protobuf 1.43.0 and swift-msgpack 1.2.1, built from a clean `.build`.
It ran through the machine's benchmark lock, and took 1 minute 20 seconds,
after the quick pass. Other processes kept the 1-minute load average at 2.81
when it started and 2.11 when it ended, on the 10 cores. The median round was
within 3% of the fastest for 81 of the 84 benchmarks' variants, and within
10% for all of them, with a median of 1.5% and a largest of 8.4%, tafla's
write of the document of 100,000 rows, which allocates 1.2 MB in each call.
The A/A pair agreed within 0.6%. The same run timed the suites of
[Lists of strings](#lists-of-strings) and [Strings](#strings), one after
another.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark                                          |   tafla |        tafla-gen |    flatbuffers |        protobuf |             msgpack |          RawSpan |
| -------------------------------------------------- | ------: | ---------------: | -------------: | --------------: | ------------------: | ---------------: |
| record: serialize                                  |   0.100 |  0.0465 (0.464×) | 0.309 (3.087×) |  0.140 (1.400×) |      3.623 (36.15×) |                  |
| record: deserialize                                |  0.0507 |  0.0504 (0.994×) | 0.381 (7.520×) |  0.118 (2.323×) |      2.260 (44.56×) |                  |
| document of 100 rows: serialize                    |   0.292 |   0.127 (0.434×) | 0.502 (1.716×) |  0.592 (2.025×) |      186.9 (639.1×) |                  |
| document of 100 rows: deserialize                  |   0.193 |   0.194 (1.003×) | 0.931 (4.822×) |  1.246 (6.451×) |      148.9 (771.2×) |                  |
| document of 100 rows: sum a column per element     |  0.0356 |  0.0351 (0.986×) | 0.899 (25.27×) |  1.284 (36.09×) |     148.8 (4183.4×) |                  |
| document of 100,000 rows: serialize                |   17.90 |   17.02 (0.951×) | 80.89 (4.520×) |  434.3 (24.26×) | 184835.9 (10327.0×) |                  |
| document of 100,000 rows: deserialize              |   16.18 |   16.19 (1.000×) | 17.17 (1.061×) |  836.7 (51.71×) |  146084.6 (9027.7×) |                  |
| document of 100,000 rows: sum a column per element |   85.66 |   85.70 (1.001×) | 446.7 (5.215×) |  925.5 (10.80×) |  146039.0 (1704.8×) |                  |
| vector of 100 nested tables: serialize             |   6.365 |  0.538 (0.0845×) | 6.286 (0.988×) |  17.21 (2.704×) |      285.4 (44.84×) |                  |
| vector of 100 nested tables: deserialize           |   0.301 |   0.242 (0.804×) | 20.42 (67.82×) |  19.09 (63.41×) |      192.8 (640.6×) |                  |
| array of 100 structs: serialize                    |   0.173 |   0.175 (1.013×) | 0.483 (2.799×) |  13.06 (75.72×) |      98.78 (572.5×) |                  |
| array of 100 structs: deserialize                  |   0.215 |   0.215 (1.004×) | 2.086 (9.725×) |  10.03 (46.76×) |      79.32 (369.8×) |                  |
| fixed-size record: serialize                       |  0.0699 |  0.0685 (0.980×) | 0.289 (4.126×) |  0.119 (1.705×) |      2.881 (41.20×) |  0.0696 (0.995×) |
| fixed-size record: deserialize                     | 0.00259 | 0.00144 (0.559×) | 0.264 (102.0×) | 0.0500 (19.35×) |      1.813 (701.2×) | 0.00231 (0.894×) |

The other languages' figures below come from their suites' READMEs, which
were measured on the same machine.

- The standard library's arrays cost about 70 ns each, as an array made
  with `reserveCapacity(_:)` or `init(unsafeUninitializedCapacity:initializingWith:)`
  shows: tafla, tafla-gen and the standard library write the 12 bytes of the
  fixed-size record in 69 to 70 ns alike, against 8.6 ns in Go. `sample` of
  a loop that allocates 12-byte arrays put about half of each allocation in
  `_ContiguousArrayBuffer.init`'s lookup of `_ContiguousArrayStorage<UInt8>`'s
  generic metadata in the Swift runtime's cache, which it repeats for every
  array, and the rest in the system's `malloc()` and `malloc_size()`. The
  runtime allocates the bytes of its tables with `Array(_:)` of unwritten
  elements, specialized for `UInt8`, which looks up nothing: tafla-gen writes
  the record's 60 bytes in 47 ns. Each allocation still weighs more here
  than in the other languages.
- tafla reads a document of 100 rows in 0.19 µs and one of 100,000 in
  16.2 µs: four allocations, of the name and the three columns, and copies of
  their bytes. FlatBuffers copies its columns in bulk too, in 17.2 µs, and
  protobuf and msgpack decode every element, in 0.84 and 146 ms. In place,
  summing the 100,000 floats takes tafla and tafla-gen 85.7 µs, bound by the
  additions, as in Go, 85.7 µs, and C++, 85.5 µs. FlatBuffers'
  `FlatbufferVector` takes 447 µs, 4.5 ns for each element that its
  subscript reads through the message's `ByteBuffer`.
- tafla writes the large document in 17.9 µs and tafla-gen in 17.0 µs, both
  copying the columns whole into a table of its exact length, as C++ does in
  16.0 µs and Rust in 16.1 µs. FlatBuffers takes 81 µs, allocating 4.9 MB as
  its builder doubles, protobuf 0.43 ms and msgpack 185 ms.
- tafla-gen writes the record in 47 ns, tafla's builder in 100 ns and
  protobuf in 140 ns, each in one allocation: a builder records up to four
  fields within itself. Reading the record takes tafla and tafla-gen 50 ns,
  and protobuf 118 ns, most of it the copy of its name, whose 16 bytes a
  `String` allocates, where Go's tafla shares them with the bytes in 10.6 ns.
  tafla validates the name as a `UTF8Span` before copying it.
- The vector of 100 nested tables is the shape that tafla's builders handle
  worst, as in the other languages: 6.4 µs, in 3 allocations, against Go's
  4.3 µs, Rust's 3.1 µs and C++'s 2.3 µs. The codec records each item, and
  its nested table, in place among the root's fields. tafla-gen writes the
  vector in 0.54 µs, in 2 allocations, FlatBuffers in 6.3 µs and protobuf in
  17.2 µs. tafla reads it in 0.30 µs, and tafla-gen in 0.24 µs, through views
  that inline, as the next section shows. FlatBuffers takes 20.4 µs.
- tafla writes the 100 structs in 0.17 µs, in two allocations, and reads
  them in 0.22 µs, as tafla-gen does. FlatBuffers writes them in 0.48 µs and
  reads them in 2.1 µs, and protobuf writes and reads a message for each, in
  13.1 and 10.0 µs.
- Reading the fixed-size record takes the standard library's
  `unsafeLoadUnaligned(fromByteOffset:as:)` 2.3 ns, tafla-gen's struct
  1.4 ns, and tafla's getters, which check each read's range, 2.6 ns, as Go's
  take 2.0 and 3.2 ns.
- msgpack's `Codable` packing takes about 1.8 µs a row, in 18 allocations,
  so its large document takes 0.18 s to write and 0.15 s to read.

Bytes allocated per call, and the allocations that ask for them:

| Benchmark                                          |         tafla |     tafla-gen |    flatbuffers |      protobuf |               msgpack | RawSpan |
| -------------------------------------------------- | ------------: | ------------: | -------------: | ------------: | --------------------: | ------: |
| record: serialize                                  |        92 (1) |        92 (1) |      1,301 (7) |        79 (1) |            2,844 (46) |         |
| record: deserialize                                |        64 (1) |        64 (1) |        185 (3) |        64 (1) |            1,777 (29) |         |
| document of 100 rows: serialize                    |     1,616 (2) |     1,328 (1) |      4,605 (8) |     1,275 (1) |        121,169 (1919) |         |
| document of 100 rows: deserialize                  |     1,360 (4) |     1,360 (4) |      1,481 (6) |     1,360 (4) |        104,403 (1577) |         |
| document of 100 rows: sum a column per element     |         0 (0) |         0 (0) |        121 (2) |     1,360 (4) |        104,403 (1577) |         |
| document of 100,000 rows: serialize                | 1,200,416 (2) | 1,200,128 (1) | 4,871,373 (10) | 1,187,535 (1) | 117,653,271 (1800187) |         |
| document of 100,000 rows: deserialize              | 1,200,160 (4) | 1,200,160 (4) |  1,200,281 (6) | 1,200,160 (4) | 101,870,175 (1500107) |         |
| document of 100,000 rows: sum a column per element |         0 (0) |         0 (0) |        121 (2) | 1,200,160 (4) | 101,870,175 (1500107) |         |
| vector of 100 nested tables: serialize             |    19,592 (3) |     4,472 (2) |    10,621 (10) |  15,564 (202) |        260,025 (3541) |         |
| vector of 100 nested tables: deserialize           |     1,232 (1) |     1,232 (1) |      1,353 (3) |    15,264 (9) |        149,518 (2328) |         |
| array of 100 structs: serialize                    |     2,472 (2) |     2,472 (2) |      5,709 (9) |  12,164 (202) |         83,388 (1633) |         |
| array of 100 structs: deserialize                  |     1,232 (1) |     1,232 (1) |      1,353 (3) |    11,312 (9) |         80,948 (1518) |         |
| fixed-size record: serialize                       |        44 (1) |        44 (1) |      1,253 (7) |        48 (1) |            2,405 (37) |  44 (1) |
| fixed-size record: deserialize                     |         0 (0) |         0 (0) |        121 (2) |         0 (0) |            1,264 (22) |   0 (0) |

tafla's builder of the record allocates only the table's bytes, since it
records up to four fields within itself. Those of the document and the vector
record more, a nested table's in place among them, in an array besides the
bytes, and the array of structs is written into an array of its own first.
tafla-gen allocates only the table's bytes, and the arrays of generated
fields or structs that its codec collects from the workloads' types. Every
codec's read allocates the record's name and the document's columns, which
the workloads' types own, and the arrays of items. Neither tafla nor
tafla-gen allocates to sum a column, or to read items.

`swift run -c release Encoding` printed:

```
Encoded size (bytes)
                        record     doc 100  doc 100000      vector     structs       fixed
  tafla                     60        1296     1200096        3208        1208          12
  tafla-gen                 60        1296     1200096        3208        1208          12
  flatbuffers               72        1328     1200128        2832        1224          32
  protobuf                  47        1243     1187503        1900        1700          16
  msgpack                   53        1573     1499239        3510        1604          24
  RawSpan                                                                               12

Truncated document of 100000 rows: deserialize
  tafla             600048 B  threw: Read exceeds the supplied buffer: 400000 bytes at 400092 of 600048
  tafla                 24 B  threw: Read exceeds the supplied buffer: 8 bytes at 24 of 24
  tafla-gen         600048 B  threw: Read exceeds the supplied buffer: 400000 bytes at 400092 of 600048
  tafla-gen             24 B  threw: Read exceeds the supplied buffer: 8 bytes at 24 of 24
  flatbuffers       600064 B  threw: outOfBounds(position: 800128, end: 600064)
  flatbuffers           24 B  threw: outOfBounds(position: 48, end: 24)
  protobuf          593751 B  threw: truncated
  protobuf              24 B  threw: truncated
  msgpack           749619 B  trapped: the process stopped with signal 5
  msgpack               24 B  trapped: the process stopped with signal 5
```

The sizes of tafla, FlatBuffers and protobuf are the other languages'.
msgpack packs each integer in the fewest bytes that hold it, so its record
and documents are a few bytes shorter than Go's msgpack's. tafla, FlatBuffers'
verifier and protobuf reject the truncated document with an error.
swift-msgpack's decoder stops the program instead, on both: its scanner
slices the `Data` it reads, with `subdata(in:)`, to an end past the bytes,
which untrusted input could cause. `Encoding` reads each truncated document
in a process of its own, so that it can report that.

### Reading items through views

The four groups that read tafla's items, from the same run.

Fastest round in µs, and its ratio to `TableReader`'s by hand:

| Benchmark                                       |   tafla |        tafla-gen |    tafla-gen A/A |
| ----------------------------------------------- | ------: | ---------------: | ---------------: |
| vector of 100 nested tables: read the last item | 0.00606 | 0.00609 (1.006×) | 0.00605 (0.999×) |
| vector of 100 nested tables: sum every item     |   0.242 |   0.245 (1.014×) |   0.244 (1.010×) |
| array of 100 structs: read the last item        | 0.00432 | 0.00317 (0.733×) | 0.00319 (0.737×) |
| array of 100 structs: sum every item            |  0.0583 |  0.0573 (0.982×) |  0.0573 (0.982×) |

Nothing allocates.

- By hand, `TableReader`'s getters, which are `@inline(__always)`, inline
  into the codec's loop: the last item of the vector takes 6.1 ns and every
  item 0.24 µs, and the array's last struct 4.3 ns and every struct 58 ns,
  against 18.2 ns, 0.65 µs, 6.4 ns and 110 ns in Go.
- tafla-gen's views read as fast, in 6.1 ns, 0.25 µs, 3.2 ns and 57 ns. Its
  readers are structs whose getters, and the runtime's reads under them, are
  `@inlinable` and forced inline as a chain, so SwiftPM's release build, `-O`
  with whole-module optimization of each module, inlines them into the module
  that calls them, where each getter of each item would otherwise be a call.

## Lists of strings

`swift run -c release Lists` times how the code that tafla-gen generates
writes and reads lists of 10, 100 and 10,000 distinct strings of 16 and 256
characters of ASCII and of 8 characters of 3 bytes in UTF-8, nine lists in
all. They're the lists of three of the eight kinds of the TypeScript
suite's `yarn bench:lists`, with the same strings, which
`Sources/Workloads/ListShapes.swift` makes with the TypeScript suite's
generator and seeds, and which `swift test` checks against strings that the
TypeScript suite printed.

tafla-gen generates the code from `lists.tafla`, a copy of the TypeScript
suite's schema, into `Sources/GeneratedLists`, and
`Sources/Codecs/ListCodecs.swift` writes and reads each list in two ways:

- **tafla-gen [string]**, the vector of strings, `StringList`. Its fields
  struct holds the array of strings, which a `TableSizer` sizes and a
  `TableWriter` writes, in one allocation, and its getter returns a
  `StringVector`, whose `Array(_:)` reads every string and whose subscript
  reads the last from its two ends. The suite checks that it writes the
  bytes that `TableBuilder.setStringVector(_:)` writes.
- **tafla-gen [Name]**, a vector of tables of one string each, `NameList`,
  which is how a schema holds a list of strings without the vector of
  strings. Its codec creates the generated fields of each table from the
  input in each call, as the comparison's tafla-gen codec creates its
  items', and reads each string through the view of its item, in place.
- **tafla-gen [string] A/A**, the vector of strings again, an A/A pair
  that shows the harness's noise.

Each list is serialized, deserialized into an array of its strings, and
read for its last string, and each row's ratios are to the vector of
strings'. Before timing, every variant must read back every string of
every list, and its last string, which `swift test -c release` checks too.
The variants are timed as [Method](#method) describes, interleaved, and
the suite prints the lists' encoded sizes after its report. The full run
takes about a minute. `--run`, `--rounds`, `--warmup`, `--sample` and
`--quick` work as they do for the comparison.

```sh
uptime
swift run -c release Lists
swift run -c release Lists --run '10,000 ×'
```

What differs from the TypeScript suite:

- Only tafla-gen's code is timed, for three kinds of string: not
  `TableBuilder` by hand, nor FlatBuffers, protobuf or MessagePack, nor the
  TypeScript suite's other five kinds.
- A `String` owns its bytes, so every string that a list reads is a copy,
  validated as UTF-8 as it's copied, and each of the strings here, of more
  than the 15 bytes that a `String` holds within itself, is an allocation.
  TypeScript's `getStrings()` decodes runs of ASCII strings at once
  and slices them; Swift's `Array(_:)` reads each string from its ends, as
  the subscript does.

### Results

From the run of [Results](#results), on `main` at f3f5dace, with Xcode
27.3's Swift 6.4.4. The lists took a minute, while other processes kept the
1-minute load average at 2.27 when they started and 2.87 when they ended, on
the 10 cores. The median call was within 3% of the fastest for 70 of the 81
variants' runs, and within 10% for all of them, with a median of 1.7% and a
largest of 8.6%, the vector of tables' read of 10 strings of 8 characters of
3 bytes: the reads of 10 strings were 6 to 9% from their fastest in every
variant. The A/A pair agreed within 0.9%.

Fastest call in µs, and its ratio to the vector of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.0814 | 0.257 (3.162×) | 0.0809 (0.994×) |
| 10 × 16 chars of ASCII: deserialize | 0.489 | 0.508 (1.038×) | 0.491 (1.005×) |
| 10 × 16 chars of ASCII: read the last string | 0.0489 | 0.0519 (1.061×) | 0.0491 (1.003×) |
| 10 × 256 chars of ASCII: serialize | 0.113 | 0.284 (2.505×) | 0.113 (0.997×) |
| 10 × 256 chars of ASCII: deserialize | 0.644 | 0.657 (1.021×) | 0.647 (1.004×) |
| 10 × 256 chars of ASCII: read the last string | 0.0654 | 0.0680 (1.040×) | 0.0654 (1.000×) |
| 10 × 8 chars of 3 bytes: serialize | 0.0786 | 0.260 (3.307×) | 0.0794 (1.009×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.641 | 0.652 (1.018×) | 0.642 (1.003×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.0642 | 0.0667 (1.039×) | 0.0640 (0.998×) |
| 100 × 16 chars of ASCII: serialize | 0.347 | 1.634 (4.714×) | 0.347 (1.002×) |
| 100 × 16 chars of ASCII: deserialize | 4.257 | 4.409 (1.036×) | 4.256 (1.000×) |
| 100 × 16 chars of ASCII: read the last string | 0.0481 | 0.0508 (1.056×) | 0.0483 (1.004×) |
| 100 × 256 chars of ASCII: serialize | 0.666 | 1.908 (2.867×) | 0.663 (0.996×) |
| 100 × 256 chars of ASCII: deserialize | 6.079 | 6.257 (1.029×) | 6.070 (0.998×) |
| 100 × 256 chars of ASCII: read the last string | 0.0655 | 0.0682 (1.041×) | 0.0657 (1.004×) |
| 100 × 8 chars of 3 bytes: serialize | 0.346 | 1.637 (4.733×) | 0.345 (0.998×) |
| 100 × 8 chars of 3 bytes: deserialize | 5.912 | 6.024 (1.019×) | 5.900 (0.998×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.0636 | 0.0659 (1.036×) | 0.0633 (0.994×) |
| 10,000 × 16 chars of ASCII: serialize | 29.91 | 158.4 (5.295×) | 29.84 (0.997×) |
| 10,000 × 16 chars of ASCII: deserialize | 418.3 | 433.3 (1.036×) | 415.5 (0.993×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.0479 | 0.0506 (1.056×) | 0.0481 (1.002×) |
| 10,000 × 256 chars of ASCII: serialize | 80.85 | 199.0 (2.461×) | 80.76 (0.999×) |
| 10,000 × 256 chars of ASCII: deserialize | 629.3 | 656.8 (1.044×) | 630.5 (1.002×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.0654 | 0.0679 (1.039×) | 0.0656 (1.003×) |
| 10,000 × 8 chars of 3 bytes: serialize | 30.02 | 159.3 (5.307×) | 29.98 (0.999×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 572.6 | 585.7 (1.023×) | 574.0 (1.003×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.0633 | 0.0658 (1.040×) | 0.0633 (1.001×) |

- The vector of strings is written in 0.19–0.41 times the time of the
  vector of tables, in one allocation, the table's, where the vector of
  tables also allocates an array of the tables' fields. The vector of
  strings takes 0.20–0.51 of the time that it took in the run of
  2026-11-27, with Swift 6.4.2, and the vector of tables 0.60–0.69, so the
  gap between them widened from 0.54–0.58.
- Every string is read in 0.96–0.98 times the time, and the last string
  found in 0.94–0.97 times. Both read each string alike, validated as a
  `UTF8Span` and copied into a `String`, which takes most of the time, so
  what's left is the layout's: the vector of strings finds a string from two
  ends, where the vector of tables finds its item's table, and then the
  string's field within it, through the generated view's getter. Both read
  in 0.75–0.89 of the time of the run of 2026-11-27.

## Strings

`swift run -c release Strings` compares how tafla and the comparison's
other libraries write and read strings, as the TypeScript suite's
`yarn bench:strings`, Rust's, Java's and C++'s strings suites do. The
comparison's workloads hold one string, of 16 bytes of ASCII. Each table
here holds 16 distinct strings of one shape and nothing else, so that a call
spends most of its time on their UTF-8:

- 8 characters of ASCII, 8 with one of 2 bytes, and 8 of 3 bytes
- 16 characters with two of 2 bytes, and 15 with one of 4 bytes
- 16 and 32 characters of ASCII, 31 with the last of 2 bytes, and 32 of 3
  bytes
- 33 characters of ASCII, and 33 with the last of 2 bytes
- 64, 256 and 1,024 characters of ASCII, and 256 of 3 bytes
- 16 empty strings, which time what a call takes without any: the table, its
  offsets and lengths, and the library's own work

They're the TypeScript suite's 16 shapes. The characters of 2 bytes are
Latin-1 letters, those of 3 bytes CJK ideographs, and those of 4 bytes
emoji. `Sources/Workloads/StringShapes.swift` ports the TypeScript suite's
generator, with its seeds, its alphabets and its lengths in characters, so
that every shape holds the same strings, which `swift test` checks against
hashes of the bytes that the TypeScript generator made, the hashes that the
Rust and C++ suites' tests check.

Each library writes the 16 strings as it would an array of them, except
tafla, whose string fields the suite times, rather than a vector of strings,
which [Lists of strings](#lists-of-strings) times.
`Sources/Codecs/StringCodecs.swift` holds the codecs:

- **tafla** writes a table of 16 string fields with a `TableBuilder`'s
  `setString(_:)`, which records the first four fields within the builder
  and the others in an array, and reads each with `string(at:)`, which
  validates the string as a `UTF8Span` and copies it with
  `String(copying:)`.
- **tafla-gen** is the code that tafla-gen generates from `strings.tafla`,
  a copy of the other strings suites' schema, in `Sources/GeneratedStrings`.
  It creates the generated fields from the input in each call, as the
  protobuf codec creates its message, counts the table with a `TableSizer`
  and writes it with a `TableWriter`, in one allocation, and reads each
  string with its getter, which calls `string(at:)`. Both write the same
  bytes, which the suite checks.
- **flatbuffers** writes a vector of strings with `createVector(ofStrings:)`,
  in the table that `flatc --swift` generates from `schemas/strings.fbs`,
  `table Strings { items: [string]; }`, into a new `FlatBufferBuilder` of
  the default 1 KiB, and reads it after `getCheckedRoot(byteBuffer:)`
  verifies the message. Its vector's subscript reads each string with
  Foundation's `String(bytes:encoding:)`, which validates and copies it.
- **protobuf** writes a repeated string, from `schemas/strings.proto`,
  `message Strings { repeated string items = 1; }`, whose message holds the
  input's array, with `serializedBytes()`, and reads it with
  `init(serializedBytes:)`, which validates each string as it parses it.
- **msgpack** packs and unpacks an array of strings through `Codable`, with
  the codec's `MsgPackEncoder` and `MsgPackDecoder`.
- **tafla String(validating:)** reads tafla's table as the runtime reads a
  string on systems without `UTF8Span`, before macOS 26 and iOS 26, from
  macOS 15 and iOS 18 on: the string's bytes, which `uint8Array(at:)`
  checks as `string(at:)` checks them, validated and copied in one pass by
  the standard library's `String(validating:as:)`. It writes as tafla does,
  so the suite times only its reads.
- **tafla A/A** is tafla's codec again, an A/A pair that shows the harness's
  noise.

Each read returns the 16 strings in an array. Before timing, every codec
must read back every string, by its UTF-8, which `swift test -c release`
checks too. The variants are timed as [Method](#method) describes,
interleaved, and the suite prints each library's encoded sizes after its
report. `--run`, `--rounds`, `--warmup`, `--sample` and `--quick` work as
they do for the comparison.

```sh
uptime
swift run -c release Strings
swift run -c release Strings --run '256 chars'
```

### Limits of the comparison

- A `String` owns its bytes, so every library copies each string it reads.
  A string of up to 15 bytes of UTF-8 lies within the `String` itself, and
  longer ones allocate: a read of 16 strings of 16 bytes or more allocates
  17 times, the strings and their array, and a read of the shorter ones
  once.
- The libraries validate UTF-8 in different ways: tafla with the standard
  library's `UTF8Span`, FlatBuffers with Foundation's
  `String(bytes:encoding:)`, protobuf with its own check as it decodes, and
  msgpack through `Codable`'s `String` decoding.
- The runtime's fallback for systems before macOS 15 and iOS 18 validates
  with its own `isValidUTF8(_:)` and copies with `String(decoding:as:)`.
  Both are internal to the runtime, and the suite, built as an application
  is, can't call them, so it doesn't time them.
- FlatBuffers' builder starts at 1 KiB and doubles by copying, as in the
  comparison, and tafla's builder records its last 12 fields in an array
  that it allocates besides the table's bytes. tafla-gen's code counts the
  table's length first, and allocates the bytes alone.

### Results

From the run of [Results](#results), on `main` at f3f5dace, with Xcode
27.3's Swift 6.4.4, FlatBuffers 26.12.11, swift-protobuf 1.43.0 and
swift-msgpack 1.2.1. The strings took 2 minutes 36 seconds, while other
processes kept the 1-minute load average at 2.87 when they started and 1.87
when they ended, on the 10 cores. The median call was within 3% of the
fastest for 204 of the 208 variants' runs, with a median of 1.5% and a
largest of 3.4%, FlatBuffers' writes of 256 characters of 3 bytes and of
1,024 characters of ASCII. The A/A pair agreed within 0.8%.

Fastest call in µs, and its ratio to tafla's:

| Benchmark | tafla | tafla-gen | flatbuffers | protobuf | msgpack | tafla A/A | tafla String(validating:) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 × empty: serialize | 0.368 | 0.184 (0.500×) | 0.553 (1.502×) | 0.173 (0.471×) | 9.572 (25.99×) | 0.368 (1.000×) |  |
| 16 × empty: deserialize | 0.209 | 0.184 (0.881×) | 1.435 (6.851×) | 0.433 (2.069×) | 8.623 (41.18×) | 0.208 (0.993×) | 0.938 (4.480×) |
| 16 × 8 chars of ASCII: serialize | 0.375 | 0.180 (0.479×) | 0.559 (1.491×) | 0.191 (0.510×) | 11.20 (29.83×) | 0.374 (0.996×) |  |
| 16 × 8 chars of ASCII: deserialize | 0.225 | 0.202 (0.899×) | 1.458 (6.478×) | 0.624 (2.775×) | 8.614 (38.28×) | 0.224 (0.998×) | 0.951 (4.225×) |
| 16 × 8 chars, one of 2 bytes: serialize | 0.370 | 0.195 (0.527×) | 0.572 (1.548×) | 0.188 (0.508×) | 11.30 (30.57×) | 0.371 (1.003×) |  |
| 16 × 8 chars, one of 2 bytes: deserialize | 0.295 | 0.270 (0.914×) | 1.528 (5.172×) | 0.805 (2.724×) | 8.712 (29.49×) | 0.296 (1.001×) | 1.022 (3.458×) |
| 16 × 8 chars of 3 bytes: serialize | 0.463 | 0.190 (0.410×) | 0.589 (1.274×) | 0.213 (0.459×) | 11.68 (25.24×) | 0.462 (1.000×) |  |
| 16 × 8 chars of 3 bytes: deserialize | 0.985 | 0.964 (0.979×) | 2.260 (2.295×) | 1.706 (1.732×) | 10.47 (10.64×) | 0.991 (1.007×) | 1.756 (1.783×) |
| 16 × 16 chars, two of 2 bytes: serialize | 0.462 | 0.189 (0.409×) | 0.603 (1.306×) | 0.206 (0.447×) | 11.75 (25.45×) | 0.461 (0.999×) |  |
| 16 × 16 chars, two of 2 bytes: deserialize | 0.872 | 0.856 (0.982×) | 2.137 (2.452×) | 1.551 (1.780×) | 10.29 (11.81×) | 0.872 (1.000×) | 1.640 (1.882×) |
| 16 × 15 chars, one of 4 bytes: serialize | 0.462 | 0.189 (0.409×) | 0.608 (1.317×) | 0.209 (0.452×) | 11.72 (25.37×) | 0.462 (1.001×) |  |
| 16 × 15 chars, one of 4 bytes: deserialize | 0.876 | 0.846 (0.966×) | 2.139 (2.441×) | 1.362 (1.553×) | 10.37 (11.83×) | 0.876 (1.000×) | 1.643 (1.875×) |
| 16 × 16 chars of ASCII: serialize | 0.464 | 0.189 (0.407×) | 0.587 (1.265×) | 0.206 (0.444×) | 11.60 (25.01×) | 0.466 (1.005×) |  |
| 16 × 16 chars of ASCII: deserialize | 0.746 | 0.721 (0.966×) | 2.016 (2.701×) | 1.207 (1.617×) | 10.25 (13.73×) | 0.742 (0.994×) | 1.512 (2.026×) |
| 16 × 31 chars, last of 2 bytes: serialize | 0.465 | 0.190 (0.408×) | 0.599 (1.288×) | 0.216 (0.465×) | 11.75 (25.28×) | 0.463 (0.996×) |  |
| 16 × 31 chars, last of 2 bytes: deserialize | 0.924 | 0.897 (0.971×) | 2.178 (2.358×) | 1.545 (1.672×) | 10.47 (11.34×) | 0.924 (1.000×) | 1.690 (1.830×) |
| 16 × 32 chars of ASCII: serialize | 0.463 | 0.190 (0.410×) | 0.599 (1.293×) | 0.219 (0.472×) | 11.76 (25.39×) | 0.465 (1.004×) |  |
| 16 × 32 chars of ASCII: deserialize | 0.754 | 0.734 (0.973×) | 2.026 (2.687×) | 1.379 (1.829×) | 10.30 (13.66×) | 0.759 (1.007×) | 1.523 (2.020×) |
| 16 × 32 chars of 3 bytes: serialize | 0.480 | 0.208 (0.434×) | 0.627 (1.306×) | 0.229 (0.477×) | 11.65 (24.26×) | 0.483 (1.006×) |  |
| 16 × 32 chars of 3 bytes: deserialize | 1.881 | 1.844 (0.981×) | 3.106 (1.652×) | 4.065 (2.161×) | 11.36 (6.039×) | 1.865 (0.992×) | 2.617 (1.391×) |
| 16 × 33 chars of ASCII: serialize | 0.458 | 0.192 (0.419×) | 0.600 (1.309×) | 0.223 (0.486×) | 11.83 (25.83×) | 0.457 (0.999×) |  |
| 16 × 33 chars of ASCII: deserialize | 0.761 | 0.736 (0.967×) | 2.047 (2.689×) | 1.388 (1.824×) | 10.31 (13.55×) | 0.762 (1.001×) | 1.531 (2.011×) |
| 16 × 33 chars, last of 2 bytes: serialize | 0.462 | 0.192 (0.417×) | 0.622 (1.349×) | 0.219 (0.475×) | 11.82 (25.62×) | 0.463 (1.003×) |  |
| 16 × 33 chars, last of 2 bytes: deserialize | 0.935 | 0.909 (0.973×) | 2.207 (2.361×) | 1.577 (1.686×) | 10.48 (11.21×) | 0.931 (0.995×) | 1.711 (1.830×) |
| 16 × 64 chars of ASCII: serialize | 0.460 | 0.190 (0.412×) | 0.623 (1.353×) | 0.208 (0.453×) | 11.73 (25.47×) | 0.460 (1.000×) |  |
| 16 × 64 chars of ASCII: deserialize | 0.813 | 0.778 (0.958×) | 2.054 (2.527×) | 1.728 (2.126×) | 10.36 (12.75×) | 0.810 (0.996×) | 1.582 (1.947×) |
| 16 × 256 chars of ASCII: serialize | 0.524 | 0.245 (0.467×) | 0.959 (1.829×) | 0.298 (0.569×) | 12.96 (24.72×) | 0.525 (1.002×) |  |
| 16 × 256 chars of ASCII: deserialize | 1.082 | 1.033 (0.955×) | 2.331 (2.155×) | 3.912 (3.616×) | 10.70 (9.895×) | 1.078 (0.996×) | 1.808 (1.672×) |
| 16 × 256 chars of 3 bytes: serialize | 0.598 | 0.333 (0.557×) | 1.372 (2.295×) | 0.478 (0.799×) | 13.52 (22.62×) | 0.596 (0.996×) |  |
| 16 × 256 chars of 3 bytes: deserialize | 8.214 | 8.198 (0.998×) | 9.467 (1.153×) | 24.65 (3.001×) | 18.14 (2.209×) | 8.216 (1.000×) | 8.942 (1.089×) |
| 16 × 1,024 chars of ASCII: serialize | 0.634 | 0.379 (0.598×) | 1.950 (3.075×) | 0.557 (0.878×) | 13.97 (22.03×) | 0.634 (0.999×) |  |
| 16 × 1,024 chars of ASCII: deserialize | 1.341 | 1.218 (0.908×) | 2.592 (1.933×) | 11.19 (8.344×) | 11.46 (8.544×) | 1.338 (0.998×) | 2.085 (1.554×) |

- tafla-gen writes every shape in 0.41 to 0.60 of the time of tafla's
  `TableBuilder`, in one allocation, the table's. The builder also
  allocates the array in which it records the fields that don't fit within
  it, 544 of the 704 bytes that it allocates for the empty strings, and so
  it trails protobuf, which writes the 16 empty strings in 0.173 µs to its
  0.368, and 1,024 characters of ASCII in 0.557 µs to its 0.634: 0.44 to
  0.88 of tafla's time. tafla-gen writes them in 0.184 and 0.379 µs: 1.04 to
  1.06 times protobuf's time for the empty strings and 8 characters with
  one of 2 bytes, and 0.68 to 0.94 for every other shape. FlatBuffers takes
  1.3 to 3.1 times as long as tafla, and msgpack 22 to 31 times.
- tafla reads the 16 empty strings in 0.21 µs, in one allocation, the
  array, and strings of up to 15 bytes, which lie within each `String`, in
  0.23 to 0.30 µs. From 16 bytes, each string allocates, and 16 strings of
  ASCII take 0.75 µs at 16 bytes, 0.81 µs at 64, 1.08 µs at 256 and 1.34 µs
  at 1,024. tafla-gen's getters read the same strings in 0.88 to 1.00 of
  tafla's time. No other library reads any shape faster: FlatBuffers takes
  1.15 to 6.9 times tafla's time, 1.4 µs for the empty strings, protobuf 1.55
  to 8.3 times and msgpack 2.2 to 41 times.
- Characters of 3 bytes are what validating costs most: 256 of them, 768
  bytes, take tafla 0.50 µs a string beyond the empty table's time, about
  1.5 GB/s, against 0.071 µs for each of 1,024 bytes of ASCII, which
  includes its allocation and copy. Every library here is slower on them
  than tafla. tafla's Rust and C++ runtimes, which check UTF-8 16 bytes at a
  time with NEON, read the shape in 1.08 µs in their suites.
- `String(validating:as:)`, with which the runtime reads strings on systems
  without `UTF8Span`, takes 1.09 to 4.48 times the time of `UTF8Span`: 45 to
  49 ns more for each string of every shape, the empty ones too, a fixed
  cost that the long strings' validation hides.
- Four rows take 5 to 13% longer than in the run of 2026-12-10, on `main`
  at 8688a2f9 with Swift 6.4.2: tafla-gen's writes of the empty strings,
  0.163 µs then, and of 8 characters of ASCII, 0.165 µs, and tafla's reads
  of 256 and 1,024 characters of ASCII, 1.007 and 1.277 µs. Built by Swift
  6.4.4 and timed in alternating order over three rounds, 8688a2f9 and
  f3f5dace took the same time on all four within 2%, so the change lies in
  the toolchain or the machine's state rather than in tafla's code.

`swift run -c release Strings` printed the encoded sizes after the report:

```
Encoded size (bytes)
                                     tafla   tafla-gen flatbuffers    protobuf     msgpack
  empty                                128         128         216          32          19
  8 chars of ASCII                     256         256         344         160         147
  8 chars, one of 2 bytes              272         272         344         176         163
  8 chars of 3 bytes                   512         512         600         416         403
  16 chars, two of 2 bytes             416         416         472         320         307
  15 chars, one of 4 bytes             416         416         472         320         307
  16 chars of ASCII                    384         384         472         288         275
  31 chars, last of 2 bytes            640         640         728         544         547
  32 chars of ASCII                    640         640         728         544         547
  32 chars of 3 bytes                1,664       1,664       1,752       1,568       1,571
  33 chars of ASCII                    656         656         728         560         563
  33 chars, last of 2 bytes            672         672         728         576         579
  64 chars of ASCII                  1,152       1,152       1,240       1,056       1,059
  256 chars of ASCII                 4,224       4,224       4,312       4,144       4,147
  256 chars of 3 bytes              12,416      12,416      12,504      12,336      12,339
  1,024 chars of ASCII              16,512      16,512      16,600      16,432      16,435
```

tafla-gen writes the same bytes as tafla's `TableBuilder`, which the suite
checks.

## Nested builders

`swift run -c release Builders` times how `TableBuilder` writes tables
nested in tables, many and deep, in two ways: from a builder of each table,
nested in its parent with `setTable(_:alignment:)` or `setVector(_:)`, and in
place, with `setTable(fields:_:)` and `setVector(count:fields:_:)`, which
write the same bytes. Every language's builders suite writes the same
shapes, with the same values, which `Sources/Codecs/BuilderShapes.swift`
writes here:

- **chain of 10, 200 and 400 tables**: a table of a string of 100 `c`s
  and the table before it, as deep as the chain, around a table of the
  string alone.
- **deep tree (depth 12, fanout 2)** and **wide tree (depth 4, fanout
  10)**: a node of its level, a uint32, and a vector of `fanout` nodes of the
  level below, around leaves of a uint32 1, a float64 2 and a string of 20
  `d`s: 4,096 and 10,000 leaves.
- **vector of 100,000 tables of a uint32**, each the item's index, and
  **vector of 5,000 tables of a string**, each a uint32 1 and a string of
  300 `e`s.
- **padded nesting of depth 1, 10, 100 and 400**: a table of a uint8 1 and
  the next, `depth + 1` deep, nested in the root, around a table of a float64
  array of four 1.5s and 500 uint8 arrays of 200 7s. The float64 array makes
  every table around it need 8-byte alignment, so each is padded.

The shapes of `Sources/Codecs/TableShapes.swift` are the ones that later
changes to `TableBuilder` must hold, as TypeScript's `table-shapes.ts` writes
them, apart from three of TypeScript's own. Each nests one table, or a vector
of tables, in a root of one field, but for the padded document, and is
written in the same two ways:

- **table of 1,000 uint8 arrays of 63 B** and **of 255 B**: arrays of 9s, at
  the lengths where a builder could switch between copying a value and
  keeping it.
- **table of 100 int16 arrays of 1,000**: each element its index − 500.
- **table of 100 float64 arrays of 1,000**: a uint8 1, then the arrays, each
  element its index + 0.5, so that the first is padded.
- **table of 2,000 strings of 63, 64, 255 and 256 B**: strings of ASCII `s`s.
- **padded document of 1,000 rows**: a root of a uint8 array of one byte and
  a document of a uint32, its count of rows, an int32 column and a float64
  column, which the array before it leaves unaligned, so it's padded.
- **table of 16, 100 and 20,000 strings of 8 B**: many short strings.
- **vector of 5,000 tables of 32 B**: each item a uint32, its index, and a
  string of 16 `r`s.
- **vector of 1,000 tables of 512 B**: each item a uint32, its index, and a
  float32 array of 124 elements, each its index + 0.25.
- **table of 20,000 uint32s**: each its index.
- **rejected vector of 2,000 tables of 1,000 B**: a root of uint16 offsets,
  whose vector's items, each a uint8 array of 996 bytes, make it far too long.
  Each way checks that the builder rejects it with
  `BuildError.tooLong(index:length:offsetType:)` for uint16 offsets, for the
  root's field at 2,004,004 bytes, and writes no bytes: its length is 0.

A builder is a value, and `setTable(_:alignment:)` and `setVector(_:)`
take its `NestedTable` by value, so Swift has no rows of builders nested by
reference, as Rust and C++ have. Each row's ratio is to the builders'.
Before timing, both ways must write the same bytes, which must read back as
the shape: each table of a chain and its string, each node of a tree and the
values of its leaves, each item of a vector, each table of a padded nesting
and the innermost one's arrays, with the float64 array aligned in place, and
the values and alignment of the other shapes' fields. `swift test -c release`
checks the same, and each shape's length. The variants are timed as
[Method](#method) describes, interleaved, and the suite prints the tables'
lengths after its report.

The vector of 100,000 tables runs only with `--long`, as in the other
languages' suites. `--run`, `--rounds`, `--warmup`, `--sample` and `--quick`
work as they do for the comparison. A `--run` that selects the long shape
alone fails without `--long`, with a message that says so.

```sh
uptime
swift run -c release Builders
swift run -c release Builders --long
swift run -c release Builders --run 'padded'
```

A table nested in place is set within a call of its fill closure, inside its
parent's, so `TableBuilder` records tables in place at most
`TableBuilder.maxDepth`, 32, deep, and Swift's suite has no rows in place for
the chains of 200 and 400 tables and the padded nestings of depth 100 and
400, which the other languages' suites have.
