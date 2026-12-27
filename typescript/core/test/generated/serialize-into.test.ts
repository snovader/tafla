import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { BYTE_OFFSETS } from '../conformance/arbitraries.ts';
import { fieldsOf, LONG, SHORT } from './kinds.ts';
import { MESSAGES } from './messages.ts';
import { heldIn, SCHEMAS, TARGETS } from './schemas.ts';

// The serializeInto() of every message of the example schemas, which writes
// a message forward, each string encoded once, straight into the caller's
// bytes, when they have room for the most bytes that its fields can take,
// and counts the table first in shorter bytes. Either way it writes what
// serialize() writes, into the caller's bytes wherever they lie, leaves
// every byte past the table as it was, and throws before writing any byte
// for a table too long for its bytes or its offsets.

/** Bytes past the table: as many as the test's own, or room for any of its tables */
const EXTRA_BYTES = fc.oneof(fc.nat({ max: 64 }), fc.constant(1 << 18));

/** The bytes that `write` returns, or the error that it throws, by its class and its message */
function outcomeOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write();
    } catch (error) {
        return error instanceof Error
            ? `${error.constructor.name}: ${error.message}`
            : String(error);
    }
}

/**
 * Bytes of `length` at `byteOffset` in a buffer that's longer on both sides,
 * every byte of which is `fill`
 */
function bytesIn(length: number, byteOffset: number, fill: number): Uint8Array {
    const buffer = new ArrayBuffer(byteOffset + length + 16);
    new Uint8Array(buffer).fill(fill);

    return new Uint8Array(buffer, byteOffset, length);
}

/** Expects every byte of the buffer of `bytes` outside `table` to be `fill` */
function expectLeftAsTheyWere(bytes: Uint8Array, table: Uint8Array, fill: number): void {
    const all = new Uint8Array(bytes.buffer);
    const start = table.byteOffset - all.byteOffset;
    const end = start + table.length;
    expect(all.subarray(0, start)).toStrictEqual(new Uint8Array(start).fill(fill));
    expect(all.subarray(end)).toStrictEqual(new Uint8Array(all.length - end).fill(fill));
}

describe.each(TARGETS)('%s', target => {
    describe.each(heldIn(MESSAGES, target))('$name', message => {
        const Message = message.classIn(target);
        const fields = fc.oneof(fieldsOf(message.shape, SHORT), fieldsOf(message.shape, LONG));

        it.prop([fields, EXTRA_BYTES, BYTE_OFFSETS, fc.nat({ max: 0xff })])(
            'should write what serialize() writes into bytes of any room, wherever they lie, and leave every other byte of their buffer as it was, or throw as serialize() does for a table too long for its offsets and write none',
            (values, extra, byteOffset, fill) => {
                const expected = outcomeOf(() => Message.serialize(values));
                const length = typeof expected === 'string' ? extra : expected.length + extra;
                const bytes = bytesIn(length, byteOffset, fill);

                const written = outcomeOf(() => Message.serializeInto(values, bytes));

                expect(written).toStrictEqual(expected);
                if (typeof written === 'string') {
                    expectLeftAsTheyWere(bytes, bytes.subarray(0, 0), fill);
                } else {
                    expect(written.buffer).toBe(bytes.buffer);
                    expect(written.byteOffset).toBe(bytes.byteOffset);
                    expectLeftAsTheyWere(bytes, written, fill);
                }
            }
        );

        it.prop([fields, fc.nat({ max: 0xff })])(
            'should write the table into bytes of its length or more, and throw RangeError for shorter bytes and write none of them, from 8 bytes below its length to 8 above it',
            (values, fill) => {
                const expected = outcomeOf(() => Message.serialize(values));
                if (typeof expected === 'string') {
                    return;
                }

                for (let delta = -8; delta <= 8; delta++) {
                    const length = expected.length + delta;
                    if (length < 0) {
                        continue;
                    }

                    const bytes = new Uint8Array(length).fill(fill);
                    const written = outcomeOf(() => Message.serializeInto(values, bytes));
                    if (delta < 0) {
                        expect(written).toBe(
                            `RangeError: The table is ${expected.length} bytes, longer than the ${length} bytes given`
                        );
                        expect(bytes).toStrictEqual(new Uint8Array(length).fill(fill));
                    } else {
                        expect(written).toStrictEqual(expected);
                    }
                }
            }
        );

        it.prop([fieldsOf(message.shape, SHORT), fc.nat({ max: 0xff })])(
            'should write the same bytes into bytes of exactly its length, a byte more, and room for any of its tables',
            (values, fill) => {
                const expected = outcomeOf(() => Message.serialize(values));
                if (typeof expected === 'string') {
                    return;
                }

                for (const extra of [0, 1, 1 << 18]) {
                    const bytes = new Uint8Array(expected.length + extra).fill(fill);
                    expect(Message.serializeInto(values, bytes)).toStrictEqual(expected);
                    expect(bytes.subarray(expected.length)).toStrictEqual(
                        new Uint8Array(extra).fill(fill)
                    );
                }
            }
        );
    });
});

