# Benchmarks

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks` compares
tafla's C# runtime, `Tafla`, with other .NET libraries that encode small
tables and numeric columns. It runs the workloads of the TypeScript
comparison in `typescript/benchmarks/`, with the same values, so that the
languages' numbers compare. `Tafla.Benchmarks` and its tests,
`Tafla.Benchmarks.Tests`, are projects of their own, which reference the
runtime, so that the runtime depends on none of their packages. Run the
commands below from `csharp/`, and those of `yarn bench:report` from
`typescript/`. `-- strings` runs the suite of strings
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

Three more benchmarks, the **nested writes**, come last, and time only
tafla's ways of writing the nested tables of the documents and the vector,
each into new bytes, as every language's comparison times them, in groups of
the same names:

- **nested writes: document of 100 rows** and **of 100,000 rows**: the
  document, whose columns are one nested table, which times the cost of
  nesting one table, and of copying its columns.
- **nested writes: vector of 100 nested tables**: the vector, whose 100
  items each nest a pair, 201 tables with the root, which times what each
  nested table costs.

Their variants:

- **in place**: the comparison's own tafla writer, `TaflaCodec`'s, which
  records each nested table in place, by a lambda that captures what it
  sets. The others are compared with it, and its A/A copy is the group's.
- **separate builders**: a new `TableBuilder` of each nested table in each
  call, of the columns, or of every item and its pair, nested with
  `SetTable(TableBuilder)`, and the items with `SetVector()` of a new array
  of them as `NestedTable`s, each of which copies the table into its parent.
- **in place with state**, of the vector alone: each item and its pair
  recorded in place by the overloads of `SetVector()` and `SetTable()` that
  pass the lambda its state, the items and the item, so that `static`
  lambdas allocate no closures.

Every variant must write the bytes of **in place**, which must read back as
the workload, before timing. The reporter gives the groups a table of their
own, whose first variant is **in place**, with the column of **in place
with state** empty for the documents. `--run '^nested writes'` runs them
alone. The results below predate them.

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
  `StringScratch`, which gives their lengths, and copies into the table. It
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
as the other comparisons do: every round runs each variant once, in an order
that rotates, so that each variant takes each position, and follows each
other variant, equally often, as benk orders the TypeScript suite's. Load
from other processes then slows every variant alike, and only for some
rounds, and so does what a variant leaves to the next. A round of a variant
repeats its call for about 20 ms, counted from its first calls and then again
from its fastest of 3 warm-up rounds, and a benchmark runs whole rotations of
at least 30 rounds.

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
  `0xff`, the bytes that it writes into new ones. Each of the nested writes
  must write the bytes of its group's **in place**. `dotnet test` runs
  `Tafla.Benchmarks.Tests`, which checks every codec on every workload, every
  benchmark's variants, and the workloads' values.

The command prints each benchmark's fastest rounds as it goes, and with
`--json <path>` writes every round to a file. The reporter that every
language's suites share, in `typescript/benchmarks/report/`, compares the
rounds with benk. It reports median times and paired per-round ratios by
default and the ratio of fastest rounds with `--lead fastest`. It gives the
range of each ratio across processes. The JSON includes tiering passes,
the GC mode and module IDs for the benchmark and runtime assemblies. A
process has one placement of the code and the heap, which all of its rounds
share, so the rounds of one process, and its A/A copy, can't show how a
ratio varies between processes: on 2026-12-13, in four processes, a ratio of
the comparison moved by a median of 1.6% between them, and by up to 73%,
protobuf's read of the document of 100,000 rows, as the results describe.
[Reporting](../../typescript/benchmarks/README.md#reporting) describes the
reporter.

The published results below used the previous alternating harness and
its fastest rounds.
In four processes, the rotating order agreed with the alternating order but
for two benchmarks of the document of 100,000 rows, tafla's write and
tafla-gen's read, which took 4% to 11% longer in alternating order in every
process.

## Running

Run the comparison through the reporter, from `typescript/`, which runs it in
5 processes, one after another, and prints the tables:

```sh
uptime
dotnet build -c Release ../csharp/benchmarks/Tafla.Benchmarks
yarn bench:report -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll
dotnet run -c Release --project ../csharp/benchmarks/Tafla.Benchmarks -- encoding
```

A process takes about 2 minutes 20 seconds, and the reporter's 5 about 12
minutes. `--processes` sets the processes, and `--out` the directory that
keeps their runs, which `yarn bench:report` reports again from the files:

```sh
yarn bench:report --processes 3 --out runs -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll --run 'document of 100,000 rows'
yarn bench:report runs/*.json
```

`--run` takes a regular expression of the benchmarks to run, `--rounds`,
`--warmup`, `--sample` (in milliseconds) and `--tiering` change the method,
and `--quick` runs every benchmark briefly, to check that it works, as CI
does, from `csharp/`:

```sh
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- --quick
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

Three full runs on 2026-12-16, one after the other, through the machine's
benchmark lock, on an Apple M2 Pro with 32 GB in macOS 27.0.1, with .NET
10.0.16 (SDK 10.0.405), in Release, on the runtime of commit `f3f5dace`.
Each took 110 to 112 seconds. Other processes kept the 1-minute load
average between 1.58 and 2.54, on the 10 cores. The tables give each
variant's median of the three runs' fastest rounds. Every run's median
round was within 5% of its fastest for 110 to 112 of the 121 variants. The
three runs' fastest rounds were within 5% of each other for 109 of the 121
variants, and within 10% for 113; the reads that copy the document of
100,000 rows into new arrays varied most, as below. The medians of the A/A
pairs, which show the harness's noise but not that of compiling the code
again, agreed within 1.8% in 21 of the 22 benchmarks. In the 22nd, the
write of the document of 100,000 rows, `TableBuilder`'s copy took 1.02 to
1.08 times its time in the three runs, 1.043 times by the medians, though
both loops call the same compiled method, as it took 1.05 to 1.12 times in
the runs of 2026-12-11, so that row's times are known no closer than that;
why wasn't investigated. Every call allocated the same bytes in every run.

Median of the fastest rounds in µs per call, and its ratio to the row's
first variant's: tafla's, but for the write into reused bytes, which only
tafla-gen times, tafla-gen's:

| Benchmark                                             | tafla   | A/A              | tafla-gen        | FlatBuffers     | protobuf        | MessagePack     | MemoryPack       | BinaryPrimitives |
| ----------------------------------------------------- | ------: | ---------------: | ---------------: | --------------: | --------------: | --------------: | ---------------: | ---------------: |
| record: serialize                                     |  0.0374 |  0.0375 (1.002×) |  0.0178 (0.476×) |  0.133 (3.558×) | 0.0495 (1.322×) | 0.0239 (0.637×) |  0.0283 (0.755×) |                  |
| record: deserialize                                   |  0.0237 |  0.0236 (0.994×) |  0.0245 (1.035×) | 0.0956 (4.035×) | 0.0565 (2.385×) | 0.0390 (1.645×) |  0.0270 (1.141×) |                  |
| document of 100 rows: serialize                       |   0.297 |   0.300 (1.011×) |   0.114 (0.384×) |  0.496 (1.670×) |  1.966 (6.616×) |  0.212 (0.712×) |   0.109 (0.366×) |                  |
| document of 100 rows: deserialize                     |   0.111 |   0.111 (1.000×) |   0.111 (1.002×) |  0.316 (2.845×) |  1.106 (9.947×) |  0.278 (2.501×) |   0.106 (0.954×) |                  |
| document of 100 rows: sum a column per element        |  0.0571 |  0.0572 (1.000×) |  0.0574 (1.005×) |  0.544 (9.514×) |  1.101 (19.26×) |  0.355 (6.213×) |   0.181 (3.164×) |                  |
| document of 100,000 rows: serialize                   |   191.9 |   200.1 (1.043×) |   82.51 (0.430×) |  273.4 (1.425×) | 1781.3 (9.284×) |  191.2 (0.997×) |   95.95 (0.500×) |                  |
| document of 100,000 rows: deserialize                 |   76.78 |   75.99 (0.990×) |   75.77 (0.987×) |  73.54 (0.958×) |  990.1 (12.90×) |  231.1 (3.010×) |   74.88 (0.975×) |                  |
| document of 100,000 rows: sum a column per element    |   85.90 |   86.01 (1.001×) |   86.17 (1.003×) |  402.4 (4.685×) | 1010.8 (11.77×) |  345.4 (4.021×) |   164.5 (1.915×) |                  |
| document of 100,000 rows: serialize into reused bytes |         |   16.00 (0.982×) |            16.29 |                 |                 |                 |                  |                  |
| vector of 100 nested tables: serialize                |   3.088 |   3.077 (0.996×) |   0.375 (0.121×) |  6.091 (1.972×) |  3.446 (1.116×) |  0.578 (0.187×) | 0.0893 (0.0289×) |                  |
| vector of 100 nested tables: deserialize              |   0.496 |   0.494 (0.996×) |   0.524 (1.057×) |  7.033 (14.18×) |  3.905 (7.875×) |  1.497 (3.018×) |  0.0735 (0.148×) |                  |
| array of 100 structs: serialize                       |   0.278 |   0.280 (1.006×) |   0.224 (0.806×) |  0.696 (2.499×) |  2.681 (9.627×) |  0.528 (1.896×) |  0.0900 (0.323×) |                  |
| array of 100 structs: deserialize                     |   0.122 |   0.123 (1.004×) |   0.136 (1.109×) |  1.102 (8.995×) |  2.955 (24.12×) |  1.019 (8.319×) |  0.0734 (0.599×) |                  |
| fixed-size record: serialize                          | 0.00506 | 0.00508 (1.004×) | 0.00507 (1.002×) |  0.100 (19.85×) | 0.0280 (5.536×) | 0.0143 (2.824×) | 0.00479 (0.947×) | 0.00504 (0.996×) |
| fixed-size record: deserialize                        | 0.00182 | 0.00183 (1.005×) | 0.00168 (0.923×) | 0.0500 (27.48×) | 0.0360 (19.80×) | 0.0177 (9.703×) | 0.00139 (0.764×) | 0.00190 (1.044×) |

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

- tafla reads a document in 111 ns at 100 rows and in 76.8 µs at 100,000,
  and tafla-gen in 111 ns and 75.8 µs, most of it the copy of its columns
  into new arrays, as MemoryPack's reads, in 106 ns and 74.9 µs, and
  FlatBuffers', in 316 ns and 73.5 µs, copy them. protobuf and MessagePack
  decode each element, in 0.99 and 0.23 ms. Summing the column in place,
  without a copy, takes tafla and tafla-gen 57 ns and 85.9 µs, 0.86 ns an
  element, the time of the additions that depend on each other, as in Go.
  FlatBuffers' accessor of each element takes 402 µs, and the others read
  the whole document first.
- The large document's copying reads varied from run to run more than any
  other row, for every codec that copies the columns alike: tafla's from 37
  to 77 µs in these three runs, MemoryPack's from 28 to 75 µs and
  FlatBuffers' from 36 to 75 µs, each at about 75 µs in the first two runs
  and fastest in the third, so that the medians are the slower times. In
  the three runs of 2026-12-11, tafla's took from 41 to 71 µs, and in the
  19 runs of 2026-11-18, on every version of the runtime of that day, from
  41 to 91 µs, MemoryPack's from 31 to 92 µs and FlatBuffers' from 42 to
  99 µs, which no change to their code explains. How the garbage collector
  reuses, or maps from the system, the 1.2 MB that each call allocates is
  the likely cause, which wasn't measured. The medians of three such runs
  don't rank these codecs. MemoryPack's sum of the large document's column,
  which reads the whole document first, varied from 120 to 169 µs too.
- tafla reads the record in 23.7 ns and tafla-gen in 24.5 ns, against
  MemoryPack's 27.0 ns, MessagePack's 39.0 ns, protobuf's 56.5 ns and
  FlatBuffers' 95.6 ns, which verifies the message first. tafla-gen writes
  it in 17.8 ns, laying out its fields itself, into bytes of its 88,
  against MessagePack's 23.9 ns, MemoryPack's 28.3 ns and `TableBuilder`'s
  37.4 ns and 264 bytes, a builder and the table.
- tafla-gen writes the document of 100,000 rows in 82.5 µs, with the
  table's 1.2 MB, and in 16.3 µs into reused bytes, which allocates
  nothing, so the allocation of the 1.2 MB takes most of its write into new
  bytes. `TableBuilder` writes it in 192 µs, and its A/A copy in 200 µs,
  allocating 4.0 MB. MemoryPack writes it in 96.0 µs, MessagePack in
  191 µs, FlatBuffers in 273 µs and protobuf in 1.78 ms.
- The vector of 100 nested tables is the shape that `TableBuilder` handles
  worst, as in the other languages: 3.09 µs and 19.3 KB. tafla-gen writes it
  in 0.38 µs, with the table and the array of the items' generated fields
  that the codec creates, against MessagePack's 0.58 µs, protobuf's 3.45 µs
  and FlatBuffers' 6.09 µs. MemoryPack writes it in 89 ns, and reads it in
  74 ns: one copy of 1,200 bytes, since it writes the items as an array of
  their three floats. tafla reads it in 0.50 µs, tafla-gen in 0.52 µs,
  MessagePack in 1.50 µs, protobuf in 3.91 µs and FlatBuffers in 7.03 µs.
- tafla writes the 100 structs in 278 ns, and tafla-gen in 224 ns, which
  writes them straight into the table, from the array of the generated
  struct that the codec creates, and they read them in 122 and 136 ns.
  MemoryPack writes and reads them in 90 and 73 ns, and MessagePack,
  FlatBuffers and protobuf take 0.53 to 3.0 µs.
- tafla, tafla-gen and `BinaryPrimitives` write the fixed-size record in
  5.0 to 5.1 ns, and MemoryPack in 4.8 ns, each allocating its 12 bytes, 40
  with the array's header. MemoryPack reads it in 1.39 ns, a struct read
  whole from the bytes, tafla-gen's struct in 1.68 ns, tafla's getters,
  which check each read's range, in 1.82 ns, and `BinaryPrimitives` in
  1.90 ns.
- Against the figures that this section had before, of three runs on
  2026-12-11 on commit `3aa628c6` with .NET 10.0.15, tafla-gen writes the
  record in 0.88 times the time and the document of 100 rows in 0.90,
  since PR 550 encodes a message's strings once, into the thread's
  `StringScratch`. tafla's and tafla-gen's other rows moved by at most
  3.7%, but for the document of 100,000 rows. Its copying reads are the
  rows that vary from run to run, as above, and MemoryPack's and
  MessagePack's reads and sums of it took 1.10 to 1.31 times the time. Its
  writes took `TableBuilder` 1.07 times the time and tafla-gen 1.06, as
  they took MessagePack 1.07 and MemoryPack 1.04, whose code didn't
  change. Twelve processes, run alternately on the code of `3aa628c6` and
  of `f3f5dace` with .NET 10.0.16, each timing that row alone, put the new
  code's median at 0.99 times the old's for `TableBuilder` and 1.02 for
  tafla-gen, and every codec's within 0.96 to 1.02, so the code didn't
  slow it. Which of the runtime's update and the machine's state did
  wasn't measured. The libraries' versions, the bytes written and the
  allocations are those of 2026-12-11.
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
| record: read the scalars                          | 0.00317 | 0.00318 (1.003×) | 0.00647 (2.041×) |
| document of 100 rows: sum a column per getter     |  0.0716 |  0.0720 (1.006×) |                  |
| document of 100,000 rows: sum a column per getter |   86.44 |   86.71 (1.003×) |                  |
| vector of 100 nested tables: read the last item   |  0.0139 |  0.0140 (1.004×) |  0.0104 (0.749×) |
| vector of 100 nested tables: sum every item       |   0.425 |   0.427 (1.004×) |   0.460 (1.082×) |
| array of 100 structs: read the last item          | 0.00289 | 0.00290 (1.003×) | 0.00521 (1.803×) |
| array of 100 structs: sum every item              |  0.0769 |  0.0762 (0.992×) |  0.0777 (1.010×) |

- `TableReader`'s getters read the record's three scalars in 3.2 ns, and a
  column's elements in 0.72 ns an element at 100 rows and 0.86 ns at
  100,000, as fast as from the column's span at 100,000 rows, 0.86 ns, and
  against 0.57 ns at 100.
- tafla-gen's reader takes 6.5 ns for the record's scalars, twice as long
  as the getters by hand, which read the same fields, and its view of the
  array of structs 5.2 ns for the last struct, against 2.9 ns, where its
  indexer checks the index and the generated struct's constructor the
  struct's length, besides the reader's checks. Why the record's read takes
  twice as long wasn't investigated.
- The vector's last item takes 13.9 ns by hand and 10.4 ns through
  tafla-gen's view, and every item 0.43 and 0.46 µs, 4.3 and 4.6 ns an item.
  Every struct of the array takes 77 ns by hand and 78 ns through
  tafla-gen's view; by hand it took 76, 77 and 77 ns in the three runs.
- These rows are within 1% of the figures of 2026-12-11. In this suite's
  runs of 2026-11-18, which these didn't repeat, PR 263's span
  `TableReader` took 0.30 to 0.72 times the time of the
  `ReadOnlyMemory<byte>` reader before it on these rows.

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
dotnet build -c Release ../csharp/benchmarks/Tafla.Benchmarks
yarn bench:report -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll strings
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- strings --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each benchmark briefly, to check that it works, as CI does.
A process takes about 6 minutes, and the reporter's 5 half an hour.

### Results

One full run on 2026-12-16, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with .NET 10.0.16 and the workstation GC, through the machine's benchmark
lock, on the runtime of commit `f3f5dace`. It took 352 seconds. Other
processes kept the 1-minute load average at 1.58 when it started and 1.91
when it ended, on the 10 cores. The median round was within 5% of the
fastest for 398 of the 406 variants' runs, with a median of 1.6%; the 8
others, at up to 8.8%, were MessagePack's and MemoryPack's writes and
MessagePack's read of 8 characters with one of 2 bytes. The A/A pair agreed
within 1.2%. A second full run, right after it, at a load of 1.91 and 3.06,
isn't in the tables: its fastest rounds were within 2% of this run's for
394 of the 406 variants, and within 5.0% for all of them.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark                                   | tafla | A/A            | tafla-gen      | FlatBuffers    | protobuf       | MessagePack     | MemoryPack      |
| ------------------------------------------- | ----: | -------------: | -------------: | -------------: | -------------: | --------------: | --------------: |
| 16 × empty: serialize                       | 0.108 | 0.109 (1.004×) | 0.119 (1.098×) | 0.373 (3.450×) | 0.269 (2.488×) | 0.0681 (0.630×) |  0.115 (1.062×) |
| 16 × empty: deserialize                     | 0.120 | 0.119 (0.997×) | 0.117 (0.981×) | 0.376 (3.145×) | 0.178 (1.492×) |  0.127 (1.064×) | 0.0664 (0.555×) |
| 16 × 8 chars of ASCII: serialize            | 0.159 | 0.160 (1.006×) | 0.140 (0.883×) | 0.409 (2.576×) | 0.292 (1.838×) |  0.118 (0.746×) |  0.210 (1.322×) |
| 16 × 8 chars of ASCII: deserialize          | 0.249 | 0.249 (0.999×) | 0.244 (0.977×) | 0.592 (2.373×) | 0.372 (1.490×) |  0.233 (0.935×) |  0.222 (0.889×) |
| 16 × 8 chars, one of 2 bytes: serialize     | 0.294 | 0.295 (1.004×) | 0.220 (0.748×) | 0.534 (1.818×) | 0.441 (1.502×) |  0.200 (0.682×) |  0.297 (1.010×) |
| 16 × 8 chars, one of 2 bytes: deserialize   | 0.324 | 0.326 (1.006×) | 0.319 (0.982×) | 0.744 (2.294×) | 0.521 (1.606×) |  0.398 (1.228×) |  0.308 (0.949×) |
| 16 × 16 chars of ASCII: serialize           | 0.208 | 0.210 (1.010×) | 0.155 (0.746×) | 0.435 (2.091×) | 0.341 (1.640×) |  0.143 (0.686×) |  0.229 (1.099×) |
| 16 × 16 chars of ASCII: deserialize         | 0.254 | 0.253 (0.997×) | 0.249 (0.980×) | 0.696 (2.737×) | 0.452 (1.779×) |  0.320 (1.259×) |  0.284 (1.117×) |
| 16 × 16 chars, two of 2 bytes: serialize    | 0.376 | 0.374 (0.994×) | 0.317 (0.843×) | 0.669 (1.778×) | 0.580 (1.542×) |  0.298 (0.792×) |  0.384 (1.022×) |
| 16 × 16 chars, two of 2 bytes: deserialize  | 0.444 | 0.444 (1.000×) | 0.439 (0.988×) | 0.949 (2.137×) | 0.749 (1.687×) |  0.614 (1.383×) |  0.437 (0.983×) |
| 16 × 15 chars, one of 4 bytes: serialize    | 0.297 | 0.299 (1.006×) | 0.225 (0.756×) | 0.658 (2.213×) | 0.570 (1.915×) |  0.213 (0.715×) |  0.296 (0.996×) |
| 16 × 15 chars, one of 4 bytes: deserialize  | 0.385 | 0.386 (1.004×) | 0.389 (1.013×) | 0.828 (2.153×) | 0.610 (1.585×) |  0.490 (1.274×) |  0.363 (0.944×) |
| 16 × 8 chars of 3 bytes: serialize          | 0.329 | 0.329 (1.001×) | 0.263 (0.801×) | 0.589 (1.792×) | 0.432 (1.313×) |  0.252 (0.767×) |  0.335 (1.019×) |
| 16 × 8 chars of 3 bytes: deserialize        | 0.446 | 0.446 (0.999×) | 0.445 (0.998×) | 0.962 (2.157×) | 0.725 (1.625×) |  0.590 (1.323×) |  0.407 (0.913×) |
| 16 × 10 chars of 3 bytes: serialize         | 0.422 | 0.419 (0.992×) | 0.294 (0.697×) | 0.622 (1.473×) | 0.500 (1.186×) |  0.277 (0.657×) |  0.368 (0.873×) |
| 16 × 10 chars of 3 bytes: deserialize       | 0.490 | 0.491 (1.001×) | 0.486 (0.991×) | 1.003 (2.046×) | 0.769 (1.568×) |  0.636 (1.298×) |  0.440 (0.897×) |
| 16 × 31 chars, last of 2 bytes: serialize   | 0.326 | 0.325 (0.995×) | 0.227 (0.694×) | 0.538 (1.649×) | 0.404 (1.239×) |  0.360 (1.104×) |  0.292 (0.895×) |
| 16 × 31 chars, last of 2 bytes: deserialize | 0.360 | 0.358 (0.994×) | 0.359 (0.997×) | 0.853 (2.371×) | 0.607 (1.686×) |  0.489 (1.360×) |  0.355 (0.986×) |
| 16 × 32 chars of ASCII: serialize           | 0.279 | 0.279 (0.999×) | 0.189 (0.676×) | 0.469 (1.680×) | 0.388 (1.388×) |  0.192 (0.686×) |  0.250 (0.893×) |
| 16 × 32 chars of ASCII: deserialize         | 0.286 | 0.285 (0.998×) | 0.282 (0.987×) | 0.761 (2.661×) | 0.507 (1.773×) |  0.374 (1.308×) |  0.310 (1.083×) |
| 16 × 11 chars of 3 bytes: serialize         | 0.445 | 0.442 (0.993×) | 0.314 (0.706×) | 0.655 (1.472×) | 0.520 (1.169×) |  0.464 (1.043×) |  0.390 (0.876×) |
| 16 × 11 chars of 3 bytes: deserialize       | 0.506 | 0.504 (0.996×) | 0.490 (0.968×) | 1.054 (2.082×) | 0.823 (1.626×) |  0.708 (1.398×) |  0.435 (0.859×) |
| 16 × 33 chars of ASCII: serialize           | 0.295 | 0.296 (1.002×) | 0.195 (0.661×) | 0.475 (1.609×) | 0.378 (1.282×) |  0.190 (0.645×) |  0.254 (0.860×) |
| 16 × 33 chars of ASCII: deserialize         | 0.300 | 0.299 (0.996×) | 0.295 (0.981×) | 0.761 (2.533×) | 0.500 (1.663×) |  0.394 (1.311×) |  0.316 (1.052×) |
| 16 × 33 chars, last of 2 bytes: serialize   | 0.313 | 0.314 (1.002×) | 0.214 (0.684×) | 0.561 (1.791×) | 0.449 (1.433×) |  0.217 (0.692×) |  0.280 (0.892×) |
| 16 × 33 chars, last of 2 bytes: deserialize | 0.341 | 0.342 (1.002×) | 0.339 (0.993×) | 0.860 (2.519×) | 0.604 (1.769×) |  0.481 (1.409×) |  0.362 (1.061×) |
| 16 × 42 chars of ASCII: serialize           | 0.300 | 0.303 (1.009×) | 0.208 (0.692×) | 0.477 (1.588×) | 0.405 (1.348×) |  0.214 (0.712×) |  0.264 (0.879×) |
| 16 × 42 chars of ASCII: deserialize         | 0.337 | 0.333 (0.990×) | 0.333 (0.988×) | 0.696 (2.068×) | 0.479 (1.422×) |  0.357 (1.061×) |  0.279 (0.829×) |
| 16 × 43 chars of ASCII: serialize           | 0.309 | 0.310 (1.004×) | 0.210 (0.681×) | 0.472 (1.531×) | 0.451 (1.461×) |  0.212 (0.686×) |  0.271 (0.877×) |
| 16 × 43 chars of ASCII: deserialize         | 0.337 | 0.337 (1.000×) | 0.334 (0.992×) | 0.693 (2.058×) | 0.484 (1.437×) |  0.381 (1.133×) |  0.283 (0.841×) |
| 16 × 64 chars of ASCII: serialize           | 0.412 | 0.413 (1.004×) | 0.230 (0.560×) | 0.625 (1.519×) | 0.528 (1.283×) |  0.271 (0.660×) |  0.289 (0.703×) |
| 16 × 64 chars of ASCII: deserialize         | 0.363 | 0.359 (0.989×) | 0.364 (1.002×) | 0.807 (2.224×) | 0.581 (1.600×) |  0.442 (1.219×) |  0.355 (0.978×) |
| 16 × 32 chars of 3 bytes: serialize         | 0.841 | 0.851 (1.012×) | 0.649 (0.771×) | 1.178 (1.400×) | 0.906 (1.076×) |  0.644 (0.766×) |  0.694 (0.824×) |
| 16 × 32 chars of 3 bytes: deserialize       | 0.957 | 0.951 (0.994×) | 0.941 (0.983×) | 1.679 (1.754×) | 1.450 (1.515×) |  1.361 (1.423×) |  0.859 (0.898×) |
| 16 × 42 chars of 3 bytes: serialize         | 1.178 | 1.182 (1.003×) | 0.843 (0.716×) | 1.538 (1.305×) | 1.120 (0.950×) |  0.814 (0.691×) |  0.849 (0.721×) |
| 16 × 42 chars of 3 bytes: deserialize       | 1.323 | 1.317 (0.995×) | 1.299 (0.982×) | 2.114 (1.598×) | 1.877 (1.419×) |  1.795 (1.357×) |  1.192 (0.901×) |
| 16 × 128 chars of ASCII: serialize          | 0.591 | 0.594 (1.006×) | 0.314 (0.531×) | 0.895 (1.515×) | 0.859 (1.455×) |  0.351 (0.595×) |  0.381 (0.645×) |
| 16 × 128 chars of ASCII: deserialize        | 0.581 | 0.580 (1.000×) | 0.585 (1.007×) | 0.934 (1.609×) | 0.702 (1.210×) |  0.557 (0.959×) |  0.448 (0.771×) |
| 16 × 43 chars of 3 bytes: serialize         | 1.202 | 1.200 (0.999×) | 0.857 (0.713×) | 1.557 (1.296×) | 1.491 (1.241×) |  0.825 (0.687×) |  0.868 (0.722×) |
| 16 × 43 chars of 3 bytes: deserialize       | 1.308 | 1.312 (1.003×) | 1.279 (0.978×) | 2.103 (1.607×) | 1.860 (1.421×) |  1.715 (1.310×) |  1.171 (0.895×) |
| 16 × 129 chars of ASCII: serialize          | 0.611 | 0.611 (1.000×) | 0.324 (0.530×) | 0.891 (1.458×) | 0.864 (1.415×) |  0.354 (0.579×) |  0.397 (0.650×) |
| 16 × 129 chars of ASCII: deserialize        | 0.425 | 0.421 (0.992×) | 0.423 (0.995×) | 0.937 (2.206×) | 0.720 (1.695×) |  0.567 (1.334×) |  0.452 (1.065×) |
| 16 × 85 chars of 3 bytes: serialize         | 1.983 | 1.969 (0.993×) | 1.531 (0.772×) | 2.780 (1.402×) | 2.606 (1.315×) |  1.545 (0.779×) |  1.592 (0.803×) |
| 16 × 85 chars of 3 bytes: deserialize       | 2.155 | 2.151 (0.998×) | 2.119 (0.984×) | 3.371 (1.564×) | 3.111 (1.444×) |  2.988 (1.387×) |  2.042 (0.948×) |
| 16 × 256 chars of ASCII: serialize          | 0.875 | 0.873 (0.997×) | 0.482 (0.551×) | 1.425 (1.628×) | 1.561 (1.783×) |  0.488 (0.557×) |  0.505 (0.576×) |
| 16 × 256 chars of ASCII: deserialize        | 0.638 | 0.637 (0.998×) | 0.601 (0.942×) | 1.184 (1.856×) | 0.950 (1.489×) |  0.816 (1.278×) |  0.639 (1.001×) |
| 16 × 86 chars of 3 bytes: serialize         | 2.009 | 2.008 (1.000×) | 1.549 (0.771×) | 2.822 (1.405×) | 2.647 (1.318×) |  1.697 (0.845×) |  1.613 (0.803×) |
| 16 × 86 chars of 3 bytes: deserialize       | 2.215 | 2.229 (1.006×) | 2.180 (0.984×) | 3.479 (1.570×) | 3.216 (1.452×) |  3.101 (1.400×) |  2.097 (0.946×) |
| 16 × 256 chars of 3 bytes: serialize        | 5.000 | 5.031 (1.006×) | 4.032 (0.806×) | 6.683 (1.337×) | 6.529 (1.306×) |  3.894 (0.779×) |  4.028 (0.806×) |
| 16 × 256 chars of 3 bytes: deserialize      | 5.763 | 5.746 (0.997×) | 5.744 (0.997×) | 8.639 (1.499×) | 8.072 (1.401×) |  7.954 (1.380×) |  5.301 (0.920×) |
| 16 × 341 chars of 3 bytes: serialize        | 6.489 | 6.461 (0.996×) | 5.193 (0.800×) | 9.002 (1.387×) | 8.570 (1.321×) |  5.044 (0.777×) |  5.237 (0.807×) |
| 16 × 341 chars of 3 bytes: deserialize      | 7.479 | 7.494 (1.002×) | 7.457 (0.997×) | 11.28 (1.508×) | 10.67 (1.427×) |  10.51 (1.405×) |  6.942 (0.928×) |
| 16 × 1,024 chars of ASCII: serialize        | 2.548 | 2.524 (0.991×) | 1.372 (0.539×) | 3.994 (1.568×) | 7.241 (2.842×) |  1.213 (0.476×) |  1.234 (0.484×) |
| 16 × 1,024 chars of ASCII: deserialize      | 1.806 | 1.800 (0.997×) | 1.820 (1.008×) | 2.656 (1.471×) | 2.443 (1.353×) |  2.262 (1.253×) |  1.776 (0.983×) |
| 16 × 1,025 chars of ASCII: serialize        | 2.555 | 2.535 (0.992×) | 1.385 (0.542×) | 3.992 (1.562×) | 7.301 (2.857×) |  1.187 (0.464×) |  1.267 (0.496×) |
| 16 × 1,025 chars of ASCII: deserialize      | 1.782 | 1.763 (0.989×) | 1.794 (1.007×) | 2.679 (1.503×) | 2.458 (1.379×) |  2.272 (1.275×) |  1.782 (1.000×) |
| 16 × 342 chars of 3 bytes: serialize        | 6.539 | 6.552 (1.002×) | 5.313 (0.813×) | 9.133 (1.397×) | 8.557 (1.309×) |  5.042 (0.771×) |  5.302 (0.811×) |
| 16 × 342 chars of 3 bytes: deserialize      | 7.688 | 7.685 (1.000×) | 7.714 (1.003×) | 11.31 (1.471×) | 10.81 (1.406×) |  10.59 (1.377×) |  6.996 (0.910×) |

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
  shapes, and MemoryPack on 23.** MessagePack writes those 27 in 0.46–0.84
  of tafla's time, and takes 1.04× and 1.10× for 11 characters of 3 bytes
  and 31 with the last of 2 bytes, where it moves the bytes that it
  encoded. MemoryPack takes 1.01–1.32 times tafla's time for the 6 shapes
  of up to 24 bytes a string but 15 characters with one of 4 bytes, and
  0.48–1.00 of it for the others. protobuf writes one shape faster, 42
  characters of 3 bytes, at 0.95×, and FlatBuffers none. tafla takes
  1.12–2.15 times the fastest library's time: 2.10× and 2.15× MessagePack's
  for 1,024 and 1,025 characters of ASCII, 1.80× for 256, 1.68× and 1.73×
  for 128 and 129, and 1.59× for 16 empty strings. `TableBuilder` allocates
  2.9–4.9 times the table's bytes, 50,736 bytes for a table of 16,512, as
  it doubles its bytes and copies the table into bytes of its length, where
  the libraries allocate about the message.
- **tafla-gen writes 28 shapes faster than `TableBuilder`, and is the
  fastest codec on 12.** It writes them in 0.53–0.88 of `TableBuilder`'s
  time, ASCII of 64 characters and more in 0.53–0.56, and takes 1.10× for
  16 empty strings, 119 ns to `TableBuilder`'s 108 and MessagePack's 68.
  It writes 12 shapes faster than both MessagePack and MemoryPack, in
  0.78–0.99 of the faster one's time: ASCII of 32 to 256 characters but 33,
  31 and 33 characters with the last of 2 bytes, 11 characters of 3 bytes,
  and 85 and 86. It takes 1.01–1.18 times the faster one's time for 16 of
  the others, most for 8, 1,024 and 1,025 characters of ASCII, at 1.18×,
  1.13× and 1.17×, and 1.74× for 16 empty strings. It allocates the table
  and 24 bytes, as the libraries allocate about the message. It encodes
  the message's strings once, into the thread's `StringScratch`, and
  copies them into the table, where it counted each string's UTF-8 before
  encoding it until PR 550.
- **Deserializing, tafla and tafla-gen take the same time**, within 0.94–1.01,
  and read faster than FlatBuffers, at 1.47–3.15 times their time, and
  protobuf, at 1.21–1.78 times, and than MessagePack on all but 2 shapes,
  8 and 128 characters of ASCII, where MessagePack takes 0.94–0.96 of
  their time. MemoryPack reads faster than tafla on 23 of the 29 shapes,
  in 0.56–1.00 of its time, most where `GetString()` does the most work
  beside the bytes:
  - 16 empty strings, 120 ns to MemoryPack's 66, 1.80×, the fixed cost of
    reading a string, with the same allocation, of the array alone.
  - 128 characters of ASCII, 1.30×, 0.581 µs to MemoryPack's 0.448, where
    tafla reads 129 characters, as Latin-1, in 0.425 µs, faster than
    MemoryPack: its decode on the stack takes 1.37 times as long as the
    one of Latin-1 a byte later.
  - 42 and 43 characters of ASCII, 1.21× and 1.19×.
  - The other shapes, at most 1.16×.
- **Reading a string of more than 1,024 bytes costs no more than one of
  1,024.** tafla reads 342 characters of 3 bytes, of 1,026 bytes, in
  7.69 µs, 1.03 times its 7.48 µs for 341, and 1.10 times MemoryPack's
  7.00 µs, and 1,025 characters of ASCII in 1.78 µs, as fast as 1,024 and
  as MemoryPack.
- Against the run of 2026-12-11, which this section had before, on the
  runtime before PR 550, with .NET 10.0.15:
  - tafla-gen writes every shape in 0.50–0.85 of the time, with a median
    of 0.76: 15 characters with one of 4 bytes in 0.225 µs rather than
    0.446 µs, 8 characters with one of 2 bytes in 0.220 µs rather than
    0.399 µs, and 16 empty strings in 0.119 µs rather than 0.170 µs. It
    allocates the same bytes. The two shapes of 2-byte characters whose
    writes were 1.06–1.14× slower on 2026-12-11 for tafla-gen, protobuf
    and FlatBuffers are 0.88–0.95× for protobuf and FlatBuffers now.
  - tafla's and tafla-gen's reads, and `TableBuilder`'s writes, are within
    0.99–1.04 of the time, with medians of 1.01 and 1.02.
  - The libraries' rows are within 0.88–1.09, with medians of 1.01–1.02.

### Limits of the comparison

- The libraries don't do the same work to read a string. tafla, protobuf
  and MemoryPack reject invalid UTF-8, with tafla's `DecodeException`,
  protobuf's `InvalidProtocolBufferException` and MemoryPack's
  `MemoryPackSerializationException`, where FlatBuffers and MessagePack
  read it with U+FFFD in place of each invalid sequence, as
  `Encoding.UTF8` decodes it, as each codec's read of strings with a lead
  byte without its continuation showed. FlatBuffers' verifier checks where
  each string lies, and not its UTF-8.
- FlatBuffers and protobuf count each string's UTF-8 before they encode
  it, tafla-gen encodes the message's strings once into the thread's
  `StringScratch`, and MessagePack encodes it into room for the most bytes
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
  more into bytes of its length. tafla-gen's code encodes the strings into
  the thread's scratch first, which gives the table's length, and
  allocates the table alone.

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
  `…Fields` encodes the strings once, with a `StringCursor`, into the
  thread's `StringScratch` as its `TableSizer` adds them, which gives their
  lengths, and copies them into the table with a `TableWriter`, the vector
  at once, or counts and encodes a vector that may need more than the
  scratch's 64 KiB, as the lists of 10,000 strings do, and its getter
  returns a `StringVector`, whose `ToArray()` reads every string, each
  string's end once, and whose indexer reads the last from its two ends.
  It runs again as **A/A**, a copy whose loop is instantiated with a type
  of its own, as in the comparison.
- **tafla-gen [Name]**, a vector of tables of one string each, `NameList`,
  which is how a schema held a list of strings before the vector of strings:
  its `…Fields` counts each table's string and encodes it into the table.
  The codec creates the generated fields of each table in each call, as the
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
dotnet build -c Release ../csharp/benchmarks/Tafla.Benchmarks
yarn bench:report -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll lists
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- lists --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each benchmark briefly, to check that it works, as CI does.
A process takes about 2 minutes, an estimate from the method's rounds and
pauses, and the quick run 10 seconds.

### Results

One full run on 2026-12-16, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with .NET 10.0.16 and the workstation GC, through the machine's benchmark
lock, on the runtime of commit `f3f5dace`. It took 90 seconds. Other
processes kept the 1-minute load average at 2.61 when it started and 1.87
when it ended, on the 10 cores. The median round was within 5% of the
fastest for 74 of the 81 variants' runs, with a median of 2.0%. The 7
others were reads of every string of the lists of 10,000, which allocate
up to 5.4 MB a call, at 5.6% to 16%, and 81% and 83% for the vector of
strings' 256 characters of ASCII. The A/A pair agreed within 2.6%.

Fastest round in µs per call, its ratio to the vector of strings', and the
bytes that each call allocates:

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A | Allocated by [string], [Name] |
| --- | ---: | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.117 | 0.143 (1.23×) | 0.116 (0.99×) | 232 B, 416 B |
| 10 × 16 chars of ASCII: deserialize | 0.143 | 0.191 (1.33×) | 0.142 (0.99×) | 664 B, 664 B |
| 10 × 16 chars of ASCII: read the last string | 0.0193 | 0.0231 (1.20×) | 0.0194 (1.00×) | 56 B, 56 B |
| 10 × 256 chars of ASCII: serialize | 0.336 | 0.368 (1.10×) | 0.342 (1.02×) | 2,632 B, 2,816 B |
| 10 × 256 chars of ASCII: deserialize | 0.341 | 0.408 (1.20×) | 0.346 (1.01×) | 5,464 B, 5,464 B |
| 10 × 256 chars of ASCII: read the last string | 0.0391 | 0.0424 (1.08×) | 0.0391 (1.00×) | 536 B, 536 B |
| 10 × 8 chars of 3 bytes: serialize | 0.238 | 0.235 (0.99×) | 0.239 (1.01×) | 312 B, 496 B |
| 10 × 8 chars of 3 bytes: deserialize | 0.269 | 0.316 (1.18×) | 0.271 (1.01×) | 504 B, 504 B |
| 10 × 8 chars of 3 bytes: read the last string | 0.0306 | 0.0345 (1.13×) | 0.0305 (1.00×) | 40 B, 40 B |
| 100 × 16 chars of ASCII: serialize | 1.07 | 1.33 (1.24×) | 1.1 (1.02×) | 2,032 B, 3,656 B |
| 100 × 16 chars of ASCII: deserialize | 1.3 | 1.72 (1.33×) | 1.3 (1.00×) | 6,424 B, 6,424 B |
| 100 × 16 chars of ASCII: read the last string | 0.0192 | 0.0232 (1.21×) | 0.0192 (1.00×) | 56 B, 56 B |
| 100 × 256 chars of ASCII: serialize | 3.17 | 3.48 (1.10×) | 3.15 (0.99×) | 26,032 B, 27,656 B |
| 100 × 256 chars of ASCII: deserialize | 3.32 | 3.97 (1.20×) | 3.32 (1.00×) | 54,424 B, 54,424 B |
| 100 × 256 chars of ASCII: read the last string | 0.0385 | 0.0428 (1.11×) | 0.038 (0.99×) | 536 B, 536 B |
| 100 × 8 chars of 3 bytes: serialize | 1.82 | 2.16 (1.19×) | 1.84 (1.01×) | 2,832 B, 4,456 B |
| 100 × 8 chars of 3 bytes: deserialize | 2.55 | 2.9 (1.14×) | 2.57 (1.01×) | 4,824 B, 4,824 B |
| 100 × 8 chars of 3 bytes: read the last string | 0.0304 | 0.0346 (1.14×) | 0.0302 (0.99×) | 40 B, 40 B |
| 10,000 × 16 chars of ASCII: serialize | 119 | 150 (1.26×) | 120 (1.01×) | 200,032 B, 360,056 B |
| 10,000 × 16 chars of ASCII: deserialize | 140 | 188 (1.34×) | 141 (1.00×) | 640,024 B, 640,024 B |
| 10,000 × 16 chars of ASCII: read the last string | 0.019 | 0.0227 (1.19×) | 0.0194 (1.02×) | 56 B, 56 B |
| 10,000 × 256 chars of ASCII: serialize | 430 | 462 (1.08×) | 426 (0.99×) | 2,600,032 B, 2,760,056 B |
| 10,000 × 256 chars of ASCII: deserialize | 326 | 389 (1.19×) | 335 (1.03×) | 5,440,024 B, 5,440,024 B |
| 10,000 × 256 chars of ASCII: read the last string | 0.0385 | 0.0426 (1.11×) | 0.0394 (1.02×) | 536 B, 536 B |
| 10,000 × 8 chars of 3 bytes: serialize | 192 | 239 (1.24×) | 193 (1.00×) | 280,032 B, 440,056 B |
| 10,000 × 8 chars of 3 bytes: deserialize | 267 | 294 (1.10×) | 268 (1.00×) | 480,024 B, 480,024 B |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.0303 | 0.0345 (1.14×) | 0.0302 (1.00×) | 40 B, 40 B |

- The vector of strings is written in 0.79–0.93 times the time of the
  vector of tables for lists of ASCII, and in 0.80–1.01 times for strings
  of 3 bytes, allocating only the table, where the vector of tables
  allocates the fields of each table too.
- Every string is read in 0.75–0.84 times the time for ASCII, and in
  0.85–0.91 times for strings of 3 bytes. Both layouts decode each string
  as `GetString()` decodes a string, in one pass up to 1,024 bytes, so the
  difference is the layout's: the vector of tables reads each table's
  header and its field's offset besides the string's ends. It weighs most
  beside the 16 characters of ASCII, which decode fastest.
- The last string is found in 0.83–0.92 times the time.
- Against the run of 2026-12-11, which this section had before, on
  commit `3aa628c6` with .NET 10.0.15, every row's times are within
  0.98–1.05 of that run's but the writes of the lists of 10,000 strings,
  in 1.02–1.10 times the time, and the ratios above moved by at most 0.06.
  Twelve processes, run alternately on the code of `3aa628c6` and of
  `f3f5dace` with .NET 10.0.16, each timing those writes alone, put the
  new code's medians within 0.99–1.01 of the old's, so the code didn't
  slow them. Which of the runtime's update and the machine's state did
  wasn't measured.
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
their A/A copies, in rotating order, so that load slows them alike. They are
one group of the report, named after the shape, whose variants are the
ways, **builders** and **in place**, as the other languages name them, and
whose A/A copy is that of **builders**. **in place A/A** is a variant of its
own.

The long rows, those of the vector of 100,000 tables of a uint32, run only
with `--long`.

```sh
uptime
dotnet build -c Release ../csharp/benchmarks/Tafla.Benchmarks
yarn bench:report -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll builders
yarn bench:report -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll builders --long
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- builders --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each row briefly, to check that it works, as CI does.

## Buffer writers

`dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- buffer-writers`
compares how the code that tafla-gen generates writes the comparison's
record and documents of 100 and 100,000 rows, and tables of 16 strings of
the strings suite's shapes of 16 and 1,024 characters of ASCII and of 342
characters of 3 bytes, through the comparison's tafla-gen codec's fields:

- **Serialize**, into new bytes, and its **A/A** copy.
- **SerializeInto**, into the start of bytes of the message's length that
  the call keeps.
- **SerializeTo array**, into an `ArrayBufferWriter<byte>` that the call
  keeps and resets with `ResetWrittenCount()`, as a caller that writes many
  messages keeps one, so that it grows once, to the message's room.
- **SerializeTo pipe**, into the `PipeWriter` of a `Pipe` that the call
  keeps, without pausing, whose reader takes what the pipe holds before a
  call once it holds 64 KiB, so that the writer rents segments of the pipe's
  pool as messages fill them, and its reader gives them back.
- **counted, exact array**, the alternative to `SerializeTo()`'s room that
  counts the message's strings with a `TableSizer` first and asks the
  `ArrayBufferWriter<byte>` for its exact length, written with
  `BufferWriterTable` and a forward `TableWriter` as `SerializeTo()` writes.
- **Serialize, copied to pipe**, `Serialize()`'s new bytes copied into the
  pipe, with the `Write()` extension of `IBufferWriter<byte>`, which fills
  the pipe's blocks of 4 KiB, as code without `SerializeTo()` writes a
  message into a pipe.
- **SerializeInto, copied to pipe**, `SerializeInto()` into the start of
  bytes of the message's length that the call keeps, copied into the pipe
  as above, as code that writes messages into reused bytes already would.

Before timing, every variant must hold the bytes of `Serialize()`, in its
bytes or its buffer writer. The suite runs with the comparison's harness
and method, interleaved, and each codec's operation is marked
`NoInlining`. A variant that keeps a buffer writer grows it with a call
before each of its samples, outside the timed region, and lets it go after
the sample, so that a buffer writer grown to the document of 100,000 rows
doesn't sit on the large object heap while the other variants run.

```sh
uptime
dotnet build -c Release ../csharp/benchmarks/Tafla.Benchmarks
yarn bench:report -- dotnet ../csharp/artifacts/bin/Tafla.Benchmarks/release/Tafla.Benchmarks.dll buffer-writers
dotnet run -c Release --project benchmarks/Tafla.Benchmarks -- buffer-writers --quick
```

`--run`, `--rounds` and the comparison's other options apply to it too, and
`--quick` runs each row briefly, to check that it works, as CI does. A
process takes about 55 seconds, and the reporter's 5 about 5 minutes.
