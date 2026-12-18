# Benchmarks

`yarn bench` times `tafla`'s getters and setters of every element type on their
own, `yarn bench:compare` compares the package with other JavaScript libraries,
`yarn bench:strings` compares how they write and read strings,
`yarn bench:lists` and `yarn bench:list-layouts` how they write and read lists
of strings, `yarn bench:builders` times `TableBuilder` writing tables of nested
tables, and `yarn bench:presence` times optional fields and fields that later
versions append. Run them from `typescript/`. `yarn bench:report` prints the
tables of another language's suite, as [Reporting](#reporting) describes.

## Getters and setters

`yarn bench` times `TableReader`'s getters and `TableBuilder`'s setters of each
element type, from int8 to float64, in five groups:

- **primitive getters** read every field of a table of 1000 fields of one type.
- **typed array getters** read every array of a table of 100 arrays of 1000
  elements, as views of its bytes.
- **primitive setters** write a table of 1000 fields of one type.
- **typed array setters** write a table of 100 arrays of 1000 elements from
  typed arrays of that type.
- **array setters** write the same table from `number[]`s or `bigint[]`s, which
  the builder converts element by element. They run last, since they change the
  type feedback of the code that the typed array setters share.

benk times them, as it times the comparison, which [Method](#method) describes,
and adds an A/A copy of each group's first variant, such as getInt8 A/A, whose
ratio to the first shows the run's noise.

Each variant's call is compiled from a source of its own, which calls its getter
or setter by name, as a caller of that one method would. V8 shares type feedback
between the closures of one function literal, and between identical sources
through its compilation cache, so a loop that every type shares calls their
getters from one megamorphic call site. The Vitest benchmark that `fields/`
replaced had such a loop, and discarded the values: getInt8 took 2.7 µs per 1000
reads, getUint8 to getUint16 about 7 µs, and the other getters 14 to 19 µs,
where each took 0.62 µs on 2026-12-16, in Node 26.15.0 and 27.0.0-alpha alike,
and keeps them.

The getters write each value into a typed array of their type, and each array
into an array, which keeps every result without allocating, so that V8 can't
discard the reads: getInt64's values stay in a `BigInt64Array`, rather than as
BigInts on the heap. Before timing, each variant's first call must read or write
the values it should, compared with `Object.is`.

```sh
uptime
yarn bench
```

It takes the comparison's options, which [Running](#running) lists.

## Comparison

The comparison times tafla and other JavaScript libraries that encode small
tables and typed numeric columns, on generic table shapes:

- **record**: one table of two float64s, an int64 and a 16-byte string.
- **document of 100 and 100,000 rows**: a sized, versioned table of two float64s
  and a string, with a nested table of an int64 and three columns, a Uint32 and
  two Float32.
- **vector of 100 nested tables**: a table holding a vector of tables, each a
  float32 and a nested table of two float32s.
- **array of 100 structs**: a table holding the same items as an array of
  structs of their three float32s, 12 bytes each, written with `StructWriter`
  and `setStructArray()` and read with `getStructArray()` and `readFloat32()`.
- **fixed-size record**: a uint32 and two float32s at fixed offsets, written
  with `StructWriter`, or into new bytes with `writeUint32()`/`writeFloat32()`
  by tafla-gen's code, and read with `readUint32()`/`readFloat32()`.

Each shape is serialized and deserialized, with columns read back as typed
arrays. Documents are also serialized from `number[]` columns, and a column is
summed through each library's per-element accessor. The suite also prints
encoded sizes and what each library does with a truncated document.

**document of 100,000 rows: serialize into reused bytes** writes the large
document into bytes kept between calls, with the libraries that can: tafla-gen's
`serializeInto()` writes it into the start of bytes made once, as long as its
table, rather than into new bytes, and msgpackr's `pack()` is timed again beside
it, since it reuses its `Packr`'s buffer in every call, the serialize row's too.
The other libraries write each message into a buffer of its own.

tafla is timed twice, and both write the same bytes:

- **tafla** writes each table with a `TableBuilder` by hand, recording its
  nested tables among the builder's fields with `setTableInPlace()` and
  `setVectorInPlace()`, and reads the tables with `TableReader`'s getters.
- **tafla-gen** is the code that tafla-gen generates from
  `comparison/workloads.tafla`, in `comparison/generated/tafla/`. A message's
  `serialize()` encodes the message's own strings into the runtime's string
  scratch, counts the table's length with a `TableSizer`, from the strings'
  lengths there, and then writes every other field, nested tables included, into
  bytes of that length with a `TableWriter`, and copies the strings in. The
  record, of fields of fixed size and a string, is written at constant positions
  instead, without a sizer and a writer, and `serializeInto()` counts each
  string before it encodes it. Its readers read each field with a getter, and
  the getters of the vector and of the array of structs return views of their
  items, which read each item when `get(i)` asks for it. Where the generated
  fields are the workload's output, it reads them whole instead, without a
  reader for each struct: the record with `fields()`, the array of structs with
  its view's `fields()`, and the fixed-size record with the struct's static
  `read()`. It takes the workloads' inputs, as the other codecs do, so it
  creates the generated fields of the document and of each item of the vector in
  each call, as the protobufjs codec creates its messages, and creates their
  outputs from the generated readers. The workloads' items and records have the
  generated structs' fields already, so they're passed as they are.

Every language's suite has a copy of the schema. After changing them, regenerate
the code as `rust/gen/README.md` describes.

Four more groups time only tafla's bytes of the vector of nested tables and of
the array of structs, read in two ways: **read the last item**, which a reader
can find without reading the others, and **sum every item**. Each way sums the
three float32s of the items it reads, rather than creating objects of its own,
and `comparison/item-access.ts` holds them:

- **tafla** reads with `TableReader`'s getters by hand: `getVectorOffset()` of
  the last item or `getVectorOffsets()` of every item, and `getStructArray()`
  with `readFloat32()`.
- **tafla-gen** reads with the generated getters, `items()`, which return views:
  the vector's `get(i)` reads one item, and the array of structs' getter of each
  field, such as `value(i)`, reads that field of one struct without creating the
  struct. A loop reads every item.

Each library writes the array of structs in its own fixed-size encoding:
FlatBuffers as a vector of structs, protobuf as a repeated message of the three
floats, which it writes as fixed32s, and msgpackr as an array of each struct's
fields in order, without their keys, in an array for the table, as rmp-serde's
`to_vec()` packs them. protobuf has no structs, and packed repeated floats would
make a column of each field, which the documents time already. msgpackr's
records extension, which `new Packr()` enables, already packs the vector's items
as their keys once and then their values, so its two shapes are about the same
size.

Three groups, the **nested writes**, come after all the others and time only
tafla's writes of the documents of 100 and 100,000 rows and of the vector of 100
nested tables, in two ways that write the same bytes:

- **in place** is the tafla codec's `serialize()`, which records each nested
  table among its parent's fields with `setTableInPlace()` or
  `setVectorInPlace()`. Each ratio compares with it.
- **separate builders**, in `comparison/codecs/tafla.ts`, creates a
  `TableBuilder` for each nested table in each call, the document's columns or
  each item and its pair, and nests it in its parent with `setTable()`, or nests
  the items, from an array of their own, with `setVector()`.

They time a nested table with a builder of its own: one for the small document,
one beside the copies of the large document's columns, and 200 for the vector,
whose 100 items each hold a pair. Before timing, the suite checks that the
separate builders write the bytes that are written in place, and that tafla
reads the inputs back from them, the items' float32s by their bits. Both
variants run the builder's code with the type feedback that the `number[]`
groups before them leave.

### Libraries

| Library               | Why it's comparable                                                                                               |
| --------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `flatbuffers` 25.9.23 | Zero-copy tables with offsets and vectors, like tafla. flatc's generated code is in `comparison/generated/`.      |
| `protobufjs` 8.8.1    | The most used protobuf runtime, with packed repeated floats. Decoding copies into `number[]`.                     |
| `msgpackr` 2.1.4      | A fast schemaless format that packs typed arrays as byte copies. The suite uses its plain JavaScript entry point. |

### Method

[benk](https://github.com/snovader/benk) times the variants, installed from npm
as `@snovader/benk`.

Each group runs its variants interleaved over at least 31 rounds of 1 ms each,
after 10 warm-up rounds, in an order that rotates, so that each variant takes
each position, and follows each other variant, equally often. Load from other
processes then slows every variant alike. benk adds an A/A copy of each group's
first variant, whose ratio to the first shows the run's noise. Every variant has
its own timer loop, compiled from a unique source, which also counts the calls
of a round, so that call sites and type feedback aren't shared. Groups with
`number[]` inputs run last, since they change the type feedback of code the
typed-array groups share. Before timing, every codec must read back exactly what
it wrote.

The scripts run the suite's TypeScript through `@snovader/node-hooks`, as
[the package's README](../README.md) describes, rather than through Node's own
type stripping. Node's stripping invalidates V8's `ArrayBufferDetaching`
protector, in Node 26.13.0 and 27.0.0-alpha alike
([nodejs/node#67632](https://github.com/nodejs/node/issues/67632)). V8's
optimized code then checks typed-array accesses for detached buffers for the
rest of the process, which took tafla's primitive getters about 1.6 times as
long on 2026-11-19, a measurement that no script of the suite repeats. Run a
`.ts` file of the suite by hand with the scripts' flags, and
`node --trace-protector-invalidation` prints nothing.

Each row gives a variant's fastest and median round, per call; their spread, the
interquartile range as a share of the median; the ratio to the group's first
variant; a 95% interval of that ratio from the rounds; and the bytes that a call
allocates on V8's heap, and in array buffers outside it. A group compares its
variants' fastest rounds when every median call takes under 1 µs and allocates
under 1 KiB, and their median rounds otherwise, since the fastest round of a
longer or allocating call leaves out garbage collection that its calls cause. A
variant whose rounds fall into two clusters gets a note below the table. benk's
README describes each column.

A call's heap bytes are how much the heap's used size grew over a sample of
calls, plus what the garbage collections during it freed, which a `GCProfiler`
from `node:v8` reports, less what a sample of nothing takes: the median of 5
samples after the timed rounds. V8's own count of allocated bytes,
`total_allocated_bytes`, grows in steps of whole allocation buffers, of 100 KiB
or more, which is too coarse for a call.

Until 2026-11-19, the suite timed its variants with a harness of its own, which
ran them in alternating order, and counted the calls of a round from a loop that
every variant shared. With it, some short calls took longer in every process: on
2026-11-19, with Node 27.0.0-alpha, tafla's read of the last struct took 94 to
97 ns against 84 to 86 ns with benk, and tafla-gen's record deserialize and
protobufjs's fixed-size record serialize took 8 to 10% longer. When the harness
counted the calls with each variant's own timer loop, as benk does, they took as
long as with benk. The two agreed on the other rows: benk's fastest round was
within 2% of the harness's on most of them, and the median ratio was 0.999.

### Running

```sh
uptime
yarn bench:compare --rounds 41
yarn bench:compare --filter '^nested writes' --rounds 41
```

`--rounds` sets the least rounds (31 by default), `--warmup-rounds` the warm-up
rounds (10), `--sample-ms` how long one round of one variant takes (1 ms), and
`--filter <regex>` runs only the matching groups. `--json <path>` writes every
round's time and position as JSON, and `--json -` writes it to stdout, with the
tables, the encoded sizes included, on stderr. `--no-aa` leaves out the A/A
copies, and `--no-heap` the heap bytes. An unknown option, or an option without
a value, stops the run with an error. Check `uptime` first: a high load from
other processes makes even the fastest round unreliable.

### Limitations

- Node has wider Smis than V8 builds with pointer compression, such as
  Cloudflare's workerd, so integer-heavy code can run differently there.
- protobufjs generates its codecs with `new Function`, which Workers don't
  allow. `pbjs` emits the same code as a static module for that.
- msgpackr packs successive messages into one shared buffer and returns views of
  it, so it allocates once for many messages. The other libraries allocate a
  buffer for each message.
- The heap bytes leave out what V8 allocates outside its heap: the contents of
  every `ArrayBuffer` of more than 64 bytes, such as the bytes of most messages
  and the buffers that builders grow, and protobufjs's and msgpackr's pooled
  buffers. A typed array of up to 64 bytes counts with its contents, and every
  typed array counts its object, about 200 bytes, so they compare objects,
  arrays and small buffers, not all the memory a call takes. benk counts the
  array buffers' contents apart, as the buffers that a call allocates, which the
  results give in a table of their own.
- tafla-gen's codec creates the generated fields from the workloads' flat inputs
  in each call, which a caller that holds its values in the generated shape
  wouldn't, and reads the document's and the vector's outputs from the generated
  readers, objects of their own that the builder codec doesn't create.

### Results

These runs predate the nested writes, which have no published results yet.

Runs on 2026-12-16 of `main` at f3f5dace, on an Apple M2 Pro with 32 GB in macOS
27.0.1, with Node 26.15.0 (V8 14.6) and Node 27.0.0-alpha (V8 15.6) in turn.
Each ran `yarn bench:compare --rounds 61 --sample-ms 5 --no-heap` twice, for the
times, and once without `--no-heap`, for the bytes, since benk's samples of the
heap can slow the groups after them, as
[Comparing two builds](#comparing-two-builds) describes. A process took 44 to 54
seconds. Other processes kept the 1-minute load average at 1.9 to 2.8 on the 10
cores, and no other benchmark ran meanwhile.

Each table of times gives a group's fastest round where every call took under 1
µs, and its median round otherwise, as benk reports, with each time's ratio to
tafla's. The results before these gave the fastest call of every group, from the
suite's earlier harness, so a time of 1 µs or more here compares with an earlier
one only by its ratio.

The times are the first run's. In the second run with Node 26, tafla's and
tafla-gen's times were within 5% of them, with a median difference of 0.8%, but
for both codecs' small document serialize, at 1.08 and 1.06 times, and array of
structs serialize, at 1.08 and 1.12 times, and tafla's read of the large
document, at 0.92 times. Every codec's median difference was 1.1%. With Node 27,
the median differences were 0.5% and 0.6%, and only tafla's array of structs
serialize differed by more than 5%, at 1.06 times. The A/A copies were within 3%
of their variants in both runs, but for the large document serialize and tafla's
array of structs serialize, at 0.95 and 1.05 times in Node 26's second run.
tafla's array of structs serialize and read of the large document fell into two
modes with Node 26, as did tafla-gen's sum of the large document's column.

Node 26.15.0:

| Benchmark                                             |   tafla |       tafla-gen |     flatbuffers |       protobufjs |        msgpackr |
| ----------------------------------------------------- | ------: | --------------: | --------------: | ---------------: | --------------: |
| record: serialize                                     |  151 ns | 76.1 ns (0.51×) |  456 ns (3.03×) |   212 ns (1.41×) |  367 ns (2.44×) |
| record: deserialize                                   | 99.7 ns |  103 ns (1.03×) |  186 ns (1.86×) |   286 ns (2.87×) |  292 ns (2.92×) |
| document of 100 rows: serialize                       |  651 ns |  533 ns (0.82×) | 2.89 µs (4.30×) |  3.12 µs (4.56×) | 1.21 µs (1.88×) |
| document of 100 rows: deserialize                     |  200 ns |  207 ns (1.04×) |  301 ns (1.52×) |  2.21 µs (11.1×) | 1.50 µs (7.55×) |
| document of 100 rows: sum a column per element        |  159 ns |  167 ns (1.05×) |  656 ns (4.13×) |  1.18 µs (7.46×) | 1.62 µs (10.1×) |
| document of 100,000 rows: serialize                   | 47.4 µs | 46.7 µs (0.99×) | 3.71 ms (78.2×) |  3.28 ms (71.7×) | 32.2 µs (0.70×) |
| document of 100,000 rows: deserialize                 |  206 ns |  283 ns (1.07×) |  344 ns (1.58×) | 1.59 ms (7,697×) |  54.8 µs (262×) |
| document of 100,000 rows: sum a column per element    | 89.3 µs | 89.8 µs (1.01×) |  579 µs (6.49×) |  1.17 ms (13.2×) |  187 µs (2.04×) |
| document of 100,000 rows: serialize into reused bytes |         |         20.2 µs |                 |                  | 30.6 µs (1.48×) |
| vector of 100 nested tables: serialize                | 11.8 µs | 2.57 µs (0.21×) | 14.7 µs (1.25×) |  9.82 µs (0.84×) | 11.8 µs (0.99×) |
| vector of 100 nested tables: deserialize              | 1.47 µs | 2.24 µs (1.53×) | 5.11 µs (3.47×) |  6.40 µs (4.34×) | 3.71 µs (2.53×) |
| array of 100 structs: serialize                       |  790 ns |  481 ns (0.60×) | 2.39 µs (2.90×) |  6.98 µs (8.97×) | 5.22 µs (6.77×) |
| array of 100 structs: deserialize                     |  948 ns |  878 ns (0.93×) | 2.04 µs (2.15×) |  5.33 µs (5.63×) | 3.58 µs (3.79×) |
| fixed-size record: serialize                          | 36.6 ns | 28.8 ns (0.79×) |  321 ns (8.78×) |   116 ns (3.18×) |  282 ns (7.72×) |
| fixed-size record: deserialize                        | 8.57 ns | 7.58 ns (0.88×) | 65.9 ns (7.69×) |  37.9 ns (4.43×) |  196 ns (22.8×) |
| document of 100 rows: serialize number[]              |  929 ns |  853 ns (0.87×) | 2.66 µs (2.75×) |  3.01 µs (3.34×) | 2.01 µs (2.22×) |
| document of 100,000 rows: serialize number[]          |  253 µs |  253 µs (1.00×) | 1.47 ms (5.82×) |  2.62 ms (10.6×) |  306 µs (1.15×) |

Node 27.0.0-alpha:

| Benchmark                                             |   tafla |       tafla-gen |     flatbuffers |      protobufjs |        msgpackr |
| ----------------------------------------------------- | ------: | --------------: | --------------: | --------------: | --------------: |
| record: serialize                                     |  158 ns | 71.6 ns (0.45×) |  484 ns (3.06×) |  208 ns (1.32×) |  348 ns (2.20×) |
| record: deserialize                                   | 94.6 ns | 97.0 ns (1.03×) |  210 ns (2.22×) |  258 ns (2.73×) |  286 ns (3.03×) |
| document of 100 rows: serialize                       |  630 ns |  471 ns (0.76×) | 2.47 µs (3.95×) | 2.64 µs (4.25×) | 1.22 µs (1.94×) |
| document of 100 rows: deserialize                     |  198 ns |  194 ns (0.98×) |  338 ns (1.70×) | 2.02 µs (10.2×) | 1.48 µs (7.48×) |
| document of 100 rows: sum a column per element        |  160 ns |  166 ns (1.03×) |  665 ns (4.18×) | 1.16 µs (7.26×) | 1.58 µs (9.97×) |
| document of 100,000 rows: serialize                   | 33.9 µs | 33.7 µs (0.99×) | 1.51 ms (44.4×) | 2.02 ms (59.6×) | 23.6 µs (0.70×) |
| document of 100,000 rows: deserialize                 |  194 ns |  190 ns (0.98×) |  333 ns (1.71×) | 998 µs (5,158×) |  40.7 µs (211×) |
| document of 100,000 rows: sum a column per element    | 89.4 µs | 89.2 µs (1.00×) |  579 µs (6.47×) |  929 µs (10.4×) |  187 µs (2.09×) |
| document of 100,000 rows: serialize into reused bytes |         |         19.2 µs |                 |                 | 23.0 µs (1.20×) |
| vector of 100 nested tables: serialize                | 9.36 µs | 1.98 µs (0.21×) | 12.4 µs (1.33×) | 6.99 µs (0.76×) | 11.5 µs (1.23×) |
| vector of 100 nested tables: deserialize              |  883 ns | 1.48 µs (1.68×) | 4.69 µs (5.32×) | 6.35 µs (7.19×) | 3.75 µs (4.26×) |
| array of 100 structs: serialize                       |  831 ns |  472 ns (0.58×) | 1.46 µs (1.72×) | 4.93 µs (6.01×) | 4.45 µs (5.34×) |
| array of 100 structs: deserialize                     |  903 ns |  834 ns (0.92×) | 1.49 µs (1.64×) | 4.72 µs (5.20×) | 3.20 µs (3.54×) |
| fixed-size record: serialize                          | 37.7 ns | 28.1 ns (0.74×) |  330 ns (8.77×) |  117 ns (3.12×) |  273 ns (7.25×) |
| fixed-size record: deserialize                        | 7.93 ns | 7.10 ns (0.90×) | 75.8 ns (9.55×) | 37.1 ns (4.67×) |  174 ns (21.9×) |
| document of 100 rows: serialize number[]              |  797 ns |  649 ns (0.81×) | 2.42 µs (3.09×) | 2.63 µs (3.31×) | 2.02 µs (2.55×) |
| document of 100,000 rows: serialize number[]          |  154 µs |  155 µs (1.01×) | 1.43 ms (9.24×) | 1.99 ms (12.9×) |  192 µs (1.24×) |

Bytes allocated on V8's heap per call, with Node 26.15.0, which leave out the
contents of `ArrayBuffer`s of more than 64 bytes, such as most messages' bytes:

| Benchmark                                             |  tafla | tafla-gen | flatbuffers | protobufjs | msgpackr |
| ----------------------------------------------------- | -----: | --------: | ----------: | ---------: | -------: |
| record: serialize                                     |    680 |       280 |       1,368 |        529 |      440 |
| record: deserialize                                   |    328 |       360 |         552 |        896 |      776 |
| document of 100 rows: serialize                       |  1,297 |       777 |       1,750 |      4,853 |    1,192 |
| document of 100 rows: deserialize                     |    664 |       824 |         960 |      5,824 |    2,441 |
| document of 100 rows: sum a column per element        |    288 |       416 |         256 |      4,695 |    2,456 |
| document of 100,000 rows: serialize                   |  1,335 |       795 |       7,477 |  3,205,528 |    1,467 |
| document of 100,000 rows: deserialize                 |    664 |       793 |         944 |  4,384,258 |    2,408 |
| document of 100,000 rows: sum a column per element    |    288 |       416 |         256 |  4,378,542 |    2,424 |
| document of 100,000 rows: serialize into reused bytes |        |       679 |             |            |    1,470 |
| vector of 100 nested tables: serialize                | 30,809 |    14,126 |       7,456 |     15,091 |    5,240 |
| vector of 100 nested tables: deserialize              | 11,499 |    18,736 |      18,707 |     25,825 |   17,034 |
| array of 100 structs: serialize                       |    928 |       440 |       6,154 |      1,409 |   13,012 |
| array of 100 structs: deserialize                     | 10,754 |    10,831 |      14,685 |     22,624 |   23,442 |
| fixed-size record: serialize                          |    232 |       232 |       1,042 |        401 |      488 |
| fixed-size record: deserialize                        |     96 |        96 |         312 |        272 |      680 |
| document of 100 rows: serialize number[]              |  1,301 |       777 |       1,752 |      4,903 |    1,792 |
| document of 100,000 rows: serialize number[]          |  1,299 |       764 |       5,950 |  3,201,980 |    2,036 |

Bytes of array buffers' contents allocated outside the heap per call, with Node
26.15.0, in the groups that allocate any:

| Benchmark                                             |     tafla | tafla-gen | flatbuffers | protobufjs |  msgpackr |
| ----------------------------------------------------- | --------: | --------: | ----------: | ---------: | --------: |
| record: serialize                                     |         0 |         0 |       1,024 |        175 |         0 |
| document of 100 rows: serialize                       |     1,296 |     1,296 |       3,072 |      5,312 |     1,240 |
| document of 100 rows: deserialize                     |         0 |         0 |           0 |      1,200 |     1,200 |
| document of 100 rows: sum a column per element        |         0 |         0 |           0 |          0 |     1,200 |
| document of 100,000 rows: serialize                   | 1,200,096 | 1,200,096 |   4,193,280 |  4,687,888 | 1,200,128 |
| document of 100,000 rows: deserialize                 |         0 |         0 |           0 |  1,200,000 | 1,200,000 |
| document of 100,000 rows: sum a column per element    |         0 |         0 |           0 |          0 | 1,200,000 |
| document of 100,000 rows: serialize into reused bytes |           |         0 |             |            | 1,155,679 |
| vector of 100 nested tables: serialize                |     3,208 |     3,208 |       7,168 |      6,023 |         0 |
| array of 100 structs: serialize                       |     2,408 |     1,208 |       3,072 |      5,660 |         0 |
| fixed-size record: serialize                          |         0 |         0 |       1,024 |        145 |         0 |
| document of 100 rows: serialize number[]              |     1,296 |     1,296 |       3,072 |      5,298 |     3,199 |
| document of 100,000 rows: serialize number[]          | 1,200,096 | 1,200,096 |   4,193,280 |  4,687,888 | 2,463,293 |

- tafla-gen writes a table in 0.21 to 1.00 times the time of the hand-written
  `TableBuilder` code with Node 26: the record in 76 ns against 151 ns, the
  small document in 533 ns against 651 ns, and the vector of 100 nested tables
  in 2.6 µs against 11.8 µs, allocating 14 KB on the heap against 31 KB. That
  includes creating the generated fields of each of the 100 items from the
  workload's.
- The large document, which is mostly its columns' 1.2 MB, takes 47 µs either
  way with Node 26, and 34 µs with Node 27. From `number[]` columns, which both
  convert element by element, it takes 253 µs with Node 26 and 154 to 155 µs
  with Node 27. Into reused bytes, tafla-gen's `serializeInto()` writes it in
  20.2 µs, against msgpackr's 30.6 µs, and in 19.2 µs against 23.0 µs with
  Node 27.
- The array of structs is written in 481 ns against 790 ns: tafla-gen's code
  writes the structs straight into the table, where the `TableBuilder` code
  writes them into bytes of their own first, 2,408 bytes of array buffers
  against 1,208. The `TableBuilder` code's rounds fell into two modes with Node
  26, and it took 1.08 times as long in the second run. With Node 27, it took
  472 ns against 831 ns.
- The generated readers read the record and the small document within 5% of the
  hand-written reads, which call the same `TableReader` getters, and the array
  of structs and the fixed-size record, which they read whole, in 0.93 and 0.88
  times the time. They read the large document in 1.07 times the time with Node
  26, whose rounds spread by 41% of their median, and in 0.98 times with
  Node 27. The vector's reader creates an `Item` and a `Pair` for each item,
  from which the codec creates the workload's items: it takes 2.2 µs against 1.5
  µs, allocating 19 KB against 11 KB.
- With Node 26, tafla-gen writes every workload but the large document faster
  than the other libraries, and tafla and tafla-gen read every workload faster.
  msgpackr writes the large document in 0.70 times tafla's time, into the buffer
  that its `Packr` reuses.
- Node 27 took 0.88 to 1.05 times Node 26's time for most of tafla's and
  tafla-gen's rows. It wrote the large document in 0.72 times the time, as
  msgpackr did, where protobufjs took 0.62 times and flatbuffers 0.41 times,
  read the vector in 0.60 and 0.66 times, summed its items in 0.61 and 0.53
  times, and wrote the large document from `number[]` columns in 0.61 times.
- Against the figures of 2026-12-11, of `main` at e7e36534 with Node 26.13.0,
  some of Node 26's rows took longer for every library: the large document from
  `number[]` columns 1.54 and 1.57 times as long for tafla and tafla-gen, and
  1.48 and 1.28 times for msgpackr and protobufjs, and tafla's vector serialize
  1.20 times. Timed in processes of their own, rotated, without the heap bytes,
  e7e36534 and f3f5dace took as long as each other on these rows, within 4%,
  with Node 26.13.0, 26.15.0 and 27.0.0-alpha alike. With either commit, Node
  26.15.0 took 1.55 times Node 26.13.0's time for the large document from
  `number[]` columns, 1.14 times for tafla's vector serialize and 1.26 times for
  tafla-gen's read of the large document, so the difference is the newer Node's.
  tafla-gen's record serialize took 0.91 to 0.96 times e7e36534's time.

#### Reading items

The four groups that read tafla's items, from the same runs. Node 26.15.0:

| Benchmark                                       |   tafla |       tafla-gen |
| ----------------------------------------------- | ------: | --------------: |
| vector of 100 nested tables: read the last item | 69.8 ns | 77.0 ns (1.10×) |
| vector of 100 nested tables: sum every item     | 1.10 µs | 1.28 µs (1.17×) |
| array of 100 structs: read the last item        | 88.5 ns |  102 ns (1.16×) |
| array of 100 structs: sum every item            |  755 ns |  660 ns (0.87×) |

Node 27.0.0-alpha:

| Benchmark                                       |   tafla |       tafla-gen |
| ----------------------------------------------- | ------: | --------------: |
| vector of 100 nested tables: read the last item | 62.3 ns | 76.5 ns (1.23×) |
| vector of 100 nested tables: sum every item     |  675 ns |  672 ns (1.00×) |
| array of 100 structs: read the last item        | 86.0 ns | 96.3 ns (1.12×) |
| array of 100 structs: sum every item            |  708 ns |  620 ns (0.88×) |

Bytes allocated on V8's heap per call, with Node 26.15.0:

| Benchmark                                       | tafla | tafla-gen |
| ----------------------------------------------- | ----: | --------: |
| vector of 100 nested tables: read the last item |   184 |       344 |
| vector of 100 nested tables: sum every item     | 1,032 |     8,265 |
| array of 100 structs: read the last item        |   288 |       360 |
| array of 100 structs: sum every item            |   288 |       360 |

- The generated views read the last item without reading the others, as
  `TableReader` does by hand: in 77 ns against 70 ns for the vector, and 102 ns
  against 89 ns for the array, with Node 26.
- Summing every item of the vector through its view takes 1.28 µs against 1.10
  µs by hand with Node 26, which creates an `Item` and a `Pair` for each item,
  8.3 KB in all. With Node 27 it takes 672 ns against 675 ns, and allocates 280
  bytes against 1,049, since V8 15.6 removes each item's objects.
- Summing the array of structs through its view's getters of each field takes
  660 ns against 755 ns with `readFloat32()` by hand, and 620 ns against 708 ns
  with Node 27.

## Strings

`yarn bench:strings` compares how tafla and the comparison's libraries write and
read strings, which the comparison's workloads hold one of, of 16 bytes of
ASCII. Each table holds 16 distinct strings of one shape and nothing else, so
that a call spends most of its time on their UTF-8:

- 8 characters of ASCII, 8 with one of 2 bytes, and 8 of 3 bytes
- 16 characters with two of 2 bytes, and 15 with one of 4 bytes, a surrogate
  pair
- 16 and 32 characters of ASCII, 31 with the last of 2 bytes, and 32 of 2 and of
  3 bytes
- 20 characters with the last of 2 bytes, 24 of ASCII and 24 of 2 bytes from the
  5th, 28 of ASCII, 27 with the 14th of 3 bytes, 30 with the last of 3 bytes,
  and 28 of 3 bytes from the 7th, between 17 and 32 characters, where tafla
  chooses between its own loop and `Buffer`'s `write()` in Node
- 33 characters of ASCII, and 33 with the last of 2 bytes, either side of the
  longest strings that tafla reads without a `TextDecoder`
- 64, 256 and 1,024 characters of ASCII, and 256 of 3 bytes
- 16 empty strings, which time what a call takes without any: the table, its
  offsets and lengths, and the library's own work

The characters of 2 bytes are Latin-1 letters, which V8 stores in a byte, the
characters of 3 bytes CJK ideographs, and those of 4 bytes emoji. Each string is
flat, as a decoder returns it, rather than a concatenation.

The suite times string fields, so tafla writes a table of 16 string fields,
rather than a vector of strings, which [Lists of strings](#lists-of-strings)
times, with a `TableBuilder` and reads it with `getString()`, and tafla-gen's
code, generated from `strings/strings.tafla` into `strings/generated/tafla/`,
encodes the strings once, into the runtime's string scratch, as one run, adds
the run's length to a `TableSizer`, copies the run into the bytes of its
`TableWriter`, with each string's offset, and reads the table with its getters.
Both write the same bytes, which the suite checks. The other libraries write
what they'd write for an array of strings: FlatBuffers a vector of strings, with
code written by hand in the shape that flatc generates, protobufjs a repeated
string, and msgpackr an array. Before timing, every codec must read back every
string.

benk times the groups as it times the comparison. In the results below, the 16
empty strings took 0.47 to 0.63 times the time of tafla's tables of 8 characters
of ASCII, and 0.04 to 0.41 times the time of those of 64 characters and more.

```sh
uptime
yarn bench:strings --rounds 41
```

It takes the comparison's options.

### Without `Buffer`

In Node, tafla counts and writes longer strings with `Buffer`'s methods, which a
browser doesn't have. `yarn bench:strings:no-buffer` runs the same suite with
`core/test/no-buffer.ts` preloaded, which removes `Buffer` before any package
loads, so that tafla takes the paths that it takes in a browser: its own loops,
and `TextEncoder` for longer strings. The run's first line names the preload.

```sh
uptime
yarn bench:strings:no-buffer --rounds 41
```

The other libraries run without `Buffer` too, so each takes whatever path it has
for a host without it, and its rows aren't those of the run with `Buffer`
either. A process has `Buffer` or doesn't, since tafla looks for it once, when
the package loads, so the two runs are processes of their own and their rows
compare as two builds' do, below. This is V8 without `Buffer`, rather than a
browser: another engine's `TextEncoder` and typed arrays have their own costs.

### Comparing two builds

To compare two builds of the package, such as a branch and main, run each in
processes of its own, alternating, and compare their rows. The other libraries'
rows, whose code doesn't change, show the processes' noise. Leave out the heap
bytes with `--no-heap`: in Node 24, 26 and 27, benk's samples of a group's heap
bytes left V8's young generation smaller in some processes, depending on the
build, and the next group's allocating variants, the other libraries' too, took
up to 1.6 times as long. With the young generation's size fixed by
`--min-semi-space-size=16 --max-semi-space-size=16`, or without the samples,
they took as long as in the other processes.

### Limitations

- msgpackr packs into a buffer that its `Packr` reuses, and returns a view of
  it, which a caller that keeps the bytes copies. The other libraries allocate a
  buffer for each table. On 2026-12-11, in a script written for the measurement,
  serializing and then copying the view with `slice()` took 17 to 31 ns longer
  than serializing alone for the 16 empty strings, in Node 26 and 27. For 256
  characters of 3 bytes, about 12 KB, it took 30 to 60 ns longer, of 2.8 to 3.0
  µs, which is within the spread of that group's A/A copy, so the script didn't
  resolve what that copy costs.
- The suite uses msgpackr's plain JavaScript entry point, as the comparison
  does, without its native string extractor.
- tafla-gen creates its generated fields from the input array in each call, as
  the protobufjs codec creates its message.

### Results

Two runs on 2026-12-16 of `main` at f3f5dace, each of
`yarn bench:strings --rounds 41 --no-heap`, on an Apple M2 Pro with 32 GB in
macOS 27.0.1, with Node 26.15.0 and with Node 27.0.0-alpha. Other processes kept
the 1-minute load average at 2.3 to 3.1 on the 10 cores. The tables give the
first run with Node 26.15.0: each group's median round, as benk reports, with
its ratio to tafla's. The second run's times differed from them by a median of
1.8%, and by up to 1.75 times for tafla-gen's 32 characters of 2 bytes, whose
rounds fell into two modes in the second run. The A/A copies were within 0.97 to
1.07 times their variants.

Serialize:

| Strings                        |   tafla |       tafla-gen |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------------ | ------: | --------------: | --------------: | --------------: | --------------: |
| empty                          |  486 ns |  380 ns (0.77×) | 1.55 µs (3.19×) |  269 ns (0.56×) |  217 ns (0.45×) |
| 8 chars of ASCII               |  773 ns |  516 ns (0.67×) | 1.73 µs (2.24×) |  561 ns (0.73×) |  444 ns (0.57×) |
| 8 chars, one of 2 bytes        |  933 ns |  631 ns (0.66×) | 1.75 µs (1.86×) |  603 ns (0.64×) |  465 ns (0.50×) |
| 8 chars of 3 bytes             | 1.15 µs |  793 ns (0.68×) | 2.13 µs (1.81×) |  808 ns (0.70×) |  591 ns (0.52×) |
| 16 chars, two of 2 bytes       | 1.41 µs |  878 ns (0.62×) | 1.94 µs (1.41×) |  901 ns (0.64×) |  718 ns (0.52×) |
| 15 chars, one of 4 bytes       | 1.29 µs |  809 ns (0.63×) | 2.06 µs (1.59×) |  852 ns (0.66×) |  689 ns (0.54×) |
| 16 chars of ASCII              | 1.13 µs |  745 ns (0.66×) | 1.97 µs (1.74×) |  849 ns (0.76×) |  687 ns (0.61×) |
| 31 chars, last of 2 bytes      | 1.76 µs | 1.12 µs (0.64×) | 2.23 µs (1.25×) | 1.40 µs (0.80×) | 1.58 µs (0.89×) |
| 20 chars, last of 2 bytes      | 1.33 µs |  774 ns (0.58×) | 2.03 µs (1.48×) |  944 ns (0.71×) |  807 ns (0.61×) |
| 24 chars of ASCII              | 1.37 µs |  803 ns (0.58×) | 1.94 µs (1.42×) | 1.01 µs (0.74×) |  893 ns (0.65×) |
| 24 chars, 2 bytes from the 5th | 1.89 µs | 1.02 µs (0.54×) | 2.34 µs (1.22×) | 1.33 µs (0.72×) | 1.41 µs (0.75×) |
| 28 chars of ASCII              | 1.60 µs |  932 ns (0.58×) | 2.17 µs (1.38×) | 1.30 µs (0.84×) | 1.13 µs (0.72×) |
| 27 chars, the 14th of 3 bytes  | 1.78 µs | 1.02 µs (0.57×) | 2.48 µs (1.39×) | 1.23 µs (0.68×) | 1.02 µs (0.57×) |
| 30 chars, last of 3 bytes      | 1.81 µs | 1.13 µs (0.62×) | 2.65 µs (1.42×) | 1.38 µs (0.76×) | 1.52 µs (0.85×) |
| 28 chars, 3 bytes from the 7th | 2.65 µs | 2.23 µs (0.75×) | 5.59 µs (2.08×) | 1.95 µs (0.74×) | 1.92 µs (0.73×) |
| 32 chars of ASCII              | 1.72 µs |  960 ns (0.56×) | 2.17 µs (1.26×) | 1.41 µs (0.83×) | 1.27 µs (0.74×) |
| 32 chars of 2 bytes            | 2.18 µs | 1.06 µs (0.49×) | 2.92 µs (1.34×) | 1.85 µs (0.84×) | 1.52 µs (0.69×) |
| 32 chars of 3 bytes            | 3.23 µs | 2.18 µs (0.67×) | 6.90 µs (2.06×) | 2.20 µs (0.68×) | 1.92 µs (0.59×) |
| 33 chars of ASCII              | 1.06 µs |  793 ns (0.74×) | 3.60 µs (3.38×) | 1.43 µs (1.36×) | 1.30 µs (1.23×) |
| 33 chars, last of 2 bytes      | 1.09 µs |  806 ns (0.73×) | 3.68 µs (3.39×) | 1.45 µs (1.35×) | 1.33 µs (1.23×) |
| 64 chars of ASCII              | 1.19 µs | 1.49 µs (1.15×) | 4.60 µs (3.81×) | 1.05 µs (0.92×) |  647 ns (0.55×) |
| 256 chars of ASCII             | 1.41 µs | 1.71 µs (1.21×) | 6.36 µs (4.37×) | 1.74 µs (1.22×) |  821 ns (0.58×) |
| 256 chars of 3 bytes           | 4.23 µs | 4.61 µs (1.07×) | 11.6 µs (2.62×) | 5.18 µs (1.18×) | 2.94 µs (0.69×) |
| 1,024 chars of ASCII           | 3.48 µs | 3.37 µs (0.98×) | 11.6 µs (3.15×) | 4.42 µs (1.23×) | 1.57 µs (0.46×) |

Deserialize:

| Strings                        |   tafla |       tafla-gen |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------------ | ------: | --------------: | --------------: | --------------: | --------------: |
| empty                          |  227 ns |  279 ns (1.24×) | 1.23 µs (5.43×) |  186 ns (0.83×) |  153 ns (0.68×) |
| 8 chars of ASCII               |  479 ns |  546 ns (1.15×) | 1.49 µs (3.09×) |  384 ns (0.80×) |  385 ns (0.80×) |
| 8 chars, one of 2 bytes        |  773 ns |  844 ns (1.09×) | 1.75 µs (2.26×) | 2.18 µs (2.80×) |  880 ns (1.14×) |
| 8 chars of 3 bytes             |  936 ns | 1.01 µs (1.07×) | 2.80 µs (2.94×) | 3.07 µs (3.27×) |  997 ns (1.07×) |
| 16 chars, two of 2 bytes       | 1.02 µs | 1.05 µs (1.06×) | 1.98 µs (1.96×) | 2.37 µs (2.36×) | 1.12 µs (1.11×) |
| 15 chars, one of 4 bytes       | 1.14 µs | 1.23 µs (1.09×) | 2.09 µs (1.86×) | 2.52 µs (2.23×) | 1.19 µs (1.05×) |
| 16 chars of ASCII              |  721 ns |  823 ns (1.15×) | 1.49 µs (2.06×) |  597 ns (0.83×) | 1.13 µs (1.56×) |
| 31 chars, last of 2 bytes      | 2.09 µs | 2.17 µs (1.02×) | 2.23 µs (1.07×) | 2.74 µs (1.30×) | 2.04 µs (0.98×) |
| 20 chars, last of 2 bytes      | 1.59 µs | 1.68 µs (1.05×) | 1.83 µs (1.15×) | 2.37 µs (1.49×) | 1.54 µs (0.96×) |
| 24 chars of ASCII              |  916 ns | 1.01 µs (1.10×) | 1.43 µs (1.56×) |  787 ns (0.84×) | 1.70 µs (1.85×) |
| 24 chars, 2 bytes from the 5th | 2.81 µs | 2.88 µs (1.02×) | 2.47 µs (0.88×) | 3.11 µs (1.11×) | 2.00 µs (0.72×) |
| 28 chars of ASCII              | 1.04 µs | 1.11 µs (1.08×) | 1.42 µs (1.38×) | 1.02 µs (0.98×) | 1.88 µs (1.74×) |
| 27 chars, the 14th of 3 bytes  | 1.82 µs | 1.92 µs (1.05×) | 2.25 µs (1.23×) | 2.71 µs (1.49×) | 1.96 µs (1.08×) |
| 30 chars, last of 3 bytes      | 2.16 µs | 2.28 µs (1.05×) | 2.21 µs (1.04×) | 2.83 µs (1.32×) | 2.14 µs (0.99×) |
| 28 chars, 3 bytes from the 7th | 2.75 µs | 2.75 µs (1.00×) | 2.97 µs (1.08×) | 2.90 µs (1.05×) | 2.85 µs (1.05×) |
| 32 chars of ASCII              | 1.16 µs | 1.25 µs (1.09×) | 1.45 µs (1.26×) |  997 ns (0.86×) | 2.13 µs (1.84×) |
| 32 chars of 2 bytes            | 2.66 µs | 2.64 µs (0.99×) | 2.74 µs (1.03×) | 2.82 µs (1.06×) | 2.48 µs (0.93×) |
| 32 chars of 3 bytes            | 2.69 µs | 2.69 µs (1.00×) | 2.62 µs (0.97×) | 2.81 µs (1.05×) | 2.58 µs (0.96×) |
| 33 chars of ASCII              | 1.28 µs | 1.30 µs (1.02×) | 1.44 µs (1.13×) | 1.05 µs (0.82×) | 2.15 µs (1.64×) |
| 33 chars, last of 2 bytes      | 2.59 µs | 2.62 µs (1.01×) | 2.09 µs (0.80×) | 2.64 µs (1.02×) | 2.12 µs (0.82×) |
| 64 chars of ASCII              | 1.36 µs | 1.35 µs (0.98×) | 1.51 µs (1.10×) | 1.45 µs (1.06×) | 4.09 µs (2.94×) |
| 256 chars of ASCII             | 1.47 µs | 1.44 µs (0.99×) | 1.59 µs (1.07×) | 1.60 µs (1.09×) | 1.55 µs (1.04×) |
| 256 chars of 3 bytes           | 5.95 µs | 5.90 µs (0.99×) | 6.88 µs (1.16×) | 6.07 µs (1.02×) | 6.78 µs (1.15×) |
| 1,024 chars of ASCII           | 1.84 µs | 1.98 µs (1.06×) | 2.09 µs (1.12×) | 2.05 µs (1.14×) | 2.01 µs (1.08×) |

- tafla-gen's code writes the tables of up to 33 characters in 0.49 to 0.77
  times the time of `TableBuilder`, and those of 64 characters and more in 0.98
  to 1.21 times. It reads them in 0.98 to 1.24 times the time of `getString()`
  by hand, for its reader and getters. With Node 27, it writes them in 0.51 to
  0.93 times the time, and reads them in 1.02 to 1.39 times.
- protobufjs writes the strings in 0.56 to 1.36 times tafla's time, and
  msgpackr, which reuses its buffer, in 0.45 to 1.23 times. FlatBuffers takes
  1.22 to 4.37 times as long.
- protobufjs reads strings of ASCII of up to 33 characters in 0.80 to 0.98 times
  tafla's time, longer strings of ASCII in 1.06 to 1.14 times, and the other
  strings in 1.02 to 3.27 times. msgpackr reads them in 0.68 to 2.94 times
  tafla's time, and FlatBuffers in 0.80 to 5.43 times.
- Against the figures of 2026-12-11, of `main` at e7e36534 with Node 26.13.0,
  tafla writes the strings of 33 to 256 characters in 0.56 to 0.69 times the
  time, since it writes longer strings with `Buffer`'s methods in Node, and
  tafla-gen's code writes the tables of 8 to 256 characters in 0.46 to 0.77
  times, since it encodes a message's strings once. The other shapes took 0.93
  to 1.05 times as long. With Node 26, tafla reads strings outside ASCII of 32
  characters and more in 1.14 to 1.23 times the time, and strings of ASCII of 33
  characters and more in 0.84 to 0.91 times. Timed in processes of their own,
  e7e36534 and f3f5dace read them in the same time, within 2%, under each Node:
  Node 26.15.0 reads them in 1.10 to 1.21 and 0.87 times Node 26.13.0's time,
  and every library's reads of 256 characters of 3 bytes took about 1.2 times as
  long.

## Lists of strings

`yarn bench:lists` compares how tafla and the other libraries write and read
lists of 10, 100 and 10,000 distinct strings: 8, 16 and 256 characters of ASCII,
16 with two of 2 bytes, 16 of ASCII with one character of 2 bytes in every tenth
string, and in every string but the first, and 8 and 256 of 3 bytes. tafla
writes each list in two ways, each written with a `TableBuilder` by hand and by
the code that tafla-gen generates from `strings/lists/lists.tafla` into
`strings/lists/generated/`:

- **`[string]`**, the vector of strings, whose items are the strings' UTF-8.
  tafla-gen's `serialize()` has its sizer encode the vector into the runtime's
  string scratch, which gives its length, and its writer copy it into the table,
  or counts and encodes a vector that may need more than the scratch's 64 KiB,
  as the lists of 10,000 strings do. `TableBuilder` and tafla-gen's code write
  the same bytes, which the suite checks. tafla reads every string with
  `getStrings()`, tafla-gen with its getter's `StringVector` and `toArray()`,
  which calls it, and **tafla [string] each** reads them a string at a time with
  `StringVector.get(i)`. `getStrings()` decodes the strings after two of ASCII
  in a row in runs of at most 16 KiB, and slices them from each run, so **each**
  shows what that saves.
- **`[Name]`**, how a schema holds a list of strings without one: a vector of
  tables of one string each. tafla records each table in place with
  `setVectorInPlace()` and reads each string with `getString()`, and tafla-gen's
  code creates the generated fields of each table in each call, counts each
  table's string and encodes it into the table, and reads each through a reader
  of its own.

FlatBuffers writes a vector of strings, protobufjs a repeated string, and
msgpackr an array, as in the suite of strings. Each list is serialized,
deserialized into an array of its strings, and, where the library can find a
string without reading the others, read for its last string. Before timing,
every codec must read back every string.

`strings/lists/scaling.ts` compares `toArray()` with a loop of `get(i)` on a
`StringVector` built and checked before timing. The lists double from 2,048 to
16,384 strings. Lists of empty strings and lists with one byte every 512 strings
keep the payload within 32 bytes as the number of ends grows. Lists of `pairs`
have 16 characters per string, and alternate two strings of ASCII with two that
start outside it, so that every run has strings outside ASCII in a row. The
controls have 16 characters per string, with a character outside ASCII in none,
every tenth or every string. A separate `ASCII tail` group measures 1,000
strings of 16 bytes after two ASCII strings and two multibyte strings.

```sh
uptime
yarn bench:list-scaling --rounds 41 --no-heap
```

`yarn bench:list-layouts` times the layouts that a list of strings could have in
a table, each written and read by hand in `strings/lists/layouts.ts` with the
same code for the UTF-8, so that their times differ by the layout alone: the
format's **ends**, a count, the end of each string and the strings; the ends as
a **`Uint32Array`**, aligned and read through a typed array; a **length before
each string**, as a string field holds it; and a **table of one string each**, a
vector of tables. The ends are read all at once three ways: a string at a time,
by decoding the strings as **one run** and slicing it when it's ASCII, and by
doing so only **if the first string is ASCII**. These two compare what a layout
whose strings lie in one run allows; `getStrings()` reads runs as the lists
suite describes.

```sh
uptime
yarn bench:lists --no-heap --rounds 41
yarn bench:list-layouts --no-heap --rounds 41
```

### Results

Both suites ran on 2026-12-16, of `main` at f3f5dace: the lists suite with
`--rounds 61`, and the layouts suite with the command above, on an Apple M2 Pro
with 32 GB in macOS 27.0.1, with Node 26.15.0, which the tables give, and with
Node 27.0.0-alpha. Other processes kept the 1-minute load average at 2.3 to 2.8
on the 10 cores. Each table gives a group's fastest round when every call took
under 1 µs, and its median round otherwise, as benk reports, with each time's
ratio to the first column. The A/A copies were within 3% of their variants.

Encoded size, in bytes: a vector of strings takes 4 bytes for each string and 8
for the table's offset and the vector's count beside the strings' UTF-8, where a
vector of tables of one string each takes 12 for each string. 100 strings of 8
characters of ASCII take 1,208 bytes as a vector of strings, 2,008 as a vector
of tables, 2,024 in FlatBuffers, 1,000 in protobuf and 903 in MessagePack, and
100 of 256 characters of 3 bytes 77,208, 78,008, 78,024, 77,100 and 77,103.

Serialize:

| Strings                                                      | tafla [string] | tafla-gen [string] |    tafla [Name] | tafla-gen [Name] |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------------------------------------------ | -------------: | -----------------: | --------------: | ---------------: | --------------: | --------------: | --------------: |
| 10 × 8 chars of ASCII                                        |         454 ns |     439 ns (0.96×) |  799 ns (1.76×) |   639 ns (1.41×) | 1.17 µs (2.57×) |  362 ns (0.80×) |  317 ns (0.70×) |
| 10 × 16 chars of ASCII                                       |         654 ns |     631 ns (0.97×) |  984 ns (1.51×) |   824 ns (1.27×) | 1.21 µs (1.84×) |  610 ns (0.94×) |  467 ns (0.72×) |
| 10 × 256 chars of ASCII                                      |         956 ns |     928 ns (0.99×) | 1.33 µs (1.42×) |  1.18 µs (1.24×) | 4.39 µs (4.31×) | 1.40 µs (1.49×) |  483 ns (0.51×) |
| 10 × 16 chars, two of 2 bytes                                |         926 ns |     896 ns (0.97×) | 1.24 µs (1.34×) |  1.11 µs (1.20×) | 1.31 µs (1.40×) |  636 ns (0.69×) |  475 ns (0.51×) |
| 10 × 16 chars, every tenth string one of 2 bytes             |         684 ns |     668 ns (0.97×) |  992 ns (1.45×) |   848 ns (1.24×) | 1.25 µs (1.81×) |  629 ns (0.93×) |  468 ns (0.67×) |
| 10 × 16 chars, every string but the first one of 2 bytes     |         856 ns |     837 ns (0.98×) | 1.16 µs (1.37×) |  1.01 µs (1.18×) | 1.24 µs (1.44×) |  629 ns (0.74×) |  472 ns (0.55×) |
| 10 × 8 chars of 3 bytes                                      |        1.03 µs |    1.01 µs (0.98×) | 1.29 µs (1.24×) |  1.16 µs (1.13×) | 1.34 µs (1.28×) |  622 ns (0.60×) |  385 ns (0.38×) |
| 10 × 256 chars of 3 bytes                                    |        2.69 µs |    2.68 µs (1.00×) | 3.07 µs (1.14×) |  3.24 µs (1.13×) | 6.91 µs (2.47×) | 4.01 µs (1.43×) | 1.69 µs (0.64×) |
| 100 × 8 chars of ASCII                                       |        3.00 µs |    2.95 µs (0.99×) | 5.77 µs (1.92×) |  4.57 µs (1.53×) | 9.06 µs (2.99×) | 3.31 µs (1.10×) | 2.41 µs (0.80×) |
| 100 × 16 chars of ASCII                                      |        4.99 µs |    4.99 µs (1.00×) | 7.88 µs (1.58×) |  6.78 µs (1.36×) | 10.6 µs (2.13×) | 4.91 µs (0.98×) | 3.86 µs (0.77×) |
| 100 × 256 chars of ASCII                                     |        6.88 µs |    6.98 µs (1.01×) | 9.86 µs (1.45×) |  9.11 µs (1.36×) | 31.6 µs (4.78×) | 9.02 µs (1.32×) | 4.13 µs (0.61×) |
| 100 × 16 chars, two of 2 bytes                               |        7.76 µs |    7.78 µs (1.00×) | 10.6 µs (1.37×) |  9.68 µs (1.25×) | 11.1 µs (1.42×) | 5.24 µs (0.67×) | 4.07 µs (0.53×) |
| 100 × 16 chars, every tenth string one of 2 bytes            |        5.33 µs |    5.40 µs (1.00×) | 8.32 µs (1.56×) |  7.20 µs (1.34×) | 11.7 µs (2.21×) | 5.20 µs (0.96×) | 3.93 µs (0.73×) |
| 100 × 16 chars, every string but the first one of 2 bytes    |        7.31 µs |    7.27 µs (1.00×) | 10.2 µs (1.41×) |  8.98 µs (1.24×) | 11.4 µs (1.56×) | 4.97 µs (0.69×) | 4.03 µs (0.55×) |
| 100 × 8 chars of 3 bytes                                     |        9.06 µs |    9.13 µs (1.01×) | 11.1 µs (1.22×) |  10.5 µs (1.16×) | 11.9 µs (1.31×) | 4.35 µs (0.47×) | 3.25 µs (0.36×) |
| 100 × 256 chars of 3 bytes                                   |        24.5 µs |    24.7 µs (1.00×) | 28.4 µs (1.19×) |  30.4 µs (1.25×) | 57.7 µs (2.36×) | 29.3 µs (1.17×) | 16.3 µs (0.67×) |
| 10,000 × 8 chars of ASCII                                    |         305 µs |     275 µs (0.90×) |  539 µs (1.76×) |   428 µs (1.40×) |  857 µs (2.80×) |  291 µs (0.96×) |  230 µs (0.76×) |
| 10,000 × 16 chars of ASCII                                   |         491 µs |     480 µs (0.98×) |  749 µs (1.55×) |   634 µs (1.33×) |  998 µs (2.05×) |  452 µs (0.94×) |  376 µs (0.77×) |
| 10,000 × 256 chars of ASCII                                  |         580 µs |     589 µs (1.01×) |  902 µs (1.55×) |   985 µs (1.53×) | 2.55 ms (4.37×) |  825 µs (1.41×) |  421 µs (0.71×) |
| 10,000 × 16 chars, two of 2 bytes                            |         774 µs |     755 µs (0.98×) | 1.03 ms (1.34×) |   937 µs (1.22×) | 1.01 ms (1.31×) |  482 µs (0.62×) |  401 µs (0.52×) |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |         506 µs |     513 µs (1.01×) |  782 µs (1.54×) |   671 µs (1.33×) | 1.01 ms (2.01×) |  481 µs (0.95×) |  397 µs (0.78×) |
| 10,000 × 16 chars, every string but the first one of 2 bytes |         723 µs |     704 µs (0.98×) |  998 µs (1.41×) |   881 µs (1.22×) | 1000 µs (1.39×) |  473 µs (0.65×) |  397 µs (0.54×) |
| 10,000 × 8 chars of 3 bytes                                  |         863 µs |     863 µs (1.00×) | 1.04 ms (1.21×) |   977 µs (1.13×) | 1.11 ms (1.29×) |  367 µs (0.42×) |  319 µs (0.37×) |
| 10,000 × 256 chars of 3 bytes                                |        2.29 ms |    2.29 ms (1.01×) | 2.99 ms (1.31×) |  2.99 ms (1.29×) | 6.10 ms (2.57×) | 3.28 ms (1.43×) | 1.70 ms (0.74×) |

Deserialize:

| Strings                                                      | tafla [string] | tafla [string] each | tafla-gen [string] |    tafla [Name] | tafla-gen [Name] |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------------------------------------------ | -------------: | ------------------: | -----------------: | --------------: | ---------------: | --------------: | --------------: | --------------: |
| 10 × 8 chars of ASCII                                        |         260 ns |      329 ns (1.26×) |     273 ns (1.05×) |  351 ns (1.35×) |   360 ns (1.38×) |  921 ns (3.54×) |  238 ns (0.92×) |  231 ns (0.89×) |
| 10 × 16 chars of ASCII                                       |         274 ns |      486 ns (1.77×) |     287 ns (1.05×) |  513 ns (1.87×) |   536 ns (1.95×) |  932 ns (3.40×) |  367 ns (1.34×) |  654 ns (2.39×) |
| 10 × 256 chars of ASCII                                      |         464 ns |      938 ns (2.01×) |     472 ns (1.02×) |  958 ns (2.07×) |  1.03 µs (2.19×) | 1.02 µs (2.18×) | 1.02 µs (2.20×) |  964 ns (2.08×) |
| 10 × 16 chars, two of 2 bytes                                |         733 ns |      753 ns (1.03×) |     748 ns (1.02×) |  778 ns (1.07×) |   795 ns (1.09×) | 1.28 µs (1.76×) | 1.47 µs (2.01×) |  692 ns (0.95×) |
| 10 × 16 chars, every tenth string one of 2 bytes             |         561 ns |      502 ns (0.89×) |     563 ns (1.00×) |  534 ns (0.95×) |   555 ns (0.99×) |  932 ns (1.66×) |  467 ns (0.83×) |  651 ns (1.16×) |
| 10 × 16 chars, every string but the first one of 2 bytes     |         710 ns |      733 ns (1.04×) |     720 ns (1.02×) |  768 ns (1.08×) |   776 ns (1.10×) | 1.18 µs (1.66×) | 1.37 µs (1.94×) |  681 ns (0.96×) |
| 10 × 8 chars of 3 bytes                                      |         622 ns |      644 ns (1.05×) |     629 ns (1.01×) |  676 ns (1.09×) |   751 ns (1.20×) | 1.79 µs (2.88×) | 1.92 µs (3.11×) |  615 ns (0.99×) |
| 10 × 256 chars of 3 bytes                                    |        3.68 µs |     3.71 µs (1.02×) |    3.67 µs (1.00×) | 3.76 µs (1.03×) |  3.74 µs (1.02×) | 4.32 µs (1.18×) | 3.81 µs (1.04×) | 4.32 µs (1.18×) |
| 100 × 8 chars of ASCII                                       |        1.30 µs |     2.65 µs (2.05×) |    1.30 µs (1.00×) | 2.94 µs (2.28×) |  3.18 µs (2.45×) | 8.62 µs (6.62×) | 2.36 µs (1.82×) | 2.16 µs (1.66×) |
| 100 × 16 chars of ASCII                                      |        1.13 µs |     4.32 µs (3.81×) |    1.13 µs (1.00×) | 4.52 µs (4.01×) |  4.78 µs (4.25×) | 8.59 µs (7.64×) | 3.69 µs (3.25×) | 6.41 µs (5.71×) |
| 100 × 256 chars of ASCII                                     |        2.47 µs |     8.93 µs (3.66×) |    2.45 µs (0.99×) | 8.81 µs (3.63×) |  9.15 µs (3.78×) | 9.63 µs (3.93×) | 9.63 µs (3.95×) | 9.37 µs (3.82×) |
| 100 × 16 chars, two of 2 bytes                               |        6.61 µs |     6.91 µs (1.05×) |    6.66 µs (1.01×) | 7.17 µs (1.09×) |  7.33 µs (1.10×) | 12.1 µs (1.82×) | 14.2 µs (2.14×) | 6.62 µs (1.00×) |
| 100 × 16 chars, every tenth string one of 2 bytes            |        3.63 µs |     4.75 µs (1.31×) |    3.62 µs (1.01×) | 4.98 µs (1.38×) |  5.23 µs (1.44×) | 9.03 µs (2.51×) | 4.86 µs (1.34×) | 6.62 µs (1.82×) |
| 100 × 16 chars, every string but the first one of 2 bytes    |        6.73 µs |     7.04 µs (1.05×) |    6.71 µs (1.00×) | 7.26 µs (1.08×) |  7.41 µs (1.10×) | 11.2 µs (1.68×) | 14.4 µs (2.14×) | 6.57 µs (0.97×) |
| 100 × 8 chars of 3 bytes                                     |        5.63 µs |     5.84 µs (1.03×) |    5.58 µs (1.00×) | 6.09 µs (1.09×) |  6.31 µs (1.13×) | 16.8 µs (2.99×) | 18.9 µs (3.36×) | 5.89 µs (1.04×) |
| 100 × 256 chars of 3 bytes                                   |        35.6 µs |     36.0 µs (1.01×) |    35.7 µs (1.00×) | 36.4 µs (1.02×) |  36.5 µs (1.03×) | 42.5 µs (1.19×) | 37.2 µs (1.04×) | 42.0 µs (1.18×) |
| 10,000 × 8 chars of ASCII                                    |         114 µs |      254 µs (2.24×) |     114 µs (1.00×) |  280 µs (2.45×) |   302 µs (2.65×) |  846 µs (7.46×) |  230 µs (2.01×) |  206 µs (1.81×) |
| 10,000 × 16 chars of ASCII                                   |        96.6 µs |      417 µs (4.38×) |    97.8 µs (1.01×) |  447 µs (4.66×) |   468 µs (4.90×) |  852 µs (8.91×) |  362 µs (3.77×) |  642 µs (6.71×) |
| 10,000 × 256 chars of ASCII                                  |         252 µs |      858 µs (3.44×) |     248 µs (1.01×) |  884 µs (3.64×) |   918 µs (3.76×) |  950 µs (3.90×) |  954 µs (3.94×) |  942 µs (3.74×) |
| 10,000 × 16 chars, two of 2 bytes                            |         654 µs |      667 µs (1.03×) |     660 µs (1.01×) |  707 µs (1.08×) |   718 µs (1.10×) | 1.19 ms (1.82×) | 1.40 ms (2.15×) |  662 µs (1.02×) |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |         337 µs |      456 µs (1.36×) |     343 µs (1.01×) |  484 µs (1.45×) |   511 µs (1.52×) |  895 µs (2.67×) |  481 µs (1.43×) |  649 µs (1.94×) |
| 10,000 × 16 chars, every string but the first one of 2 bytes |         669 µs |      681 µs (1.02×) |     663 µs (1.00×) |  707 µs (1.06×) |   724 µs (1.09×) | 1.11 ms (1.67×) | 1.43 ms (2.14×) |  647 µs (0.97×) |
| 10,000 × 8 chars of 3 bytes                                  |         542 µs |      563 µs (1.04×) |     547 µs (1.00×) |  594 µs (1.09×) |   618 µs (1.14×) | 1.66 ms (3.06×) | 1.88 ms (3.47×) |  576 µs (1.06×) |
| 10,000 × 256 chars of 3 bytes                                |        3.62 ms |     3.66 ms (1.01×) |    3.64 ms (1.00×) | 3.68 ms (1.01×) |  3.71 ms (1.02×) | 4.30 ms (1.19×) | 3.76 ms (1.04×) | 4.27 ms (1.18×) |

Read the last string, without reading the others:

| Strings                                                      | tafla [string] | tafla-gen [string] |    tafla [Name] | tafla-gen [Name] |    flatbuffers |
| ------------------------------------------------------------ | -------------: | -----------------: | --------------: | ---------------: | -------------: |
| 10 × 8 chars of ASCII                                        |        78.3 ns |    80.4 ns (1.03×) | 81.5 ns (1.04×) |  85.2 ns (1.09×) | 146 ns (1.87×) |
| 10 × 16 chars of ASCII                                       |        94.5 ns |    98.0 ns (1.04×) | 98.0 ns (1.04×) |   100 ns (1.06×) | 145 ns (1.53×) |
| 10 × 256 chars of ASCII                                      |         139 ns |     139 ns (1.00×) |  140 ns (1.01×) |   143 ns (1.03×) | 151 ns (1.09×) |
| 10 × 16 chars, two of 2 bytes                                |         117 ns |     119 ns (1.02×) |  120 ns (1.02×) |   122 ns (1.04×) | 177 ns (1.52×) |
| 10 × 16 chars, every tenth string one of 2 bytes             |         120 ns |     121 ns (1.01×) |  125 ns (1.04×) |   123 ns (1.03×) | 170 ns (1.42×) |
| 10 × 16 chars, every string but the first one of 2 bytes     |         120 ns |     120 ns (1.00×) |  123 ns (1.02×) |   124 ns (1.03×) | 169 ns (1.40×) |
| 10 × 8 chars of 3 bytes                                      |         109 ns |     111 ns (1.01×) |  114 ns (1.04×) |   113 ns (1.03×) | 223 ns (2.04×) |
| 10 × 256 chars of 3 bytes                                    |         411 ns |     406 ns (0.99×) |  411 ns (1.00×) |   407 ns (0.99×) | 469 ns (1.14×) |
| 100 × 8 chars of ASCII                                       |        79.5 ns |    79.8 ns (1.00×) | 83.3 ns (1.05×) |  83.1 ns (1.04×) | 147 ns (1.84×) |
| 100 × 16 chars of ASCII                                      |        96.0 ns |    96.9 ns (1.01×) |  102 ns (1.06×) |  98.1 ns (1.02×) | 143 ns (1.49×) |
| 100 × 256 chars of ASCII                                     |         139 ns |     140 ns (1.01×) |  137 ns (0.99×) |   142 ns (1.03×) | 150 ns (1.08×) |
| 100 × 16 chars, two of 2 bytes                               |         120 ns |     120 ns (1.00×) |  125 ns (1.03×) |   123 ns (1.02×) | 177 ns (1.47×) |
| 100 × 16 chars, every tenth string one of 2 bytes            |         119 ns |     123 ns (1.03×) |  128 ns (1.07×) |   124 ns (1.04×) | 173 ns (1.45×) |
| 100 × 16 chars, every string but the first one of 2 bytes    |         119 ns |     119 ns (1.00×) |  126 ns (1.06×) |   124 ns (1.04×) | 166 ns (1.39×) |
| 100 × 8 chars of 3 bytes                                     |         109 ns |     111 ns (1.01×) |  115 ns (1.05×) |   114 ns (1.04×) | 222 ns (2.03×) |
| 100 × 256 chars of 3 bytes                                   |         404 ns |     403 ns (1.00×) |  413 ns (1.02×) |   406 ns (1.00×) | 471 ns (1.16×) |
| 10,000 × 8 chars of ASCII                                    |        79.2 ns |    80.5 ns (1.02×) | 86.8 ns (1.10×) |  83.5 ns (1.05×) | 143 ns (1.81×) |
| 10,000 × 16 chars of ASCII                                   |        95.1 ns |    96.8 ns (1.02×) |  101 ns (1.07×) |  99.3 ns (1.04×) | 141 ns (1.48×) |
| 10,000 × 256 chars of ASCII                                  |         139 ns |     140 ns (1.01×) |  139 ns (1.00×) |   143 ns (1.03×) | 150 ns (1.08×) |
| 10,000 × 16 chars, two of 2 bytes                            |         121 ns |     121 ns (1.00×) |  123 ns (1.02×) |   124 ns (1.03×) | 177 ns (1.46×) |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |         119 ns |     123 ns (1.03×) |  127 ns (1.06×) |   124 ns (1.04×) | 168 ns (1.41×) |
| 10,000 × 16 chars, every string but the first one of 2 bytes |         122 ns |     123 ns (1.01×) |  127 ns (1.04×) |   125 ns (1.02×) | 170 ns (1.39×) |
| 10,000 × 8 chars of 3 bytes                                  |         109 ns |     109 ns (1.00×) |  115 ns (1.05×) |   113 ns (1.04×) | 223 ns (2.04×) |
| 10,000 × 256 chars of 3 bytes                                |         401 ns |     403 ns (1.01×) |  402 ns (1.00×) |   405 ns (1.01×) | 469 ns (1.17×) |

- A vector of strings is written in 0.59–0.89 times the time of tafla-gen's
  vector of tables of one string each, which creates and writes a table for each
  string, and in 0.52–0.88 times the time of `TableBuilder`'s. tafla-gen's code
  writes it in 0.90–1.02 times `TableBuilder`'s time. protobufjs writes the
  lists in 0.43–1.49 times the time of the vector of strings, and msgpackr,
  which reuses its buffer, in 0.36–0.80 times.
- Lists of ASCII are read in 0.22–0.74 times the time of the vector of tables,
  and in 0.23–0.79 times the time of reading each string, since their strings
  are decoded in runs. Read a string at a time, a vector of strings takes
  0.90–1.01 times the time of the vector of tables.
- Lists outside ASCII are read in 0.91–0.98 times the time of the vector of
  tables, and in 0.96–0.99 times that of reading each string.
- Lists of ASCII with a character of 2 bytes in every tenth string are read in
  0.70–0.73 times the time of the vector of tables from 100 strings, and in
  0.74–0.76 times that of reading each string, since their strings of ASCII are
  sliced from the runs too. Of 10 strings, they take 1.05 and 1.12 times as
  long. Lists whose first string alone is ASCII take 0.92–0.95 and 0.96–0.98
  times as long.
- msgpackr reads lists outside ASCII in 0.94–1.18 times the time of the vector
  of strings, and protobufjs in 1.04–3.47 times. For lists of ASCII, msgpackr
  takes 0.89–6.65 times as long, and protobufjs 0.92–3.90 times.
- A string is found from its ends in either vector, in 78–411 ns, most of which
  is the reader's construction and the string's decoding: the vector of tables
  takes 0.99–1.10 times as long, and FlatBuffers 1.08–2.05 times.
- With Node 27, a vector of strings of ASCII was read in 0.22–0.90 times the
  time of the vector of tables, and one with a character of 2 bytes in every
  tenth string, from 100 strings, in 0.51–0.57 times, and of 10 strings in 0.90
  times.
- Against the figures of 2026-12-11, of `main` at e7e36534 with Node 26.13.0,
  the lists of 256 characters are written in 0.49 to 0.83 times the time, with
  `Buffer`'s methods. With Node 26, the lists of 8 characters of 3 bytes are
  written in 1.34 to 1.76 times the time, lists of 256 characters of 3 bytes are
  read in 1.18 to 1.21 times, as every library's are, and lists with a character
  of 2 bytes in every tenth string in 1.06 to 1.14 times. Timed in processes of
  their own, e7e36534 and f3f5dace took as long as each other on these rows,
  within 2%, under each Node, and Node 26.15.0 took 1.38 to 1.76, 1.21 to 1.22
  and 1.15 times Node 26.13.0's time for them. With Node 27, the lists of 8
  characters of 3 bytes are written in 0.70 times Node 26's time.

Layouts, read every string, with the ends' time and each layout's ratio to it:

| Strings                                                      |    ends | ends, run decoded once | ends, run if first is ASCII | ends as a Uint32Array | length before each string | table of one string each |
| ------------------------------------------------------------ | ------: | ---------------------: | --------------------------: | --------------------: | ------------------------: | -----------------------: |
| 10 × 8 chars of ASCII                                        |  280 ns |                  0.65× |                       0.89× |                 1.06× |                     0.99× |                    1.03× |
| 10 × 16 chars of ASCII                                       |  406 ns |                  0.40× |                       0.60× |                 1.04× |                     0.99× |                    1.04× |
| 10 × 256 chars of ASCII                                      |  884 ns |                  0.28× |                       0.43× |                 1.01× |                     1.00× |                    0.99× |
| 10 × 16 chars, two of 2 bytes                                | 1.37 µs |                  1.27× |                       1.13× |                 1.02× |                     1.00× |                    1.00× |
| 10 × 16 chars, every tenth string one of 2 bytes             |  489 ns |                  1.57× |                       1.74× |                 1.04× |                     1.00× |                    1.04× |
| 10 × 16 chars, every string but the first one of 2 bytes     | 1.29 µs |                  1.27× |                       1.34× |                 1.02× |                     1.00× |                    1.01× |
| 10 × 8 chars of 3 bytes                                      | 1.77 µs |                  1.15× |                       1.12× |                 1.01× |                     1.02× |                    1.00× |
| 10 × 256 chars of 3 bytes                                    | 3.64 µs |                  1.73× |                       1.12× |                 1.00× |                     0.99× |                    1.00× |
| 100 × 8 chars of ASCII                                       | 2.43 µs |                  0.33× |                       0.36× |                 1.01× |                     1.00× |                    1.06× |
| 100 × 16 chars of ASCII                                      | 3.76 µs |                  0.16× |                       0.18× |                 1.01× |                     1.00× |                    1.05× |
| 100 × 256 chars of ASCII                                     | 8.65 µs |                  0.18× |                       0.19× |                 1.00× |                     1.00× |                    1.00× |
| 100 × 16 chars, two of 2 bytes                               | 13.3 µs |                  1.15× |                       1.02× |                 1.00× |                     0.99× |                    1.01× |
| 100 × 16 chars, every tenth string one of 2 bytes            | 4.83 µs |                  1.24× |                       1.26× |                 1.00× |                     1.00× |                    1.03× |
| 100 × 16 chars, every string but the first one of 2 bytes    | 13.3 µs |                  1.14× |                       1.14× |                 1.00× |                     1.00× |                    1.01× |
| 100 × 8 chars of 3 bytes                                     | 17.1 µs |                  1.06× |                       1.01× |                 1.01× |                     1.01× |                    1.00× |
| 100 × 256 chars of 3 bytes                                   | 36.1 µs |                  1.69× |                       1.01× |                 1.01× |                     1.00× |                    1.00× |
| 10,000 × 8 chars of ASCII                                    |  237 µs |                  0.29× |                       0.29× |                 1.00× |                     1.00× |                    1.06× |
| 10,000 × 16 chars of ASCII                                   |  371 µs |                  0.14× |                       0.14× |                 1.00× |                     1.00× |                    1.04× |
| 10,000 × 256 chars of ASCII                                  |  889 µs |                  0.14× |                       0.14× |                 0.98× |                     0.98× |                    0.99× |
| 10,000 × 16 chars, two of 2 bytes                            | 1.31 ms |                  1.15× |                       1.01× |                 1.01× |                     1.01× |                    0.99× |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |  476 µs |                  1.21× |                       1.20× |                 1.00× |                     1.01× |                    1.03× |
| 10,000 × 16 chars, every string but the first one of 2 bytes | 1.34 ms |                  1.14× |                       1.13× |                 0.99× |                     1.00× |                    1.01× |
| 10,000 × 8 chars of 3 bytes                                  | 1.71 ms |                  1.06× |                       1.00× |                 1.00× |                     1.02× |                    1.01× |
| 10,000 × 256 chars of 3 bytes                                | 3.65 ms |                  1.67× |                       1.02× |                 0.99× |                     1.00× |                    1.00× |

Layouts, read the last string:

| Strings                                                      |    ends | ends as a Uint32Array | length before each string | table of one string each |
| ------------------------------------------------------------ | ------: | --------------------: | ------------------------: | -----------------------: |
| 10 × 8 chars of ASCII                                        | 64.2 ns |                 1.32× |                     1.16× |                    1.04× |
| 10 × 16 chars of ASCII                                       | 79.3 ns |                 1.24× |                     1.11× |                    1.01× |
| 10 × 256 chars of ASCII                                      |  124 ns |                 1.17× |                     1.06× |                    1.00× |
| 10 × 16 chars, two of 2 bytes                                |  166 ns |                 1.11× |                     1.06× |                    1.01× |
| 10 × 16 chars, every tenth string one of 2 bytes             |  161 ns |                 1.13× |                     1.05× |                    1.01× |
| 10 × 16 chars, every string but the first one of 2 bytes     |  161 ns |                 1.13× |                     1.09× |                    1.01× |
| 10 × 8 chars of 3 bytes                                      |  206 ns |                 1.10× |                     1.03× |                    1.01× |
| 10 × 256 chars of 3 bytes                                    |  388 ns |                 1.06× |                     1.03× |                    1.01× |
| 100 × 8 chars of ASCII                                       | 64.4 ns |                 1.35× |                     3.71× |                    1.02× |
| 100 × 16 chars of ASCII                                      | 77.9 ns |                 1.26× |                     3.21× |                    1.01× |
| 100 × 256 chars of ASCII                                     |  126 ns |                 1.15× |                     2.32× |                    1.00× |
| 100 × 16 chars, two of 2 bytes                               |  165 ns |                 1.13× |                     2.01× |                    1.01× |
| 100 × 16 chars, every tenth string one of 2 bytes            |  162 ns |                 1.12× |                     2.07× |                    1.01× |
| 100 × 16 chars, every string but the first one of 2 bytes    |  159 ns |                 1.13× |                     2.09× |                    1.02× |
| 100 × 8 chars of 3 bytes                                     |  206 ns |                 1.10× |                     1.83× |                    1.00× |
| 100 × 256 chars of 3 bytes                                   |  387 ns |                 1.06× |                     1.43× |                    1.00× |
| 10,000 × 8 chars of ASCII                                    | 66.6 ns |                 1.33× |                      160× |                    1.02× |
| 10,000 × 16 chars of ASCII                                   | 80.5 ns |                 1.27× |                      147× |                    1.02× |
| 10,000 × 256 chars of ASCII                                  |  130 ns |                 1.20× |                      291× |                    1.02× |
| 10,000 × 16 chars, two of 2 bytes                            |  173 ns |                 1.12× |                     78.1× |                    1.00× |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |  167 ns |                 1.14× |                      118× |                    1.01× |
| 10,000 × 16 chars, every string but the first one of 2 bytes |  170 ns |                 1.13× |                     68.3× |                    1.01× |
| 10,000 × 8 chars of 3 bytes                                  |  215 ns |                 1.10× |                     83.2× |                    1.00× |
| 10,000 × 256 chars of 3 bytes                                |  402 ns |                 1.06× |                      164× |                    1.01× |

- Every layout is written within 3% of the ends' time, but for the ends as a
  `Uint32Array`, at 0.91–1.01 times, which writes them through the typed array.
- A length before each string reads every string as fast as the ends, but finds
  the last only by reading the lengths before it: 1.03–1.16 times as long for 10
  strings, and 68–291 times for 10,000.
- The ends as a `Uint32Array` take 1.06–1.35 times as long to find a string,
  which is the typed array's construction, and pad the ends to 4 bytes.
- Decoding the strings as one run reads lists of ASCII in 0.14–0.65 times the
  time, and only the ends lay the strings out as one run. Decoding a run outside
  ASCII, and then each string, takes 1.06–1.73 times as long, and doing so after
  a first string of ASCII 1.00–1.14 times from 100 strings, and 1.12–1.34
  for 10. Lists with a string outside ASCII in every tenth take 1.20–1.74 times
  as long either way, which is why `getStrings()` slices the strings of ASCII
  from a run that isn't all ASCII, and starts a run after two strings of ASCII
  in a row.

### Limitations

- The layouts are written by hand, rather than with the runtime, so that they
  share their code for the UTF-8: their times compare the layouts, not the
  runtime's code. Their table of one string each reads its strings without a
  reader of each table, which tafla-gen's code creates.
- A string of more than 12 characters sliced from a decoded run keeps the run
  alive while it's held, as V8 slices strings. Runs of at most 16 KiB bound it:
  in Node 26, one string kept from 10,000 strings of 16 and 256 characters of
  ASCII kept 28 and 23 KiB alive, against 1.5 KiB for a string read on its own,
  and 157 KiB and 2.5 MB for one run of every string. The heap bytes aren't
  counted here.
- msgpackr packs into a buffer that its `Packr` reuses, as in the suite of
  strings.

## Nested builders

`yarn bench:builders` times `TableBuilder` writing tables of nested tables, in
the shapes that every language's suite of nested builders writes, with the same
values. Each shape is written in two ways, which write the same bytes:

- **builders**: a `TableBuilder` for each nested table, nested in the next with
  `setTable()` or `setVector()`.
- **in place**: each nested table recorded among its parent's fields with
  `setTableInPlace()` or `setVectorInPlace()`, by a `fill` that records the
  tables in it in the same way.

The shapes, in `builders/shapes.ts`:

- **chain of 10, 200 and 400 tables**: a table of a string of 100 bytes of
  ASCII, then that many tables, each of the same string and the table before it.
  The last of them is the root.
- **deep tree (depth 12, fanout 2)** and **wide tree (depth 4, fanout 10)**:
  each node above the leaves holds a `uint32`, its level, and a vector of
  `fanout` nodes of the level below, and each leaf a `uint32`, 1, a `float64`,
  2.0, and a string of 20 bytes. The root is the node of level `depth`, above
  4,096 and 10,000 leaves.
- **vector of 100,000 tables of a uint32**: a root of one field, a vector of
  tables of one `uint32` each, the item's index.
- **vector of 5,000 tables of a string**: a root of one field, a vector of
  tables each of a `uint32`, 1, and a string of 300 bytes.
- **padded nesting of depth 1, 10, 100 and 400**: a root of one field, the table
  of level `depth`. Each level's table holds a `uint8`, 1, and the table of the
  level below, and level 0's the innermost table, of a `float64` array of four
  1.5s and 500 `uint8` arrays of 200 bytes of 7. The `float64` array makes every
  table around it need 8-byte alignment, so each of them is padded.

The shapes of `builders/table-shapes.ts` are the ones that later changes to
`TableBuilder` must hold, where a builder that wrote each field when it was set
was slower than one that records them. Each nests one table, or a vector of
tables, in a root of one field, but for the padded document, and is written in
the same two ways:

- **table of 1,000 uint8 arrays of 63 B** and **of 255 B**: arrays of bytes of
  9, at the sizes where a builder could switch between copying a value and
  keeping it.
- **table of 100 int16 arrays of 1,000**: each element its index − 500.
- **table of 100 float64 arrays of 1,000**: a `uint8`, 1, then the arrays, each
  element its index + 0.5, so that the first is padded.
- **table of 2,000 strings of 63, 64, 255 and 256 B**: strings of ASCII.
- **padded document of 1,000 rows**: a root of a `uint8` array of one byte and a
  document of a `uint32`, its count of rows, an `int32` column and a `float64`
  column, which the array before it leaves unaligned, so it's padded.
- **table of 16, 100 and 20,000 strings of 8 B**: many short strings.
- **vector of 5,000 tables of 32 B**: each item a `uint32`, its index, and a
  string of 16 bytes.
- **vector of 1,000 tables of 512 B**: each item a `uint32`, its index, and a
  `float32` array of 124 elements.
- **table of 20,000 uint32s**: each its index.
- **rejected vector of 2,000 tables of 1,000 B**: a root of `uint16` offsets,
  whose vector's items, each a `uint8` array of 996 bytes, make it about 2 MB,
  far too long. Each way checks that the builder rejects it, for the root's
  field at 2,004,004 bytes.

Three are TypeScript's own, for what V8 makes of the builder's state:

- **vector of 8 records, interleaved**: the builders set each field of all 8
  records, alive at once, before the next field. Each record is a `uint8`, a
  `uint16`, a `uint32`, an `int32`, a `float64` and a string of 16 bytes.
- **record after an abandoned builder**: before each way writes the record, a
  builder of another is dropped with half its fields set.
- **table of 100 int32s held as doubles**: values that are integers, from an
  array whose elements V8 holds as doubles.

TypeScript's builders don't tell a borrowed nested builder from a moved one,
which Rust's and C++'s suites time apart. Before timing, the suite checks that
each shape's two ways write the same bytes, of the length that every language's
suite writes, and reads the table back: the chain's strings and depth, the
values and count of a tree's leaves, a vector's count and items, and the padded
nesting's depth, the alignment of its `float64` array and the innermost table's
arrays, and the values and alignment of the other shapes' fields. It checks only
the shapes that `--filter` selects, so that the others' callbacks don't reach
the builder before the selected ones are timed. It prints each table's size
after the groups.

The vector of 100,000 tables is the long shape, which the suite times only when
`--long` asks for it.

benk times the groups as it times the comparison, and adds an A/A copy of
**builders** to each. The suite takes the comparison's options, which
[Running](#running) lists, and `--long`.

```sh
uptime
yarn bench:builders --rounds 41
yarn bench:builders --long --rounds 41
```

### Results

One run of each command on 2026-12-16, of `main` at f3f5dace, on an Apple M2 Pro
with 32 GB in macOS 27.0.1, with Node 26.15.0 and with Node 27.0.0-alpha. Other
processes kept the 1-minute load average at 2.4 to 2.6 on the 10 cores. The
table gives each group's median round, as benk reports, with the ratio of **in
place** to **builders**. The A/A copies of **builders** were within 0.98 to 1.02
times their variants with Node 26, but for the `float64` arrays and the rejected
vector, at 0.92 and 1.07 times, and within 0.99 to 1.04 times with Node 27, but
for the rejected vector, at 1.12 times. The vector of 100,000 tables is from the
run with `--long`, and the other shapes from the run without it.

| Shape                                      | builders, Node 26 | in place, Node 26 | builders, Node 27 | in place, Node 27 |
| ------------------------------------------ | ----------------: | ----------------: | ----------------: | ----------------: |
| chain of 10 tables                         |           1.31 µs |   1.65 µs (1.24×) |           1.33 µs |   1.61 µs (1.21×) |
| chain of 200 tables                        |           23.7 µs |   27.5 µs (1.21×) |           22.8 µs |   26.7 µs (1.15×) |
| chain of 400 tables                        |           46.3 µs |   55.2 µs (1.20×) |           44.9 µs |   52.4 µs (1.16×) |
| deep tree (depth 12, fanout 2)             |            814 µs |    891 µs (1.11×) |            808 µs |    758 µs (0.94×) |
| wide tree (depth 4, fanout 10)             |           1.24 ms |   1.24 ms (0.99×) |           1.32 ms |   1.15 ms (0.86×) |
| vector of 5,000 tables of a string         |            790 µs |    762 µs (0.96×) |            945 µs |    886 µs (0.95×) |
| padded nesting of depth 1                  |           28.6 µs |   29.4 µs (1.03×) |           27.1 µs |   27.0 µs (1.01×) |
| padded nesting of depth 10                 |           28.9 µs |   31.7 µs (1.09×) |           27.7 µs |   28.0 µs (1.02×) |
| padded nesting of depth 100                |           34.5 µs |   38.4 µs (1.12×) |           33.4 µs |   36.3 µs (1.08×) |
| padded nesting of depth 400                |           54.3 µs |   63.7 µs (1.19×) |           53.2 µs |   61.4 µs (1.14×) |
| table of 1,000 uint8 arrays of 63 B        |           54.4 µs |   56.0 µs (1.03×) |           50.6 µs |   51.0 µs (1.01×) |
| table of 1,000 uint8 arrays of 255 B       |           57.7 µs |   59.9 µs (1.03×) |           53.4 µs |   53.4 µs (1.00×) |
| table of 100 int16 arrays of 1,000         |           12.2 µs |   12.8 µs (1.02×) |           11.0 µs |   11.3 µs (1.03×) |
| table of 100 float64 arrays of 1,000       |           36.4 µs |   33.0 µs (0.97×) |           33.0 µs |   33.8 µs (1.02×) |
| table of 2,000 strings of 63 B             |            206 µs |    211 µs (1.01×) |            220 µs |    221 µs (1.00×) |
| table of 2,000 strings of 64 B             |            178 µs |    180 µs (1.01×) |            201 µs |    201 µs (1.01×) |
| table of 2,000 strings of 255 B            |            234 µs |    235 µs (1.00×) |            241 µs |    242 µs (1.01×) |
| table of 2,000 strings of 256 B            |            217 µs |    216 µs (1.01×) |            222 µs |    224 µs (1.00×) |
| padded document of 1,000 rows              |           1.43 µs |   1.53 µs (1.07×) |           1.84 µs |   1.87 µs (1.03×) |
| table of 16 strings of 8 B                 |            863 ns |    915 ns (1.06×) |            822 ns |    865 ns (1.06×) |
| table of 100 strings of 8 B                |           4.35 µs |   4.54 µs (1.04×) |           4.24 µs |   4.19 µs (1.00×) |
| table of 20,000 strings of 8 B             |            867 µs |    868 µs (1.00×) |            791 µs |    793 µs (1.01×) |
| vector of 5,000 tables of 32 B             |            625 µs |    535 µs (0.85×) |            581 µs |    497 µs (0.86×) |
| vector of 1,000 tables of 512 B            |            107 µs |   90.0 µs (0.84×) |            107 µs |   86.9 µs (0.82×) |
| table of 20,000 uint32s                    |            292 µs |    274 µs (1.01×) |            238 µs |    241 µs (1.01×) |
| rejected vector of 2,000 tables of 1,000 B |           33.4 µs |   28.1 µs (0.86×) |           30.0 µs |   21.4 µs (0.71×) |
| vector of 8 records, interleaved           |           1.80 µs |   1.79 µs (1.00×) |           1.73 µs |   1.66 µs (0.95×) |
| record after an abandoned builder          |            390 ns |    429 ns (1.09×) |            405 ns |    418 ns (1.03×) |
| table of 100 int32s held as doubles        |           1.59 µs |   1.75 µs (1.11×) |           1.58 µs |   1.63 µs (1.03×) |
| vector of 100,000 tables of a uint32       |           5.68 ms |   2.73 ms (0.47×) |           5.05 ms |   2.41 ms (0.46×) |

- Recording the items of a vector in place takes 0.82 to 0.86 times the time of
  a builder for each, for vectors of 1,000 and 5,000 tables of 32 and 512 B, and
  0.47 times for 100,000 tables of a `uint32`, 0.46 times with Node 27. The
  vector of 5,000 tables of a string and the trees take 0.96 to 1.11 times as
  long with Node 26, and 0.86 to 0.95 times with Node 27.
- A chain of tables nested one in the next takes 1.15 to 1.24 times as long in
  place, and the padded nesting of depth 100 and 400 1.08 to 1.19 times.
- Tables of arrays, and of strings of 63 bytes or more, in a root of one field
  take as long either way, within 3%.
- Against the figures of 2026-12-11, of `main` at e7e36534 with Node 26.13.0,
  the chains, whose tables each hold a string of 100 bytes, are written in 0.62
  to 0.76 times the time, and the tables of 2,000 strings of 63 to 256 bytes in
  0.75 to 0.86 times, since `TableBuilder` writes longer strings with `Buffer`'s
  methods in Node. With Node 26, the table of 20,000 `uint32`s took 1.15 to 1.22
  times as long, and the tables of strings of 8 bytes 1.06 to 1.12 times. Timed
  in processes of their own, e7e36534 and f3f5dace wrote the `uint32`s, the
  padded document, the trees and the vector of 100,000 tables as fast as each
  other, within 3%, under each Node, and Node 26.15.0 took 1.15 times Node
  26.13.0's time for the `uint32`s. The padded document of 1,000 rows took 1.84
  to 1.87 µs in Node 27's process, where processes of either commit took 1.12 to
  1.31 µs or 1.6 to 1.9 µs, so its row in Node 27 compares with nothing.

## Optional fields and versions

`yarn bench:presence` times what optional fields and fields that a later version
appends cost the code that tafla-gen generates, from `presence/presence.tafla`
into `presence/generated/tafla/`. Each call reads or writes 64 tables of its own
values:

- **required fields**: `x`, `id` and `y` of tables that have only them and a
  string (`Plain`), that also have two optional fields, present or absent
  (`Optional`), and of messages that read one version (`Exact`) or two
  (`Ranged`), from tables of either version.
- **z of root tables**: a required `z`, an optional one, present and absent, and
  one that version 2 appended, read from tables of either version. Each `z` that
  may be missing reads as its default, 1.5, which V8 can't hold as a small
  integer. Two more variants read the optional `z` as a getter whose default was
  `NaN` would, once V8 inlines it.
- **z of nested tables**: a required `z` of a nested table, and one that its
  second revision appended, read from tables of either revision.
- **construct**: the constructor of a message without a version, of one that
  checks its own version, and of one that checks a range of versions.
- **write**: the messages above, and `Full`, which has `Optional`'s fields, all
  required.

```sh
uptime
yarn bench:presence --rounds 41 --no-heap
```

On 2026-12-16, of `main` at f3f5dace, on an Apple M2 Pro in Node 26.15.0, in two
processes, at a load of 2.2 to 2.5, with Node 27.0.0-alpha's two processes in
parentheses. A third process of each, without `--no-heap`, counted the bytes:

- Reads of required fields took as long in every kind of table, 0.97 to 1.00
  times `Plain`'s, with an A/A of 0.98 (0.98 to 1.02, with an A/A of 0.99 to
  1.01): their getters are the same code. Node 27 read the 64 tables in 190 to
  197 ns, against 414 to 428 ns.
- A present optional `z`, and a `z` that version 2 appended, took 1.06 to 1.08
  times a required `z` (1.05 to 1.14), for the comparison with 0 or the version,
  and allocated nothing. With the `NaN` default, which JavaScript loads as a
  global, it took 1.41 to 1.44 times (1.59 to 1.62), and allocated a heap number
  of 12 bytes for each `z`: V8 boxes a double that merges with another type, as
  it did for the first prototype's getter, which returned `number | undefined`.
  So a scalar that may be missing reads as a literal default. An absent `z` took
  0.79 to 0.81 times (0.95 to 0.97), and one missing from version 1, found from
  the version alone, 0.45 to 0.46 times (0.59 to 0.60).
- A `z` that the nested table's second revision appended took 1.23 to 1.24 times
  (1.25 to 1.28), for the read of the first field's offset, and allocated no
  more than the required `z`, and one missing from the first revision 0.91 to
  0.92 times (0.95 to 0.96).
- Constructing a message that checks a range of versions took as long as one
  that checks its own, 1.03 to 1.04 times the time of one without a version
  against 1.03 times (1.02 against 1.00).
- Writing `Optional` with both optional fields present took as long as writing
  `Full`, whose fields are required, 2.44 to 2.50 times against 2.42 to 2.48
  times `Plain` (2.60 to 2.65 against 2.58 to 2.73), and with both absent 1.08
  to 1.09 times `Plain` (1.07 to 1.08), for their offsets and checks. `Ranged`
  wrote as fast as `Exact`, 1.08 to 1.10 times against 1.08 to 1.12 times (1.07
  to 1.09 against 1.05 to 1.06).

## Reporting

`yarn bench:report` prints the Markdown tables of a suite of another language,
whose harness times its variants as benk does: interleaved, in an order that
rotates, with an A/A copy of each group's first variant. The harness writes
every round as JSON. The reporter uses benk to compare the recorded rounds. Run
`yarn install --immutable` from `typescript/` first.

```sh
uptime
yarn bench:report -- <command> [arguments...]
yarn bench:report [--processes n] [--out dir] -- <command> [arguments...]
yarn bench:report [--lead median|fastest] <run.json>...
```

The first two run the command in 5 processes, or `--processes`, one after
another, each with `--json <path>` added to its arguments. The command's own
output goes to stderr, and the tables to stdout. Use a new directory or one
without JSON files for `--out`, so replaying `*.json` covers only this run.
Without `--out`, the reporter prints the path of a temporary directory that
keeps the runs. The last command reports runs that were written before. Give it
one file per process. It rejects the same file twice, even through different
paths or links.

A process has one placement of the code and the heap, which all of its rounds
share, so its rounds, and its A/A copy, can't show how a ratio varies between
processes. On 2026-12-13, Go's and C#'s comparisons ran in four processes each:
within a process, the A/A copy's median round was within about 1% of its
variant's. Between processes, a ratio moved by a median of 2.8% in Go and 1.6%
in C#, by more than 5% for 29 of 99 ratios in Go and 14 of 121 in C#, and by up
to 19% and 73%. So the reporter runs several processes, and gives each ratio's
range over them, as benk's `--processes` does.

Every group uses the same statistic, which the heading of the times table names,
so adding a slower codec cannot change how the others compare. For each
reference variant, the report gives

1. The median time per call in each process and the median of the paired
   per-round ratios to the reference. `--lead fastest` uses each variant's
   fastest round and the ratio of fastest times instead, for every group. Either
   option also works before `--` when launching processes. Times and ratios are
   summarized separately across processes. With two processes both ratios appear
   in process order. With three or more, benk reports their median (the higher
   middle value for an even count).
2. The observed range of those ratios across processes. For one process the 95%
   interval always estimates the median paired ratio, even with
   `--lead fastest`. It describes variation within that process alone.
3. Median bytes and allocations per call across processes, where measured.

Notes flag two modes and position effects. An A/A copy measures noise within one
process. Separate processes still share the same build.

The reporter checks that suite, runtime, timing options, revision, build and
group membership agree before combining runs. By default it passes the
checkout's HEAD and the SHA-256 of the executable given by path to each command.
It checks that hash before each launch and stops if the executable changes. Set
`TAFLA_REVISION` and `TAFLA_BUILD` to identify a different or modified checkout,
a wrapper or a build with separate libraries. The executable hash alone cannot
identify changes to those libraries. A harness launched directly records the
same environment variables or empty strings when unknown. Only combine runs you
know came from the same build.

A run is a JSON object of these fields, which `benchmarks/report/runs.ts` types:

| Field                                          | What it has                                                                                                                                                                  |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `schema`                                       | 2, which changes when a field does.                                                                                                                                          |
| `revision`, `build`                            | Source revision and build identifier, as above.                                                                                                                              |
| `suite`                                        | The suite's name, such as `comparison`.                                                                                                                                      |
| `runtime`                                      | The language's runtime, its `name`, `version`, `platform`, `arch` and `cpus`.                                                                                                |
| `options`                                      | The `rounds` that the run asked for, at least, its `warmupRounds`, and its `sampleTime`, of a round, in milliseconds. Optional `tieringPasses` and `serverGC` describe .NET. |
| `load`                                         | The machine's load, as `uptime` prints it, before the first group and after the last.                                                                                        |
| `groups`                                       | Each group's rounds, as benk's `RecordedGroup`: its `name` and its `variants`, the first variant first.                                                                      |
| `groups[].variants[]`                          | A variant's `name`, `aa` for the first variant's A/A copy, `repetitions`, `samples` in nanoseconds and `positions`.                                                          |
| `groups[].variants[].heapBytes`, `allocations` | The bytes and the allocations of a call, where the harness counts them.                                                                                                      |
