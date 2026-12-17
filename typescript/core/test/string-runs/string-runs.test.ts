import { Worker } from 'node:worker_threads';
import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { SCALAR_VALUES } from '../conformance/arbitraries.ts';
import type {
    FieldDescription,
    LayoutDescription,
    NestedTable,
    TableDescription
} from '../conformance/description.ts';
import { buildTable } from '../conformance/tables.ts';
import {
    Labeled,
    Names,
    NarrowLabeled,
    NarrowRuns,
    NarrowTags,
    Nested,
    Runs,
    Shelf,
    ShortRuns,
    ShortTags,
    type LabeledFields,
    type NamesFields,
    type NestedFields,
    type PageFields,
    type RunsFields,
    type SectionFields
} from './generated/string-runs.ts';

// The code generated from string-runs.tafla, whose `serialize()` encodes a
// message's strings once, into the runtime's string scratch, and copies
// them into the table, a run of strings that follow one another at a time.
// It must write the bytes that `TableBuilder` writes by hand, and that
// `serializeInto()` writes, which counts each string and then encodes it.

/** Units of 1 to 4 bytes of UTF-8, and lone surrogates, which take 3 */
const UNITS = ['a', 'é', '€', '😀', '\ud800', '\udc00'];

/**
 * Strings of any units: empty, short, and longer than the 32 units up to
 * which the runtime encodes a string a unit at a time
 */
const STRINGS: fc.Arbitrary<string> = fc.oneof(
    fc.string({ unit: fc.constantFrom(...UNITS), maxLength: 8 }),
    fc.string({ unit: fc.constantFrom(...UNITS), maxLength: 80 }),
    fc.string({ unit: 'binary' }),
    fc.string({ unit: 'grapheme' })
);

const RUNS: fc.Arbitrary<RunsFields> = fc.record({
    first: STRINGS,
    second: fc.option(STRINGS, { nil: undefined }),
    third: STRINGS,
    keys: fc.array(SCALAR_VALUES.uint32, { maxLength: 4 }),
    last: STRINGS,
    values: fc.array(fc.double(), { maxLength: 4 })
});

const NAMES: fc.Arbitrary<NamesFields> = fc.record({
    given: STRINGS,
    family: STRINGS,
    id: SCALAR_VALUES.uint32,
    title: fc.option(STRINGS, { nil: undefined })
});

const LABELED: fc.Arbitrary<LabeledFields> = fc.record({
    id: SCALAR_VALUES.uint32,
    weight: fc.double(),
    label: STRINGS
});

interface RunsMessage {
    name: string;
    serialize: (fields: RunsFields) => Uint8Array;
    serializeInto: (fields: RunsFields, bytes: Uint8Array) => Uint8Array;
    layout: LayoutDescription;
    version?: number;
}

/** The messages of the fields of `Runs`, in each offset type */
const RUNS_MESSAGES: RunsMessage[] = [
    {
        name: 'Runs',
        serialize: fields => Runs.serialize(fields),
        serializeInto: (fields, bytes) => Runs.serializeInto(fields, bytes),
        layout: { sized: false, versioned: false, offsetType: 'uint32' }
    },
    {
        name: 'NarrowRuns',
        serialize: fields => NarrowRuns.serialize(fields),
        serializeInto: (fields, bytes) => NarrowRuns.serializeInto(fields, bytes),
        layout: { sized: true, versioned: false, offsetType: 'uint8' }
    },
    {
        name: 'ShortRuns',
        serialize: fields => ShortRuns.serialize(fields),
        serializeInto: (fields, bytes) => ShortRuns.serializeInto(fields, bytes),
        layout: { sized: false, versioned: true, offsetType: 'uint16' },
        version: 3
    }
];

const DEFAULT_LAYOUT: LayoutDescription = {
    sized: false,
    versioned: false,
    offsetType: 'uint32'
};

function stringField(value: string | undefined): FieldDescription {
    return value == null ? { type: 'absent' } : { type: 'string', value };
}

