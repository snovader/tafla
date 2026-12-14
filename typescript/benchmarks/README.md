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
where each took 0.62 µs on 2026-12-11, in Node 26.13.0 and 27.0.0-alpha alike,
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

Runs on 2026-12-11 of `main` at e7e36534, on an Apple M2 Pro with 32 GB in macOS
27.0.1, with Node 26.13.0 (V8 14.6) and Node 27.0.0-alpha (V8 15.6) in turn.
Each ran `yarn bench:compare --rounds 61 --sample-ms 5 --no-heap` twice, for the
times, and once without `--no-heap`, for the bytes, since benk's samples of the
heap can slow the groups after them, as
[Comparing two builds](#comparing-two-builds) describes. A process took 43 to 53
seconds. Other processes kept the 1-minute load average at 2.0 to 3.3 on the 10
cores, and no other benchmark ran meanwhile.

Each table of times gives a group's fastest round where every call took under 1
µs, and its median round otherwise, as benk reports, with each time's ratio to
tafla's. The results before these gave the fastest call of every group, from the
suite's earlier harness, so a time of 1 µs or more here compares with an earlier
one only by its ratio.

The times are the first run's. In the second run with Node 26, tafla's and
tafla-gen's times were within 5% of them, with a median difference of 0.8%, but
for both codecs' vector serialize, at 1.13 and 1.14 times, tafla's read of the
large document, at 0.92 times, and tafla's array of structs serialize, at 0.93
times. Every codec's median difference was 1.3%, and the largest flatbuffers'
read of the array of structs, at 0.78 times. With Node 27, the median
differences were 0.6% and 0.9%, and both codecs' small document from `number[]`
columns took 0.87 and 0.89 times as long. The A/A copies were within 3% of their
variants in both runs, but for tafla's array of structs serialize, at 0.83 and
0.92 times with Node 26, whose rounds fell into two modes, and the large
document from `number[]` columns, at 1.06 times.

Node 26.13.0:

| Benchmark                                             |   tafla |       tafla-gen |     flatbuffers |       protobufjs |        msgpackr |
| ----------------------------------------------------- | ------: | --------------: | --------------: | ---------------: | --------------: |
| record: serialize                                     |  154 ns | 80.2 ns (0.52×) |  557 ns (3.62×) |   204 ns (1.33×) |  366 ns (2.38×) |
| record: deserialize                                   | 99.9 ns |  105 ns (1.05×) |  192 ns (1.92×) |   280 ns (2.80×) |  297 ns (2.97×) |
| document of 100 rows: serialize                       |  632 ns |  487 ns (0.77×) | 2.36 µs (3.73×) |  2.65 µs (4.19×) | 1.21 µs (1.92×) |
| document of 100 rows: deserialize                     |  203 ns |  208 ns (1.03×) |  324 ns (1.60×) |  2.10 µs (10.4×) | 1.48 µs (7.31×) |
| document of 100 rows: sum a column per element        |  161 ns |  170 ns (1.06×) |  662 ns (4.11×) |  1.17 µs (7.24×) | 1.60 µs (9.93×) |
| document of 100,000 rows: serialize                   | 47.6 µs | 46.8 µs (0.98×) | 3.78 ms (79.5×) |  2.69 ms (56.6×) | 32.8 µs (0.69×) |
| document of 100,000 rows: deserialize                 |  205 ns |  207 ns (1.01×) |  361 ns (1.76×) | 1.30 ms (6,318×) |  52.5 µs (256×) |
| document of 100,000 rows: sum a column per element    | 89.1 µs | 89.3 µs (1.00×) |  581 µs (6.52×) |  1.06 ms (11.9×) |  183 µs (2.06×) |
| document of 100,000 rows: serialize into reused bytes |         |         20.5 µs |                 |                  | 30.1 µs (1.47×) |
| vector of 100 nested tables: serialize                | 9.83 µs | 2.32 µs (0.24×) | 14.9 µs (1.51×) |  7.78 µs (0.79×) | 11.7 µs (1.19×) |
| vector of 100 nested tables: deserialize              | 1.47 µs | 2.23 µs (1.52×) | 4.72 µs (3.22×) |  6.35 µs (4.33×) | 3.71 µs (2.53×) |
| array of 100 structs: serialize                       |  957 ns |  470 ns (0.49×) | 2.23 µs (2.33×) |  5.33 µs (5.57×) | 4.91 µs (5.14×) |
| array of 100 structs: deserialize                     |  944 ns |  874 ns (0.93×) | 2.02 µs (2.14×) |  5.26 µs (5.57×) | 3.57 µs (3.78×) |
| fixed-size record: serialize                          | 36.6 ns | 28.6 ns (0.78×) |  339 ns (9.26×) |   117 ns (3.20×) |  280 ns (7.65×) |
| fixed-size record: deserialize                        | 8.49 ns | 7.51 ns (0.88×) | 65.8 ns (7.75×) |  37.7 ns (4.44×) |  191 ns (22.5×) |
| document of 100 rows: serialize number[]              |  800 ns |  668 ns (0.84×) | 2.72 µs (3.40×) |  2.71 µs (3.39×) | 2.05 µs (2.57×) |
| document of 100,000 rows: serialize number[]          |  164 µs |  161 µs (0.98×) | 1.47 ms (8.96×) |  2.04 ms (12.4×) |  207 µs (1.26×) |

Node 27.0.0-alpha:

| Benchmark                                             |   tafla |       tafla-gen |     flatbuffers |       protobufjs |        msgpackr |
| ----------------------------------------------------- | ------: | --------------: | --------------: | ---------------: | --------------: |
| record: serialize                                     |  140 ns | 77.6 ns (0.56×) |  480 ns (3.44×) |   202 ns (1.45×) |  338 ns (2.42×) |
| record: deserialize                                   | 93.9 ns | 97.4 ns (1.04×) |  207 ns (2.21×) |   256 ns (2.72×) |  288 ns (3.07×) |
| document of 100 rows: serialize                       |  590 ns |  488 ns (0.83×) | 2.30 µs (3.90×) |  2.60 µs (4.41×) | 1.18 µs (2.00×) |
| document of 100 rows: deserialize                     |  190 ns |  193 ns (1.01×) |  343 ns (1.80×) |  1.95 µs (10.3×) | 1.45 µs (7.64×) |
| document of 100 rows: sum a column per element        |  156 ns |  160 ns (1.02×) |  658 ns (4.21×) |  1.11 µs (7.13×) | 1.54 µs (9.84×) |
| document of 100,000 rows: serialize                   | 33.3 µs | 33.1 µs (0.99×) | 1.35 ms (40.5×) |  2.01 ms (60.5×) | 23.1 µs (0.69×) |
| document of 100,000 rows: deserialize                 |  192 ns |  194 ns (1.01×) |  345 ns (1.79×) | 1.02 ms (5,320×) |  40.3 µs (210×) |
| document of 100,000 rows: sum a column per element    | 89.1 µs | 89.1 µs (1.00×) |  574 µs (6.44×) |   920 µs (10.3×) |  141 µs (1.58×) |
| document of 100,000 rows: serialize into reused bytes |         |         19.1 µs |                 |                  | 22.9 µs (1.20×) |
| vector of 100 nested tables: serialize                | 9.13 µs | 1.97 µs (0.22×) | 12.4 µs (1.36×) |  9.35 µs (1.02×) | 11.6 µs (1.27×) |
| vector of 100 nested tables: deserialize              |  881 ns | 1.48 µs (1.68×) | 4.91 µs (5.58×) |  6.30 µs (7.15×) | 3.70 µs (4.20×) |
| array of 100 structs: serialize                       |  824 ns |  462 ns (0.56×) | 1.47 µs (1.78×) |  5.51 µs (6.69×) | 4.51 µs (5.48×) |
| array of 100 structs: deserialize                     |  901 ns |  836 ns (0.93×) | 1.50 µs (1.66×) |  4.69 µs (5.21×) | 3.16 µs (3.51×) |
| fixed-size record: serialize                          | 37.7 ns | 27.9 ns (0.74×) |  322 ns (8.55×) |   115 ns (3.05×) |  266 ns (7.05×) |
| fixed-size record: deserialize                        | 7.93 ns | 7.16 ns (0.90×) | 73.7 ns (9.30×) |  36.5 ns (4.60×) |  174 ns (22.0×) |
| document of 100 rows: serialize number[]              |  886 ns |  739 ns (0.83×) | 2.30 µs (2.60×) |  2.66 µs (3.00×) | 2.04 µs (2.30×) |
| document of 100,000 rows: serialize number[]          |  153 µs |  154 µs (1.00×) | 1.28 ms (8.35×) |  1.99 ms (13.0×) |  189 µs (1.23×) |

Bytes allocated on V8's heap per call, with Node 26.13.0, which leave out the
contents of `ArrayBuffer`s of more than 64 bytes, such as most messages' bytes:

| Benchmark                                             |  tafla | tafla-gen | flatbuffers | protobufjs | msgpackr |
| ----------------------------------------------------- | -----: | --------: | ----------: | ---------: | -------: |
| record: serialize                                     |    680 |       280 |       1,336 |        529 |      440 |
| record: deserialize                                   |    328 |       360 |         552 |        896 |      776 |
| document of 100 rows: serialize                       |  1,297 |       779 |       1,702 |      4,837 |    1,192 |
| document of 100 rows: deserialize                     |    664 |       824 |         960 |      5,825 |    2,441 |
| document of 100 rows: sum a column per element        |    288 |       416 |         256 |      4,695 |    2,456 |
| document of 100,000 rows: serialize                   |  1,312 |       776 |       9,176 |  3,202,172 |    1,465 |
| document of 100,000 rows: deserialize                 |    664 |       792 |         960 |  4,382,716 |    2,440 |
| document of 100,000 rows: sum a column per element    |    288 |       416 |         256 |  4,380,406 |    2,456 |
| document of 100,000 rows: serialize into reused bytes |        |       623 |             |            |    1,444 |
| vector of 100 nested tables: serialize                | 30,816 |    14,126 |       7,456 |     16,691 |    5,240 |
| vector of 100 nested tables: deserialize              | 11,499 |    18,736 |      20,283 |     25,825 |   17,034 |
| array of 100 structs: serialize                       |    928 |       440 |       6,152 |      6,206 |   13,013 |
| array of 100 structs: deserialize                     | 10,754 |    10,831 |      14,685 |     22,623 |   23,442 |
| fixed-size record: serialize                          |    232 |       232 |       1,040 |        369 |      488 |
| fixed-size record: deserialize                        |     96 |        96 |         312 |        272 |      680 |
| document of 100 rows: serialize number[]              |  1,297 |       776 |       1,712 |      4,765 |    1,792 |
| document of 100,000 rows: serialize number[]          |  1,304 |       768 |       7,178 |  3,202,091 |    2,039 |

Bytes of array buffers' contents allocated outside the heap per call, with Node
26.13.0, in the groups that allocate any:

| Benchmark                                             |     tafla | tafla-gen | flatbuffers | protobufjs |  msgpackr |
| ----------------------------------------------------- | --------: | --------: | ----------: | ---------: | --------: |
| record: serialize                                     |         0 |         0 |       1,040 |        176 |         0 |
| document of 100 rows: serialize                       |     1,296 |     1,296 |       3,088 |      5,313 |     1,121 |
| document of 100 rows: deserialize                     |         0 |         0 |           0 |      1,200 |     1,200 |
| document of 100 rows: sum a column per element        |         0 |         0 |           0 |          0 |     1,200 |
| document of 100,000 rows: serialize                   | 1,200,096 | 1,200,096 |   4,193,296 |  4,687,888 | 1,200,128 |
| document of 100,000 rows: deserialize                 |         0 |         0 |           0 |  1,200,000 | 1,200,000 |
| document of 100,000 rows: sum a column per element    |         0 |         0 |           0 |          0 | 1,200,000 |
| document of 100,000 rows: serialize into reused bytes |           |         0 |             |            | 1,200,128 |
| vector of 100 nested tables: serialize                |     3,208 |     3,208 |       7,168 |      5,946 |         0 |
| array of 100 structs: serialize                       |     2,408 |     1,208 |       3,072 |      5,714 |         0 |
| fixed-size record: serialize                          |         0 |         0 |       1,024 |        144 |         0 |
| document of 100 rows: serialize number[]              |     1,296 |     1,296 |       3,088 |      5,339 |     2,966 |
| document of 100,000 rows: serialize number[]          | 1,200,096 | 1,200,096 |   4,193,296 |  4,687,888 | 2,266,780 |

- tafla-gen writes a table in 0.24 to 0.98 times the time of the hand-written
  `TableBuilder` code with Node 26: the record in 80 ns against 154 ns, the
  small document in 487 ns against 632 ns, and the vector of 100 nested tables
  in 2.3 µs against 9.8 µs, allocating 14 KB on the heap against 31 KB. That
  includes creating the generated fields of each of the 100 items from the
  workload's.
- The large document, which is mostly its columns' 1.2 MB, takes 47 to 48 µs
  either way with Node 26, and 33 µs with Node 27. From `number[]` columns,
  which both convert element by element, it takes 161 to 164 µs. Into reused
  bytes, tafla-gen's `serializeInto()` writes it in 20.5 µs, against msgpackr's
  30.1 µs, and in 19.1 µs against 22.9 µs with Node 27.
- The array of structs is written in 470 ns against 957 ns: tafla-gen's code
  writes the structs straight into the table, where the `TableBuilder` code
  writes them into bytes of their own first, 2,408 bytes of array buffers
  against 1,208. The `TableBuilder` code's rounds fell into two modes with Node
  26, and its A/A copy was at 0.83 and 0.92 times in the two runs, so its 957 ns
  is known no closer than that. With Node 27, it took 462 ns against 824 ns.
- The generated readers read the record and the documents within 6% of the
  hand-written reads, which call the same `TableReader` getters, and the array
  of structs and the fixed-size record, which they read whole, in 0.93 and 0.88
  times the time. The vector's reader creates an `Item` and a `Pair` for each
  item, from which the codec creates the workload's items: it takes 2.2 µs
  against 1.5 µs, allocating 19 KB against 11 KB.
- With Node 26, tafla-gen writes every workload but the large document faster
  than the other libraries, and tafla and tafla-gen read every workload faster.
  msgpackr writes the large document in 0.69 times tafla's time, into the buffer
  that its `Packr` reuses.
- Node 27 took 0.85 to 1.03 times Node 26's time for most of tafla's and
  tafla-gen's rows. It wrote the large document in 0.70 times the time, as
  msgpackr did, where protobufjs took 0.75 times and flatbuffers 0.36 times,
  read the vector in 0.60 and 0.66 times, summed its items in 0.62 and 0.57
  times, and wrote the small document from `number[]` columns in 1.11 times.

#### Reading items

The four groups that read tafla's items, from the same runs. Node 26.13.0:

| Benchmark                                       |   tafla |       tafla-gen |
| ----------------------------------------------- | ------: | --------------: |
| vector of 100 nested tables: read the last item | 70.8 ns | 79.4 ns (1.12×) |
| vector of 100 nested tables: sum every item     | 1.09 µs | 1.30 µs (1.19×) |
| array of 100 structs: read the last item        | 90.6 ns |  102 ns (1.13×) |
| array of 100 structs: sum every item            |  755 ns |  661 ns (0.88×) |

Node 27.0.0-alpha:

| Benchmark                                       |   tafla |       tafla-gen |
| ----------------------------------------------- | ------: | --------------: |
| vector of 100 nested tables: read the last item | 67.4 ns | 77.9 ns (1.16×) |
| vector of 100 nested tables: sum every item     |  677 ns |  740 ns (1.09×) |
| array of 100 structs: read the last item        | 87.2 ns | 98.3 ns (1.13×) |
| array of 100 structs: sum every item            |  706 ns |  621 ns (0.88×) |

Bytes allocated on V8's heap per call, with Node 26.13.0:

| Benchmark                                       | tafla | tafla-gen |
| ----------------------------------------------- | ----: | --------: |
| vector of 100 nested tables: read the last item |   184 |       344 |
| vector of 100 nested tables: sum every item     | 1,032 |     8,265 |
| array of 100 structs: read the last item        |   288 |       360 |
| array of 100 structs: sum every item            |   288 |       360 |

- The generated views read the last item without reading the others, as
  `TableReader` does by hand: in 79 ns against 71 ns for the vector, and 102 ns
  against 91 ns for the array, with Node 26.
- Summing every item of the vector through its view takes 1.30 µs against 1.09
  µs by hand with Node 26, which creates an `Item` and a `Pair` for each item,
  8.3 KB in all. With Node 27 it takes 740 ns against 677 ns, and allocates 280
  bytes against 1,049, since V8 15.6 removes each item's objects.
- Summing the array of structs through its view's getters of each field takes
  661 ns against 755 ns with `readFloat32()` by hand, and 621 ns against 706 ns
  with Node 27.

## Strings

`yarn bench:strings` compares how tafla and the comparison's libraries write and
read strings, which the comparison's workloads hold one of, of 16 bytes of
ASCII. Each table holds 16 distinct strings of one shape and nothing else, so
that a call spends most of its time on their UTF-8:

- 8 characters of ASCII, 8 with one of 2 bytes, and 8 of 3 bytes
- 16 characters with two of 2 bytes, and 15 with one of 4 bytes, a surrogate
  pair
- 16 and 32 characters of ASCII, 31 with the last of 2 bytes, and 32 of 3 bytes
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
empty strings took 0.47 to 0.64 times the time of tafla's tables of 8 characters
of ASCII, and 0.05 to 0.24 times the time of those of 64 characters and more.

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

Two runs on 2026-12-11 of `main` at e7e36534, each of
`yarn bench:strings --rounds 41 --no-heap`, on an Apple M2 Pro with 32 GB in
macOS 27.0.1, with Node 26.13.0 and with Node 27.0.0-alpha. Other processes kept
the 1-minute load average at 2.0 to 2.4 on the 10 cores. The tables give the
first run with Node 26.13.0: each group's median round, as benk reports, with
its ratio to tafla's. The second run's times differed from them by a median of
1.0%, and by up to 1.23 times for the strings of 1,024 characters. The A/A
copies were within 0.97 to 1.06 times their variants.

Serialize:

| Strings                   |   tafla |       tafla-gen |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------- | ------: | --------------: | --------------: | --------------: | --------------: |
| empty                     |  509 ns |  383 ns (0.75×) | 3.04 µs (5.98×) |  266 ns (0.52×) |  221 ns (0.43×) |
| 8 chars of ASCII          |  792 ns |  667 ns (0.84×) | 3.46 µs (4.37×) |  571 ns (0.72×) |  448 ns (0.57×) |
| 8 chars, one of 2 bytes   |  999 ns |  868 ns (0.87×) | 3.67 µs (3.68×) |  600 ns (0.60×) |  464 ns (0.47×) |
| 8 chars of 3 bytes        | 1.21 µs | 1.07 µs (0.88×) | 3.88 µs (3.21×) |  795 ns (0.66×) |  598 ns (0.49×) |
| 16 chars, two of 2 bytes  | 1.42 µs | 1.30 µs (0.91×) | 3.40 µs (2.39×) |  887 ns (0.62×) |  720 ns (0.51×) |
| 15 chars, one of 4 bytes  | 1.35 µs | 1.23 µs (0.91×) | 3.71 µs (2.75×) |  870 ns (0.64×) |  687 ns (0.51×) |
| 16 chars of ASCII         | 1.08 µs | 1.04 µs (0.96×) | 3.52 µs (3.25×) |  840 ns (0.77×) |  677 ns (0.62×) |
| 31 chars, last of 2 bytes | 1.81 µs | 1.82 µs (1.01×) | 3.69 µs (2.04×) | 1.41 µs (0.78×) | 1.57 µs (0.87×) |
| 32 chars of ASCII         | 1.69 µs | 1.61 µs (0.96×) | 3.57 µs (2.12×) | 1.40 µs (0.83×) | 1.24 µs (0.74×) |
| 32 chars of 3 bytes       | 3.20 µs | 3.09 µs (0.97×) | 5.16 µs (1.61×) | 2.12 µs (0.66×) | 1.86 µs (0.58×) |
| 33 chars of ASCII         | 1.70 µs | 1.58 µs (0.93×) | 3.55 µs (2.09×) | 1.41 µs (0.83×) | 1.26 µs (0.74×) |
| 33 chars, last of 2 bytes | 1.94 µs | 1.76 µs (0.91×) | 3.61 µs (1.86×) | 1.45 µs (0.75×) | 1.31 µs (0.67×) |
| 64 chars of ASCII         | 2.14 µs | 1.99 µs (0.93×) | 4.37 µs (2.04×) | 1.07 µs (0.50×) |  584 ns (0.27×) |
| 256 chars of ASCII        | 2.33 µs | 2.21 µs (0.95×) | 5.68 µs (2.44×) | 1.80 µs (0.77×) |  758 ns (0.33×) |
| 256 chars of 3 bytes      | 6.12 µs | 6.06 µs (0.99×) | 9.64 µs (1.57×) | 4.83 µs (0.79×) | 2.95 µs (0.48×) |
| 1,024 chars of ASCII      | 3.45 µs | 3.37 µs (0.98×) | 9.03 µs (2.61×) | 3.90 µs (1.13×) | 1.28 µs (0.37×) |

Deserialize:

| Strings                   |   tafla |       tafla-gen |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------- | ------: | --------------: | --------------: | --------------: | --------------: |
| empty                     |  221 ns |  275 ns (1.24×) | 1.41 µs (6.38×) |  188 ns (0.85×) |  155 ns (0.70×) |
| 8 chars of ASCII          |  472 ns |  553 ns (1.17×) | 1.79 µs (3.79×) |  386 ns (0.82×) |  375 ns (0.79×) |
| 8 chars, one of 2 bytes   |  763 ns |  834 ns (1.09×) | 2.06 µs (2.70×) | 2.33 µs (3.05×) |  821 ns (1.08×) |
| 8 chars of 3 bytes        |  913 ns |  981 ns (1.07×) | 3.13 µs (3.43×) | 3.43 µs (3.75×) |  970 ns (1.06×) |
| 16 chars, two of 2 bytes  | 1.02 µs | 1.06 µs (1.05×) | 2.25 µs (2.22×) | 2.54 µs (2.50×) | 1.11 µs (1.09×) |
| 15 chars, one of 4 bytes  | 1.13 µs | 1.22 µs (1.08×) | 2.36 µs (2.09×) | 2.68 µs (2.38×) | 1.17 µs (1.03×) |
| 16 chars of ASCII         |  714 ns |  794 ns (1.11×) | 1.80 µs (2.52×) |  597 ns (0.84×) | 1.08 µs (1.51×) |
| 31 chars, last of 2 bytes | 2.08 µs | 2.15 µs (1.04×) | 2.49 µs (1.20×) | 2.95 µs (1.42×) | 1.99 µs (0.96×) |
| 32 chars of ASCII         | 1.13 µs | 1.23 µs (1.08×) | 1.77 µs (1.56×) | 1.02 µs (0.90×) | 2.03 µs (1.79×) |
| 32 chars of 3 bytes       | 2.36 µs | 2.46 µs (1.04×) | 2.53 µs (1.07×) | 2.63 µs (1.12×) | 2.51 µs (1.06×) |
| 33 chars of ASCII         | 1.53 µs | 1.57 µs (1.03×) | 1.83 µs (1.20×) | 1.09 µs (0.71×) | 2.07 µs (1.35×) |
| 33 chars, last of 2 bytes | 2.26 µs | 2.33 µs (1.03×) | 2.26 µs (1.00×) | 2.83 µs (1.25×) | 2.08 µs (0.92×) |
| 64 chars of ASCII         | 1.50 µs | 1.69 µs (1.13×) | 1.85 µs (1.24×) | 1.71 µs (1.15×) | 4.04 µs (2.70×) |
| 256 chars of ASCII        | 1.61 µs | 1.74 µs (1.08×) | 1.92 µs (1.19×) | 1.77 µs (1.10×) | 1.98 µs (1.23×) |
| 256 chars of 3 bytes      | 4.82 µs | 4.96 µs (1.03×) | 5.86 µs (1.22×) | 5.10 µs (1.06×) | 5.78 µs (1.20×) |
| 1,024 chars of ASCII      | 2.07 µs | 2.11 µs (1.02×) | 2.32 µs (1.12×) | 2.22 µs (1.07×) | 2.35 µs (1.13×) |

- tafla-gen's code writes the tables in 0.75 to 1.01 times the time of
  `TableBuilder`, and reads them in 1.02 to 1.24 times the time of `getString()`
  by hand, for its reader and getters. With Node 27, it writes them in 0.84 to
  1.03 times the time, and reads them in 1.03 to 1.38 times.
- protobufjs writes the strings in 0.50 to 1.13 times tafla's time, and
  msgpackr, which reuses its buffer, in 0.27 to 0.87 times. FlatBuffers takes
  1.57 to 5.98 times as long.
- protobufjs reads strings of ASCII of up to 33 characters in 0.71 to 0.90 times
  tafla's time, and the other strings in 1.06 to 3.75 times. msgpackr reads them
  in 0.70 to 2.70 times tafla's time, and FlatBuffers in 1.00 to 6.38 times.

## Lists of strings

`yarn bench:lists` compares how tafla and the other libraries write and read
lists of 10, 100 and 10,000 distinct strings: 8, 16 and 256 characters of ASCII,
16 with two of 2 bytes, 16 of ASCII with one character of 2 bytes in every tenth
string, and in every string but the first, and 8 and 256 of 3 bytes. tafla
writes each list in two ways, each written with a `TableBuilder` by hand and by
the code that tafla-gen generates from `strings/lists/lists.tafla` into
`strings/lists/generated/`:

- **`[string]`**, the vector of strings, whose items are the strings' UTF-8.
  `TableBuilder` and tafla-gen's code write the same bytes, which the suite
  checks. tafla reads every string with `getStringVector()`, tafla-gen with its
  getter's `StringVector` and `toArray()`, which calls it, and **tafla [string]
  each** reads them a string at a time with `StringVector.get(i)`.
  `getStringVector()` decodes the strings after two of ASCII in a row in runs of
  at most 16 KiB, and slices them from each run, so **each** shows what that
  saves.
- **`[Name]`**, how a schema holds a list of strings without one: a vector of
  tables of one string each. tafla records each table in place with
  `setVectorInPlace()` and reads each string with `getString()`, and tafla-gen's
  code creates the generated fields of each table in each call and reads each
  through a reader of its own.

FlatBuffers writes a vector of strings, protobufjs a repeated string, and
msgpackr an array, as in the suite of strings. Each list is serialized,
deserialized into an array of its strings, and, where the library can find a
string without reading the others, read for its last string. Before timing,
every codec must read back every string.

`yarn bench:list-layouts` times the layouts that a list of strings could have in
a table, each written and read by hand in `strings/lists/layouts.ts` with the
same code for the UTF-8, so that their times differ by the layout alone: the
format's **ends**, a count, the end of each string and the strings; the ends as
a **`Uint32Array`**, aligned and read through a typed array; a **length before
each string**, as a string field holds it; and a **table of one string each**, a
vector of tables. The ends are read all at once three ways: a string at a time,
by decoding the strings as **one run** and slicing it when it's ASCII, and by
doing so only **if the first string is ASCII**. These two compare what a layout
whose strings lie in one run allows; `getStringVector()` reads runs as the lists
suite describes.

```sh
uptime
yarn bench:lists --no-heap --rounds 41
yarn bench:list-layouts --no-heap --rounds 41
```

### Results

Both suites ran on 2026-12-11, of `main` at e7e36534: the lists suite with
`--rounds 61`, and the layouts suite with the command above, on an Apple M2 Pro
with 32 GB in macOS 27.0.1, with Node 26.13.0, which the tables give, and with
Node 27.0.0-alpha. Other processes kept the 1-minute load average at 2.1 to 2.3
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
| 10 × 8 chars of ASCII                                        |         449 ns |     438 ns (0.97×) |  728 ns (1.62×) |   569 ns (1.27×) | 2.27 µs (5.06×) |  330 ns (0.74×) |  316 ns (0.70×) |
| 10 × 16 chars of ASCII                                       |         635 ns |     620 ns (0.98×) |  906 ns (1.43×) |   759 ns (1.19×) | 2.21 µs (3.49×) |  549 ns (0.87×) |  462 ns (0.73×) |
| 10 × 256 chars of ASCII                                      |        1.47 µs |    1.44 µs (0.98×) | 1.80 µs (1.23×) |  1.65 µs (1.12×) | 3.45 µs (2.35×) | 1.45 µs (0.99×) |  449 ns (0.31×) |
| 10 × 16 chars, two of 2 bytes                                |         869 ns |     856 ns (0.98×) | 1.16 µs (1.33×) |  1.00 µs (1.15×) | 2.28 µs (2.63×) |  577 ns (0.66×) |  476 ns (0.55×) |
| 10 × 16 chars, every tenth string one of 2 bytes             |         674 ns |     655 ns (0.97×) |  950 ns (1.41×) |   788 ns (1.17×) | 2.30 µs (3.41×) |  559 ns (0.83×) |  462 ns (0.69×) |
| 10 × 16 chars, every string but the first one of 2 bytes     |         805 ns |     786 ns (0.98×) | 1.09 µs (1.35×) |   939 ns (1.17×) | 2.24 µs (2.78×) |  556 ns (0.69×) |  458 ns (0.57×) |
| 10 × 8 chars of 3 bytes                                      |         686 ns |     662 ns (0.97×) |  962 ns (1.40×) |   807 ns (1.18×) | 2.53 µs (3.69×) |  551 ns (0.80×) |  387 ns (0.56×) |
| 10 × 256 chars of 3 bytes                                    |        3.68 µs |    3.68 µs (1.00×) | 4.00 µs (1.09×) |  3.90 µs (1.06×) | 5.86 µs (1.59×) | 3.47 µs (0.94×) | 1.74 µs (0.47×) |
| 100 × 8 chars of ASCII                                       |        3.01 µs |    2.98 µs (0.99×) | 5.24 µs (1.74×) |  4.18 µs (1.39×) | 19.6 µs (6.50×) | 2.66 µs (0.88×) | 2.40 µs (0.80×) |
| 100 × 16 chars of ASCII                                      |        5.00 µs |    4.96 µs (0.99×) | 7.38 µs (1.48×) |  6.31 µs (1.26×) | 21.1 µs (4.23×) | 4.23 µs (0.85×) | 3.82 µs (0.77×) |
| 100 × 256 chars of ASCII                                     |        12.6 µs |    12.5 µs (0.99×) | 15.7 µs (1.24×) |  14.4 µs (1.14×) | 28.1 µs (2.23×) | 9.97 µs (0.79×) | 3.81 µs (0.30×) |
| 100 × 16 chars, two of 2 bytes                               |        7.22 µs |    7.34 µs (1.02×) | 9.73 µs (1.35×) |  8.73 µs (1.21×) | 20.9 µs (2.89×) | 4.51 µs (0.62×) | 4.12 µs (0.57×) |
| 100 × 16 chars, every tenth string one of 2 bytes            |        5.29 µs |    5.27 µs (1.00×) | 7.77 µs (1.47×) |  6.88 µs (1.30×) | 21.4 µs (4.04×) | 4.30 µs (0.81×) | 3.89 µs (0.74×) |
| 100 × 16 chars, every string but the first one of 2 bytes    |        6.89 µs |    6.85 µs (0.99×) | 9.23 µs (1.34×) |  8.36 µs (1.21×) | 21.1 µs (3.07×) | 4.37 µs (0.63×) | 3.92 µs (0.57×) |
| 100 × 8 chars of 3 bytes                                     |        5.31 µs |    5.32 µs (1.00×) | 7.71 µs (1.45×) |  6.80 µs (1.28×) | 23.2 µs (4.37×) | 3.49 µs (0.66×) | 3.23 µs (0.61×) |
| 100 × 256 chars of 3 bytes                                   |        36.1 µs |    35.9 µs (1.00×) | 39.4 µs (1.09×) |  38.4 µs (1.07×) | 50.9 µs (1.41×) | 29.6 µs (0.82×) | 16.8 µs (0.47×) |
| 10,000 × 8 chars of ASCII                                    |         276 µs |     277 µs (1.00×) |  492 µs (1.78×) |   411 µs (1.49×) | 1.94 ms (7.00×) |  299 µs (1.08×) |  232 µs (0.84×) |
| 10,000 × 16 chars of ASCII                                   |         470 µs |     468 µs (1.00×) |  683 µs (1.45×) |   604 µs (1.29×) | 2.01 ms (4.27×) |  472 µs (1.00×) |  374 µs (0.80×) |
| 10,000 × 256 chars of ASCII                                  |        1.19 ms |    1.20 ms (1.01×) | 1.46 ms (1.23×) |  1.36 ms (1.15×) | 2.45 ms (2.06×) |  708 µs (0.60×) |  392 µs (0.33×) |
| 10,000 × 16 chars, two of 2 bytes                            |         699 µs |     700 µs (1.00×) |  919 µs (1.31×) |   829 µs (1.19×) | 1.97 ms (2.82×) |  479 µs (0.68×) |  396 µs (0.57×) |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |         503 µs |     499 µs (0.99×) |  725 µs (1.44×) |   634 µs (1.26×) | 2.07 ms (4.12×) |  481 µs (0.96×) |  385 µs (0.76×) |
| 10,000 × 16 chars, every string but the first one of 2 bytes |         658 µs |     659 µs (1.00×) |  882 µs (1.34×) |   787 µs (1.20×) | 1.97 ms (2.99×) |  474 µs (0.72×) |  390 µs (0.59×) |
| 10,000 × 8 chars of 3 bytes                                  |         489 µs |     491 µs (1.00×) |  711 µs (1.45×) |   629 µs (1.28×) | 2.21 ms (4.52×) |  386 µs (0.79×) |  317 µs (0.65×) |
| 10,000 × 256 chars of 3 bytes                                |        3.40 ms |    3.42 ms (1.01×) | 3.84 ms (1.13×) |  3.63 ms (1.07×) | 4.13 ms (1.21×) | 2.86 ms (0.84×) | 1.79 ms (0.53×) |

Deserialize:

| Strings                                                      | tafla [string] | tafla [string] each | tafla-gen [string] |    tafla [Name] | tafla-gen [Name] |     flatbuffers |      protobufjs |        msgpackr |
| ------------------------------------------------------------ | -------------: | ------------------: | -----------------: | --------------: | ---------------: | --------------: | --------------: | --------------: |
| 10 × 8 chars of ASCII                                        |         286 ns |      337 ns (1.18×) |     294 ns (1.03×) |  358 ns (1.25×) |   379 ns (1.33×) | 1.11 µs (3.90×) |  255 ns (0.89×) |  232 ns (0.81×) |
| 10 × 16 chars of ASCII                                       |         301 ns |      501 ns (1.67×) |     309 ns (1.03×) |  521 ns (1.73×) |   546 ns (1.81×) | 1.11 µs (3.68×) |  386 ns (1.28×) |  672 ns (2.24×) |
| 10 × 256 chars of ASCII                                      |         505 ns |     1.07 µs (2.13×) |     514 ns (1.02×) | 1.10 µs (2.17×) |  1.11 µs (2.20×) | 1.19 µs (2.37×) | 1.15 µs (2.28×) | 1.15 µs (2.29×) |
| 10 × 16 chars, two of 2 bytes                                |         727 ns |      759 ns (1.04×) |     732 ns (1.01×) |  779 ns (1.07×) |   788 ns (1.08×) | 1.44 µs (1.97×) | 1.56 µs (2.15×) |  689 ns (0.95×) |
| 10 × 16 chars, every tenth string one of 2 bytes             |         525 ns |      534 ns (1.02×) |     530 ns (1.01×) |  563 ns (1.07×) |   585 ns (1.11×) | 1.14 µs (2.17×) |  501 ns (0.95×) |  676 ns (1.29×) |
| 10 × 16 chars, every string but the first one of 2 bytes     |         706 ns |      732 ns (1.04×) |     706 ns (1.00×) |  758 ns (1.07×) |   778 ns (1.10×) | 1.31 µs (1.86×) | 1.41 µs (1.99×) |  674 ns (0.95×) |
| 10 × 8 chars of 3 bytes                                      |         619 ns |      649 ns (1.05×) |     625 ns (1.01×) |  675 ns (1.09×) |   690 ns (1.12×) | 1.96 µs (3.17×) | 2.06 µs (3.32×) |  605 ns (0.98×) |
| 10 × 256 chars of 3 bytes                                    |        3.02 µs |     3.06 µs (1.01×) |    3.01 µs (1.00×) | 3.08 µs (1.02×) |  3.10 µs (1.03×) | 3.58 µs (1.18×) | 3.17 µs (1.05×) | 3.54 µs (1.17×) |
| 100 × 8 chars of ASCII                                       |        1.30 µs |     2.79 µs (2.14×) |    1.31 µs (1.01×) | 2.90 µs (2.22×) |  3.14 µs (2.41×) | 10.4 µs (8.01×) | 2.34 µs (1.80×) | 2.13 µs (1.64×) |
| 100 × 16 chars of ASCII                                      |        1.15 µs |     4.48 µs (3.91×) |    1.15 µs (1.01×) | 4.56 µs (3.98×) |  4.82 µs (4.21×) | 10.5 µs (9.18×) | 3.69 µs (3.22×) | 6.40 µs (5.59×) |
| 100 × 256 chars of ASCII                                     |        2.60 µs |     10.0 µs (3.85×) |    2.57 µs (0.99×) | 10.1 µs (3.89×) |  10.4 µs (4.00×) | 11.5 µs (4.41×) | 10.9 µs (4.18×) | 11.2 µs (4.29×) |
| 100 × 16 chars, two of 2 bytes                               |        6.66 µs |     7.00 µs (1.05×) |    6.66 µs (1.00×) | 7.04 µs (1.06×) |  7.29 µs (1.09×) | 13.6 µs (2.05×) | 15.2 µs (2.27×) | 6.57 µs (0.99×) |
| 100 × 16 chars, every tenth string one of 2 bytes            |        3.20 µs |     4.85 µs (1.52×) |    3.21 µs (1.00×) | 4.92 µs (1.54×) |  5.24 µs (1.64×) | 10.8 µs (3.38×) | 4.98 µs (1.56×) | 6.46 µs (2.02×) |
| 100 × 16 chars, every string but the first one of 2 bytes    |        6.74 µs |     7.04 µs (1.04×) |    6.81 µs (1.01×) | 7.22 µs (1.07×) |  7.31 µs (1.08×) | 12.8 µs (1.89×) | 14.7 µs (2.17×) | 6.52 µs (0.97×) |
| 100 × 8 chars of 3 bytes                                     |        5.60 µs |     5.95 µs (1.06×) |    5.61 µs (1.00×) | 6.04 µs (1.08×) |  6.19 µs (1.11×) | 18.9 µs (3.38×) | 20.2 µs (3.61×) | 5.77 µs (1.03×) |
| 100 × 256 chars of 3 bytes                                   |        29.8 µs |     30.5 µs (1.02×) |    30.0 µs (1.01×) | 30.1 µs (1.01×) |  30.5 µs (1.02×) | 36.0 µs (1.21×) | 31.6 µs (1.06×) | 35.2 µs (1.18×) |
| 10,000 × 8 chars of ASCII                                    |         115 µs |      270 µs (2.34×) |     115 µs (1.00×) |  283 µs (2.45×) |   303 µs (2.63×) | 1.03 ms (8.94×) |  230 µs (2.00×) |  207 µs (1.80×) |
| 10,000 × 16 chars of ASCII                                   |        95.9 µs |      437 µs (4.56×) |    96.9 µs (1.01×) |  447 µs (4.66×) |   471 µs (4.92×) | 1.04 ms (10.8×) |  365 µs (3.81×) |  635 µs (6.62×) |
| 10,000 × 256 chars of ASCII                                  |         275 µs |     1.02 ms (3.69×) |     251 µs (0.91×) | 1.00 ms (3.64×) |  1.04 ms (3.77×) | 1.14 ms (4.13×) | 1.09 ms (3.94×) | 1.13 ms (4.09×) |
| 10,000 × 16 chars, two of 2 bytes                            |         656 µs |      679 µs (1.03×) |     663 µs (1.01×) |  691 µs (1.05×) |   708 µs (1.08×) | 1.36 ms (2.07×) | 1.50 ms (2.29×) |  655 µs (1.00×) |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |         301 µs |      479 µs (1.59×) |     301 µs (1.00×) |  489 µs (1.62×) |   518 µs (1.72×) | 1.08 ms (3.58×) |  494 µs (1.64×) |  650 µs (2.16×) |
| 10,000 × 16 chars, every string but the first one of 2 bytes |         672 µs |      697 µs (1.04×) |     678 µs (1.01×) |  709 µs (1.06×) |   729 µs (1.09×) | 1.27 ms (1.90×) | 1.49 ms (2.22×) |  645 µs (0.96×) |
| 10,000 × 8 chars of 3 bytes                                  |         545 µs |      580 µs (1.06×) |     552 µs (1.01×) |  594 µs (1.09×) |   609 µs (1.12×) | 1.88 ms (3.45×) | 2.01 ms (3.68×) |  569 µs (1.04×) |
| 10,000 × 256 chars of 3 bytes                                |        3.02 ms |     3.06 ms (1.01×) |    3.02 ms (1.00×) | 3.03 ms (1.00×) |  3.08 ms (1.02×) | 3.57 ms (1.18×) | 3.12 ms (1.03×) | 3.53 ms (1.17×) |

Read the last string, without reading the others:

| Strings                                                      | tafla [string] | tafla-gen [string] |    tafla [Name] | tafla-gen [Name] |    flatbuffers |
| ------------------------------------------------------------ | -------------: | -----------------: | --------------: | ---------------: | -------------: |
| 10 × 8 chars of ASCII                                        |        79.0 ns |    79.5 ns (1.01×) | 83.0 ns (1.05×) |  84.4 ns (1.07×) | 162 ns (2.05×) |
| 10 × 16 chars of ASCII                                       |        95.2 ns |    96.8 ns (1.02×) |  101 ns (1.06×) |   101 ns (1.07×) | 164 ns (1.72×) |
| 10 × 256 chars of ASCII                                      |         152 ns |     153 ns (1.00×) |  153 ns (1.00×) |   160 ns (1.05×) | 170 ns (1.12×) |
| 10 × 16 chars, two of 2 bytes                                |         120 ns |     121 ns (1.01×) |  124 ns (1.03×) |   126 ns (1.05×) | 193 ns (1.61×) |
| 10 × 16 chars, every tenth string one of 2 bytes             |         122 ns |     123 ns (1.01×) |  127 ns (1.04×) |   127 ns (1.04×) | 185 ns (1.53×) |
| 10 × 16 chars, every string but the first one of 2 bytes     |         122 ns |     123 ns (1.01×) |  126 ns (1.04×) |   127 ns (1.04×) | 185 ns (1.52×) |
| 10 × 8 chars of 3 bytes                                      |         109 ns |     110 ns (1.01×) |  114 ns (1.04×) |   116 ns (1.06×) | 240 ns (2.20×) |
| 10 × 256 chars of 3 bytes                                    |         342 ns |     349 ns (1.02×) |  350 ns (1.02×) |   354 ns (1.04×) | 400 ns (1.17×) |
| 100 × 8 chars of ASCII                                       |        79.2 ns |    80.1 ns (1.01×) | 83.5 ns (1.05×) |  84.9 ns (1.07×) | 162 ns (2.05×) |
| 100 × 16 chars of ASCII                                      |        95.7 ns |    96.5 ns (1.01×) |  101 ns (1.06×) |   101 ns (1.06×) | 164 ns (1.71×) |
| 100 × 256 chars of ASCII                                     |         154 ns |     156 ns (1.02×) |  154 ns (1.00×) |   157 ns (1.02×) | 164 ns (1.07×) |
| 100 × 16 chars, two of 2 bytes                               |         119 ns |     121 ns (1.02×) |  122 ns (1.03×) |   124 ns (1.04×) | 188 ns (1.58×) |
| 100 × 16 chars, every tenth string one of 2 bytes            |         122 ns |     123 ns (1.01×) |  125 ns (1.02×) |   125 ns (1.02×) | 180 ns (1.47×) |
| 100 × 16 chars, every string but the first one of 2 bytes    |         122 ns |     123 ns (1.01×) |  126 ns (1.03×) |   125 ns (1.02×) | 179 ns (1.47×) |
| 100 × 8 chars of 3 bytes                                     |         111 ns |     111 ns (1.00×) |  113 ns (1.02×) |   116 ns (1.04×) | 243 ns (2.19×) |
| 100 × 256 chars of 3 bytes                                   |         350 ns |     344 ns (0.98×) |  351 ns (1.00×) |   354 ns (1.01×) | 398 ns (1.13×) |
| 10,000 × 8 chars of ASCII                                    |        78.2 ns |    80.4 ns (1.03×) | 85.1 ns (1.09×) |  85.4 ns (1.09×) | 156 ns (2.00×) |
| 10,000 × 16 chars of ASCII                                   |        96.8 ns |    98.1 ns (1.01×) |  105 ns (1.09×) |   102 ns (1.06×) | 157 ns (1.62×) |
| 10,000 × 256 chars of ASCII                                  |         155 ns |     156 ns (1.01×) |  155 ns (1.00×) |   157 ns (1.01×) | 162 ns (1.05×) |
| 10,000 × 16 chars, two of 2 bytes                            |         121 ns |     121 ns (1.01×) |  127 ns (1.05×) |   123 ns (1.02×) | 194 ns (1.61×) |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |         122 ns |     123 ns (1.01×) |  128 ns (1.04×) |   125 ns (1.02×) | 186 ns (1.52×) |
| 10,000 × 16 chars, every string but the first one of 2 bytes |         122 ns |     124 ns (1.02×) |  127 ns (1.04×) |   125 ns (1.02×) | 186 ns (1.52×) |
| 10,000 × 8 chars of 3 bytes                                  |         109 ns |     112 ns (1.02×) |  117 ns (1.07×) |   116 ns (1.06×) | 246 ns (2.25×) |
| 10,000 × 256 chars of 3 bytes                                |         350 ns |     348 ns (0.99×) |  352 ns (1.00×) |   351 ns (1.00×) | 400 ns (1.14×) |

- A vector of strings is written in 0.67–0.94 times the time of tafla-gen's
  vector of tables of one string each, which creates and writes a table for each
  string, and in 0.56–0.92 times the time of `TableBuilder`'s. tafla-gen's code
  writes it in 0.97–1.02 times `TableBuilder`'s time. protobufjs writes the
  lists in 0.60–1.08 times the time of the vector of strings, and msgpackr,
  which reuses its buffer, in 0.30–0.84 times.
- Lists of ASCII are read in 0.21–0.80 times the time of the vector of tables,
  and in 0.22–0.85 times the time of reading each string, since their strings
  are decoded in runs. Read a string at a time, a vector of strings takes
  0.94–1.02 times the time of the vector of tables.
- Lists outside ASCII are read in 0.92–1.00 times the time of the vector of
  tables, and in 0.94–0.99 times that of reading each string.
- Lists of ASCII with a character of 2 bytes in every tenth string are read in
  0.62–0.65 times the time of the vector of tables from 100 strings, and in
  0.63–0.66 times that of reading each string, since their strings of ASCII are
  sliced from the runs too. Of 10 strings, they take 0.93 and 0.98 times as
  long. Lists whose first string alone is ASCII take 0.93–0.95 and 0.96–0.97
  times as long.
- msgpackr reads lists outside ASCII in 0.95–1.18 times the time of the vector
  of strings, and protobufjs in 1.03–3.68 times. For lists of ASCII, msgpackr
  takes 0.81–6.62 times as long, and protobufjs 0.89–4.18 times.
- A string is found from its ends in either vector, in 78–350 ns, most of which
  is the reader's construction and the string's decoding: the vector of tables
  takes 1.00–1.09 times as long, and FlatBuffers 1.05–2.25 times.
- With Node 27, the ratios were about the same: a vector of strings of ASCII was
  read in 0.23–0.86 times the time of the vector of tables, and one with a
  character of 2 bytes in every tenth string, from 100 strings, in 0.51–0.56
  times.

Layouts, read every string, with the ends' time and each layout's ratio to it:

| Strings                                                      |    ends | ends, run decoded once | ends, run if first is ASCII | ends as a Uint32Array | length before each string | table of one string each |
| ------------------------------------------------------------ | ------: | ---------------------: | --------------------------: | --------------------: | ------------------------: | -----------------------: |
| 10 × 8 chars of ASCII                                        |  280 ns |                  0.73× |                       0.96× |                 1.09× |                     1.01× |                    1.03× |
| 10 × 16 chars of ASCII                                       |  407 ns |                  0.45× |                       0.66× |                 1.07× |                     1.02× |                    1.05× |
| 10 × 256 chars of ASCII                                      | 1.08 µs |                  0.27× |                       0.40× |                 1.02× |                     0.99× |                    1.01× |
| 10 × 16 chars, two of 2 bytes                                | 1.49 µs |                  1.19× |                       1.12× |                 1.02× |                     1.00× |                    1.00× |
| 10 × 16 chars, every tenth string one of 2 bytes             |  513 ns |                  1.43× |                       1.60× |                 1.03× |                     0.97× |                    1.02× |
| 10 × 16 chars, every string but the first one of 2 bytes     | 1.34 µs |                  1.21× |                       1.26× |                 1.02× |                     1.00× |                    1.01× |
| 10 × 8 chars of 3 bytes                                      | 1.93 µs |                  1.13× |                       1.13× |                 1.01× |                     1.03× |                    1.01× |
| 10 × 256 chars of 3 bytes                                    | 3.06 µs |                  1.66× |                       1.10× |                 1.00× |                     0.99× |                    0.99× |
| 100 × 8 chars of ASCII                                       | 2.41 µs |                  0.34× |                       0.37× |                 1.01× |                     1.00× |                    1.07× |
| 100 × 16 chars of ASCII                                      | 3.76 µs |                  0.17× |                       0.19× |                 1.00× |                     1.00× |                    1.04× |
| 100 × 256 chars of ASCII                                     | 10.0 µs |                  0.16× |                       0.17× |                 1.00× |                     1.00× |                    1.01× |
| 100 × 16 chars, two of 2 bytes                               | 14.4 µs |                  1.10× |                       1.00× |                 1.00× |                     0.99× |                    0.99× |
| 100 × 16 chars, every tenth string one of 2 bytes            | 4.82 µs |                  1.14× |                       1.17× |                 1.01× |                     1.00× |                    1.02× |
| 100 × 16 chars, every string but the first one of 2 bytes    | 13.8 µs |                  1.11× |                       1.12× |                 1.01× |                     1.01× |                    1.02× |
| 100 × 8 chars of 3 bytes                                     | 18.8 µs |                  1.04× |                       1.02× |                 1.00× |                     1.03× |                    1.01× |
| 100 × 256 chars of 3 bytes                                   | 30.2 µs |                  1.63× |                       1.01× |                 0.99× |                     0.99× |                    0.99× |
| 10,000 × 8 chars of ASCII                                    |  236 µs |                  0.29× |                       0.29× |                 0.99× |                     0.99× |                    1.07× |
| 10,000 × 16 chars of ASCII                                   |  371 µs |                  0.14× |                       0.14× |                 1.00× |                     1.00× |                    1.04× |
| 10,000 × 256 chars of ASCII                                  | 1.02 ms |                  0.12× |                       0.13× |                 1.00× |                     1.01× |                    1.04× |
| 10,000 × 16 chars, two of 2 bytes                            | 1.43 ms |                  1.10× |                       0.99× |                 1.00× |                     1.01× |                    1.01× |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |  482 µs |                  1.12× |                       1.12× |                 0.99× |                     1.00× |                    1.02× |
| 10,000 × 16 chars, every string but the first one of 2 bytes | 1.39 ms |                  1.10× |                       1.11× |                 1.00× |                     1.00× |                    1.02× |
| 10,000 × 8 chars of 3 bytes                                  | 1.86 ms |                  1.03× |                       1.00× |                 1.00× |                     1.02× |                    1.00× |
| 10,000 × 256 chars of 3 bytes                                | 3.00 ms |                  1.61× |                       1.00× |                 1.01× |                     1.00× |                    1.00× |

Layouts, read the last string:

| Strings                                                      |    ends | ends as a Uint32Array | length before each string | table of one string each |
| ------------------------------------------------------------ | ------: | --------------------: | ------------------------: | -----------------------: |
| 10 × 8 chars of ASCII                                        | 66.0 ns |                 1.33× |                     1.14× |                    1.03× |
| 10 × 16 chars of ASCII                                       | 79.8 ns |                 1.27× |                     1.10× |                    1.01× |
| 10 × 256 chars of ASCII                                      |  144 ns |                 1.14× |                     1.05× |                    1.00× |
| 10 × 16 chars, two of 2 bytes                                |  181 ns |                 1.13× |                     1.02× |                    1.01× |
| 10 × 16 chars, every tenth string one of 2 bytes             |  171 ns |                 1.13× |                     1.06× |                    1.00× |
| 10 × 16 chars, every string but the first one of 2 bytes     |  171 ns |                 1.14× |                     1.06× |                    1.01× |
| 10 × 8 chars of 3 bytes                                      |  227 ns |                 1.08× |                     1.03× |                    1.01× |
| 10 × 256 chars of 3 bytes                                    |  335 ns |                 1.06× |                     1.01× |                    1.00× |
| 100 × 8 chars of ASCII                                       | 66.7 ns |                 1.33× |                     3.63× |                    1.01× |
| 100 × 16 chars of ASCII                                      | 80.2 ns |                 1.28× |                     3.17× |                    0.99× |
| 100 × 256 chars of ASCII                                     |  142 ns |                 1.15× |                     2.20× |                    1.02× |
| 100 × 16 chars, two of 2 bytes                               |  178 ns |                 1.14× |                     2.01× |                    1.02× |
| 100 × 16 chars, every tenth string one of 2 bytes            |  175 ns |                 1.12× |                     2.00× |                    1.01× |
| 100 × 16 chars, every string but the first one of 2 bytes    |  172 ns |                 1.13× |                     2.03× |                    1.03× |
| 100 × 8 chars of 3 bytes                                     |  222 ns |                 1.10× |                     1.76× |                    1.00× |
| 100 × 256 chars of 3 bytes                                   |  332 ns |                 1.06× |                     1.49× |                    1.00× |
| 10,000 × 8 chars of ASCII                                    | 67.8 ns |                 1.34× |                      154× |                    1.02× |
| 10,000 × 16 chars of ASCII                                   | 81.9 ns |                 1.27× |                      142× |                    1.01× |
| 10,000 × 256 chars of ASCII                                  |  148 ns |                 1.17× |                      255× |                    1.01× |
| 10,000 × 16 chars, two of 2 bytes                            |  183 ns |                 1.14× |                     72.7× |                    1.01× |
| 10,000 × 16 chars, every tenth string one of 2 bytes         |  179 ns |                 1.13× |                      110× |                    1.02× |
| 10,000 × 16 chars, every string but the first one of 2 bytes |  178 ns |                 1.13× |                     67.4× |                    1.01× |
| 10,000 × 8 chars of 3 bytes                                  |  233 ns |                 1.09× |                     77.7× |                    0.99× |
| 10,000 × 256 chars of 3 bytes                                |  346 ns |                 1.07× |                      194× |                    1.00× |

- Every layout is written within 4% of the ends' time, but for the ends as a
  `Uint32Array`, at 0.94–1.00 times, which writes them through the typed array.
- A length before each string reads every string as fast as the ends, but finds
  the last only by reading the lengths before it: 1.01–1.14 times as long for 10
  strings, and 67–255 times for 10,000.
- The ends as a `Uint32Array` take 1.06–1.34 times as long to find a string,
  which is the typed array's construction, and pad the ends to 4 bytes.
- Decoding the strings as one run reads lists of ASCII in 0.12–0.73 times the
  time, and only the ends lay the strings out as one run. Decoding a run outside
  ASCII, and then each string, takes 1.03–1.66 times as long, and doing so after
  a first string of ASCII 0.99–1.12 times from 100 strings, and 1.10–1.26
  for 10. Lists with a string outside ASCII in every tenth take 1.12–1.60 times
  as long either way, which is why `getStringVector()` slices the strings of
  ASCII from a run that isn't all ASCII, and starts a run after two strings of
  ASCII in a row.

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

One run of each command on 2026-12-11, of `main` at e7e36534, on an Apple M2 Pro
with 32 GB in macOS 27.0.1, with Node 26.13.0 and with Node 27.0.0-alpha. Other
processes kept the 1-minute load average at 1.8 to 2.1 on the 10 cores. The
table gives each group's median round, as benk reports, with the ratio of **in
place** to **builders**. The A/A copies of **builders** were within 0.95 to 1.10
times their variants with Node 26, but for the padded document of 1,000 rows, at
1.46 times, and within 0.97 to 1.06 times with Node 27.

| Shape                                      | builders, Node 26 | in place, Node 26 | builders, Node 27 | in place, Node 27 |
| ------------------------------------------ | ----------------: | ----------------: | ----------------: | ----------------: |
| chain of 10 tables                         |           1.95 µs |   2.25 µs (1.15×) |           2.07 µs |   2.34 µs (1.13×) |
| chain of 200 tables                        |           34.2 µs |   38.0 µs (1.11×) |           36.6 µs |   39.8 µs (1.09×) |
| chain of 400 tables                        |           68.5 µs |   72.8 µs (1.06×) |           70.6 µs |   76.2 µs (1.08×) |
| deep tree (depth 12, fanout 2)             |            906 µs |    786 µs (0.87×) |            803 µs |    751 µs (0.94×) |
| wide tree (depth 4, fanout 10)             |           1.40 ms |   1.16 ms (0.83×) |           1.19 ms |   1.13 ms (0.95×) |
| vector of 5,000 tables of a string         |            867 µs |    818 µs (0.94×) |            890 µs |    830 µs (0.93×) |
| padded nesting of depth 1                  |           28.2 µs |   28.4 µs (1.01×) |           27.3 µs |   27.3 µs (1.00×) |
| padded nesting of depth 10                 |           27.6 µs |   28.0 µs (1.02×) |           28.4 µs |   27.7 µs (0.97×) |
| padded nesting of depth 100                |           34.4 µs |   36.8 µs (1.07×) |           34.3 µs |   36.1 µs (1.05×) |
| padded nesting of depth 400                |           58.2 µs |   64.2 µs (1.10×) |           56.2 µs |   62.5 µs (1.11×) |
| table of 1,000 uint8 arrays of 63 B        |           53.6 µs |   53.1 µs (0.99×) |           50.0 µs |   50.2 µs (1.00×) |
| table of 1,000 uint8 arrays of 255 B       |           57.7 µs |   57.8 µs (1.00×) |           52.4 µs |   52.3 µs (1.00×) |
| table of 100 int16 arrays of 1,000         |           12.8 µs |   11.5 µs (0.90×) |           11.7 µs |   11.7 µs (1.00×) |
| table of 100 float64 arrays of 1,000       |           35.3 µs |   35.6 µs (1.01×) |           33.8 µs |   33.3 µs (0.99×) |
| table of 2,000 strings of 63 B             |            276 µs |    275 µs (1.00×) |            289 µs |    289 µs (1.00×) |
| table of 2,000 strings of 64 B             |            228 µs |    229 µs (1.01×) |            242 µs |    242 µs (1.00×) |
| table of 2,000 strings of 255 B            |            273 µs |    277 µs (1.02×) |            287 µs |    285 µs (0.99×) |
| table of 2,000 strings of 256 B            |            271 µs |    271 µs (1.00×) |            284 µs |    285 µs (1.00×) |
| padded document of 1,000 rows              |           1.34 µs |   1.63 µs (1.22×) |           1.18 µs |   1.21 µs (1.02×) |
| table of 16 strings of 8 B                 |            811 ns |    848 ns (1.05×) |            826 ns |    858 ns (1.04×) |
| table of 100 strings of 8 B                |           4.02 µs |   4.07 µs (1.01×) |           4.07 µs |   4.12 µs (1.01×) |
| table of 20,000 strings of 8 B             |            781 µs |    784 µs (1.00×) |            776 µs |    782 µs (1.01×) |
| vector of 5,000 tables of 32 B             |            586 µs |    520 µs (0.89×) |            577 µs |    500 µs (0.87×) |
| vector of 1,000 tables of 512 B            |            109 µs |   90.8 µs (0.84×) |            104 µs |   87.2 µs (0.84×) |
| table of 20,000 uint32s                    |            240 µs |    238 µs (0.99×) |            231 µs |    230 µs (1.00×) |
| rejected vector of 2,000 tables of 1,000 B |           34.6 µs |   24.7 µs (0.71×) |           31.3 µs |   21.3 µs (0.68×) |
| vector of 8 records, interleaved           |           1.76 µs |   1.77 µs (1.01×) |           1.71 µs |   1.66 µs (0.97×) |
| record after an abandoned builder          |            395 ns |    437 ns (1.11×) |            395 ns |    414 ns (1.05×) |
| table of 100 int32s held as doubles        |           1.60 µs |   1.62 µs (1.01×) |           1.54 µs |   1.56 µs (1.01×) |
| vector of 100,000 tables of a uint32       |           5.21 ms |   2.05 ms (0.39×) |           8.53 ms |   2.33 ms (0.27×) |

- Recording the items of a vector in place takes 0.84 to 0.94 times the time of
  a builder for each, for vectors of 1,000 and 5,000 tables, and 0.39 times for
  100,000 tables of a `uint32`, 0.27 times with Node 27. The trees take 0.83 to
  0.95 times.
- A chain of tables nested one in the next takes 1.06 to 1.15 times as long in
  place, and the padded nesting of depth 100 and 400 1.05 to 1.11 times.
- Tables of arrays, and of strings of 63 bytes or more, in a root of one field
  take as long either way, within 2%, but for the `int16` arrays with Node 26,
  at 0.90 times, whose A/A copy was at 0.95 times.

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

On 2026-12-11, of `main` at e7e36534, on an Apple M2 Pro in Node 26.13.0, in two
processes, at a load of 1.8 to 2.1, with Node 27.0.0-alpha's two processes in
parentheses. A third process of each, without `--no-heap`, counted the bytes:

- Reads of required fields took as long in every kind of table, 0.97 to 1.00
  times `Plain`'s, with an A/A of 0.99 to 1.01 (0.99 to 1.04, with an A/A of
  0.99 to 1.00): their getters are the same code. Node 27 read the 64 tables in
  188 to 196 ns, against 425 to 434 ns.
