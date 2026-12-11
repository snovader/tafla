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
| `Google.Protobuf` 3.36.2       | BSD-3-Clause | The most used schema-based codec, with packed repeated floats.                                                                                                            |
| `MessagePack` 3.1.12           | MIT          | MessagePack-CSharp, the most used MessagePack for .NET: a schemaless format, whose tables are maps with their keys.                                                        |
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
  table of fixed size, whole, and the structs straight into the table. It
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

Three full runs on 2026-11-18, one after the other, on an Apple M2 Pro
with 32 GB in macOS 27.0.1, with .NET 10.0.15 (SDK 10.0.404), in Release,
on the runtime with PR 261's nested tables recorded in place and PR 263's
span `TableReader`, and PR 264's tafla-gen. Each took 1 minute 50 to 52
seconds. Other processes kept the 1-minute load average between 1.73 and
2.44, on the 10 cores. The tables give each variant's median of the three
runs' fastest rounds, as a set of runs before them did, where the run of
the lowest load had the noisiest rounds; this time every run's median round
was within 5% of its fastest for 115 of the 121 variants. The three runs'
fastest rounds were within 5% of each other for 107 of the 121 variants,
and within 10% for 112; the reads that copy the document of 100,000 rows
into new arrays varied most, as below. The medians of the A/A pairs, which
show the harness's noise but not that of compiling the code again, agreed
within 2% in 21 of the 22 benchmarks, and within 2.2% in all. Every call
allocated the same bytes in every run.

Median of the fastest rounds in µs per call, and its ratio to the row's
first variant's: tafla's, but for the write into reused bytes, which only
tafla-gen times, tafla-gen's:

| Benchmark                                             | tafla   | A/A              | tafla-gen        | FlatBuffers     | protobuf        | MessagePack     | MemoryPack       | BinaryPrimitives |
| ----------------------------------------------------- | ------: | ---------------: | ---------------: | --------------: | --------------: | --------------: | ---------------: | ---------------: |
| record: serialize                                     |  0.0364 |  0.0365 (1.002×) |  0.0199 (0.547×) |  0.130 (3.574×) | 0.0480 (1.318×) | 0.0497 (1.366×) |  0.0280 (0.769×) |                  |
| record: deserialize                                   |  0.0238 |  0.0237 (0.997×) |  0.0242 (1.020×) | 0.0932 (3.923×) | 0.0547 (2.300×) | 0.0948 (3.989×) |  0.0261 (1.098×) |                  |
| document of 100 rows: serialize                       |   0.291 |   0.292 (1.002×) |   0.125 (0.429×) |  0.466 (1.603×) |  1.938 (6.658×) |  0.302 (1.036×) |   0.105 (0.360×) |                  |
| document of 100 rows: deserialize                     |   0.108 |   0.108 (1.002×) |   0.109 (1.011×) |  0.301 (2.787×) |  1.094 (10.12×) |  1.110 (10.27×) |   0.102 (0.946×) |                  |
| document of 100 rows: sum a column per element        |  0.0572 |  0.0571 (1.000×) |  0.0570 (0.998×) |  0.540 (9.453×) |  1.087 (19.02×) |  1.185 (20.73×) |   0.176 (3.086×) |                  |
| document of 100,000 rows: serialize                   |   274.2 |   280.3 (1.022×) |   76.21 (0.278×) |  287.5 (1.049×) | 1759.1 (6.416×) |  331.8 (1.210×) |   94.35 (0.344×) |                  |
| document of 100,000 rows: deserialize                 |   58.59 |   57.74 (0.986×) |   58.99 (1.007×) |  55.77 (0.952×) | 1001.3 (17.09×) |  915.6 (15.63×) |   50.02 (0.854×) |                  |
| document of 100,000 rows: sum a column per element    |   85.70 |   85.71 (1.000×) |   85.69 (1.000×) |  399.3 (4.660×) |  997.1 (11.64×) | 1013.8 (11.83×) |   148.9 (1.737×) |                  |
| document of 100,000 rows: serialize into reused bytes |         |   16.05 (0.981×) |            16.36 |                 |                 |                 |                  |                  |
| vector of 100 nested tables: serialize                |   3.056 |   3.065 (1.003×) |   0.366 (0.120×) |  6.051 (1.980×) |  3.431 (1.123×) |  1.690 (0.553×) | 0.0887 (0.0290×) |                  |
| vector of 100 nested tables: deserialize              |   0.490 |   0.490 (0.999×) |   0.519 (1.058×) |  7.076 (14.43×) |  3.918 (7.993×) |  4.221 (8.611×) |  0.0719 (0.147×) |                  |
| array of 100 structs: serialize                       |   0.273 |   0.273 (1.002×) |   0.220 (0.806×) |  0.689 (2.528×) |  2.639 (9.677×) |  1.101 (4.036×) |  0.0881 (0.323×) |                  |
| array of 100 structs: deserialize                     |   0.120 |   0.120 (0.999×) |   0.133 (1.104×) |  1.102 (9.146×) |  2.916 (24.21×) |  1.902 (15.79×) |  0.0717 (0.595×) |                  |
| fixed-size record: serialize                          | 0.00501 | 0.00502 (1.002×) | 0.00499 (0.996×) |  0.100 (20.05×) | 0.0278 (5.559×) | 0.0309 (6.174×) | 0.00496 (0.990×) | 0.00498 (0.994×) |
| fixed-size record: deserialize                        | 0.00182 | 0.00183 (1.005×) | 0.00168 (0.923×) | 0.0490 (26.90×) | 0.0363 (19.95×) | 0.0706 (38.81×) | 0.00139 (0.764×) | 0.00190 (1.044×) |