function describeRuns({ layout, version }: RunsMessage, fields: RunsFields): TableDescription {
    const table: TableDescription = {
        layout,
        fields: [
            stringField(fields.first),
            stringField(fields.second),
            stringField(fields.third),
            { type: 'uint32[]', value: Array.from(fields.keys) },
            stringField(fields.last),
            { type: 'float64[]', value: Array.from(fields.values, jsonOf) }
        ]
    };

    return version == null ? table : { ...table, version };
}

function describeNames(fields: NamesFields): TableDescription {
    return {
        layout: DEFAULT_LAYOUT,
        fields: [
            stringField(fields.given),
            stringField(fields.family),
            { type: 'uint32', value: fields.id },
            stringField(fields.title)
        ]
    };
}

function describeLabeled(
    fields: LabeledFields,
    layout: LayoutDescription = DEFAULT_LAYOUT
): TableDescription {
    return {
        layout,
        fields: [
            { type: 'uint32', value: fields.id },
            { type: 'float64', value: jsonOf(fields.weight) },
            stringField(fields.label)
        ]
    };
}

/** A float64 as the conformance suite's descriptions hold it */
function jsonOf(value: number): number | string {
    if (Number.isNaN(value)) {
        return 'NaN';
    }
    if (Object.is(value, -0)) {
        return '-0';
    }

    return Number.isFinite(value) ? value : String(value);
}

/**
 * The bytes that `write` returns, or the error that it throws, by its class
 * and its message
 */
function outcomeOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write();
    } catch (error) {
        return error instanceof Error
            ? `${error.constructor.name}: ${error.message}`
            : String(error);
    }
}

/** The class of the error in an outcome, or the bytes */
function classOf(outcome: Uint8Array | string): Uint8Array | string {
    return typeof outcome === 'string' ? outcome.replace(/:.*/s, '') : outcome;
}

/** Bytes that aren't zero, longer than any table of these tests */
function room(): Uint8Array {
    return new Uint8Array(400_000).fill(0xaa);
}

describe.each(RUNS_MESSAGES)('$name', message => {
    it.prop([RUNS])(
        'should write the bytes that TableBuilder writes, and that serializeInto() writes, or throw as they do for a table too long for its offsets',
        fields => {
            const written = outcomeOf(() => message.serialize(fields));
            const counted = outcomeOf(() => message.serializeInto(fields, room()));
            const byHand = outcomeOf(() => buildTable(describeRuns(message, fields)).bytes());

            // The same error as the serializer that counts its strings
            expect(written).toStrictEqual(counted);
            expect(classOf(written)).toStrictEqual(classOf(byHand));
        }
    );

    it.each([0, 1, 2, 3, 4, 5, 6, 7])(
        'should pad the arrays after strings that shift them by %i bytes',
        shift => {
            const fields: RunsFields = {
                first: 'a'.repeat(shift),
                second: undefined,
                third: '',
                keys: [1, 0xffff_ffff],
                last: 'é'.repeat(shift),
                values: [-0, 1.5]
            };

            expect(message.serialize(fields)).toStrictEqual(
                buildTable(describeRuns(message, fields)).bytes()
            );
        }
    );
});

describe('Names', () => {
    it.prop([NAMES])('should write the bytes that TableBuilder writes', fields => {
        expect(Names.serialize(fields)).toStrictEqual(buildTable(describeNames(fields)).bytes());
        expect(Names.serialize(fields)).toStrictEqual(Names.serializeInto(fields, room()));
    });

    it.prop([NAMES])('should read back its fields', fields => {
        const names = new Names(Names.serialize(fields));
        const wellFormed = (string: string): string => string.toWellFormed();

        expect(names.given()).toBe(wellFormed(fields.given));
        expect(names.family()).toBe(wellFormed(fields.family));
        expect(names.id()).toBe(fields.id);
        expect(names.title()).toBe(fields.title == null ? undefined : wellFormed(fields.title));
    });
});

