# Benchmarks

`python -m tafla_benchmarks` compares `tafla` with other Python libraries
that encode small tables and numeric columns, in pyperf benchmarks. It runs the
workloads of the TypeScript comparison in `typescript/benchmarks/`, with the
same values, so that the languages' numbers compare.
`python -m tafla_benchmarks.lists` times how tafla-gen's code writes and reads
lists of strings, as [Lists of strings](#lists-of-strings) describes, and
`python -m tafla_benchmarks.builders` how `TableBuilder` writes tables nested
in tables, as [Nested builders](#nested-builders) describes. Run the
commands below from `python/`.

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

Each shape is serialized and deserialized, with columns read back as each
library returns them: tafla's as memoryviews of the bytes, FlatBuffers' as
numpy arrays that view them, protobuf's as the message's repeated fields, and
MessagePack's as memoryviews of the bytes that it unpacks. The documents'
columns are `array`s, and documents are also serialized from lists, as parsed
JSON would have them. Column `a` of each document is summed through each
library's per-element accessor. `workloads.py` ports the TypeScript generator,
so the inputs are the same values, which `tests/test_workloads.py` checks
against values that the TypeScript generator printed.

Four more groups time only tafla's bytes of the vector of nested tables and
of the array of structs, read in two ways: **read the last item**, which a
reader can find without reading the others, and **sum every item**. Each way
sums the three float32s of the items it reads, rather than creating objects
of its own, and `item_access.py` holds them:

- **tafla** reads with `TableReader`'s getters by hand: `get_vector_offset()`
  of the last item or `get_vector_offsets()` of every item, and
  `get_struct_array()` with `Struct("<fff")`.
- **tafla-gen** reads with the generated getters, `items()`, which return
  views that read each item when it's asked for, as a tuple of its values.
  `item_field_values(-1)` reads the last item's alone: the vector's in one
  call, and the array's as `Struct("<fff")` unpacks them by hand.
  `iter_field_values()` iterates over every item's: the vector's through the
  runtime's `iter_vector_fields()`, which reads each item when it reaches
  it, and the array's as `Struct("<fff")` iterates over them.
- **tafla-gen A/A** reads with the getters again, an A/A pair that shows the
  harness's noise.

`python -m tafla_benchmarks.encoding` prints each library's encoded sizes and
what it does with a truncated document, as the TypeScript comparison does, and
`python -m tafla_benchmarks.allocation` prints the memory that each
benchmark's call allocates.

### What differs from TypeScript

- Columns are read back as each library returns them, rather than converted to
  one type. Python has no typed array that every library returns, as
  JavaScript's typed arrays are, and converting would time the conversion
  rather than the library.
- Lists stand in for `number[]`: the groups that serialize documents from
  `number[]` serialize them from lists here.
- tafla's Python runtime has no `StructWriter` or `readUint32()`. Its
  documentation recommends the standard library's `struct` for records at
  fixed offsets, so tafla's codec packs the fixed-size record field by field
  with `struct` into a new 12-byte `bytearray`, and reads it with
  `TableReader`'s getters at fixed positions. The `struct` codec packs and
  unpacks the whole record in one call.
- FlatBuffers' Python runtime copies vectors in bulk only from and to numpy
  arrays, so its columns are written and read through numpy. Without numpy, it
  has only a call per element, which is all it has for a vector of structs.
- msgpack's columns are extension types of their arrays' bytes, which this
  suite defines, as msgpackr's typed arrays are msgpackr's own.
- protobufjs, and msgpackr's plain JavaScript entry point, which the
  TypeScript comparison uses, are JavaScript, so the pure-Python builds of
  protobuf and msgpack are arguably their closer analogues. Their C builds are
  what their wheels import by default, so the suite times both.
- flatbuffers' latest Python release is 25.12.19, where the TypeScript
  comparison uses flatbuffers 25.9.23.
- `yarn bench`'s benchmarks of each getter and setter aren't ported.
- The variants run in worker processes of their own rather than interleaved
  in one process; see [Method](#method).

## Libraries

| Library                                    | Why it's comparable                                                                                                                        |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `tafla` (`core/`)                          | The reference that the others are compared with.                                                                                           |
| tafla-gen's code                           | tafla's tables, written and read by the code that tafla-gen generates.                                                                     |
| `flatbuffers` 25.12.19, with `numpy` 2.5.4 | Zero-copy tables with offsets and vectors, like tafla.                                                                                     |
| `protobuf` 7.36.2                          | The most used schema-based codec, with packed repeated floats. Its wheels parse and serialize in C, with upb.                              |
| `protobuf` 7.36.2 in pure Python           | The same wheels' pure-Python implementation, which `PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python` selects. It writes upb's bytes.         |
| `msgpack` 1.2.4                            | MessagePack's Python implementation, with a C extension: a schemaless format, whose tables are maps with their keys.                       |
| `msgpack` 1.2.4 in pure Python             | The same wheels' pure-Python build, `msgpack.fallback`, which msgpack imports where its C extension isn't built. It packs the same bytes.  |
| `struct` (the standard library's)          | For the fixed-size record only: fields at fixed offsets, packed and unpacked in one call, which tafla's documentation recommends for them. |

Each library is used as its documentation shows, and as the TypeScript
comparison uses its counterpart:

- **tafla** records nested tables among their parent builder's fields with
  `set_table_in_place()` and `set_vector_in_place()`, and reads columns as
  views of the bytes. Arrays of the columns' element types are copied as bytes, and lists
  are converted as `array()` converts them. Summing a column indexes its view,
  as tafla's documentation advises over a getter call per element. The array
  of structs is packed into a `bytearray` and unpacked from
  `get_struct_array()`'s view with a precompiled `Struct("<fff")`, as
  tafla-gen's code does.
- **tafla-gen** is the code that tafla-gen generates from
  `generated/workloads.tafla`, in `generated/tafla/`. A message's
  `serialize()` appends every field, nested tables included, to a
  `TableWriter`'s `bytearray` in one call, and returns a view of it, and
  writes a vector of tables of fixed layout in one call too. A message of
  only fixed fields and a string, as the record is, is written into bytes of
  its own in one call instead, with the runtime's
  `TableWriter.write_fields()`, without a writer. The record and the
  fixed-size `Sample` are written from their values, as positional
  arguments, with `serialize_values()`, and read into tuples of them with
  `read_values()`, without a reader: the record in one call, with
  `TableReader.read_fields()`. The document is written from the generated
  fields' dicts, and read into a tuple of its values with `read_values()`,
  its columns' in a tuple of their own, as views. The
  vector is written from a tuple of each item's values, each pair's in place
  of it, with `serialize_values()`, and read into them with the
  `field_values()` of the view that its getter returns, which reads every
  item's values at once. The array of structs is written from the
  workload's own items, whose attributes `TripleFields`, the struct's
  protocol of fields, types, as an application's objects would be, and read
  with its view's `iter_field_values()`, into a tuple of each struct's
  values. It takes the workloads' dataclasses, as the other codecs do, so it
  creates the document's dicts and the vector's tuples from them in each
  call, as the protobuf codec builds its messages, and reading creates the
  workloads' dataclasses from the generated readers' values. Every suite has
  a copy of the schema; after changing them, regenerate the code as
  `rust/gen/README.md` describes.
- **FlatBuffers** builds each message with a new `Builder` of the default
  size, adding fields one by one with the generated functions, and reads them
  with the generated accessors. Columns are written with
  `CreateNumpyVector()`, from numpy arrays that view the `array`s or convert
  the lists, and read with the generated `AsNumpy()` accessors, which view the
  bytes. A vector of structs, which has no numpy accessors, is started, filled
  with `CreateTriple()` from its last item to its first, and ended, and its
  structs are read one at a time. The modules in `generated/flatbuffers/` are
  written by hand in the shape that `flatc --python` generates from
  `generated/workloads.fbs`, with only what the benchmarks use, since the
  FlatBuffers project doesn't publish flatc on PyPI, where uv installs tools
  from. As in flatc's, an accessor of a nested table or of a struct in a vector
  imports its class on every call.
- **protobuf** builds messages from keyword arguments and parses them with
  `FromString()`. Nested messages are built in place, as protobuf's tutorial
  builds them: passing a nested message to its parent's constructor copies it,
  which made writing the vector of nested tables 2.6 times slower and the
  large document 13% slower. Repeated fields are extended from the columns,
  which converts them element by element. protobuf has no structs, so the
  array of them is a repeated message of the three floats, which protobuf
  writes as fixed32s; packed repeated floats would make a column of each field,
  which the documents time already.
- **protobuf (pure)** is the same codec in protobuf's pure-Python
  implementation. protobuf selects its implementation from
  `PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION` when a process first imports it, so
  the codec takes its name from the implementation that its process imported;
  see [Method](#method). On free-threaded builds of CPython, for which protobuf
  publishes no upb wheels, uv installs its pure-Python wheel, and the codec
  runs in pure Python without the variable.
- **MessagePack** packs a table as a map with its keys, and a document as one
  map without a nested one for its columns, as msgpackr packs them. Floats pack
  as float64s, as msgpack packs Python's floats and msgpackr packs numbers. One
  `Packer` serves every message, as msgpackr reuses its packer, and
  `unpackb()` reads each. Columns pack as extensions of their arrays' bytes,
  as msgpack's documentation packs an `array`, and lists are converted to
  arrays first. The extension hook returns a memoryview of the bytes that the
  unpacker copied out, which took half the time of copying them again into an
  `array` for 100,000 rows. The array of structs packs each struct, and the
  table that holds them, as an array of its fields in order, without their
  keys, as rmp-serde's `to_vec()` packs them.
- **msgpack (pure)** is the same codec with msgpack's pure-Python build, the
  `Packer` and `unpackb()` of `msgpack.fallback`, which msgpack imports where
  its C extension isn't built. They have the C extension's API, and importing
  them from `fallback` puts both builds in one process.
- **struct** packs and unpacks the fixed-size record with one precompiled
  `Struct("<Iff")`.

## Method

pyperf 2.11.0 runs each benchmark in worker processes of its own. The first
calibrates the number of calls that one value times, so that it takes at least
100 ms, and each of the others runs a warm-up and then 3 values. A full run
runs the suite twice, with 5 workers per benchmark, and appends their values
to one file: 10 workers and 30 values per benchmark. The second run reverses
the order of the codecs in each group, so that each benchmark's workers are
spread over the whole run. `tafla_benchmarks.report` then prints each
benchmark's fastest value, and its ratio to tafla's, as the TypeScript
comparison reports the fastest round, since load from other processes only
slows values down.

Until 2026-11-14, a full run ran the suite 4 times, alternating the order,
which took twice as long. On that day, eight runs of the suite in alternating
order were split into two sets of 4 and four pairs. Each pair's fastest values
were 0.1% to 0.2% slower in the median benchmark than those of the set of 4
that it wasn't part of, and within 1.0% for 90% of the benchmarks, where the
two sets of 4 differed by 0.7%.

- A worker runs one benchmark, so CPython's specializing interpreter
  specializes its timing loop for one operation, as the TypeScript harness's
  separate timer loops ensure for V8. CPython doesn't eliminate unused results,
  so the loop drops each result, which frees it before the next call, as a
  caller's would be.
- A worker prepares its benchmark's input when it first times it, after
  checking that the codec reads back exactly what it wrote, with floats
  compared by their bits. `tests/test_round_trips.py` checks every codec on
  every workload, and runs again in a process of its own to check protobuf's
  pure-Python implementation.
- protobuf selects its implementation for the whole process, so each run
  invokes the suite a second time for its pure-Python implementation, which
  times only that codec, after the others. The suite passes
  `PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION` on to its workers, which pyperf
  otherwise wouldn't, and each worker names the codec after the implementation
  that it imported, so `protobuf (pure)`'s values were timed in pure Python.
- `tafla` uses its native classes where they're installed, as they are in
  the development environment, so the tafla and tafla-gen codecs time them.
  Each run invokes the suite a third time with `TAFLA_PUREPYTHON=1`, for
  those two codecs alone, which `--inherit-environ TAFLA_PUREPYTHON` passes
  on to the workers. Their names don't say which classes they used, so those
  values go to a file of their own, `results-pure.json`, with a report of
  its own.
- Every deserialization creates the same dataclasses from the values it read,
  from positional arguments, which took 65 ns for the fixed-size record,
  against 190 ns from keywords.
- The garbage collector stays enabled, as it is for callers.
- `tafla_benchmarks.allocation` runs each benchmark's call with tracemalloc
  tracing, apart from the timings, since tracing slows every allocation. It
  prints the most bytes that a call held at once above what was allocated
  before it, its result included, less what reading the traced memory takes:
  the fewest over 5 calls, after 20 that let CPython specialize the code.
  tracemalloc traces every block that Python's allocators hand out, objects and
  buffers alike, but what is held at once, not every allocation: a call that
  frees a buffer before allocating the next counts only the larger.

pyperf doesn't interleave the codecs as the TypeScript harness does: it runs
one benchmark's workers after another's. Within a run, a burst of load can slow
one codec's workers and not another's, but the 2 runs spread each benchmark
over the whole run, and its fastest value is unaffected unless the load lasts
for all of them. Check `uptime` before a run, and compare the fastest values
with pyperf's means, which the report summarizes.

## Running

```sh
uptime
for order in "" --reverse; do
    uv run --python 3.14+gil python -m tafla_benchmarks --processes 5 --append results.json $order
    PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python uv run --python 3.14+gil python -m tafla_benchmarks --codec protobuf --processes 5 --append results.json $order
    TAFLA_PUREPYTHON=1 uv run --python 3.14+gil python -m tafla_benchmarks --codec '^tafla' --inherit-environ TAFLA_PUREPYTHON --processes 5 --append results-pure.json $order
done
uv run --python 3.14+gil python -m tafla_benchmarks.report results.json
uv run --python 3.14+gil python -m tafla_benchmarks.report results-pure.json
uv run --python 3.14+gil python -m tafla_benchmarks.allocation
PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python uv run --python 3.14+gil python -m tafla_benchmarks.allocation --codec protobuf
TAFLA_PUREPYTHON=1 uv run --python 3.14+gil python -m tafla_benchmarks.allocation --codec '^tafla'
```

The full run takes about 26 minutes, and the allocation reports about half a
minute, of which CI runs the first two. `--append` adds to an existing file,
so remove the last run's `results.json` and `results-pure.json` first.
`--filter <regex>` runs only the groups whose name matches, and `--reverse`
runs each group's codecs in reverse order. pyperf's own options apply too, and
its commands read the results: `python -m pyperf stats results.json`
describes each benchmark's values, for example.

A quick run of one worker per benchmark, which calls each operation once,
checks that every benchmark works in about 21 seconds, most of which its 110
workers spend starting and importing numpy. CI runs it after the round-trip
test, on Python 3.14. Its numbers mean little.

```sh
uv run python -m tafla_benchmarks --debug-single-value --quiet
```

Pure protobuf's invocations set `PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python`,
and `--codec <regex>` runs only the codecs whose name matches, in the suite and
in `tafla_benchmarks.allocation`. Pure protobuf's quick run, which CI runs too:

```sh
PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python uv run python -m tafla_benchmarks --codec protobuf --debug-single-value --quiet
```

## Generated code

`generated/messages_pb2.py` and its stub `messages_pb2.pyi` are generated from
`generated/messages.proto` by the protoc of grpcio-tools 1.85.1, protoc 35.1,
which the `protoc` dependency group installs:

```sh
uv run --package tafla-benchmarks --group protoc python -m grpc_tools.protoc -I benchmarks/src --python_out=benchmarks/src --pyi_out=benchmarks/src benchmarks/src/tafla_benchmarks/generated/messages.proto
```

They're checked in, so that the tests and checks run without protoc, although
protoc marks its output as not meant to be: protobuf's runtime accepts
generated code of its own major version that isn't newer than it, so they need
regenerating when protobuf's major version changes.

## Code checks

Ruff and ty check the benchmarks with the workspace's settings, except for
generated code:

- Ruff skips protoc's `messages_pb2.py` and `messages_pb2.pyi`, which are its
  verbatim output, and ty skips the stub, which leaves `Mapping`'s type
  arguments out.
- The FlatBuffers modules keep the shape of flatc's code, which Ruff formats:
  modules named after their tables, classes that derive from `object` and no
  annotations, which Ruff's rules for them ignore. ty ignores their use of the
  `flatbuffers` package's submodules, which the package imports itself.

## Limitations

- pyperf doesn't interleave the codecs, as above.
- The Apple M2 Pro has 6 performance and 4 efficiency cores, and macOS can move
  a worker to an efficiency core when others are busy.
- Only CPython 3.14's build with the GIL was timed. CI runs the tests on 3.14
  and 3.15, and uv picks free-threaded builds on some machines, which these
  numbers don't describe.
- protobuf's pure-Python implementation, and tafla's pure-Python classes, run
  in invocations of the suite of their own, so their workers follow every
  other codec's in each run, rather than running among them. The 2 runs still
  spread them over the whole run.
- `uv run` builds the native module in Cargo's release profile, but with the
  tests' hooks, which the wheels leave out. The only one that the timed code
  reaches checks the host's byte order with an atomic load when a native
  reader or writer copies an array.
- msgpack's column extensions are in the host's byte order, as msgpackr's are,
  and are this suite's own, so another MessagePack reader would see them as
  unknown extensions.
- FlatBuffers' builder starts at 1 KiB and doubles by copying. Reusing a
  `Builder` with `Clear()` would make small messages cheaper, but the
  TypeScript comparison doesn't reuse it either.
- tafla-gen's codec creates the document's dicts and the vector's tuples
  from the workloads' dataclasses in each call, which a caller that holds
  its values in them wouldn't.
- The peak bytes aren't the bytes that a call allocates in all, which
  tracemalloc doesn't count: CPython frees most temporary objects as soon as
  they're unused, so a call that creates many in turn holds few at once.
- tracemalloc doesn't see objects that CPython reuses from its freelists,
  such as dicts, floats and tuples, nor memory that a C or Rust library
  allocates itself, such as upb's arena and the native classes' own working
  memory, though they write into a `bytearray` that it sees. So protobuf's
  and msgpack's small peaks are lower bounds: protobuf's read of the large
  document peaks at 625 bytes, though it copies 1.2 MB of columns into its
  containers.

## Results

One full run on 2026-12-11, of `main` at e7e3653, on an Apple M2 Pro with
32 GB in macOS 27.0.1, with Homebrew's CPython 3.14.10, built with the GIL,
PGO, LTO and the tail-calling interpreter, without the JIT, which
`--python /opt/homebrew/bin/python3.14` selected, where `3.14+gil` selects
uv's own build if it's installed. `uv run` built the native module with
maturin 1.16.0 and Rust 1.100.0, in Cargo's release profile. The run held the machine's benchmark lock, and each of its six
invocations started once the 1-minute load average was under 3. They took
26 minutes, and the reports followed them. Other processes kept the 1-minute
load average between 1.2 and 2.6 on the 10 cores, with a median of 1.7.
pyperf's mean was within 5% of the fastest value for 121 of the 126
benchmarks in `results.json`, and 40 of the 44 in `results-pure.json`. The
others all write or read the large document, and their means were 5% to 14%
above their fastest values.

A worker writes the large document in one of two modes, which all its values
share: with the pure-Python classes, 4 of tafla's 10 workers took 25.9 µs
and 6 took 30.0 to 32.0 µs, and 4 of tafla-gen's took 23.1 µs and 6 took
27.1 to 27.6 µs. With the native classes, 9 of tafla's took 23.4 to 23.6 µs
and one 27.0 µs. The tables give the faster mode, as the fastest value, and
a comparison of two builds on that row needs many workers of each.

Fastest value in µs per call, and its ratio to tafla's, with tafla's native
classes:

| Benchmark                                          |  tafla |       flatbuffers |         protobuf |       protobuf (pure) |        msgpack | msgpack (pure) |        struct |
| -------------------------------------------------- | -----: | ----------------: | ---------------: | --------------------: | -------------: | -------------: | ------------: |
| record: serialize                                  |  1.323 |     8.442 (6.38×) |    0.506 (0.38×) |         6.444 (4.87×) |  0.288 (0.22×) |  3.773 (2.85×) |               |
| record: deserialize                                |  0.378 |    4.778 (12.62×) |    0.443 (1.17×) |        5.707 (15.08×) |  0.399 (1.05×) | 5.424 (14.33×) |               |
| document of 100 rows: serialize                    |  3.599 |      20.6 (5.73×) |    8.618 (2.39×) |        158.6 (44.07×) |  1.843 (0.51×) |  9.318 (2.59×) |               |
| document of 100 rows: deserialize                  |  1.092 |     12.7 (11.62×) |    1.702 (1.56×) |       216.0 (197.73×) |  1.171 (1.07×) |   10.3 (9.44×) |               |
| document of 100 rows: sum a column per element     |  3.205 |    142.9 (44.60×) |    4.809 (1.50×) |        218.0 (68.04×) |  3.770 (1.18×) |   13.0 (4.05×) |               |
| document of 100,000 rows: serialize                |   23.4 |     168.7 (7.22×) | 7592.9 (324.88×) |   138929.8 (5944.40×) |   60.4 (2.59×) |   45.5 (1.95×) |               |
| document of 100,000 rows: deserialize              |  1.094 |     12.7 (11.64×) |  617.1 (563.84×) | 200722.7 (183394.12×) |  19.7 (18.04×) |  66.1 (60.43×) |               |
| document of 100,000 rows: sum a column per element | 3080.5 | 140981.8 (45.77×) |   5050.0 (1.64×) |     204125.8 (66.26×) | 3096.2 (1.01×) | 3147.0 (1.02×) |               |
| vector of 100 nested tables: serialize             |  132.5 |     528.8 (3.99×) |     41.5 (0.31×) |         827.2 (6.24×) |   20.7 (0.16×) |  288.1 (2.17×) |               |
| vector of 100 nested tables: deserialize           |   27.9 |    638.2 (22.89×) |     39.6 (1.42×) |        606.4 (21.75×) |   30.4 (1.09×) | 378.7 (13.58×) |               |
| array of 100 structs: serialize                    |  8.653 |    111.9 (12.93×) |     28.5 (3.29×) |        576.7 (66.64×) |  9.135 (1.06×) | 155.0 (17.91×) |               |
| array of 100 structs: deserialize                  |   14.4 |    239.0 (16.64×) |     28.1 (1.96×) |        423.9 (29.51×) |   16.6 (1.16×) | 200.4 (13.95×) |               |
| fixed-size record: serialize                       |  0.207 |    6.514 (31.46×) |    0.454 (2.19×) |        5.204 (25.13×) |  0.231 (1.11×) | 3.040 (14.68×) | 0.074 (0.36×) |
| fixed-size record: deserialize                     |  0.223 |    3.494 (15.68×) |    0.385 (1.73×) |        4.121 (18.49×) |  0.324 (1.45×) | 4.395 (19.72×) | 0.143 (0.64×) |
| document of 100 rows: serialize lists              |  4.124 |      25.2 (6.12×) |    5.626 (1.36×) |        157.4 (38.16×) |  5.302 (1.29×) |   12.8 (3.11×) |               |
| document of 100,000 rows: serialize lists          |  320.9 |   4784.2 (14.91×) |  4307.5 (13.42×) |    136789.1 (426.30×) | 3009.4 (9.38×) | 3038.8 (9.47×) |               |

- tafla reads both documents in 1.1 µs with its native classes, and 2.5 µs
  with its pure-Python ones, since its columns are views, whatever their
  length. FlatBuffers' numpy views take 12.7 µs at both sizes, so its
  pure-Python accessors' calls cost that, not the columns. msgpack and
  protobuf read the small document in 1.2 µs and 1.7 µs, in C, but copy the
  large one's columns: msgpack in 20 µs, and protobuf, which parses them into
  its containers, in 617 µs. Their pure-Python builds read the small document
  in 10 µs and 216 µs, and the large one in 66 µs and 201 ms.
- tafla writes the large document in 23 µs, copying its arrays as bytes.
  msgpack copies them twice, into extensions and then into the message, in
  60 µs, and its pure-Python build takes 46 µs. protobuf converts every
  element, which took 7.6 ms from arrays and 4.3 ms from lists, whose
  elements are Python floats already, and its pure-Python implementation
  139 ms and 137 ms.
- The native classes convert a list of floats or ints themselves, so tafla
  writes the large document from lists in 0.32 ms, where msgpack, whose
  codec converts them with `array()` first, takes 3.0 ms, and tafla's
  pure-Python classes, which convert them so too, 3.0 ms. FlatBuffers takes
  4.8 ms and protobuf 4.3 ms.
- Small tables cost tafla's builder its Python calls, a few per field, as its
  documentation says, even with the native classes: it writes the record in
  1.32 µs, against 0.51 µs for protobuf and 0.29 µs for msgpack, in C. It
  reads it in 0.38 µs, against msgpack's 0.40 µs and protobuf's 0.44 µs.
  FlatBuffers, in pure Python, takes 8.4 µs and 4.8 µs, and the pure-Python
  builds of msgpack and protobuf 3.8 µs to 6.4 µs.
- The vector of 100 nested tables is where tafla's builder is furthest
  behind: its codec records the 200 tables in place, calling a function that
  sets each one's fields, and writes them in 133 µs, against msgpack's 21 µs
  and protobuf's 42 µs. tafla reads the vector in 28 µs, against msgpack's
  30 µs and protobuf's 40 µs. The pure-Python builds of msgpack and protobuf
  write it in 288 µs and 827 µs and read it in 379 µs and 606 µs, slower
  than tafla's pure-Python classes, in 198 µs and 75 µs.
- tafla writes the 100 structs in 8.7 µs, against 133 µs for the same items
  as nested tables, packing them with one `Struct` call each, and reads them
  in 14.4 µs, against 28 µs. `struct` does that work with either
  implementation, so the pure-Python classes take about as long, 9.3 µs and
  14.6 µs. msgpack, in C, takes 9.1 µs and 16.6 µs, and protobuf 28 µs each
  way. FlatBuffers creates and reads each struct with pure-Python calls, in
  112 µs and 239 µs, and the pure-Python builds of msgpack and protobuf take
  155 µs to 577 µs.
- Summing a column through a memoryview takes about 31 ns per element, for
  tafla and both builds of msgpack alike, and through protobuf's container
  51 ns. FlatBuffers' generated accessor takes 1.4 µs per element, and pure
  protobuf's container 2.0 µs.
- `struct` packs the fixed-size record in 74 ns and unpacks it in 143 ns.
  tafla's codec packs it field by field with `struct` in 207 ns, and reads
  it with `TableReader`'s getters in 223 ns with the native classes and
  561 ns with the pure-Python ones, against msgpack's 231 ns and 324 ns.
  tafla's documentation recommends `struct` alone for records at fixed
  offsets, which the `struct` row times.

Every deserialization includes creating the workload's dataclasses, which the
codecs share.

tafla's and tafla-gen's codecs with each implementation of tafla's classes, in
the same run: fastest value in µs per call. tafla-gen's ratio is to tafla's
with the same classes, and the pure-Python tafla's to the native tafla's:

| Benchmark                                          |  tafla |      tafla-gen |   tafla (pure) | tafla-gen (pure) |
| -------------------------------------------------- | -----: | -------------: | -------------: | ---------------: |
| record: serialize                                  |  1.323 |  0.190 (0.14×) |  2.113 (1.60×) |    0.399 (0.19×) |
| record: deserialize                                |  0.378 |  0.270 (0.71×) |  1.071 (2.83×) |    0.709 (0.66×) |
| document of 100 rows: serialize                    |  3.599 |  1.128 (0.31×) |  6.256 (1.74×) |    3.612 (0.58×) |
| document of 100 rows: deserialize                  |  1.092 |  1.151 (1.05×) |  2.543 (2.33×) |    2.484 (0.98×) |
| document of 100 rows: sum a column per element     |  3.205 |  3.366 (1.05×) |  3.606 (1.13×) |    3.781 (1.05×) |
| document of 100,000 rows: serialize                |   23.4 |   20.7 (0.89×) |   25.9 (1.11×) |     23.1 (0.89×) |
| document of 100,000 rows: deserialize              |  1.094 |  1.146 (1.05×) |  2.543 (2.32×) |    2.499 (0.98×) |
| document of 100,000 rows: sum a column per element | 3080.5 | 3071.4 (1.00×) | 3068.1 (1.00×) |   3080.1 (1.00×) |
| vector of 100 nested tables: serialize             |  132.5 |  7.656 (0.06×) |  198.1 (1.49×) |     40.4 (0.20×) |
| vector of 100 nested tables: deserialize           |   27.9 |   14.7 (0.53×) |   74.6 (2.68×) |     36.5 (0.49×) |
| array of 100 structs: serialize                    |  8.653 |  7.705 (0.89×) |  9.308 (1.08×) |    8.422 (0.90×) |
| array of 100 structs: deserialize                  |   14.4 |   14.5 (1.01×) |   14.6 (1.02×) |     14.8 (1.01×) |
| fixed-size record: serialize                       |  0.207 |  0.109 (0.53×) |  0.208 (1.01×) |    0.110 (0.53×) |
| fixed-size record: deserialize                     |  0.223 |  0.206 (0.93×) |  0.561 (2.52×) |    0.207 (0.37×) |
| document of 100 rows: serialize lists              |  4.124 |  1.278 (0.31×) |   10.2 (2.47×) |    7.390 (0.72×) |
| document of 100,000 rows: serialize lists          |  320.9 |  292.6 (0.91×) | 2971.2 (9.26×) |   2945.1 (0.99×) |

- The native classes take tafla's reads of tables to 0.35 to 0.43 times as
  long as the pure-Python ones, and its writes to 0.58 to 0.67 times, since
  `TableBuilder` is Python with either, and only writes through the native
  `TableWriter`. Where `struct` or views do the work, as for the arrays of
  structs, the sums and the large documents' arrays, they take 0.89 to 1.00
  times as long.
- Lists are where they differ most: the native classes write the small
  document from lists in 0.40 times the time, and the large one in 0.11
  times, 0.32 ms against 3.0 ms.
- tafla-gen's code calls the native classes for more of its work, so it takes
  0.19 to 0.48 times as long with them as with the pure-Python ones to write
  and read the record, the small document and the vector. It writes the
  record in 0.19 µs, against msgpack's 0.29 µs and protobuf's 0.51 µs, and
  the small document in 1.1 µs, against msgpack's 1.8 µs. It reads them in
  0.27 µs and 1.2 µs, against msgpack's 0.40 µs and 1.2 µs.
- It writes the record from its values with `serialize_values()`, into bytes
  of its own in one call, 7.0 times as fast as tafla's builder, and reads it
  with `read_values()` in one call, in 0.27 µs against 0.38 µs for
  `TableReader`'s getters called in place.
- It writes the vector of 100 nested tables from a tuple of each item's
  values with `ItemList.serialize_values()`, which writes a vector of tables
  of fixed layout in one call: 7.7 µs against tafla's 133 µs, and msgpack's
  21 µs, holding 6.0 KB at its peak against 19 KB. With the pure-Python
  classes, it takes 40 µs against 198 µs.
- It reads the vector with its view's `field_values()`, which reads every
  item's values at once, in 14.7 µs against tafla's 28 µs, and msgpack's
  30 µs.
- It writes the array of structs from the workload's own items in 7.7 µs,
  against 8.7 µs, and reads it with the view's `iter_field_values()`, into a
  tuple of each struct's values, in 14.5 µs, against 14.4 µs.
- `Document.read_values()` reads the documents' values into a tuple in one
  call, in 1.15 µs, 5% slower than `TableReader`'s getters called in place
  with the native classes, and 2% faster than them with the pure-Python
  ones. The generated getters sum the small document's column 5% slower
  than them.
- `Sample.serialize_values()` and `read_values()` write and read the
  fixed-size record with one `Struct` call each, in 109 ns and 206 ns with
  either implementation, against 74 ns and 143 ns for `struct` alone.

Peak bytes per call, as `tafla_benchmarks.allocation` traces them:

| Benchmark                                          |     tafla | tafla-gen | tafla (pure) | tafla-gen (pure) | flatbuffers |  protobuf | protobuf (pure) |   msgpack | msgpack (pure) | struct |
| -------------------------------------------------- | --------: | --------: | -----------: | ---------------: | ----------: | --------: | --------------: | --------: | -------------: | -----: |
| record: serialize                                  |       664 |        93 |          665 |              219 |       1,490 |       192 |             857 |        86 |            248 |        |
| record: deserialize                                |       449 |       121 |          505 |              553 |         400 |       233 |           1,192 |       121 |            686 |        |
| document of 100 rows: serialize                    |     2,279 |     2,119 |        1,921 |            1,761 |       3,770 |     1,468 |           8,619 |     1,517 |          2,151 |        |
| document of 100 rows: deserialize                  |     1,249 |     1,249 |        1,057 |            1,057 |       1,905 |       625 |           7,182 |     2,684 |          4,738 |        |
| document of 100 rows: sum a column per element     |       696 |       744 |          632 |              680 |         400 |       208 |           7,182 |     2,684 |          4,738 |        |
| document of 100,000 rows: serialize                | 1,200,728 | 1,200,568 |    1,200,721 |        1,200,561 |   3,297,674 | 3,998,040 |      11,654,776 | 1,200,323 |      1,600,557 |        |
| document of 100,000 rows: deserialize              |     1,249 |     1,249 |        1,057 |            1,057 |       1,905 |       625 |      10,399,374 | 1,201,484 |      2,801,944 |        |
| document of 100,000 rows: sum a column per element |       696 |       744 |          632 |              680 |         400 |       208 |      10,399,374 | 1,201,484 |      2,801,944 |        |
| vector of 100 nested tables: serialize             |    19,397 |     5,981 |       18,287 |            4,659 |       8,186 |     2,221 |         119,850 |     9,471 |         10,102 |        |
| vector of 100 nested tables: deserialize           |    12,528 |    12,104 |       12,464 |           12,168 |      11,784 |    11,770 |         123,504 |    15,968 |         16,216 |        |
| array of 100 structs: serialize                    |     3,065 |     2,625 |        3,058 |            2,618 |       3,666 |     1,941 |          62,073 |     3,709 |          3,866 |        |
| array of 100 structs: deserialize                  |    11,904 |    11,576 |       11,840 |           11,576 |      11,696 |    11,690 |          66,032 |    15,736 |         16,600 |        |
| fixed-size record: serialize                       |        69 |        45 |           69 |               45 |       1,455 |       161 |             848 |        65 |            229 |     45 |
| fixed-size record: deserialize                     |       232 |        88 |          480 |               88 |         432 |       200 |           1,127 |        88 |            665 |     88 |
| document of 100 rows: serialize lists              |     4,514 |     1,810 |        3,361 |            2,241 |       3,802 |     1,468 |           8,467 |     2,957 |          3,591 |        |
| document of 100,000 rows: serialize lists          | 2,401,763 | 1,200,568 |    2,400,961 |        1,600,641 |   3,546,058 | 1,187,728 |       8,457,856 | 2,400,563 |      2,800,797 |        |

The native classes' peaks are within 1.2 KB of the pure-Python ones', but for
tafla-gen's large document from lists, which the native writer converts
into the table's bytes, without the arrays of 0.4 MB that the pure-Python
one converts each list to first.

`python -m tafla_benchmarks.encoding` printed:

```
Encoded size (bytes)
                        record     doc 100  doc 100000      vector     structs       fixed
  tafla                     60        1296     1200096        3208        1208          12
  tafla-gen                 60        1296     1200096        3208        1208          12
  flatbuffers               72        1328     1200128        2832        1224          32
  protobuf                  47        1243     1187503        1900        1700          16
  msgpack                   53        1276     1200082        4710        2804          32
  struct                                                                                12

Truncated document of 100000 rows: deserialize()
  tafla             600048 B  raised tafla.errors.DecodeError: Read exceeds the supplied buffer: 400000 bytes at
  tafla                 24 B  raised tafla.errors.DecodeError: Read exceeds the supplied buffer: 8 bytes at 24 of
  tafla-gen         600048 B  raised tafla.errors.DecodeError: Read exceeds the supplied buffer: 400000 bytes at
  tafla-gen             24 B  raised tafla.errors.DecodeError: Read exceeds the supplied buffer: 8 bytes at 24 of
  flatbuffers       600064 B  raised struct.error: unpack_from requires a buffer of at least 800128 b
  flatbuffers           24 B  raised struct.error: unpack_from requires a buffer of at least 28 bytes
  protobuf          593751 B  raised google.protobuf.message.DecodeError: Error parsing message with type 'tafla.benchmarks.
  protobuf              24 B  raised google.protobuf.message.DecodeError: Error parsing message with type 'tafla.benchmarks.
  msgpack           600041 B  raised ValueError: Unpack failed: incomplete input
  msgpack               24 B  raised ValueError: Unpack failed: incomplete input
```

Every library rejects the truncated document. FlatBuffers' Python runtime reads
through `struct`, whose range checks raise `struct.error`. msgpack packs the
floats of the vector, the array of structs and the fixed-size record as
float64s, so its vector is the largest, and its array of structs, at 2,804
bytes, more than twice the size of tafla's 1,208.

### Reading items through views

The four groups that read tafla's items, in the same run. pyperf's mean was
within 5% of the fastest value for all 12 benchmarks with the native classes,
and all 12 with the pure-Python ones.

Fastest value in µs, and its ratio to `TableReader`'s by hand, with the
native classes:

| Benchmark                                       | tafla |     tafla-gen | tafla-gen A/A |
| ----------------------------------------------- | ----: | ------------: | ------------: |
| vector of 100 nested tables: read the last item | 0.463 | 0.527 (1.14×) | 0.528 (1.14×) |
| vector of 100 nested tables: sum every item     |  24.9 | 9.429 (0.38×) | 9.452 (0.38×) |
| array of 100 structs: read the last item        | 0.480 | 0.605 (1.26×) | 0.603 (1.25×) |
| array of 100 structs: sum every item            | 8.082 | 8.249 (1.02×) | 8.250 (1.02×) |

With the pure-Python classes:

| Benchmark                                       | tafla |     tafla-gen | tafla-gen A/A |
| ----------------------------------------------- | ----: | ------------: | ------------: |
| vector of 100 nested tables: read the last item | 1.545 | 1.241 (0.80×) | 1.238 (0.80×) |
| vector of 100 nested tables: sum every item     |  71.2 |  28.4 (0.40×) |  28.4 (0.40×) |
| array of 100 structs: read the last item        | 0.706 | 0.818 (1.16×) | 0.823 (1.17×) |
| array of 100 structs: sum every item            | 8.333 | 8.473 (1.02×) | 8.462 (1.02×) |

The most bytes that a call held at once, as tracemalloc traces them, with the
native classes and with the pure-Python ones:

| Benchmark                                       |         tafla |   tafla-gen | tafla-gen A/A |
| ----------------------------------------------- | ------------: | ----------: | ------------: |
| vector of 100 nested tables: read the last item |     328 / 264 |   424 / 360 |     424 / 360 |
| vector of 100 nested tables: sum every item     | 1,264 / 1,464 | 688 / 1,104 |   688 / 1,104 |
| array of 100 structs: read the last item        |     512 / 448 |   592 / 528 |     592 / 528 |
| array of 100 structs: sum every item            |     640 / 576 |   592 / 528 |     592 / 528 |

- The generated getters return views, so reading the last item reads it
  alone: 0.53 µs for the vector and 0.61 µs for the array with the native
  classes, against 0.46 µs and 0.48 µs for `TableReader` by hand. With the
  pure-Python classes, they take 1.24 µs and 0.82 µs, against 1.55 µs and
  0.71 µs, since the vector's `item_field_values()` reads the item's three
  floats in one call, where the hand-written read calls a getter for each.
- Iterating over every item's values is faster than the hand-written read
  for the vector, 9.4 µs against 24.9 µs, or 28 µs against 71 µs with the
  pure-Python classes: the runtime's `iter_vector_fields()` reads each
  item's fields in one call. For the array, `iter_field_values()` iterates
  with `Struct("<fff")`, as the hand-written read does, in 8.2 µs against
  8.1 µs.
- A call holds at most 1.5 KB, as the hand-written reads do, since the views
  read each item when they reach it.
- The A/A pair is within 0.7% of the getters in every group.

## Lists of strings

`python -m tafla_benchmarks.lists` times how the code that tafla-gen generates
from `generated/lists.tafla`, a copy of the TypeScript suite's
`strings/lists/lists.tafla`, into `generated/lists/` writes and reads lists of
10, 100 and 10,000 distinct strings, of 16 and 256 characters of ASCII and of 8
characters of 3 bytes. They're the TypeScript suite's strings of those kinds,
from its seeded generator, which `tests/test_lists.py` checks, and
`list_shapes.py` makes them. Each list is serialized, deserialized into a list
of its strings, and read for its last string, by three variants:

- **tafla-gen [string]**: `StringList`, a vector of strings. It's written from
  the list as it is with `serialize_values()`, and read through the getter's
  `StringVector`: every string with `tolist()`, in one call, and the last
  string with `[-1]`, from its two ends. The native classes decode each
  string with CPython, and the pure-Python ones decode a list of ASCII as one
  run and slice it at each end.
- **tafla-gen [Name]**: `NameList`, a vector of tables of one string each,
  which is how a schema holds a list of strings without a vector of strings.
  It's written with `serialize_values()` from a tuple of each table's string,
  which each call makes, and read with the view's `field_values()`, which
  reads every table's string in one call, or `item_field_values(-1)` the last
  one's.
- **tafla-gen [string] A/A**: the vector of strings again, in functions of
  their own, an A/A pair that shows the harness's noise.

Before timing, each variant checks that it reads back every string and the
last string, and `tests/test_lists.py` checks every variant on every list,
and that `StringList` writes the bytes that `TableBuilder.set_string_vector()`
writes. The suite runs as the comparison does, as [Method](#method)
describes, and its options are the comparison's, with `--codec` choosing the
variants. It times the native classes, as the comparison does, and with
`TAFLA_PUREPYTHON` set, which it passes on to its workers, the pure-Python
ones.

```sh
uptime
for order in "" --reverse; do
    uv run --python 3.14+gil python -m tafla_benchmarks.lists --processes 5 --append lists.json $order
done
uv run --python 3.14+gil python -m tafla_benchmarks.report --lists lists.json
```

The same commands with `TAFLA_PUREPYTHON=1` before each, and another file,
time the pure-Python classes. The full run of either takes about 14 minutes,
which the workers of the lists of 10,000 strings of 256 characters lengthen,
since each makes its strings first, in about 2 seconds. A quick run of one worker per benchmark checks that every
benchmark works in about 20 seconds, which CI runs too:

```sh
uv run python -m tafla_benchmarks.lists --debug-single-value --quiet
```

### Results

One full run of each implementation of tafla's classes on 2026-12-11, of
`main` at e7e3653, on the machine and Python of the comparison's
[results](#results), through the machine's benchmark lock, with the
implementations' invocations alternating. The native classes' 972 worker
runs took 14 minutes, and the pure-Python ones' 14 minutes, while other
processes kept the 1-minute load average between 1.1 and 3.0 on the 10
cores, with a median of 1.7 for the native runs and 1.4 for the others.
pyperf's mean was within 5% of the fastest value for 80 of the 81 benchmarks
with the native classes, and at most 7% above it, and for all 81 with the
pure-Python ones. The A/A pair agreed within 2% with the native classes, and
within 1% with the pure-Python ones.

Fastest value in µs per call with the native classes, and its ratio to the
vector of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.639 | 0.846 (1.32×) | 0.639 (1.00×) |
| 10 × 16 chars of ASCII: deserialize | 0.466 | 0.951 (2.04×) | 0.467 (1.00×) |
| 10 × 16 chars of ASCII: read the last string | 0.361 | 0.486 (1.35×) | 0.360 (1.00×) |
| 10 × 256 chars of ASCII: serialize | 0.670 | 1.127 (1.68×) | 0.682 (1.02×) |
| 10 × 256 chars of ASCII: deserialize | 0.576 | 1.059 (1.84×) | 0.573 (0.99×) |
| 10 × 256 chars of ASCII: read the last string | 0.374 | 0.496 (1.33×) | 0.374 (1.00×) |
| 10 × 8 chars of 3 bytes: serialize | 0.653 | 0.866 (1.33×) | 0.653 (1.00×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.929 | 1.423 (1.53×) | 0.924 (0.99×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.411 | 0.535 (1.30×) | 0.410 (1.00×) |
| 100 × 16 chars of ASCII: serialize | 2.436 | 4.823 (1.98×) | 2.436 (1.00×) |
| 100 × 16 chars of ASCII: deserialize | 1.689 | 5.022 (2.97×) | 1.694 (1.00×) |
| 100 × 16 chars of ASCII: read the last string | 0.360 | 0.486 (1.35×) | 0.359 (1.00×) |
| 100 × 256 chars of ASCII: serialize | 2.601 | 7.296 (2.80×) | 2.598 (1.00×) |
| 100 × 256 chars of ASCII: deserialize | 2.803 | 6.238 (2.23×) | 2.809 (1.00×) |
| 100 × 256 chars of ASCII: read the last string | 0.374 | 0.496 (1.33×) | 0.375 (1.00×) |
| 100 × 8 chars of 3 bytes: serialize | 2.525 | 5.090 (2.02×) | 2.517 (1.00×) |
| 100 × 8 chars of 3 bytes: deserialize | 6.193 | 9.673 (1.56×) | 6.202 (1.00×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.411 | 0.534 (1.30×) | 0.410 (1.00×) |
| 10,000 × 16 chars of ASCII: serialize | 170.1 | 478.7 (2.82×) | 167.8 (0.99×) |
| 10,000 × 16 chars of ASCII: deserialize | 137.6 | 723.0 (5.26×) | 137.6 (1.00×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.360 | 0.499 (1.39×) | 0.362 (1.00×) |
| 10,000 × 256 chars of ASCII: serialize | 213.6 | 563.5 (2.64×) | 210.3 (0.98×) |
| 10,000 × 256 chars of ASCII: deserialize | 373.1 | 870.7 (2.33×) | 374.4 (1.00×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.375 | 0.509 (1.36×) | 0.376 (1.00×) |
| 10,000 × 8 chars of 3 bytes: serialize | 176.9 | 496.3 (2.81×) | 176.5 (1.00×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 578.0 | 1123.9 (1.94×) | 576.3 (1.00×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.414 | 0.544 (1.32×) | 0.415 (1.00×) |

- The vector of strings is written in 0.36–0.76 times the time of the
  vector of tables, whose tables `serialize_values()` writes one by one.
- Every string is read in 0.19–0.65 times the time: 0.19–0.54 for lists of
  ASCII and 0.51–0.65 for strings of 3 bytes, decoded by CPython from the
  native reader's bytes, a string at a time.
- The last string is found in 0.72–0.77 times the time.

With the pure-Python classes, where the last column is the vector of
strings' ratio to its time with the native classes:

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A | [string], to native |
| --- | ---: | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 1.559 | 4.215 (2.70×) | 1.553 (1.00×) | 2.44× |
| 10 × 16 chars of ASCII: deserialize | 1.812 | 4.973 (2.75×) | 1.822 (1.01×) | 3.89× |
| 10 × 16 chars of ASCII: read the last string | 0.974 | 1.315 (1.35×) | 0.971 (1.00×) | 2.70× |
| 10 × 256 chars of ASCII: serialize | 1.724 | 4.926 (2.86×) | 1.740 (1.01×) | 2.57× |
| 10 × 256 chars of ASCII: deserialize | 2.127 | 5.346 (2.51×) | 2.133 (1.00×) | 3.69× |
| 10 × 256 chars of ASCII: read the last string | 1.016 | 1.324 (1.30×) | 1.019 (1.00×) | 2.71× |
| 10 × 8 chars of 3 bytes: serialize | 2.053 | 4.334 (2.11×) | 2.053 (1.00×) | 3.14× |
| 10 × 8 chars of 3 bytes: deserialize | 2.331 | 5.321 (2.28×) | 2.338 (1.00×) | 2.51× |
| 10 × 8 chars of 3 bytes: read the last string | 1.021 | 1.328 (1.30×) | 1.026 (1.01×) | 2.48× |
| 100 × 16 chars of ASCII: serialize | 4.794 | 33.6 (7.02×) | 4.790 (1.00×) | 1.97× |
| 100 × 16 chars of ASCII: deserialize | 8.241 | 39.5 (4.80×) | 8.270 (1.00×) | 4.88× |
| 100 × 16 chars of ASCII: read the last string | 1.043 | 1.352 (1.30×) | 1.043 (1.00×) | 2.89× |
| 100 × 256 chars of ASCII: serialize | 6.555 | 37.9 (5.78×) | 6.577 (1.00×) | 2.52× |
| 100 × 256 chars of ASCII: deserialize | 10.0 | 40.7 (4.06×) | 10.0 (1.00×) | 3.57× |
| 100 × 256 chars of ASCII: read the last string | 1.055 | 1.367 (1.30×) | 1.061 (1.01×) | 2.82× |
| 100 × 8 chars of 3 bytes: serialize | 8.877 | 34.9 (3.93×) | 8.907 (1.00×) | 3.52× |
| 100 × 8 chars of 3 bytes: deserialize | 12.6 | 41.4 (3.27×) | 12.7 (1.00×) | 2.04× |
| 100 × 8 chars of 3 bytes: read the last string | 1.062 | 1.365 (1.29×) | 1.060 (1.00×) | 2.58× |
| 10,000 × 16 chars of ASCII: serialize | 359.3 | 3314.3 (9.22×) | 358.4 (1.00×) | 2.11× |
| 10,000 × 16 chars of ASCII: deserialize | 661.3 | 3885.1 (5.87×) | 659.0 (1.00×) | 4.81× |
| 10,000 × 16 chars of ASCII: read the last string | 1.059 | 1.366 (1.29×) | 1.059 (1.00×) | 2.94× |
| 10,000 × 256 chars of ASCII: serialize | 492.9 | 3437.4 (6.97×) | 490.5 (0.99×) | 2.31× |
| 10,000 × 256 chars of ASCII: deserialize | 915.4 | 4028.7 (4.40×) | 913.7 (1.00×) | 2.45× |
| 10,000 × 256 chars of ASCII: read the last string | 1.074 | 1.374 (1.28×) | 1.077 (1.00×) | 2.86× |
| 10,000 × 8 chars of 3 bytes: serialize | 740.6 | 3438.8 (4.64×) | 741.2 (1.00×) | 4.19× |
| 10,000 × 8 chars of 3 bytes: deserialize | 1089.6 | 4088.5 (3.75×) | 1088.7 (1.00×) | 1.89× |
| 10,000 × 8 chars of 3 bytes: read the last string | 1.078 | 1.394 (1.29×) | 1.076 (1.00×) | 2.61× |

- The pure-Python classes write the vector of strings in 0.11–0.47 times
  the time of the vector of tables, read every string in 0.17–0.44 times,
  and find the last in 0.74–0.78 times.
- They take 2.0–4.2 times as long as the native classes to write the vector
  of strings, 1.9–4.9 times to read every string, and 2.5–2.9 times to find
  the last. The vector of tables takes them 4.4–7.0, 3.6–7.9 and 2.5–2.8
  times as long.

## Nested builders

`python -m tafla_benchmarks.builders` times how `TableBuilder` writes tables
nested in tables, in the shapes and with the values of every language's
suite of nested builders, which `builder_shapes.py` writes. Each shape is
written in two ways: from a builder per table, each nested in the next with
`set_table()` or `set_vector()`, and in place, with `set_table_in_place()`
or `set_vector_in_place()` and a fill for each table. Both ways write the
same bytes, and each row ends with the root's `bytes()`.

- **Chain of 10, 200 and 400 builders**: a table of a string of 100 `c`s,
  and that many tables each of the string and the table before, the last of
  which is the root.
- **Deep tree (depth 12, fanout 2) and wide tree (depth 4, fanout 10)**: a
  node of level d holds d, as a uint32, and a vector of its children, nodes
  of level d − 1, and a leaf, at level 0, holds a uint32 of 1, a float64 of
  2.0 and a string of 20 `d`s: 4,096 and 10,000 leaves.
- **Vector of 100,000 builders of a uint32**: a root of a vector of tables,
  each of its index as a uint32.
- **Vector of 5,000 builders of a string**: a root of a vector of tables, each
  of a uint32 of 1 and a string of 300 `e`s.
- **Padded nesting of depth 1, 10, 100 and 400**: a root of a table of
  each level, from the depth down to 0, each of a uint8 of 1 and the table of
  the level below, around a table of an array of four float64s of 1.5 and 500
  arrays of 200 bytes of 7. The float64s make every table around them need
  8-byte alignment, so each is padded.

The shapes of `table_shapes.py` are the ones that later changes to
`TableBuilder` must hold. Each nests one table, or a vector of tables, in a
root, written in the same two ways, and each row's name ends in "from
builders" or "in place". The vector of 5,000 tables of 32 B is written a
third way too, from bytes, which only Python's suite has:

- **Table of 1,000 uint8 arrays of 63 B and of 255 B**: arrays of bytes of 9,
  at the sizes where a builder could switch between copying a value and
  keeping it.
- **Table of 100 int16 arrays of 1,000**: each element its index − 500.
- **Table of 100 float64 arrays of 1,000**: a uint8 of 1, then the arrays,
  each element its index + 0.5, so that the first is padded.
- **Table of 2,000 strings of 63, 64, 255 and 256 B**: strings of ASCII `s`s.
- **Padded document of 1,000 rows**: a root of a uint8 array of one byte and
  a document of a uint32, its count of rows, an int32 column and a float64
  column, which the array before it leaves unaligned, so it's padded.
- **Table of 16, 100 and 20,000 strings of 8 B**: many short strings.
- **Vector of 5,000 tables of 32 B**: each item a uint32, its index, and a
  string of 16 `r`s. From bytes, each item is the bytes that its builder
  wrote before the row is timed, nested with `set_vector()`.
- **Vector of 1,000 tables of 512 B**: each item a uint32, its index, and a
  float32 array of 124 elements, each its index + 0.25.
- **Table of 20,000 uint32s**: each its index.
- **Rejected vector of 2,000 tables of 1,000 B**: a root of uint16 offsets,
  and items of them, each of a uint8 array of 996 bytes of 9, which make
  the table too long for its offsets. Each way checks that the builder
  rejects the vector with its `ValueError` of a table too long for uint16
  offsets, for the root's field at 2,004,004 bytes, and returns no bytes.

Python has one way of nesting a builder, where Rust and C++ also nest one by
reference, so it has no rows by reference. `TableBuilder` is the same
pure-Python class with either implementation, which writes through the
native or the pure-Python `TableWriter`.

Before timing, each row checks that it reads back its shape's values with
`TableReader`: each table of a chain and its string, each node's level and
children and each leaf's values, each item of a vector, each level of the
nesting and the innermost arrays, with the float64s aligned, and the values
of the other shapes' fields, with their float64s and the padded document
aligned. Each row written in place checks that it writes the bytes of the
shape's builders too. `tests/test_builders.py` checks every row, the longest
included.

`TableBuilder` writes nested tables in `bytes()` at any depth: it recurses,
and writes a table nested too deep for that again in a loop. Tables recorded
in place recurse through their fills, in two Python frames per level, so
under CPython's default recursion limit of 1,000 a chain of them reaches 497
tables, and padded nesting a depth of 494, before raising `RecursionError`.
The deepest rows, of 400, recurse in both ways at the default limit.

The suite runs as the comparison does, as [Method](#method) describes, with
the options of the lists suite, and a row's variant is named after the
classes it times: `tafla` for the native ones and `tafla (pure)` with
`TAFLA_PUREPYTHON` set, which the suite passes on to its workers. A run of
each, appended to one file, gives both variants of every row. The longest
rows, the vectors of 100,000 tables, run only with `--long`. Each row has
one variant, so `--reverse` runs the rows themselves in reverse order, where
the comparison's and the lists suite's reverse each group's codecs:

```sh
uptime
for order in "" --reverse; do
    uv run --python 3.14+gil python -m tafla_benchmarks.builders --long --processes 5 --append builders.json $order
    TAFLA_PUREPYTHON=1 uv run --python 3.14+gil python -m tafla_benchmarks.builders --long --processes 5 --append builders.json $order
done
uv run --python 3.14+gil python -m tafla_benchmarks.report --builders builders.json
```

The report gives each row's fastest value, and the pure-Python classes'
ratio to the native ones'. The full run takes about 17 minutes. A quick run of one worker per row, without the longest rows,
checks that every row works in a few seconds, which CI runs too:

```sh
uv run python -m tafla_benchmarks.builders --debug-single-value --quiet
```

### Results

One full run on 2026-12-11, of `main` at e7e3653, on the machine and Python
of the comparison's [results](#results), through the machine's benchmark
lock. Its 1,320 worker runs took 17 minutes, while other processes kept the
1-minute load average between 1.2 and 2.4 on the 10 cores, with a median of
1.6. pyperf's mean was within 5% of the fastest value for 108 of the 110
benchmarks. The others are the native classes' vector of 100,000 tables in
place, at 6%, and the pure-Python classes' table of 100 float64 arrays in
place, at 11%, whose two runs' fastest values differed by 10%, where the
others' differed by 0.2% at the median.

Fastest value in µs per call, and the pure-Python classes' ratio to the
native ones':

| Benchmark | tafla | tafla (pure) |
| --- | ---: | ---: |
| chain of 10 builders | 10.6 | 15.4 (1.45×) |
| chain of 10 tables in place | 8.353 | 12.9 (1.55×) |
| chain of 200 builders | 201.8 | 286.3 (1.42×) |
| chain of 200 tables in place | 158.9 | 237.4 (1.49×) |
| chain of 400 builders | 407.4 | 572.8 (1.41×) |
| chain of 400 tables in place | 326.5 | 480.7 (1.47×) |
| deep tree (depth 12, fanout 2) of builders | 11814.1 | 16403.2 (1.39×) |
| deep tree (depth 12, fanout 2) in place | 8842.0 | 13252.8 (1.50×) |
| wide tree (depth 4, fanout 10) of builders | 15809.6 | 22377.7 (1.42×) |
| wide tree (depth 4, fanout 10) in place | 11744.3 | 18180.6 (1.55×) |
| vector of 100,000 builders of a uint32 | 91319.9 | 118190.3 (1.29×) |
| vector of 100,000 tables of a uint32 in place | 54359.9 | 79146.5 (1.46×) |
| vector of 5,000 builders of a string | 5245.4 | 7767.6 (1.48×) |
| vector of 5,000 tables of a string in place | 3734.0 | 6158.2 (1.65×) |
| padded nesting of depth 1 from builders | 238.5 | 733.2 (3.07×) |
| padded nesting of depth 1 in place | 237.5 | 732.9 (3.09×) |
| padded nesting of depth 10 from builders | 248.2 | 745.3 (3.00×) |
| padded nesting of depth 10 in place | 244.8 | 744.0 (3.04×) |
| padded nesting of depth 100 from builders | 337.6 | 869.8 (2.58×) |
| padded nesting of depth 100 in place | 315.3 | 843.1 (2.67×) |
| padded nesting of depth 400 from builders | 638.9 | 1265.4 (1.98×) |
| padded nesting of depth 400 in place | 554.1 | 1169.8 (2.11×) |
| table of 1,000 uint8 arrays of 63 B from builders | 473.1 | 1454.9 (3.08×) |
| table of 1,000 uint8 arrays of 63 B in place | 473.7 | 1451.5 (3.06×) |
| table of 1,000 uint8 arrays of 255 B from builders | 476.8 | 1455.2 (3.05×) |
| table of 1,000 uint8 arrays of 255 B in place | 475.9 | 1458.8 (3.07×) |
| table of 100 int16 arrays of 1,000 from builders | 56.8 | 108.8 (1.91×) |
| table of 100 int16 arrays of 1,000 in place | 56.2 | 108.4 (1.93×) |
| table of 100 float64 arrays of 1,000 from builders | 81.6 | 129.7 (1.59×) |
| table of 100 float64 arrays of 1,000 in place | 81.5 | 120.3 (1.48×) |
| table of 2,000 strings of 63 B from builders | 445.7 | 871.9 (1.96×) |
| table of 2,000 strings of 63 B in place | 446.0 | 868.4 (1.95×) |
| table of 2,000 strings of 64 B from builders | 436.9 | 858.9 (1.97×) |
| table of 2,000 strings of 64 B in place | 436.2 | 856.4 (1.96×) |
| table of 2,000 strings of 255 B from builders | 452.1 | 886.5 (1.96×) |
| table of 2,000 strings of 255 B in place | 452.2 | 885.0 (1.96×) |
| table of 2,000 strings of 256 B from builders | 454.1 | 889.9 (1.96×) |
| table of 2,000 strings of 256 B in place | 452.3 | 887.9 (1.96×) |
| padded document of 1,000 rows from builders | 3.567 | 6.317 (1.77×) |
| padded document of 1,000 rows in place | 3.303 | 5.944 (1.80×) |
| table of 16 strings of 8 B from builders | 4.646 | 8.095 (1.74×) |
| table of 16 strings of 8 B in place | 4.379 | 7.789 (1.78×) |
| table of 100 strings of 8 B from builders | 22.0 | 43.0 (1.95×) |
| table of 100 strings of 8 B in place | 21.7 | 42.8 (1.97×) |
| table of 20,000 strings of 8 B from builders | 5027.4 | 9181.7 (1.83×) |
| table of 20,000 strings of 8 B in place | 5001.2 | 9137.4 (1.83×) |
| vector of 5,000 tables of 32 B from builders | 5211.9 | 7656.6 (1.47×) |
| vector of 5,000 tables of 32 B in place | 3667.1 | 5977.1 (1.63×) |
| vector of 5,000 tables of 32 B from bytes | 492.2 | 931.3 (1.89×) |
| vector of 1,000 tables of 512 B from builders | 1172.5 | 1939.0 (1.65×) |
| vector of 1,000 tables of 512 B in place | 910.6 | 1643.1 (1.80×) |
| table of 20,000 uint32s from builders | 4951.7 | 7335.9 (1.48×) |
| table of 20,000 uint32s in place | 4932.3 | 7284.4 (1.48×) |
| rejected vector of 2,000 tables of 1,000 B from builders | 1437.4 | 1994.6 (1.39×) |
| rejected vector of 2,000 tables of 1,000 B in place | 938.6 | 1471.1 (1.57×) |

- Tables recorded in place take 0.60–0.80 times the time of a builder for
  each, with the native classes: 0.79–0.80 for the chains, 0.74–0.75 for
  the trees, 0.60–0.78 for the vectors, and 0.65 for the vector that the
  builder rejects. With the pure-Python classes, they take 0.67–0.85 times.
- The shapes of one table, of arrays or strings, take the same time in
  either way, within 1.5%, but for the pure-Python classes' float64 arrays,
  whose row in place is the noisy one above. The padded document and the
  table of 16 strings, whose roots hold little else, take 0.93–0.96 times.
- Padded nesting costs 0.24 ms at depth 1, for its 500 arrays of 200 B, and
  0.64 ms from builders at depth 400, or 1.0 µs for each level, and 0.8 µs
  in place.
- The vector of 5,000 tables of 32 B takes 0.49 ms from the bytes that its
  builders wrote before, against 5.2 ms from the builders, each created in
  the timed call, and 3.7 ms in place.
- The pure-Python classes take 1.3–1.8 times as long as the native ones
  where `TableBuilder`'s own Python does most of the work, as for chains,
  trees and vectors of small tables, 1.5–2.0 times for tables of strings
  and of large arrays, and 3.0–3.1 times for the tables of 1,000 small
  arrays, and the padded nesting's 500 at depth 1.