Bytes allocated per call:

| Benchmark                                             | tafla     | A/A       | tafla-gen | FlatBuffers | protobuf  | MessagePack | MemoryPack | BinaryPrimitives |
| ----------------------------------------------------- | --------: | --------: | --------: | ----------: | --------: | ----------: | ---------: | ---------------: |
| record: serialize                                     |       248 |       248 |        88 |       1,472 |       192 |          80 |         80 |                  |
| record: deserialize                                   |       104 |       104 |       104 |         248 |       328 |         104 |        104 |                  |
| document of 100 rows: serialize                       |     5,064 |     5,064 |     1,320 |       4,800 |     2,816 |       1,600 |      1,288 |                  |
| document of 100 rows: deserialize                     |     1,400 |     1,400 |     1,400 |       1,544 |     3,736 |       1,400 |      1,400 |                  |
| document of 100 rows: sum a column per element        |         0 |         0 |         0 |         144 |     2,392 |       1,400 |      1,400 |                  |
| document of 100,000 rows: serialize                   | 4,001,064 | 4,001,064 | 1,200,120 |   5,394,048 | 2,387,872 |   2,999,336 |  1,200,088 |                  |
| document of 100,000 rows: deserialize                 | 1,200,200 | 1,200,200 | 1,200,200 |   1,200,344 | 3,049,528 |   1,200,200 |  1,200,200 |                  |
| document of 100,000 rows: sum a column per element    |         0 |         0 |         0 |         144 | 1,849,384 |   1,200,200 |  1,200,200 |                  |
| document of 100,000 rows: serialize into reused bytes |           |         0 |         0 |             |           |             |            |                  |
| vector of 100 nested tables: serialize                |    19,288 |    19,288 |     4,456 |      10,848 |    11,360 |       3,536 |      1,232 |                  |
| vector of 100 nested tables: deserialize              |     1,248 |     1,248 |     1,248 |       1,392 |    10,784 |       1,248 |      1,248 |                  |
| array of 100 structs: serialize                       |     3,840 |     3,840 |     2,456 |       4,696 |     7,960 |       2,880 |      1,232 |                  |
| array of 100 structs: deserialize                     |     1,248 |     1,248 |     1,248 |       1,392 |     7,584 |       2,496 |      1,248 |                  |
| fixed-size record: serialize                          |        40 |        40 |        40 |       1,432 |       144 |          48 |         40 |               40 |
| fixed-size record: deserialize                        |         0 |         0 |         0 |         144 |       208 |           0 |          0 |                0 |

The A/A column is the copy of each row's first variant.

- tafla reads a document in 108 ns at 100 rows and in 58.6 µs at 100,000,
  and tafla-gen in 109 ns and 59.0 µs, most of it the copy of its columns
  into new arrays, as MemoryPack's reads, in 102 ns and 50.0 µs, and
  FlatBuffers', in 301 ns and 55.8 µs, copy them. protobuf and MessagePack
  decode each element, in 1.00 and 0.92 ms. Summing the column in place,
  without a copy, takes tafla and tafla-gen 57 ns and 85.7 µs, 0.86 ns an
  element, the time of the additions that depend on each other, as in Go.
  FlatBuffers' accessor of each element takes 399 µs, and the others read
  the whole document first.
- The large document's copying reads varied from run to run more than any
  other row, for every codec that copies the columns alike: tafla's from 51
  to 64 µs in these three runs, and in all of the day's 19 runs, on every
  version of the runtime, from 41 to 91 µs, MemoryPack's from 31 to 92 µs
  and FlatBuffers' from 42 to 99 µs, which no change to their code explains.
  How the garbage collector reuses, or maps from the system, the 1.2 MB that
  each call allocates is the likely cause, which wasn't measured.
- tafla reads the record in 23.8 ns and tafla-gen in 24.2 ns, against
  MemoryPack's 26.1 ns, protobuf's 54.7 ns, FlatBuffers' 93.2 ns, which
  verifies the message first, and MessagePack's 94.8 ns. tafla-gen writes it
  in 19.9 ns, laying out its fields itself, into bytes of its 88, against
  `TableBuilder`'s 36.4 ns and 248 bytes, a builder and the table, and
  MemoryPack's 28.0 ns.
- tafla-gen writes the document of 100,000 rows in 76.2 µs, with the
  table's 1.2 MB, and in 16.4 µs into reused bytes, which allocates
  nothing, so the allocation of the 1.2 MB takes most of its write into new
  bytes. `TableBuilder` writes it in 274 µs, allocating 4.0 MB. MemoryPack
  writes it in 94.4 µs, FlatBuffers in 288 µs, MessagePack in 332 µs and
  protobuf in 1.76 ms.
- The vector of 100 nested tables is the shape that `TableBuilder` handles
  worst, as in the other languages: 3.06 µs and 19.3 KB. tafla-gen writes it
  in 0.37 µs, with the table and the array of the items' generated fields
  that the codec creates, against MessagePack's 1.69 µs, protobuf's 3.43 µs
  and FlatBuffers' 6.05 µs. MemoryPack writes it in 89 ns, and reads it in
  72 ns: one copy of 1,200 bytes, since it writes the items as an array of
  their three floats. tafla reads it in 0.49 µs, tafla-gen in 0.52 µs,
  protobuf in 3.92 µs, MessagePack in 4.22 µs and FlatBuffers in 7.08 µs.