describe('Labeled', () => {
    it.prop([LABELED])('should write the bytes that TableBuilder writes', fields => {
        expect(Labeled.serialize(fields)).toStrictEqual(
            buildTable(describeLabeled(fields)).bytes()
        );
        expect(Labeled.serialize(fields)).toStrictEqual(Labeled.serializeInto(fields, room()));
    });
});

describe('NarrowLabeled', () => {
    it.prop([LABELED])(
        'should write the bytes that TableBuilder writes, or throw as serializeInto() does for a table too long for uint8 offsets',
        fields => {
            const layout: LayoutDescription = {
                sized: false,
                versioned: false,
                offsetType: 'uint8'
            };
            const written = outcomeOf(() => NarrowLabeled.serialize(fields));
            const counted = outcomeOf(() => NarrowLabeled.serializeInto(fields, room()));
            const byHand = outcomeOf(() => buildTable(describeLabeled(fields, layout)).bytes());

            expect(written).toStrictEqual(counted);
            expect(classOf(written)).toStrictEqual(classOf(byHand));
        }
    );
});

// The scratch keeps up to 64 KiB, and has room for 3 bytes for each UTF-16
// code unit of the strings, their counts, and a character more. Strings that
// may need more are counted and then encoded, as before.
describe('strings around the room that the string scratch keeps', () => {
    /** A string of `units` code units, of copies of `unit` */
    const stringOf = (unit: string, units: number): string =>
        unit.repeat(Math.ceil(units / unit.length)).slice(0, units);

    // 21,840 units and the counts of Names take 64 KiB of room, and 21,842
    // units and the count of Labeled 2 bytes less
    const AROUND = [21_838, 21_839, 21_840, 21_841, 21_842, 21_843, 21_844];

    describe.each(UNITS)('of %j', unit => {
        it.each(AROUND)('should write a Labeled of %i units', units => {
            const fields: LabeledFields = { id: 7, weight: -0, label: stringOf(unit, units) };

            expect(Labeled.serialize(fields)).toStrictEqual(Labeled.serializeInto(fields, room()));
        });

        it.each(AROUND)('should write a Names of %i units in all', units => {
            const fields: NamesFields = {
                given: stringOf(unit, 5),
                family: stringOf(unit, units - 5),
                id: 7,
                title: ''
            };

            expect(Names.serialize(fields)).toStrictEqual(Names.serializeInto(fields, room()));
        });
    });

    it.prop([fc.constantFrom(...UNITS), fc.integer({ min: 0, max: 24_000 }), STRINGS])(
        'should write strings of any length, as the scratch grows to hold them',
        (unit, units, last) => {
            const fields: RunsFields = {
                first: stringOf(unit, units),
                second: last,
                third: '',
                keys: [1],
                last,
                values: [1.5]
            };

            expect(Runs.serialize(fields)).toStrictEqual(Runs.serializeInto(fields, room()));
        }
    );

    it('should throw BuildError for strings in the scratch that make a table too long for uint16 offsets, as serializeInto() does', () => {
        // 21,000 units of 3 bytes fit in the scratch, and 2,600 more bytes
        // of float64s make the table longer than 65,535 bytes
        const fields: RunsFields = {
            first: '€'.repeat(21_000),
            second: undefined,
            third: '',
            keys: [],
            last: '',
            values: new Array<number>(325).fill(1.5)
        };

        const written = outcomeOf(() => ShortRuns.serialize(fields));
        expect(written).toMatch(
            /^BuildError: The table's fields make it \d+ bytes, too long for uint16 offsets$/
        );
        expect(written).toStrictEqual(outcomeOf(() => ShortRuns.serializeInto(fields, room())));
    });
});

