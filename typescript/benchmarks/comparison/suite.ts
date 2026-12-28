import { bench, type Group } from '@snovader/benk';
import type { Codec, SeriesWorkload, Workload } from './codecs/codec.ts';
import { separateBuilders, tafla } from './codecs/tafla.ts';
import { sumItem, writeItems, type ItemAccess } from './item-access.ts';
import {
    documentInput,
    documentNumbers,
    listInput,
    seriesListInput,
    DOCUMENT_ROWS,
    LIST_ITEMS,
    RECORD,
    SAMPLE,
    type DocumentInput,
    type DocumentOutput,
    type ItemInput,
    type ListInput,
    type SeriesListInput
} from './workloads.ts';

/** The vector of nested tables, and the same vector with narrow offsets */
const VECTOR = `vector of ${LIST_ITEMS} nested tables`;
const NARROW_VECTOR = `${VECTOR}, narrow offsets`;

/**
 * The vectors of series, by the name of their rows: the one whose items
 * aren't padded, and the one that the schema declares `(aligned)`
 */
const SERIES_VECTORS: Array<
    [string, (codec: Codec) => SeriesWorkload | undefined]
> = [
    [`vector of ${LIST_ITEMS} series`, codec => codec.seriesList],
    [
        `vector of ${LIST_ITEMS} series, aligned`,
        codec => codec.alignedSeriesList
    ]
];

/**
 * Runs every workload through every codec with benk, reads the items of
 * tafla's vector and array of structs with each of `accesses`, and writes
 * tafla's nested tables in place and with separate builders. Then prints
 * each codec's encoded sizes, and what it does with a truncated document,
 * in the process that prints the tables. `args` are benk's command-line
 * options.
 */
export async function runSuite(
    codecs: Codec[],
    accesses: ItemAccess[],
    args: string[]
): Promise<void> {
    const documents = DOCUMENT_ROWS.map(documentInput);
    const list = listInput(LIST_ITEMS);
    const series = seriesListInput(LIST_ITEMS);

    checkRoundTrips(codecs, documents, list);
    checkSeries(codecs, series);
    checkItemAccess(accesses, list);
    checkNestedWrites(documents, list);

    const groups = suiteGroups(codecs, accesses, documents, list, series);

    await bench(groups, {
        args,
        after: print => {
            printSizes(codecs, documents, list, print);
            printSeriesSizes(codecs, series, print);
            printTruncation(codecs, documents[documents.length - 1], print);
        }
    });
}

/**
 * The groups of every workload and way of reading items, and then the
 * nested writes. The groups with typed-array inputs come first, since
 * `number[]` inputs change the type feedback of the code they share. The
 * nested writes come after them, appended to the suite's groups, and both of
 * their variants run the builder's code with that feedback.
 */
function suiteGroups(
    codecs: Codec[],
    accesses: ItemAccess[],
    documents: DocumentInput[],
    list: ListInput,
    series: SeriesListInput
): Group[] {
    return [
        ...workloadGroups(codecs, 'record', c => c.record, RECORD),
        ...documents.flatMap((input, i) => [
            ...workloadGroups(
                codecs,
                `document of ${DOCUMENT_ROWS[i]} rows`,
                c => c.document,
                input
            ),
            group(
                `document of ${DOCUMENT_ROWS[i]} rows: sum a column per element`,
                codecs,
                codec => {
                    const bytes = codec.document.serialize(input);
                    return () => codec.document.sumA(bytes);
                }
            )
        ]),
        reusedBytesGroup(
            codecs,
            `document of ${DOCUMENT_ROWS[DOCUMENT_ROWS.length - 1]} rows: serialize into reused bytes`,
            documents[documents.length - 1]
        ),
        ...workloadGroups(codecs, VECTOR, c => c.list, list),
        ...narrowListGroups(codecs, list),
        ...seriesGroups(codecs, series),
        ...workloadGroups(
            codecs,
            `array of ${LIST_ITEMS} structs`,
            c => c.structs,
            list
        ),
        ...accessGroups(accesses, list),
        ...workloadGroups(codecs, 'fixed-size record', c => c.sample, SAMPLE),
        ...documents.map((input, i) =>
            serializeGroup(
                codecs,
                `document of ${DOCUMENT_ROWS[i]} rows: serialize number[]`,
                c => c.document,
                documentNumbers(input)
            )
        ),
        ...nestedWriteGroups(documents, list)
    ];
}

