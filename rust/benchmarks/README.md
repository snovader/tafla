# Benchmarks

`cargo bench -p tafla-benchmarks` compares tafla's Rust runtime, `tafla`,
with other Rust crates that encode small tables and numeric columns, in
Criterion benchmarks. It runs the workloads of the TypeScript comparison in
`typescript/benchmarks/`, with the same values, so that the languages' numbers
compare, and a comparison of how the crates write and read strings, which
[Strings](#strings) describes. Its suite of
[lists of strings](#lists-of-strings) times a vector of strings against a
vector of tables of one string each, and its suite of
[nested builders](#nested-builders) times how `TableBuilder` writes tables
nested in one another. The comparison ends with the
[nested writes](#nested-writes), which time tafla's ways of nesting the
document's columns and the vector's items. Run the commands below from
`rust/`.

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

Each shape is serialized and deserialized into the types of `workloads.rs`,
whose strings and columns are `Cow`s: slices of the bytes where a crate reads
them in place as Rust's `str` and `[T]`, and copies otherwise. Column `a` of
each document is also summed through each crate's per-element accessor.
`workloads.rs` ports the TypeScript generator, so the inputs are the same
values, which `tests/workloads.rs` checks against values that the TypeScript
generator printed.

Four more groups time only tafla's bytes of the vector of nested tables and
of the array of structs, read in two ways: **read the last item**, which a
reader can find without reading the others, and **sum every item**. Each way
sums the three float32s of the items it reads as `f64`s, rather than
collecting items of its own, and `item_access.rs` holds them:

- **tafla** reads with `TableReader`'s getters by hand: each item in place,
  from `Vector::get_in_place()` of the last item or `Vector::iter_in_place()`,
  and `get_struct_array()`'s bytes with `as_chunks()`.
- **tafla-gen** reads with the views that the generated getters, `items()`,
  return, whose `get(i)` reads one item and whose `iter()` reads every item.
- **tafla-gen A/A** reads with the views again, an A/A pair that shows
  Criterion's noise.

One more group, **vector of 100 sized tables: read the last item**, reads
the same items written as sized tables, whose headers hold their lengths.
`Vector::get()` returns such an item as a table of its own, from its start
to its end, rather than in place, and tafla reads it with `TableReader`'s
getters by hand; `sized_items.rs` holds it. The workloads' schema has no such
vector, and tafla-gen's views read only items in place, so tafla-gen and the
other languages' suites don't time it.

`cargo run -p tafla-benchmarks --bin encoding` prints each crate's encoded
sizes and what it does with a truncated document, as the TypeScript comparison
does, and `cargo run --release -p tafla-benchmarks --bin allocation` prints
the allocations and bytes of each benchmark's call.

### What differs from TypeScript

- There are no `number[]` inputs. Rust's columns are typed already, and a
  `Vec<f64>` that parsed JSON would hold isn't what a codec is given.
- Only tafla's columns are read as slices of the bytes. tafla's `ArrayView`
  returns one with `to_cow()` when the array is aligned on a little-endian
  host, as the TypeScript runtime's typed arrays view the bytes. The
  flatbuffers crate's `Vector` has no slice of its elements, unlike
  `aArray()` in TypeScript, and rkyv reads them in place as little-endian
  wrappers, `f32_le`, rather than `f32`s, so both copy their columns into
  `Vec`s. Summing a column shows them reading in place.
- tafla's Rust runtime has no `StructWriter` or `readUint32()`. The tafla
  codec writes the fixed-size record with `to_le_bytes()` and reads it with
  `TableReader`'s getters, and tafla's README recommends the standard
  library's `to_le_bytes()` and `from_le_bytes()` for such records, which are
  compared too. tafla-gen's struct writes and reads them in the same way as
  the standard library's. So tafla, tafla-gen and `to_le_bytes` write the
  record with the same code, and tafla-gen and `to_le_bytes` read it with the
  same code: A/A pairs that show the harness's noise.
- MessagePack's columns are arrays of float32s and uint32s, packed and
  unpacked element by element, as serde serializes a `[f32]`. msgpackr's
  typed-array extensions are msgpackr's own.
- rkyv, which has no counterpart in the other languages, is the closest Rust
  counterpart to tafla's reads: an archive that's read in place after it's
  validated. It archives a `Vec` of a struct inline, so its vector of nested
  tables and its array of structs are the same archive.
- flatbuffers' latest Rust release is 26.12.11, where the TypeScript
  comparison uses flatbuffers 25.9.23.
- `yarn bench`'s benchmarks of each getter and setter aren't ported.
- Criterion doesn't interleave the codecs; see [Method](#method).

## Crates

| Crate                                  | Why it's comparable                                                                                                                     |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `tafla` (`core/`)                      | The reference that the others are compared with.                                                                                        |
| tafla-gen's code                       | tafla's tables, written and read by the code that tafla-gen generates.                                                                  |
| `flatbuffers` 26.12.11                 | Zero-copy tables with offsets and vectors, like tafla.                                                                                  |
| `prost` 0.14.4                         | The most used protobuf crate, with packed repeated floats.                                                                              |
| `rmp-serde` 1.3.1, `serde` 1.0.229     | MessagePack through serde: a schemaless format, whose tables are maps with their keys.                                                  |
| `rkyv` 0.8.18                          | Zero-copy archives of Rust types, read in place after bytecheck validates them, as tafla's reads check every range.                     |
| `to_le_bytes` (the standard library's) | For the fixed-size record only: fields at fixed offsets, which tafla's README recommends writing and reading with the standard library. |

Each crate is used as its documentation shows, and as the TypeScript
comparison uses its counterpart:

- **tafla** records nested tables in place among their parent builder's
  fields, with `set_table_with()` and `set_vector_with()`. The builders
  borrow the columns and write each array in bulk into a table of its exact
  size, with `into_bytes()`, which frees a builder's records as a whole when
  none of its fields owns its values. Readers check the document's version,
  and read columns as `ArrayView`s, whose `to_cow()` borrows them. The array
  of structs is written with `to_le_bytes()` into a `Vec`, which the builder
  takes with `set_struct_array()`, and read from `get_struct_array()`'s
  bytes with `as_chunks()` and `from_le_bytes()`.
  tafla-gen's code converts each struct in the same way, but writes them
  straight into the table.
- **tafla-gen** is the code that tafla-gen generates from `workloads.tafla`,
  in `src/codecs/tafla_gen/`. A message's `serialize()` counts the table's
  length with a `TableSizer`, and then writes every field, nested tables
  included, into a `Vec` of that capacity with a `TableWriter`, in one
  allocation. A table whose fields' sizes the schema fixes is written whole:
  the record's fields at constant positions, before its name, and each item
  of the vector as the bytes of its `to_bytes()`. Its readers borrow strings
  and columns, as tafla's do. They hold their bytes, and each getter reads
  them with a `TableReader` in the table's layout, a constant, as the
  hand-written reads make theirs, so that the getters compile for that
  layout wherever a reader is passed. It takes the workloads' types, as the
  other codecs do: the generated vector and array of structs take the
  workload's items as they are, and convert each, with `From`, into the
  item's generated fields or struct as they write it. The generated getters
  of the vector and of the array return views, whose `iter()` the codec
  reads into the workload's items. Every suite has a copy of the schema;
  after changing them, regenerate the code as `gen/README.md` describes.
- **FlatBuffers** builds each message with a new `FlatBufferBuilder`, which
  starts empty and doubles as it grows, and each table with flatc's
  `create()` and its arguments. Columns are written from slices with
  `create_vector()`, which writes them element by element, and so is the
  vector of structs, from a `Vec` of flatc's structs, which took 16% less time
  than `create_vector_from_iter()` from the items. A message is the
  builder's buffer from where the builder finished it, taken with
  `collapse()` without a copy, as the TypeScript comparison takes
  `asUint8Array()`'s view. Readers verify the message with
  `flatbuffers::root()`, as flatc's `root_as_*()` functions do, and copy
  columns through their `Vector`'s iterator. The generated code in
  `src/codecs/flatbuffers/generated.rs` is written by hand in the shape that
  `flatc --rust` generates, with only what the benchmarks use, since the
  FlatBuffers project doesn't publish flatc on crates.io.
- **prost** builds messages from the input and writes them with
  `encode_to_vec()`, which sizes the bytes first, and reads them with
  `decode()`. Its messages own their strings and repeated fields, so building
  one from borrowed input copies its columns, as a caller that keeps its
  values would, and the decoded columns move into the output. protobuf has no
  structs, so the array of them is a repeated message of the three floats,
  which protobuf writes as fixed32s; packed repeated floats would make a column
  of each field, which the documents time already. The messages in
  `src/codecs/protobuf.rs` are derived with `#[derive(prost::Message)]` in the
  shape that prost-build generates, so no protoc is needed.
- **rmp-serde** packs the workloads' own types through their serde derives,
  with `to_vec_named()`, which packs a struct as a map with its field names,
  as msgpackr packs an object, and reads them with `from_slice()`, which
  borrows strings from the bytes. The array of structs packs with `to_vec()`,
  which packs each struct, and the table that holds them, as an array of its
  fields in order, without their names.
- **rkyv** archives the workloads' own types through their derives, with
  `to_bytes()` into an `AlignedVec`, and reads them with `access()`, which
  validates the whole archive with bytecheck first, as untrusted bytes need.
  Numbers are read with `to_native()`, through which columns are copied into
  `Vec`s.
- **`to_le_bytes`** writes the fixed-size record into a 12-byte array with
  `to_le_bytes()`, and reads it with `from_le_bytes()` from the array of its
  first 12 bytes.

A field that FlatBuffers or protobuf bytes leave out reads as `None`, which
their codecs return as an error, since every workload has it.

## Method

Criterion 0.8.2 times each benchmark in a loop of its own, after a warm-up of
half a second, in 50 samples over about a second. Samples grow linearly, from
about a millisecond to 40 ms, so the fastest isn't one lucky call, nor limited
by the timer, which ticks every 42 ns on Apple silicon. The slowest
benchmarks, which take more than a millisecond per call, start from one call
and take up to 2 s, as Criterion warns. The report doesn't use Criterion's
confidence intervals, so its bootstrap resamples 1,000 times rather than
100,000. The `report` binary then prints each benchmark's fastest
sample, per call, and its ratio to tafla's, or in the
[nested writes](#nested-writes) to the writer in place's, as the other
languages' comparisons report the fastest round, since load from other
processes only slows samples down. It prints the median sample too, which
load moves away from the fastest.

- Every codec is a type of its own, and each benchmark's loop is compiled for
  its codec, so nothing is shared between their loops; Rust has no JIT
  feedback to share.
- The `allocation` binary counts what each benchmark's call allocates with a
  global allocator that wraps the system's: the allocations and reallocations,
  and the bytes they ask for, over 100 calls after one, divided among them. A
  reallocation counts its new size, and freeing isn't counted. Counting adds
  an atomic addition to every allocation, so it runs apart from the timings.
- Inputs pass through `black_box()`, so that the compiler can't fold the
  constant record and fixed-size record into the code, and results are
  returned to Criterion, which passes them through `black_box()` and drops
  them within the timed loop, as a caller frees its bytes.
- Before timing, every benchmark checks that its codec reads back exactly what
  it wrote, with floats compared by their bits, and that it sums column `a` to
  the same bits. `cargo test` runs `tests/round_trip.rs`, which checks every
  codec on every workload.
- `cargo bench` builds with the workspace's release profile, with fat LTO and
  one codegen unit, so that calls inline across the crates.

Criterion doesn't interleave the codecs as the TypeScript harness does: it
runs one benchmark's samples after another's, so a burst of load can slow one
codec's samples and not another's. A benchmark's fastest sample is unaffected
unless the load lasts the whole second. Check `uptime` before a run, and
compare the fastest samples with the medians, which the report summarizes.

Until 2026-11-14, the suite warmed each benchmark up for 2 s and took 100
samples over 4 s, which took four times as long. Four runs of these settings,
interleaved with five of those on the same build, differed from them by 1.5%
in the median benchmark, and by up to 4.1% for 90% of the benchmarks, as two
runs of the old settings differed from each other by 1.6% and 5.0%. Samples
must stay long, though: 100 samples over a second after the same warm-up,
from 0.2 ms, gave faster fastest samples than the old settings for 85% of the
benchmarks, by 0.8% in the median, and read the record with tafla-gen 4%
faster in every run.

The harness is Criterion rather than divan, although divan reports the
fastest sample itself: Criterion's samples last a millisecond or more, where
divan's last about 100 ticks of the timer, 4 µs on Apple silicon, and divan
keeps a sample's results alive until it ends, so that freeing them isn't
timed. Criterion's saved baselines also compare two versions of tafla, as a
performance change needs. It doesn't print the fastest sample, which the
report reads from the samples that it saves.

## Running

```sh
uptime
cargo bench -p tafla-benchmarks --bench comparison
cargo run -p tafla-benchmarks --bin report
cargo run --release -p tafla-benchmarks --bin allocation
```

The full run takes about 3 minutes, and the allocation counts about a
second once they're built, which CI runs too. `-p tafla-benchmarks` keeps Cargo from
running the other crates' benchmark harnesses, which reject Criterion's
options, and `--bench comparison` from running the strings comparison too.
Criterion's options follow `--`: a regular expression
selects benchmarks, and `--save-baseline <name>` and `--baseline <name>`
compare two versions. `report --markdown` prints the table below.

```sh
cargo bench -p tafla-benchmarks --bench comparison -- 'document of 100,000 rows'
```

A quick run of 10 samples over 50 ms per benchmark, after a 50 ms warm-up,
checks that every benchmark works once it's built, in about 12 seconds for
the comparison and 40 for the strings comparison, which it runs too. CI runs
it after the round-trip test, with the report and the encoding report. Its
numbers mean little, and replace the last run's in the report.

```sh
cargo bench -p tafla-benchmarks -- --warm-up-time 0.05 --measurement-time 0.05 --sample-size 10 --nresamples 1000
```

`cargo test -p tafla-benchmarks --benches` runs every benchmark once, without
optimizations.

## Code checks

Clippy checks the crate with core's lints, all of `clippy::all`, `pedantic`
and `nursery`, and rustfmt formats it, with the workspace's other crates.
tafla-gen's code passes clippy's pedantic lints, which tafla-gen's tests check
it with, and its module allows the nursery lints, whose suggestions the
generator doesn't follow, such as `map_or()` for a `match` of an `Option`.
FlatBuffers' generated code keeps flatc's style, which flatc rather than this
crate would change, so its module allows the nine lints that it raises: its
`_tab` and `_fbb` names, type names written in full rather than `Self` or
elided lifetimes, and tables that derive `PartialEq` without `Eq`, and a
struct's unused lifetimes, its `Default` implemented by hand, and the `as`
casts of the raw pointers that copy its scalars. prost's messages pass as they
are.

The crate builds on Rust 1.88, the workspace's `rust-version`, so
`cargo +1.88 test` runs its tests too. Cargo's resolver picks versions of its
dependencies that support 1.88, which leaves the other crates' dependencies as
they were.

## Limitations

- Criterion doesn't interleave the codecs, as above.
- Rebuilding alone moves the smallest workloads. In a harness that linked
  two identical copies of tafla's and tafla-gen's codecs into one binary, the
  copies differed by up to 13.7% on tafla-gen's write of the record and 22.6%
  on its read of the array of structs, by an amount that stayed the same
  within a build and changed from one build to the next, as the code landed
  at other addresses. The documents and the vector moved by less than 1.5%.
  The A/A pairs here show one build's noise only, so a difference of less
  than about 10% on the record or the array of structs, between two codecs or
  two builds, may be placement alone.
- Within one build, some rows take one of two times, 4% to 14% apart, in
  each process, as the address space's randomization places the code, as
  [#371](https://github.com/snovader/tafla/issues/371) describes: the reads
  of the array of structs, prost's write of the fixed-size record and
  tafla-gen's write of the record, among others. The results take the
  fastest of three processes for each benchmark, which makes the faster time
  likelier but doesn't assure it.
- The Apple M2 Pro has 6 performance and 4 efficiency cores, and macOS can move
  the benchmark's thread to an efficiency core when others are busy.
- Only a little-endian host was timed. On a big-endian host, tafla's
  `to_cow()` copies its columns, swapping their bytes, and rkyv's archives
  are little-endian too.
- Only macOS's allocator was timed, which every codec's allocations depend on.
- FlatBuffers' builder starts empty and doubles by copying, and rmp-serde's and
  rkyv's buffers grow by doubling too. A `FlatBufferBuilder` with the
  message's capacity, or reused with `reset()`, would make writing cheaper,
  but the TypeScript comparison doesn't reuse its builder either.
- prost copies the input's columns into its message, which a caller that
  builds its values in prost's messages wouldn't.
- rmp-serde packs each item of the vector as one flat map of its three
  floats, from the workloads' flat `Item`, as msgpackr does in TypeScript.
  tafla, tafla-gen, FlatBuffers and prost nest a table or message of `first`
  and `second` in each item.
- rkyv reads only aligned bytes: `access()` returns an error for an archive
  that isn't aligned, so the harness keeps its bytes in the `AlignedVec` that
  `to_bytes()` returns. tafla reads bytes at any address, and `to_cow()`
  copies an array that isn't aligned.
- rkyv's vector of nested tables is an array of structs, the same archive as
  its array of structs, so tafla's array of structs is the like-for-like
  comparison with it.
- The allocation counts depend on the allocator's sizes only through
  `realloc()`'s new sizes, which each crate chooses, and not on what macOS's
  allocator rounds them to.
- rmp-serde's `to_vec()` packs structs as arrays without their field names,
  which is smaller than `to_vec_named()`'s maps, but needs the reader to know
  the fields' order, as a schema would, so the other languages' MessagePack
  codecs pack maps, but for the array of structs, whose fixed shape every
  language packs as arrays.
- Summing floats one after another into an `f64` is bound by the latency of
  each addition, about 0.86 ns here, so tafla, FlatBuffers and rkyv sum the
  large document's column in the same time. The small document's 100
  additions take less than 100 latencies per call, since the processor
  overlaps a call's additions with the next call's.
- rkyv validates the record's archive once, in `access()`, where bytecheck
  checks the name's UTF-8 with simdutf8, and then reads each field at a fixed
  offset. tafla reads each field at the offset that the table stores, and
  checks each read's range, and here reads the record in 5.0 ns against
  rkyv's 5.3 ns. Before tafla's getters were inlined into their callers, in
  a separate measurement interleaved in one binary, rkyv read the record in
  4.1 ns and tafla-gen in 6.9 ns, and reading its fields at fixed positions,
  with the same check of the name, took 3.2 ns. tafla's runtime checks a
  short name for ASCII first, in place, without a dependency, and took
  about 12 ns with `str::from_utf8()` alone.

## Results

One sequence of runs on 2026-12-15, of `main` at 1ca5d4a3, on an Apple M2
Pro with 32 GB in macOS 27.0.1, with rustc 1.100.0, the workspace's release
profile and Criterion 0.8.2. It held the machine's benchmark lock throughout:
this comparison, then the [strings comparison](#strings) and the
[lists of strings](#lists-of-strings), and then the `allocation` and
`encoding` binaries. Each of the comparison's 19 groups ran in a `cargo bench`
of its own, three times, saved as three Criterion baselines, with the three
taking turns to go first, and `report --baseline` pooled them, so that each
benchmark's fastest sample is the fastest of three processes'. Each process
started once the 1-minute load average was below 3, on the 10 cores, and it
was between 1.97 and 3.59 at their starts and ends, with a median of 2.34.
The median sample was within 5% of the fastest for 95 of the 99 benchmarks,
and at most 9.9% above it, for tafla-gen's read of the fixed-size record.

The three processes' fastest samples agreed within 2% for 84 of the 99
benchmarks and within 5% for 94. Of the others, rkyv's write of the large
document took 15.3, 15.5 and 18.5 µs, and FlatBuffers' 106 to 112 µs.
tafla-gen's write of the record, by 10.5%, and tafla's and rkyv's reads of
the array of structs, by 10.2% and 8.5%, are rows that take one of two times
in each process, as [Limitations](#limitations) describes.

Fastest sample in µs per call, and its ratio to tafla's:

| Benchmark                                          |    tafla |    flatbuffers |          prost |        rmp-serde |             rkyv |      to_le_bytes |
| -------------------------------------------------- | -------: | -------------: | -------------: | ---------------: | ---------------: | ---------------: |
| record: serialize                                  |   0.0587 |  0.296 (5.05×) | 0.0494 (0.84×) |    0.134 (2.29×) |   0.0621 (1.06×) |                  |
| record: deserialize                                |  0.00499 | 0.0403 (8.08×) | 0.0412 (8.26×) |   0.0448 (8.98×) |  0.00528 (1.06×) |                  |
| document of 100 rows: serialize                    |    0.113 |  0.605 (5.34×) |  0.556 (4.91×) |    1.262 (11.1×) |    0.188 (1.66×) |                  |
| document of 100 rows: deserialize                  |  0.00968 |  0.361 (37.3×) |   1.341 (139×) |     1.376 (142×) |   0.0811 (8.37×) |                  |
| document of 100 rows: sum a column per element     |   0.0356 |  0.160 (4.50×) |  1.397 (39.2×) |    1.441 (40.5×) |   0.0422 (1.18×) |                  |
| document of 100,000 rows: serialize                |     16.1 |  106.1 (6.59×) |  440.2 (27.3×) |    824.0 (51.2×) |     15.3 (0.95×) |                  |
| document of 100,000 rows: deserialize              |  0.00968 | 218.4 (22554×) | 759.9 (78481×) | 1265.4 (130675×) |     15.3 (1578×) |                  |
| document of 100,000 rows: sum a column per element |     85.5 |   85.7 (1.00×) |  850.4 (9.94×) |   1351.4 (15.8×) |     85.5 (1.00×) |                  |
| vector of 100 nested tables: serialize             |    3.148 |  3.683 (1.17×) |  1.350 (0.43×) |    2.806 (0.89×) |  0.0402 (0.013×) |                  |
| vector of 100 nested tables: deserialize           |    0.233 |  5.013 (21.5×) |  2.474 (10.6×) |    3.255 (14.0×) |   0.0306 (0.13×) |                  |
| array of 100 structs: serialize                    |    0.145 |  0.573 (3.96×) |  0.925 (6.39×) |    1.382 (9.55×) |   0.0402 (0.28×) |                  |
| array of 100 structs: deserialize                  |   0.0285 |  0.100 (3.52×) |  1.918 (67.2×) |    1.540 (54.0×) |   0.0282 (0.99×) |                  |
| fixed-size record: serialize                       | 0.000709 |   0.179 (253×) | 0.0226 (31.9×) |    0.0837 (118×) |   0.0197 (27.8×) | 0.000707 (1.00×) |
| fixed-size record: deserialize                     |  0.00117 | 0.0234 (19.9×) | 0.0104 (8.89×) |   0.0269 (22.9×) | 0.000986 (0.84×) | 0.000665 (0.57×) |

- tafla reads a document in 9.7 ns at 100 rows and at 100,000, since its
  columns are slices of the bytes. rkyv reads in place too, but copies its
  columns into `Vec`s, in 81 ns for 100 rows and 15.3 µs for 100,000.
  FlatBuffers copies them through its iterator in 218 µs, and prost and
  rmp-serde parse every element, in 0.76 and 1.27 ms.
- tafla writes the large document in 16.1 µs and rkyv in 15.3 µs, both
  copying the columns whole. FlatBuffers, prost and rmp-serde write them
  element by element, 6.6 to 51 times slower than tafla. Copying the columns
  into prost's message took about 16 µs of its write, in a separate
  measurement. This write moves from process to process: tafla's three took
  16.1 to 16.5 µs, and rkyv's 15.3 to 18.5 µs. rkyv, with the same code,
  took 19.3 µs on 2026-11-14 and 15.5 µs on 2026-11-08, so which of the two
  writes it faster changes from run to run.
- Summing the 100,000 floats takes 85.5 µs through tafla's, FlatBuffers' and
  rkyv's accessors alike, bound by the additions. Summing 100 takes tafla
  36 ns, rkyv 42 ns and FlatBuffers 160 ns. FlatBuffers' extra 124 ns doesn't
  grow with the rows, which suggests that it's opening the document, which
  `flatbuffers::root()` verifies. prost and rmp-serde decode the whole
  document first.
- tafla reads the record in 5.0 ns, rkyv in 5.3 ns, at fixed offsets once
  it's validated, and the others in 40 to 45 ns. prost writes it fastest, in
  49 ns, then tafla in 59 ns and rkyv in 62 ns.
- tafla's builder records the vector of 100 nested tables in place, and
  writes it in 3.1 µs, against prost's 1.35 µs, rmp-serde's 2.8 µs and
  FlatBuffers' 3.7 µs, in 4 allocations of 32,536 bytes, most of them the
  builder's records of the items and their fields. A builder for each of its
  200 tables took 8.8 µs, in 208 allocations, on 2026-11-13. rkyv's vector
  is an array of structs, whose items are 12 bytes each, inline: it writes
  it in 40 ns and reads it in 31 ns, against tafla's 0.23 µs, and compares
  like for like with tafla's array of structs.
- When the builder began to record nested tables in place, the small
  document's write took longer than when its columns were nested from a
  builder of their own: in an interleaved measurement on 2026-11-14, of
  tafla's write built at each commit, it took 168 ns before the builder
  recorded tables in place, 175 ns after, with the columns from a builder
  still, and 197 ns once the codec recorded them in place. The builder has
  since inlined the recording of a field into each setter, and frees its
  records as a whole in `into_bytes()`, and the write takes 113 ns.
- tafla writes the 100 structs in 145 ns, against 3.1 µs for the same items as
  nested tables, and reads them in 29 ns, against 233 ns. rkyv, whose archive
  is the same for both shapes, writes them in 40 ns and reads them in 28 ns,
  and tafla-gen's code writes them in 34 ns.
- FlatBuffers writes its vector of structs in 573 ns and reads it in 100 ns,
  including `flatbuffers::root()`'s verification. prost and rmp-serde write
  and parse each struct's three fields, in 0.93 to 1.4 µs and 1.5 to 1.9 µs.
- tafla and `to_le_bytes` write the fixed-size record in 0.71 ns alike, with
  the same code. Reading it takes `from_le_bytes()` 0.67 ns, rkyv 0.99 ns and
  tafla's `TableReader` getters 1.17 ns, which check each read's range. The
  other crates allocate a `Vec` for each record, and take 20 to 179 ns to
  write it and 10 to 27 ns to read it.

tafla-gen's code, in the same run, and its ratio to tafla's:

| Benchmark                                          |    tafla |        tafla-gen |
| -------------------------------------------------- | -------: | ---------------: |
| record: serialize                                  |   0.0587 |   0.0200 (0.34×) |
| record: deserialize                                |  0.00499 |  0.00499 (1.00×) |
| document of 100 rows: serialize                    |    0.113 |   0.0441 (0.39×) |
| document of 100 rows: deserialize                  |  0.00968 |  0.00968 (1.00×) |
| document of 100 rows: sum a column per element     |   0.0356 |   0.0357 (1.00×) |
| document of 100,000 rows: serialize                |     16.1 |     16.0 (0.99×) |
| document of 100,000 rows: deserialize              |  0.00968 |  0.00968 (1.00×) |
| document of 100,000 rows: sum a column per element |     85.5 |     85.5 (1.00×) |
| vector of 100 nested tables: serialize             |    3.148 |   0.119 (0.038×) |
| vector of 100 nested tables: deserialize           |    0.233 |    0.244 (1.05×) |
| array of 100 structs: serialize                    |    0.145 |   0.0338 (0.23×) |
| array of 100 structs: deserialize                  |   0.0285 |   0.0312 (1.09×) |
| fixed-size record: serialize                       | 0.000709 | 0.000709 (1.00×) |
| fixed-size record: deserialize                     |  0.00117 | 0.000766 (0.65×) |

Bytes allocated per call, and the allocations and reallocations that ask for
them, which the `allocation` binary counts:

| Benchmark                                          |         tafla |     tafla-gen |    flatbuffers |          prost |      rmp-serde |          rkyv | to_le_bytes |
| -------------------------------------------------- | ------------: | ------------: | -------------: | -------------: | -------------: | ------------: | ----------: |
| record: serialize                                  |       444 (2) |        60 (1) |        296 (7) |         63 (2) |        120 (4) |        80 (2) |             |
| record: deserialize                                |         0 (0) |         0 (0) |          0 (0) |         16 (1) |          0 (0) |         0 (0) |             |
| document of 100 rows: serialize                    |     1,680 (2) |     1,296 (1) |     4,136 (11) |      2,459 (5) |      4,088 (9) |     3,600 (4) |             |
| document of 100 rows: deserialize                  |         0 (0) |         0 (0) |      1,200 (3) |     3,040 (19) |      1,200 (3) |     1,200 (3) |             |
| document of 100 rows: sum a column per element     |         0 (0) |         0 (0) |          0 (0) |     3,040 (19) |      1,200 (3) |         0 (0) |             |
| document of 100,000 rows: serialize                | 1,200,480 (2) | 1,200,096 (1) | 4,194,344 (21) |  2,387,519 (5) | 4,194,296 (19) | 3,670,032 (4) |             |
| document of 100,000 rows: deserialize              |         0 (0) |         0 (0) |  1,200,000 (3) | 3,145,696 (49) |  1,200,000 (3) | 1,200,000 (3) |             |
| document of 100,000 rows: sum a column per element |         0 (0) |         0 (0) |          0 (0) | 3,145,696 (49) |  1,200,000 (3) |         0 (0) |             |
| vector of 100 nested tables: serialize             |    32,536 (4) |     3,208 (1) |     8,632 (13) |      3,500 (2) |     8,184 (10) |     2,048 (1) |             |
| vector of 100 nested tables: deserialize           |     1,200 (1) |     1,200 (1) |      1,200 (1) |      5,232 (7) |      1,200 (1) |     1,200 (1) |             |
| array of 100 structs: serialize                    |     2,792 (3) |     1,208 (1) |     5,336 (12) |      2,900 (2) |      4,088 (9) |     2,048 (1) |             |
| array of 100 structs: deserialize                  |     1,200 (1) |     1,200 (1) |      1,200 (1) |      3,024 (6) |      1,200 (1) |     1,200 (1) |             |
| fixed-size record: serialize                       |         0 (0) |         0 (0) |        104 (5) |         16 (1) |         56 (3) |        16 (1) |       0 (0) |
| fixed-size record: deserialize                     |         0 (0) |         0 (0) |          0 (0) |          0 (0) |          0 (0) |         0 (0) |       0 (0) |

- tafla-gen writes the vector of 100 nested tables in 119 ns, against 3.1 µs
  with tafla's builder, in one allocation against 4: the table's 3,208
  bytes. Each item's fields have sizes that the schema fixes, so the
  generated code sizes the 100 items in one call, and copies each item's
  bytes whole, from its `to_bytes()`, converting each of the workload's
  items as it writes it.
- tafla-gen writes the record and the small document 2.9 and 2.6 times as
  fast as tafla's builder, in 20 and 44 ns against 59 and 113 ns, each in one
  allocation of the table's exact length. It writes the record whole, its
  fields at constant positions before its name, without a sizer.
- tafla-gen and tafla's builder write the large document in 16.0 and
  16.1 µs, since the builder writes through the same `TableWriter`, into a
  table of its exact length. Both copy the columns' 1.2 MB into it, and the
  builder's other allocation is its record of fields, 384 bytes: room for 8
  fields of 48 bytes, which the document's four fields and its columns'
  four, recorded among them, fill.
- tafla-gen writes the array of structs in 34 ns, against 145 ns, and faster
  than rkyv, in 40 ns. The generated code writes the structs straight into
  the table with `TableWriter::set_structs()`, converting each of the
  workload's items as it writes it: 1,208 bytes in one allocation, the
  table's, against the builder's 2,792 in 3.
- tafla-gen reads the record and the documents in the same time as the
  hand-written reads, since both inline every getter, and sums the column in
  the same time. It reads the vector in 244 ns against 233 ns, and the array
  of structs in 31 ns against 29 ns, a read that takes one of two times in
  each process. Its getter of the vector returns a view, which reads each
  item when it's asked for, so reading the vector allocates only the
  workload's `Vec` of items, as tafla's does.
- tafla, tafla-gen and `to_le_bytes` write the fixed-size record, with the
  same code, in 0.707 to 0.709 ns. tafla-gen reads it with `from_le_bytes()`,
  in 0.77 ns, against 1.17 ns with `TableReader`'s getters, and 0.67 ns with
  `to_le_bytes`'s `from_le_bytes()`.

`cargo run -p tafla-benchmarks --bin encoding` printed:

```
Encoded size (bytes)
                        record     doc 100  doc 100000      vector     structs       fixed
  tafla                     60        1296     1200096        3208        1208          12
  tafla-gen                 60        1296     1200096        3208        1208          12
  flatbuffers               72        1328     1200128        2832        1224          32
  prost                     47        1243     1187503        1900        1700          16
  rmp-serde                 53        1573     1499239        3510        1604          24
  rkyv                      48        1272     1200072        1208        1208          12
  to_le_bytes                                                                           12

Truncated document of 100000 rows: deserialize()
  tafla             600048 B  returned an error: Read exceeds the supplied buffer: 400000 bytes at 400092 of
  tafla                 24 B  returned an error: Read exceeds the supplied buffer: 8 bytes at 24 of 24
  tafla-gen         600048 B  returned an error: Read exceeds the supplied buffer: 400000 bytes at 400092 of
  tafla-gen             24 B  returned an error: Read exceeds the supplied buffer: 8 bytes at 24 of 24
  flatbuffers       600064 B  returned an error: Range [800124, 800128) is out of bounds.
  flatbuffers           24 B  returned an error: Range [32, 40) is out of bounds.
  prost             593751 B  returned an error: failed to decode Protobuf message: Document.columns: buffer
  prost                 24 B  returned an error: failed to decode Protobuf message: Document.name: buffer und
  rmp-serde         749619 B  returned an error: IO error while reading data: failed to fill whole buffer
  rmp-serde             24 B  returned an error: IO error while reading data: unexpected end of file
  rkyv              600036 B  returned an error: unaligned pointer: ptr 0x00000078077be7ac unaligned for alig
  rkyv                  24 B  returned an error: subtree pointer overran range: ptr 0x0000000103a6d360 size 5
```

Every crate rejects the truncated document with an error, and none panics.
rkyv finds an archive's root at the end of its bytes, so a truncated archive
has another root. Its errors describe the failure only in builds with debug
assertions, as this one is; in release builds, they say only that it failed.
The sizes of tafla, FlatBuffers and protobuf are the other languages', and
rmp-serde's are msgpack-core's in Java, which packs floats as float32s too.
The array of structs takes 1,208 bytes in tafla and rkyv, 1,200 of them the
structs', and 1,224 in FlatBuffers. protobuf's 1,700 bytes give each struct a
tag and a length, and each float a tag, and rmp-serde's 1,604 an array header
for each struct and a type byte for each float.

### Reading items through views

The four groups that read tafla's items, and the group that reads the
vector of sized tables, from the same run.
`cargo bench -p tafla-benchmarks --bench comparison -- item` runs them alone.

Fastest sample in µs, and its ratio to `TableReader`'s by hand:

| Benchmark                                       |   tafla |       tafla-gen |   tafla-gen A/A |
| ----------------------------------------------- | ------: | --------------: | --------------: |
| vector of 100 nested tables: read the last item | 0.00411 | 0.00409 (1.00×) | 0.00411 (1.00×) |
| vector of 100 nested tables: sum every item     |   0.181 |   0.181 (1.00×) |   0.181 (1.00×) |
| array of 100 structs: read the last item        | 0.00205 | 0.00205 (1.00×) | 0.00205 (1.00×) |
| array of 100 structs: sum every item            |  0.0590 |  0.0574 (0.97×) |  0.0574 (0.97×) |
| vector of 100 sized tables: read the last item  | 0.00411 |                 |                 |

None of them allocates.

- `iter()` of the vector's view, which the generated getter `items()`
  returns, sums every item in 181 ns, as `TableReader`'s getters by hand do.
  The view's loop compiles to the same instructions as the hand-written one:
  each generated getter reads with a `TableReader` in the table's layout, a
  constant. Readers that held a `TableReader` took 437 to 449 ns in runs of
  the code before, on 2026-11-02: a function that takes a reader and isn't
  inlined, as the one that sums an item wasn't, read the reader's layout from
  memory, and branched on its offset size at every read. A getter that
  collected the items' readers into a `Vec` first took 466 ns, on
  2026-11-13.
- `get()` of the view reads the last item in 4.1 ns, as the hand-written
  reads do, now that the reader's `field_offset()` and `get_in_place()` are
  inlined into them: on 2026-11-14 the view took 6.5 ns and the reads by hand
  8.0 ns, where the compiler called `field_offset()` out of line for one of
  the reads. A getter that collected every item's reader first took 141 ns,
  on 2026-11-13.
- `Vector::get()` reads the last of the vector of sized tables, as a table
  of its own, from its start to its end, in 4.1 ns, as long as
  `get_in_place()` reads the last nested table.
- The view of an array of structs reads its last struct in 2.1 ns, as the
  hand-written reads do, since the compiler reads only the last struct, and
  every way sums the array in 57 to 59 ns.

## Strings

`benches/strings.rs` compares how tafla and the comparison's other crates
write and read strings, as the TypeScript suite's `yarn bench:strings`,
Java's `StringsBenchmark` and C++'s `tafla_strings` do. The comparison's
workloads hold one string, of 16 bytes of ASCII, which reaches one branch of
tafla's UTF-8 check. Each table here holds 16 distinct strings of one shape
and nothing else, so that a call spends most of its time on their UTF-8. By
the length of each string in bytes, they are:

- 16 empty strings, which time what a call takes without any: the table, its
  offsets and lengths, and the crate's own work
- ASCII of 8, 16, 64, 256 and 1,024 bytes
- 8 characters with one of 2 bytes, 16 with two of 2 bytes, 15 with one of 4
  bytes, and 8, 32 and 256 characters of 3 bytes
- 31 and 33 characters with the last of 2 bytes, 16 characters of 2 bytes
  and of 3 bytes, and 40 with every fourth of 2 bytes, as in Latin prose:
  32 to 50 bytes, which part blocks of 16 bytes below a chunk of 64
- 64 bytes of characters of 2, 3 and 4 bytes, and about 1,024 bytes of them:
  32 and 512 characters of 2 bytes, 22 and 342 of 3 bytes, which take 66 and
  1,026 bytes, and 16 and 256 of 4 bytes
- 256 and 1,024 bytes of ASCII with a character of 2 bytes first, and with
  one last

The characters of 2 bytes are Latin-1 letters, those of 3 bytes CJK
ideographs, and those of 4 bytes emoji. `src/string_workloads.rs` ports the
TypeScript suite's generator, with its seeds, its alphabets and its lengths
in characters, so that the shapes that both suites have hold the same bytes,
and `tests/string_workloads.rs` checks every shape against a hash of the
bytes that the TypeScript generator made of it. The TypeScript suite's shapes
of 32 and 33 characters of ASCII sit on V8's limits, and are left out. The
shapes that the C++ suite has too, such as 512 characters of 2 bytes, take
its seeds, and hold its strings, and those of 16 characters of 2 and 3
bytes, of 40 characters, and of 22, 342 and 1,023 characters are Rust's
alone.

tafla's `get_str()` checks whether a string is ASCII, and then checks it as
UTF-8 if it isn't. It tests 8 bytes at a time below 64 bytes, as
`is_ascii()` does, and calls `is_ascii()` from 64, which on aarch64 tests
blocks of 64 bytes with NEON. From 16 bytes, it checks UTF-8 with a
validator of its own, with NEON on aarch64 and SSSE3 on x86-64: Keiser and
Lemire's lookups, 16 bytes at a time, which skip chunks of 64 bytes of
ASCII. Shorter strings, and every string on other targets, it checks with
`str::from_utf8()`, which skips ASCII two words at a time where they're
aligned and checks every other character on its own. simdutf8, with which
rkyv's bytecheck checks strings, checks blocks of 64 bytes with NEON, and
strings shorter than 64 bytes with `str::from_utf8()`. So the shapes of 16
to 64 bytes that aren't ASCII part tafla's check from simdutf8's, those of
1,024 bytes compare the two with SIMD, and those with one character of 2
bytes first or last show what a check that skips ASCII first costs when the
character comes late.

Each crate writes the 16 strings as it would an array of them, except tafla,
whose string fields the comparison times, rather than a vector of strings,
which [Lists of strings](#lists-of-strings) times:

- **tafla** writes a table of 16 string fields with a `TableBuilder`'s
  `set_str()` and reads each with `get_str()`. **tafla-gen**'s code of
  `strings.tafla`, in `src/codecs/tafla_gen_strings/`, writes the same table
  from its generated fields, which borrow the strings, with a `TableSizer`
  and a `TableWriter`, and reads each string with its getter, which calls
  `get_str()`. `strings.tafla` is a copy of the other strings suites' schema.
  Both write the same bytes, which the suite checks.
- **flatbuffers** writes a vector of strings with `create_string()`, with a
  table written by hand in the shape that flatc generates from
  `table Strings { items: [string]; }`, and reads it after
  `flatbuffers::root()` verifies the message, which checks every string with
  `str::from_utf8()`.
- **prost** writes a repeated string,
  `message Strings { repeated string items = 1; }`, with `encode_to_vec()`,
  from a message that copies the input's strings, and reads it with
  `decode()`, which copies each string into a `String` that it allocates and
  checks it with `str::from_utf8()`.
- **rmp-serde** packs an array of strings with `to_vec()`, and unpacks it
  with a visitor that borrows each string from the bytes once rmp-serde has
  checked it with `str::from_utf8()`, since serde's own array of `Cow`s would
  copy them.
- **rkyv** archives an array of 16 strings with `to_bytes()`, and reads them
  in place after `access()` validates the archive, where bytecheck checks
  every string with simdutf8.

Each read returns the 16 strings in an array of `Cow<str>`s: borrowed from
the bytes, but prost's, which moves its `String`s out of the message.
Criterion drops each result within its loop, alike for every codec, and
nothing reads the strings' characters after a codec returns them. Before
timing, every codec must read back every string, which `tests/round_trip.rs`
checks too, and each group times tafla's codec again, as an A/A pair that
shows the harness's noise between two timings of the same code. The compiler
merges the pair's write loop with tafla's, and both read loops call one
`deserialize()`, so the pair doesn't show what a loop's address adds to a
time.

```sh
uptime
cargo bench -p tafla-benchmarks --bench strings -- --save-baseline round-1
STRINGS_REVERSE=1 cargo bench -p tafla-benchmarks --bench strings -- --save-baseline round-2
cargo run -p tafla-benchmarks --bin report -- --markdown --baseline round-1 --baseline round-2
cargo run --release -p tafla-benchmarks --bin allocation -- --strings
cargo run -p tafla-benchmarks --bin encoding -- --strings
```

Criterion runs one codec's samples after another's, so a round runs each
group's codecs in the order that the results list them, or in reverse with
`STRINGS_REVERSE=1`, so that rounds alternate it. `report --baseline` reads
the rounds that `--save-baseline` saved and pools their samples, in the
order that the first round named ran them, and fails if a benchmark is in
some of the rounds that it names and not in the others. A round takes about
11 minutes. A
regular expression selects shapes, such as `-- '× 64 chars'`, and the quick
run's options above run every benchmark briefly. `allocation --strings`
counts each call's allocations, and `encoding --strings` prints each crate's
encoded sizes.

### Limits of the comparison

- The crates check UTF-8 in different ways: tafla with `is_ascii()` and then
  `str::from_utf8()`, flatbuffers, prost and rmp-serde with
  `str::from_utf8()` alone, and rkyv with simdutf8. tafla's runtime depends
  only on the standard library, which simdutf8 isn't part of.
- They check strings at different times. flatbuffers and rkyv check every
  string of a message when it's opened, prost and rmp-serde as they parse it,
  and tafla a string when its getter reads it. Each codec reads every string
  here, so the times compare, but a reader of some of the strings checks only
  those with tafla.
- prost copies each string, as it parses the message, into a `String` that it
  allocates, and its message's `Vec` of them grows by doubling. A write
  copies the input's strings into a message first, as a caller that keeps its
  values would.
- flatbuffers' builder starts empty and doubles by copying, as in the
  comparison, and so do rmp-serde's `Vec` and rkyv's `AlignedVec`.
- tafla's builder records each field in a `Vec` that it allocates, and then
  writes the table into one of its own. tafla-gen's code counts the table's
  length first and allocates it alone.
- rkyv writes a string of up to 8 bytes within its 8-byte slot of the array,
  rather than after it.
- Only aarch64 was timed, where `is_ascii()` and simdutf8 use NEON, which
  every aarch64 processor has. On x86-64, `is_ascii()` uses SSE2, but
  bytecheck builds simdutf8 without its `std` feature, which detects AVX2 and
  SSE 4.2 as it runs, so simdutf8 checks with `str::from_utf8()` there unless
  the build targets a processor that has them.

### Results

Four rounds in the sequence of the comparison's [Results](#results), on
2026-12-15, of `main` at 1ca5d4a3, on the Apple M2 Pro with 32 GB in macOS
27.0.1, with rustc 1.100.0 and the workspace's release profile, Criterion
0.8.2, flatbuffers 26.12.11, prost 0.14.6, rmp-serde 1.3.1, and rkyv 0.8.18
with bytecheck 0.8.3 and simdutf8 0.1.5. Each round took 11 minutes, and they
ran each group's codecs in alternating order: forward, reverse, forward,
reverse. The 1-minute load average was between 1.26 and 1.97 at the rounds'
starts and ends, on the 10 cores, and below 3 as each started. The four
rounds' fastest samples were within 5% of each other for 370 of the 378
benchmarks, and within 16.3% for all of them, and the median of the four
rounds' samples was within 5% of the fastest for 360, and at most 15.1%
above it. The rows that moved most were rkyv's writes of about 1,024 bytes,
which took one of two times from round to round: 0.85 to 0.88 µs or 0.98
to 0.99 µs for 256 characters of 4 bytes. tafla's A/A pair was within 2.8%
of tafla's in every benchmark, and within 2% in 44 of the 54.

Fastest sample of the four rounds in µs per call, and its ratio to tafla's,
with the length of each string in bytes:

| Serialize 16 strings of        | Bytes | tafla |      tafla-gen |   flatbuffers |          prost |     rmp-serde |           rkyv |
| ------------------------------ | ----: | ----: | -------------: | ------------: | -------------: | ------------: | -------------: |
| empty                          |     0 | 0.137 | 0.0395 (0.29×) | 0.397 (2.90×) | 0.0879 (0.64×) | 0.108 (0.79×) | 0.0576 (0.42×) |
| 8 chars of ASCII               |     8 | 0.141 | 0.0631 (0.45×) | 0.454 (3.22×) |  0.366 (2.60×) | 0.234 (1.66×) | 0.0619 (0.44×) |
| 8 chars, one of 2 bytes        |     9 | 0.143 | 0.0594 (0.41×) | 0.443 (3.09×) |  0.370 (2.58×) | 0.234 (1.63×) |  0.257 (1.79×) |
| 16 chars of ASCII              |    16 | 0.143 | 0.0759 (0.53×) | 0.451 (3.15×) |  0.381 (2.66×) | 0.267 (1.87×) |  0.266 (1.86×) |
| 16 chars, two of 2 bytes       |    18 | 0.174 | 0.0767 (0.44×) | 0.453 (2.61×) |  0.405 (2.34×) | 0.269 (1.55×) |  0.226 (1.30×) |
| 15 chars, one of 4 bytes       |    18 | 0.174 | 0.0774 (0.45×) | 0.455 (2.62×) |  0.407 (2.34×) | 0.262 (1.51×) |  0.225 (1.30×) |
| 8 chars of 3 bytes             |    24 | 0.180 | 0.0819 (0.45×) | 0.523 (2.91×) |  0.411 (2.29×) | 0.278 (1.55×) |  0.230 (1.28×) |
| 16 chars of 2 bytes            |    32 | 0.185 | 0.0875 (0.47×) | 0.515 (2.79×) |  0.422 (2.28×) | 0.286 (1.55×) |  0.277 (1.50×) |
| 31 chars, last of 2 bytes      |    32 | 0.183 | 0.0874 (0.48×) | 0.519 (2.83×) |  0.422 (2.30×) | 0.290 (1.58×) |  0.281 (1.53×) |
| 33 chars, last of 2 bytes      |    34 | 0.178 | 0.0879 (0.49×) | 0.526 (2.96×) |  0.431 (2.43×) | 0.292 (1.64×) |  0.259 (1.46×) |
| 16 chars of 3 bytes            |    48 | 0.196 | 0.0994 (0.51×) | 0.537 (2.74×) |  0.447 (2.28×) | 0.309 (1.58×) |  0.268 (1.37×) |
| 40 chars, every 4th of 2 bytes |    50 | 0.195 |  0.101 (0.52×) | 0.532 (2.72×) |  0.456 (2.34×) | 0.309 (1.58×) |  0.268 (1.37×) |
| 64 chars of ASCII              |    64 | 0.163 | 0.0620 (0.38×) | 0.618 (3.80×) |  0.395 (2.43×) | 0.286 (1.76×) |  0.269 (1.65×) |
| 32 chars of 2 bytes            |    64 | 0.163 | 0.0621 (0.38×) | 0.617 (3.79×) |  0.401 (2.46×) | 0.286 (1.76×) |  0.271 (1.67×) |
| 16 chars of 4 bytes            |    64 | 0.163 | 0.0617 (0.38×) | 0.616 (3.79×) |  0.400 (2.46×) | 0.286 (1.76×) |  0.271 (1.67×) |
| 22 chars of 3 bytes            |    66 | 0.163 | 0.0610 (0.38×) | 0.614 (3.78×) |  0.409 (2.51×) | 0.287 (1.76×) |  0.240 (1.48×) |
| 32 chars of 3 bytes            |    96 | 0.164 | 0.0652 (0.40×) | 0.616 (3.75×) |  0.420 (2.56×) | 0.307 (1.87×) |  0.240 (1.46×) |
| 256 chars of ASCII             |   256 | 0.204 |  0.104 (0.51×) | 1.010 (4.95×) |  0.486 (2.38×) | 0.372 (1.82×) |  0.391 (1.91×) |
| 255 chars, first of 2 bytes    |   256 | 0.205 |  0.104 (0.51×) | 1.012 (4.94×) |  0.484 (2.36×) | 0.370 (1.81×) |  0.389 (1.90×) |
| 255 chars, last of 2 bytes     |   256 | 0.200 |  0.103 (0.52×) | 1.008 (5.03×) |  0.484 (2.42×) | 0.368 (1.84×) |  0.388 (1.94×) |
| 256 chars of 3 bytes           |   768 | 0.302 |  0.193 (0.64×) | 1.532 (5.07×) |  0.783 (2.59×) | 0.618 (2.05×) |  0.573 (1.90×) |
| 1,024 chars of ASCII           | 1,024 | 0.349 |  0.251 (0.72×) | 2.531 (7.26×) |  0.915 (2.62×) | 0.727 (2.09×) |  0.913 (2.62×) |
| 1,023 chars, first of 2 bytes  | 1,024 | 0.343 |  0.241 (0.70×) | 2.494 (7.28×) |  0.913 (2.66×) | 0.735 (2.14×) |  0.894 (2.61×) |
| 1,023 chars, last of 2 bytes   | 1,024 | 0.341 |  0.241 (0.71×) | 2.517 (7.38×) |  0.912 (2.67×) | 0.733 (2.15×) |  0.963 (2.82×) |
| 512 chars of 2 bytes           | 1,024 | 0.333 |  0.241 (0.72×) | 2.514 (7.56×) |  0.913 (2.75×) | 0.717 (2.15×) |  0.963 (2.90×) |
| 256 chars of 4 bytes           | 1,024 | 0.343 |  0.241 (0.70×) | 2.532 (7.38×) |  0.911 (2.66×) | 0.722 (2.11×) |  0.849 (2.48×) |
| 342 chars of 3 bytes           | 1,026 | 0.335 |  0.243 (0.73×) | 2.551 (7.61×) |  0.853 (2.54×) | 0.744 (2.22×) |  0.824 (2.46×) |

| Deserialize 16 strings of      | Bytes |  tafla |      tafla-gen |   flatbuffers |         prost |      rmp-serde |           rkyv |
| ------------------------------ | ----: | -----: | -------------: | ------------: | ------------: | -------------: | -------------: |
| empty                          |     0 | 0.0411 | 0.0303 (0.74×) | 0.151 (3.68×) | 0.185 (4.50×) | 0.0943 (2.29×) | 0.0506 (1.23×) |
| 8 chars of ASCII               |     8 | 0.0431 | 0.0382 (0.89×) | 0.217 (5.03×) | 0.576 (13.4×) |  0.154 (3.57×) | 0.0742 (1.72×) |
| 8 chars, one of 2 bytes        |     9 |  0.127 |  0.125 (0.98×) | 0.227 (1.79×) | 0.627 (4.94×) |  0.174 (1.37×) |  0.165 (1.30×) |
| 16 chars of ASCII              |    16 | 0.0433 | 0.0382 (0.88×) | 0.256 (5.91×) | 0.553 (12.8×) |  0.183 (4.24×) | 0.0705 (1.63×) |
| 16 chars, two of 2 bytes       |    18 |  0.110 | 0.0992 (0.90×) | 0.295 (2.67×) | 0.767 (6.94×) |  0.271 (2.45×) |  0.259 (2.34×) |
| 15 chars, one of 4 bytes       |    18 |  0.110 | 0.0986 (0.90×) | 0.323 (2.93×) | 0.723 (6.57×) |  0.252 (2.29×) |  0.251 (2.28×) |
| 8 chars of 3 bytes             |    24 |  0.111 | 0.0992 (0.89×) | 0.355 (3.20×) | 0.831 (7.49×) |  0.290 (2.61×) |  0.291 (2.63×) |
| 16 chars of 2 bytes            |    32 |  0.108 | 0.0953 (0.89×) | 0.395 (3.67×) | 0.871 (8.09×) |  0.335 (3.12×) |  0.320 (2.97×) |
| 31 chars, last of 2 bytes      |    32 |  0.120 |  0.107 (0.89×) | 0.276 (2.29×) | 0.900 (7.49×) |  0.229 (1.90×) |  0.209 (1.74×) |
| 33 chars, last of 2 bytes      |    34 |  0.143 |  0.132 (0.93×) | 0.289 (2.03×) | 0.833 (5.84×) |  0.231 (1.62×) |  0.231 (1.62×) |
| 16 chars of 3 bytes            |    48 |  0.123 |  0.114 (0.93×) | 0.547 (4.46×) | 1.070 (8.72×) |  0.484 (3.94×) |  0.533 (4.34×) |
| 40 chars, every 4th of 2 bytes |    50 |  0.148 |  0.137 (0.93×) | 0.581 (3.93×) | 1.093 (7.40×) |  0.535 (3.62×) |  0.584 (3.95×) |
| 64 chars of ASCII              |    64 | 0.0493 | 0.0472 (0.96×) | 0.280 (5.67×) | 0.597 (12.1×) |  0.224 (4.55×) | 0.0701 (1.42×) |
| 32 chars of 2 bytes            |    64 |  0.157 |  0.151 (0.96×) | 0.659 (4.20×) | 1.126 (7.17×) |  0.591 (3.76×) |  0.162 (1.03×) |
| 16 chars of 4 bytes            |    64 |  0.158 |  0.153 (0.97×) | 0.586 (3.72×) | 1.013 (6.43×) |  0.546 (3.46×) |  0.161 (1.02×) |
| 22 chars of 3 bytes            |    66 |  0.178 |  0.170 (0.96×) | 0.851 (4.79×) | 1.328 (7.47×) |  0.756 (4.25×) |  0.263 (1.48×) |
| 32 chars of 3 bytes            |    96 |  0.198 |  0.183 (0.93×) | 1.099 (5.56×) | 1.578 (7.98×) |  1.026 (5.18×) |  0.258 (1.30×) |
| 256 chars of ASCII             |   256 | 0.0723 | 0.0708 (0.98×) | 0.336 (4.65×) | 0.900 (12.5×) |  0.271 (3.75×) |  0.103 (1.43×) |
| 255 chars, first of 2 bytes    |   256 |  0.185 |  0.190 (1.03×) | 0.334 (1.80×) | 0.905 (4.89×) |  0.277 (1.50×) |  0.196 (1.06×) |
| 255 chars, last of 2 bytes     |   256 |  0.208 |  0.200 (0.96×) | 0.347 (1.66×) | 0.959 (4.60×) |  0.298 (1.43×) |  0.207 (0.99×) |
| 256 chars of 3 bytes           |   768 |  1.076 |  1.070 (0.99×) | 6.722 (6.25×) | 7.393 (6.87×) |  6.661 (6.19×) |  1.091 (1.01×) |
| 1,024 chars of ASCII           | 1,024 |  0.169 |  0.161 (0.95×) | 0.630 (3.73×) | 1.382 (8.17×) |  0.550 (3.25×) |  0.182 (1.08×) |
| 1,023 chars, first of 2 bytes  | 1,024 |  0.295 |  0.304 (1.03×) | 0.627 (2.12×) | 1.399 (4.73×) |  0.548 (1.85×) |  0.322 (1.09×) |
| 1,023 chars, last of 2 bytes   | 1,024 |  0.412 |  0.406 (0.98×) | 0.639 (1.55×) | 1.401 (3.40×) |  0.555 (1.35×) |  0.393 (0.95×) |
| 512 chars of 2 bytes           | 1,024 |  1.410 |  1.405 (1.00×) | 8.486 (6.02×) | 9.370 (6.65×) |  8.409 (5.96×) |  1.429 (1.01×) |
| 256 chars of 4 bytes           | 1,024 |  1.410 |  1.404 (1.00×) | 7.165 (5.08×) | 7.908 (5.61×) |  7.126 (5.05×) |  1.429 (1.01×) |
| 342 chars of 3 bytes           | 1,026 |  1.429 |  1.418 (0.99×) | 8.884 (6.22×) | 9.551 (6.68×) |  8.822 (6.17×) |  1.531 (1.07×) |

Reads:

- tafla checks strings of 16 bytes or more that aren't ASCII with its own
  validator, with NEON here, and reads 16 strings of about 1,024 bytes of
  characters of 2 to 4 bytes in 1.40 to 1.43 µs, as rkyv does with simdutf8,
  in 1.43 to 1.53 µs. What such text adds to a read, over ASCII of the same
  length, is 1.24 to 1.26 µs in tafla and 1.25 to 1.35 µs in rkyv, about 13
  GB a second. flatbuffers, prost and rmp-serde check with
  `str::from_utf8()`, which checks about 2 GB a second of such text, and take
  5 to 6.9 times tafla's time for 768 bytes and more of it.
- Below 64 bytes simdutf8 checks with `str::from_utf8()`, and rkyv takes 1.62
  to 4.33 times tafla's time for the strings of 16 to 50 bytes that aren't
  ASCII. From 64 to 96 bytes it takes 1.02 to 1.48 times. Strings shorter
  than 16 bytes tafla checks with `str::from_utf8()` too: 8 characters with
  one of 2 bytes take it 127 ns, rkyv 165 ns, rmp-serde 174 ns and
  flatbuffers 227 ns.
- tafla reads 16 strings of ASCII in 41 to 49 ns up to 64 bytes, and of 1,024
  bytes in 169 ns, where `is_ascii()` checks more than 100 GB a second.
  rkyv reads ASCII in 1.08 to 1.72 times tafla's time, and flatbuffers,
  rmp-serde and prost in 3.3 to 13 times, since `str::from_utf8()` skips
  ASCII only two words at a time and they have more of their own work: for
  16 empty strings, tafla takes 41 ns, rkyv 51 ns, rmp-serde 94 ns,
  flatbuffers' verification 151 ns and prost 185 ns.
- A character of 2 bytes last in 1,023 bytes of ASCII adds 0.24 µs to tafla's
  read, where one first adds 0.13 µs: `is_ascii()` reads to the last
  character, and the validator then checks the string from its start. rkyv,
  which checks it once, reads that shape in 0.95 of tafla's time. At 256
  bytes, one last adds 23 ns more than one first.
- tafla-gen's getters read in 0.74 to 1.03 of the time that tafla's
  `get_str()` by hand takes: 30 ns against 41 ns for 16 empty strings, and
  47 ns against 49 ns for 64 bytes of ASCII.
- prost allocates each string, in 19 allocations a read, and takes 3.4 to 13
  times tafla's time.

Writes:

- tafla-gen writes the table in 0.29 to 0.73 of the time of tafla's builder,
  in one allocation of the table's exact length. The builder also allocates
  a `Vec` of 768 bytes for the records of the 16 fields, and takes 137 ns
  for 16 empty strings against tafla-gen's 40 ns.
- rkyv writes strings of up to 8 bytes in 58 to 62 ns, within their slots, in
  one allocation. Longer ones follow the array, in an `AlignedVec` that grows
  in 5 or 6 allocations, and take 1.28 to 1.94 times tafla's time up to 768
  bytes and 2.46 to 2.89 times at about 1,024.
- prost copies each string into its message, in 18 allocations, and takes
  2.28 to 2.74 times tafla's time, but 0.64 times for empty strings.
  rmp-serde takes 1.51 to 2.22 times, in 6 allocations, but 0.79 times for
  empty strings, and flatbuffers 2.6 to 7.6 times, as its builder doubles
  from empty by copying: 65,576 bytes in 15 allocations for strings of 1,024
  bytes.
- What the strings hold doesn't change a write, and a longer string doesn't
  always take longer: tafla-gen writes 16 strings of 64 bytes in 62 ns and of
  16 bytes in 76 ns, where tafla takes 163 and 143 ns. This wasn't
  investigated.

`allocation --strings` counts no allocation in a read but prost's, which
allocates 3 times for the 16 empty strings and 19 times for the others. A
write allocates twice in tafla, once in tafla-gen and 8 to 15 times in
flatbuffers. prost, rmp-serde and rkyv allocate 2, 3 and 1 times for the
empty strings, and 18, 6 and 5 or 6 times for the others, but for strings of
8 bytes, which rkyv writes in their slots, in one. `encoding --strings`
prints 128 bytes from tafla for the 16 empty strings, an offset and a length
of 4 bytes each for every string, which its characters follow; flatbuffers
writes 216, prost 32, rmp-serde 19 and rkyv 128. For strings of 1,024 bytes
the five write 16,512, 16,600, 16,432, 16,435 and 16,512 bytes.

## Lists of strings

`cargo bench -p tafla-benchmarks --bench lists` times how the code that
tafla-gen generates writes and reads lists of 10, 100 and 10,000 distinct
strings: 16 and 256 characters of ASCII, and 8 characters of 3 bytes in
UTF-8. Its lists are three kinds of the TypeScript suite's, in
`typescript/benchmarks/strings/lists/shapes.ts`, from the same generator and
seeds, which `tests/lists.rs` checks against strings that TypeScript printed.
tafla-gen generates `src/lists/generated/` from `lists.tafla`, a copy of the
TypeScript suite's schema, and writes and reads each list in two ways:

- **tafla-gen [string]**, the vector of strings, `StringList`, whose items
  are the strings' UTF-8. A `TableSizer` and a `TableWriter` write it, its
  getter's `StringVector::to_vec()` reads every string, checking their run
  of bytes as UTF-8 at once, and `StringVector::get()` reads the last from
  its ends. tafla-gen's code writes the bytes that `TableBuilder` writes,
  which the tests check.
- **tafla-gen [Name]**, how a schema holds a list of strings without one: a
  vector of tables of one string each, `NameList`. The generated code
  converts each `&str` into the fields of its table as it writes it, and
  reads each string through the generated getters.
- **tafla-gen [string] A/A**, the vector of strings again, after the vector
  of tables, an A/A pair that shows the harness's noise.

Each list is serialized, deserialized into a `Vec<&str>` borrowed from the
bytes, and read for its last string. Before timing, every way must read back
every string, and the last. The suite times them as the comparison does, in
Criterion's loops, one after another rather than interleaved, as
[Method](#method) describes, with the same samples and warm-up. Its results
go to `target/criterion-lists`, apart from the comparison's, which the
report reads when given the directory:

```sh
uptime
cargo bench -p tafla-benchmarks --bench lists
cargo run -p tafla-benchmarks --bin report -- target/criterion-lists
```

The full run of its 81 benchmarks takes about 3 minutes once it's built, and
a quick run, with the options of the comparison's above, about 30 seconds.
`cargo test -p tafla-benchmarks --test lists` checks the lists and that
every way reads them back.

### Results

Three rounds in the sequence of the comparison's [Results](#results), on
2026-12-15, of `main` at 1ca5d4a3, on the Apple M2 Pro with 32 GB in macOS
27.0.1, with rustc 1.100.0, each a process of its own of 2 minutes and a
quarter, which `report --baseline` pooled. The 1-minute load average was
between 1.25 and 2.00 at the rounds' starts and ends, on the 10 cores. The
three rounds' fastest samples agreed within 2% for 65 of the 81 benchmarks,
and within 5.7% for all of them. Criterion's median sample was within 5% of
the fastest for 79, and at most 5.8% above it, and the A/A pair agreed within
2%.

Fastest sample of the three rounds in µs per call, and its ratio to the
vector of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.0349 | 0.0637 (1.82×) | 0.0349 (1.00×) |
| 10 × 16 chars of ASCII: deserialize | 0.0296 | 0.0383 (1.29×) | 0.0296 (1.00×) |
| 10 × 16 chars of ASCII: read the last string | 0.00410 | 0.00439 (1.07×) | 0.00410 (1.00×) |
| 10 × 256 chars of ASCII: serialize | 0.0698 | 0.0780 (1.12×) | 0.0697 (1.00×) |
| 10 × 256 chars of ASCII: deserialize | 0.0473 | 0.0573 (1.21×) | 0.0476 (1.00×) |
| 10 × 256 chars of ASCII: read the last string | 0.00528 | 0.00646 (1.22×) | 0.00527 (1.00×) |
| 10 × 8 chars of 3 bytes: serialize | 0.0592 | 0.0685 (1.16×) | 0.0595 (1.01×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.0534 | 0.0816 (1.53×) | 0.0532 (1.00×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.00754 | 0.00782 (1.04×) | 0.00760 (1.01×) |
| 100 × 16 chars of ASCII: serialize | 0.216 | 0.476 (2.21×) | 0.216 (1.00×) |
| 100 × 16 chars of ASCII: deserialize | 0.0917 | 0.211 (2.30×) | 0.0913 (1.00×) |
| 100 × 16 chars of ASCII: read the last string | 0.00410 | 0.00439 (1.07×) | 0.00410 (1.00×) |
| 100 × 256 chars of ASCII: serialize | 0.582 | 0.640 (1.10×) | 0.583 (1.00×) |
| 100 × 256 chars of ASCII: deserialize | 0.274 | 0.397 (1.45×) | 0.273 (1.00×) |
| 100 × 256 chars of ASCII: read the last string | 0.00523 | 0.00646 (1.23×) | 0.00528 (1.01×) |
| 100 × 8 chars of 3 bytes: serialize | 0.449 | 0.504 (1.12×) | 0.448 (1.00×) |
| 100 × 8 chars of 3 bytes: deserialize | 0.318 | 0.643 (2.02×) | 0.318 (1.00×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.00761 | 0.00792 (1.04×) | 0.00762 (1.00×) |
| 10,000 × 16 chars of ASCII: serialize | 19.8 | 46.4 (2.34×) | 19.8 (1.00×) |
| 10,000 × 16 chars of ASCII: deserialize | 9.410 | 20.4 (2.17×) | 9.278 (0.99×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.00411 | 0.00438 (1.07×) | 0.00409 (1.00×) |
| 10,000 × 256 chars of ASCII: serialize | 75.2 | 78.5 (1.04×) | 74.8 (1.00×) |
| 10,000 × 256 chars of ASCII: deserialize | 35.2 | 42.7 (1.21×) | 35.9 (1.02×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.00528 | 0.00646 (1.22×) | 0.00528 (1.00×) |
| 10,000 × 8 chars of 3 bytes: serialize | 43.1 | 49.4 (1.15×) | 43.1 (1.00×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 29.6 | 61.8 (2.09×) | 29.6 (1.00×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.00753 | 0.00773 (1.03×) | 0.00762 (1.01×) |

- The vector of strings is written in 0.43–0.55 times the time of the vector
  of tables, whose tables the generated code writes one by one, for strings
  of 16 bytes of ASCII, and in 0.86–0.96 times for the strings of 24 and 256
  bytes, whose copies take more of the time.
- Every string is read in 0.43–0.83 times the time for lists of ASCII,
  whose run `to_vec()` checks as UTF-8 at once and slices without checking
  its ends, and in 0.48–0.65 times for strings of 3 bytes, whose ends it
  checks for character boundaries.
- The last string is found in 0.81–0.94 times the time for strings of
  ASCII, and 0.96–0.97 times for strings of 3 bytes, without a reader of a
  table around it.

The figures in `core/src/string_vector.rs` come from shorter runs of the
deserialize groups, with a way that read each string with
`StringVector::iter()`, which the suite doesn't keep: `to_vec()` read lists
of ASCII in 0.34–0.92 times its time, and lists of 3 bytes in 0.86–0.90
times.

## Nested writes

The comparison's last three groups time how tafla writes the tables nested
in two of its workloads, with the group names that every language's
comparison gives them:

- **nested writes: document of 100 rows** and **of 100,000 rows**: the
  document, with its columns in a nested table.
- **nested writes: vector of 100 nested tables**: the vector's 100 items and
  their 100 pairs, 201 tables with the root.

Each group writes its workload in three ways, which
`src/codecs/tafla/nested_writes.rs` holds:

- **in place**: the tafla codec's `serialize()`, which records every nested
  table in its parent's builder with `set_table_with()` and
  `set_vector_with()`. The others' ratios are to its time.
- **separate builders**, as every language names its builders: every
  nested table from a `TableBuilder` of its own, moved into its parent: the
  columns with `set_table(columns)`, each pair into its item with
  `set_table(pair)`, and the items, in a `Vec`, with `set_vector(items)`.
- **borrowed builders**, which Rust and C++ add: the same builders,
  borrowed, with `set_table(&columns)`, `set_table(&pair)` and
  `set_vector(items.iter())`. The pairs are built first, into a `Vec` that
  the items borrow, and both `Vec`s live until the root is written.

Every call builds the root, its nested tables and the `Vec`s that attach
them, and writes the root with `into_bytes()`, so each way times all of its
own work; only the input is prepared beforehand. The ways time their calls
as the comparison's other writes do, in the same loop with the same black
boxes. Before timing, each way must write exactly the bytes that the writer
in place writes, and read back as the input, floats by their bits, through
the tafla codec's reader, which checks the document's version. `cargo test`
runs the same checks in `tests/round_trip.rs`, and the `allocation` binary
counts the ways' calls after them.

Criterion names each benchmark `<group>/<variant>`, as
`nested writes: vector of 100 nested tables/separate builders`, and keeps its
results in a directory whose name replaces the `:`, as
`nested writes_ vector of 100 nested tables/separate builders`; its
`benchmark.json` holds the names as they are. The report prints the nested
writes in a table of their own, with each way's ratio to the writer in
place's time, whatever order they ran in. A run filtered to leave the writer
in place out prints its group without ratios.

Criterion's directory keeps the last results of every benchmark that has run,
and the report reads all of them, so a filtered run reports the benchmarks it
left out as an earlier run left them. Give a run whose report matters a
directory of its own, by an absolute path, since `cargo bench` runs the
benchmarks from `benchmarks/` and `cargo run` the report from `rust/`:

```sh
uptime
export CRITERION_HOME="$PWD/target/criterion-nested-writes"
rm -rf "$CRITERION_HOME"
for round in 1 2 3; do
  cargo bench -p tafla-benchmarks --bench comparison -- 'nested writes' --save-baseline "round-$round"
done
cargo run -p tafla-benchmarks --bin report -- --markdown --baseline round-1 --baseline round-2 --baseline round-3
cargo run --release -p tafla-benchmarks --bin allocation
```

Criterion runs the three ways one after another in each round, as
[Method](#method) describes, rather than interleaved, and the groups have no
A/A pair, as the comparison's other writes don't, so compare the rounds'
fastest samples with each other before reading a ratio. These groups
have no published results yet: run them on a quiet machine, as the
comparison's [Results](#results) were, before quoting their times.

## Nested builders

`cargo bench -p tafla-benchmarks --bench builders` times how
`TableBuilder` writes tables nested in one another, in each of the ways that
it offers to nest a table. Every language's suite writes the same shapes with
the same values, those of the harnesses of the builder redesign's drafts,
such as #378's. `src/builders/` holds them:

- **chain of 10, 200 and 400**: a chain of _N_ tables of 2 fields, a string
  of 100 bytes of ASCII and the table before it, around an innermost table
  of the string alone, _N_ + 1 tables in all, of which the last is the root.
- **deep tree (depth 12, fanout 2)** and **wide tree (depth 4, fanout 10)**:
  a node of level _d_ > 0 has 2 fields, _d_ as a uint32 and a vector of
  _fanout_ nodes of level _d_ − 1, and a leaf has 3, 1 as a uint32, 2.0 as a
  float64 and a string of 20 bytes. The root is the node of level _depth_,
  above 4,096 and 10,000 leaves.
- **vector of 100,000 tables of a uint32**: a root of 1 field, a vector of
  tables of 1 field each, the item's index as a uint32.
- **vector of 5,000 tables of a string**: a root of 1 field, a vector of
  tables of 2 fields each, 1 as a uint32 and a string of 300 bytes.
- **padded nesting of depth 1, 10, 100 and 400**: a root of 1 field, the
  level table of level _D_, where the level table of level _k_ has 2 fields,
  1 as a uint8 and the level table of level _k_ − 1, or for level 0 the
  innermost table. That has 501 fields: an array of four float64s and 500
  arrays of 200 bytes. Its float64s need 8-byte alignment from its start,
  and so does every level table around it, so each is padded after its
  uint8.

Then come the shapes of #422, which later changes to the builder must hold,
in `src/builders/tables.rs`: tables of arrays and strings at the sizes where a
builder could switch between copying and keeping a value, many short strings
and scalars, vectors of many small tables, and a vector too long for its
table. Each is a root of 1 field, a nested table or a vector of tables,
except the padded document:

- **table of 1,000 uint8 arrays of 63 B** and **of 255 B**: each array of
  that many bytes of 9.
- **table of 100 int16 arrays of 1,000**: element _j_ of each is _j_ − 500.
- **table of 100 float64 arrays of 1,000**: a uint8, 1, and then the arrays,
  element _j_ of each being _j_ + 0.5, so that the first is padded. Their
  elements lie at a multiple of 8 bytes from the root's start.
- **table of 2,000 strings of 63 B**, **64 B**, **255 B** and **256 B**: each
  string that many bytes of ASCII.
- **padded document of 1,000 rows**: a root of 2 fields, a uint8 array of one
  byte, 1, and a document of 3 fields: its rows as a uint32, an int32 column,
  each row's index, and a float64 column, each row's index + 0.5. The column
  makes the document need 8-byte alignment, which the array before it
  doesn't leave, so it's padded.
- **table of 16 strings of 8 B**, **100** and **20,000**: each string 8 bytes
  of ASCII.
- **vector of 5,000 tables of 32 B**: each item a uint32, its index, and a
  string of 16 bytes.
- **vector of 1,000 tables of 512 B**: each item a uint32, its index, and a
  float32 array of 124 elements, element _j_ being _j_ + 0.25.
- **table of 20,000 uint32s**: field _i_ is _i_.
- **rejected vector of 2,000 tables of 1,000 B**: a root and items of uint16
  offsets, each item a uint8 array of 996 bytes of 9. The items make the
  table far longer than uint16 offsets reach, so every way fails, with the
  builder's `BuildError::TooLong`, for the root's field at 2,004,004 bytes,
  and returns no bytes once it has checked that it got that error and no
  other: each times its way up to the builder's rejection.

Each shape is written in each of these ways, all of which write the same
bytes:

- **builders**: each nested table from a builder of its own, which its
  parent's builder takes with `set_table()` or `set_vector()`. A builder of
  the parent's offset type and without a header is written straight into
  the root's table when its `to_bytes()` writes it.
- **builders, by reference**: the same builders, borrowed with
  `set_table(&inner)` or `set_vector(items.iter())`, for every shape but
  the trees and the padded nestings. The chain nests each level in a call
  of its own, so that every builder lives until the root is written.
- **in place**: each nested table recorded among the root builder's fields,
  in its parent's `set_table_with()` or `set_vector_with()`, without a
  builder of its own.

Each group then times the builders' way again, as **builders A/A**: an A/A
pair of the same code, which shows the harness's noise between two timings,
so that two versions of the builder can be compared against it.

Each way is a function of its own, which the group's loop calls through a
function pointer. It writes the root with `to_bytes()` and returns its
bytes, which Criterion drops within its loop. Before timing, every way must
write the same bytes as the builders, which must read back as the shape: the
chain's string at every level, the tree's leaves and their values, every item
of the vectors, and every level of the nesting, with the innermost table's
arrays and its float64s at a multiple of 8 bytes from the root's start, and
every value of the later shapes, with the float64 arrays' elements and the
padded document at a multiple of 8 bytes from the root's start. The rejected
vector's ways must each have got the builder's error, and return no bytes.
`cargo test -p tafla-benchmarks --test builders` checks every shape, the long
one included.

The vector of 100,000 tables is long, and is timed only with
`BUILDERS_LONG=1`, so that the default run and the quick run leave it out.
`BUILDERS_REVERSE=1` runs each group's ways in reverse order, so that rounds
alternate it, as `STRINGS_REVERSE=1` does for the strings comparison. The
suite times the shapes as the comparison does, with the same samples and
warm-up, and its results go to `target/criterion-builders`:

```sh
uptime
BUILDERS_LONG=1 cargo bench -p tafla-benchmarks --bench builders -- --save-baseline round-1
BUILDERS_LONG=1 BUILDERS_REVERSE=1 cargo bench -p tafla-benchmarks --bench builders -- --save-baseline round-2
cargo run -p tafla-benchmarks --bin report -- --markdown --baseline round-1 --baseline round-2 target/criterion-builders
```

The report's ratios are to the builders' time. A round of the 27
benchmarks before the A/A pairs, the long shape's included, took about 50
seconds once it was built, so a round of all 38 should take about 70. That
predates the later shapes, which add 48 benchmarks, and 64 with their A/A
pairs.
`cargo test -p tafla-benchmarks --bench builders` writes every shape but the
long one once, without optimizations, and the long one too with
`BUILDERS_LONG=1`.