// A getter of the fields that `serialize()` is given can serialize another
// message while the scratch holds the strings of the first
describe('fields whose getters serialize another message', () => {
    /** Serializes other messages, whose strings take the scratch */
    const serializeOthers = (other: RunsFields): void => {
        Runs.serialize(other);
        Labeled.serialize({ id: 1, weight: 1, label: other.first });
        Names.serialize({ given: other.last, family: other.third, id: 1, title: other.second });
    };

    const RUNS_KEYS = ['first', 'second', 'third', 'keys', 'last', 'values'] as const;

    describe.each(RUNS_MESSAGES)('$name', message => {
        it.prop([RUNS, RUNS, fc.subarray([...RUNS_KEYS])])(
            'should write the bytes of plain fields, or throw as they do',
            (fields, other, keys) => {
                const reentrant = { ...fields };
                for (const key of keys) {
                    Object.defineProperty(reentrant, key, {
                        enumerable: true,
                        get() {
                            serializeOthers(other);
                            return fields[key];
                        }
                    });
                }

                expect(outcomeOf(() => message.serialize(reentrant))).toStrictEqual(
                    outcomeOf(() => message.serialize(fields))
                );
            }
        );
    });

    it.prop([RUNS, RUNS, RUNS])(
        'should write the bytes of plain fields when a getter serializes a message whose own getter serializes another',
        (fields, other, innermost) => {
            let written: Uint8Array | undefined;
            const inner = {
                ...other,
                get keys() {
                    Runs.serialize(innermost);
                    return other.keys;
                }
            };
            const outer = {
                ...fields,
                get values() {
                    written = Runs.serialize(inner);
                    return fields.values;
                }
            };

            expect(Runs.serialize(outer)).toStrictEqual(Runs.serialize(fields));
            expect(written).toStrictEqual(Runs.serialize(other));
        }
    );

    it.prop([LABELED, RUNS, fc.subarray(['id', 'weight', 'label'] as const)])(
        'should write the bytes of plain fields of a message that is written whole',
        (fields, other, keys) => {
            const reentrant = { ...fields };
            for (const key of keys) {
                Object.defineProperty(reentrant, key, {
                    enumerable: true,
                    get() {
                        serializeOthers(other);
                        return fields[key];
                    }
                });
            }

            expect(Labeled.serialize(reentrant)).toStrictEqual(Labeled.serialize(fields));
        }
    );

    it.prop([RUNS, RUNS])('should write the next message after a getter threw', (fields, next) => {
        const failing = {
            ...fields,
            get keys(): number[] {
                throw new TypeError('No keys');
            }
        };

        expect(() => Runs.serialize(failing)).toThrow(new TypeError('No keys'));
        expect(Runs.serialize(next)).toStrictEqual(Runs.serializeInto(next, room()));
    });
});