/**
 * tafla's document and vector of nested tables, written in place, as the
 * tafla codec writes them, which every ratio compares with, and with a
 * separate builder for each nested table. Each variant has a callback of its
 * own, so that the two writes don't share a call site.
 */
function nestedWriteGroups(
    documents: DocumentInput[],
    list: ListInput
): Group[] {
    return [
        ...documents.map((input, i) => ({
            name: `nested writes: document of ${DOCUMENT_ROWS[i].toLocaleString('en-US')} rows`,
            variants: [
                {
                    name: 'in place',
                    run: () => tafla.document.serialize(input)
                },
                {
                    name: 'separate builders',
                    run: () => separateBuilders.document(input)
                }
            ]
        })),
        {
            name: `nested writes: vector of ${LIST_ITEMS} nested tables`,
            variants: [
                { name: 'in place', run: () => tafla.list.serialize(list) },
                {
                    name: 'separate builders',
                    run: () => separateBuilders.list(list)
                }
            ]
        }
    ];
}

/**
 * The vector of nested tables with narrow offsets, written and read by the
 * codecs that have it, which is tafla-gen's alone: the values of the vector
 * before it, in items of uint8 offsets in a table of uint16 offsets
 */
function narrowListGroups(codecs: Codec[], list: ListInput): Group[] {
    const narrow = codecs.flatMap(({ name, narrowList }) =>
        narrowList == null ? [] : [{ name, workload: narrowList }]
    );

    return [
        group(`${NARROW_VECTOR}: serialize`, narrow, ({ workload }) => {
            return () => workload.serialize(list);
        }),
        group(`${NARROW_VECTOR}: deserialize`, narrow, ({ workload }) => {
            const bytes = workload.serialize(list);

            return () => workload.deserialize(bytes);
        })
    ];
}

/**
 * Each vector of series, written and read by the codecs that have it, which
 * is tafla-gen's alone: every field of every series, then the array of the
 * last series, and then the arrays of them all, each summed
 */
function seriesGroups(codecs: Codec[], input: SeriesListInput): Group[] {
    return SERIES_VECTORS.flatMap(([name, select]) => {
        const workloads = seriesWorkloads(codecs, select);

        return [
            group(`${name}: serialize`, workloads, ({ workload }) => {
                return () => workload.serialize(input);
            }),
            group(`${name}: deserialize`, workloads, ({ workload }) => {
                const bytes = workload.serialize(input);

                return () => workload.deserialize(bytes);
            }),
            group(
                `${name}: read the last item's array`,
                workloads,
                ({ workload }) => {
                    const bytes = workload.serialize(input);

                    return () => workload.sumLast(bytes);
                }
            ),
            group(
                `${name}: sum every item's array`,
                workloads,
                ({ workload }) => {
                    const bytes = workload.serialize(input);

                    return () => workload.sumEvery(bytes);
                }
            )
        ];
    });
}

/** The codecs that have the vector of series that `select` chooses */
function seriesWorkloads(
    codecs: Codec[],
    select: (codec: Codec) => SeriesWorkload | undefined
): Array<{ name: string; workload: SeriesWorkload }> {
    return codecs.flatMap(codec => {
        const workload = select(codec);

        return workload == null ? [] : [{ name: codec.name, workload }];
    });
}

function workloadGroups<I, O>(
    codecs: Codec[],
    name: string,
    select: (codec: Codec) => Workload<I, O>,
    input: I
): Group[] {
    return [
        serializeGroup(codecs, `${name}: serialize`, select, input),
        group(`${name}: deserialize`, codecs, codec => {
            const workload = select(codec);
            const bytes = workload.serialize(input);

            return () => workload.deserialize(bytes);
        })
    ];
}

