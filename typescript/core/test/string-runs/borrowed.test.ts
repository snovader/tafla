import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { TableScratch } from 'tafla';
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
// the table scratch that it's given, with room for the most bytes that it
// can take, and lends the table. It must lend the bytes that `serialize()`
// writes, and throw what it throws, with room below, at and above the
// scratch's, and leave the bytes that it lent as they were while other
// messages are written into new bytes, the caller's or another scratch.

/** The scratch of the tests that write into one */
const scratch = new TableScratch();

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
    serializeBorrowed(scratch: TableScratch, fields: Fields): Uint8Array;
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

/**
 * Transfers the buffer of `view`, which detaches it, as a `postMessage()`
 * that lists it to transfer does
 */
function transferBuffer(view: Uint8Array): void {
    if (!(view.buffer instanceof ArrayBuffer)) {
        throw new TypeError('The view is of a SharedArrayBuffer');
    }

    view.buffer.transfer();
}

/** A string of `units` code units, of copies of `unit` */
function stringOf(unit: string, units: number): string {
    return unit.repeat(Math.ceil(units / unit.length)).slice(0, units);
}

describe.each(RUNS_MESSAGES)('%s', (_, message) => {
    it.prop([RUNS])(
        'should lend the bytes that serialize() writes, or throw as it does for a table too long for its offsets',
        fields => {
            expect(outcomeOf(() => message.serializeBorrowed(scratch, fields))).toStrictEqual(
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
            expect(outcomeOf(() => message.serializeBorrowed(scratch, fields))).toStrictEqual(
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

            expect(Labeled.serializeBorrowed(scratch, fields).slice()).toStrictEqual(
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

            expect(Names.serializeBorrowed(scratch, fields).slice()).toStrictEqual(
                Names.serialize(fields)
            );
        });
    });

    it('should have room for a Labeled of 21,834 units of 3 bytes, and write one more into new bytes', () => {
        const fields: LabeledFields = { id: 7, weight: 1, label: '€'.repeat(21_834) };
        const longerFields: LabeledFields = { ...fields, label: `${fields.label}€` };
        const lent = Labeled.serializeBorrowed(scratch, fields);
        const lentCopy = lent.slice();
        const longer = Labeled.serializeBorrowed(scratch, longerFields);
        const longerCopy = longer.slice();

        // The next message writes over the bytes lent, and not over new ones
        Labeled.serializeBorrowed(scratch, { id: 8, weight: 2, label: '' });

        expect(lentCopy).toStrictEqual(Labeled.serialize(fields));
        expect(lent).not.toStrictEqual(lentCopy);
        expect(longerCopy).toStrictEqual(Labeled.serialize(longerFields));
        expect(longer).toStrictEqual(longerCopy);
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

            expect(Runs.serializeBorrowed(scratch, fields).slice()).toStrictEqual(
                Runs.serialize(fields)
            );
        }
    );

    // A message's room is longer than its table, so a table of uint16
    // offsets that's too long for them is written into new bytes
    it('should throw BuildError for strings that make a table too long for uint16 offsets, as serialize() does, and lend the next', () => {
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

        const lent = outcomeOf(() => ShortRuns.serializeBorrowed(scratch, fields));
        expect(lent).toMatch(
            /^BuildError: The table's fields make it \d+ bytes, too long for uint16 offsets$/
        );
        expect(lent).toStrictEqual(outcomeOf(() => ShortRuns.serialize(fields)));

        const next: RunsFields = { ...fields, first: '€'.repeat(100) };
        expect(ShortRuns.serializeBorrowed(scratch, next).slice()).toStrictEqual(
            ShortRuns.serialize(next)
        );
    });
});

describe('the bytes lent', () => {
    it.prop([RUNS, RUNS, LABELED])(
        'should stay as they were while other messages are written into new bytes and into the caller’s',
        (fields, other, labeled) => {
            const lent = Runs.serializeBorrowed(scratch, fields);
            const copy = lent.slice();

            Runs.serialize(other);
            Runs.serializeInto(other, new Uint8Array(100_000));
            Labeled.serialize(labeled);
            Names.serialize({ given: other.first, family: other.last, id: 1, title: undefined });

            expect(lent).toStrictEqual(copy);
        }
    );

    it.prop([RUNS, RUNS, LABELED])(
        'should stay as they were while other messages are lent from another scratch',
        (fields, other, labeled) => {
            const otherScratch = new TableScratch();
            const lent = Runs.serializeBorrowed(scratch, fields);
            const copy = lent.slice();

            const otherLent = Runs.serializeBorrowed(otherScratch, other);
            Labeled.serializeBorrowed(otherScratch, labeled);
            Labeled.serializeBorrowed(TableScratch.DEFAULT, labeled);

            expect(lent).toStrictEqual(copy);
            expect(otherLent.buffer).not.toBe(lent.buffer);
        }
    );

    it.prop([RUNS, RUNS])(
        'should be written over by the next serializeBorrowed() of any message given the same scratch',
        (fields, other) => {
            const lent = Runs.serializeBorrowed(scratch, fields);
            const next = Labeled.serializeBorrowed(scratch, {
                id: 1,
                weight: 1,
                label: other.first
            });

            expect(next.buffer).toBe(lent.buffer);
        }
    );

    it.prop([RUNS, LABELED])(
        'should be lent from TableScratch.DEFAULT as from a scratch of the caller’s',
        (fields, labeled) => {
            const lent = Runs.serializeBorrowed(TableScratch.DEFAULT, fields).slice();
            const next = Labeled.serializeBorrowed(TableScratch.DEFAULT, labeled);

            expect(lent).toStrictEqual(Runs.serialize(fields));
            expect(next).toStrictEqual(Labeled.serialize(labeled));
        }
    );

    // Against the documented rule, which keeps the scratch whole
    it.prop([RUNS, RUNS])(
        'should be lent anew after a caller transferred the buffer of those lent, and leave other scratches as they were',
        (fields, next) => {
            const otherScratch = new TableScratch();
            const otherLent = Labeled.serializeBorrowed(otherScratch, {
                id: 1,
                weight: 1,
                label: ''
            });
            const otherCopy = otherLent.slice();

            transferBuffer(Runs.serializeBorrowed(scratch, fields));

            expect(scratch.retainedBytes()).toBe(0);
            expect(Runs.serializeBorrowed(scratch, next).slice()).toStrictEqual(
                Runs.serialize(next)
            );
            expect(otherLent).toStrictEqual(otherCopy);
            expect(
                Labeled.serializeBorrowed(otherScratch, { id: 1, weight: 1, label: '' }).buffer
            ).toBe(otherLent.buffer);
        }
    );

    // The next serializeBorrowed() given the same scratch writes its message
    // over the bytes lent before it reads its fields' arrays, so an array
    // that a reader of them returns, which is a view of them, must be
    // copied first, or written into another scratch, as the generated code's
    // documentation says
    it('should be written over before an array that a reader of them returns is read as a field of the next serializeBorrowed() given the same scratch', () => {
        const fields: RunsFields = {
            first: '',
            second: undefined,
            third: '',
            keys: [],
            last: '',
            values: [1.5, 2.5, 3.5]
        };
        const outer: RunsFields = { ...fields, first: 'x'.repeat(64) };
        const expected = Runs.serialize(outer);

        const view = new Runs(Runs.serializeBorrowed(scratch, fields)).values();
        const fromView = Runs.serializeBorrowed(scratch, { ...outer, values: view }).slice();
        const copied = new Runs(Runs.serializeBorrowed(scratch, fields)).values().slice();
        const fromCopy = Runs.serializeBorrowed(scratch, { ...outer, values: copied }).slice();

        const otherScratch = new TableScratch();
        const lentView = new Runs(Runs.serializeBorrowed(scratch, fields)).values();
        const intoOther = Runs.serializeBorrowed(otherScratch, { ...outer, values: lentView });

        expect(fromView).not.toStrictEqual(expected);
        expect(fromCopy).toStrictEqual(expected);
        expect(intoOther).toStrictEqual(expected);
        expect(
            Runs.serialize({
                ...outer,
                values: new Runs(Runs.serializeBorrowed(scratch, fields)).values()
            })
        ).toStrictEqual(expected);
    });
});

// A getter of the fields that `serializeBorrowed()` is given can write
// another message into the same table scratch while its bytes are taken, or
// into another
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
                        lentByGetters.push(Runs.serializeBorrowed(scratch, other).slice());
                        Labeled.serializeBorrowed(scratch, {
                            id: 1,
                            weight: 1,
                            label: other.first
                        });
                        return fields[key];
                    }
                });
            }

            expect(outcomeOf(() => Runs.serializeBorrowed(scratch, reentrant))).toStrictEqual(
                outcomeOf(() => Runs.serialize(fields))
            );
            for (const lent of lentByGetters) {
                expect(lent).toStrictEqual(Runs.serialize(other));
            }
        }
    );

    it.prop([RUNS, RUNS, fc.subarray([...RUNS_KEYS], { minLength: 1 })])(
        'should lend the bytes of plain fields, and the other message the bytes of its own scratch, which it keeps',
        (fields, other, keys) => {
            const otherScratch = new TableScratch();
            const lentByGetters: Uint8Array[] = [];
            const reentrant = { ...fields };
            for (const key of keys) {
                Object.defineProperty(reentrant, key, {
                    enumerable: true,
                    get() {
                        lentByGetters.push(Runs.serializeBorrowed(otherScratch, other));
                        return fields[key];
                    }
                });
            }

            expect(outcomeOf(() => Runs.serializeBorrowed(scratch, reentrant))).toStrictEqual(
                outcomeOf(() => Runs.serialize(fields))
            );
            // Each getter's message is written over by the next, in the same bytes
            const last = lentByGetters[lentByGetters.length - 1];
            expect(last).toStrictEqual(Runs.serialize(other));
            for (const lent of lentByGetters) {
                expect(lent.buffer).toBe(last.buffer);
            }
        }
    );

    it.prop([LABELED, LABELED])(
        'should lend the bytes of plain fields of a message that is written whole',
        (fields, other) => {
            const reentrant = {
                ...fields,
                get weight() {
                    Labeled.serializeBorrowed(scratch, other);
                    return fields.weight;
                }
            };

            expect(Labeled.serializeBorrowed(scratch, reentrant).slice()).toStrictEqual(
                Labeled.serialize(fields)
            );
        }
    );

    it.prop([LABELED, LABELED])(
        'should lend the next message after a getter of a message written whole threw',
        (fields, next) => {
            const failing = {
                ...fields,
                get weight(): number {
                    throw new TypeError('No weight');
                }
            };

            expect(() => Labeled.serializeBorrowed(scratch, failing)).toThrow(
                new TypeError('No weight')
            );
            expect(Labeled.serializeBorrowed(scratch, next).slice()).toStrictEqual(
                Labeled.serialize(next)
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

        expect(() => Runs.serializeBorrowed(scratch, failing)).toThrow(new TypeError('No keys'));
        expect(Runs.serializeBorrowed(scratch, next).slice()).toStrictEqual(Runs.serialize(next));
    });

    it('should throw BuildError for a string that grows within the scratch after its room was added up, and keep the scratch', () => {
        const empty: RunsFields = {
            first: '',
            second: undefined,
            third: '',
            keys: [],
            last: '',
            values: []
        };
        const lent = Runs.serializeBorrowed(scratch, empty);
        let reads = 0;
        const growing: RunsFields = {
            ...empty,
            get first() {
                reads++;
                return reads === 1 ? '' : 'a'.repeat(100);
            }
        };

        expect(outcomeOf(() => Runs.serializeBorrowed(scratch, growing))).toMatch(
            /^BuildError: The fields wrote \d+ bytes, more than their room of 62$/
        );
        expect(Runs.serializeBorrowed(scratch, empty).buffer).toBe(lent.buffer);
        expect(scratch.retainedBytes()).toBe(lent.buffer.byteLength);
    });

    // The bytes and errors are those of serialize() for fields that read
    // the same each time. A field that grows past the scratch throws the
    // writer's error, where serialize(), which reads each string once,
    // writes the string that it read.
    it('should throw RangeError for a string that grows past the scratch after its room was added up, and lend the next', () => {
        const withFirst = (first: string): RunsFields => ({
            first,
            second: undefined,
            third: '',
            keys: [],
            last: '',
            values: []
        });
        let reads = 0;
        const growing = (): RunsFields => ({
            ...withFirst(''),
            get first() {
                reads++;
                return reads === 1 ? '' : 'a'.repeat(70_000);
            }
        });

        expect(outcomeOf(() => Runs.serializeBorrowed(scratch, growing()))).toMatch(
            /^RangeError: A string of 70000 UTF-16 code units doesn't fit in \d+ bytes$/
        );
        reads = 0;
        expect(Runs.serialize(growing())).toStrictEqual(Runs.serialize(withFirst('')));
        expect(Runs.serializeBorrowed(scratch, withFirst('next')).slice()).toStrictEqual(
            Runs.serialize(withFirst('next'))
        );
    });

    // An array is read for its length and again to write it: the table
    // lent holds what was written, where serialize() throws as its sizer
    // and writer disagree
    it('should lend the shorter array of a getter whose array shrinks after its room was added up', () => {
        let reads = 0;
        const shrinking: RunsFields = {
            first: 'a',
            second: undefined,
            third: 'b',
            keys: [1, 2],
            last: 'c',
            get values() {
                reads++;
                return reads % 2 === 1 ? [1.5, 2.5, 3.5] : [1.5];
            }
        };

        expect(Runs.serializeBorrowed(scratch, shrinking).slice()).toStrictEqual(
            Runs.serialize({ ...shrinking, values: [1.5] })
        );
        reads = 0;
        expect(outcomeOf(() => Runs.serialize(shrinking))).toMatch(/^BuildError: /);
    });

    it('should throw BuildError for an array that grows after its room was added up, and lend the next', () => {
        let reads = 0;
        const growing: RunsFields = {
            first: 'a',
            second: undefined,
            third: 'b',
            keys: [],
            last: 'c',
            get values() {
                reads++;
                return reads === 1 ? [] : [1.5, 2.5];
            }
        };

        expect(outcomeOf(() => Runs.serializeBorrowed(scratch, growing))).toMatch(
            /^BuildError: The fields wrote \d+ bytes, more than their room of \d+$/
        );

        const next: RunsFields = { ...growing, values: [1.5, 2.5] };
        expect(Runs.serializeBorrowed(scratch, next).slice()).toStrictEqual(Runs.serialize(next));
    });
});
