import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { MAX_TABLE_SCRATCH_BYTES } from 'tafla';
import { SCALAR_VALUES } from '../conformance/arbitraries.ts';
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

// The `serializeBorrowed()` that tafla-gen generates writes a message into
// the runtime's table scratch, with room for the most bytes that it can
// take, and lends the table. It must lend the bytes that `serialize()`
// writes, and throw what it throws, with room below, at and above the
// scratch's, and leave the bytes that it lent as they were while other
// messages are written into new bytes.

/** Units of 1 to 4 bytes of UTF-8, and lone surrogates, which take 3 */
const UNITS = ['a', 'é', '€', '😀', '\ud800', '\udc00'];

const STRINGS: fc.Arbitrary<string> = fc.oneof(
    fc.string({ unit: fc.constantFrom(...UNITS), maxLength: 8 }),
    fc.string({ unit: fc.constantFrom(...UNITS), maxLength: 80 }),
    fc.string({ unit: 'binary' })
);

const RUNS: fc.Arbitrary<RunsFields> = fc.record({
    first: STRINGS,
    second: fc.option(STRINGS, { nil: undefined }),
    third: STRINGS,
    keys: fc.array(SCALAR_VALUES.uint32, { maxLength: 4 }),
    last: STRINGS,
    values: fc.array(fc.double(), { maxLength: 4 })
});

const LABELED: fc.Arbitrary<LabeledFields> = fc.record({
    id: SCALAR_VALUES.uint32,
    weight: fc.double(),
    label: STRINGS
});

interface Message<Fields> {
    serialize(fields: Fields): Uint8Array;
    serializeBorrowed(fields: Fields): Uint8Array;
}

/** The messages of the fields of `Runs`, in each offset type */
const RUNS_MESSAGES: Array<[string, Message<RunsFields>]> = [
    ['Runs', Runs],
    ['NarrowRuns', NarrowRuns],
    ['ShortRuns', ShortRuns]
];

/**
 * The bytes that `write` returns, copied, or the error that it throws, by
 * its class and its message
 */
function outcomeOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write().slice();
    } catch (error) {
        return error instanceof Error
            ? `${error.constructor.name}: ${error.message}`
            : String(error);
    }
}

/** A string of `units` code units, of copies of `unit` */
function stringOf(unit: string, units: number): string {
    return unit.repeat(Math.ceil(units / unit.length)).slice(0, units);
}

describe.each(RUNS_MESSAGES)('%s', (_, message) => {
    it.prop([RUNS])(
        'should lend the bytes that serialize() writes, or throw as it does for a table too long for its offsets',
        fields => {
            expect(outcomeOf(() => message.serializeBorrowed(fields))).toStrictEqual(
                outcomeOf(() => message.serialize(fields))
            );
        }
    );
});

describe.each([
    ['Labeled', Labeled],
    ['NarrowLabeled', NarrowLabeled]
] as const)('%s, written whole', (_, message: Message<LabeledFields>) => {
    it.prop([LABELED])(
        'should lend the bytes that serialize() writes, or throw as it does for a table too long for its offsets',
        fields => {
            expect(outcomeOf(() => message.serializeBorrowed(fields))).toStrictEqual(
                outcomeOf(() => message.serialize(fields))
            );
        }
    );
});

// A message's room is its fields' fixed bytes, 3 bytes for each UTF-16 code
// unit of its strings, and 4 bytes more. Above 64 KiB, it's written into
// new bytes.
describe('messages around the room that the scratch has', () => {
    // Labeled's room is 32 bytes and 3 for each unit of its label, which
    // has room for 21,834 units, and Names's 36 bytes and 3 for each unit of
    // its strings, which have room for 21,833 units
    const LABELS = [21_832, 21_833, 21_834, 21_835, 21_836];
    const NAMES = [21_831, 21_832, 21_833, 21_834, 21_835];

    describe.each(UNITS)('of %j', unit => {
        it.each(LABELS)('should lend a Labeled of %i units as serialize() writes it', units => {
            const fields: LabeledFields = { id: 7, weight: -0, label: stringOf(unit, units) };

            expect(Labeled.serializeBorrowed(fields).slice()).toStrictEqual(
                Labeled.serialize(fields)
            );
        });

        it.each(NAMES)('should lend a Names of %i units in all as serialize() writes it', units => {
            const fields: NamesFields = {
                given: stringOf(unit, 5),
                family: stringOf(unit, units - 5),
                id: 7,
                title: ''
            };

            expect(Names.serializeBorrowed(fields).slice()).toStrictEqual(Names.serialize(fields));
        });
    });

    it('should have room for a Labeled of 21,834 units of 3 bytes, and write one more into new bytes', () => {
        const fields: LabeledFields = { id: 7, weight: 1, label: '€'.repeat(21_834) };
        const lent = Labeled.serializeBorrowed(fields);
        const longer = Labeled.serializeBorrowed({ ...fields, label: `${fields.label}€` });

        expect(lent.buffer.byteLength).toBe(MAX_TABLE_SCRATCH_BYTES);
        expect(longer.buffer.byteLength).toBe(longer.length);
        expect(longer).toStrictEqual(Labeled.serialize({ ...fields, label: `${fields.label}€` }));
    });

    it.prop([fc.constantFrom(...UNITS), fc.integer({ min: 0, max: 24_000 }), STRINGS])(
        'should lend strings of any length, as the scratch grows to hold them',
        (unit, units, last) => {
            const fields: RunsFields = {
                first: stringOf(unit, units),
                second: last,
                third: '',
                keys: [1],
                last,
                values: [1.5]
            };

            expect(Runs.serializeBorrowed(fields).slice()).toStrictEqual(Runs.serialize(fields));
        }
    );

    // A message's room is longer than its table, so a table of uint16
    // offsets that's too long for them is written into new bytes
    it('should throw RangeError for strings that make a table too long for uint16 offsets, as serialize() does', () => {
        // 21,000 units of 3 bytes and 2,600 bytes of float64s make the
        // table longer than 65,535 bytes
        const fields: RunsFields = {
            first: '€'.repeat(21_000),
            second: undefined,
            third: '',
            keys: [],
            last: '',
            values: new Array<number>(325).fill(1.5)
        };

        const lent = outcomeOf(() => ShortRuns.serializeBorrowed(fields));
        expect(lent).toMatch(
            /^RangeError: The table's fields make it \d+ bytes, too long for uint16 offsets$/
        );
        expect(lent).toStrictEqual(outcomeOf(() => ShortRuns.serialize(fields)));
    });
});

