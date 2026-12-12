import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { SCALAR_VALUES } from '../conformance/arbitraries.ts';
import type {
    FieldDescription,
    LayoutDescription,
    TableDescription
} from '../conformance/description.ts';
import { buildTable } from '../conformance/tables.ts';
import {
    Labeled,
    Names,
    NarrowLabeled,
    NarrowRuns,
    Runs,
    ShortRuns,
    type LabeledFields,
    type NamesFields,
    type RunsFields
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

    it('should throw RangeError for strings in the scratch that make a table too long for uint16 offsets, as serializeInto() does', () => {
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
            /^RangeError: The table's fields make it \d+ bytes, too long for uint16 offsets$/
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
