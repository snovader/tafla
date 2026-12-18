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

Three more groups, last, time only tafla's writes of the documents and of
the vector of nested tables, in two ways that write the same bytes, so that
they show what nesting a builder of each table costs:

- **nested writes: document of 100 rows** and **of 100,000 rows**: the
  documents' arrays, with their table of columns nested in the document.
- **nested writes: vector of 100 nested tables**: the vector, whose 100 items
  each nest a table of two float32s, 201 tables with the root.

Their variants are named after their way of writing, as every language's
comparison names them:

- **in place** is tafla's codec, which records nested tables in place with
  `set_table_in_place()` and `set_vector_in_place()`. Its ratios compare
  with it.
- **separate builders** creates a builder of each table in each call, the
  root's included, and nests them with `set_table()`, and the vector's items,
  in a list of their own, with `set_vector()`, as `codecs/tafla.py`'s
  `serialize_document_from_builders()` and `serialize_list_from_builders()`
  do.
- **in place A/A** is tafla's codec again, an A/A pair that shows the
  harness's noise.

Before timing, separate builders check that they write the bytes of tafla's
codec, and that tafla's reader reads them back as the input's values, with
floats compared by their bits.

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
- flatbuffers' latest Python release is 26.12.11, where the TypeScript
  comparison uses flatbuffers 25.9.23.