- tafla writes the 100 structs in 273 ns, and tafla-gen in 220 ns, which
  writes them straight into the table, from the array of the generated
  struct that the codec creates, and they read them in 120 and 133 ns.
  MemoryPack writes and reads them in 88 and 72 ns, and FlatBuffers,
  MessagePack and protobuf take 0.69 to 2.9 µs.
- tafla, tafla-gen, MemoryPack and `BinaryPrimitives` write the fixed-size
  record in 5.0 ns alike, each allocating its 12 bytes, 40 with the array's
  header. MemoryPack reads it in 1.39 ns, a struct read whole from the
  bytes, tafla-gen's struct in 1.68 ns, tafla's getters, which check each
  read's range, in 1.82 ns, and `BinaryPrimitives` in 1.90 ns.
- PR 261's recording of nested tables in place took `TableBuilder` 0.75
  times the time on the vector, 3.06 µs rather than 4.08 µs, with 19.3 KB
  rather than 37.8 KB, and 0.82 and 0.90 times on the documents, with 4.0
  rather than 5.2 MB for the large one, against this suite's figures on the
  runtime before it, from earlier on 2026-11-18, where the rows that don't
  write with it moved by a median of 2.1%.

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
  MessagePack           749619 B  threw MessagePackSerializationException: Failed to deserialize Tafla.Benchmarks.Document value.
  MessagePack               24 B  threw MessagePackSerializationException: Failed to deserialize Tafla.Benchmarks.Document value.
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
| record: read the scalars                          | 0.00316 | 0.00315 (0.997×) | 0.00644 (2.038×) |
| document of 100 rows: sum a column per getter     |  0.0711 |  0.0712 (1.001×) |                  |
| document of 100,000 rows: sum a column per getter |   85.74 |   85.77 (1.000×) |                  |
| vector of 100 nested tables: read the last item   |  0.0138 |  0.0136 (0.987×) |  0.0103 (0.744×) |
| vector of 100 nested tables: sum every item       |   0.423 |   0.423 (1.000×) |   0.458 (1.083×) |
| array of 100 structs: read the last item          | 0.00286 | 0.00286 (1.000×) | 0.00514 (1.797×) |
| array of 100 structs: sum every item              |  0.0824 |  0.0824 (1.001×) |  0.0770 (0.935×) |

- `TableReader`'s getters read the record's three scalars in 3.2 ns, and a
  column's elements in 0.71 ns an element at 100 rows and 0.86 ns at
  100,000, as fast as from the column's span at 100,000 rows, 0.86 ns, and
  against 0.57 ns at 100.
- tafla-gen's reader takes 6.4 ns for the record's scalars, twice as long
  as the getters by hand, which read the same fields, and its view of the
  array of structs 5.1 ns for the last struct, against 2.9 ns, where its
  indexer checks the index and the generated struct's constructor the
  struct's length, besides the reader's checks. Why the record's read takes
  twice as long wasn't investigated.
- The vector's last item takes 13.8 ns by hand and 10.3 ns through
  tafla-gen's view, and every item 0.42 and 0.46 µs, 4.2 and 4.6 ns an item.
  Every struct of the array takes 82 and 77 ns.
- PR 263's span `TableReader` took 0.30 to 0.72 times the time of the
  `ReadOnlyMemory<byte>` reader before it, on these rows, in this suite's
  runs of that reader earlier on 2026-11-18: the vector's read 0.49 µs
  rather than 1.07 µs, the record's 23.8 ns rather than 33.1 ns, its scalars
  3.2 ns rather than 6.3 ns, the fixed-size record 1.82 ns rather than
  3.64 ns, every item of the vector 0.42 µs rather than 1.43 µs, and a
  column per getter 85.7 µs rather than 137 µs at 100,000 rows.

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
  into the thread's characters, and longer UTF-8 in two passes after the
  whole 1,024-byte chunks of ASCII that it starts with, counting the
  characters of the rest first. These are 128 and 129 characters
  of ASCII, 42 and 43 characters of 3 bytes, of 126 and 129 bytes, 1,024
  and 1,025 characters of ASCII, and 341 and 342 characters of 3 bytes, of
  1,023 and 1,026 bytes.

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
  from its generated fields, which the codec creates in each call, counting
  the strings' UTF-8 with a `TableSizer` and encoding them straight into
  the table with a `TableWriter`, and reads each string with its getter.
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