- A present optional `z`, and a `z` that version 2 appended, took 1.08 to 1.10
  times a required `z` (1.04 to 1.12), for the comparison with 0 or the version,
  and allocated nothing. With the `NaN` default, which JavaScript loads as a
  global, it took 1.35 to 1.39 times (1.54 to 1.56), and allocated a heap number
  of 12 bytes for each `z`: V8 boxes a double that merges with another type, as
  it did for the first prototype's getter, which returned `number | undefined`.
  So a scalar that may be missing reads as a literal default. An absent `z` took
  0.81 to 0.82 times (0.97), and one missing from version 1, found from the
  version alone, 0.45 times (0.60 to 0.61).
- A `z` that the nested table's second revision appended took 1.26 to 1.27 times
  (1.24 to 1.29), for the read of the first field's offset, and allocated no
  more than the required `z`, and one missing from the first revision 0.90 to
  0.92 times (0.93 to 0.94).
- Constructing a message that checks a range of versions took as long as one
  that checks its own, 1.03 to 1.05 times the time of one without a version
  against 1.03 times (1.01 to 1.02 against 1.00).
- Writing `Optional` with both optional fields present took as long as writing
  `Full`, whose fields are required, 2.46 to 2.50 times against 2.39 to 2.47
  times `Plain` (2.64 to 2.65 against 2.65 to 2.68), and with both absent 1.07
  to 1.08 times `Plain` (1.06 to 1.07), for their offsets and checks. `Ranged`
  wrote as fast as `Exact`, 1.10 to 1.12 times against 1.11 times (1.10 to 1.11
  against 1.13 to 1.15).