describe('TypeScript', () => {
    const layouts = SCHEMAS.layouts.TypeScript;

    describe('offset types', () => {
        // 80 characters of ASCII may take 240 bytes for all that the room
        // knows, so the room of the Uint8OffsetsVersioned, 259 bytes, is more
        // than its offsets address, while its table, of a version, an id, the
        // string and an array of two uint16s, is 94 bytes
        const NAME = 'a'.repeat(80);
        const FIELDS = { id: 1, name: NAME, values: [2, 3] };

        it('should write a table that its offsets address into bytes of more room than they address', () => {
            const bytes = new Uint8Array(1024).fill(0xa5);

            const written = layouts.Uint8OffsetsVersioned.serializeInto(FIELDS, bytes);

            expect(written).toStrictEqual(layouts.Uint8OffsetsVersioned.serialize(FIELDS));
            expect(bytes.subarray(written.length)).toStrictEqual(
                new Uint8Array(1024 - written.length).fill(0xa5)
            );
        });

        it.each([
            ['Uint8OffsetsVersioned', 0xff],
            ['Uint16OffsetsSized', 0xffff]
        ] as const)(
            'should throw the BuildError of serialize() for a %s table a byte too long for its offsets, into bytes of room for it, and write none of them',
            (name, max) => {
                const Message = layouts[name];
                const withName = (
                    length: number
                ): { id: number; name: string; values: number[] } => ({
                    id: 1,
                    name: 'a'.repeat(length),
                    values: []
                });
                // The longest name whose table its offsets address, which
                // the padding of the array after it may shorten by a byte
                let longest = max;
                while (
                    outcomeOf(() => Message.serialize(withName(longest))) instanceof Uint8Array
                ) {
                    longest++;
                }
                while (
                    !(outcomeOf(() => Message.serialize(withName(longest))) instanceof Uint8Array)
                ) {
                    longest--;
                }
                const tooLong = withName(longest + 1);
                const bytes = new Uint8Array(4 * max).fill(0xa5);

                const expected = outcomeOf(() => Message.serialize(tooLong));
                expect(expected).toMatch(/^BuildError: /);
                expect(outcomeOf(() => Message.serializeInto(tooLong, bytes))).toBe(expected);
                expect(bytes).toStrictEqual(new Uint8Array(4 * max).fill(0xa5));

                expect(Message.serializeInto(withName(longest), bytes)).toStrictEqual(
                    Message.serialize(withName(longest))
                );
            }
        );
    });
});

describe.each(TARGETS)('%s', target => {
    const shapes = SCHEMAS.shapes[target];

    describe('arrays', () => {
        const COLUMNS = { base: 7n, keys: [1, 2], a: [0.5, -0], b: [Number.NaN, 2.5] };

        it.each([-1, 1.5, Number.NaN, 2 ** 53])(
            'should throw the RangeError of serialize() for an array-like of a length of %d, into bytes of any room, and write none of them',
            length => {
                const keys = { length, 0: 1, 1: 2 };
                const fields = { x: 1, y: 2, name: 'doc', columns: { ...COLUMNS, keys } };
                const expected = outcomeOf(() => shapes.Document.serialize(fields));
                expect(expected).toMatch(/^RangeError: /);

                for (const length of [16, 1024]) {
                    const bytes = new Uint8Array(length).fill(0xa5);
                    expect(outcomeOf(() => shapes.Document.serializeInto(fields, bytes))).toBe(
                        expected
                    );
                    expect(bytes).toStrictEqual(new Uint8Array(length).fill(0xa5));
                }
            }
        );

        it.each([0, 1])(
            'should write arrays that it reads from a table in the same bytes, at a byte offset of %i, as serialize() writes them, into bytes of exactly its length and of more room',
            byteOffset => {
                const fields = { x: 1.5, y: -0, name: 'doc', columns: COLUMNS };
                const expected = shapes.Document.serialize(fields);

                for (const length of [expected.length, 1024]) {
                    const bytes = bytesIn(length, byteOffset, 0xa5);
                    const document = new shapes.Document(
                        shapes.Document.serializeInto(fields, bytes)
                    );
                    const columns = document.columns();
                    // Views of the bytes that the next write writes over,
                    // where they're aligned
                    const read = {
                        x: document.x(),
                        y: document.y(),
                        name: document.name(),
                        columns: {
                            base: columns.base(),
                            keys: columns.keys(),
                            a: columns.a(),
                            b: columns.b()
                        }
                    };
                    if (byteOffset === 0) {
                        expect(read.columns.a.buffer).toBe(bytes.buffer);
                    }

                    expect(shapes.Document.serializeInto(read, bytes)).toStrictEqual(expected);
                }
            }
        );
    });
});