One full run on 2026-12-10, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with .NET 10.0.15 and the workstation GC, through the machine's benchmark
lock. It took 355 seconds. Other processes kept the 1-minute load average
at 1.49 when it started and 1.64 when it ended, on the 10 cores. The median
round was within 4.8% of the fastest for 405 of the 406 variants' runs,
with a median of 1.3%, and within 5.4% for MessagePack's 16 × 33 chars,
last of 2 bytes: deserialize. The A/A pair agreed within 1.4%, but for
16 × 42 chars of ASCII: serialize, at 0.977×.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark                                   | tafla | A/A            | tafla-gen      | FlatBuffers    | protobuf       | MessagePack     | MemoryPack      |
| ------------------------------------------- | ----: | -------------: | -------------: | -------------: | -------------: | --------------: | --------------: |
| 16 × empty: serialize                       | 0.151 | 0.151 (0.994×) | 0.170 (1.120×) | 0.373 (2.464×) | 0.270 (1.785×) | 0.0680 (0.449×) |  0.126 (0.833×) |
| 16 × empty: deserialize                     | 0.120 | 0.120 (1.001×) | 0.118 (0.980×) | 0.391 (3.256×) | 0.177 (1.477×) |  0.128 (1.066×) | 0.0664 (0.552×) |
| 16 × 8 chars of ASCII: serialize            | 0.202 | 0.201 (0.997×) | 0.196 (0.970×) | 0.403 (1.998×) | 0.291 (1.439×) |  0.119 (0.590×) |  0.220 (1.087×) |
| 16 × 8 chars of ASCII: deserialize          | 0.245 | 0.245 (1.000×) | 0.241 (0.985×) | 0.591 (2.412×) | 0.367 (1.496×) |  0.230 (0.939×) |  0.219 (0.893×) |
| 16 × 8 chars, one of 2 bytes: serialize     | 0.406 | 0.406 (0.999×) | 0.349 (0.859×) | 0.532 (1.311×) | 0.445 (1.096×) |  0.203 (0.501×) |  0.325 (0.801×) |
| 16 × 8 chars, one of 2 bytes: deserialize   | 0.322 | 0.323 (1.001×) | 0.317 (0.985×) | 0.753 (2.338×) | 0.528 (1.637×) |  0.422 (1.309×) |  0.299 (0.929×) |
| 16 × 16 chars of ASCII: serialize           | 0.272 | 0.271 (0.998×) | 0.227 (0.835×) | 0.434 (1.597×) | 0.342 (1.258×) |  0.142 (0.521×) |  0.240 (0.884×) |
| 16 × 16 chars of ASCII: deserialize         | 0.251 | 0.252 (1.001×) | 0.249 (0.990×) | 0.701 (2.787×) | 0.447 (1.776×) |  0.312 (1.241×) |  0.280 (1.113×) |
| 16 × 16 chars, two of 2 bytes: serialize    | 0.552 | 0.553 (1.002×) | 0.475 (0.860×) | 0.668 (1.208×) | 0.580 (1.050×) |  0.295 (0.535×) |  0.415 (0.751×) |
| 16 × 16 chars, two of 2 bytes: deserialize  | 0.442 | 0.445 (1.007×) | 0.442 (1.001×) | 0.971 (2.198×) | 0.748 (1.694×) |  0.631 (1.428×) |  0.434 (0.981×) |
| 16 × 15 chars, one of 4 bytes: serialize    | 0.525 | 0.524 (0.998×) | 0.449 (0.856×) | 0.656 (1.250×) | 0.566 (1.078×) |  0.212 (0.404×) |  0.329 (0.626×) |
| 16 × 15 chars, one of 4 bytes: deserialize  | 0.382 | 0.384 (1.006×) | 0.384 (1.007×) | 0.842 (2.206×) | 0.616 (1.613×) |  0.505 (1.323×) |  0.360 (0.943×) |
| 16 × 8 chars of 3 bytes: serialize          | 0.451 | 0.451 (1.000×) | 0.380 (0.842×) | 0.589 (1.304×) | 0.431 (0.956×) |  0.250 (0.555×) |  0.356 (0.788×) |
| 16 × 8 chars of 3 bytes: deserialize        | 0.443 | 0.446 (1.006×) | 0.442 (0.998×) | 0.966 (2.181×) | 0.715 (1.614×) |  0.590 (1.331×) |  0.407 (0.919×) |
| 16 × 10 chars of 3 bytes: serialize         | 0.555 | 0.557 (1.003×) | 0.429 (0.773×) | 0.625 (1.126×) | 0.494 (0.891×) |  0.277 (0.499×) |  0.385 (0.693×) |
| 16 × 10 chars of 3 bytes: deserialize       | 0.489 | 0.487 (0.997×) | 0.486 (0.994×) | 1.018 (2.085×) | 0.763 (1.562×) |  0.637 (1.305×) |  0.443 (0.906×) |
| 16 × 31 chars, last of 2 bytes: serialize   | 0.446 | 0.446 (1.001×) | 0.329 (0.738×) | 0.539 (1.209×) | 0.407 (0.914×) |  0.360 (0.808×) |  0.306 (0.687×) |
| 16 × 31 chars, last of 2 bytes: deserialize | 0.359 | 0.355 (0.991×) | 0.357 (0.996×) | 0.853 (2.379×) | 0.600 (1.673×) |  0.491 (1.370×) |  0.350 (0.975×) |
| 16 × 32 chars of ASCII: serialize           | 0.327 | 0.328 (1.004×) | 0.254 (0.777×) | 0.471 (1.441×) | 0.385 (1.176×) |  0.192 (0.586×) |  0.262 (0.801×) |
| 16 × 32 chars of ASCII: deserialize         | 0.285 | 0.284 (0.996×) | 0.281 (0.987×) | 0.760 (2.666×) | 0.506 (1.776×) |  0.376 (1.320×) |  0.307 (1.076×) |
| 16 × 11 chars of 3 bytes: serialize         | 0.582 | 0.584 (1.002×) | 0.450 (0.773×) | 0.660 (1.134×) | 0.523 (0.898×) |  0.462 (0.793×) |  0.407 (0.698×) |
| 16 × 11 chars of 3 bytes: deserialize       | 0.502 | 0.496 (0.989×) | 0.486 (0.968×) | 1.063 (2.117×) | 0.814 (1.621×) |  0.700 (1.395×) |  0.435 (0.866×) |
| 16 × 33 chars of ASCII: serialize           | 0.337 | 0.340 (1.009×) | 0.263 (0.781×) | 0.471 (1.397×) | 0.378 (1.122×) |  0.190 (0.563×) |  0.264 (0.784×) |
| 16 × 33 chars of ASCII: deserialize         | 0.299 | 0.300 (1.003×) | 0.294 (0.984×) | 0.761 (2.548×) | 0.493 (1.651×) |  0.387 (1.295×) |  0.311 (1.042×) |
| 16 × 33 chars, last of 2 bytes: serialize   | 0.427 | 0.429 (1.004×) | 0.319 (0.747×) | 0.556 (1.303×) | 0.446 (1.045×) |  0.212 (0.496×) |  0.304 (0.712×) |
| 16 × 33 chars, last of 2 bytes: deserialize | 0.344 | 0.345 (1.003×) | 0.339 (0.986×) | 0.864 (2.514×) | 0.618 (1.797×) |  0.482 (1.402×) |  0.360 (1.048×) |
| 16 × 42 chars of ASCII: serialize           | 0.355 | 0.347 (0.977×) | 0.272 (0.764×) | 0.480 (1.351×) | 0.410 (1.155×) |  0.209 (0.588×) |  0.272 (0.766×) |
| 16 × 42 chars of ASCII: deserialize         | 0.335 | 0.336 (1.002×) | 0.330 (0.985×) | 0.685 (2.042×) | 0.486 (1.449×) |  0.357 (1.064×) |  0.277 (0.825×) |
| 16 × 43 chars of ASCII: serialize           | 0.360 | 0.355 (0.986×) | 0.281 (0.781×) | 0.473 (1.314×) | 0.454 (1.261×) |  0.203 (0.564×) |  0.279 (0.774×) |
| 16 × 43 chars of ASCII: deserialize         | 0.338 | 0.338 (1.000×) | 0.333 (0.985×) | 0.688 (2.034×) | 0.484 (1.431×) |  0.367 (1.087×) |  0.282 (0.834×) |
| 16 × 64 chars of ASCII: serialize           | 0.480 | 0.483 (1.007×) | 0.304 (0.633×) | 0.619 (1.290×) | 0.525 (1.093×) |  0.263 (0.547×) |  0.304 (0.632×) |
| 16 × 64 chars of ASCII: deserialize         | 0.363 | 0.362 (0.998×) | 0.362 (0.998×) | 0.797 (2.196×) | 0.565 (1.557×) |  0.442 (1.218×) |  0.350 (0.964×) |
| 16 × 32 chars of 3 bytes: serialize         | 1.095 | 1.096 (1.001×) | 0.916 (0.836×) | 1.185 (1.082×) | 0.922 (0.842×) |  0.670 (0.611×) |  0.731 (0.668×) |
| 16 × 32 chars of 3 bytes: deserialize       | 0.968 | 0.968 (1.001×) | 0.960 (0.992×) | 1.718 (1.776×) | 1.466 (1.515×) |  1.353 (1.398×) |  0.874 (0.904×) |
| 16 × 42 chars of 3 bytes: serialize         | 1.464 | 1.467 (1.002×) | 1.056 (0.721×) | 1.542 (1.053×) | 1.143 (0.781×) |  0.827 (0.565×) |  0.880 (0.601×) |
| 16 × 42 chars of 3 bytes: deserialize       | 1.344 | 1.337 (0.995×) | 1.324 (0.985×) | 2.148 (1.599×) | 1.899 (1.413×) |  1.777 (1.322×) |  1.206 (0.897×) |
| 16 × 128 chars of ASCII: serialize          | 0.734 | 0.736 (1.002×) | 0.395 (0.538×) | 0.888 (1.209×) | 0.853 (1.163×) |  0.326 (0.444×) |  0.390 (0.531×) |
| 16 × 128 chars of ASCII: deserialize        | 0.575 | 0.575 (1.001×) | 0.579 (1.007×) | 0.920 (1.600×) | 0.690 (1.200×) |  0.557 (0.968×) |  0.444 (0.772×) |
| 16 × 43 chars of 3 bytes: serialize         | 1.469 | 1.470 (1.001×) | 1.074 (0.731×) | 1.566 (1.066×) | 1.506 (1.025×) |  0.841 (0.572×) |  0.893 (0.608×) |
| 16 × 43 chars of 3 bytes: deserialize       | 1.335 | 1.337 (1.001×) | 1.300 (0.974×) | 2.141 (1.604×) | 1.884 (1.412×) |  1.754 (1.314×) |  1.191 (0.893×) |
| 16 × 129 chars of ASCII: serialize          | 0.715 | 0.715 (1.000×) | 0.404 (0.565×) | 0.876 (1.225×) | 0.857 (1.199×) |  0.338 (0.473×) |  0.388 (0.543×) |
| 16 × 129 chars of ASCII: deserialize        | 0.417 | 0.417 (1.001×) | 0.413 (0.991×) | 0.929 (2.229×) | 0.700 (1.679×) |  0.568 (1.362×) |  0.454 (1.089×) |
| 16 × 85 chars of 3 bytes: serialize         | 2.496 | 2.486 (0.996×) | 2.008 (0.804×) | 2.817 (1.129×) | 2.634 (1.055×) |  1.562 (0.626×) |  1.632 (0.654×) |
| 16 × 85 chars of 3 bytes: deserialize       | 2.195 | 2.188 (0.997×) | 2.156 (0.982×) | 3.413 (1.555×) | 3.137 (1.429×) |  3.030 (1.381×) |  2.036 (0.928×) |
| 16 × 256 chars of ASCII: serialize          | 1.014 | 1.015 (1.001×) | 0.569 (0.561×) | 1.395 (1.375×) | 1.568 (1.547×) |  0.449 (0.442×) |  0.508 (0.501×) |
| 16 × 256 chars of ASCII: deserialize        | 0.629 | 0.627 (0.997×) | 0.592 (0.942×) | 1.173 (1.865×) | 0.931 (1.480×) |  0.808 (1.284×) |  0.629 (1.000×) |
| 16 × 86 chars of 3 bytes: serialize         | 2.513 | 2.514 (1.000×) | 1.995 (0.794×) | 2.843 (1.131×) | 2.658 (1.057×) |  1.716 (0.683×) |  1.628 (0.648×) |
| 16 × 86 chars of 3 bytes: deserialize       | 2.244 | 2.242 (0.999×) | 2.180 (0.972×) | 3.440 (1.533×) | 3.177 (1.416×) |  3.080 (1.373×) |  2.077 (0.926×) |
| 16 × 256 chars of 3 bytes: serialize        | 6.212 | 6.212 (1.000×) | 5.188 (0.835×) | 6.625 (1.067×) | 6.501 (1.047×) |  3.905 (0.629×) |  3.890 (0.626×) |
| 16 × 256 chars of 3 bytes: deserialize      | 5.812 | 5.786 (0.995×) | 5.723 (0.985×) | 8.571 (1.475×) | 8.028 (1.381×) |  8.111 (1.395×) |  5.275 (0.908×) |
| 16 × 341 chars of 3 bytes: serialize        | 8.091 | 8.006 (0.990×) | 6.772 (0.837×) | 8.940 (1.105×) | 8.456 (1.045×) |  5.104 (0.631×) |  5.046 (0.624×) |
| 16 × 341 chars of 3 bytes: deserialize      | 7.487 | 7.494 (1.001×) | 7.411 (0.990×) | 11.16 (1.491×) | 10.56 (1.411×) |  10.46 (1.397×) |  6.897 (0.921×) |
| 16 × 1,024 chars of ASCII: serialize        | 2.875 | 2.868 (0.997×) | 1.613 (0.561×) | 3.867 (1.345×) | 7.083 (2.463×) |  1.135 (0.395×) |  1.174 (0.408×) |
| 16 × 1,024 chars of ASCII: deserialize      | 1.787 | 1.792 (1.003×) | 1.790 (1.002×) | 2.627 (1.471×) | 2.400 (1.343×) |  2.251 (1.260×) |  1.756 (0.983×) |
| 16 × 1,025 chars of ASCII: serialize        | 2.967 | 2.971 (1.002×) | 1.618 (0.546×) | 3.856 (1.300×) | 7.118 (2.399×) |  1.110 (0.374×) |  1.204 (0.406×) |
| 16 × 1,025 chars of ASCII: deserialize      | 2.276 | 2.265 (0.995×) | 2.264 (0.995×) | 2.639 (1.159×) | 2.410 (1.059×) |  2.262 (0.994×) |  1.757 (0.772×) |
| 16 × 342 chars of 3 bytes: serialize        | 8.043 | 8.048 (1.001×) | 6.803 (0.846×) | 9.001 (1.119×) | 8.486 (1.055×) |  5.127 (0.637×) |  5.087 (0.632×) |
| 16 × 342 chars of 3 bytes: deserialize      | 10.58 | 10.58 (1.001×) | 10.55 (0.998×) | 11.27 (1.066×) | 10.63 (1.006×) |  10.53 (0.996×) |  6.954 (0.658×) |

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
| 16 × 64 chars of ASCII: serialize           |  5,336 |  5,336 |     1,176 |       4,800 |    1,392 |       1,088 |      1,184 |
| 16 × 32 chars of 3 bytes: serialize         |  5,848 |  5,848 |     1,688 |       5,312 |    1,904 |       1,600 |      1,696 |
| 16 × 42 chars of 3 bytes: serialize         | 10,448 | 10,448 |     2,168 |       9,880 |    2,384 |       2,080 |      2,176 |
| 16 × 128 chars of ASCII: serialize          | 10,480 | 10,480 |     2,200 |       9,944 |    2,432 |       2,112 |      2,208 |
| 16 × 43 chars of 3 bytes: serialize         | 10,496 | 10,496 |     2,216 |       9,944 |    2,448 |       2,128 |      2,224 |
| 16 × 129 chars of ASCII: serialize          | 10,496 | 10,496 |     2,216 |       9,944 |    2,448 |       2,128 |      2,224 |
| 16 × 85 chars of 3 bytes: serialize         | 14,600 | 14,600 |     4,232 |      20,144 |    4,464 |       4,144 |      4,240 |
| 16 × 256 chars of ASCII: serialize          | 14,640 | 14,640 |     4,248 |      20,208 |    4,480 |       4,176 |      4,256 |
| 16 × 86 chars of 3 bytes: serialize         | 14,736 | 14,736 |     4,280 |      20,208 |    4,512 |       4,208 |      4,288 |
| 16 × 256 chars of 3 bytes: serialize        | 38,704 | 38,704 |    12,440 |      44,808 |   12,672 |      12,368 |     12,448 |
| 16 × 341 chars of 3 bytes: serialize        | 50,696 | 50,696 |    16,520 |      81,632 |   16,752 |      16,448 |     16,528 |
| 16 × 1,024 chars of ASCII: serialize        | 50,736 | 50,736 |    16,536 |      81,696 |   16,768 |      16,464 |     16,544 |
| 16 × 1,025 chars of ASCII: serialize        | 50,792 | 50,792 |    16,552 |      81,696 |   16,784 |      16,480 |     16,560 |
| 16 × 342 chars of 3 bytes: serialize        | 50,832 | 50,832 |    16,568 |      81,696 |   16,800 |      16,496 |     16,576 |