function serializeGroup<I, O>(
    codecs: Codec[],
    name: string,
    select: (codec: Codec) => Workload<I, O>,
    input: I
): Group {
    return group(name, codecs, codec => {
        const workload = select(codec);
        return () => workload.serialize(input);
    });
}

/**
 * Writes a document into bytes kept between calls, with each codec that can:
 * tafla-gen into bytes that are made once, as long as its table, and
 * msgpackr into the buffer that its `Packr` reuses
 */
function reusedBytesGroup(
    codecs: Codec[],
    name: string,
    input: DocumentInput
): Group {
    const variants = codecs.flatMap(({ name, document }) => {
        const { serializeInto } = document;
        if (serializeInto == null) {
            return [];
        }

        const bytes = new Uint8Array(document.serialize(input).length);
        return [{ name, run: () => serializeInto(input, bytes) }];
    });

    return { name, variants };
}

/**
 * Reads the last item of the vector of nested tables and of the array of
 * structs, which a reader can find without reading the others, and sums
 * every item, in tafla's bytes
 */
function accessGroups(accesses: ItemAccess[], list: ListInput): Group[] {
    const { tables, narrowTables, structs } = writeItems(list);
    const array = `array of ${LIST_ITEMS} structs`;

    return [
        group(`${VECTOR}: read the last item`, accesses, access => {
            return () => access.lastTable(tables);
        }),
        group(`${VECTOR}: sum every item`, accesses, access => {
            return () => access.everyTable(tables);
        }),
        ...narrowAccessGroups(accesses, narrowTables),
        group(`${array}: read the last item`, accesses, access => {
            return () => access.lastStruct(structs);
        }),
        group(`${array}: sum every item`, accesses, access => {
            return () => access.everyStruct(structs);
        })
    ];
}

/**
 * The same two reads of the vector with narrow offsets, by the accesses that
 * read it, which is tafla-gen's getters alone
 */
function narrowAccessGroups(
    accesses: ItemAccess[],
    bytes: Uint8Array
): Group[] {
    const narrow = accesses.flatMap(
        ({ name, lastNarrowTable, everyNarrowTable }) =>
            lastNarrowTable == null || everyNarrowTable == null
                ? []
                : [{ name, last: lastNarrowTable, every: everyNarrowTable }]
    );

    return [
        group(`${NARROW_VECTOR}: read the last item`, narrow, ({ last }) => {
            return () => last(bytes);
        }),
        group(`${NARROW_VECTOR}: sum every item`, narrow, ({ every }) => {
            return () => every(bytes);
        })
    ];
}

/** A group of a variant for each codec, or each other way of reading */
function group<T extends { name: string }>(
    name: string,
    readers: T[],
    createRun: (reader: T) => () => unknown
): Group {
    return {
        name,
        variants: readers.map(reader => ({
            name: reader.name,
            run: createRun(reader)
        }))
    };
}

function printSizes(
    codecs: Codec[],
    documents: DocumentInput[],
    list: ReturnType<typeof listInput>,
    print: (line: string) => void
): void {
    const columns = [
        'record',
        ...DOCUMENT_ROWS.map(rows => `doc ${rows}`),
        'vector',
        'structs',
        'fixed'
    ];

    print(
        `\nEncoded size (bytes)\n  ${''.padEnd(16)} ${columns.map(c => c.padStart(11)).join('')}`
    );
    for (const codec of codecs) {
        const sizes = [
            codec.record.serialize(RECORD).length,
            ...documents.map(input => codec.document.serialize(input).length),
            codec.list.serialize(list).length,
            codec.structs.serialize(list).length,
            codec.sample.serialize(SAMPLE).length
        ];

        print(
            `  ${codec.name.padEnd(16)} ${sizes.map(size => String(size).padStart(11)).join('')}`
        );
    }

    for (const { name, narrowList } of codecs) {
        if (narrowList != null) {
            print(
                `  ${name.padEnd(16)} ${String(narrowList.serialize(list).length).padStart(11)}  the vector with narrow offsets`
            );
        }
    }
}

