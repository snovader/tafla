# Benchmarks

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks` compares
tafla's C# runtime, `Tafla`, with other .NET libraries that encode small
tables and numeric columns. It runs the workloads of the TypeScript
comparison in `typescript/benchmarks/`, with the same values, so that the
languages' numbers compare. `Tafla.Benchmarks` and its tests,
`Tafla.Benchmarks.Tests`, are projects of their own, which reference the
runtime, so that the runtime depends on none of their packages. Run the
commands below from `csharp/`. `-- strings` runs the suite of strings
instead, which [its section](#strings) describes, `-- lists` the suite of
lists of strings, which [its own](#lists-of-strings) describes, and
`-- builders` the suite of nested builders, which
[its own](#nested-builders) describes.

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

Each shape is serialized into new bytes and deserialized into the records of
`Workloads.cs`, whose strings and columns are new strings and arrays, since a
span of the bytes can't be kept in a record. Column `a` of each document is
also summed through each library's per-element accessor. `Workloads.cs`
ports the TypeScript generator, so the inputs are the same values, which
`WorkloadsTests` checks against values that the TypeScript generator printed.

The document of 100,000 rows is also **serialized into reused bytes**, by
tafla-gen's `SerializeInto()`, into the start of bytes that the benchmark
keeps between calls, as long as the document. The other libraries can write
into reused bytes too, with an `IBufferWriter<byte>` or a builder that's
reset, but their codecs write into new bytes, as their documentation's
examples do, and this row times tafla-gen's alone, as the other languages'
comparisons do.

Seven more benchmarks time only tafla's reads of some of a table's fields,
which time `TableReader`'s getters more closely than reading a whole
workload, as tafla's other languages time their item reads. Each sums what it
reads as doubles, rather than collecting values of its own. `TaflaReads.cs`
holds the reads with `TableReader`'s getters by hand, and `TaflaGenReads.cs`
the same reads with the generated getters and views, but for the column,
whose generated getter returns its span:

- **record: read the scalars**: the two float64s and the int64, without the
  string.
- **document: sum a column per getter**: column `a` with `GetFloat32()` at
  each element's position, which times a getter's checks once a row, as
  Java's comparison sums it.
- **vector of 100 nested tables** and **array of 100 structs**: **read the
  last item**, which a reader can find without reading the others, from
  `Vector.GetInPlace()` or `GetStructArray()`'s bytes, and **sum every
  item**, in place, with `Vector.ItemsInPlace()` or from the structs' bytes.

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- encoding`
prints each library's encoded sizes and what it does with a truncated
document, as the other comparisons do. The comparison prints the bytes that
each benchmark's call allocates too.

### What differs from the other languages

- Every reader copies its columns into the document's arrays, as Java's
  comparison does, since `TableReader` and the generated readers return them
  as spans, which can't be kept in a record. tafla's read of the large
  document is therefore a copy of its 1.2 MB of columns, where Go and Rust
  return slices of the bytes. Summing a column shows tafla reading it in
  place.
- FlatBuffers' C# code writes columns in bulk, with the generated
  `Create…VectorBlock()` methods, and reads them into arrays in bulk with
  `Get…Array()`, where Go's and Java's FlatBuffers write each element.
- MemoryPack writes .NET's own types, and has no counterpart in the other
  languages.
- `yarn bench`'s benchmarks of each getter and setter aren't ported.

## Libraries

| Library                        | Licence      | Why it's comparable                                                                                                                                                        |
| ------------------------------ | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Tafla` (`../src/Tafla`)       | MIT          | The reference that the others are compared with.                                                                                                                         |
| tafla-gen's code               | MIT          | tafla's tables, written and read by the code that tafla-gen generates.                                                                                                   |
| `Google.FlatBuffers` 25.2.10   | Apache-2.0   | Zero-copy tables with offsets and vectors, like tafla: Google's runtime, which the other languages' comparisons use.                                                      |
| `Google.Protobuf` 3.37.0       | BSD-3-Clause | The most used schema-based codec, with packed repeated floats.                                                                                                            |
| `MessagePack` 4.1.1            | MIT          | MessagePack-CSharp, the most used MessagePack for .NET: a schemaless format, whose tables are maps with their keys.                                                        |
| `MemoryPack` 1.22.0            | MIT          | Cysharp's binary serializer of .NET's own types, without names or tags, which copies arrays of unmanaged values whole: a .NET serializer designed for speed.             |
| `BinaryPrimitives` (.NET's)    | MIT          | For the fixed-size record only: fields at fixed offsets, written and read with the base class library, as the runtime's README reads a struct's scalars.                  |

Their versions are pinned in `../Directory.Packages.props` and locked in
each project's `packages.lock.json`. Google.FlatBuffers 25.2.10, of
2025-02-11, is the latest release on NuGet, though flatc has had releases
since; the other three had releases from September to November 2026.
FlatSharp, .NET's other FlatBuffers library, has had no release since
2025-05-26, and is used less, so the comparison leaves it out, as it does
protobuf-net.

Each library is used as its documentation shows, and as the other
comparisons use their counterparts:

- **tafla** writes with `TableBuilder`s, recording nested tables and the
  vector's items in place among their parent's fields, with
  `SetTable(fields, fill)` and `SetVector(count, fields, fill)`, whose
  lambdas capture what they set, as Go's `SetTableFunc()` and Java's
  `setTable(fields, fill)` are given closures. The overloads that pass a
  `state` to a `static` lambda would avoid allocating the closures, which the
  other languages' codecs don't. Arrays of the elements' own type are copied
  in bulk. It reads with `TableReader`'s
  getters, after checking the document's version, as the runtime's README
  does, and reads each of the vector's items in place, with a reader of its
  bytes. The array of structs and the fixed-size record are written with
  `BinaryPrimitives`, as the runtime's README reads a struct's scalars, and
  as Go's README recommends for records at fixed offsets, and read from
  `GetStructArray()`'s bytes with `BinaryPrimitives`, and with the getters.
- **tafla-gen** is the code that tafla-gen generates from `workloads.tafla`,
  in `Tafla.Benchmarks/Generated/TaflaGen/`. A message's `…Fields` writes it
  with `Serialize()` into bytes of its exact length: the record, whose
  fields but its string the schema fixes, it lays out whole, into bytes
  from `TableWriter.CreateTableBytes()`, and the others it counts with a
  `TableSizer` and writes with a `TableWriter`, the vector's items, each a
  table of fixed size, whole, and the structs straight into the table. The
  record's and the documents' strings it encodes once, into the thread's
  `StringScratch`, which gives their lengths, and copies into the table.
  The borrowed table times its `SerializeBorrowed()`, which writes them
  into the thread's `TableScratch` and lends the bytes, and its
  `SerializeTo()`, which writes them into an `ArrayBufferWriter<byte>`. It
  takes the workloads' types, as the other codecs do, so it creates the
  generated fields from them in each call, the vector's items and the
  structs as arrays, as the protobuf codec builds its messages. Its readers
  are `ref struct`s over the bytes, which read each field with a getter, a
  column as its span, and the vector and the array through views. Every
  suite has a copy of the schema; after changing them, regenerate the code
  as `rust/gen/README.md` describes.
- **FlatBuffers** builds each message with a new `FlatBufferBuilder` of
  1,024 bytes, as the C# tutorial creates one, which grows by doubling, and
  each table with the code that `flatc --csharp` generates from
  `schemas/workloads.fbs`, in `Tafla.Benchmarks/Generated/Tafla/`. A message
  is copied out of the builder with `SizedByteArray()`, since the builder's
  bytes start where it finished writing. A reader verifies each message with
  the generated verifier before reading it, as the Rust and TypeScript
  comparisons do, and reads every field with the generated accessors.
- **protobuf** builds the messages that `protoc` generates from
  `schemas/messages.proto`, in `Tafla.Benchmarks/Generated/Protobuf/`, from
  the input, writes them with `ToByteArray()`, which sizes the bytes first,
  and reads them with their parsers. Repeated fields copy the input's
  columns with `AddRange()`, and the parsed columns are copied into arrays.
  protobuf has no structs, so the array of them is a repeated message of the
  three floats, which protobuf writes as fixed32s.
- **MessagePack** packs the workloads' own records with the formatters that
  its source generator writes from their `[MessagePackObject]` and `[Key]`
  attributes, with `MessagePackSerializer`'s default options. String keys
  pack a record as a map with its field names, as msgpackr packs an object,
  and a column element by element, each integer in the fewest bytes that
  hold it. The array of structs packs each struct, and the table that holds
  them, as an array of its fields in order, without their names, as every
  language's MessagePack codec packs that fixed shape, so the codec copies
  the items into such records, and back, in each call, as Go's does.
- **MemoryPack** writes the workloads' own records with the code that its
  source generator writes from their `[MemoryPackable]` attribute: their
  members in order, and each array of unmanaged values, a column or the
  items, with one copy of its memory. It has no tables or structs of its
  own, so it writes the vector of nested tables and the array of structs
  alike, as an array of the items' three float32s.
- **BinaryPrimitives** writes the fixed-size record into 12 new bytes with
  `WriteUInt32LittleEndian()` and `WriteSingleLittleEndian()`, and reads it
  with their `Read…` counterparts.

A field that FlatBuffers or protobuf bytes leave out reads as null, which
their codecs throw for, since every workload has it.

## Method

`Harness.cs` times each benchmark's variants, one per library, interleaved,
as the other comparisons do: every round runs each variant once, in
alternating order, and the fastest round counts. Load from other processes
then slows every variant alike, and only for some rounds. A round of a
variant repeats its call for about 20 ms, counted from its first calls and
then again from its fastest of 3 warm-up rounds, and the report takes the
fastest of 30 rounds, per call. It prints the median round too, which load
moves away from the fastest.

Alternating keeps each benchmark's first and last variants at the ends of
every round, and the others in the middle, where the TypeScript comparison
found that a variant's position can move its time. Here it didn't: in two
runs of each order, interleaved, a rotating order, which puts each variant
in every position, moved the variants at the ends by a median of +0.5% and
those in the middle by −0.2%, where two runs of the same order differed by
up to 2% for 70% of the variants. The largest moves, of 21% to 34%, were
the reads that copy the document of 100,000 rows into new arrays, at the
ends and in the middle alike, which vary from run to run, as the results
describe.

- Before the rounds, 4 tiering passes call each variant 40 times, with a
  pause of 250 ms after each, so that tiered compilation promotes the loops
  and what they call through dynamic PGO's instrumented tier to tier 1
  before any are timed, as it promotes an application's hot methods.
- Every variant has a timing loop of its own. Each call is a struct, generic
  over its codec, a struct too, and the loop is a generic method
  instantiated with the call's type, which the JIT compiles for that
  instantiation alone, so that dynamic PGO profiles each loop apart from the
  others'.
- Every codec's operation is marked `NoInlining`, so that the JIT compiles
  it as a method of its own, as an application's call of a library is
  compiled, and each variant's loop calls it directly. Inlined into the small
  loop, the same code took up to 2.3 times as long, likely because the JIT's
  budget for inlining grows with the size of the method that it compiles, so
  that less of what the code calls was inlined: TableWriter wrote the array
  of structs in 284 ns, and tafla read the vector in 1.40 µs, with the
  reader before PR 263, where the harness of PR 254's investigation, whose
  loops call a static method, timed 122 ns and 1.04 µs. Every variant pays
  for the one call.
- tafla's first variant runs twice in every benchmark, the second time as
  **A/A**, a copy whose loop is instantiated with a type of its own. Both
  loops call the same compiled codec method, so the pair shows the noise of
  the timer, of the variants' positions in the rounds and of the garbage
  collector, but not the variance of compiling and placing the code a second
  time, by which two versions of the code would differ too. A comparison of
  two versions needs a copy of the code compiled apart, as a generic method
  instantiated with a struct of its own is.
- Each variant's sample, in every round, starts after a full garbage
  collection, so that one variant's garbage isn't collected in another's
  sample, and the collections that a variant's allocations cause within its
  sample count as its own. The
  project runs the workstation garbage collector without its background
  thread, so that a collection doesn't run beside the next round.
- Every call stores its result in a static field, so that the JIT can't
  leave the call out, and the last results are kept alive to the end.
- After the rounds, the harness counts the bytes that each variant's calls
  allocate on the managed heap, from `GC.GetAllocatedBytesForCurrentThread()`,
  over the same number of calls as a round, the fewest of three samples,
  divided among them. .NET counts no allocations, only their bytes.
- Before timing, every variant's call runs once, and checks what it stored:
  that its codec reads back exactly what it wrote, with floats compared by
  their bits, that it reads back every field, that it sums column `a` to
  the same bits, or that it writes into reused bytes, which start as
  `0xff`, the bytes that it writes into new ones. `dotnet test` runs
  `Tafla.Benchmarks.Tests`, which checks every codec on every workload, every
  benchmark's variants, and the workloads' values.

## Running

```sh
uptime
dotnet run -c Release --project benchmarks/Tafla.Benchmarks
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- encoding
```

The full run takes about 2 minutes. `--run` takes a regular expression of the
benchmarks to run, `--rounds`, `--warmup`, `--sample` (in milliseconds) and
`--tiering` change the method, `--quick` runs every benchmark briefly, to
check that it works, as CI does, `--tsv` writes every measurement to a file,
to compare runs, and `--markdown` writes one run's tables, in the form of
those below.

```sh
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- --run 'document of 100,000 rows'
```

After changing `workloads.tafla`, `lists.tafla` or `strings.tafla`,
regenerate tafla-gen's code, from `rust/`, with
`TAFLA_GEN_UPDATE=1 cargo test -p tafla-gen`, as `rust/gen/README.md`
describes. After changing `schemas/`, regenerate the libraries' code, with
`protoc` of protobuf 36.2, whose C# runtime is `Google.Protobuf` 3.36.2, and
`flatc`:

```sh
protoc --proto_path=benchmarks/schemas --csharp_out=benchmarks/Tafla.Benchmarks/Generated/Protobuf \
    benchmarks/schemas/messages.proto benchmarks/schemas/strings.proto