The encoded tables are 128 bytes for 16 empty strings, of a header and 16
offsets and lengths, where protobuf's message is 32 bytes and MessagePack's
19, and from 64 characters of ASCII, 1,152 bytes, at most 9% longer than
the others'.

- **Serializing with `TableBuilder` trails MessagePack on every shape, and
  MemoryPack on all but 8 characters of ASCII.** protobuf writes 6 shapes
  faster, of 8 to 42 characters of 3 bytes and of 31 with the last of 2
  bytes, in 0.78–0.96 of tafla's time, and FlatBuffers none.
  MessagePack writes every shape in 0.37–0.81 of tafla's time, and the
  fastest library in 0.37–0.70: tafla takes 2.53× and 2.67× MessagePack's
  time for 1,024 and 1,025 characters of ASCII, 2.47× for 15 characters
  with one of 4 bytes, 2.25× and 2.26× for 128 and 256 characters of
  ASCII, and 2.23× for 16 empty strings. `TableBuilder` allocates 2.9–4.9
  times the table's bytes, 50,736 bytes for a table of 16,512, as it
  doubles its bytes and copies the table into bytes of its length, where
  the libraries allocate about the message.
- **tafla-gen writes in 0.54–0.97 of `TableBuilder`'s time, but for 16
  empty strings, and still trails the faster of MessagePack and MemoryPack
  on every shape**, at 1.08–2.50 times its time. It writes 2 shapes faster
  than MessagePack, and 4 of ASCII faster than MemoryPack. It allocates the table
  alone, as they allocate about the message, so the difference is time
  spent: most for 16 empty strings, 170 ns to MessagePack's 68, where
  it's 1.12× `TableBuilder`, then short strings beyond ASCII, 2.12× for 15
  characters with one of 4 bytes and 1.72× for 8 with one of 2, and
  1.42–1.46× for 1,024 and 1,025 characters of ASCII. It counts each
  string's UTF-8 before encoding it, where MessagePack encodes into room
  for the most bytes that its characters can take, which may explain the
  long ASCII, which this suite doesn't measure apart.
