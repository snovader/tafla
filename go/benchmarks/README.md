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
| `github.com/google/flatbuffers` 25.12.19    | Zero-copy tables with offsets and vectors, like tafla.                                                                                    |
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
A/A copy of the first, tafla's, interleaved, in `harness/`: every round runs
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
  runs the first variant's loop again, and its ratio to the first shows the
  harness's noise within a process.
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
  which checks every codec on every workload, and the workloads' and the
  item reads' tests.

`go test -bench` would run one benchmark after another, so a burst of load
could slow one library's benchmark and not another's.

The commands print each variant's fastest round as they go, and with
`-json <path>` write every round to a file. The reporter that every
language's suites share, in `typescript/benchmarks/report/`, compares the
rounds with benk, as the TypeScript suite's, and prints the tables: each
group's time by its fastest round where every call takes under 1 µs and
allocates under 1 KiB, and by its median round otherwise, each ratio to the
group's first variant, and each ratio's range over several processes. A
process has one placement of the code and the heap, which all of its rounds
share, so the rounds of one process, and its A/A copy, can't show how a
ratio varies between processes: on 2026-12-13, in four processes, a ratio of
the comparison moved by a median of 2.8% between them, and by up to 19%.
[Reporting](../../typescript/benchmarks/README.md#reporting) describes the
reporter.

Until 2026-12-14, the harness ran the variants in alternating order, and
reported the fastest round of one process. The results below are from it.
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

One full run on 2026-11-11, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with Go 1.27.4. It took 1 minute 17 seconds, after the quick pass. Other
processes kept the 1-minute load average at 3.98 when it started and 4.41
when it ended, on the 10 cores. The median round was within 5% of the
fastest for 60 of the 102 benchmarks' variants, and within 10% for 93, with
a median of 4.2% and a largest of 25.9%, vtprotobuf's write of the vector.
The A/A pair agreed within 0.3%.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark                                          | tafla   | tafla-gen        | flatbuffers       | protobuf         | vtprotobuf       | msgpack            | encoding/binary  |
| -------------------------------------------------- | ------: | ---------------: | ----------------: | ---------------: | ---------------: | -----------------: | ---------------: |
| record: serialize                                  |  0.0874 |  0.0555 (0.635×) |    0.211 (2.416×) |  0.0929 (1.063×) |  0.0253 (0.290×) |     0.174 (1.989×) |                  |
| record: deserialize                                |  0.0274 |  0.0300 (1.095×) |   0.0280 (1.025×) |  0.0991 (3.621×) |  0.0275 (1.005×) |     0.251 (9.171×) |                  |
| document of 100 rows: serialize                    |   0.284 |   0.202 (0.710×) |    2.078 (7.313×) |   0.803 (2.826×) |   0.683 (2.405×) |     5.888 (20.72×) |                  |
| document of 100 rows: deserialize                  |  0.0615 |  0.0663 (1.078×) |    1.472 (23.92×) |   0.975 (15.85×) |   0.968 (15.73×) |     8.404 (136.6×) |                  |
| document of 100 rows: sum a column per element     |  0.0780 |  0.0798 (1.023×) |    0.446 (5.718×) |   1.075 (13.78×) |   1.045 (13.39×) |     8.512 (109.1×) |                  |
| document of 100,000 rows: serialize                |   45.00 |   44.29 (0.984×) |   1306.7 (29.04×) |   585.3 (13.01×) |   642.2 (14.27×) |    5186.4 (115.2×) |                  |
| document of 100,000 rows: deserialize              |  0.0610 |  0.0658 (1.078×) | 1261.1 (20678.6×) | 692.2 (11350.3×) | 884.5 (14503.1×) | 7304.2 (119769.2×) |                  |
| document of 100,000 rows: sum a column per element |   88.66 |   88.87 (1.002×) |    413.8 (4.667×) |   786.7 (8.873×) |   960.6 (10.83×) |    7385.9 (83.30×) |                  |
| vector of 100 nested tables: serialize             |   9.719 |   2.630 (0.271×) |    5.807 (0.597×) |   7.257 (0.747×) |   3.520 (0.362×) |     10.46 (1.076×) |                  |
| vector of 100 nested tables: deserialize           |   1.609 |   2.127 (1.322×) |    2.286 (1.421×) |   9.006 (5.597×) |   3.888 (2.417×) |     15.14 (9.409×) |                  |
| array of 100 structs: serialize                    |   0.341 |   0.311 (0.910×) |    1.981 (5.804×) |   4.199 (12.30×) |   1.994 (5.843×) |     7.953 (23.30×) |                  |
| array of 100 structs: deserialize                  |   0.154 |   0.220 (1.423×) |    0.693 (4.492×) |   5.564 (36.04×) |   2.409 (15.61×) |     11.51 (74.55×) |                  |
| fixed-size record: serialize                       | 0.00885 | 0.00929 (1.050×) |    0.148 (16.78×) |  0.0656 (7.410×) |  0.0146 (1.647×) |     0.147 (16.63×) | 0.00879 (0.993×) |
| fixed-size record: deserialize                     | 0.00322 | 0.00289 (0.896×) |   0.0120 (3.717×) |  0.0616 (19.11×) |  0.0130 (4.030×) |     0.195 (60.57×) | 0.00194 (0.603×) |

- tafla reads a document in 61 ns, at 100 rows and at 100,000 alike, since
  its columns are slices of the bytes, and tafla-gen in 66 ns. FlatBuffers
  copies 100,000 rows' columns element by element in 1.26 ms, and protobuf,
  vtprotobuf and msgpack decode every element, in 0.69, 0.88 and 7.3 ms.
- tafla writes the large document in 45.0 µs and tafla-gen in 44.3 µs, both
  copying the columns whole into a table of its exact length, against 0.59
  to 5.2 ms for the libraries that write each element. Rust's tafla writes
  it in 18 µs. Go's allocation of the 1.2 MB, which its runtime zeroes and
  maps, took most of a CPU profile of tafla-gen's write, and copying the
  columns 8.6% of it, though macOS's profiler attributes samples coarsely.
- Summing the 100,000 floats takes tafla and tafla-gen 88.7 µs, bound by the
  additions. FlatBuffers' accessor takes 414 µs, since it looks up the
  column in the table's vtable at every element. protobuf, vtprotobuf and
  msgpack decode the whole document first.
- tafla-gen writes the record in 55.5 ns and tafla's builder in 87 ns,
  against vtprotobuf's 25 ns and protobuf's 93 ns. About 15 ns of
  tafla-gen's is the allocation of its bytes, as of vtprotobuf's. The rest
  is the sizer's and the writer's work for each field: the compiled code
  loads and stores their fields in memory at every field, rather than
  keeping them in registers. Into reused bytes, the write took 39 ns, of
  which creating the sizer and counting the fields took 11 ns. tafla reads the record in
  27 ns, tafla-gen in 30 ns, FlatBuffers in 28 ns and vtprotobuf in 28 ns,
  with an allocation of its string.
- The vector of 100 nested tables is the shape that tafla's builders handle
  worst, as in the other languages: 9.7 µs, with a builder and an allocation
  for each of its 200 tables. tafla-gen writes it fastest, in 2.6 µs and 2
  allocations: the table's bytes, and the slice of the items' generated
  fields that the codec collects from the workload's. vtprotobuf takes
  3.5 µs, FlatBuffers 5.8 µs and protobuf 7.3 µs. tafla reads it in 1.6 µs,
  against tafla-gen's 2.1 µs, whose getter collects the items' readers into
  a slice first, FlatBuffers' 2.3 µs and vtprotobuf's 3.9 µs.
- tafla writes the 100 structs in 0.34 µs and tafla-gen in 0.31 µs, against
  9.7 and 2.6 µs for the same items as nested tables, and reads them in
  0.15 and 0.22 µs. FlatBuffers writes its vector of structs in 2.0 µs and
  reads it in 0.69 µs. protobuf and vtprotobuf write and read a message for
  each struct, in 2.0 to 5.6 µs.
- tafla and `encoding/binary` write the fixed-size record in 8.8 ns alike,
  with the same code, most of it the allocation of its 12 bytes. Reading it
  takes `encoding/binary` 1.9 ns, tafla-gen 2.9 ns and tafla's `TableReader`
  getters 3.2 ns, which return an error for each read.

Bytes allocated per call, and the allocations that ask for them:

| Benchmark                                          | tafla         | tafla-gen     | flatbuffers    | protobuf      | vtprotobuf    | msgpack        | encoding/binary |
| -------------------------------------------------- | ------------: | ------------: | -------------: | ------------: | ------------: | -------------: | --------------: |
| record: serialize                                  |       240 (2) |        64 (1) |        392 (8) |       128 (2) |        48 (1) |        160 (3) |                 |
| record: deserialize                                |         0 (0) |         0 (0) |         16 (1) |        96 (2) |        16 (1) |        112 (3) |                 |
| document of 100 rows: serialize                    |     1,760 (3) |     1,504 (2) |     7,160 (17) |     1,488 (3) |     1,280 (1) |      4,193 (8) |                 |
| document of 100 rows: deserialize                  |         0 (0) |         0 (0) |      1,296 (5) |     1,472 (6) |     1,392 (5) |     2,889 (18) |                 |
| document of 100 rows: sum a column per element     |         0 (0) |         0 (0) |         32 (1) |     1,472 (6) |     1,392 (5) |     2,889 (18) |                 |
| document of 100,000 rows: serialize                | 1,204,577 (3) | 1,204,320 (2) | 7,149,305 (37) | 1,188,048 (3) | 1,187,840 (1) | 4,195,381 (20) |                 |
| document of 100,000 rows: deserialize              |         0 (0) |         0 (0) |  1,204,272 (5) | 1,204,448 (6) | 1,204,368 (5) | 2,409,548 (19) |                 |
| document of 100,000 rows: sum a column per element |         0 (0) |         0 (0) |         32 (1) | 1,204,448 (6) | 1,204,368 (5) | 2,409,652 (20) |                 |
| vector of 100 nested tables: serialize             |  29,520 (204) |     4,736 (2) |    14,368 (19) |  14,208 (203) |  14,144 (202) |      8,202 (9) |                 |
| vector of 100 nested tables: deserialize           |     1,280 (1) |     4,736 (2) |      1,280 (1) |  14,712 (210) |  14,648 (209) |      2,705 (7) |                 |
| array of 100 structs: serialize                    |     2,640 (3) |     2,560 (2) |     7,040 (16) |   9,152 (103) |   9,088 (102) |      5,385 (9) |                 |
| array of 100 structs: deserialize                  |     1,280 (1) |     1,280 (1) |      1,280 (1) |   9,912 (110) |   9,848 (109) |    6,409 (109) |                 |
| fixed-size record: serialize                       |        16 (1) |        16 (1) |        200 (6) |        80 (2) |        16 (1) |        128 (3) |          16 (1) |
| fixed-size record: deserialize                     |         0 (0) |         0 (0) |          0 (0) |        64 (1) |         0 (0) |         64 (2) |           0 (0) |

The `tafla` codec's builders allocate a builder for each table besides the
table's bytes, and `SetTable()` writes a nested builder straight into its
parent's bytes. tafla-gen allocates only the table's bytes, and the slices of
generated fields or structs that its codec collects from the workloads'
types. Neither allocates to read the record or a document: strings and
columns share the bytes.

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

The four groups that read tafla's items, from the same run.

Fastest round in µs, and its ratio to `TableReader`'s by hand:

| Benchmark                                       | tafla   | tafla-gen      | tafla-gen view  | tafla-gen view A/A |
| ----------------------------------------------- | ------: | -------------: | --------------: | -----------------: |
| vector of 100 nested tables: read the last item |  0.0281 | 0.614 (21.87×) | 0.0345 (1.228×) |    0.0344 (1.224×) |
| vector of 100 nested tables: sum every item     |   1.454 | 2.105 (1.448×) |  1.785 (1.228×) |     1.788 (1.230×) |
| array of 100 structs: read the last item        | 0.00974 | 0.182 (18.64×) | 0.0104 (1.064×) |    0.0104 (1.063×) |
| array of 100 structs: sum every item            |   0.117 | 0.267 (2.280×) |  0.133 (1.138×) |     0.133 (1.137×) |

Only tafla-gen's getters allocate: 3,456 bytes, a slice of the 100 items'
readers, and 1,280 bytes, a slice of the 100 structs.

- `All()` of the vector's view sums every item in 1.79 µs, against 1.45 µs
  by hand, and `Get()` reads the last item in 34 ns, against 28 ns. Both of
  the view's iterators inline into the loop. Its items' getters don't: each
  reads with `FieldOffset()` and a getter, whose cost together exceeds the
  compiler's budget for inlining, so the loop calls one getter for each of
  an item's four fields, where the hand-written loop calls one function for
  each item. The getter of the vector collects every item's reader into a
  slice first, so it takes 0.61 µs for the last item, and 2.1 µs for all.
- The view of the array of structs reads the last struct in 10.4 ns, against
  9.7 ns by hand, and sums every struct in 133 ns, against 117 ns. The getter
  collects every struct into a slice first: 182 and 267 ns.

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
at a time, with `asciiPrefix()`, and checks the rest with `utf8.Valid()`,
from the part of 16 bytes, or the word, in which it finds a byte that isn't
ASCII. `utf8.Valid()` checks every string longer than 256 bytes whole.
`utf8.Valid()` is scalar Go on every platform: it skips ASCII up to four
words at a time, and checks every other character on its own, with a lookup
of its first byte.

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
  `asciiPrefix()` and then `utf8.Valid()`, and FlatBuffers, vtprotobuf and
  msgpack check none, so their reads of strings that aren't ASCII copy them
  without a check. protobuf checks every string as it writes it too, and the
  others write their input as it is.
- tafla's strings share the bytes, so they hold them for as long as they're
  kept, and the other libraries copy each string into an allocation of its
  own, which Go's garbage collector frees within the rounds that cause it.
- Only an Apple M2 Pro was timed, with Go's allocator and garbage
  collector on macOS.

### Results

One full run on 2026-12-11, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with Go 1.27.4, through the machine's benchmark lock. It took 3 minutes 10
seconds. The 1-minute load average was 1.90 when it started and 3.01 when
it ended, on the 10 cores. The median round was within 5% of the fastest
for 201 of the 252 benchmarks' variants, and within 10% for 229, with a
median of 3.0% and a largest of 26.8%, FlatBuffers' write of 32 characters
of 3 bytes. The A/A pair agreed within 0.987–1.035, its largest difference
in the write of 256 characters of ASCII.

Fastest round in µs per call, and its ratio to tafla's:

| Benchmark | tafla | tafla-gen | flatbuffers | protobuf | vtprotobuf | msgpack | tafla A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 × empty: serialize | 0.264 | 0.138 (0.523×) | 0.492 (1.862×) | 0.156 (0.592×) | 0.0650 (0.246×) | 0.178 (0.676×) | 0.266 (1.006×) |
| 16 × empty: deserialize | 0.113 | 0.122 (1.078×) | 0.133 (1.169×) | 0.349 (3.075×) | 0.213 (1.883×) | 0.218 (1.919×) | 0.114 (1.003×) |
| 16 × 8 chars of ASCII: serialize | 0.275 | 0.153 (0.555×) | 0.582 (2.115×) | 0.257 (0.935×) | 0.0876 (0.318×) | 0.270 (0.982×) | 0.277 (1.006×) |
| 16 × 8 chars of ASCII: deserialize | 0.107 | 0.119 (1.105×) | 0.234 (2.178×) | 0.556 (5.170×) | 0.321 (2.992×) | 0.432 (4.021×) | 0.106 (0.990×) |
| 16 × 8 chars, one of 2 bytes: serialize | 0.281 | 0.153 (0.546×) | 0.550 (1.958×) | 0.273 (0.972×) | 0.0923 (0.328×) | 0.269 (0.956×) | 0.280 (0.997×) |
| 16 × 8 chars, one of 2 bytes: deserialize | 0.214 | 0.225 (1.052×) | 0.264 (1.233×) | 0.608 (2.839×) | 0.350 (1.635×) | 0.466 (2.175×) | 0.215 (1.005×) |
| 16 × 8 chars of 3 bytes: serialize | 0.291 | 0.172 (0.592×) | 0.774 (2.657×) | 0.375 (1.289×) | 0.109 (0.376×) | 0.323 (1.109×) | 0.294 (1.011×) |
| 16 × 8 chars of 3 bytes: deserialize | 0.314 | 0.322 (1.027×) | 0.252 (0.803×) | 0.666 (2.122×) | 0.339 (1.081×) | 0.455 (1.448×) | 0.314 (1.001×) |
| 16 × 16 chars, two of 2 bytes: serialize | 0.287 | 0.165 (0.575×) | 0.515 (1.797×) | 0.431 (1.503×) | 0.0973 (0.339×) | 0.335 (1.170×) | 0.288 (1.003×) |
| 16 × 16 chars, two of 2 bytes: deserialize | 0.365 | 0.374 (1.025×) | 0.253 (0.694×) | 0.744 (2.038×) | 0.340 (0.932×) | 0.459 (1.256×) | 0.368 (1.008×) |
| 16 × 15 chars, one of 4 bytes: serialize | 0.284 | 0.166 (0.584×) | 0.517 (1.817×) | 0.407 (1.431×) | 0.0964 (0.339×) | 0.337 (1.186×) | 0.288 (1.012×) |
| 16 × 15 chars, one of 4 bytes: deserialize | 0.345 | 0.353 (1.024×) | 0.254 (0.737×) | 0.724 (2.099×) | 0.341 (0.988×) | 0.458 (1.326×) | 0.344 (0.998×) |
| 16 × 16 chars of ASCII: serialize | 0.286 | 0.162 (0.565×) | 0.568 (1.982×) | 0.276 (0.963×) | 0.0986 (0.344×) | 0.335 (1.168×) | 0.285 (0.994×) |
| 16 × 16 chars of ASCII: deserialize | 0.109 | 0.121 (1.103×) | 0.245 (2.244×) | 0.578 (5.289×) | 0.334 (3.057×) | 0.451 (4.121×) | 0.109 (0.997×) |
| 16 × 31 chars, last of 2 bytes: serialize | 0.307 | 0.182 (0.593×) | 0.755 (2.462×) | 0.307 (1.000×) | 0.114 (0.372×) | 0.514 (1.675×) | 0.306 (0.998×) |
| 16 × 31 chars, last of 2 bytes: deserialize | 0.227 | 0.236 (1.041×) | 0.259 (1.142×) | 0.610 (2.689×) | 0.352 (1.551×) | 0.504 (2.222×) | 0.226 (0.998×) |
| 16 × 32 chars of ASCII: serialize | 0.314 | 0.184 (0.587×) | 0.774 (2.463×) | 0.309 (0.985×) | 0.115 (0.367×) | 0.528 (1.682×) | 0.314 (0.998×) |
| 16 × 32 chars of ASCII: deserialize | 0.115 | 0.124 (1.076×) | 0.262 (2.278×) | 0.610 (5.310×) | 0.352 (3.060×) | 0.511 (4.448×) | 0.115 (0.998×) |
| 16 × 32 chars of 3 bytes: serialize | 0.384 | 0.277 (0.719×) | 1.110 (2.887×) | 1.036 (2.694×) | 0.215 (0.558×) | 0.729 (1.896×) | 0.394 (1.025×) |
| 16 × 32 chars of 3 bytes: deserialize | 0.876 | 0.886 (1.012×) | 0.374 (0.427×) | 1.413 (1.613×) | 0.471 (0.538×) | 0.609 (0.696×) | 0.877 (1.001×) |
| 16 × 33 chars of ASCII: serialize | 0.315 | 0.189 (0.602×) | 0.719 (2.286×) | 0.314 (0.999×) | 0.119 (0.377×) | 0.506 (1.609×) | 0.310 (0.987×) |
| 16 × 33 chars of ASCII: deserialize | 0.128 | 0.138 (1.080×) | 0.284 (2.226×) | 0.644 (5.041×) | 0.366 (2.865×) | 0.527 (4.127×) | 0.128 (1.003×) |
| 16 × 33 chars, last of 2 bytes: serialize | 0.314 | 0.191 (0.608×) | 0.711 (2.266×) | 0.331 (1.056×) | 0.120 (0.381×) | 0.494 (1.575×) | 0.317 (1.011×) |
| 16 × 33 chars, last of 2 bytes: deserialize | 0.157 | 0.174 (1.111×) | 0.281 (1.790×) | 0.653 (4.162×) | 0.370 (2.361×) | 0.529 (3.371×) | 0.157 (1.000×) |
| 16 × 64 chars of ASCII: serialize | 0.345 | 0.223 (0.647×) | 1.119 (3.245×) | 0.354 (1.027×) | 0.163 (0.474×) | 0.704 (2.041×) | 0.347 (1.005×) |
| 16 × 64 chars of ASCII: deserialize | 0.134 | 0.146 (1.086×) | 0.299 (2.223×) | 0.653 (4.861×) | 0.392 (2.914×) | 0.549 (4.089×) | 0.133 (0.991×) |
| 16 × 256 chars of ASCII: serialize | 0.644 | 0.535 (0.831×) | 3.196 (4.961×) | 0.704 (1.093×) | 0.486 (0.755×) | 1.263 (1.959×) | 0.667 (1.035×) |
| 16 × 256 chars of ASCII: deserialize | 0.192 | 0.209 (1.088×) | 0.581 (3.030×) | 0.990 (5.160×) | 0.675 (3.518×) | 0.952 (4.965×) | 0.192 (1.000×) |
| 16 × 255 chars, first of 2 bytes: serialize | 0.620 | 0.535 (0.864×) | 3.200 (5.162×) | 0.655 (1.058×) | 0.451 (0.728×) | 1.120 (1.808×) | 0.617 (0.995×) |
| 16 × 255 chars, first of 2 bytes: deserialize | 0.275 | 0.284 (1.033×) | 0.594 (2.159×) | 0.979 (3.560×) | 0.671 (2.439×) | 0.973 (3.537×) | 0.275 (1.000×) |
| 16 × 255 chars, last of 2 bytes: serialize | 0.597 | 0.511 (0.856×) | 2.927 (4.906×) | 0.643 (1.077×) | 0.457 (0.767×) | 1.137 (1.906×) | 0.604 (1.012×) |
| 16 × 255 chars, last of 2 bytes: deserialize | 0.302 | 0.320 (1.059×) | 0.581 (1.923×) | 0.966 (3.197×) | 0.674 (2.230×) | 0.951 (3.145×) | 0.302 (1.000×) |
| 16 × 256 chars of 3 bytes: serialize | 1.298 | 1.178 (0.907×) | 5.391 (4.152×) | 7.167 (5.520×) | 1.131 (0.871×) | 3.143 (2.421×) | 1.311 (1.009×) |
| 16 × 256 chars of 3 bytes: deserialize | 6.223 | 6.209 (0.998×) | 1.366 (0.219×) | 7.644 (1.228×) | 1.432 (0.230×) | 1.786 (0.287×) | 6.238 (1.002×) |
| 16 × 1,024 chars of ASCII: serialize | 1.756 | 1.605 (0.914×) | 11.19 (6.371×) | 1.862 (1.060×) | 1.574 (0.896×) | 3.851 (2.193×) | 1.760 (1.002×) |
| 16 × 1,024 chars of ASCII: deserialize | 0.453 | 0.462 (1.018×) | 1.762 (3.887×) | 2.211 (4.878×) | 1.763 (3.890×) | 2.148 (4.740×) | 0.453 (1.000×) |

- tafla reads ASCII in 0.11–0.45 µs, 2.2–5.3 times faster than the other
  libraries, which copy each string: its strings share the bytes, and
  `asciiPrefix()` checks strings of up to 256 bytes two words at a time.
  tafla-gen's `Fields()` takes 1.0–1.1 times tafla's time.
- tafla trails FlatBuffers, vtprotobuf and msgpack, which don't check
  UTF-8, in its reads of 32 and 256 characters of 3 bytes. 256 of them take
  tafla 6.2 µs, against FlatBuffers' 1.4 µs (0.219×), vtprotobuf's 1.4 µs
  and msgpack's 1.8 µs, which copy them unchecked, and protobuf's 7.6 µs,
  which checks them too: `utf8.Valid()` takes about 0.5 ns a byte, 1.5 ns a
  character, of them. 32 of them take tafla 0.88 µs, against FlatBuffers'
  0.37 µs (0.427×), vtprotobuf's 0.47 µs and msgpack's 0.61 µs.
- Of the shorter strings beyond ASCII, 16 characters with two of 2 bytes,
  15 with one of 4 bytes and 8 of 3 bytes take tafla 0.31–0.37 µs, which
  only FlatBuffers reads faster, in 0.25 µs (0.69–0.80×). vtprotobuf reads
  them within 9% of tafla's time, and msgpack in 1.26–1.45 times.
- A single character of 2 bytes costs a read 5–7 ns a string over the time
  of the ASCII shape of its length, whether the string is short or long,
  and whether the character is first or last: 7 ns in 8 characters, 7 ns
  as the last of 31, and 5 and 7 ns as the first and the last of 255. It
  costs 2 ns as the last of 33. `asciiPrefix()` hands `utf8.Valid()` the
  rest from the part of 16 bytes where it finds the character, which is the
  whole string when it's first.
- tafla-gen writes every shape in 0.52–0.91 times the time of tafla's
  `TableBuilder`, which allocates the builder and its fields besides the
  table: 704 bytes in 3 allocations for 16 empty strings, against
  tafla-gen's 128 in one. vtprotobuf writes short strings fastest: 16 empty
  strings in 65 ns, against tafla-gen's 138 ns and `TableBuilder`'s 264 ns,
  and 16 strings of 8 characters of ASCII in 88 ns, against 153 and 275 ns.
  The gap narrows as copying the strings takes over: 256 characters of
  ASCII take vtprotobuf 0.49 µs and tafla-gen 0.54 µs, and 1,024 take them
  1.57 and 1.61 µs.
- msgpack writes 16 empty strings in 178 ns, 0.68 of `TableBuilder`'s time
  and 1.29 times tafla-gen's, and 8 characters of ASCII in `TableBuilder`'s
  time. It trails both from there, at 1.1–2.4 times `TableBuilder`'s time,
  as its buffer grows: 8 allocations for 256 characters and more.
- protobuf checks every string as it writes it, so it writes 256 characters
  of 3 bytes in 7.2 µs, against 1.1–1.3 µs for tafla and vtprotobuf.
  FlatBuffers' builder starts empty and doubles, so it writes 1,024
  characters of ASCII in 11.2 µs, against tafla's 1.8 µs.

Bytes allocated per call, and the allocations that ask for them:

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
| 16 × 256 chars of 3 bytes: serialize | 14,144 (3) | 13,568 (1) | 54,912 (22) | 13,632 (2) | 13,568 (1) | 31,511 (8.02) | 14,144 (3) |
| 16 × 256 chars of 3 bytes: deserialize | 0 (0) | 0 (0) | 12,288 (16) | 12,848 (22) | 12,784 (21) | 12,623 (19.01) | 0 (0) |
| 16 × 1,024 chars of ASCII: serialize | 19,008 (3) | 18,432 (1) | 112,257 (24) | 18,496 (2) | 18,432 (1) | 38,684 (8.03) | 19,008 (3) |
| 16 × 1,024 chars of ASCII: deserialize | 0 (0) | 0 (0) | 16,384 (16) | 16,944 (22) | 16,880 (21) | 16,721 (19.01) | 0 (0) |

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

One full run on 2026-11-27, on an Apple M2 Pro with 32 GB in macOS 27.0.1,
with Go 1.27.4, through the machine's benchmark lock. It took 1 minute 1
second. Other processes kept the 1-minute load average at 2.73 when it
started and 3.31 when it ended, on the 10 cores. The median round was within
5% of the fastest for 75 of the 81 benchmarks' variants, and within 10% for
80, with a median of 2.2% and a largest of 12.9%. The A/A pair agreed within
1.4%, but for one write of 10,000 strings of 16 characters, at 0.94 times.

Fastest round in µs per call, and its ratio to the vector of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.0836 | 0.209 (2.505×) | 0.0835 (0.999×) |
| 10 × 16 chars of ASCII: deserialize | 0.0763 | 0.212 (2.775×) | 0.0762 (0.999×) |
| 10 × 16 chars of ASCII: read the last string | 0.0253 | 0.0283 (1.117×) | 0.0251 (0.991×) |
| 10 × 256 chars of ASCII: serialize | 0.337 | 0.443 (1.315×) | 0.340 (1.009×) |
| 10 × 256 chars of ASCII: deserialize | 0.114 | 0.252 (2.206×) | 0.115 (1.004×) |
| 10 × 256 chars of ASCII: read the last string | 0.0290 | 0.0322 (1.112×) | 0.0288 (0.994×) |
| 10 × 8 chars of 3 bytes: serialize | 0.0926 | 0.216 (2.332×) | 0.0918 (0.991×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.188 | 0.270 (1.434×) | 0.188 (0.999×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.0304 | 0.0340 (1.117×) | 0.0307 (1.008×) |
| 100 × 16 chars of ASCII: serialize | 0.507 | 1.535 (3.025×) | 0.513 (1.011×) |
| 100 × 16 chars of ASCII: deserialize | 0.416 | 1.790 (4.303×) | 0.411 (0.989×) |
| 100 × 16 chars of ASCII: read the last string | 0.0246 | 0.0290 (1.176×) | 0.0247 (1.001×) |
| 100 × 256 chars of ASCII: serialize | 2.382 | 3.146 (1.321×) | 2.387 (1.002×) |
| 100 × 256 chars of ASCII: deserialize | 0.758 | 2.172 (2.866×) | 0.768 (1.014×) |
| 100 × 256 chars of ASCII: read the last string | 0.0290 | 0.0322 (1.109×) | 0.0289 (0.996×) |
| 100 × 8 chars of 3 bytes: serialize | 0.549 | 1.610 (2.935×) | 0.551 (1.005×) |
| 100 × 8 chars of 3 bytes: deserialize | 1.572 | 2.368 (1.506×) | 1.563 (0.994×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.0308 | 0.0338 (1.100×) | 0.0308 (1.001×) |
| 10,000 × 16 chars of ASCII: serialize | 42.96 | 130.3 (3.033×) | 40.39 (0.940×) |
| 10,000 × 16 chars of ASCII: deserialize | 33.76 | 167.4 (4.958×) | 33.74 (1.000×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.0247 | 0.0282 (1.138×) | 0.0246 (0.994×) |
| 10,000 × 256 chars of ASCII: serialize | 149.2 | 214.7 (1.440×) | 147.8 (0.991×) |
| 10,000 × 256 chars of ASCII: deserialize | 62.70 | 206.6 (3.295×) | 62.68 (1.000×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.0288 | 0.0319 (1.106×) | 0.0290 (1.004×) |
| 10,000 × 8 chars of 3 bytes: serialize | 47.60 | 128.3 (2.696×) | 47.03 (0.988×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 142.6 | 220.1 (1.543×) | 143.9 (1.009×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.0306 | 0.0339 (1.108×) | 0.0305 (0.997×) |

- The vector of strings is written in 0.33–0.76 times the time of the
  vector of tables, which creates and writes a table for each string.
- Every string is read in 0.20–0.70 times the time: 0.20–0.45 for lists of
  ASCII, whose strings `Strings()` checks as one run of UTF-8 and slices
  without a copy, and 0.65–0.70 for strings of 3 bytes, whose run takes
  longer to check.
- The last string is found in 0.85–0.91 times the time, without a reader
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