function printSeriesSizes(
    codecs: Codec[],
    input: SeriesListInput,
    print: (line: string) => void
): void {
    for (const [name, select] of SERIES_VECTORS) {
        for (const { name: codec, workload } of seriesWorkloads(
            codecs,
            select
        )) {
            print(
                `  ${codec.padEnd(16)} ${String(workload.serialize(input).length).padStart(11)}  the ${name}`
            );
        }
    }
}

/**
 * Decodes copies of a document cut short, as a dropped connection would leave
 * it. A copy, since a view could read on into the full bytes.
 */
function printTruncation(
    codecs: Codec[],
    input: DocumentInput,
    print: (line: string) => void
): void {
    print(`\nTruncated document of ${input.a.length} rows: deserialize()`);
    for (const codec of codecs) {
        const bytes = codec.document.serialize(input);
        for (const length of [bytes.length >> 1, 24]) {
            const outcome = describeOutcome(
                () => codec.document.deserialize(bytes.slice(0, length)),
                input.a.length
            );
            print(
                `  ${codec.name.padEnd(16)} ${String(length).padStart(7)} B  ${outcome}`
            );
        }
    }
}

function describeOutcome(decode: () => DocumentOutput, length: number): string {
    try {
        const { a } = decode();
        return `returned ${a?.length ?? 0} of ${length} values`;
    } catch (error) {
        const { name, message } = error as Error;
        return `threw ${name}: ${message.slice(0, 50)}`;
    }
}

/**
 * Checks that every codec reads back what it wrote, so that none is timed
 * while it skips or corrupts part of the work.
 */
function checkRoundTrips(
    codecs: Codec[],
    documents: DocumentInput[],
    list: ReturnType<typeof listInput>
): void {
    for (const codec of codecs) {
        assertEqual(
            codec.name,
            'record',
            codec.record.deserialize(codec.record.serialize(RECORD)),
            RECORD
        );

        for (const document of documents) {
            for (const input of [document, documentNumbers(document)]) {
                const output = codec.document.deserialize(
                    codec.document.serialize(input)
                );
                assertDocument(codec.name, input, output);
            }

            const { serializeInto } = codec.document;
            if (serializeInto != null) {
                // Longer bytes than the table, of other contents
                const length = codec.document.serialize(document).length;
                const bytes = new Uint8Array(length + 64).fill(0xff);
                const output = codec.document.deserialize(
                    serializeInto(document, bytes)
                );
                assertDocument(codec.name, document, output);
            }
        }

        assertEqual(
            codec.name,
            'list',
            codec.list.deserialize(codec.list.serialize(list)),
            list
        );
        const { narrowList } = codec;
        if (narrowList != null) {
            assertEqual(
                codec.name,
                'list with narrow offsets',
                narrowList.deserialize(narrowList.serialize(list)),
                list
            );
        }
        assertEqual(
            codec.name,
            'structs',
            codec.structs.deserialize(codec.structs.serialize(list)),
            list
        );
        assertEqual(
            codec.name,
            'sample',
            codec.sample.deserialize(codec.sample.serialize(SAMPLE)),
            SAMPLE
        );
    }
}

/**
 * Checks that each vector of series reads back what was written, and that
 * its sums are those of the input's values, which are exact. The bytes are
 * new, so they're aligned in memory, as the aligned vector's arrays then are.
 */
function checkSeries(codecs: Codec[], input: SeriesListInput): void {
    const { series } = input;
    const last = sumOf(series[series.length - 1].values);
    let every = 0;
    for (const { values } of series) {
        every += sumOf(values);
    }

    for (const [name, select] of SERIES_VECTORS) {
        for (const { name: codec, workload } of seriesWorkloads(
            codecs,
            select
        )) {
            const bytes = workload.serialize(input);
            assertEqual(codec, name, workload.deserialize(bytes), input);

            const sums = [workload.sumLast(bytes), workload.sumEvery(bytes)];
            if (!Object.is(sums[0], last) || !Object.is(sums[1], every)) {
                throw new Error(
                    `${codec} didn't sum the ${name}: ${sums.join(', ')}`
                );
            }
        }
    }
}

function sumOf(values: Float64Array): number {
    let sum = 0;
    for (const value of values) {
        sum += value;
    }

    return sum;
}