flatc --csharp -o benchmarks/Tafla.Benchmarks/Generated benchmarks/schemas/workloads.fbs \
    benchmarks/schemas/strings.fbs
```

The code that flatc generates checks, in `ValidateVersion()`, that it runs
with the runtime of flatc's own version, which must then be
`Google.FlatBuffers`' version, 25.2.10. Homebrew's flatc is 25.12.19, whose
C# generator differs from 25.2.10's, besides the version, only in the code
of keys, which these tables don't have, so the code was generated with it
and the version set to the package's:

```sh
sed -i '' 's/FLATBUFFERS_25_12_19()/FLATBUFFERS_25_2_10()/' \
    benchmarks/Tafla.Benchmarks/Generated/Tafla/Benchmarks/FlatBuffers/*.cs
```

## Code checks

`dotnet format` and the build's analyzers check the projects, as they check
the runtime's. The code that protoc and flatc generate is marked
`<auto-generated>`, which they skip, and keeps their generators' style. The
code that tafla-gen generates is marked so too, but it's the generator's
golden output, so `../.editorconfig` has the build's analyzers check it, and
CI checks its whitespace with `dotnet format whitespace --folder
--include-generated`, as they check the tests' generated code.

## Limitations

- Only a little-endian host was timed. On a big-endian host, tafla's reads
  of arrays copy them, swapping their bytes.
- Only macOS's memory and .NET 10's allocator and workstation garbage
  collector were timed, which every library's allocations depend on, and
  whose collections each variant's rounds include as their allocations cause
  them.
- Each run's JIT compiles every variant's loop once, and its tiering and
  inlining decisions can differ from one process to the next. The tables
  give each variant's median of three runs, and the results say how far
  the runs differed.
- FlatBuffers' builder starts at 1 KiB and doubles by copying. A builder
  with the message's capacity, or reused with `Clear()`, would make writing
  cheaper, but the other comparisons don't reuse their builders either.
- MessagePack's and MemoryPack's serializers write into pooled buffers and
  copy each message out into new bytes, which their `IBufferWriter<byte>`
  overloads would avoid.
- The Apple M2 Pro has 6 performance and 4 efficiency cores, and macOS can
  move the benchmark's thread to an efficiency core when others are busy.

## Results

Three full runs on 2026-12-11, one after the other, through the machine's
benchmark lock, on an Apple M2 Pro with 32 GB in macOS 27.0.1, with .NET
10.0.15 (SDK 10.0.404), in Release, on the runtime of commit `e7e36534`,
PR 547's merge. Each took 109 seconds. Other processes kept the 1-minute
load average between 1.33 and 2.32, on the 10 cores. The tables give each
variant's median of the three runs' fastest rounds. Every run's median
round was within 5% of its fastest for 112 to 116 of the 121 variants. The
three runs' fastest rounds were within 5% of each other for 107 of the 121
variants, and within 10% for 111; the reads that copy the document of
100,000 rows into new arrays varied most, as below. The medians of the A/A
pairs, which show the harness's noise but not that of compiling the code
again, agreed within 1.8% in 21 of the 22 benchmarks. In the 22nd, the
write of the document of 100,000 rows, `TableBuilder`'s copy took 1.05 to
1.12 times its time in every run, 1.079 times by the medians, though both
loops call the same compiled method, so that row's times are known no
closer than that; why wasn't investigated. Every call allocated the same
bytes in every run.

Median of the fastest rounds in µs per call, and its ratio to the row's
first variant's: tafla's, but for the write into reused bytes, which only
tafla-gen times, tafla-gen's:

| Benchmark                                             | tafla   | A/A              | tafla-gen        | FlatBuffers     | protobuf        | MessagePack     | MemoryPack       | BinaryPrimitives |
| ----------------------------------------------------- | ------: | ---------------: | ---------------: | --------------: | --------------: | --------------: | ---------------: | ---------------: |
| record: serialize                                     |  0.0367 |  0.0368 (1.003×) |  0.0202 (0.550×) |  0.131 (3.563×) | 0.0482 (1.315×) | 0.0235 (0.641×) |  0.0281 (0.767×) |                  |
| record: deserialize                                   |  0.0233 |  0.0232 (0.995×) |  0.0240 (1.030×) | 0.0948 (4.073×) | 0.0554 (2.382×) | 0.0380 (1.634×) |  0.0266 (1.141×) |                  |
| document of 100 rows: serialize                       |   0.295 |   0.295 (1.000×) |   0.126 (0.426×) |  0.486 (1.644×) |  1.936 (6.552×) |  0.207 (0.702×) |   0.107 (0.364×) |                  |
| document of 100 rows: deserialize                     |   0.108 |   0.107 (0.993×) |   0.109 (1.003×) |  0.310 (2.863×) |  1.093 (10.10×) |  0.272 (2.511×) |   0.103 (0.947×) |                  |
| document of 100 rows: sum a column per element        |  0.0570 |  0.0570 (1.000×) |  0.0571 (1.002×) |  0.529 (9.276×) |  1.088 (19.10×) |  0.350 (6.148×) |   0.178 (3.128×) |                  |
| document of 100,000 rows: serialize                   |   178.9 |   193.0 (1.079×) |   78.19 (0.437×) |  270.7 (1.513×) | 1761.1 (9.843×) |  179.1 (1.001×) |   92.40 (0.516×) |                  |
| document of 100,000 rows: deserialize                 |   46.89 |   46.08 (0.983×) |   43.69 (0.932×) |  44.79 (0.955×) |  952.0 (20.30×) |  209.5 (4.467×) |   33.96 (0.724×) |                  |
| document of 100,000 rows: sum a column per element    |   85.73 |   85.80 (1.001×) |   85.79 (1.001×) |  401.0 (4.677×) |  948.6 (11.07×) |  306.4 (3.575×) |   125.9 (1.468×) |                  |
| document of 100,000 rows: serialize into reused bytes |         |   15.95 (1.000×) |            15.95 |                 |                 |                 |                  |                  |
| vector of 100 nested tables: serialize                |   3.053 |   3.057 (1.001×) |   0.372 (0.122×) |  6.030 (1.975×) |  3.425 (1.122×) |  0.571 (0.187×) | 0.0888 (0.0291×) |                  |
| vector of 100 nested tables: deserialize              |   0.493 |   0.494 (1.003×) |   0.522 (1.059×) |  6.999 (14.20×) |  3.908 (7.926×) |  1.480 (3.002×) |  0.0722 (0.146×) |                  |
| array of 100 structs: serialize                       |   0.276 |   0.277 (1.003×) |   0.220 (0.797×) |  0.688 (2.492×) |  2.639 (9.556×) |  0.525 (1.901×) |  0.0886 (0.321×) |                  |
| array of 100 structs: deserialize                     |   0.121 |   0.121 (1.002×) |   0.135 (1.114×) |  1.107 (9.159×) |  2.908 (24.06×) |  1.012 (8.374×) |  0.0722 (0.597×) |                  |
| fixed-size record: serialize                          | 0.00501 | 0.00500 (0.998×) | 0.00499 (0.996×) |  0.101 (20.13×) | 0.0278 (5.553×) | 0.0142 (2.836×) | 0.00499 (0.996×) | 0.00500 (0.998×) |
| fixed-size record: deserialize                        | 0.00183 | 0.00183 (1.000×) | 0.00169 (0.923×) | 0.0492 (26.90×) | 0.0356 (19.43×) | 0.0176 (9.612×) | 0.00139 (0.760×) | 0.00190 (1.038×) |

Bytes allocated per call:

| Benchmark                                             | tafla     | A/A       | tafla-gen | FlatBuffers | protobuf  | MessagePack | MemoryPack | BinaryPrimitives |
| ----------------------------------------------------- | --------: | --------: | --------: | ----------: | --------: | ----------: | ---------: | ---------------: |
| record: serialize                                     |       264 |       264 |        88 |       1,472 |       192 |          80 |         80 |                  |
| record: deserialize                                   |       104 |       104 |       104 |         248 |       328 |         104 |        104 |                  |
| document of 100 rows: serialize                       |     5,080 |     5,080 |     1,320 |       4,800 |     2,816 |       1,600 |      1,288 |                  |
| document of 100 rows: deserialize                     |     1,400 |     1,400 |     1,400 |       1,544 |     3,736 |       1,400 |      1,400 |                  |
| document of 100 rows: sum a column per element        |         0 |         0 |         0 |         144 |     2,392 |       1,400 |      1,400 |                  |
| document of 100,000 rows: serialize                   | 4,001,080 | 4,001,080 | 1,200,120 |   5,394,048 | 2,387,872 |   1,499,264 |  1,200,088 |                  |
| document of 100,000 rows: deserialize                 | 1,200,200 | 1,200,200 | 1,200,200 |   1,200,344 | 3,049,528 |   1,200,200 |  1,200,200 |                  |
| document of 100,000 rows: sum a column per element    |         0 |         0 |         0 |         144 | 1,849,384 |   1,200,200 |  1,200,200 |                  |
| document of 100,000 rows: serialize into reused bytes |           |         0 |         0 |             |           |             |            |                  |
| vector of 100 nested tables: serialize                |    19,304 |    19,304 |     4,456 |      10,848 |    11,360 |       3,536 |      1,232 |                  |
| vector of 100 nested tables: deserialize              |     1,248 |     1,248 |     1,248 |       1,392 |    10,784 |       1,248 |      1,248 |                  |
| array of 100 structs: serialize                       |     3,856 |     3,856 |     2,456 |       4,696 |     7,960 |       2,880 |      1,232 |                  |
| array of 100 structs: deserialize                     |     1,248 |     1,248 |     1,248 |       1,392 |     7,584 |       2,496 |      1,248 |                  |
| fixed-size record: serialize                          |        40 |        40 |        40 |       1,432 |       144 |          48 |         40 |               40 |
| fixed-size record: deserialize                        |         0 |         0 |         0 |         144 |       208 |           0 |          0 |                0 |

The A/A column is the copy of each row's first variant.

- tafla reads a document in 108 ns at 100 rows and in 46.9 µs at 100,000,
  and tafla-gen in 109 ns and 43.7 µs, most of it the copy of its columns
  into new arrays, as MemoryPack's reads, in 103 ns and 34.0 µs, and
  FlatBuffers', in 310 ns and 44.8 µs, copy them. protobuf and MessagePack
  decode each element, in 0.95 and 0.21 ms. Summing the column in place,
  without a copy, takes tafla and tafla-gen 57 ns and 85.7 µs, 0.86 ns an
  element, the time of the additions that depend on each other, as in Go.
  FlatBuffers' accessor of each element takes 401 µs, and the others read
  the whole document first.
- The large document's copying reads varied from run to run more than any
  other row, for every codec that copies the columns alike: tafla's from 41
  to 71 µs in these three runs, MemoryPack's from 32 to 66 µs and
  FlatBuffers' from 40 to 67 µs, each slowest in the first run. In the 19
  runs of 2026-11-18, on every version of the runtime of that day, tafla's
  took from 41 to 91 µs, MemoryPack's from 31 to 92 µs and FlatBuffers'
  from 42 to 99 µs, which no change to their code explains. How the garbage
  collector reuses, or maps from the system, the 1.2 MB that each call
  allocates is the likely cause, which wasn't measured. The medians of
  three such runs don't rank these codecs.
- tafla reads the record in 23.3 ns and tafla-gen in 24.0 ns, against
  MemoryPack's 26.6 ns, MessagePack's 38.0 ns, protobuf's 55.4 ns and
  FlatBuffers' 94.8 ns, which verifies the message first. tafla-gen writes
  it in 20.2 ns, laying out its fields itself, into bytes of its 88,
  against MessagePack's 23.5 ns, MemoryPack's 28.1 ns and `TableBuilder`'s
  36.7 ns and 264 bytes, a builder and the table.
- tafla-gen writes the document of 100,000 rows in 78.2 µs, with the
  table's 1.2 MB, and in 16.0 µs into reused bytes, which allocates
  nothing, so the allocation of the 1.2 MB takes most of its write into new
  bytes. `TableBuilder` writes it in 179 µs, and its A/A copy in 193 µs,
  allocating 4.0 MB. MemoryPack writes it in 92.4 µs, MessagePack in
  179 µs, FlatBuffers in 271 µs and protobuf in 1.76 ms.
- The vector of 100 nested tables is the shape that `TableBuilder` handles
  worst, as in the other languages: 3.05 µs and 19.3 KB. tafla-gen writes it
  in 0.37 µs, with the table and the array of the items' generated fields
  that the codec creates, against MessagePack's 0.57 µs, protobuf's 3.43 µs
  and FlatBuffers' 6.03 µs. MemoryPack writes it in 89 ns, and reads it in
  72 ns: one copy of 1,200 bytes, since it writes the items as an array of
  their three floats. tafla reads it in 0.49 µs, tafla-gen in 0.52 µs,
  MessagePack in 1.48 µs, protobuf in 3.91 µs and FlatBuffers in 7.00 µs.
- tafla writes the 100 structs in 276 ns, and tafla-gen in 220 ns, which
  writes them straight into the table, from the array of the generated
  struct that the codec creates, and they read them in 121 and 135 ns.
  MemoryPack writes and reads them in 89 and 72 ns, and MessagePack,
  FlatBuffers and protobuf take 0.53 to 2.9 µs.
- tafla, tafla-gen, MemoryPack and `BinaryPrimitives` write the fixed-size
  record in 5.0 ns alike, each allocating its 12 bytes, 40 with the array's
  header. MemoryPack reads it in 1.39 ns, a struct read whole from the
  bytes, tafla-gen's struct in 1.69 ns, tafla's getters, which check each
  read's range, in 1.83 ns, and `BinaryPrimitives` in 1.90 ns.
- Against the figures that this section had before, of three runs on
  2026-11-18, tafla's and tafla-gen's rows moved by at most 2.6%, but for
  three. `TableBuilder` writes the document of 100,000 rows in 179 µs
  rather than 274 µs, 0.65 times the time, with the same 4.0 MB, where its
  write of 100 rows took 295 ns rather than 291 ns; which change to the
  runtime since then made the difference wasn't measured, and FlatBuffers'
  and MemoryPack's writes of it, whose code didn't change, moved by 0.94
  and 0.98 times. The large document's copying reads are the rows that vary
  from run to run, as above. Summing every struct by hand took 76.8 ns
  rather than 82.4 ns, and 88 ns in one of the three runs. A `TableBuilder`
  allocates 16 bytes more, in every row that writes with one.
- MessagePack is 4.1.1 in these runs, and was 3.1.12 in those of
  2026-11-18. It takes 0.23 to 0.69 times its time of those runs on every
  row, the record's read 38.0 ns rather than 94.8 ns and the large
  document's 0.21 ms rather than 0.92 ms, and allocates 1.5 MB rather than
  3.0 MB to write the large document. Google.Protobuf is 3.37.0, and was
  3.36.2; its rows moved by at most 5%.
- PR 261's recording of nested tables in place took `TableBuilder` 0.75
  times the time on the vector, with 19.3 KB rather than 37.8 KB, and 0.82
  and 0.90 times on the documents, in this suite's runs of 2026-11-18 on
  the runtime before and after it, which these runs didn't repeat.

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- encoding`
printed:

```
Encoded size (bytes)
                            record     doc 100  doc 100000      vector     structs       fixed
  tafla                         60        1296     1200096        3208        1208          12
  tafla-gen                     60        1296     1200096        3208        1208          12
  FlatBuffers                   72        1328     1200128        2832        1224          32
  protobuf                      47        1243     1187503        1900        1700          16
  MessagePack                   53        1573     1499239        3510        1604          24
  MemoryPack                    49        1261     1200061        1205        1205          12
  BinaryPrimitives                                                                          12

Truncated document of 100000 rows: deserialize
  tafla                 600048 B  threw DecodeException: Read exceeds the supplied bytes: 400000 bytes at 400092 of 600048
  tafla                     24 B  threw DecodeException: Read exceeds the supplied bytes: 8 bytes at 24 of 24
  tafla-gen             600048 B  threw DecodeException: Read exceeds the supplied bytes: 400000 bytes at 400092 of 600048
  tafla-gen                 24 B  threw DecodeException: Read exceeds the supplied bytes: 8 bytes at 24 of 24
  FlatBuffers           600064 B  threw InvalidDataException: The FlatBuffers message doesn't verify
  FlatBuffers               24 B  threw InvalidDataException: The FlatBuffers message doesn't verify
  protobuf              593751 B  threw InvalidProtocolBufferException: While parsing a protocol message, the input ended unexpectedly in the middle of a field.  This could mean either that t...
  protobuf                  24 B  threw InvalidProtocolBufferException: While parsing a protocol message, the input ended unexpectedly in the middle of a field.  This could mean either that t...
  MessagePack           749619 B  threw MessagePackSerializationException: Truncated MessagePack data reading float32 (code 0xca).
  MessagePack               24 B  threw MessagePackSerializationException: The str header claims a 4 byte payload, which cannot fit in the 0 remaining bytes
  MemoryPack            600030 B  threw MemoryPackSerializationException: Sequence reached end, reader can not provide more buffer.
  MemoryPack                24 B  threw MemoryPackSerializationException: Sequence reached end, reader can not provide more buffer.
```

The sizes of tafla, tafla-gen, FlatBuffers and protobuf are the other
languages'. MessagePack packs each integer in the fewest bytes that hold it,
as rmp-serde and msgpackr do. MemoryPack writes the vector and the array of
structs alike, as 1,205 bytes. Every library rejects the truncated document
with an exception: tafla and tafla-gen with tafla's `DecodeException`, and
FlatBuffers when its verifier fails, before it reads.

### tafla's reads

The seven benchmarks of tafla's reads of some fields, from the same runs,
by hand with `TableReader` and with tafla-gen's code. None of them
allocates.

Median of the fastest rounds in µs per call, and its ratio to tafla's:

| Benchmark                                         | tafla   | A/A              | tafla-gen        |
| ------------------------------------------------- | ------: | ---------------: | ---------------: |
| record: read the scalars                          | 0.00315 | 0.00315 (1.000×) | 0.00645 (2.048×) |
| document of 100 rows: sum a column per getter     |  0.0712 |  0.0711 (0.999×) |                  |
| document of 100,000 rows: sum a column per getter |   85.72 |   85.71 (1.000×) |                  |
| vector of 100 nested tables: read the last item   |  0.0138 |  0.0138 (1.000×) |  0.0103 (0.743×) |
| vector of 100 nested tables: sum every item       |   0.423 |   0.423 (1.000×) |   0.457 (1.082×) |
| array of 100 structs: read the last item          | 0.00286 | 0.00286 (1.000×) | 0.00520 (1.818×) |
| array of 100 structs: sum every item              |  0.0768 |  0.0763 (0.992×) |  0.0770 (1.002×) |

- `TableReader`'s getters read the record's three scalars in 3.2 ns, and a
  column's elements in 0.71 ns an element at 100 rows and 0.86 ns at
  100,000, as fast as from the column's span at 100,000 rows, 0.86 ns, and
  against 0.57 ns at 100.
- tafla-gen's reader takes 6.5 ns for the record's scalars, twice as long
  as the getters by hand, which read the same fields, and its view of the
  array of structs 5.2 ns for the last struct, against 2.9 ns, where its
  indexer checks the index and the generated struct's constructor the
  struct's length, besides the reader's checks. Why the record's read takes
  twice as long wasn't investigated.
- The vector's last item takes 13.8 ns by hand and 10.3 ns through
  tafla-gen's view, and every item 0.42 and 0.46 µs, 4.2 and 4.6 ns an item.
  Every struct of the array takes 77 ns either way; by hand it took 76, 88
  and 77 ns in the three runs.
- These rows are within 2% of the figures of 2026-11-18, but for the sum
  of every struct by hand, as above. In this suite's runs of that day,
  which these didn't repeat, PR 263's span `TableReader` took 0.30 to 0.72
  times the time of the `ReadOnlyMemory<byte>` reader before it on these
  rows.

### tafla-gen's borrowed writes

The `borrowed` table times tafla-gen's `SerializeBorrowed()`, which writes
the record and the documents forward into the thread's `TableScratch`, with
no sizer, and lends the bytes, beside its `Serialize()` into new bytes and
its A/A copy, in the same rounds. The borrowed call keeps the length of
the bytes lent, and checks before timing that they're the bytes of
`Serialize()`, as `RoundTripTests` does. The document of 100,000 rows may
take more than a scratch's 64 KiB, so `SerializeBorrowed()` writes it into
new bytes with `Serialize()`, and it has no row: `Serialize()`'s call keeps
its 1.2 MB until the next, and the borrowed call doesn't, which took the
borrowed call 0.45 of the time on the large object heap. The strings suite
has the same table, of its 16 strings.

```sh
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- --run ': borrowed$'
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- strings --run ': borrowed$'
```

The fastest of four processes in ns per call, on an Apple M2 Pro with .NET
10.0, on 2026-12-12, and the range of the ratio to `Serialize()` over the
processes. The A/A pairs agreed within 1%, and `SerializeBorrowed()`
allocated nothing:

| Benchmark                         | Serialize() | A/A   | SerializeBorrowed() | Ratio     |
| --------------------------------- | ----------: | ----: | ------------------: | --------: |
| record                            |        17.0 |  17.0 |                10.4 | 0.60–0.61 |
| document of 100 rows              |         111 |   111 |                65.2 | 0.58–0.61 |
| 16 × empty                        |         119 |   119 |                 101 | 0.85–0.86 |
| 16 × 8 chars of ASCII             |         135 |   135 |                 107 | 0.79      |
| 16 × 32 chars of ASCII            |         184 |   184 |                 135 | 0.73–0.74 |
| 16 × 8 chars of 3 bytes           |         260 |   260 |                 224 | 0.85–0.86 |
| 16 × 128 chars of ASCII           |         300 |   301 |                 195 | 0.64–0.65 |
| 16 × 256 chars of 3 bytes         |       3,920 | 3,932 |               3,429 | 0.86–0.87 |
| 16 × 1,024 chars of ASCII         |       1,250 | 1,250 |                 701 | 0.55–0.57 |

The other shapes of the strings suite took 0.70 to 0.88. The borrowed write
saves the allocation of the table's bytes and the copy of its strings
from the `StringScratch` into them, so it saves most on long
ASCII strings, whose encoding is quick, and least on characters of 3 bytes,
whose encoding takes most of the time.

The same table times tafla-gen's `SerializeTo()`, which writes the message
forward into an `ArrayBufferWriter<byte>` that the benchmark keeps and
resets before each call, as the buffer writer that a caller writes several
messages into. The call checks before timing that the bytes written are
those of `Serialize()`. The harness grows the buffer writer before each of
the call's samples, outside the time, and lets it go after, so that it
holds memory only while `SerializeTo()` is timed: kept from the checks, the
1.2 MB that it grew to for the document of 100,000 rows made other codecs'
writes of that document 1.1 to 1.3 times as slow. That document takes more
than a scratch's room, but not an array's, so it has a row with
`SerializeTo()` alone.

```sh
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- --run ': borrowed$'
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- strings --run ': borrowed$'
```

The fastest of four processes in ns per call, on an Apple M2 Pro with .NET
10.0, on 2026-12-13, and the range of the ratio to `Serialize()` over the
processes. The A/A pairs agreed within 3%, and `SerializeTo()` allocated
nothing:

| Benchmark                         | Serialize() | A/A    | SerializeTo() | Ratio     |
| --------------------------------- | ----------: | -----: | ------------: | --------: |
| record                            |        17.6 |   17.6 |          13.4 | 0.75–0.76 |
| document of 100 rows              |         114 |    115 |          75.5 | 0.64–0.69 |
| document of 100,000 rows          |      36,861 | 36,495 |        15,998 | 0.21–0.45 |
| 16 × empty                        |         121 |    120 |          98.0 | 0.81–0.82 |
| 16 × 8 chars of ASCII             |         138 |    138 |           112 | 0.81      |
| 16 × 32 chars of ASCII            |         186 |    187 |           146 | 0.76–0.79 |
| 16 × 8 chars of 3 bytes           |         263 |    262 |           227 | 0.86–0.87 |
| 16 × 128 chars of ASCII           |         308 |    307 |           204 | 0.65–0.67 |
| 16 × 256 chars of 3 bytes         |       3,943 |  3,946 |         3,460 | 0.86–0.88 |
| 16 × 1,024 chars of ASCII         |       1,284 |  1,288 |           728 | 0.56–0.57 |

In the same rounds, `SerializeTo()` took 0.97 to 1.12 times the time of
`SerializeBorrowed()` on the document of 100 rows and the strings, the
most for ASCII of 32 to 129 characters, and 1.27 times on the record: the
buffer writer's interface calls, `GetMemory()` and `Advance()`, and the
check of its memory add about 3 ns to a call. The other shapes of the
strings suite took 0.54 to 0.89 of `Serialize()`'s time.
`Serialize()` of the document of 100,000 rows took 37 µs in two of the
processes and 76 to 79 µs in the other two, as the collector treats the
1.2 MB that each call allocates on the large object heap, so its ratio
ranges from 0.21 to 0.45, while `SerializeTo()` took 16.0 to 17.0 µs in
every process.

## Strings

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- strings`
compares how tafla and the comparison's libraries write and read strings,
as the strings suites of TypeScript, Rust, C++ and Java do. The
comparison's workloads hold one string, of 16 bytes of ASCII. Each table
here holds 16 distinct strings of one shape and nothing else, so that a
call spends most of its time on their UTF-8. By the length of each string
in UTF-8, the shapes are:

- 16 empty strings, which time what a call takes without any: the table,
  its offsets and lengths, and the library's own work.
- The TypeScript suite's shapes: ASCII of 8, 16, 32, 33, 64, 256 and 1,024
  characters, 8 characters with one of 2 bytes, 16 with two of 2 bytes, 15
  with one of 4 bytes, 31 and 33 with the last of 2 bytes, and 8, 32 and
  256 characters of 3 bytes.
- 10 and 11, and 85 and 86 characters of 3 bytes, of 30 and 33, and 255
  and 258 bytes, either side of MessagePack's guess of a string's header
  from its number of characters: it reserves 1 byte for up to 31
  characters and 2 for up to 255, and moves the bytes that it encoded when
  their count needs a longer header.
- 42 and 43 characters of ASCII, either side of the longest string that
  protobuf encodes straight into its buffer, 42 characters, which take at
  most 128 bytes at 3 a character. It counts a longer string's UTF-8 again
  before writing it, after counting it once to size the message.
- Either side of the lengths at which `TableReader.GetString()` decodes a
  string another way: up to 128 bytes in one pass, into characters on the
  stack, which it copies into the string, longer ASCII as Latin-1, whose
  characters are its bytes, other UTF-8 of up to 1,024 bytes in one pass
  into the thread's characters, and longer UTF-8 by counting the
  characters after its ASCII and decoding them into a string of that
  length. These are 128 and 129 characters of ASCII, 42 and 43 characters
  of 3 bytes, of 126 and 129 bytes, 1,024 and 1,025 characters of ASCII,
  and 341 and 342 characters of 3 bytes, of 1,023 and 1,026 bytes.

The characters of 2 bytes are Latin-1 letters, those of 3 bytes CJK
ideographs, and those of 4 bytes emoji, each a surrogate pair in a .NET
string. `StringShapes.cs` ports the TypeScript suite's generator, with its
seeds, alphabets and lengths in characters, so that the shapes that both
suites have hold the same strings. A shape that another language's suite
has takes that suite's seed, and holds its strings: Java's 42, 43 and 128
characters of ASCII, C++'s 341 characters of 3 bytes and Rust's 342. The
others take seeds of their own. `StringsTests` checks every shape against
values that the TypeScript generator printed of it.

The codecs are the comparison's, each with the strings' two operations,
marked `NoInlining`:

- The suite times string fields, so **tafla** writes a table of 16 string
  fields, rather than a vector of strings, which
  [Lists of strings](#lists-of-strings) times, with a `TableBuilder`, whose
  `SetString()` encodes each string's UTF-8 into the table in one pass,
  into room for 3 bytes a UTF-16 code unit, or for 1 byte a code unit of a
  string of more than 255, grown for the rest of one that isn't ASCII, and
  reads each string with `GetString()`.
  **tafla-gen**'s code of `strings.tafla`, a copy of the TypeScript suite's
  schema, in `Tafla.Benchmarks/Generated/Strings/`, writes the same table
  from its generated fields, which the codec creates in each call, encoding
  the strings once, into the thread's `StringScratch`, one after another as
  they lie in the table, which a `TableSizer` takes their lengths from and
  a `TableWriter` copies into the table at once, and reads each string with
  its getter.
  Both write the same bytes, which `StringsTests` checks.
- **FlatBuffers** writes a vector of strings, of `schemas/strings.fbs`, each
  with `CreateString()`, with a new builder of 1,024 bytes, and reads it
  after the generated verifier verifies the message.
- **protobuf** writes a repeated string, of `schemas/strings.proto`, filled
  with `AddRange()`, with `ToByteArray()`, and parses it, copying the
  repeated field into an array.
- **MessagePack** and **MemoryPack** write a `string[]`, with their default
  options. MemoryPack writes each string's UTF-8 after 8 bytes of
  lengths, and an empty string as 4 bytes.

Each read returns a new array of 16 new strings. Before timing, every codec
must read back every string, as `dotnet test` checks too, and each
benchmark times tafla's codec again as an **A/A** pair. The suite runs with
the comparison's harness and method, interleaved, the fastest of 30 rounds
after 3 warm-up rounds and 4 tiering passes, and prints each codec's
encoded sizes after the timings.

```sh
uptime
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- strings
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- strings --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each benchmark briefly, to check that it works, as CI does.
A full run takes about 6 minutes.

### Results

One full run on 2026-12-11, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with .NET 10.0.15 and the workstation GC, through the machine's benchmark
lock, on the runtime of commit `e7e36534`, PR 547's merge. It took 352
seconds. Other processes kept the 1-minute load average at 2.32 when it
started and 1.40 when it ended, on the 10 cores. The median round was
within 4.6% of the fastest for all of the 406 variants' runs, with a median
of 1.0%, and the A/A pair agreed within 0.9%. A second full run, 40 minutes
later, at a load of 1.65 and 1.58, isn't in the tables: its fastest rounds
were within 2% of this run's for 358 of the 406 variants, and within 5% for
all but MessagePack's reads of 32 and 33 characters of ASCII, which were 6%
faster.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark                                   | tafla | A/A            | tafla-gen      | FlatBuffers    | protobuf       | MessagePack     | MemoryPack      |
| ------------------------------------------- | ----: | -------------: | -------------: | -------------: | -------------: | --------------: | --------------: |
| 16 × empty: serialize                       | 0.108 | 0.107 (0.996×) | 0.170 (1.578×) | 0.373 (3.470×) | 0.272 (2.524×) | 0.0689 (0.640×) |  0.115 (1.069×) |
| 16 × empty: deserialize                     | 0.119 | 0.120 (1.006×) | 0.118 (0.988×) | 0.388 (3.258×) | 0.178 (1.494×) |  0.127 (1.066×) | 0.0662 (0.556×) |
| 16 × 8 chars of ASCII: serialize            | 0.157 | 0.157 (1.002×) | 0.196 (1.249×) | 0.404 (2.582×) | 0.290 (1.853×) |  0.118 (0.751×) |  0.209 (1.333×) |
| 16 × 8 chars of ASCII: deserialize          | 0.245 | 0.245 (1.001×) | 0.242 (0.986×) | 0.591 (2.413×) | 0.369 (1.506×) |  0.230 (0.938×) |  0.219 (0.893×) |
| 16 × 8 chars, one of 2 bytes: serialize     | 0.287 | 0.286 (0.997×) | 0.399 (1.393×) | 0.583 (2.034×) | 0.502 (1.749×) |  0.198 (0.690×) |  0.294 (1.027×) |
| 16 × 8 chars, one of 2 bytes: deserialize   | 0.321 | 0.322 (1.004×) | 0.316 (0.985×) | 0.740 (2.307×) | 0.531 (1.655×) |  0.399 (1.244×) |  0.300 (0.936×) |
| 16 × 16 chars of ASCII: serialize           | 0.206 | 0.206 (0.998×) | 0.226 (1.097×) | 0.432 (2.094×) | 0.341 (1.653×) |  0.141 (0.682×) |  0.229 (1.111×) |
| 16 × 16 chars of ASCII: deserialize         | 0.251 | 0.252 (1.003×) | 0.249 (0.991×) | 0.701 (2.793×) | 0.450 (1.792×) |  0.312 (1.241×) |  0.288 (1.148×) |
| 16 × 16 chars, two of 2 bytes: serialize    | 0.370 | 0.370 (0.998×) | 0.526 (1.419×) | 0.706 (1.906×) | 0.641 (1.730×) |  0.293 (0.792×) |  0.381 (1.029×) |
| 16 × 16 chars, two of 2 bytes: deserialize  | 0.437 | 0.437 (1.001×) | 0.434 (0.993×) | 0.947 (2.169×) | 0.736 (1.686×) |  0.616 (1.411×) |  0.428 (0.980×) |
| 16 × 15 chars, one of 4 bytes: serialize    | 0.292 | 0.292 (1.000×) | 0.446 (1.528×) | 0.644 (2.207×) | 0.567 (1.945×) |  0.209 (0.717×) |  0.297 (1.017×) |
| 16 × 15 chars, one of 4 bytes: deserialize  | 0.381 | 0.383 (1.006×) | 0.384 (1.008×) | 0.825 (2.166×) | 0.602 (1.582×) |  0.486 (1.278×) |  0.358 (0.940×) |
| 16 × 8 chars of 3 bytes: serialize          | 0.322 | 0.322 (0.999×) | 0.393 (1.218×) | 0.581 (1.804×) | 0.432 (1.340×) |  0.247 (0.767×) |  0.332 (1.031×) |
| 16 × 8 chars of 3 bytes: deserialize        | 0.442 | 0.441 (0.998×) | 0.440 (0.995×) | 0.966 (2.188×) | 0.709 (1.605×) |  0.583 (1.320×) |  0.401 (0.908×) |
| 16 × 10 chars of 3 bytes: serialize         | 0.413 | 0.414 (1.002×) | 0.436 (1.055×) | 0.615 (1.488×) | 0.494 (1.195×) |  0.274 (0.664×) |  0.363 (0.879×) |
| 16 × 10 chars of 3 bytes: deserialize       | 0.483 | 0.481 (0.996×) | 0.479 (0.992×) | 1.006 (2.084×) | 0.756 (1.566×) |  0.631 (1.306×) |  0.438 (0.907×) |
| 16 × 31 chars, last of 2 bytes: serialize   | 0.325 | 0.325 (1.000×) | 0.332 (1.024×) | 0.531 (1.637×) | 0.407 (1.254×) |  0.357 (1.101×) |  0.290 (0.893×) |
| 16 × 31 chars, last of 2 bytes: deserialize | 0.356 | 0.355 (0.999×) | 0.351 (0.988×) | 0.841 (2.364×) | 0.599 (1.684×) |  0.493 (1.386×) |  0.355 (0.999×) |
| 16 × 32 chars of ASCII: serialize           | 0.276 | 0.277 (1.005×) | 0.253 (0.915×) | 0.465 (1.685×) | 0.383 (1.385×) |  0.187 (0.678×) |  0.247 (0.893×) |
| 16 × 32 chars of ASCII: deserialize         | 0.283 | 0.282 (0.996×) | 0.279 (0.985×) | 0.762 (2.688×) | 0.506 (1.784×) |  0.391 (1.379×) |  0.311 (1.097×) |
| 16 × 11 chars of 3 bytes: serialize         | 0.433 | 0.432 (0.998×) | 0.461 (1.064×) | 0.660 (1.525×) | 0.531 (1.227×) |  0.456 (1.054×) |  0.386 (0.891×) |
| 16 × 11 chars of 3 bytes: deserialize       | 0.495 | 0.493 (0.996×) | 0.480 (0.969×) | 1.060 (2.141×) | 0.806 (1.628×) |  0.699 (1.411×) |  0.433 (0.875×) |
| 16 × 33 chars of ASCII: serialize           | 0.293 | 0.292 (0.997×) | 0.261 (0.889×) | 0.466 (1.587×) | 0.376 (1.282×) |  0.188 (0.639×) |  0.252 (0.860×) |
| 16 × 33 chars of ASCII: deserialize         | 0.298 | 0.297 (0.996×) | 0.292 (0.978×) | 0.757 (2.540×) | 0.493 (1.652×) |  0.410 (1.374×) |  0.318 (1.066×) |
| 16 × 33 chars, last of 2 bytes: serialize   | 0.309 | 0.310 (1.005×) | 0.319 (1.034×) | 0.550 (1.782×) | 0.448 (1.451×) |  0.208 (0.673×) |  0.276 (0.896×) |
| 16 × 33 chars, last of 2 bytes: deserialize | 0.337 | 0.338 (1.003×) | 0.336 (0.998×) | 0.847 (2.511×) | 0.607 (1.799×) |  0.479 (1.419×) |  0.361 (1.072×) |
| 16 × 42 chars of ASCII: serialize           | 0.297 | 0.297 (1.000×) | 0.271 (0.911×) | 0.474 (1.597×) | 0.405 (1.365×) |  0.202 (0.681×) |  0.259 (0.873×) |
| 16 × 42 chars of ASCII: deserialize         | 0.331 | 0.330 (0.996×) | 0.325 (0.982×) | 0.687 (2.072×) | 0.480 (1.449×) |  0.344 (1.038×) |  0.277 (0.837×) |
| 16 × 43 chars of ASCII: serialize           | 0.304 | 0.304 (0.999×) | 0.277 (0.912×) | 0.471 (1.550×) | 0.452 (1.487×) |  0.201 (0.662×) |  0.264 (0.868×) |
| 16 × 43 chars of ASCII: deserialize         | 0.338 | 0.337 (0.998×) | 0.335 (0.992×) | 0.683 (2.024×) | 0.479 (1.420×) |  0.359 (1.064×) |  0.281 (0.833×) |
| 16 × 64 chars of ASCII: serialize           | 0.405 | 0.403 (0.994×) | 0.300 (0.739×) | 0.614 (1.515×) | 0.520 (1.282×) |  0.261 (0.643×) |  0.286 (0.706×) |
| 16 × 64 chars of ASCII: deserialize         | 0.360 | 0.359 (0.999×) | 0.357 (0.991×) | 0.806 (2.240×) | 0.563 (1.566×) |  0.433 (1.204×) |  0.357 (0.992×) |
| 16 × 32 chars of 3 bytes: serialize         | 0.835 | 0.833 (0.997×) | 0.883 (1.057×) | 1.165 (1.395×) | 0.885 (1.060×) |  0.639 (0.765×) |  0.686 (0.821×) |
| 16 × 32 chars of 3 bytes: deserialize       | 0.945 | 0.941 (0.995×) | 0.933 (0.987×) | 1.676 (1.773×) | 1.423 (1.506×) |  1.313 (1.389×) |  0.849 (0.898×) |
| 16 × 42 chars of 3 bytes: serialize         | 1.144 | 1.145 (1.001×) | 1.032 (0.903×) | 1.518 (1.327×) | 1.107 (0.968×) |  0.802 (0.701×) |  0.844 (0.738×) |
| 16 × 42 chars of 3 bytes: deserialize       | 1.293 | 1.292 (1.000×) | 1.290 (0.998×) | 2.092 (1.618×) | 1.844 (1.426×) |  1.730 (1.338×) |  1.174 (0.908×) |
| 16 × 128 chars of ASCII: serialize          | 0.576 | 0.576 (1.000×) | 0.390 (0.676×) | 0.872 (1.513×) | 0.840 (1.458×) |  0.324 (0.562×) |  0.372 (0.645×) |
| 16 × 128 chars of ASCII: deserialize        | 0.566 | 0.566 (1.000×) | 0.572 (1.011×) | 0.923 (1.630×) | 0.690 (1.220×) |  0.555 (0.980×) |  0.444 (0.785×) |
| 16 × 43 chars of 3 bytes: serialize         | 1.165 | 1.169 (1.004×) | 1.084 (0.931×) | 1.550 (1.331×) | 1.531 (1.315×) |  0.820 (0.704×) |  0.856 (0.735×) |
| 16 × 43 chars of 3 bytes: deserialize       | 1.302 | 1.302 (1.000×) | 1.270 (0.975×) | 2.088 (1.604×) | 1.840 (1.413×) |  1.710 (1.314×) |  1.166 (0.896×) |
| 16 × 129 chars of ASCII: serialize          | 0.588 | 0.591 (1.005×) | 0.402 (0.683×) | 0.874 (1.485×) | 0.844 (1.434×) |  0.336 (0.571×) |  0.373 (0.635×) |
| 16 × 129 chars of ASCII: deserialize        | 0.417 | 0.419 (1.005×) | 0.414 (0.992×) | 0.930 (2.229×) | 0.701 (1.681×) |  0.569 (1.365×) |  0.453 (1.087×) |
| 16 × 85 chars of 3 bytes: serialize         | 1.962 | 1.959 (0.998×) | 2.019 (1.029×) | 2.787 (1.421×) | 2.672 (1.362×) |  1.530 (0.780×) |  1.564 (0.797×) |
| 16 × 85 chars of 3 bytes: deserialize       | 2.154 | 2.154 (1.000×) | 2.108 (0.978×) | 3.367 (1.563×) | 3.062 (1.421×) |  2.965 (1.376×) |  2.002 (0.929×) |
| 16 × 256 chars of ASCII: serialize          | 0.860 | 0.861 (1.001×) | 0.568 (0.661×) | 1.389 (1.615×) | 1.529 (1.777×) |  0.449 (0.522×) |  0.496 (0.577×) |
| 16 × 256 chars of ASCII: deserialize        | 0.629 | 0.628 (0.998×) | 0.590 (0.938×) | 1.171 (1.862×) | 0.931 (1.481×) |  0.803 (1.277×) |  0.624 (0.991×) |
| 16 × 86 chars of 3 bytes: serialize         | 1.975 | 1.970 (0.998×) | 2.046 (1.036×) | 2.830 (1.433×) | 2.714 (1.374×) |  1.680 (0.851×) |  1.576 (0.798×) |
| 16 × 86 chars of 3 bytes: deserialize       | 2.210 | 2.207 (0.998×) | 2.165 (0.979×) | 3.437 (1.555×) | 3.175 (1.437×) |  3.044 (1.377×) |  2.046 (0.926×) |
| 16 × 256 chars of 3 bytes: serialize        | 5.015 | 5.011 (0.999×) | 5.093 (1.016×) | 6.495 (1.295×) | 6.603 (1.317×) |  3.801 (0.758×) |  3.838 (0.765×) |
| 16 × 256 chars of 3 bytes: deserialize      | 5.776 | 5.766 (0.998×) | 5.709 (0.988×) | 8.499 (1.472×) | 8.008 (1.387×) |  7.914 (1.370×) |  5.279 (0.914×) |
| 16 × 341 chars of 3 bytes: serialize        | 6.462 | 6.472 (1.002×) | 6.679 (1.034×) | 8.999 (1.393×) | 8.733 (1.351×) |  5.059 (0.783×) |  4.995 (0.773×) |
| 16 × 341 chars of 3 bytes: deserialize      | 7.497 | 7.495 (1.000×) | 7.408 (0.988×) | 11.20 (1.493×) | 10.55 (1.408×) |  10.46 (1.395×) |  6.904 (0.921×) |
| 16 × 1,024 chars of ASCII: serialize        | 2.455 | 2.450 (0.998×) | 1.636 (0.666×) | 3.853 (1.569×) | 7.109 (2.895×) |  1.123 (0.457×) |  1.172 (0.477×) |
| 16 × 1,024 chars of ASCII: deserialize      | 1.785 | 1.788 (1.001×) | 1.778 (0.996×) | 2.610 (1.462×) | 2.413 (1.352×) |  2.244 (1.257×) |  1.754 (0.983×) |
| 16 × 1,025 chars of ASCII: serialize        | 2.460 | 2.441 (0.992×) | 1.622 (0.659×) | 3.818 (1.552×) | 7.117 (2.893×) |  1.115 (0.453×) |  1.191 (0.484×) |
| 16 × 1,025 chars of ASCII: deserialize      | 1.744 | 1.759 (1.008×) | 1.757 (1.007×) | 2.594 (1.487×) | 2.408 (1.381×) |  2.250 (1.290×) |  1.756 (1.007×) |
| 16 × 342 chars of 3 bytes: serialize        | 6.451 | 6.457 (1.001×) | 6.762 (1.048×) | 9.041 (1.402×) | 8.800 (1.364×) |  5.098 (0.790×) |  5.067 (0.786×) |
| 16 × 342 chars of 3 bytes: deserialize      | 7.693 | 7.697 (1.001×) | 7.687 (0.999×) | 11.29 (1.468×) | 10.65 (1.385×) |  10.54 (1.370×) |  6.963 (0.905×) |

Bytes that each serialize allocates. Each deserialize allocates the array
and its 16 strings, the same for every codec, and FlatBuffers 144 bytes
and protobuf 472 more:

| Benchmark                                   | tafla  | A/A    | tafla-gen | FlatBuffers | protobuf | MessagePack | MemoryPack |
| ------------------------------------------- | -----: | -----: | --------: | ----------: | -------: | ----------: | ---------: |
| 16 × empty: serialize                       |    376 |    376 |       152 |       1,704 |      368 |          48 |         96 |
| 16 × 8 chars of ASCII: serialize            |    784 |    784 |       280 |       1,832 |      496 |         176 |        288 |
| 16 × 8 chars, one of 2 bytes: serialize     |  1,336 |  1,336 |       296 |       1,832 |      512 |         192 |        304 |
| 16 × 16 chars of ASCII: serialize           |  1,448 |  1,448 |       408 |       1,960 |      624 |         304 |        416 |
| 16 × 16 chars, two of 2 bytes: serialize    |  1,480 |  1,480 |       440 |       1,960 |      656 |         336 |        448 |
| 16 × 15 chars, one of 4 bytes: serialize    |  1,480 |  1,480 |       440 |       1,960 |      656 |         336 |        448 |
| 16 × 8 chars of 3 bytes: serialize          |  1,576 |  1,576 |       536 |       2,088 |      752 |         432 |        544 |
| 16 × 10 chars of 3 bytes: serialize         |  2,720 |  2,720 |       632 |       2,152 |      848 |         528 |        640 |
| 16 × 31 chars, last of 2 bytes: serialize   |  2,752 |  2,752 |       664 |       2,216 |      880 |         576 |        672 |
| 16 × 32 chars of ASCII: serialize           |  2,752 |  2,752 |       664 |       2,216 |      880 |         576 |        672 |
| 16 × 11 chars of 3 bytes: serialize         |  2,768 |  2,768 |       680 |       2,216 |      896 |         592 |        688 |
| 16 × 33 chars of ASCII: serialize           |  2,768 |  2,768 |       680 |       2,216 |      896 |         592 |        688 |
| 16 × 33 chars, last of 2 bytes: serialize   |  2,784 |  2,784 |       696 |       2,216 |      912 |         608 |        704 |
| 16 × 42 chars of ASCII: serialize           |  2,912 |  2,912 |       824 |       2,344 |    1,040 |         736 |        832 |
| 16 × 43 chars of ASCII: serialize           |  2,928 |  2,928 |       840 |       2,344 |    1,056 |         752 |        848 |
| 16 × 64 chars of ASCII: serialize           |  5,400 |  5,400 |     1,176 |       4,800 |    1,392 |       1,088 |      1,184 |
| 16 × 32 chars of 3 bytes: serialize         |  5,848 |  5,848 |     1,688 |       5,312 |    1,904 |       1,600 |      1,696 |
| 16 × 42 chars of 3 bytes: serialize         | 10,448 | 10,448 |     2,168 |       9,880 |    2,384 |       2,080 |      2,176 |
| 16 × 128 chars of ASCII: serialize          |  9,304 |  9,304 |     2,200 |       9,944 |    2,432 |       2,112 |      2,208 |
| 16 × 43 chars of 3 bytes: serialize         | 10,496 | 10,496 |     2,216 |       9,944 |    2,448 |       2,128 |      2,224 |
| 16 × 129 chars of ASCII: serialize          |  9,368 |  9,368 |     2,216 |       9,944 |    2,448 |       2,128 |      2,224 |
| 16 × 85 chars of 3 bytes: serialize         | 14,600 | 14,600 |     4,232 |      20,144 |    4,464 |       4,144 |      4,240 |
| 16 × 256 chars of ASCII: serialize          | 14,640 | 14,640 |     4,248 |      20,208 |    4,480 |       4,176 |      4,256 |
| 16 × 86 chars of 3 bytes: serialize         | 14,736 | 14,736 |     4,280 |      20,208 |    4,512 |       4,208 |      4,288 |
| 16 × 256 chars of 3 bytes: serialize        | 39,056 | 39,056 |    12,440 |      44,808 |   12,672 |      12,368 |     12,448 |
| 16 × 341 chars of 3 bytes: serialize        | 51,136 | 51,136 |    16,520 |      81,632 |   16,752 |      16,448 |     16,528 |
| 16 × 1,024 chars of ASCII: serialize        | 50,736 | 50,736 |    16,536 |      81,696 |   16,768 |      16,464 |     16,544 |
| 16 × 1,025 chars of ASCII: serialize        | 50,792 | 50,792 |    16,552 |      81,696 |   16,784 |      16,480 |     16,560 |
| 16 × 342 chars of 3 bytes: serialize        | 51,272 | 51,272 |    16,568 |      81,696 |   16,800 |      16,496 |     16,576 |

The encoded tables are 128 bytes for 16 empty strings, of a header and 16
offsets and lengths, where protobuf's message is 32 bytes and MessagePack's
19, and from 64 characters of ASCII, 1,152 bytes, at most 9% longer than
the others'.

- **Serializing with `TableBuilder` trails MessagePack on 27 of the 29
  shapes, and MemoryPack on 22.** MessagePack writes those 27 in 0.45–0.85
  of tafla's time, and takes 1.05× and 1.10× for 11 characters of 3 bytes
  and 31 with the last of 2 bytes, where it moves the bytes that it
  encoded. MemoryPack takes 1.02–1.33 times tafla's time for the 7 shapes
  of up to 24 bytes a string, and 0.48–0.90 of it for the others.
  protobuf writes one shape faster, 42 characters of 3 bytes, at 0.97×,
  and FlatBuffers none. tafla takes 1.12–2.21 times the fastest library's
  time: 2.19× and 2.21× MessagePack's for 1,024 and 1,025 characters of
  ASCII, 1.91× for 256, 1.78× and 1.75× for 128 and 129, and 1.56× for 16
  empty strings. `TableBuilder` allocates 2.9–4.9 times the table's bytes,
  50,736 bytes for a table of 16,512, as it doubles its bytes and copies
  the table into bytes of its length, where the libraries allocate about
  the message.
- **tafla-gen writes 12 shapes faster than `TableBuilder` and 17 slower,
  and trails the faster of MessagePack and MemoryPack on every shape**, at
  1.15–2.46 times its time. It writes ASCII of 32 characters and more, and
  42 and 43 characters of 3 bytes, in 0.66–0.93 of `TableBuilder`'s time,
  and the other shapes in 1.02–1.58 times: 16 empty strings in 170 ns to
  `TableBuilder`'s 108 and MessagePack's 69, 15 characters with one of 4
  bytes in 1.53×, and 16 with two of 2 bytes in 1.42×. It writes one shape
  faster than MessagePack, and 2, of 8 and 16 characters of ASCII, faster
  than MemoryPack. It allocates the table and 24 bytes, as the libraries
  allocate about the message, so the difference is time spent. It counts
  each string's UTF-8 before encoding it, where `TableBuilder` and
  MessagePack encode into room for the most bytes that its characters can
  take, which may explain the difference, which this suite doesn't measure
  apart.
- **Deserializing, tafla and tafla-gen take the same time**, within 0.94–1.01,
  and read faster than FlatBuffers, at 1.46–3.30 times their time, and
  protobuf, at 1.21–1.81 times, and than MessagePack on all but 2 shapes,
  8 and 128 characters of ASCII, where MessagePack takes 0.94–0.98 of
  their time. MemoryPack reads faster than tafla on 23 of the 29 shapes,
  in 0.56–1.00 of its time, most where `GetString()` does the most work
  beside the bytes:
  - 16 empty strings, 119 ns to MemoryPack's 66, 1.80×, the fixed cost of
    reading a string, with the same allocation, of the array alone.
  - 128 characters of ASCII, 1.27×, 0.566 µs to MemoryPack's 0.444, where
    tafla reads 129 characters, as Latin-1, in 0.417 µs, faster than
    MemoryPack: its decode on the stack takes 1.36 times as long as the
    one of Latin-1 a byte later.
  - 42 and 43 characters of ASCII, 1.20×.
  - The other shapes, at most 1.14×.
- **Reading a string of more than 1,024 bytes no longer costs more than one
  of 1,024.** tafla reads 342 characters of 3 bytes, of 1,026 bytes, in
  7.69 µs, 1.03 times its 7.50 µs for 341, and 1.10 times MemoryPack's
  6.96 µs, and 1,025 characters of ASCII in 1.74 µs, as fast as 1,024 and
  as MemoryPack.
- Against the run of 2026-12-10, which this section had before, on the
  runtime before PRs 533 and 547:
  - `TableBuilder` writes every shape in 0.56–0.87 of the time, with a
    median of 0.79: 15 characters with one of 4 bytes in 0.292 µs rather
    than 0.525 µs, and 16 empty strings in 0.108 µs rather than 0.151 µs.
    It allocates within 1.2% of the bytes, but for 128 and 129 characters of
    ASCII, at 0.89.
  - tafla and tafla-gen read 342 characters of 3 bytes in 0.73 of the
    time, 7.69 µs rather than 10.58 µs, and 1,025 characters of ASCII in
    0.77, 1.74 µs rather than 2.28 µs. Their other reads are within 4%.
  - tafla-gen's writes are within 4%, but for 8 characters with one of 2
    bytes, at 1.14×, and 16 with two of 2 bytes, at 1.11×. protobuf's
    writes of those two shapes took 1.13× and 1.10×, and FlatBuffers'
    1.10× and 1.06×, in both of this day's runs, so the cause is likely
    outside tafla-gen's code, which didn't change; it wasn't found. The
    libraries' other rows are within 6%, but for MemoryPack's writes, at
    0.90–1.00, with a median of 0.95.

### Limits of the comparison

- The libraries don't do the same work to read a string. tafla, protobuf
  and MemoryPack reject invalid UTF-8, with tafla's `DecodeException`,
  protobuf's `InvalidProtocolBufferException` and MemoryPack's
  `MemoryPackSerializationException`, where FlatBuffers and MessagePack
  read it with U+FFFD in place of each invalid sequence, as
  `Encoding.UTF8` decodes it, as each codec's read of strings with a lead
  byte without its continuation showed. FlatBuffers' verifier checks where
  each string lies, and not its UTF-8.
- tafla-gen, FlatBuffers and protobuf count each string's UTF-8 before
  they encode it, and MessagePack encodes it into room for the most bytes
  that its characters can take. `TableBuilder` does too for a string of up
  to 255 chars, and encodes a longer one into room for 1 byte a char, which
  it grows for the rest of one that isn't ASCII. MessagePack and MemoryPack
  write into pooled buffers and copy each message into new bytes, which
  their `IBufferWriter<byte>` overloads would avoid, as in the comparison.
- A shape's times depend on what else the process ran. In two runs of
  three shapes' writes alone, with `--run`, every codec took 0.69–0.84 of
  its time in the full run for 8 characters with one of 2 bytes and 16
  with two of 2 bytes, and 0.87–0.99 for 8 characters of 3 bytes. .NET's
  own UTF-8 code, which every codec calls, is compiled once in a process,
  with the profile of the shapes that ran before it, which is the likely
  cause, and wasn't measured. The table's ratios compare codecs within one
  process, where each shape's variants run interleaved.
- `TableBuilder` starts with room for 64 bytes after its header, and
  doubles its bytes as the strings fill them, and FlatBuffers' builder
  starts at 1 KiB, and doubles by copying, so both copy the strings of the
  longer shapes several times, and `TableBuilder` copies the table once
  more into bytes of its length. tafla-gen's code counts the table's length
  first, and allocates it alone.

## Lists of strings

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- lists`
compares how the code that tafla-gen generates writes and reads lists of
10, 100 and 10,000 distinct strings of 16 or 256 characters of ASCII, or of
8 characters of 3 bytes in UTF-8, the CJK ideographs from U+4E00, which are
one UTF-16 code unit each. They're three of the eight kinds of strings of
the TypeScript suite of lists, `typescript/benchmarks/strings/lists/`, with
its values: `ListShapes.cs` makes them with the comparison's xorshift, from
the seed that TypeScript gives each shape, as `ListsTests` checks against
values that the TypeScript suite printed. tafla-gen's code of
`lists.tafla`, a copy of the TypeScript suite's schema, in
`Tafla.Benchmarks/Generated/Lists/`, writes each list in two ways:

- **tafla-gen [string]**, the vector of strings, `StringList`: its
  `…Fields` counts the strings' UTF-8 with a `TableSizer` and encodes each
  string straight into the table with a `TableWriter`, and its getter
  returns a `StringVector`, whose `ToArray()` reads every string, each
  string's end once, and whose indexer reads the last from its two ends.
  It runs again as **A/A**, a copy whose loop is instantiated with a type
  of its own, as in the comparison.
- **tafla-gen [Name]**, a vector of tables of one string each, `NameList`,
  which is how a schema held a list of strings before the vector of strings:
  the codec creates the generated fields of each table in each call, as the
  comparison's tafla-gen codec creates the vector's items, reads every
  string in order through the view's enumerator, each table's end once,
  and the last string through its indexer.

Each list is **serialized** into new bytes of its length, **deserialized**
into an array of its strings, each a new `string`, and its **last string**
read. Both write the tables that `TableBuilder` writes, which `ListsTests`
checks, and before timing, every variant must read back every string, as
the comparison's do. The suite runs with the comparison's harness and
method, interleaved, the fastest of 30 rounds after 3 warm-up rounds and 4
tiering passes, and each codec's operation is marked `NoInlining`.

```sh
uptime
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- lists
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- lists --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each benchmark briefly, to check that it works, as CI does.
A full run takes about 2 minutes, an estimate from the method's rounds and
pauses, and the quick run 10 seconds.

### Results

One full run on 2026-12-11, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with .NET 10.0.15 and the workstation GC, through the machine's benchmark
lock, on the runtime of commit `e7e36534`. It took 89 seconds. Other
processes kept the 1-minute load average at 1.40 when it started and 1.71
when it ended, on the 10 cores. The median round was within 5% of the
fastest for 71 of the 81 variants' runs, with a median of 1.5%. Of the 10
others, 8 were reads of every string of the lists of 10,000, which allocate
up to 5.4 MB a call, at 5% to 13%, and 22% and 41% for the vector of
strings' 256 characters of ASCII, and 2 the reads of the last of 10,000
strings of 256 characters, at 5.1% and 5.4%. The A/A pair agreed within
1.7%.

Fastest round in µs per call, its ratio to the vector of strings', and the
bytes that each call allocates:

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A | Allocated by [string], [Name] |
| --- | ---: | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.116 | 0.141 (1.21×) | 0.115 (0.99×) | 232 B, 416 B |
| 10 × 16 chars of ASCII: deserialize | 0.141 | 0.189 (1.33×) | 0.141 (0.99×) | 664 B, 664 B |
| 10 × 16 chars of ASCII: read the last string | 0.0191 | 0.023 (1.21×) | 0.019 (1.00×) | 56 B, 56 B |
| 10 × 256 chars of ASCII: serialize | 0.331 | 0.369 (1.11×) | 0.333 (1.00×) | 2,632 B, 2,816 B |
| 10 × 256 chars of ASCII: deserialize | 0.335 | 0.397 (1.18×) | 0.334 (1.00×) | 5,464 B, 5,464 B |
| 10 × 256 chars of ASCII: read the last string | 0.0377 | 0.0427 (1.13×) | 0.0372 (0.99×) | 536 B, 536 B |
| 10 × 8 chars of 3 bytes: serialize | 0.235 | 0.232 (0.99×) | 0.235 (1.00×) | 312 B, 496 B |
| 10 × 8 chars of 3 bytes: deserialize | 0.264 | 0.314 (1.19×) | 0.264 (1.00×) | 504 B, 504 B |
| 10 × 8 chars of 3 bytes: read the last string | 0.0298 | 0.0344 (1.15×) | 0.03 (1.01×) | 40 B, 40 B |
| 100 × 16 chars of ASCII: serialize | 1.06 | 1.32 (1.25×) | 1.07 (1.01×) | 2,032 B, 3,656 B |
| 100 × 16 chars of ASCII: deserialize | 1.28 | 1.68 (1.31×) | 1.28 (1.00×) | 6,424 B, 6,424 B |
| 100 × 16 chars of ASCII: read the last string | 0.0191 | 0.0229 (1.20×) | 0.0191 (1.00×) | 56 B, 56 B |
| 100 × 256 chars of ASCII: serialize | 3.1 | 3.37 (1.09×) | 3.06 (0.99×) | 26,032 B, 27,656 B |
| 100 × 256 chars of ASCII: deserialize | 3.27 | 3.83 (1.17×) | 3.27 (1.00×) | 54,424 B, 54,424 B |
| 100 × 256 chars of ASCII: read the last string | 0.038 | 0.0425 (1.12×) | 0.0384 (1.01×) | 536 B, 536 B |
| 100 × 8 chars of 3 bytes: serialize | 1.82 | 2.14 (1.18×) | 1.82 (1.00×) | 2,832 B, 4,456 B |
| 100 × 8 chars of 3 bytes: deserialize | 2.52 | 2.83 (1.12×) | 2.51 (1.00×) | 4,824 B, 4,824 B |
| 100 × 8 chars of 3 bytes: read the last string | 0.03 | 0.0343 (1.14×) | 0.0299 (0.99×) | 40 B, 40 B |
| 10,000 × 16 chars of ASCII: serialize | 114 | 143 (1.26×) | 113 (1.00×) | 200,032 B, 360,056 B |
| 10,000 × 16 chars of ASCII: deserialize | 143 | 182 (1.28×) | 144 (1.01×) | 640,024 B, 640,024 B |
| 10,000 × 16 chars of ASCII: read the last string | 0.0188 | 0.0226 (1.20×) | 0.0189 (1.00×) | 56 B, 56 B |
| 10,000 × 256 chars of ASCII: serialize | 419 | 449 (1.07×) | 416 (0.99×) | 2,600,032 B, 2,760,056 B |
| 10,000 × 256 chars of ASCII: deserialize | 322 | 377 (1.17×) | 328 (1.02×) | 5,440,024 B, 5,440,024 B |
| 10,000 × 256 chars of ASCII: read the last string | 0.0382 | 0.042 (1.10×) | 0.0384 (1.00×) | 536 B, 536 B |
| 10,000 × 8 chars of 3 bytes: serialize | 182 | 217 (1.20×) | 182 (1.00×) | 280,032 B, 440,056 B |
| 10,000 × 8 chars of 3 bytes: deserialize | 260 | 297 (1.14×) | 258 (0.99×) | 480,024 B, 480,024 B |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.03 | 0.0342 (1.14×) | 0.0301 (1.00×) | 40 B, 40 B |

- The vector of strings is written in 0.80–0.93 times the time of the
  vector of tables for lists of ASCII, and in 0.84–1.01 times for strings
  of 3 bytes, allocating only the table, where the vector of tables
  allocates the fields of each table too.
- Every string is read in 0.75–0.86 times the time for ASCII, and in
  0.84–0.89 times for strings of 3 bytes. Both layouts decode each string
  as `GetString()` decodes a string, in one pass up to 1,024 bytes, so the
  difference is the layout's: the vector of tables reads each table's
  header and its field's offset besides the string's ends. It weighs most
  beside the 16 characters of ASCII, which decode fastest.
- The last string is found in 0.83–0.91 times the time.
- Against the run of 2026-11-28, which this section had before, every
  row's times are within 0.95–1.01 of that run's, and the ratios above
  moved by at most 0.05.
- Before PR 359 and the vector's decode in one pass, both layouts decoded
  each string in two passes, counting its characters first. Against that
  code, run on 2026-11-27, the code of 2026-11-28 read 256 characters of
  ASCII and 8 of 3 bytes in 0.68–0.80 of the time, and 16 of ASCII in
  0.93–1.00, which this run didn't repeat.

## Nested builders

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- builders`
times `TableBuilder` writing tables nested in tables, in the shapes that
every language's suite of nested builders writes, with the same values, as
the redesigns of the builder time them. `NestedShapes.cs` writes each shape
in two ways, each a row of its own:

- **from builders**: a `TableBuilder` for each table, nested in its parent
  with `SetTable(TableBuilder)`, or with `SetVector()` of the builders as
  `NestedTable`s, which copies each table, with every table in it, into
  its parent.
- **in place**: each nested table, or each item of a vector, recorded in
  place among its parent's bytes, with the overloads of `SetTable()` and
  `SetVector()` that take a `static` lambda, and the state that it needs,
  such as the tables left to nest, so that it allocates no closures.

The shapes:

- **chain of 10, 200 and 400 builders**: a table of a string of 100
  ASCII characters, then that many tables of the string and the table
  before them, the last of which is the root.
- **deep tree (depth 12, fanout 2)** and **wide tree (depth 4, fanout
  10)**: each node above the leaves holds its level, as a uint32, and a
  vector of as many nodes of the level below as the fanout, and each leaf
  a uint32 1, a float64 2 and a string of 20 characters: 4,096 and 10,000
  leaves.
- **vector of 100,000 builders of a uint32**: a table of a vector of
  100,000 tables of one uint32, the item's index.
- **vector of 5,000 builders of a string**: a table of a vector of 5,000
  tables of a uint32 1 and a string of 300 characters.
- **padded nesting of depth 1, 10, 100 and 400**: a table of one table,
  then that many tables plus one, each of a uint8 1 and the next, around a
  table of a float64 array of four 1.5 and 500 uint8 arrays of 200 bytes of
  7. The float64 array aligns the innermost table, and so every table
  around it, to 8 bytes, so each is padded where it's nested, and in place
  each table moves the tables in it by its padding once it's recorded.

The shapes of `TableShapes.cs` follow, those that later changes to
`TableBuilder` must hold. Each nests one table, or a vector of tables, in a
root of one field, but for the padded document, in the default layout but for
the last, and its rows are named after it, **from builders** and
**in place**:

- **table of 1,000 uint8 arrays of 63 B** and **of 255 B**: arrays of bytes
  of 9, one array shared, at the sizes where a builder could switch between
  copying a value and keeping it.
- **table of 100 int16 arrays of 1,000**: each element its index − 500.
- **table of 100 float64 arrays of 1,000**: a uint8, 1, then the arrays,
  each element its index + 0.5, so that the first is padded.
- **table of 2,000 strings of 63, 64, 255 and 256 B**: strings of ASCII.
- **padded document of 1,000 rows**: a root of a uint8 array of one byte
  and a document of a uint32, its count of rows, an int32 column, each
  row's index, and a float64 column, each row's index + 0.5, which the
  array before it leaves unaligned, so it's padded.
- **table of 16, 100 and 20,000 strings of 8 B**: many short strings.
- **vector of 5,000 tables of 32 B**: each item a uint32, its index, and a
  string of 16 bytes.
- **vector of 1,000 tables of 512 B**: each item a uint32, its index, and a
  float32 array of 124 elements, each its index + 0.25.
- **table of 20,000 uint32s**: each its index.
- **rejected vector of 2,000 tables of 1,000 B**: a root of uint16 offsets
  of a vector of tables of uint16 offsets, each of a uint8 array of 996
  bytes, which make it far too long. Each way checks that the
  builder throws its `BuildException` for a table too long for uint16
  offsets, for the root's field at 2,004,004 bytes, and nothing else, and
  writes no bytes. In place, the builder
  records every item, about 2 MB, before it rejects the vector.

Before timing, each row writes its shape once, and checks that its bytes
are those of the shape's builders, and that they read back as the shape:
the string of every table of a chain, the level and count of every node of
a tree and the values of every leaf, the count of a vector and every item's
values, and the uint8 of every level of the padded nesting, and its
innermost table, at a multiple of 8 bytes, with every value of its arrays.
Of the shapes of `TableShapes.cs`, it reads every field's value, a float64
array's elements at a multiple of 8 bytes, and the padded document at a
multiple of 8 bytes. `dotnet test` runs the same checks, and
`BuildersTests` checks that the rows are the other languages', and the
bytes that each shape takes. The
suite runs with the comparison's harness and method, the fastest of 30
rounds after 3 warm-up rounds and 4 tiering passes, each row with its
**A/A** copy, and each way of writing a shape is marked `NoInlining`. The
two rows of a shape are timed together: every round runs both ways and
their A/A copies, in alternating order, so that load slows them alike.
Each stays a row of its own in the report, with its A/A copy's ratio to
it.

The long rows, those of the vector of 100,000 tables of a uint32, run only
with `--long`.

```sh
uptime
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- builders
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- builders --long
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- builders --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each row briefly, to check that it works, as CI does.