- **Deserializing, tafla and tafla-gen take the same time**, within 0.94–1.01,
  and read faster than FlatBuffers, at 1.07–3.26 times their time, and
  protobuf, at 1.01–1.80 times, and than MessagePack on all but 4 shapes,
  where MessagePack takes 0.94–1.00 of their time. MemoryPack reads faster
  on 23 of the 29 shapes, most where `GetString()` changes how it decodes:
  - 342 characters of 3 bytes, of 1,026 bytes, in 6.95 µs, to tafla's
    10.58 µs, 1.52×. tafla reads 341 characters, 1,023 bytes, in 7.49 µs:
    its decode in two passes above 1,024 bytes takes 41% longer for 3
    bytes more a string.
  - 1,025 characters of ASCII, 1.30×, where tafla takes 27% longer than for
    1,024, which it reads within 2% of MemoryPack.
  - 128 characters of ASCII, 1.29×, 0.575 µs to MemoryPack's 0.444, where
    tafla reads 129 characters, as Latin-1, in 0.417 µs, faster than
    MemoryPack: its decode on the stack takes 1.38 times as long as the
    one of Latin-1 a byte later.
  - 16 empty strings, 120 ns to MemoryPack's 66, 1.81×, the fixed cost of
    reading a string, with the same allocation, of the array alone.
  - 42 and 43 characters of ASCII, 1.21× and 1.20×.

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