## Reporting

`yarn bench:report` prints the Markdown tables of a suite of another language,
whose harness times its variants as benk does: interleaved, in an order that
rotates, with an A/A copy of each group's first variant. The harness writes
every round as JSON, and the reporter compares them with benk's
`groupResultOf()`, as benk compares its own rounds, so that each language's
tables follow the TypeScript suite's rules. Go's suites write their rounds so,
as `go/benchmarks/README.md` describes.

```sh
uptime
yarn bench:report -- <command> [arguments...]
yarn bench:report [--processes n] [--out dir] -- <command> [arguments...]
yarn bench:report <run.json>...
```

The first two run the command in 5 processes, or `--processes`, one after
another, each with `--json <path>` added to its arguments. The command's own
output goes to stderr, and the tables to stdout. `--out` keeps the runs in a
directory, and a temporary one keeps them otherwise, whose path the reporter
prints. The last reports runs that were written before.

A process has one placement of the code and the heap, which all of its rounds
share, so its rounds, and its A/A copy, can't show how a ratio varies between
processes. On 2026-12-13, Go's and C#'s comparisons ran in four processes each:
within a process, the A/A copy's median round was within about 1% of its
variant's. Between processes, a ratio moved by a median of 2.8% in Go and 1.6%
in C#, by more than 5% for 29 of 99 ratios in Go and 14 of 121 in C#, and by up
to 19% and 73%. So the reporter runs several processes, and gives each ratio's
range over them, as benk's `--processes` does.