// The strings of nested tables, of the items of vectors of tables, and
// vectors of strings, which `serialize()` has its sizer encode into the
// scratch, after the message's own strings, as it adds them, until one may
// need more room than the scratch keeps. Its writer copies them, in the
// same order, while the scratch still holds them.
describe('strings in tables and vectors', () => {
    const PAGE: fc.Arbitrary<PageFields> = fc.record({
        heading: STRINGS,
        words: fc.array(STRINGS, { maxLength: 4 }),
        note: fc.option(STRINGS, { nil: undefined }),
        sections: fc.array(fc.record({ text: STRINGS }), { maxLength: 3 }),
        aliases: fc.option(fc.array(STRINGS, { maxLength: 3 }), { nil: undefined })
    });

    const NESTED: fc.Arbitrary<NestedFields> = fc.record({
        title: STRINGS,
        tags: fc.array(STRINGS, { maxLength: 4 }),
        page: PAGE,
        pages: fc.array(PAGE, { maxLength: 3 }),
        id: SCALAR_VALUES.uint32
    });

    /** A string of `units` code units, of copies of `unit` */
    const stringOf = (unit: string, units: number): string =>
        unit.repeat(Math.ceil(units / unit.length)).slice(0, units);

    function describeSection(fields: SectionFields): NestedTable {
        return {
            from: 'builder',
            table: { layout: DEFAULT_LAYOUT, fields: [stringField(fields.text)] }
        };
    }

    function describePage(fields: PageFields): NestedTable {
        return {
            from: 'builder',
            table: {
                layout: DEFAULT_LAYOUT,
                fields: [
                    stringField(fields.heading),
                    { type: 'string[]', value: Array.from(fields.words) },
                    stringField(fields.note),
                    { type: 'vector', items: fields.sections.map(describeSection) },
                    fields.aliases == null
                        ? { type: 'absent' }
                        : { type: 'string[]', value: Array.from(fields.aliases) }
                ]
            }
        };
    }

    function describeNested(fields: NestedFields): TableDescription {
        return {
            layout: DEFAULT_LAYOUT,
            fields: [
                stringField(fields.title),
                { type: 'string[]', value: Array.from(fields.tags) },
                { type: 'table', ...describePage(fields.page), alignment: 1 },
                { type: 'vector', items: fields.pages.map(describePage) },
                { type: 'uint32', value: fields.id }
            ]
        };
    }

    function describeShelf(pages: PageFields[]): TableDescription {
        return {
            layout: DEFAULT_LAYOUT,
            fields: [{ type: 'vector', items: pages.map(describePage) }]
        };
    }

    /** A page of one heading */
    const pageOf = (heading: string): PageFields => ({ heading, words: [], sections: [] });

    /** A page of a vector of `words` */
    const pageOfWords = (words: string[]): PageFields => ({ heading: '', words, sections: [] });

    it.prop([NESTED])(
        'should write the bytes that TableBuilder writes, and that serializeInto() writes',
        fields => {
            const written = Nested.serialize(fields);

            expect(written).toStrictEqual(buildTable(describeNested(fields)).bytes());
            expect(written).toStrictEqual(Nested.serializeInto(fields, room()));
        }
    );

    it.prop([fc.array(PAGE, { maxLength: 4 })])(
        'should write the bytes of a message without strings of its own',
        pages => {
            const written = Shelf.serialize({ pages });

            expect(written).toStrictEqual(buildTable(describeShelf(pages)).bytes());
            expect(written).toStrictEqual(Shelf.serializeInto({ pages }, room()));
        }
    );

    it.prop([fc.array(STRINGS, { maxLength: 8 }), SCALAR_VALUES.uint32])(
        'should write a vector of strings in a table of uint16 offsets, and in a sized one of uint8 offsets, or throw as serializeInto() does',
        (tags, id) => {
            expect(outcomeOf(() => ShortTags.serialize({ tags, id }))).toStrictEqual(
                outcomeOf(() => ShortTags.serializeInto({ tags, id }, room()))
            );
            expect(outcomeOf(() => NarrowTags.serialize({ tags }))).toStrictEqual(
                outcomeOf(() => NarrowTags.serializeInto({ tags }, room()))
            );
        }
    );

    it('should write a vector of no strings, and of empty strings', () => {
        for (const tags of [[], [''], ['', '']]) {
            const fields: NestedFields = {
                title: '',
                tags,
                page: { heading: '', words: tags, sections: [] },
                pages: [],
                id: 1
            };

            expect(Nested.serialize(fields)).toStrictEqual(
                buildTable(describeNested(fields)).bytes()
            );
        }
    });

    // The scratch keeps 64 KiB. The strings around it are around a third of
    // it, for room of 3 bytes a unit, and around it in the units' own bytes.
    describe.each(UNITS)('of %j around the room that the scratch keeps', unit => {
        const bytes = new TextEncoder().encode(unit.toWellFormed()).length / unit.length;
        const around = [0x1_0000 / 3, 0x1_0000 / bytes].flatMap(middle =>
            Array.from({ length: 13 }, (_, i) => Math.floor(middle) - 30 + 5 * i)
        );

        it.each(around)('should write a nested vector of %i units after others', units => {
            const pages = [
                pageOfWords(['x'.repeat(10)]),
                pageOfWords([stringOf(unit, units - 10), stringOf(unit, 10)]),
                pageOfWords(['y'])
            ];

            expect(Shelf.serialize({ pages })).toStrictEqual(
                Shelf.serializeInto({ pages }, room())
            );
        });

        it.each(around)('should write a vector of strings of %i units in all', units => {
            const fields: NestedFields = {
                title: 'title',
                tags: ['tag', stringOf(unit, units - 10), stringOf(unit, 10)],
                page: { heading: 'heading', words: ['after'], sections: [{ text: 'last' }] },
                pages: [],
                id: 1
            };

            expect(Nested.serialize(fields)).toStrictEqual(Nested.serializeInto(fields, room()));
        });
    });

    it.prop([
        fc.array(
            fc.record({
                unit: fc.constantFrom(...UNITS),
                units: fc.integer({ min: 0, max: 6000 })
            }),
            { maxLength: 40 }
        )
    ])(
        'should write vectors of strings past the room that the scratch keeps, as the sizer counts them',
        headings => {
            const pages = headings.map(({ unit, units }) => ({
                heading: stringOf(unit, units),
                words: [stringOf(unit, units >> 1)],
                sections: [{ text: unit }]
            }));

            expect(Shelf.serialize({ pages })).toStrictEqual(
                Shelf.serializeInto({ pages }, room())
            );
        }
    );

    it('should keep the vectors encoded before the scratch grows', async () => {
        const worker = new Worker(new URL('fresh-scratch.ts', import.meta.url));
        const [nested, nestedInto, shelf, shelfInto] = await new Promise<Uint8Array[]>(
            (resolve, reject) => {
                worker.once('message', resolve);
                worker.once('error', reject);
            }
        );
        await worker.terminate();

        expect(nested).toStrictEqual(nestedInto);
        expect(shelf).toStrictEqual(shelfInto);
    });

    // The most code units of 3 bytes that a table of uint16 offsets holds,
    // and one more, which the scratch has room for
    it.each([
        [[21_841], false],
        [[21_842], true],
        [[10_920, 10_920], false],
        [[10_921, 10_920], true]
    ])(
        'should write a vector of strings of %j units at the limit of uint16 offsets, or throw BuildError past it, as serializeInto() does',
        (units, tooLong) => {
            const fields = { tags: units.map(count => '€'.repeat(count)), id: 1 };

            const written = outcomeOf(() => ShortTags.serialize(fields));
            if (tooLong) {
                expect(written).toMatch(
                    /^BuildError: The table's fields make it \d+ bytes, too long for uint16 offsets$/
                );
            }
            expect(written).toStrictEqual(outcomeOf(() => ShortTags.serializeInto(fields, room())));
        }
    );

    it('should throw TypeError for a string that is null, as serializeInto() does', () => {
        const pages = [pageOf('a'), pageOf(null as unknown as string)];
        const tags = ['a', null as unknown as string];

        expect(classOf(outcomeOf(() => Shelf.serialize({ pages })))).toBe('TypeError');
        expect(classOf(outcomeOf(() => Shelf.serializeInto({ pages }, room())))).toBe('TypeError');
        expect(classOf(outcomeOf(() => ShortTags.serialize({ tags, id: 1 })))).toBe('TypeError');
        expect(classOf(outcomeOf(() => ShortTags.serializeInto({ tags, id: 1 }, room())))).toBe(
            'TypeError'
        );
    });

    const PAGE_KEYS = ['heading', 'words', 'note', 'sections'] as const;

    it.prop([NESTED, NESTED, RUNS, fc.subarray([...PAGE_KEYS])])(
        'should write the bytes of plain fields when a getter of a nested table serializes other messages',
        (fields, other, runs, keys) => {
            const reentrant = (page: PageFields): PageFields => {
                const fieldsOfPage = { ...page };
                for (const key of keys) {
                    Object.defineProperty(fieldsOfPage, key, {
                        enumerable: true,
                        get() {
                            Nested.serialize(other);
                            Shelf.serialize({ pages: other.pages });
                            Runs.serialize(runs);
                            return page[key];
                        }
                    });
                }

                return fieldsOfPage;
            };
            const nested: NestedFields = {
                ...fields,
                page: reentrant(fields.page),
                pages: fields.pages.map(reentrant)
            };

            expect(Nested.serialize(nested)).toStrictEqual(Nested.serialize(fields));
            expect(Shelf.serialize({ pages: nested.pages })).toStrictEqual(
                Shelf.serialize({ pages: fields.pages })
            );
        }
    );

    it.prop([NESTED, NESTED])(
        'should write the next message after a getter of a nested table threw',
        (fields, next) => {
            const failing: NestedFields = {
                ...fields,
                page: {
                    ...fields.page,
                    get sections(): SectionFields[] {
                        throw new TypeError('No sections');
                    }
                }
            };

            expect(() => Nested.serialize(failing)).toThrow(new TypeError('No sections'));
            expect(Nested.serialize(next)).toStrictEqual(Nested.serializeInto(next, room()));
        }
    );

    /**
     * `fields` whose getter of `key` returns `sized` on its first read, as
     * the sizer adds it, and `written` on the others, as the writer sets it.
     * The sizer reads a field that may be left out twice when it's there.
     */
    function changing<T extends object, K extends keyof T>(
        fields: T,
        key: K,
        sized: T[K],
        written: T[K]
    ): T {
        const sizedReads = sized == null ? 1 : 2;
        const optional = sized == null || written == null;
        let reads = 0;
        const changed = { ...fields };
        Object.defineProperty(changed, key, {
            enumerable: true,
            get: () => (reads++ < (optional ? sizedReads : 1) ? sized : written)
        });

        return changed;
    }

    /**
     * Expects `serialize()` to write what `serializeInto()` writes, or throw
     * as it does, given the fields that `make()` returns for each, whose
     * getters may return other values for the writer than for the sizer.
     * `serializeInto()` writes forward into bytes with room for the most
     * that the fields first read can take, so where the writer's fields
     * take other bytes than the sizer counted, and `serialize()` throws for
     * them, it writes them, as long as they fit. What it writes is the
     * table of the fields that the writer reads, `seen`.
     */
    function expectAsSerializeInto(make: () => NestedFields, seen: NestedFields): void {
        const written = outcomeOf(() => Nested.serialize(make()));
        const into = outcomeOf(() => Nested.serializeInto(make(), room()));
        if (typeof into !== 'string') {
            expect(into).toStrictEqual(Nested.serialize(seen));
        }
        if (typeof written === 'string' && typeof into !== 'string') {
            expect(['RangeError', 'BuildError']).toContain(classOf(written));
            return;
        }

        expect(written).toStrictEqual(into);
    }

    it('should write the vector that its getter returns for the writer, of more strings, or throw, as serializeInto() does', () => {
        const fields = { title: 't', tags: [], page: pageOf(''), pages: [], id: 1 };

        expectAsSerializeInto(() => changing<NestedFields, 'tags'>(fields, 'tags', [], ['aa']), {
            ...fields,
            tags: ['aa']
        });
    });

    it('should write the vectors that getters return for the writer, of fewer strings and a longer string, or throw, as serializeInto() does', () => {
        const fields = { title: 't', tags: [], page: pageOf(''), pages: [], id: 1 };

        expectAsSerializeInto(
            () =>
                changing<NestedFields, 'tags'>(
                    { ...fields, page: changing(fields.page, 'heading', '', 'x'.repeat(15)) },
                    'tags',
                    ['a', 'b', 'c'],
                    []
                ),
            { ...fields, page: { ...fields.page, heading: 'x'.repeat(15) } }
        );
    });

    it.prop([NESTED, fc.array(STRINGS, { maxLength: 4 }), fc.array(STRINGS, { maxLength: 4 })])(
        'should write the vectors that getters return for the writer, or throw, as serializeInto() does',
        (fields, tags, words) => {
            expectAsSerializeInto(
                () =>
                    changing(
                        { ...fields, page: changing(fields.page, 'words', words, ['other']) },
                        'tags',
                        tags,
                        ['a', 'b']
                    ),
                { ...fields, tags: ['a', 'b'], page: { ...fields.page, words: ['other'] } }
            );
        }
    );

    const OPTIONAL_VECTORS = fc.option(fc.array(STRINGS, { maxLength: 3 }), { nil: undefined });

    it.prop([NESTED, OPTIONAL_VECTORS, OPTIONAL_VECTORS])(
        'should write what serializeInto() writes, or throw as it does, when the getter of a vector that may be left out returns it for one pass and not the other',
        (fields, sized, written) => {
            expectAsSerializeInto(
                () => ({
                    ...fields,
                    page: changing(fields.page, 'aliases', sized, written),
                    pages: [changing(pageOf('a'), 'aliases', written, sized), ...fields.pages]
                }),
                {
                    ...fields,
                    page: { ...fields.page, aliases: written },
                    pages: [{ ...pageOf('a'), aliases: sized }, ...fields.pages]
                }
            );
        }
    );

    // A vector that's left out for the writer, after the sizer encoded it,
    // mustn't move the vectors after it into the wrong fields
    it('should keep the vectors after one that a getter leaves out for the writer in their own fields', () => {
        const make = (): NestedFields => ({
            title: 't',
            tags: [],
            page: pageOf(''),
            pages: [
                changing(pageOfWords(['W1']), 'aliases', undefined, ['XXXXX']),
                changing(pageOfWords(['WORDS']), 'aliases', ['ALIAS'], undefined)
            ],
            id: 1
        });

        const pages = new Nested(Nested.serialize(make())).pages();
        expect(pages.get(0).words().get(0)).toBe('W1');
        expect(pages.get(0).aliases()?.get(0)).toBe('XXXXX');
        expect(pages.get(1).words().get(0)).toBe('WORDS');
        expect(pages.get(1).aliases()).toBeUndefined();
        expectAsSerializeInto(make, {
            ...make(),
            pages: [
                { ...pageOfWords(['W1']), aliases: ['XXXXX'] },
                { ...pageOfWords(['WORDS']), aliases: undefined }
            ]
        });
    });

    const VECTOR_GETTERS = ['tags', 'page', 'pages'] as const;

    it.prop([NESTED, NESTED, fc.subarray([...VECTOR_GETTERS], { minLength: 1 })])(
        'should write the bytes of plain fields when a getter serializes other messages only as the writer reads it, after vectors were copied',
        (fields, other, keys) => {
            /** `page` whose `words` serialize `other` on their second read */
            const reentrantPage = (page: PageFields): PageFields => {
                let reads = 0;
                return {
                    ...page,
                    get words(): readonly string[] {
                        if (reads++ === 1) {
                            Nested.serialize(other);
                            Shelf.serialize({ pages: other.pages });
                        }
                        return page.words;
                    }
                };
            };
            let tagReads = 0;
            const nested: NestedFields = {
                ...fields,
                page: keys.includes('page') ? reentrantPage(fields.page) : fields.page,
                pages: keys.includes('pages') ? fields.pages.map(reentrantPage) : fields.pages,
                get tags(): readonly string[] {
                    if (keys.includes('tags') && tagReads++ === 1) {
                        Nested.serialize(other);
                    }
                    return fields.tags;
                }
            };

            expect(Nested.serialize(nested)).toStrictEqual(Nested.serializeInto(fields, room()));
        }
    );

    it.prop([fc.array(OPTIONAL_VECTORS, { maxLength: 6 })])(
        'should write vectors of strings that may be left out, among others',
        aliases => {
            const pages = aliases.map((value, i) => ({
                ...pageOfWords([String(i)]),
                aliases: value
            }));

            expect(Shelf.serialize({ pages })).toStrictEqual(
                buildTable(describeShelf(pages)).bytes()
            );
        }
    );
});