/** Checks that every access reads the items' float32s, and sums them alike */
function checkItemAccess(accesses: ItemAccess[], list: ListInput): void {
    const { tables, narrowTables, structs } = writeItems(list);
    const last = sumItem(list.items[list.items.length - 1]);
    let every = 0;
    for (const item of list.items) {
        every += sumItem(item);
    }

    for (const access of accesses) {
        // An access that doesn't read the vector with narrow offsets sums
        // nothing of it to compare
        const sums = [
            access.lastTable(tables),
            access.everyTable(tables),
            access.lastStruct(structs),
            access.everyStruct(structs),
            access.lastNarrowTable?.(narrowTables) ?? last,
            access.everyNarrowTable?.(narrowTables) ?? every
        ];
        const expected = [last, every, last, every, last, every];

        if (!sums.every((sum, i) => Object.is(sum, expected[i]))) {
            throw new Error(
                `${access.name} didn't sum the items: ${sums.join(', ')}`
            );
        }
    }
}

/**
 * Checks that the separate builders write the same bytes as tafla's writes
 * in place, and that tafla reads the inputs back from those bytes, so that
 * neither is timed while it skips or corrupts part of the work
 */
function checkNestedWrites(documents: DocumentInput[], list: ListInput): void {
    for (const input of documents) {
        const inPlace = tafla.document.serialize(input);
        assertBytes('document', separateBuilders.document(input), inPlace);
        assertDocument('tafla', input, tafla.document.deserialize(inPlace));
    }

    const inPlace = tafla.list.serialize(list);
    assertBytes('list', separateBuilders.list(list), inPlace);
    assertItems(tafla.list.deserialize(inPlace).items, list.items);
}

function assertBytes(
    name: string,
    actual: Uint8Array,
    expected: Uint8Array
): void {
    const valid =
        actual.length === expected.length &&
        actual.every((byte, i) => byte === expected[i]);

    if (!valid) {
        throw new Error(
            `The separate builders didn't write the bytes of the ${name} that tafla writes in place`
        );
    }
}

/** Checks the items' float32s by their bits, in order */
function assertItems(actual: ItemInput[], expected: ItemInput[]): void {
    const valid =
        actual.length === expected.length &&
        expected.every(
            ({ value, first, second }, i) =>
                Object.is(actual[i].value, value) &&
                Object.is(actual[i].first, first) &&
                Object.is(actual[i].second, second)
        );

    if (!valid) {
        throw new Error("tafla didn't read back the list's items");
    }
}

function assertDocument(
    codec: string,
    input: DocumentInput,
    output: DocumentOutput
): void {
    assertEqual(codec, 'document', headerOf(output), headerOf(input));
    assertColumn(codec, 'keys', output.keys, input.keys);
    assertColumn(codec, 'a', output.a, input.a);
    assertColumn(codec, 'b', output.b, input.b);
}

/** The document's fields other than its columns */
function headerOf({
    x,
    y,
    name,
    base
}: DocumentInput | DocumentOutput): Omit<DocumentOutput, 'keys' | 'a' | 'b'> {
    return { x, y, name, base };
}

function assertColumn(
    codec: string,
    name: string,
    actual: Float32Array | Uint32Array,
    expected: ArrayLike<number>
): void {
    const TypedArray = actual.constructor as Float32ArrayConstructor;
    const valid =
        actual.length === expected.length &&
        TypedArray.from(expected).every((value, i) =>
            Object.is(value, actual[i])
        );

    if (!valid) {
        throw new Error(`${codec} didn't read back column ${name}`);
    }
}

function assertEqual(
    codec: string,
    name: string,
    actual: object,
    expected: object
): void {
    // Keys in a fixed order, and bigints as strings
    const stringify = (value: object): string =>
        JSON.stringify(value, (_, v: unknown) =>
            typeof v === 'bigint' ? String(v) : v
        );

    if (stringify(actual) !== stringify(expected)) {
        throw new Error(
            `${codec} didn't read back the ${name}: ${stringify(actual)}`
        );
    }
}