describe('the bytes lent', () => {
    it.prop([RUNS, RUNS, LABELED])(
        'should stay as they were while other messages are written into new bytes and into the caller’s',
        (fields, other, labeled) => {
            const lent = Runs.serializeBorrowed(fields);
            const copy = lent.slice();

            Runs.serialize(other);
            Runs.serializeInto(other, new Uint8Array(100_000));
            Labeled.serialize(labeled);
            Names.serialize({ given: other.first, family: other.last, id: 1, title: undefined });

            expect(lent).toStrictEqual(copy);
        }
    );

    it.prop([RUNS, RUNS])(
        'should be written over by the next serializeBorrowed() of any message',
        (fields, other) => {
            const lent = Runs.serializeBorrowed(fields);
            const next = Labeled.serializeBorrowed({ id: 1, weight: 1, label: other.first });

            expect(next.buffer).toBe(lent.buffer);
        }
    );
});

// A getter of the fields that `serializeBorrowed()` is given can write
// another message into the table scratch while it's rented
describe('fields whose getters write another message', () => {
    const RUNS_KEYS = ['first', 'second', 'third', 'keys', 'last', 'values'] as const;

    it.prop([RUNS, RUNS, fc.subarray([...RUNS_KEYS], { minLength: 1 })])(
        'should lend the bytes of plain fields, and the other message its own',
        (fields, other, keys) => {
            const lentByGetters: Uint8Array[] = [];
            const reentrant = { ...fields };
            for (const key of keys) {
                Object.defineProperty(reentrant, key, {
                    enumerable: true,
                    get() {
                        lentByGetters.push(Runs.serializeBorrowed(other).slice());
                        Labeled.serializeBorrowed({ id: 1, weight: 1, label: other.first });
                        return fields[key];
                    }
                });
            }

            expect(outcomeOf(() => Runs.serializeBorrowed(reentrant))).toStrictEqual(
                outcomeOf(() => Runs.serialize(fields))
            );
            for (const lent of lentByGetters) {
                expect(lent).toStrictEqual(Runs.serialize(other));
            }
        }
    );

    it.prop([LABELED, LABELED])(
        'should lend the bytes of plain fields of a message that is written whole',
        (fields, other) => {
            const reentrant = {
                ...fields,
                get weight() {
                    Labeled.serializeBorrowed(other);
                    return fields.weight;
                }
            };

            expect(Labeled.serializeBorrowed(reentrant).slice()).toStrictEqual(
                Labeled.serialize(fields)
            );
        }
    );

    it.prop([RUNS, RUNS])('should lend the next message after a getter threw', (fields, next) => {
        const failing = {
            ...fields,
            get keys(): number[] {
                throw new TypeError('No keys');
            }
        };

        expect(() => Runs.serializeBorrowed(failing)).toThrow(new TypeError('No keys'));
        expect(Runs.serializeBorrowed(next).slice()).toStrictEqual(Runs.serialize(next));
    });

    it('should throw RangeError for a string that grows after its room was added up', () => {
        let reads = 0;
        const growing: RunsFields = {
            get first() {
                reads++;
                return reads === 1 ? '' : 'a'.repeat(100);
            },
            second: undefined,
            third: '',
            keys: [],
            last: '',
            values: []
        };

        expect(outcomeOf(() => Runs.serializeBorrowed(growing))).toMatch(
            /^RangeError: The fields took \d+ bytes, more than their room of 62$/
        );
    });
});