- `yarn bench`'s benchmarks of each getter and setter aren't ported.
- The variants run in worker processes of their own rather than interleaved
  in one process; see [Method](#method).

## Libraries

| Library                                    | Why it's comparable                                                                                                                        |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `tafla` (`core/`)                          | The reference that the others are compared with.                                                                                           |
| tafla-gen's code                           | tafla's tables, written and read by the code that tafla-gen generates.                                                                     |
| `flatbuffers` 26.12.11, with `numpy` 2.5.5 | Zero-copy tables with offsets and vectors, like tafla.                                                                                     |
| `protobuf` 7.37.0                          | The most used schema-based codec, with packed repeated floats. Its wheels parse and serialize in C, with upb.                              |
| `protobuf` 7.37.0 in pure Python           | The same wheels' pure-Python implementation, which `PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python` selects. It writes upb's bytes.         |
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
  those two codecs and the nested writes alone, which `--inherit-environ
  TAFLA_PUREPYTHON` passes on to the workers. Their names don't say which
  classes they used, so those values go to a file of their own,
  `results-pure.json`, with a report of its own. Each worker records the
  classes that it imported in its run's metadata, as `tafla_implementation`,
  which the report prints.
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
    TAFLA_PUREPYTHON=1 uv run --python 3.14+gil python -m tafla_benchmarks --codec '^(tafla|in place|separate builders)' --inherit-environ TAFLA_PUREPYTHON --processes 5 --append results-pure.json $order
done
uv run --python 3.14+gil python -m tafla_benchmarks.report results.json
uv run --python 3.14+gil python -m tafla_benchmarks.report results-pure.json
uv run --python 3.14+gil python -m tafla_benchmarks.allocation
PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python uv run --python 3.14+gil python -m tafla_benchmarks.allocation --codec protobuf
TAFLA_PUREPYTHON=1 uv run --python 3.14+gil python -m tafla_benchmarks.allocation --codec '^(tafla|in place|separate builders)'
```

The pure-Python classes' invocations select the nested writes' variants by
name, with tafla's codecs, so that every run times each of them once with
each implementation. The report prints the nested writes in a table of their
own, with their ratios to in place's, and none for results without in
place's values, such as those of `--codec separate`.

The full run took about 28 minutes before the nested writes added 18
benchmarks to its 170, and the allocation reports take about half a minute,
of which CI runs the first two. `--append` adds to an existing file,
so remove the last run's `results.json` and `results-pure.json` first.
`--filter <regex>` runs only the groups whose name matches, and `--reverse`
runs each group's codecs in reverse order. pyperf's own options apply too, and
its commands read the results: `python -m pyperf stats results.json`
describes each benchmark's values, for example.

A quick run of one worker per benchmark, which calls each operation once,
checks that every benchmark works in about 21 seconds, most of which its 119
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

The nested writes alone, quickly, with the native classes and with the
pure-Python ones:

```sh
uv run python -m tafla_benchmarks --filter '^nested writes' --debug-single-value --quiet
TAFLA_PUREPYTHON=1 uv run python -m tafla_benchmarks --filter '^nested writes' --inherit-environ TAFLA_PUREPYTHON --debug-single-value --quiet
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

One full run on 2026-12-16, of `main` at f3f5dac, on an Apple M2 Pro with 32
GB in macOS 27.0.1, with Homebrew's CPython 3.14.11, built with the GIL, PGO,
LTO and the tail-calling interpreter, without the JIT, which `--python
/opt/homebrew/bin/python3.14` selected, where `3.14+gil` selects uv's own
build if it's installed. `uv run` built the native module with maturin 1.16.0
and Rust 1.100.0, in Cargo's release profile. The run held the machine's
benchmark lock, and each of its six invocations started once the 1-minute load
average was under 3. They took 28 minutes, and the reports followed them.
Other processes kept the 1-minute load average between 1.5 and 4.0 on the 10
cores, with a median of 2.2. pyperf's mean was within 5% of the fastest value
for 118 of the 126 benchmarks in `results.json`, and 42 of the 44 in
`results-pure.json`. The others all write or read the large document, and
their means were 5% to 27% above their fastest values.

A worker writes the large document in one of two modes, which all its values
share: with the native classes, 5 of tafla's 10 workers took 21.9 to
23.5 µs, 4 took 27.4 to 31.2 µs and one 45.8 µs, and 8 of tafla-gen's took
20.0 to 23.2 µs and 2 took 26.7 and 26.9 µs. With the pure-Python classes,
8 of tafla's took 25.6 to 26.5 µs and 2 took 32.2 and 32.6 µs, and 6 of
tafla-gen's took 22.4 to 23.4 µs and 4 took 29.1 to 30.2 µs. The tables
give the faster mode, as the fastest value, and
a comparison of two builds on that row needs many workers of each.

Fastest value in µs per call, and its ratio to tafla's, with tafla's native
classes:

| Benchmark                                          |  tafla |       flatbuffers |         protobuf |       protobuf (pure) |        msgpack | msgpack (pure) |        struct |
| -------------------------------------------------- | -----: | ----------------: | ---------------: | --------------------: | -------------: | -------------: | ------------: |
| record: serialize                                  |  1.298 |     8.462 (6.52×) |    0.524 (0.40×) |         6.557 (5.05×) |  0.294 (0.23×) |  3.701 (2.85×) |               |
| record: deserialize                                |  0.381 |    4.798 (12.61×) |    0.497 (1.30×) |        5.756 (15.13×) |  0.404 (1.06×) | 5.443 (14.30×) |               |
| document of 100 rows: serialize                    |  3.586 |      20.6 (5.75×) |    7.901 (2.20×) |        160.6 (44.78×) |  1.847 (0.52×) |  9.408 (2.62×) |               |
| document of 100 rows: deserialize                  |  1.113 |     12.7 (11.38×) |    1.684 (1.51×) |       216.6 (194.64×) |  1.182 (1.06×) |   10.5 (9.46×) |               |
| document of 100 rows: sum a column per element     |  3.229 |    143.8 (44.52×) |    4.419 (1.37×) |        219.3 (67.90×) |  3.795 (1.18×) |   13.1 (4.05×) |               |
| document of 100,000 rows: serialize                |   21.9 |     174.4 (7.98×) | 6958.9 (318.25×) |   140076.8 (6406.12×) |   60.5 (2.77×) |   45.1 (2.06×) |               |
| document of 100,000 rows: deserialize              |  1.121 |     12.7 (11.31×) |  622.4 (555.46×) | 201925.0 (180204.20×) |  19.6 (17.45×) |  66.8 (59.58×) |               |
| document of 100,000 rows: sum a column per element | 3039.3 | 142201.5 (46.79×) |   4517.1 (1.49×) |     204516.5 (67.29×) | 3080.7 (1.01×) | 3129.3 (1.03×) |               |
| vector of 100 nested tables: serialize             |  130.6 |     532.7 (4.08×) |     36.0 (0.28×) |         835.9 (6.40×) |   20.8 (0.16×) |  285.2 (2.18×) |               |
| vector of 100 nested tables: deserialize           |   29.2 |    636.9 (21.78×) |     32.2 (1.10×) |        614.5 (21.02×) |   30.6 (1.05×) | 389.3 (13.31×) |               |
| array of 100 structs: serialize                    |  8.671 |    112.3 (12.95×) |     24.6 (2.84×) |        583.7 (67.31×) |  9.136 (1.05×) | 153.6 (17.71×) |               |
| array of 100 structs: deserialize                  |   14.6 |    240.6 (16.50×) |     23.7 (1.63×) |        430.3 (29.50×) |   16.7 (1.15×) | 201.2 (13.80×) |               |
| fixed-size record: serialize                       |  0.209 |    6.600 (31.52×) |    0.472 (2.25×) |        5.291 (25.27×) |  0.232 (1.11×) | 3.008 (14.37×) | 0.073 (0.35×) |
| fixed-size record: deserialize                     |  0.228 |    3.511 (15.37×) |    0.446 (1.95×) |        4.204 (18.41×) |  0.325 (1.42×) | 4.472 (19.58×) | 0.147 (0.64×) |
| document of 100 rows: serialize lists              |  4.135 |      25.5 (6.17×) |    4.914 (1.19×) |        159.9 (38.66×) |  5.222 (1.26×) |   12.7 (3.07×) |               |
| document of 100,000 rows: serialize lists          |  328.0 |   4890.2 (14.91×) |  3611.9 (11.01×) |    138924.5 (423.52×) | 3099.1 (9.45×) | 3038.0 (9.26×) |               |

- tafla reads both documents in 1.1 µs with its native classes, and 2.5 µs
  with its pure-Python ones, since its columns are views, whatever their
  length. FlatBuffers' numpy views take 12.7 µs at both sizes, so its
  pure-Python accessors' calls cost that, not the columns. msgpack and
  protobuf read the small document in 1.2 µs and 1.7 µs, in C, but copy the
  large one's columns: msgpack in 20 µs, and protobuf, which parses them into
  its containers, in 622 µs. Their pure-Python builds read the small document
  in 10 µs and 217 µs, and the large one in 67 µs and 202 ms.
- tafla writes the large document in 22 µs, copying its arrays as bytes.
  msgpack copies them twice, into extensions and then into the message, in
  61 µs, and its pure-Python build takes 45 µs. protobuf converts every
  element, which took 7.0 ms from arrays and 3.6 ms from lists, whose
  elements are Python floats already, and its pure-Python implementation
  140 ms and 139 ms.
- The native classes convert a list of floats or ints themselves, so tafla
  writes the large document from lists in 0.33 ms, where msgpack, whose
  codec converts them with `array()` first, takes 3.1 ms, and tafla's
  pure-Python classes, which convert them so too, 3.0 ms. FlatBuffers takes
  4.9 ms and protobuf 3.6 ms.
- Small tables cost tafla's builder its Python calls, a few per field, as its
  documentation says, even with the native classes: it writes the record in
  1.30 µs, against 0.52 µs for protobuf and 0.29 µs for msgpack, in C. It
  reads it in 0.38 µs, against msgpack's 0.40 µs and protobuf's 0.50 µs.
  FlatBuffers, in pure Python, takes 8.5 µs and 4.8 µs, and the pure-Python
  builds of msgpack and protobuf 3.7 µs to 6.6 µs.
- The vector of 100 nested tables is where tafla's builder is furthest
  behind: its codec records the 200 tables in place, calling a function that
  sets each one's fields, and writes them in 131 µs, against msgpack's 21 µs
  and protobuf's 36 µs. tafla reads the vector in 29 µs, against msgpack's
  31 µs and protobuf's 32 µs. The pure-Python builds of msgpack and protobuf
  write it in 285 µs and 836 µs and read it in 389 µs and 615 µs, slower
  than tafla's pure-Python classes, in 199 µs and 75 µs.
- tafla writes the 100 structs in 8.7 µs, against 131 µs for the same items
  as nested tables, packing them with one `Struct` call each, and reads them
  in 14.6 µs, against 29 µs. `struct` does that work with either
  implementation, so the pure-Python classes take about as long, 9.4 µs and
  14.8 µs. msgpack, in C, takes 9.1 µs and 16.7 µs, and protobuf 25 µs and
  24 µs. FlatBuffers creates and reads each struct with pure-Python calls, in
  112 µs and 241 µs, and the pure-Python builds of msgpack and protobuf take
  154 µs to 584 µs.
- Summing a column through a memoryview takes about 30 ns per element, for
  tafla and both builds of msgpack alike, and through protobuf's container
  45 ns. FlatBuffers' generated accessor takes 1.4 µs per element, and pure
  protobuf's container 2.0 µs.
- `struct` packs the fixed-size record in 73 ns and unpacks it in 147 ns.
  tafla's codec packs it field by field with `struct` in 209 ns, and reads
  it with `TableReader`'s getters in 228 ns with the native classes and
  561 ns with the pure-Python ones, against msgpack's 232 ns and 325 ns.
  tafla's documentation recommends `struct` alone for records at fixed
  offsets, which the `struct` row times.

Every deserialization includes creating the workload's dataclasses, which the
codecs share.

The nested writes were added after this run, and have no results here yet.

tafla's and tafla-gen's codecs with each implementation of tafla's classes, in
the same run: fastest value in µs per call. tafla-gen's ratio is to tafla's
with the same classes, and the pure-Python tafla's to the native tafla's:

| Benchmark                                          |  tafla |      tafla-gen |   tafla (pure) | tafla-gen (pure) |
| -------------------------------------------------- | -----: | -------------: | -------------: | ---------------: |
| record: serialize                                  |  1.298 |  0.189 (0.15×) |  2.133 (1.64×) |    0.398 (0.19×) |
| record: deserialize                                |  0.381 |  0.274 (0.72×) |  1.071 (2.81×) |    0.704 (0.66×) |
| document of 100 rows: serialize                    |  3.586 |  1.090 (0.30×) |  6.367 (1.78×) |    3.624 (0.57×) |
| document of 100 rows: deserialize                  |  1.113 |  1.181 (1.06×) |  2.540 (2.28×) |    2.512 (0.99×) |
| document of 100 rows: sum a column per element     |  3.229 |  3.361 (1.04×) |  3.611 (1.12×) |    3.778 (1.05×) |
| document of 100,000 rows: serialize                |   21.9 |   20.0 (0.91×) |   25.6 (1.17×) |     22.4 (0.87×) |
| document of 100,000 rows: deserialize              |  1.121 |  1.183 (1.06×) |  2.564 (2.29×) |    2.528 (0.99×) |
| document of 100,000 rows: sum a column per element | 3039.3 | 3043.9 (1.00×) | 3025.0 (1.00×) |   3026.8 (1.00×) |
| vector of 100 nested tables: serialize             |  130.6 |  7.458 (0.06×) |  198.6 (1.52×) |     40.3 (0.20×) |
| vector of 100 nested tables: deserialize           |   29.2 |   14.9 (0.51×) |   75.1 (2.57×) |     36.8 (0.49×) |
| array of 100 structs: serialize                    |  8.671 |  7.749 (0.89×) |  9.445 (1.09×) |    8.402 (0.89×) |
| array of 100 structs: deserialize                  |   14.6 |   14.7 (1.01×) |   14.8 (1.01×) |     14.9 (1.01×) |
| fixed-size record: serialize                       |  0.209 |  0.111 (0.53×) |  0.208 (0.99×) |    0.110 (0.53×) |
| fixed-size record: deserialize                     |  0.228 |  0.208 (0.91×) |  0.561 (2.45×) |    0.207 (0.37×) |
| document of 100 rows: serialize lists              |  4.135 |  1.244 (0.30×) |   10.4 (2.51×) |    7.399 (0.71×) |
| document of 100,000 rows: serialize lists          |  328.0 |  297.7 (0.91×) | 3034.6 (9.25×) |   3049.6 (1.00×) |

- The native classes take tafla's reads of tables to 0.36 to 0.44 times as
  long as the pure-Python ones, and its writes to 0.56 to 0.66 times, since
  `TableBuilder` is Python with either, and only writes through the native
  `TableWriter`. Where `struct` or views do the work, as for the arrays of
  structs, the sums and the large documents' arrays, they take 0.85 to 1.00
  times as long.
- Lists are where they differ most: the native classes write the small
  document from lists in 0.40 times the time, and the large one in 0.11
  times, 0.33 ms against 3.0 ms.
- tafla-gen's code calls the native classes for more of its work, so it takes
  0.18 to 0.48 times as long with them as with the pure-Python ones to write
  and read the record, the small document and the vector. It writes the
  record in 0.19 µs, against msgpack's 0.29 µs and protobuf's 0.52 µs, and
  the small document in 1.1 µs, against msgpack's 1.8 µs. It reads them in
  0.27 µs and 1.2 µs, against msgpack's 0.40 µs and 1.2 µs.
- It writes the record from its values with `serialize_values()`, into bytes
  of its own in one call, 6.9 times as fast as tafla's builder, and reads it
  with `read_values()` in one call, in 0.27 µs against 0.38 µs for
  `TableReader`'s getters called in place.
- It writes the vector of 100 nested tables from a tuple of each item's
  values with `ItemList.serialize_values()`, which writes a vector of tables
  of fixed layout in one call: 7.5 µs against tafla's 131 µs, and msgpack's
  21 µs, holding 5.9 KB at its peak against 19 KB. With the pure-Python
  classes, it takes 40 µs against 199 µs.
- It reads the vector with its view's `field_values()`, which reads every
  item's values at once, in 14.9 µs against tafla's 29 µs, and msgpack's
  31 µs.
- It writes the array of structs from the workload's own items in 7.7 µs,
  against 8.7 µs, and reads it with the view's `iter_field_values()`, into a
  tuple of each struct's values, in 14.7 µs, against 14.6 µs.
- `Document.read_values()` reads the documents' values into a tuple in one
  call, in 1.18 µs, 6% slower than `TableReader`'s getters called in place
  with the native classes, and 1% faster than them with the pure-Python
  ones. The generated getters sum the small document's column 4% slower
  than them.
- `Sample.serialize_values()` and `read_values()` write and read the
  fixed-size record with one `Struct` call each, in 111 ns and 208 ns with
  either implementation, against 73 ns and 147 ns for `struct` alone.

Peak bytes per call, as `tafla_benchmarks.allocation` traces them:

| Benchmark                                          |     tafla | tafla-gen | tafla (pure) | tafla-gen (pure) | flatbuffers |  protobuf | protobuf (pure) |   msgpack | msgpack (pure) | struct |
| -------------------------------------------------- | --------: | --------: | -----------: | ---------------: | ----------: | --------: | --------------: | --------: | -------------: | -----: |
| record: serialize                                  |       608 |        93 |          665 |              219 |       1,490 |       208 |             857 |        86 |            248 |        |
| record: deserialize                                |       449 |       121 |          505 |              553 |         400 |       249 |           1,192 |       121 |            686 |        |
| document of 100 rows: serialize                    |     2,223 |     2,063 |        1,921 |            1,761 |       3,770 |     1,484 |           8,619 |     1,517 |          2,151 |        |
| document of 100 rows: deserialize                  |     1,249 |     1,249 |        1,057 |            1,057 |       1,905 |       641 |           7,182 |     2,684 |          4,738 |        |
| document of 100 rows: sum a column per element     |       696 |       744 |          632 |              680 |         400 |       224 |           7,182 |     2,684 |          4,738 |        |
| document of 100,000 rows: serialize                | 1,200,672 | 1,200,512 |    1,200,721 |        1,200,561 |   3,297,674 | 3,998,056 |      11,654,776 | 1,200,323 |      1,600,557 |        |
| document of 100,000 rows: deserialize              |     1,249 |     1,249 |        1,057 |            1,057 |       1,905 |       641 |      10,399,374 | 1,201,484 |      2,801,944 |        |
| document of 100,000 rows: sum a column per element |       696 |       744 |          632 |              680 |         400 |       224 |      10,399,374 | 1,201,484 |      2,801,944 |        |
| vector of 100 nested tables: serialize             |    19,341 |     5,925 |       18,287 |            4,659 |       8,186 |     2,237 |         119,850 |     9,471 |         10,102 |        |
| vector of 100 nested tables: deserialize           |    12,528 |    12,104 |       12,464 |           12,168 |      11,784 |    11,786 |         123,504 |    15,968 |         16,216 |        |
| array of 100 structs: serialize                    |     3,009 |     2,569 |        3,058 |            2,618 |       3,666 |     1,957 |          62,073 |     3,709 |          3,866 |        |
| array of 100 structs: deserialize                  |    11,904 |    11,576 |       11,840 |           11,576 |      11,696 |    11,706 |          66,032 |    15,736 |         16,600 |        |
| fixed-size record: serialize                       |        69 |        45 |           69 |               45 |       1,455 |       177 |             848 |        65 |            229 |     45 |
| fixed-size record: deserialize                     |       232 |        88 |          480 |               88 |         432 |       216 |           1,127 |        88 |            665 |     88 |
| document of 100 rows: serialize lists              |     4,458 |     1,754 |        3,361 |            2,241 |       3,802 |     1,484 |           8,467 |     2,957 |          3,591 |        |
| document of 100,000 rows: serialize lists          | 2,401,707 | 1,200,512 |    2,400,961 |        1,600,641 |   3,546,058 | 1,187,744 |       8,457,856 | 2,400,563 |      2,800,797 |        |

The native classes' peaks are within 1.4 KB of the pure-Python ones', but for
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
| vector of 100 nested tables: read the last item | 0.451 | 0.509 (1.13×) | 0.509 (1.13×) |
| vector of 100 nested tables: sum every item     |  25.9 | 9.702 (0.37×) | 9.707 (0.38×) |
| array of 100 structs: read the last item        | 0.486 | 0.617 (1.27×) | 0.616 (1.27×) |
| array of 100 structs: sum every item            | 8.234 | 8.395 (1.02×) | 8.433 (1.02×) |

With the pure-Python classes:

| Benchmark                                       | tafla |     tafla-gen | tafla-gen A/A |
| ----------------------------------------------- | ----: | ------------: | ------------: |
| vector of 100 nested tables: read the last item | 1.541 | 1.246 (0.81×) | 1.241 (0.81×) |
| vector of 100 nested tables: sum every item     |  71.7 |  28.8 (0.40×) |  28.8 (0.40×) |
| array of 100 structs: read the last item        | 0.702 | 0.817 (1.16×) | 0.818 (1.17×) |
| array of 100 structs: sum every item            | 8.444 | 8.594 (1.02×) | 8.611 (1.02×) |

The most bytes that a call held at once, as tracemalloc traces them, with the
native classes and with the pure-Python ones:

| Benchmark                                       |         tafla |   tafla-gen | tafla-gen A/A |
| ----------------------------------------------- | ------------: | ----------: | ------------: |
| vector of 100 nested tables: read the last item |     328 / 264 |   424 / 360 |     424 / 360 |
| vector of 100 nested tables: sum every item     | 1,264 / 1,464 | 688 / 1,104 |   688 / 1,104 |
| array of 100 structs: read the last item        |     512 / 448 |   592 / 528 |     592 / 528 |
| array of 100 structs: sum every item            |     640 / 576 |   592 / 528 |     592 / 528 |

- The generated getters return views, so reading the last item reads it
  alone: 0.51 µs for the vector and 0.62 µs for the array with the native
  classes, against 0.45 µs and 0.49 µs for `TableReader` by hand. With the
  pure-Python classes, they take 1.25 µs and 0.82 µs, against 1.54 µs and
  0.70 µs, since the vector's `item_field_values()` reads the item's three
  floats in one call, where the hand-written read calls a getter for each.
- Iterating over every item's values is faster than the hand-written read
  for the vector, 9.7 µs against 25.9 µs, or 29 µs against 72 µs with the
  pure-Python classes: the runtime's `iter_vector_fields()` reads each
  item's fields in one call. For the array, `iter_field_values()` iterates
  with `Struct("<fff")`, as the hand-written read does, in 8.4 µs against
  8.2 µs.
- A call holds at most 1.5 KB, as the hand-written reads do, since the views
  read each item when they reach it.
- The A/A pair is within 0.5% of the getters in every group.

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
since each makes its strings first, in about 2 seconds. A quick run of one
worker per benchmark checks that every benchmark works in about 20 seconds,
which CI runs too:

```sh
uv run python -m tafla_benchmarks.lists --debug-single-value --quiet
```

### Results

One full run of each implementation of tafla's classes on 2026-12-16, of
`main` at f3f5dac, on the machine and Python of the comparison's
[results](#results), through the machine's benchmark lock, with the
implementations' invocations alternating. The native classes' 972 worker
runs took 14 minutes, and the pure-Python ones' 14 minutes, while other
processes kept the 1-minute load average between 1.8 and 3.3 on the 10
cores, with a median of 2.2 for either. pyperf's mean was within 5% of the
fastest value for 77 of the 81 benchmarks with the native classes, and at
most 9% above it, and for 80 of the 81 with the pure-Python ones, at most 7%
above it. The others are all of 10,000 strings of 256 characters but one,
the native classes' last string of 10 of 3 bytes, at 5%. The A/A pair agreed
within 3.5% with the native classes, and within 2.4% with the pure-Python
ones, both on reading 10,000 strings of 256 characters, and within 1% on
every other row.

Fastest value in µs per call with the native classes, and its ratio to the
vector of strings':

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A |
| --- | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 0.625 | 0.829 (1.33×) | 0.627 (1.00×) |
| 10 × 16 chars of ASCII: deserialize | 0.463 | 0.964 (2.09×) | 0.458 (0.99×) |
| 10 × 16 chars of ASCII: read the last string | 0.326 | 0.466 (1.43×) | 0.325 (1.00×) |
| 10 × 256 chars of ASCII: serialize | 0.661 | 1.116 (1.69×) | 0.659 (1.00×) |
| 10 × 256 chars of ASCII: deserialize | 0.577 | 1.063 (1.84×) | 0.577 (1.00×) |
| 10 × 256 chars of ASCII: read the last string | 0.339 | 0.478 (1.41×) | 0.338 (1.00×) |
| 10 × 8 chars of 3 bytes: serialize | 0.638 | 0.850 (1.33×) | 0.636 (1.00×) |
| 10 × 8 chars of 3 bytes: deserialize | 0.928 | 1.410 (1.52×) | 0.927 (1.00×) |
| 10 × 8 chars of 3 bytes: read the last string | 0.372 | 0.516 (1.39×) | 0.373 (1.00×) |
| 100 × 16 chars of ASCII: serialize | 2.428 | 4.840 (1.99×) | 2.439 (1.00×) |
| 100 × 16 chars of ASCII: deserialize | 1.686 | 5.216 (3.09×) | 1.681 (1.00×) |
| 100 × 16 chars of ASCII: read the last string | 0.327 | 0.464 (1.42×) | 0.328 (1.00×) |
| 100 × 256 chars of ASCII: serialize | 2.607 | 7.377 (2.83×) | 2.624 (1.01×) |
| 100 × 256 chars of ASCII: deserialize | 2.895 | 6.432 (2.22×) | 2.886 (1.00×) |
| 100 × 256 chars of ASCII: read the last string | 0.341 | 0.484 (1.42×) | 0.341 (1.00×) |
| 100 × 8 chars of 3 bytes: serialize | 2.525 | 5.126 (2.03×) | 2.515 (1.00×) |
| 100 × 8 chars of 3 bytes: deserialize | 6.221 | 9.762 (1.57×) | 6.222 (1.00×) |
| 100 × 8 chars of 3 bytes: read the last string | 0.381 | 0.517 (1.36×) | 0.381 (1.00×) |
| 10,000 × 16 chars of ASCII: serialize | 169.1 | 484.9 (2.87×) | 170.2 (1.01×) |
| 10,000 × 16 chars of ASCII: deserialize | 139.1 | 726.2 (5.22×) | 140.6 (1.01×) |
| 10,000 × 16 chars of ASCII: read the last string | 0.329 | 0.482 (1.46×) | 0.328 (1.00×) |
| 10,000 × 256 chars of ASCII: serialize | 212.7 | 584.7 (2.75×) | 214.2 (1.01×) |
| 10,000 × 256 chars of ASCII: deserialize | 385.4 | 899.4 (2.33×) | 398.8 (1.03×) |
| 10,000 × 256 chars of ASCII: read the last string | 0.343 | 0.494 (1.44×) | 0.340 (0.99×) |
| 10,000 × 8 chars of 3 bytes: serialize | 174.6 | 501.3 (2.87×) | 177.4 (1.02×) |
| 10,000 × 8 chars of 3 bytes: deserialize | 589.3 | 1138.0 (1.93×) | 592.4 (1.01×) |
| 10,000 × 8 chars of 3 bytes: read the last string | 0.382 | 0.544 (1.42×) | 0.381 (1.00×) |

- The vector of strings is written in 0.35–0.75 times the time of the
  vector of tables, whose tables `serialize_values()` writes one by one.
- Every string is read in 0.19–0.66 times the time: 0.19–0.54 for lists of
  ASCII and 0.52–0.66 for strings of 3 bytes, decoded by CPython from the
  native reader's bytes, a string at a time.
- The last string is found in 0.68–0.74 times the time.

With the pure-Python classes, where the last column is the vector of
strings' ratio to its time with the native classes:

| Benchmark | tafla-gen [string] | tafla-gen [Name] | tafla-gen [string] A/A | [string], to native |
| --- | ---: | ---: | ---: | ---: |
| 10 × 16 chars of ASCII: serialize | 1.578 | 4.264 (2.70×) | 1.580 (1.00×) | 2.53× |
| 10 × 16 chars of ASCII: deserialize | 1.828 | 5.009 (2.74×) | 1.836 (1.00×) | 3.95× |
| 10 × 16 chars of ASCII: read the last string | 0.977 | 1.316 (1.35×) | 0.975 (1.00×) | 2.99× |
| 10 × 256 chars of ASCII: serialize | 1.775 | 5.009 (2.82×) | 1.764 (0.99×) | 2.69× |
| 10 × 256 chars of ASCII: deserialize | 2.165 | 5.405 (2.50×) | 2.171 (1.00×) | 3.75× |
| 10 × 256 chars of ASCII: read the last string | 1.023 | 1.341 (1.31×) | 1.027 (1.00×) | 3.02× |
| 10 × 8 chars of 3 bytes: serialize | 2.069 | 4.479 (2.16×) | 2.064 (1.00×) | 3.24× |
| 10 × 8 chars of 3 bytes: deserialize | 2.370 | 5.341 (2.25×) | 2.375 (1.00×) | 2.55× |
| 10 × 8 chars of 3 bytes: read the last string | 1.025 | 1.340 (1.31×) | 1.029 (1.00×) | 2.76× |
| 100 × 16 chars of ASCII: serialize | 4.872 | 33.8 (6.93×) | 4.851 (1.00×) | 2.01× |
| 100 × 16 chars of ASCII: deserialize | 8.415 | 39.8 (4.73×) | 8.355 (0.99×) | 4.99× |
| 100 × 16 chars of ASCII: read the last string | 1.043 | 1.363 (1.31×) | 1.047 (1.00×) | 3.18× |
| 100 × 256 chars of ASCII: serialize | 6.669 | 38.7 (5.80×) | 6.741 (1.01×) | 2.56× |
| 100 × 256 chars of ASCII: deserialize | 10.1 | 41.3 (4.07×) | 10.1 (1.00×) | 3.50× |
| 100 × 256 chars of ASCII: read the last string | 1.056 | 1.375 (1.30×) | 1.059 (1.00×) | 3.10× |
| 100 × 8 chars of 3 bytes: serialize | 8.934 | 35.2 (3.94×) | 8.934 (1.00×) | 3.54× |
| 100 × 8 chars of 3 bytes: deserialize | 12.8 | 41.6 (3.25×) | 12.9 (1.00×) | 2.06× |
| 100 × 8 chars of 3 bytes: read the last string | 1.064 | 1.382 (1.30×) | 1.053 (0.99×) | 2.79× |
| 10,000 × 16 chars of ASCII: serialize | 361.3 | 3329.1 (9.21×) | 360.8 (1.00×) | 2.14× |
| 10,000 × 16 chars of ASCII: deserialize | 680.8 | 3964.8 (5.82×) | 675.6 (0.99×) | 4.89× |
| 10,000 × 16 chars of ASCII: read the last string | 1.055 | 1.369 (1.30×) | 1.061 (1.01×) | 3.20× |
| 10,000 × 256 chars of ASCII: serialize | 499.4 | 3458.6 (6.93×) | 500.1 (1.00×) | 2.35× |
| 10,000 × 256 chars of ASCII: deserialize | 947.4 | 4106.8 (4.34×) | 969.7 (1.02×) | 2.46× |
| 10,000 × 256 chars of ASCII: read the last string | 1.079 | 1.389 (1.29×) | 1.072 (0.99×) | 3.14× |
| 10,000 × 8 chars of 3 bytes: serialize | 747.8 | 3459.7 (4.63×) | 745.7 (1.00×) | 4.28× |
| 10,000 × 8 chars of 3 bytes: deserialize | 1114.0 | 4122.2 (3.70×) | 1113.9 (1.00×) | 1.89× |
| 10,000 × 8 chars of 3 bytes: read the last string | 1.079 | 1.384 (1.28×) | 1.074 (1.00×) | 2.82× |

- The pure-Python classes write the vector of strings in 0.11–0.46 times
  the time of the vector of tables, read every string in 0.17–0.44 times,
  and find the last in 0.74–0.78 times.
- They take 2.0–4.3 times as long as the native classes to write the vector
  of strings, 1.9–5.0 times to read every string, and 2.8–3.2 times to find
  the last. The vector of tables takes them 4.5–7.0, 3.6–7.6 and 2.6–2.9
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

The report gives each row's fastest value, and the pure-Python classes' ratio
to the native ones'. The full run takes about 17 minutes. A quick run of one
worker per row, without the longest rows, checks that every row works in a few
seconds, which CI runs too:

```sh
uv run python -m tafla_benchmarks.builders --debug-single-value --quiet
```

### Results

One full run on 2026-12-16, of `main` at f3f5dac, on the machine and Python
of the comparison's [results](#results), through the machine's benchmark
lock. Its 1,320 worker runs took 17 minutes, while other processes kept the
1-minute load average between 1.5 and 3.2 on the 10 cores, with a median of
2.1. pyperf's mean was within 5% of the fastest value for 106 of the 110
benchmarks. The others are the native classes' vector of 100,000 builders,
at 5%, and the tables of 100 float64 arrays: the native classes' at 8% and
11%, and the pure-Python classes' in place at 5%, whose two runs' fastest
values differed by 4.1%, where the others' differed by 0.6% at the median.

Fastest value in µs per call, and the pure-Python classes' ratio to the
native ones':

| Benchmark | tafla | tafla (pure) |
| --- | ---: | ---: |
| chain of 10 builders | 10.6 | 15.7 (1.48×) |
| chain of 10 tables in place | 8.334 | 13.2 (1.58×) |
| chain of 200 builders | 204.5 | 291.2 (1.42×) |
| chain of 200 tables in place | 161.5 | 243.4 (1.51×) |
| chain of 400 builders | 408.0 | 577.2 (1.41×) |
| chain of 400 tables in place | 334.8 | 489.6 (1.46×) |
| deep tree (depth 12, fanout 2) of builders | 12072.1 | 16709.3 (1.38×) |
| deep tree (depth 12, fanout 2) in place | 8922.9 | 13631.6 (1.53×) |
| wide tree (depth 4, fanout 10) of builders | 16065.4 | 22616.2 (1.41×) |
| wide tree (depth 4, fanout 10) in place | 11788.6 | 18516.0 (1.57×) |
| vector of 100,000 builders of a uint32 | 93925.8 | 121605.2 (1.29×) |
| vector of 100,000 tables of a uint32 in place | 55368.7 | 80256.1 (1.45×) |
| vector of 5,000 builders of a string | 5309.8 | 7898.5 (1.49×) |
| vector of 5,000 tables of a string in place | 3751.2 | 6281.1 (1.67×) |
| padded nesting of depth 1 from builders | 238.8 | 742.0 (3.11×) |
| padded nesting of depth 1 in place | 238.7 | 738.4 (3.09×) |
| padded nesting of depth 10 from builders | 247.9 | 752.2 (3.03×) |
| padded nesting of depth 10 in place | 246.1 | 752.7 (3.06×) |
| padded nesting of depth 100 from builders | 338.9 | 875.8 (2.58×) |
| padded nesting of depth 100 in place | 317.1 | 852.4 (2.69×) |
| padded nesting of depth 400 from builders | 644.9 | 1282.1 (1.99×) |
| padded nesting of depth 400 in place | 561.8 | 1197.5 (2.13×) |
| table of 1,000 uint8 arrays of 63 B from builders | 475.2 | 1468.1 (3.09×) |
| table of 1,000 uint8 arrays of 63 B in place | 473.6 | 1470.8 (3.11×) |
| table of 1,000 uint8 arrays of 255 B from builders | 478.7 | 1478.4 (3.09×) |
| table of 1,000 uint8 arrays of 255 B in place | 478.2 | 1474.5 (3.08×) |
| table of 100 int16 arrays of 1,000 from builders | 56.1 | 109.3 (1.95×) |
| table of 100 int16 arrays of 1,000 in place | 55.3 | 108.8 (1.97×) |
| table of 100 float64 arrays of 1,000 from builders | 69.8 | 121.9 (1.75×) |
| table of 100 float64 arrays of 1,000 in place | 69.3 | 122.6 (1.77×) |
| table of 2,000 strings of 63 B from builders | 439.8 | 881.2 (2.00×) |
| table of 2,000 strings of 63 B in place | 441.6 | 874.3 (1.98×) |
| table of 2,000 strings of 64 B from builders | 431.7 | 861.5 (2.00×) |
| table of 2,000 strings of 64 B in place | 433.9 | 860.7 (1.98×) |
| table of 2,000 strings of 255 B from builders | 451.2 | 891.7 (1.98×) |
| table of 2,000 strings of 255 B in place | 449.3 | 886.8 (1.97×) |
| table of 2,000 strings of 256 B from builders | 452.9 | 897.4 (1.98×) |
| table of 2,000 strings of 256 B in place | 451.5 | 890.6 (1.97×) |
| padded document of 1,000 rows from builders | 3.551 | 6.334 (1.78×) |
| padded document of 1,000 rows in place | 3.263 | 6.042 (1.85×) |
| table of 16 strings of 8 B from builders | 4.526 | 8.140 (1.80×) |
| table of 16 strings of 8 B in place | 4.280 | 7.836 (1.83×) |
| table of 100 strings of 8 B from builders | 21.5 | 43.0 (2.01×) |
| table of 100 strings of 8 B in place | 21.2 | 42.8 (2.02×) |
| table of 20,000 strings of 8 B from builders | 5070.8 | 9324.3 (1.84×) |
| table of 20,000 strings of 8 B in place | 4993.4 | 9196.7 (1.84×) |
| vector of 5,000 tables of 32 B from builders | 5258.3 | 7701.4 (1.46×) |
| vector of 5,000 tables of 32 B in place | 3670.1 | 6035.5 (1.64×) |
| vector of 5,000 tables of 32 B from bytes | 495.1 | 938.9 (1.90×) |
| vector of 1,000 tables of 512 B from builders | 1170.2 | 1959.5 (1.67×) |
| vector of 1,000 tables of 512 B in place | 907.1 | 1656.4 (1.83×) |
| table of 20,000 uint32s from builders | 4929.8 | 7387.0 (1.50×) |
| table of 20,000 uint32s in place | 4877.8 | 7386.1 (1.51×) |
| rejected vector of 2,000 tables of 1,000 B from builders | 1467.3 | 2016.7 (1.37×) |
| rejected vector of 2,000 tables of 1,000 B in place | 956.8 | 1481.7 (1.55×) |

- Tables recorded in place take 0.59–0.82 times the time of a builder for
  each, with the native classes: 0.79–0.82 for the chains, 0.73–0.74 for
  the trees, 0.59–0.78 for the vectors, and 0.65 for the vector that the
  builder rejects. With the pure-Python classes, they take 0.66–0.85 times.
- The shapes of one table, of arrays or strings, take the same time in
  either way, within 1.5%. The padded document and the table of 16
  strings, whose roots hold little else, take 0.92–0.96 times.
- Padded nesting costs 0.24 ms at depth 1, for its 500 arrays of 200 B, and
  0.64 ms from builders at depth 400, or 1.0 µs for each level, and 0.8 µs
  in place.
- The vector of 5,000 tables of 32 B takes 0.50 ms from the bytes that its
  builders wrote before, against 5.3 ms from the builders, each created in
  the timed call, and 3.7 ms in place.
- The pure-Python classes take 1.3–1.8 times as long as the native ones
  where `TableBuilder`'s own Python does most of the work, as for chains,
  trees and vectors of small tables, 1.5–2.0 times for tables of strings
  and of large arrays, and 3.1 times for the tables of 1,000 small
  arrays, and the padded nesting's 500 at depth 1.
