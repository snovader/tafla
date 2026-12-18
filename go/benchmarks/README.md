# Benchmarks

`go run ./cmd/comparison` compares tafla's Go runtime,
`github.com/snovader/tafla/go`, with other Go libraries that encode small
tables and numeric columns. It runs the workloads of the TypeScript comparison
in `typescript/benchmarks/`, with the same values, so that the languages'
numbers compare. It's a module of its own, which requires the runtime from
`..`, so that the runtime's module needs none of the libraries. Run the
commands below from this directory. `go run ./cmd/strings` compares how the
same libraries write and read tables of strings, which [Strings](#strings)
describes, `go run ./cmd/lists` how tafla-gen's code writes and reads lists
of strings, which [Lists of strings](#lists-of-strings) describes, and
`go run ./cmd/nesting`
how `TableBuilder` writes tables nested in one another, which
[Nested tables](#nested-tables) describes.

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
`workloads/`, whose strings and columns share the bytes where a library reads
them in place, and are copies otherwise. Column `a` of each document is also
summed through each library's per-element accessor. `workloads/` ports the
TypeScript generator, so the inputs are the same values, which its test
checks against values that the TypeScript generator printed.

The document of 100,000 rows is also **serialized into reused bytes**, by
tafla-gen's `AppendBinary()`, into the capacity of bytes that the benchmark
keeps between calls, as long as the document. Its write into new bytes is
bound by the allocation of its 1.2 MB, which Go zeroes, or maps fresh from
the system, before the columns are copied into them, since Go has no public
allocation of bytes that it doesn't zero. Into reused bytes, the write is
the copy of the columns. The other libraries can write into reused bytes too, with FlatBuffers'
`Builder.Reset()`, protobuf's `MarshalOptions.MarshalAppend()` and
vtprotobuf's `MarshalToSizedBufferVT()`, but their codecs write into new
bytes, as their documentation's examples do, and this row times tafla-gen's
alone.

Four more groups time only tafla's bytes of the vector of nested tables and
of the array of structs, read in two ways: **read the last item**, which a
reader can find without reading the others, and **sum every item**. Each way
sums the three float32s of the items it reads as float64s, rather than
collecting items of its own, and `itemaccess/` holds them:

- **tafla** reads with `TableReader`'s getters by hand, finding fields with
  `Uint32Offsets()`, as the codec does: each item in place,
  from `Vector.GetInPlace()` of the last item or `Vector.ItemsInPlace()`, and
  `GetStructArray()`'s bytes.
- **tafla-gen** reads with the generated getters, `Items()`, which return
  views of the vector and of the array, whose `Get(i)` reads one item. It
  reads every item of the vector through its view's `All()`, each whole, with
  its generated `Fields()`, and every struct of the array at once, with its
  view's `Slice()`, which returns them in place where the bytes are aligned
  to them in memory, as they are here.
- **tafla-gen A/A** reads with the generated getters again, an A/A pair that
  shows the harness's noise.

Three groups, the **nested writes**, come after all the others and time only
tafla's writes of the documents of 100 and 100,000 rows and of the vector of
100 nested tables, in two ways that write the same bytes, which the tafla
codec in `codecs/tafla.go` holds:

- **in place** is the codec's `SerializeDocument()` or `SerializeList()`,
  which records each nested table among its parent's fields with
  `SetTableFunc()` or `SetVectorFunc()`. Each ratio compares with it.
- **separate builders**, `SerializeDocumentFromBuilders()` or
  `SerializeListFromBuilders()`, creates a `TableBuilder` for each nested
  table in each call, the document's columns or each item and its pair, and
  nests it in its parent with `SetTable()`, or nests the items, from a fresh
  `[]tafla.NestedTable`, with `SetVector()`.

They time a nested table with a builder of its own: one for the small
document, one beside the copies of the large document's columns, and 200 for
the vector, whose 100 items each hold a pair, with the slice of the items and
the copy of it that `SetVector()` keeps among each call's allocations. Before
timing, the comparison checks that the separate builders write the bytes
that are written in place, and that the tafla codec reads the inputs back
from them, with floats compared by their bits. No results of them are
published yet.

`go run ./cmd/encoding` prints each library's encoded sizes and what it does
with a truncated document, as the other comparisons do. The comparison prints
what each benchmark's call allocates too.

### What differs from TypeScript

- There are no `number[]` inputs. Go's columns are typed already.
- Only tafla's columns are read as slices of the bytes, with
  `ArrayView.Slice()`, which returns them in place when they're aligned on a
  little-endian host. FlatBuffers' Go code has no slice of a vector's
  elements but a vector of bytes, so it copies its columns element by
  element, as the Rust comparison's FlatBuffers does. protobuf decodes its
  columns into slices that move into the output.
- tafla's Go runtime has no `StructWriter` or `readUint32()`. The tafla codec
  writes the fixed-size record with `encoding/binary`, as tafla's README
  recommends for such records, and reads it with `TableReader`'s getters,
  which check each read's range. tafla-gen's struct writes and reads it with
  `encoding/binary`'s functions at fixed offsets, as the `encoding/binary`
  codec does.
- Every codec returns the bytes it wrote as a slice, which escapes to the
  heap, so even the fixed-size record allocates its 12 bytes, where Rust
  returns them in an array.
- `yarn bench`'s benchmarks of each getter and setter aren't ported. The
  tests' module has microbenchmarks of the runtime's hot paths in
  `tests/generated/bench_test.go`, which compare versions of the runtime
  with benchstat.

## Libraries

| Library                                     | Why it's comparable                                                                                                                       |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `github.com/snovader/tafla/go` (`..`)       | The reference that the others are compared with.                                                                                          |
| tafla-gen's code                            | tafla's tables, written and read by the code that tafla-gen generates.                                                                    |
| `github.com/google/flatbuffers` 26.12.11    | Zero-copy tables with offsets and vectors, like tafla.                                                                                    |
| `google.golang.org/protobuf` 1.36.12        | Go's protobuf, with packed repeated floats.                                                                                               |
| `github.com/planetscale/vtprotobuf` 0.6.0   | The same messages, written and read by generated code without reflection, which Go's projects that need speed use.                       |
| `github.com/vmihailenco/msgpack/v5` 5.4.1   | The most used MessagePack: a schemaless format, whose tables are maps with their keys.                                                    |
| `encoding/binary` (the standard library's)  | For the fixed-size record only: fields at fixed offsets, which tafla's README recommends writing and reading with the standard library. |

Each library is used as its documentation shows, and as the TypeScript
comparison uses its counterpart:

- **tafla** records nested tables in place among their parent builder's
  fields, with `SetTableFunc()` and `SetVectorFunc()`. The builders keep the
  columns and write each array in bulk into a table of its exact size.
  Readers check the document's version, return each read's error as it
  comes, as the runtime's examples do, find fields with
  `TableReader.Uint32Offsets()`, whose methods inline, since every table's
  offsets are uint32s, and read columns as `ArrayView`s, whose `Slice()`
  shares the bytes. The array of structs is written with `encoding/binary` into a slice, which the
  builder takes with `SetStructArray()`, and read from `GetStructArray()`'s
  bytes with `encoding/binary`.
- **tafla-gen** is the code that tafla-gen generates from `workloads.tafla`,
  in `generated/tafla/`. A message's `MarshalBinary()` writes it into bytes
  of its exact length, in one allocation, and lays out the fields whose sizes
  the schema fixes itself, as it lays out structs. The record, whose only
  other field is a string, it writes into the bytes that
  `tafla.AppendTable()` returns, without a sizer and a writer. The others it
  counts with a `TableSizer` and writes with a `TableWriter`, which take the
  document's first scalars together and each of the vector's items, a table
  of only such fields, whole. It reads the record, the document and each of
  the vector's items whole, with their generated `Fields()`, which shares
  strings and columns with the bytes, as tafla's readers do. It takes the
  workloads' types, as the other codecs do, so it collects the generated
  fields of the vector's items into a slice in each call, as the protobuf
  codecs collect their messages. The generated getters of the vector and of
  the array of structs return views, which read each item when it's asked for.
  The codec reads every item of the vector through its view's `All()`, and the
  structs of the array at once with its view's `Slice()`, which returns them
  in place where the bytes are aligned to them in memory, as they are here.
  Every suite has a copy of the schema; after changing them, regenerate the
  code as `rust/gen/README.md` describes.
- **FlatBuffers** builds each message with a new `Builder`, which starts
  empty and doubles as it grows, and each table with the functions that
  `flatc --go` generates from `schemas/workloads.fbs`, in `generated/fbs/`.
  Columns are written element by element, back to front, as the builder
  writes vectors, and so is the vector of structs. A message is the
  builder's bytes from `FinishedBytes()`, without a copy. Readers read the
  root with `GetRootAs…()`, and copy columns through their per-element
  accessors. Go's FlatBuffers has no verifier, so it reads untrusted bytes
  unchecked, and panics where they're truncated, as `cmd/encoding` shows,
  where the Rust and TypeScript comparisons verify each message.
- **protobuf** builds the messages that `protoc-gen-go` generates from
  `schemas/messages.proto`, in `generated/pb/`, from the input, and writes
  them with `proto.Marshal()`, which sizes the bytes first, and reads them
  with `proto.Unmarshal()`. Its messages hold their strings and repeated
  fields, so building one shares the input's columns, and the decoded
  columns move into the output. protobuf has no structs, so the array of
  them is a repeated message of the three floats, which protobuf writes as
  fixed32s.
- **vtprotobuf** writes and reads the same messages with the
  `MarshalVT()` and `UnmarshalVT()` that `protoc-gen-go-vtproto` generates
  beside them.
- **msgpack** packs the workloads' own types through reflection over their
  tags, with `msgpack.Marshal()`, which packs a struct as a map with its
  field names, as msgpackr packs an object, and reads them with
  `msgpack.Unmarshal()`. The array of structs packs each struct, and the
  table that holds them, as an array of its fields in order, without their
  names, as every language's MessagePack codec packs that fixed shape. It
  packs an `int64` and a `uint32` in their full width, where rmp-serde and
  msgpackr pack the smallest integer that holds the value, so its record and
  documents are a few bytes longer.
- **encoding/binary** writes the fixed-size record into 12 new bytes with
  `binary.LittleEndian`'s `PutUint32()`, and reads it with `Uint32()`.

A field that FlatBuffers or protobuf bytes leave out reads as nil, which
their codecs return as an error, since every workload has it.

## Method

`cmd/comparison` times each benchmark's variants, one per library, and an
A/A copy of the first, tafla's, or for the nested writes in place,
interleaved, in `harness/`: every round runs
each variant once, in an order that rotates, so that each variant takes each
position, and follows each other variant, equally often, as benk orders the
TypeScript suite's. Load from other processes then slows every variant
alike, and only for some rounds, and so does what a variant leaves to the
next. A round of a variant repeats its call for about 20 ms, counted from its
first calls and then again from its fastest of 3 warm-up rounds, and a
benchmark runs whole rotations of at least 30 rounds.

- Every variant has a timing loop of its own, a closure that calls its
  library's method, so that nothing is shared between their loops; Go has no
  JIT feedback to share. Each call goes through the codec's interface, an
  indirect call of about a nanosecond, which the variants share. The A/A copy
  that `Measure()` adds reuses the first variant's loop, the same machine
  code at the same addresses, so its ratio to the first shows the harness's
  noise within a process, and not what the placement of the code costs.
- Each round starts after a garbage collection, as `go test`'s benchmarks
  do, so that one variant's garbage isn't collected in another's round, and
  the collections that a variant's allocations cause within its round count
  as its own.
- Results are stored in package-level variables, so that the compiler can't
  leave a call out.
- After the rounds, the harness counts what each variant's calls allocate,
  from `runtime.MemStats`: the mallocs and the bytes they ask for, over the
  same number of calls as a round, the fewest of three samples, divided
  among them.
- Before timing, every benchmark checks that its codec reads back exactly
  what it wrote, with floats compared by their bits, and that it sums column
  `a` to the same bits. `go test ./...` runs `codecs/round_trip_test.go`,
  which checks every codec on every workload, and the nested writes' bytes,
  and the workloads' and the item reads' tests.

`go test -bench` would run one benchmark after another, so a burst of load
could slow one library's benchmark and not another's.

The commands print each variant's fastest round as they go, and with
`-json <path>` write every round to a file. The reporter that every
language's suites share, in `typescript/benchmarks/report/`, compares the
rounds with benk. It reports median times and paired per-round ratios by
default and the ratio of fastest rounds with `--lead fastest`. It gives the
range of each ratio across processes. A
process has one placement of the code and the heap, which all of its rounds
share, so the rounds of one process, and its A/A copy, can't show how a
ratio varies between processes: on 2026-12-13, in four processes, a ratio of
the comparison moved by a median of 2.8% between them, and by up to 19%.
[Reporting](../../typescript/benchmarks/README.md#reporting) describes the
reporter.

The published results below used the previous alternating harness and
selected fastest rounds across runs.
In four processes, the rotating order agreed with the alternating order:
their ratio was 1.000 at the median, and no benchmark took longer in one
order in every process.

## Running

Run each command through the reporter, from `typescript/`, which runs it in
5 processes, one after another, and prints the tables:

```sh
uptime
go -C ../go/benchmarks build -o /tmp/tafla-comparison ./cmd/comparison
yarn bench:report -- /tmp/tafla-comparison
go -C ../go/benchmarks run ./cmd/encoding
```

The full run takes about 10 minutes, 1 minute 50 seconds a process.
`--processes` sets the processes, and `--out` the directory that keeps their
runs, which `yarn bench:report` reports again from the files:

```sh
yarn bench:report --processes 3 --out runs -- /tmp/tafla-comparison -run 'document of 100,000 rows'
yarn bench:report runs/*.json
```

The nested writes run alone with `-run '^nested writes'`, after checking the
load, in 5 processes, since a ratio varies more between processes than
within one:

```sh
uptime
go -C ../go/benchmarks build -o /tmp/tafla-comparison ./cmd/comparison
yarn bench:report -- /tmp/tafla-comparison -run '^nested writes'
```

`-run` takes a regular expression of the benchmarks to run, `-rounds`,
`-warmup` and `-sample` change the method, and `-quick` runs every benchmark
briefly, to check that it works, as CI does. Building the command first
times the same binary in every process, rather than one that `go run`
builds for each.

After changing `schemas/`, regenerate the libraries' code, with `flatc` and
`protoc`, and `protoc-gen-go` and `protoc-gen-go-vtproto` from `go install`:

```sh
flatc --go -o generated schemas/workloads.fbs schemas/strings.fbs
protoc --proto_path=schemas --go_out=generated/pb --go_opt=paths=source_relative \
    --go-vtproto_out=generated/pb --go-vtproto_opt=paths=source_relative \
    --go-vtproto_opt=features=marshal+unmarshal+size schemas/messages.proto schemas/strings.proto
```

## Code checks

`gofmt`, `go vet` and `staticcheck` check the module, as they check the
runtime's. The libraries' generated code keeps their generators' style, which
they rather than this module would change.

## Limitations

- Only a little-endian host was timed. On a big-endian host, tafla's
  `Slice()` copies its columns, swapping their bytes.
- Only macOS's memory and Go's allocator were timed, which every library's
  allocations depend on, and Go's garbage collector, whose cost each
  variant's rounds include as their allocations cause it.
- FlatBuffers' builder starts empty and doubles by copying. A builder with
  the message's capacity, or reused with `Reset()`, would make writing
  cheaper, but the TypeScript comparison doesn't reuse its builder either.
- msgpack's reflection is slower than code generated for the types, as
  `tinylib/msgp` generates it, which the comparison leaves out, as it does
  MessagePack's other libraries.

## Results

One run sequence on 2026-12-15, of main at b56e210, on an Apple M2 Pro with
32 GB in macOS 27.0.1, with Go 1.27.5, through the machine's benchmark lock.
`cmd/comparison` ran four times, each process taking 1 minute 14 seconds,
interleaved with two runs of `cmd/strings` and two of `cmd/lists`, and each
process started once the 1-minute load average was under 3. Other processes
kept it between 2.40 and 3.07 at every process's start and end, on the 10
cores. The tables give each variant's fastest round of the four processes.
The median round was within 5% of the fastest for 302 of the 396 variants'
runs, and within 10% for 373, with a median of 2.2% and a largest of 18.7%,
tafla's read of the array of structs. The four processes' fastest rounds
agreed within 5% for 82 of the 99 variants and within 8% for 95. The other
four are reads and writes of the array of structs, which spread by up to
19.5% across processes, tafla-gen's read taking 0.164 to 0.196 µs. The A/A
pair agreed within 1.4% in every process.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark                                             | tafla   | tafla-gen        | flatbuffers       | protobuf         | vtprotobuf       | msgpack            | encoding/binary  |
| ----------------------------------------------------- | ------: | ---------------: | ----------------: | ---------------: | ---------------: | -----------------: | ---------------: |
| record: serialize                                     |  0.0712 |  0.0168 (0.236×) |    0.190 (2.669×) |  0.0845 (1.187×) |  0.0232 (0.326×) |     0.156 (2.191×) |                  |
| record: deserialize                                   |  0.0106 |  0.0147 (1.387×) |   0.0264 (2.491×) |  0.0898 (8.472×) |  0.0258 (2.434×) |     0.239 (22.55×) |                  |
| document of 100 rows: serialize                       |   0.250 |   0.180 (0.720×) |    1.737 (6.948×) |   0.742 (2.968×) |   0.623 (2.492×) |     5.469 (21.88×) |                  |
| document of 100 rows: deserialize                     |  0.0372 |  0.0452 (1.215×) |    1.376 (36.99×) |   0.897 (24.11×) |   0.922 (24.78×) |     8.175 (219.8×) |                  |
| document of 100 rows: sum a column per element        |  0.0718 |  0.0725 (1.010×) |    0.427 (5.947×) |   0.979 (13.64×) |   0.977 (13.61×) |     8.257 (115.0×) |                  |
| document of 100,000 rows: serialize                   |   43.10 |   42.73 (0.991×) |   1222.9 (28.37×) |   557.9 (12.94×) |   610.2 (14.16×) |    4835.0 (112.2×) |                  |
| document of 100,000 rows: deserialize                 |  0.0372 |  0.0452 (1.215×) | 1225.9 (32954.3×) | 662.7 (17814.5×) | 854.5 (22970.4×) | 7200.3 (193556.5×) |                  |
| document of 100,000 rows: sum a column per element    |   85.70 |   85.67 (1.000×) |    403.3 (4.706×) |   750.2 (8.754×) |   936.0 (10.92×) |    7240.8 (84.49×) |                  |
| document of 100,000 rows: serialize into reused bytes |         |            16.04 |                   |                  |                  |                    |                  |
| vector of 100 nested tables: serialize                |   4.250 |   0.562 (0.132×) |    5.794 (1.363×) |   7.242 (1.704×) |   3.810 (0.896×) |     9.961 (2.344×) |                  |
| vector of 100 nested tables: deserialize              |   0.839 |   0.637 (0.759×) |    2.244 (2.675×) |   8.880 (10.58×) |   4.100 (4.887×) |     15.23 (18.15×) |                  |
| array of 100 structs: serialize                       |   0.394 |   0.376 (0.954×) |    2.030 (5.152×) |   4.236 (10.75×) |   2.089 (5.302×) |     7.920 (20.10×) |                  |
| array of 100 structs: deserialize                     |   0.184 |   0.164 (0.891×) |    0.686 (3.728×) |   5.225 (28.40×) |   2.350 (12.77×) |     11.54 (62.72×) |                  |
| fixed-size record: serialize                          | 0.00864 | 0.00858 (0.993×) |    0.146 (16.90×) |  0.0640 (7.407×) |  0.0145 (1.678×) |     0.145 (16.78×) | 0.00885 (1.024×) |
| fixed-size record: deserialize                        | 0.00317 | 0.00197 (0.621×) |   0.0119 (3.754×) |  0.0604 (19.05×) |  0.0123 (3.880×) |     0.191 (60.25×) | 0.00191 (0.603×) |

- tafla reads a document in 37 ns, at 100 rows and at 100,000 alike, since
  its columns are slices of the bytes, and tafla-gen in 45 ns, reading it
  whole with its generated `Fields()`. FlatBuffers copies 100,000 rows'
  columns element by element in 1.23 ms, and protobuf, vtprotobuf and
  msgpack decode every element, in 0.66, 0.85 and 7.2 ms.
- tafla writes the large document in 43.1 µs and tafla-gen in 42.7 µs, both
  copying the columns whole into a table of its exact length, against 0.56
  to 4.8 ms for the libraries that write each element. Into reused bytes,
  tafla-gen writes it in 16.0 µs, without allocating, so the other 27 µs of
  its write into new bytes go to allocating the 1.2 MB, which Go zeroes or
  maps fresh from the system, and to the garbage collection that it causes.
- Summing the 100,000 floats takes tafla and tafla-gen 86 µs, bound by the
  additions. FlatBuffers' accessor takes 403 µs, since it looks up the
  column in the table's vtable at every element. protobuf, vtprotobuf and
  msgpack decode the whole document first.
- tafla-gen writes the record fastest, in 16.8 ns, against vtprotobuf's
  23 ns, tafla's builder's 71 ns and protobuf's 85 ns. It lays out the
  record's fields at positions that the generator works out, in the bytes
  that `AppendTable()` returns, without a sizer and a writer, and allocates
  only those 64 bytes, as vtprotobuf allocates its 48. tafla reads the
  record fastest, in 10.6 ns, finding its fields with `Uint32Offsets()`,
  whose methods inline, and tafla-gen in 14.7 ns, whole with `Fields()`,
  against FlatBuffers' 26 ns and vtprotobuf's 26 ns, with an allocation of
  its string.
- The vector of 100 nested tables is the shape that tafla's builders handle
  worst, as in the other languages. The `tafla` codec records the items in
  place, in 4.3 µs and 5 allocations, where a builder for each item and
  each item's pair took 9.9 µs and 204 allocations, in c43286c's comparison
  on 2026-11-14. vtprotobuf takes 3.8 µs, FlatBuffers 5.8 µs and protobuf
  7.2 µs. tafla-gen writes it fastest, in 0.56 µs and 2 allocations: the
  table's bytes, and the slice of the items' generated fields that the codec
  collects from the workload's. Each item is a table of only fixed-size
  fields, which the generated code writes whole, at positions that the
  generator works out. tafla-gen reads it fastest too, in 0.64 µs, each item
  whole through its getter's view, against tafla's 0.84 µs, FlatBuffers'
  2.24 µs and vtprotobuf's 4.1 µs.
- tafla writes the 100 structs in 0.39 µs and tafla-gen in 0.38 µs, against
  4.3 and 0.56 µs for the same items as nested tables. tafla reads them in
  0.18 µs, with `encoding/binary` from `GetStructArray()`'s bytes, and
  tafla-gen in 0.16 µs, from its view's `Slice()`, which returns the structs
  in place. FlatBuffers writes its vector of structs in 2.0 µs and reads it
  in 0.69 µs. protobuf and vtprotobuf write and read a message for each
  struct, in 2.1 to 5.2 µs.
- tafla's and tafla-gen's writes and reads of the structs, and tafla-gen's
  write of the vector, are 11 to 32% slower here than in the comparison at
  0529dbd, and spread most across processes. In a locked A/B of only these
  two workloads, three processes each of 0529dbd and b56e210 interleaved,
  the two commits took the same time within 3%: 0.32 and 0.29 µs for the
  writes of the structs, 0.14 and 0.12 µs for their reads, and 0.47 µs for
  tafla-gen's write of the vector. In the whole suite's processes, these
  rows take longer, by an amount that varies from process to process.
- tafla, tafla-gen and `encoding/binary` write the fixed-size record in 8.6
  to 8.9 ns, with the same calls, most of it the allocation of its 12 bytes.
  Reading it takes `encoding/binary` 1.9 ns, tafla-gen 2.0 ns and tafla's
  `TableReader` getters 3.2 ns, which return an error for each read.

Bytes allocated per call, and the allocations that ask for them, on average
over the calls where they don't all allocate alike, from the first process:

| Benchmark                                             | tafla         | tafla-gen        | flatbuffers    | protobuf      | vtprotobuf    | msgpack          | encoding/binary |
| ----------------------------------------------------- | ------------: | ---------------: | -------------: | ------------: | ------------: | ---------------: | --------------: |
| record: serialize                                     |       256 (2) |           64 (1) |        392 (8) |       128 (2) |        48 (1) |          160 (3) |                 |
| record: deserialize                                   |         0 (0) |            0 (0) |         16 (1) |        96 (2) |        16 (1) |          112 (3) |                 |
| document of 100 rows: serialize                       |     1,856 (3) |        1,408 (1) |     7,160 (17) |     1,488 (3) |     1,280 (1) |        4,193 (8) |                 |
| document of 100 rows: deserialize                     |         0 (0) |            0 (0) |      1,296 (5) |     1,472 (6) |     1,392 (5) |       2,889 (18) |                 |
| document of 100 rows: sum a column per element        |         0 (0) |            0 (0) |         32 (1) |     1,472 (6) |     1,392 (5) |       2,889 (18) |                 |
| document of 100,000 rows: serialize                   | 1,204,672 (3) | 1,204,225 (1.01) | 7,149,306 (37) | 1,188,048 (3) | 1,187,840 (1) | 4,195,136 (19.5) |                 |
| document of 100,000 rows: deserialize                 |         0 (0) |            0 (0) |  1,204,272 (5) | 1,204,448 (6) | 1,204,368 (5) |   2,409,652 (20) |                 |
| document of 100,000 rows: sum a column per element    |         0 (0) |            0 (0) |         32 (1) | 1,204,448 (6) | 1,204,368 (5) |   2,409,652 (20) |                 |
| document of 100,000 rows: serialize into reused bytes |               |            0 (0) |                |               |               |                  |                 |
| vector of 100 nested tables: serialize                |    17,344 (5) |        4,736 (2) |    14,368 (19) |  14,208 (203) |  14,144 (202) |        8,201 (9) |                 |
| vector of 100 nested tables: deserialize              |     1,280 (1) |        1,280 (1) |      1,280 (1) |  14,712 (210) |  14,648 (209) |        2,705 (7) |                 |
| array of 100 structs: serialize                       |     2,656 (3) |        2,560 (2) |     7,040 (16) |   9,152 (103) |   9,088 (102) |        5,385 (9) |                 |
| array of 100 structs: deserialize                     |     1,280 (1) |        1,280 (1) |      1,280 (1) |   9,912 (110) |   9,848 (109) |      6,409 (109) |                 |
| fixed-size record: serialize                          |        16 (1) |           16 (1) |        200 (6) |        80 (2) |        16 (1) |          128 (3) |          16 (1) |
| fixed-size record: deserialize                        |         0 (0) |            0 (0) |          0 (0) |        64 (1) |         0 (0) |           64 (2) |           0 (0) |

The `tafla` codec allocates the builder and the table's bytes, and what the
builder needs to record nested tables in place: 5 allocations for the
vector's 200 tables. tafla-gen allocates only the table's bytes, and the
slices of generated fields or structs that its codec collects from the
workloads' types, and nothing into reused bytes. Neither allocates to read
the record or a document: strings and columns share the bytes.

`go run ./cmd/encoding` printed:

```
Encoded size (bytes)
                        record     doc 100  doc 100000      vector     structs       fixed
  tafla                     60        1296     1200096        3208        1208          12
  tafla-gen                 60        1296     1200096        3208        1208          12
  flatbuffers               72        1328     1200128        2832        1224          32
  protobuf                  47        1243     1187503        1900        1700          16
  vtprotobuf                47        1243     1187503        1900        1700          16
  msgpack                   57        1577     1500083        3510        1604          24
  encoding/binary                                                                       12

Truncated document of 100000 rows: deserialize()
  tafla             600048 B  returned an error: tafla: read exceeds the supplied bytes: 400000 bytes at 400092 of 600048
  tafla                 24 B  returned an error: tafla: read exceeds the supplied bytes: 8 bytes at 24 of 24
  tafla-gen         600048 B  returned an error: tafla: read exceeds the supplied bytes: 400000 bytes at 400092 of 600048
  tafla-gen             24 B  returned an error: tafla: read exceeds the supplied bytes: 8 bytes at 24 of 24
  flatbuffers       600064 B  panicked: runtime error: slice bounds out of range [800100:600064]
  flatbuffers           24 B  panicked: runtime error: index out of range [3] with length 0
  protobuf          593751 B  returned an error: proto: cannot parse invalid wire-format data
  protobuf              24 B  returned an error: proto: cannot parse invalid wire-format data
  vtprotobuf        593751 B  returned an error: unexpected EOF
  vtprotobuf            24 B  returned an error: unexpected EOF
  msgpack           750041 B  returned an error: EOF
  msgpack               24 B  returned an error: EOF
```

The sizes of tafla, FlatBuffers and protobuf are the other languages'.
msgpack packs a `uint32` and an `int64` in their full width, so its documents
are a few bytes longer than rmp-serde's in Rust. tafla, protobuf, vtprotobuf
and msgpack reject the truncated document with an error. FlatBuffers' Go
module has no verifier, so its reader panics on the truncated bytes, which
untrusted input could cause.

### Reading items through views

The four groups that read tafla's items, from the same processes.

Fastest round in µs, and its ratio to `TableReader`'s by hand:

| Benchmark                                       | tafla   | tafla-gen        | tafla-gen A/A    |
| ----------------------------------------------- | ------: | ---------------: | ---------------: |
| vector of 100 nested tables: read the last item |  0.0182 |  0.0194 (1.066×) |  0.0194 (1.066×) |
| vector of 100 nested tables: sum every item     |   0.653 |   0.509 (0.779×) |   0.510 (0.781×) |
| array of 100 structs: read the last item        | 0.00640 | 0.00699 (1.092×) | 0.00699 (1.092×) |
| array of 100 structs: sum every item            |   0.110 |  0.0684 (0.622×) |  0.0685 (0.623×) |

None of them allocates.

- tafla-gen's view sums every item of the vector in 0.51 µs with `All()`,
  against 0.65 µs by hand. Each item's generated `Fields()` reads its four
  offsets straight from the item's bytes, at the slots that the generator
  knows, with one check of each position's range and a checked path behind
  it, where the hand-written loop finds each field with `Uint32Offsets()`'s
  `FieldOffset()` and reads it with a getter that returns its error. The
  last item alone is read faster by hand, in 18.2 ns, against 19.4 ns
  through the view's `Get()`.
- The view of the array of structs returns the last struct by value in
  7.0 ns, against 6.4 ns by hand, and its `Slice()` returns every struct in
  place, which it sums in 68 ns, against 110 ns by hand with
  `encoding/binary`.

## Strings

`go run ./cmd/strings` compares how tafla and the comparison's other
libraries write and read strings, as the TypeScript, Rust, Java and C++
strings suites do. The comparison's workloads hold one string, of 16 bytes of
ASCII. Each table here holds 16 distinct strings of one shape and nothing
else, so that a call spends most of its time on their UTF-8. By the length of
each string, they are:

- 16 empty strings, which time what a call takes without any: the table, its
  offsets and lengths, and the library's own work
- 8, 16, 32, 33, 64, 256 and 1,024 characters of ASCII
- 8 characters with one of 2 bytes, 16 with two of 2 bytes, 15 with one of 4
  bytes, and 8, 32 and 256 characters of 3 bytes
- 31 and 33 characters with the last of 2 bytes
- 255 characters with the first of 2 bytes, and with the last, 256 bytes in
  all, which part a check that skips ASCII before it checks UTF-8, as tafla's
  readers do for strings of up to 256 bytes, from one that checks every
  character

The characters of 2 bytes are Latin-1 letters, those of 3 bytes CJK
ideographs, and those of 4 bytes emoji. `stringtables/` ports the TypeScript
suite's generator, `typescript/benchmarks/strings/shapes.ts`, with its seeds,
its alphabets and its lengths in characters, so that the shapes hold the
same bytes, and its test checks every shape against a hash of the bytes that
the TypeScript generator made of it. The two shapes of 255 characters are
the Rust and C++ suites', with their seeds and strings. The generator is the
comparison's `workloads.Xorshift`, which the lists of strings share.

tafla's `GetString()` checks a string of up to 256 bytes for ASCII two words
at a time, with `asciiPrefix()`, and checks the rest from the part of 16
bytes, or the word, in which it finds a byte that isn't ASCII. A rest of 16
bytes or more, and every string longer than 256 bytes, whole, it checks with
`validBlocks()`, 16 bytes at a time, with NEON on arm64 and SSSE3 on amd64,
by John Keiser's and Daniel Lemire's algorithm. A shorter rest it checks
with `utf8.Valid()`, which is scalar Go: it skips ASCII up to four words at
a time, and checks every other character on its own, with a lookup of its
first byte.

Each library writes the 16 strings as it would an array of them, except
tafla, whose string fields the suite times, rather than a vector of strings,
which [Lists of strings](#lists-of-strings) times:

- **tafla** writes a table of 16 string fields with a `TableBuilder`'s
  `SetString()`, and reads each with `TableReader.GetString()`, finding it
  with `Uint32Offsets()`, as the comparison's codec reads the record. Its
  strings share the bytes. The harness adds **tafla A/A**, the same codec
  again, an A/A pair that shows the harness's noise.
- **tafla-gen**'s code of `strings.tafla`, in `generated/strings/`, writes
  the same table from its generated fields, which the codec creates in each
  call, with `MarshalBinary()`, which counts it with a `TableSizer` and writes
  it with a `TableWriter` into bytes of its exact length, and reads it whole,
  with the generated `Fields()`, which reads each string as `GetString()`
  does. `strings.tafla` is a copy of the other strings suites' schema. Both
  write the same bytes, which the tests check.
- **FlatBuffers** writes a vector of strings with `CreateString()`, from a
  new `Builder`, with the functions that `flatc --go` generates from
  `schemas/strings.fbs`, `table Strings { items: [string]; }`, and reads each
  string's bytes from the vector's accessor, which it copies into a string.
  Go's FlatBuffers has no verifier, and doesn't check UTF-8.
- **protobuf** writes a repeated string, from `schemas/strings.proto`,
  `message Strings { repeated string items = 1; }`, whose message holds a
  slice of the input's strings, with `proto.Marshal()`, and reads it with
  `proto.Unmarshal()`, which copies each string. It checks every string as
  UTF-8 with `utf8.ValidString()` as it writes it, and again as it reads it,
  as proto3 requires.
- **vtprotobuf** writes and reads the same message with the `MarshalVT()` and
  `UnmarshalVT()` that `protoc-gen-go-vtproto` generates, which copy each
  string as they read it, and check none.
- **msgpack** packs the strings as an array with `msgpack.Marshal()` of a
  slice of them, and unpacks them into a slice with `msgpack.Unmarshal()`,
  which copies each string without checking it. The library packs and
  unpacks a slice of strings directly, and an array of them a string at a
  time through reflection, which took 0.15 µs longer to pack 16 strings.
  Unpacked into an array of 16, it would also leave the strings that the
  bytes lack empty, without an error.

Each read returns the 16 strings in an array of strings, sharing tafla's
bytes and copied by the others. Before timing, every codec must read back
every string, which the tests check too, as they check that FlatBuffers',
protobuf's, vtprotobuf's and msgpack's codecs fail for bytes of 15 strings.
A tafla table doesn't hold the number of its fields, which its schema gives,
so tafla's codecs read a table of 15 strings as they read any other bytes.
The method is the comparison's, with its harness and its options, and the
reporter prints the comparison's tables. The command prints each shape's
encoded size, which the reporter passes to stderr.

```sh
uptime
go -C ../go/benchmarks build -o /tmp/tafla-strings ./cmd/strings
yarn bench:report -- /tmp/tafla-strings
yarn bench:report -- /tmp/tafla-strings -run '× 256 chars'
```

`-quick` runs every benchmark briefly, as CI does.

### Limits of the comparison

- The libraries check UTF-8 differently: tafla and protobuf check every
  string they read, protobuf with `utf8.ValidString()` and tafla with
  `asciiPrefix()` and then `validBlocks()` or `utf8.Valid()`, and
  FlatBuffers, vtprotobuf and msgpack check none, so their reads of strings
  that aren't ASCII copy them without a check. protobuf checks every string
  as it writes it too, and the others write their input as it is.
- tafla's strings share the bytes, so they hold them for as long as they're
  kept, and the other libraries copy each string into an allocation of its
  own, which Go's garbage collector frees within the rounds that cause it.
- Only an Apple M2 Pro was timed, with Go's allocator and garbage
  collector on macOS.

### Results

Two runs of `cmd/strings` on 2026-12-15, of main at b56e210, on an Apple M2
Pro with 32 GB in macOS 27.0.1, with Go 1.27.5, in the comparison's run
sequence, through the machine's benchmark lock. Each took 3 minutes 9
seconds, and the 1-minute load average was between 2.78 and 2.90 at their
starts and ends, on the 10 cores. The tables give each variant's fastest
round of the two runs. The median round was within 5% of the fastest for
464 of the 504 variants' runs, and within 10% for 484, with a median of
2.1% and a largest of 16.7%, FlatBuffers' write of 255 characters with the
last of 2 bytes. The two runs' fastest rounds agreed within 5% for 235 of
the 252 variants, and within 11.4% for all, the writes of strings of 255
and 256 characters spreading the most. The A/A pair agreed within
0.982–1.089 in one run, its largest difference in a write of 255
characters, and within 0.992–1.021 in the other.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark | tafla | tafla-gen | flatbuffers | protobuf | vtprotobuf | msgpack | tafla A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 × empty: serialize | 0.253 | 0.136 (0.538×) | 0.481 (1.901×) | 0.154 (0.609×) | 0.0640 (0.253×) | 0.175 (0.692×) | 0.254 (1.004×) |
| 16 × empty: deserialize | 0.112 | 0.124 (1.107×) | 0.139 (1.241×) | 0.350 (3.125×) | 0.214 (1.911×) | 0.217 (1.938×) | 0.112 (1.000×) |
| 16 × 8 chars of ASCII: serialize | 0.267 | 0.152 (0.569×) | 0.574 (2.150×) | 0.256 (0.959×) | 0.0868 (0.325×) | 0.267 (1.000×) | 0.267 (1.000×) |
| 16 × 8 chars of ASCII: deserialize | 0.105 | 0.119 (1.133×) | 0.236 (2.248×) | 0.551 (5.248×) | 0.319 (3.038×) | 0.435 (4.143×) | 0.107 (1.019×) |
| 16 × 8 chars, one of 2 bytes: serialize | 0.273 | 0.154 (0.564×) | 0.546 (2.000×) | 0.275 (1.007×) | 0.0920 (0.337×) | 0.268 (0.982×) | 0.273 (1.000×) |
| 16 × 8 chars, one of 2 bytes: deserialize | 0.221 | 0.228 (1.032×) | 0.270 (1.222×) | 0.605 (2.738×) | 0.346 (1.566×) | 0.465 (2.104×) | 0.219 (0.991×) |
| 16 × 8 chars of 3 bytes: serialize | 0.288 | 0.170 (0.590×) | 0.765 (2.656×) | 0.373 (1.295×) | 0.107 (0.372×) | 0.319 (1.108×) | 0.288 (1.000×) |
| 16 × 8 chars of 3 bytes: deserialize | 0.177 | 0.193 (1.090×) | 0.260 (1.469×) | 0.675 (3.814×) | 0.336 (1.898×) | 0.459 (2.593×) | 0.177 (1.000×) |
| 16 × 16 chars, two of 2 bytes: serialize | 0.283 | 0.165 (0.583×) | 0.506 (1.788×) | 0.423 (1.495×) | 0.0969 (0.342×) | 0.336 (1.187×) | 0.283 (1.000×) |
| 16 × 16 chars, two of 2 bytes: deserialize | 0.177 | 0.194 (1.096×) | 0.262 (1.480×) | 0.735 (4.153×) | 0.336 (1.898×) | 0.462 (2.610×) | 0.177 (1.000×) |
| 16 × 15 chars, one of 4 bytes: serialize | 0.282 | 0.164 (0.582×) | 0.507 (1.798×) | 0.405 (1.436×) | 0.0965 (0.342×) | 0.332 (1.177×) | 0.281 (0.996×) |
| 16 × 15 chars, one of 4 bytes: deserialize | 0.177 | 0.193 (1.090×) | 0.261 (1.475×) | 0.716 (4.045×) | 0.338 (1.910×) | 0.463 (2.616×) | 0.178 (1.006×) |
| 16 × 16 chars of ASCII: serialize | 0.283 | 0.162 (0.572×) | 0.557 (1.968×) | 0.277 (0.979×) | 0.0976 (0.345×) | 0.334 (1.180×) | 0.282 (0.996×) |
| 16 × 16 chars of ASCII: deserialize | 0.109 | 0.120 (1.101×) | 0.251 (2.303×) | 0.573 (5.257×) | 0.330 (3.028×) | 0.447 (4.101×) | 0.109 (1.000×) |
| 16 × 31 chars, last of 2 bytes: serialize | 0.301 | 0.179 (0.595×) | 0.747 (2.482×) | 0.303 (1.007×) | 0.113 (0.375×) | 0.503 (1.671×) | 0.302 (1.003×) |
| 16 × 31 chars, last of 2 bytes: deserialize | 0.167 | 0.183 (1.096×) | 0.269 (1.611×) | 0.607 (3.635×) | 0.349 (2.090×) | 0.506 (3.030×) | 0.166 (0.994×) |
| 16 × 32 chars of ASCII: serialize | 0.301 | 0.180 (0.598×) | 0.744 (2.472×) | 0.300 (0.997×) | 0.114 (0.379×) | 0.504 (1.674×) | 0.300 (0.997×) |
| 16 × 32 chars of ASCII: deserialize | 0.114 | 0.123 (1.079×) | 0.267 (2.342×) | 0.601 (5.272×) | 0.348 (3.053×) | 0.505 (4.430×) | 0.114 (1.000×) |
| 16 × 32 chars of 3 bytes: serialize | 0.371 | 0.260 (0.701×) | 1.101 (2.968×) | 1.036 (2.792×) | 0.207 (0.558×) | 0.694 (1.871×) | 0.370 (0.997×) |
| 16 × 32 chars of 3 bytes: deserialize | 0.259 | 0.268 (1.035×) | 0.376 (1.452×) | 1.432 (5.529×) | 0.459 (1.772×) | 0.618 (2.386×) | 0.259 (1.000×) |
| 16 × 33 chars of ASCII: serialize | 0.303 | 0.186 (0.614×) | 0.720 (2.376×) | 0.313 (1.033×) | 0.118 (0.389×) | 0.501 (1.653×) | 0.306 (1.010×) |
| 16 × 33 chars of ASCII: deserialize | 0.127 | 0.137 (1.079×) | 0.291 (2.291×) | 0.632 (4.976×) | 0.367 (2.890×) | 0.526 (4.142×) | 0.127 (1.000×) |
| 16 × 33 chars, last of 2 bytes: serialize | 0.309 | 0.188 (0.608×) | 0.702 (2.272×) | 0.325 (1.052×) | 0.118 (0.382×) | 0.493 (1.595×) | 0.310 (1.003×) |
| 16 × 33 chars, last of 2 bytes: deserialize | 0.160 | 0.176 (1.100×) | 0.290 (1.812×) | 0.650 (4.062×) | 0.366 (2.288×) | 0.526 (3.288×) | 0.159 (0.994×) |
| 16 × 64 chars of ASCII: serialize | 0.341 | 0.218 (0.639×) | 1.085 (3.182×) | 0.348 (1.021×) | 0.160 (0.469×) | 0.689 (2.021×) | 0.340 (0.997×) |
| 16 × 64 chars of ASCII: deserialize | 0.132 | 0.144 (1.091×) | 0.305 (2.311×) | 0.649 (4.917×) | 0.386 (2.924×) | 0.542 (4.106×) | 0.132 (1.000×) |
| 16 × 256 chars of ASCII: serialize | 0.588 | 0.497 (0.845×) | 2.939 (4.998×) | 0.636 (1.082×) | 0.447 (0.760×) | 1.115 (1.896×) | 0.591 (1.005×) |
| 16 × 256 chars of ASCII: deserialize | 0.190 | 0.207 (1.089×) | 0.596 (3.137×) | 0.975 (5.132×) | 0.674 (3.547×) | 0.961 (5.058×) | 0.191 (1.005×) |
| 16 × 255 chars, first of 2 bytes: serialize | 0.603 | 0.505 (0.837×) | 2.909 (4.824×) | 0.629 (1.043×) | 0.444 (0.736×) | 1.118 (1.854×) | 0.599 (0.993×) |
| 16 × 255 chars, first of 2 bytes: deserialize | 0.270 | 0.275 (1.019×) | 0.594 (2.200×) | 0.974 (3.607×) | 0.666 (2.467×) | 0.970 (3.593×) | 0.269 (0.996×) |
| 16 × 255 chars, last of 2 bytes: serialize | 0.598 | 0.507 (0.848×) | 2.880 (4.816×) | 0.640 (1.070×) | 0.474 (0.793×) | 1.205 (2.015×) | 0.645 (1.079×) |
| 16 × 255 chars, last of 2 bytes: deserialize | 0.238 | 0.248 (1.042×) | 0.596 (2.504×) | 0.973 (4.088×) | 0.672 (2.824×) | 0.964 (4.050×) | 0.238 (1.000×) |
| 16 × 256 chars of 3 bytes: serialize | 1.277 | 1.164 (0.912×) | 5.370 (4.205×) | 7.132 (5.585×) | 1.115 (0.873×) | 3.110 (2.435×) | 1.280 (1.002×) |
| 16 × 256 chars of 3 bytes: deserialize | 1.129 | 1.142 (1.012×) | 1.381 (1.223×) | 7.646 (6.772×) | 1.456 (1.290×) | 1.748 (1.548×) | 1.130 (1.001×) |
| 16 × 1,024 chars of ASCII: serialize | 1.729 | 1.563 (0.904×) | 10.90 (6.304×) | 1.836 (1.062×) | 1.497 (0.866×) | 3.757 (2.173×) | 1.742 (1.008×) |
| 16 × 1,024 chars of ASCII: deserialize | 0.358 | 0.367 (1.025×) | 1.733 (4.841×) | 2.238 (6.251×) | 1.771 (4.947×) | 2.157 (6.025×) | 0.358 (1.000×) |

- tafla reads every shape fastest. Its strings share the bytes, and the
  other libraries take 1.22–6.8 times its time, copying each string. tafla
  reads ASCII in 0.11–0.36 µs, 2.2–6.3 times faster than the others, since
  `asciiPrefix()` checks strings of up to 256 bytes two words at a time.
  tafla-gen's `Fields()` takes 1.01–1.13 times tafla's time.
- `validBlocks()` checks strings that aren't ASCII about as fast as the
  libraries that don't check them copy them. 256 characters of 3 bytes take
  tafla 1.13 µs, about 0.08 ns a byte, against FlatBuffers' 1.38 µs,
  vtprotobuf's 1.46 µs and msgpack's 1.75 µs, which copy them unchecked, and
  protobuf's 7.6 µs, which checks them with `utf8.ValidString()`. 32 of them
  take tafla 0.26 µs, against FlatBuffers' 0.38 µs, vtprotobuf's 0.46 µs and
  msgpack's 0.62 µs.
- 16 characters with two of 2 bytes, 15 with one of 4 bytes and 8 of 3
  bytes take tafla 0.18 µs alike, which `validBlocks()` checks from their
  first 16 bytes, against FlatBuffers' 0.26 µs, vtprotobuf's 0.34 µs and
  msgpack's 0.46 µs.
- A single character of 2 bytes costs a read 2–7 ns a string over the time
  of the ASCII shape of its length. In 8 characters, 9 bytes, which
  `utf8.Valid()` checks, it costs 7 ns, and so they take tafla longer than
  8 characters of 3 bytes, 24 bytes, which `validBlocks()` checks. In the
  longer strings, which `validBlocks()` checks from the part of 16 bytes
  where `asciiPrefix()` finds the character, it costs 3 ns as the last of
  31, 2 ns as the last of 33, and 5 and 3 ns as the first and the last of
  255.
- tafla-gen writes every shape in 0.54–0.91 times the time of tafla's
  `TableBuilder`, which allocates the builder and its fields besides the
  table: 704 bytes in 3 allocations for 16 empty strings, against
  tafla-gen's 128 in one. vtprotobuf writes short strings fastest: 16 empty
  strings in 64 ns, against tafla-gen's 136 ns and `TableBuilder`'s 253 ns,
  and 16 strings of 8 characters of ASCII in 87 ns, against 152 and 267 ns.
  The gap narrows as copying the strings takes over: 256 characters of
  ASCII take vtprotobuf 0.45 µs and tafla-gen 0.50 µs, and 1,024 take them
  1.50 and 1.56 µs.
- msgpack writes 16 empty strings in 175 ns, 0.69 of `TableBuilder`'s time
  and 1.29 times tafla-gen's, and 8 characters in `TableBuilder`'s time. It
  trails both from there, at 1.1–2.4 times `TableBuilder`'s time, as its
  buffer grows: 8 allocations for 256 characters and more.
- protobuf checks every string as it writes it, so it writes 256 characters
  of 3 bytes in 7.1 µs, against 1.1–1.3 µs for tafla and vtprotobuf.
  FlatBuffers' builder starts empty and doubles, so it writes 1,024
  characters of ASCII in 10.9 µs, against tafla's 1.7 µs.

Bytes allocated per call, and the allocations that ask for them, from the
first run:

| Benchmark | tafla | tafla-gen | flatbuffers | protobuf | vtprotobuf | msgpack | tafla A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 × empty: serialize | 704 (3) | 128 (1) | 768 (10) | 96 (2) | 32 (1) | 136 (3) | 704 (3) |
| 16 × empty: deserialize | 0 (0) | 0 (0) | 0 (0) | 560 (6) | 496 (5) | 328 (3) | 0 (0) |
| 16 × 8 chars of ASCII: serialize | 832 (3) | 256 (1) | 1,536 (12) | 224 (2) | 160 (1) | 520 (5) | 832 (3) |
| 16 × 8 chars of ASCII: deserialize | 0 (0) | 0 (0) | 128 (16) | 688 (22) | 624 (21) | 456 (19) | 0 (0) |
| 16 × 8 chars, one of 2 bytes: serialize | 864 (3) | 288 (1) | 1,536 (12) | 240 (2) | 176 (1) | 520 (5) | 864 (3) |
| 16 × 8 chars, one of 2 bytes: deserialize | 0 (0) | 0 (0) | 256 (16) | 816 (22) | 752 (21) | 584 (19) | 0 (0) |
| 16 × 8 chars of 3 bytes: serialize | 1,088 (3) | 512 (1) | 3,328 (14) | 480 (2) | 416 (1) | 1,032 (6) | 1,088 (3) |
| 16 × 8 chars of 3 bytes: deserialize | 0 (0) | 0 (0) | 384 (16) | 944 (22) | 880 (21) | 712 (19) | 0 (0) |
| 16 × 16 chars, two of 2 bytes: serialize | 992 (3) | 416 (1) | 1,536 (12) | 384 (2) | 320 (1) | 1,032 (6) | 992 (3) |
| 16 × 16 chars, two of 2 bytes: deserialize | 0 (0) | 0 (0) | 384 (16) | 944 (22) | 880 (21) | 712 (19) | 0 (0) |
| 16 × 15 chars, one of 4 bytes: serialize | 992 (3) | 416 (1) | 1,536 (12) | 384 (2) | 320 (1) | 1,032 (6) | 992 (3) |
| 16 × 15 chars, one of 4 bytes: deserialize | 0 (0) | 0 (0) | 384 (16) | 944 (22) | 880 (21) | 712 (19) | 0 (0) |
| 16 × 16 chars of ASCII: serialize | 960 (3) | 384 (1) | 1,536 (12) | 352 (2) | 288 (1) | 1,032 (6) | 960 (3) |
| 16 × 16 chars of ASCII: deserialize | 0 (0) | 0 (0) | 256 (16) | 816 (22) | 752 (21) | 584 (19) | 0 (0) |
| 16 × 31 chars, last of 2 bytes: serialize | 1,216 (3) | 640 (1) | 3,328 (14) | 640 (2) | 576 (1) | 2,057 (7) | 1,216 (3) |
| 16 × 31 chars, last of 2 bytes: deserialize | 0 (0) | 0 (0) | 512 (16) | 1,072 (22) | 1,008 (21) | 840 (19) | 0 (0) |
| 16 × 32 chars of ASCII: serialize | 1,216 (3) | 640 (1) | 3,328 (14) | 640 (2) | 576 (1) | 2,057 (7) | 1,216 (3) |
| 16 × 32 chars of ASCII: deserialize | 0 (0) | 0 (0) | 512 (16) | 1,072 (22) | 1,008 (21) | 840 (19) | 0 (0) |
| 16 × 32 chars of 3 bytes: serialize | 2,368 (3) | 1,792 (1) | 7,040 (16) | 1,856 (2) | 1,792 (1) | 4,106 (8) | 2,368 (3) |
| 16 × 32 chars of 3 bytes: deserialize | 0 (0) | 0 (0) | 1,536 (16) | 2,096 (22) | 2,032 (21) | 1,865 (19) | 0 (0) |
| 16 × 33 chars of ASCII: serialize | 1,280 (3) | 704 (1) | 3,328 (14) | 640 (2) | 576 (1) | 2,057 (7) | 1,280 (3) |
| 16 × 33 chars of ASCII: deserialize | 0 (0) | 0 (0) | 768 (16) | 1,328 (22) | 1,264 (21) | 1,096 (19) | 0 (0) |
| 16 × 33 chars, last of 2 bytes: serialize | 1,280 (3) | 704 (1) | 3,328 (14) | 640 (2) | 576 (1) | 2,057 (7) | 1,280 (3) |
| 16 × 33 chars, last of 2 bytes: deserialize | 0 (0) | 0 (0) | 768 (16) | 1,328 (22) | 1,264 (21) | 1,096 (19) | 0 (0) |
| 16 × 64 chars of ASCII: serialize | 1,728 (3) | 1,152 (1) | 7,040 (16) | 1,216 (2) | 1,152 (1) | 4,106 (8) | 1,728 (3) |
| 16 × 64 chars of ASCII: deserialize | 0 (0) | 0 (0) | 1,024 (16) | 1,584 (22) | 1,520 (21) | 1,353 (19) | 0 (0) |
| 16 × 256 chars of ASCII: serialize | 5,440 (3) | 4,864 (1) | 28,288 (20) | 4,928 (2) | 4,864 (1) | 9,324 (8.01) | 5,440 (3) |
| 16 × 256 chars of ASCII: deserialize | 0 (0) | 0 (0) | 4,096 (16) | 4,656 (22) | 4,592 (21) | 4,426 (19) | 0 (0) |
| 16 × 255 chars, first of 2 bytes: serialize | 5,440 (3) | 4,864 (1) | 28,288 (20) | 4,928 (2) | 4,864 (1) | 9,324 (8.01) | 5,440 (3) |
| 16 × 255 chars, first of 2 bytes: deserialize | 0 (0) | 0 (0) | 4,096 (16) | 4,656 (22) | 4,592 (21) | 4,426 (19) | 0 (0) |
| 16 × 255 chars, last of 2 bytes: serialize | 5,440 (3) | 4,864 (1) | 28,288 (20) | 4,928 (2) | 4,864 (1) | 9,324 (8.01) | 5,440 (3) |
| 16 × 255 chars, last of 2 bytes: deserialize | 0 (0) | 0 (0) | 4,096 (16) | 4,656 (22) | 4,592 (21) | 4,426 (19) | 0 (0) |
| 16 × 256 chars of 3 bytes: serialize | 14,144 (3) | 13,568 (1) | 54,912 (22) | 13,632 (2) | 13,568 (1) | 31,512 (8.03) | 14,144 (3) |
| 16 × 256 chars of 3 bytes: deserialize | 0 (0) | 0 (0) | 12,288 (16) | 12,848 (22) | 12,784 (21) | 12,623 (19.01) | 0 (0) |
| 16 × 1,024 chars of ASCII: serialize | 19,008 (3) | 18,432 (1) | 112,256 (24) | 18,496 (2) | 18,432 (1) | 38,684 (8.03) | 19,008 (3) |
| 16 × 1,024 chars of ASCII: deserialize | 0 (0) | 0 (0) | 16,384 (16) | 16,944 (22) | 16,880 (21) | 16,721 (19.02) | 0 (0) |

tafla's reads allocate nothing, since their strings share the bytes. The
other libraries allocate each string they read, and protobuf, vtprotobuf
and msgpack a slice of them too, which they grow as they append to it.

Encoded size in bytes: tafla's table takes 8 bytes for each string beside
its UTF-8, its offset and its length, protobuf's message 2, or 3 from 128
bytes, and msgpack's array 1 to 3, for the strings' lengths.

| Strings | tafla | tafla-gen | flatbuffers | protobuf | vtprotobuf | msgpack | tafla A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 × empty | 128 | 128 | 216 | 32 | 32 | 19 | 128 |
| 16 × 8 chars of ASCII | 256 | 256 | 344 | 160 | 160 | 147 | 256 |
| 16 × 8 chars, one of 2 bytes | 272 | 272 | 344 | 176 | 176 | 163 | 272 |
| 16 × 8 chars of 3 bytes | 512 | 512 | 600 | 416 | 416 | 403 | 512 |
| 16 × 16 chars, two of 2 bytes | 416 | 416 | 472 | 320 | 320 | 307 | 416 |
| 16 × 15 chars, one of 4 bytes | 416 | 416 | 472 | 320 | 320 | 307 | 416 |
| 16 × 16 chars of ASCII | 384 | 384 | 472 | 288 | 288 | 275 | 384 |
| 16 × 31 chars, last of 2 bytes | 640 | 640 | 728 | 544 | 544 | 547 | 640 |
| 16 × 32 chars of ASCII | 640 | 640 | 728 | 544 | 544 | 547 | 640 |
| 16 × 32 chars of 3 bytes | 1,664 | 1,664 | 1,752 | 1,568 | 1,568 | 1,571 | 1,664 |
| 16 × 33 chars of ASCII | 656 | 656 | 728 | 560 | 560 | 563 | 656 |
| 16 × 33 chars, last of 2 bytes | 672 | 672 | 728 | 576 | 576 | 579 | 672 |
| 16 × 64 chars of ASCII | 1,152 | 1,152 | 1,240 | 1,056 | 1,056 | 1,059 | 1,152 |
| 16 × 256 chars of ASCII | 4,224 | 4,224 | 4,312 | 4,144 | 4,144 | 4,147 | 4,224 |
| 16 × 255 chars, first of 2 bytes | 4,224 | 4,224 | 4,312 | 4,144 | 4,144 | 4,147 | 4,224 |
| 16 × 255 chars, last of 2 bytes | 4,224 | 4,224 | 4,312 | 4,144 | 4,144 | 4,147 | 4,224 |
| 16 × 256 chars of 3 bytes | 12,416 | 12,416 | 12,504 | 12,336 | 12,336 | 12,339 | 12,416 |
| 16 × 1,024 chars of ASCII | 16,512 | 16,512 | 16,600 | 16,432 | 16,432 | 16,435 | 16,512 |

## Lists of strings

`go run ./cmd/lists` times how the code that tafla-gen generates writes and
reads lists of 10, 100 and 10,000 distinct strings of 16 and 256 characters
of ASCII and of 8 characters of 3 bytes in UTF-8, nine lists in all. They're
three of the TypeScript suite's eight kinds of string, which every language
times, with the strings of `typescript/benchmarks/strings/lists/shapes.ts`:
`stringlists/` ports its generator, and its test checks the strings against
those that the TypeScript suite generates. The code is generated from
`lists.tafla`, a copy of the TypeScript suite's schema, into
`generated/lists/`, and writes each list in two ways:

- **tafla-gen `[string]`**, the vector of strings, whose items are the
  strings' UTF-8. `StringListFields` holds the strings as they are, and its
  `MarshalBinary()` sizes and writes them into bytes of the table's exact
  length. The getter returns a `tafla.StringVector`, whose `Strings()` reads
  every string into a slice, checking them as one run of UTF-8, and whose
  `Get()` reads one string from its ends. Both return strings that share the
  bytes, so reading every string allocates the slice alone.
- **tafla-gen `[Name]`**, how a schema holds a list of strings without a
  vector of strings: a vector of tables of one string each. The codec creates
  the generated fields of each table in each call, as the TypeScript suite
  does, and reads every string through the vector's view's `All()` and each
  item's getter, and the last through the view's `Get()`.
- **tafla-gen `[string]` A/A**, the vector of strings again, an A/A pair
  that shows the harness's noise, which the harness adds.

Each list is serialized, deserialized into a slice of its strings, and read
for its last string, which both layouts find without reading the others.
Before timing, every way must read back every string of every list, in
order, and its last string, and the tests check too that tafla-gen's vector
of strings is the one that `TableBuilder.SetStringVector()` writes. The
method is the comparison's, with its harness and its options, and the
reporter prints the comparison's tables. The command prints each list's
encoded size, which the reporter passes to stderr.

```sh
uptime
go -C ../go/benchmarks build -o /tmp/tafla-lists ./cmd/lists
yarn bench:report -- /tmp/tafla-lists
yarn bench:report -- /tmp/tafla-lists -run '10,000 × '
```

`-quick` runs every benchmark briefly, as CI does.

### Results

Two runs of `cmd/lists` on 2026-12-15, of main at b56e210, on an Apple M2
Pro with 32 GB in macOS 27.0.1, with Go 1.27.5, in the comparison's run
sequence, through the machine's benchmark lock. Each took about 1
minute, and the 1-minute load average was between 2.40 and 3.07 at their
starts and ends, on the 10 cores. The table gives each variant's fastest
round of the two runs. The median round was within 5% of the fastest for
150 of the 162 variants' runs, and within 10% for 158, with a median of
1.8% and a largest of 13.4%, the A/A pair's write of 10,000 strings of 16
characters. The two runs' fastest rounds agreed within 2% for 75 of the 81
variants, and within 3.6% for all. The A/A pair agreed within 1.6% in one
run, and within 1.8% in the other but for a write of 10,000 strings of 8
characters of 3 bytes, at 0.957 times.

Fastest round in µs per call, and its ratio to the vector of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.0777 | 0.200 (2.574×) | 0.0775 (0.997×) |
| 10 × 16 chars of ASCII: deserialize | 0.0691 | 0.138 (1.997×) | 0.0692 (1.001×) |
| 10 × 16 chars of ASCII: read the last string | 0.0210 | 0.0216 (1.029×) | 0.0210 (1.000×) |
| 10 × 256 chars of ASCII: serialize | 0.313 | 0.403 (1.288×) | 0.312 (0.997×) |
| 10 × 256 chars of ASCII: deserialize | 0.102 | 0.187 (1.833×) | 0.102 (1.000×) |
| 10 × 256 chars of ASCII: read the last string | 0.0246 | 0.0259 (1.053×) | 0.0245 (0.996×) |
| 10 × 8 chars of 3 bytes: serialize | 0.0844 | 0.205 (2.429×) | 0.0848 (1.005×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.0868 | 0.177 (2.039×) | 0.0882 (1.016×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.0263 | 0.0280 (1.065×) | 0.0263 (1.000×) |
| 100 × 16 chars of ASCII: serialize | 0.476 | 1.456 (3.059×) | 0.469 (0.985×) |
| 100 × 16 chars of ASCII: deserialize | 0.381 | 1.014 (2.661×) | 0.387 (1.016×) |
| 100 × 16 chars of ASCII: read the last string | 0.0207 | 0.0215 (1.039×) | 0.0206 (0.995×) |
| 100 × 256 chars of ASCII: serialize | 2.338 | 3.096 (1.324×) | 2.341 (1.001×) |
| 100 × 256 chars of ASCII: deserialize | 0.696 | 1.521 (2.185×) | 0.693 (0.996×) |
| 100 × 256 chars of ASCII: read the last string | 0.0244 | 0.0261 (1.070×) | 0.0245 (1.004×) |
| 100 × 8 chars of 3 bytes: serialize | 0.510 | 1.496 (2.933×) | 0.509 (0.998×) |
| 100 × 8 chars of 3 bytes: deserialize | 0.561 | 1.377 (2.455×) | 0.561 (1.000×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.0262 | 0.0284 (1.084×) | 0.0262 (1.000×) |
| 10,000 × 16 chars of ASCII: serialize | 38.66 | 123.4 (3.192×) | 38.53 (0.997×) |
| 10,000 × 16 chars of ASCII: deserialize | 31.01 | 93.90 (3.028×) | 30.95 (0.998×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.0207 | 0.0216 (1.043×) | 0.0207 (1.000×) |
| 10,000 × 256 chars of ASCII: serialize | 145.8 | 207.3 (1.422×) | 146.6 (1.005×) |
| 10,000 × 256 chars of ASCII: deserialize | 57.17 | 139.0 (2.431×) | 57.56 (1.007×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.0245 | 0.0260 (1.061×) | 0.0245 (1.000×) |
| 10,000 × 8 chars of 3 bytes: serialize | 42.66 | 121.1 (2.839×) | 41.64 (0.976×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 45.40 | 129.7 (2.857×) | 45.18 (0.995×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.0263 | 0.0283 (1.076×) | 0.0263 (1.000×) |

- The vector of strings is written in 0.31–0.78 times the time of the
  vector of tables, which creates and writes a table for each string.
- Every string is read in 0.33–0.55 times the time, ASCII and strings of 3
  bytes alike: `Strings()` checks them as one run of UTF-8, as
  `GetString()` checks a string, and slices them without a copy.
- The last string is found in 0.92–0.97 times the time, without a reader
  of a table around it.

Encoded size in bytes: the vector of strings takes 4 bytes for each string
beside its UTF-8, and the vector of tables 12.

| List | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII | 208 | 288 | 208 |
| 10 × 256 chars of ASCII | 2,608 | 2,688 | 2,608 |
| 10 × 8 chars of 3 bytes | 288 | 368 | 288 |
| 100 × 16 chars of ASCII | 2,008 | 2,808 | 2,008 |
| 100 × 256 chars of ASCII | 26,008 | 26,808 | 26,008 |
| 100 × 8 chars of 3 bytes | 2,808 | 3,608 | 2,808 |
| 10,000 × 16 chars of ASCII | 200,008 | 280,008 | 200,008 |
| 10,000 × 256 chars of ASCII | 2,600,008 | 2,680,008 | 2,600,008 |
| 10,000 × 8 chars of 3 bytes | 280,008 | 360,008 | 280,008 |

## Nested tables

`go run ./cmd/nesting` times how tafla's `TableBuilder` writes tables nested
in one another, in two ways: from **builders**, a builder for every table,
which its parent's builder nests with `SetTable()` or `SetVector()`, and
**in place**, with the root's builder alone, which records each nested table
among its own fields with `SetTableFunc()` or `SetVectorFunc()`. Both ways
write the same bytes. Every language's suite of nested builders writes these
shapes, with the same values, which `nesting/` holds:

- **chain of 10, 200 and 400 tables**: each of a string of 100 characters
  of ASCII and then the table before it, the first around an innermost table
  of the string alone. The last is the root.
- **deep tree (depth 12, fanout 2)** and **wide tree (depth 4, fanout 10)**,
  of 4,096 and 10,000 leaves: a node holds its level as a uint32 and then a
  vector of `fanout` nodes of the level below it, and a leaf, of level 0, a
  uint32 of 1, a float64 of 2 and a string of 20 characters. The root is the
  node of level `depth`.
- **vector of 100,000 tables of a uint32**: a root of a vector of tables,
  each of its index as a uint32.
- **vector of 5,000 tables of a string**: a root of a vector of tables, each
  of a uint32 of 1 and a string of 300 characters.
- **padded nesting of depth 1, 10, 100 and 400**: a root of a table of
  level `depth`, of which each holds a uint8 of 1 and then the table of the
  level below it, or for level 0 an innermost table of an array of four
  float64s and 500 arrays of 200 bytes. The float64s make every table around
  them need padding to a multiple of 8.

The shapes after them, in `nesting/table_shapes.go` and
`nesting/vector_shapes.go`, are the ones that later changes to
`TableBuilder` must hold. Each nests one table, or a vector of tables, in a
root of one field, but for the padded document, and is written in the same
two ways:

- **table of 1,000 uint8 arrays of 63 B** and **of 255 B**: arrays of bytes
  of 9, at the sizes where a builder could switch between copying a value
  and keeping it.
- **table of 100 int16 arrays of 1,000**: each element its index − 500.
- **table of 100 float64 arrays of 1,000**: a uint8 of 1, then the arrays,
  each element its index + 0.5, so that the first is padded.
- **table of 2,000 strings of 63, 64, 255 and 256 B**: strings of ASCII.
- **padded document of 1,000 rows**: a root of a uint8 array of one byte
  and a document of a uint32, its count of rows, an int32 column and a
  float64 column, which the array before it leaves unaligned, so it's
  padded.
- **table of 16, 100 and 20,000 strings of 8 B**: many short strings.
- **vector of 5,000 tables of 32 B**: each item a uint32, its index, and a
  string of 16 bytes.
- **vector of 1,000 tables of 512 B**: each item a uint32, its index, and a
  float32 array of 124 elements.
- **table of 20,000 uint32s**: each its index.
- **rejected vector of 2,000 tables of 1,000 B**: a root of uint16 offsets,
  whose vector's items, each a uint8 array of 996 bytes, make it far too long.
  Each way checks that the builder rejects it with `TooLong`, for the root's
  field at 2,004,004 bytes, and writes no bytes.

Go's builders don't distinguish nesting a builder by reference from moving
it, so the rows of other languages' suites that write builders by reference
have no counterpart here. Before timing, both ways must write the same bytes
of each shape, which must read back with `TableReader` as the shape: how deep
its tables nest, the items of each vector, the fields of each table, the
alignment of its float64 arrays and every value. The method is the
comparison's, with its harness and its options, and the report is the
comparison's tables, with the in-place way's ratio to the builders'.

The vector of 100,000 tables of a uint32 takes longest, and runs only with
`-long`:

```sh
uptime
go -C ../go/benchmarks build -o /tmp/tafla-nesting ./cmd/nesting
yarn bench:report -- /tmp/tafla-nesting
yarn bench:report -- /tmp/tafla-nesting -long
yarn bench:report -- /tmp/tafla-nesting -long -run 'vector of'
```

With the long shape, the run took about 15 seconds before the shapes that
later changes to `TableBuilder` must hold were added, which make it longer.
`-quick` runs each benchmark briefly, as CI does, but skips the long shape
unless `-long` is given too.