For each first variant of a suite's groups, it prints three tables:

1. Each variant's time per call, by the round that its group leads with, the
   median over the processes, and its ratio to the first variant's, the median
   of the processes' ratios. A group leads with its fastest round where every
   call takes under 1 µs and allocates under 1 KiB, and with its median round
   otherwise, as the comparison's [Method](#method) describes. With 2 processes,
   which have no median, the ratio is the first process's.
2. The range of each ratio over the processes, or with one process, a 95%
   interval of it from the process's rounds.
3. The bytes that a call allocates in the first process, and the allocations
   that ask for them, where the harness counts them.

After the tables, notes name each variant whose rounds fell into two modes, or
took longer at one position of the round, in a process, and each process whose
group led with the other round.

A run is a JSON object of these fields, which `benchmarks/report/runs.ts` types:

| Field                                          | What it has                                                                                                           |
| ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `schema`                                       | 1, which changes when a field does.                                                                                   |
| `suite`                                        | The suite's name, such as `comparison`.                                                                               |
| `runtime`                                      | The language's runtime, its `name`, `version`, `platform`, `arch` and `cpus`.                                         |
| `options`                                      | The `rounds` that the run asked for, at least, its `warmupRounds`, and its `sampleTime`, of a round, in milliseconds. |
| `load`                                         | The machine's load, as `uptime` prints it, before the first group and after the last.                                 |
| `groups`                                       | Each group's rounds, as benk's `RecordedGroup`: its `name` and its `variants`, the first variant first.               |
| `groups[].variants[]`                          | A variant's `name`, `aa` for the first variant's A/A copy, `repetitions`, `samples` in nanoseconds and `positions`.   |
| `groups[].variants[].heapBytes`, `allocations` | The bytes and the allocations of a call, where the harness counts them.                                               |