One full run on 2026-11-28, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with .NET 10.0.15 and the workstation GC, through the machine's benchmark
lock. It took 91 seconds. Other processes kept the 1-minute load average at
1.76 when it started and 2.23 when it ended, on the 10 cores. The median
round was within 5% of the fastest for 73 of the 81 variants' runs, with a
median of 2.1%. The 8 others were the reads of every string of the lists
of 10,000, which allocate up to 5.4 MB a call, at 5% to 12%, and 62% and
79% for the vector of strings' 256 characters of ASCII. The A/A pair agreed
within 2.1%, but for 10,000 × 16 chars of ASCII: deserialize, at 0.93×.

Fastest round in µs per call, its ratio to the vector of strings', and the
bytes that each call allocates:

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A | Allocated by [string], [Name] |
| --- | ---: | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.117 | 0.143 (1.22×) | 0.117 (1.00×) | 232 B, 416 B |
| 10 × 16 chars of ASCII: deserialize | 0.144 | 0.193 (1.34×) | 0.143 (0.99×) | 664 B, 664 B |
| 10 × 16 chars of ASCII: read the last string | 0.0192 | 0.0228 (1.19×) | 0.0195 (1.01×) | 56 B, 56 B |
| 10 × 256 chars of ASCII: serialize | 0.338 | 0.374 (1.11×) | 0.333 (0.98×) | 2,632 B, 2,816 B |
| 10 × 256 chars of ASCII: deserialize | 0.341 | 0.404 (1.19×) | 0.341 (1.00×) | 5,464 B, 5,464 B |
| 10 × 256 chars of ASCII: read the last string | 0.0382 | 0.0421 (1.10×) | 0.039 (1.02×) | 536 B, 536 B |
| 10 × 8 chars of 3 bytes: serialize | 0.236 | 0.234 (0.99×) | 0.24 (1.01×) | 312 B, 496 B |
| 10 × 8 chars of 3 bytes: deserialize | 0.269 | 0.321 (1.19×) | 0.269 (1.00×) | 504 B, 504 B |
| 10 × 8 chars of 3 bytes: read the last string | 0.0305 | 0.0351 (1.15×) | 0.0307 (1.01×) | 40 B, 40 B |
| 100 × 16 chars of ASCII: serialize | 1.1 | 1.34 (1.22×) | 1.09 (0.99×) | 2,032 B, 3,656 B |
| 100 × 16 chars of ASCII: deserialize | 1.31 | 1.73 (1.33×) | 1.3 (1.00×) | 6,424 B, 6,424 B |
| 100 × 16 chars of ASCII: read the last string | 0.0196 | 0.0234 (1.19×) | 0.0197 (1.01×) | 56 B, 56 B |
| 100 × 256 chars of ASCII: serialize | 3.18 | 3.47 (1.09×) | 3.14 (0.99×) | 26,032 B, 27,656 B |
| 100 × 256 chars of ASCII: deserialize | 3.36 | 3.94 (1.17×) | 3.39 (1.01×) | 54,424 B, 54,424 B |
| 100 × 256 chars of ASCII: read the last string | 0.0381 | 0.0424 (1.11×) | 0.0387 (1.02×) | 536 B, 536 B |
| 100 × 8 chars of 3 bytes: serialize | 1.83 | 2.16 (1.18×) | 1.84 (1.00×) | 2,832 B, 4,456 B |
| 100 × 8 chars of 3 bytes: deserialize | 2.57 | 2.92 (1.14×) | 2.55 (0.99×) | 4,824 B, 4,824 B |
| 100 × 8 chars of 3 bytes: read the last string | 0.0306 | 0.0348 (1.14×) | 0.0307 (1.00×) | 40 B, 40 B |
| 10,000 × 16 chars of ASCII: serialize | 119 | 144 (1.21×) | 117 (0.98×) | 200,032 B, 360,056 B |
| 10,000 × 16 chars of ASCII: deserialize | 148 | 184 (1.24×) | 138 (0.93×) | 640,024 B, 640,024 B |
| 10,000 × 16 chars of ASCII: read the last string | 0.0193 | 0.0231 (1.19×) | 0.0193 (1.00×) | 56 B, 56 B |
| 10,000 × 256 chars of ASCII: serialize | 431 | 463 (1.07×) | 428 (0.99×) | 2,600,032 B, 2,760,056 B |
| 10,000 × 256 chars of ASCII: deserialize | 326 | 388 (1.19×) | 329 (1.01×) | 5,440,024 B, 5,440,024 B |
| 10,000 × 256 chars of ASCII: read the last string | 0.0382 | 0.0425 (1.11×) | 0.0384 (1.00×) | 536 B, 536 B |
| 10,000 × 8 chars of 3 bytes: serialize | 191 | 225 (1.18×) | 189 (0.99×) | 280,032 B, 440,056 B |
| 10,000 × 8 chars of 3 bytes: deserialize | 270 | 301 (1.12×) | 269 (1.00×) | 480,024 B, 480,024 B |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.0303 | 0.0345 (1.14×) | 0.0301 (0.99×) | 40 B, 40 B |

- The vector of strings is written in 0.82–0.93 times the time of the
  vector of tables for lists of ASCII, and in 0.85–1.01 times for strings
  of 3 bytes, allocating only the table, where the vector of tables
  allocates the fields of each table too.
- Every string is read in 0.75–0.85 times the time for ASCII, and in
  0.84–0.90 times for strings of 3 bytes. Both layouts decode each string
  as `GetString()` decodes a string, in one pass up to 1,024 bytes, so the
  difference is the layout's: the vector of tables reads each table's
  header and its field's offset besides the string's ends. It weighs most
  beside the 16 characters of ASCII, which decode fastest.
- The last string is found in 0.84–0.91 times the time.
- Before PR 359 and the vector's decode in one pass, both layouts decoded
  each string in two passes, counting its characters first. Against that
  code, run on 2026-11-27, both read 256 characters of ASCII and 8 of 3
  bytes in 0.68–0.80 of the time, and 16 of ASCII in 0.93–1.00, and the
  ratios above moved by at most 0.05.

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
