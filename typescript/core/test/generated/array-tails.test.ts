import { afterAll, beforeAll, describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { Uint32OffsetsSized } from './layouts/typescript/layouts.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';
import type { ColumnsFields, DocumentFields } from './shapes/typescript/shapes.ts';

// The serialize() of large messages that end in numeric arrays, which it
// writes into bytes that Node's Buffer doesn't zero. Such bytes hold what
// the process kept there before, so these tests fill them with a byte that
// none of the messages holds, and look for it in the bytes returned, whatever
// the arrays do between being counted and being copied.

/** Elements of a column with which a Document is large */
const ROWS = 1 << 16;

const UNWRITTEN = 0xa7;

type Allocate = (length: number) => Uint8Array;
const { Buffer } = globalThis as { Buffer?: { allocUnsafeSlow: Allocate } };
const allocUnsafeSlow = Buffer?.allocUnsafeSlow;

// The tests also run without a Buffer, where every byte is zeroed
beforeAll(() => {
    if (Buffer && allocUnsafeSlow) {
        Buffer.allocUnsafeSlow = length => allocUnsafeSlow(length).fill(UNWRITTEN);
    }
});

afterAll(() => {
    if (Buffer && allocUnsafeSlow) {
        Buffer.allocUnsafeSlow = allocUnsafeSlow;
    }
});

/** A Document of zeros, whose columns `columns` replaces */
function documentOf(columns: Partial<ColumnsFields> = {}): DocumentFields {
    return {
        x: 0,
        y: 0,
        name: 'zeros',
        columns: {
            base: 0n,
            keys: new Uint32Array(ROWS),
            a: new Float32Array(ROWS),
            b: new Float32Array(ROWS),
            ...columns
        }
    };
}

/** A column over a buffer that can shrink, and its buffer */
function resizableColumn(): { column: Float32Array; buffer: ArrayBuffer } {
    const size = ROWS * Float32Array.BYTES_PER_ELEMENT;
    const buffer = new ArrayBuffer(size, { maxByteLength: size });

    return { column: new Float32Array(buffer), buffer };
}

/** A number that runs `effect` when it's written, after the columns were counted */
function numberWith(effect: () => void): number {
    const value = {
        valueOf(): number {
            effect();
            return 0;
        }
    };

    return value as unknown as number;
}

/** Documents whose last column holds fewer elements than were counted, or seems to */
const SHORTENED: Array<[string, () => DocumentFields]> = [
    [
        'a typed array whose own length is longer than it is',
        () =>
            documentOf({
                b: Object.defineProperty(new Float32Array(3), 'length', { value: ROWS })
            })
    ],
    [
        'an array-like whose length changes between reads',
        () => {
            let reads = 0;
            const b = {
                get length(): number {
                    return reads++ % 2 === 0 ? ROWS : 1;
                }
            };
            return documentOf({ b });
        }
    ],
    [
        'a getter that returns an array-like after a typed array',
        () => {
            let reads = 0;
            let lengths = 0;
            const changing = {
                get length(): number {
                    return lengths++ % 2 === 0 ? ROWS : 1;
                }
            };
            const { columns, ...rest } = documentOf();
            const { base, keys, a } = columns;
            return {
                ...rest,
                columns: {
                    base,
                    keys,
                    a,
                    get b(): ArrayLike<number> {
                        return reads++ === 0 ? new Float32Array(ROWS) : changing;
                    }
                }
            };
        }
    ],
    [
        'a buffer that shrinks as the message is written',
        () => {
            const { column, buffer } = resizableColumn();
            return { ...documentOf({ b: column }), x: numberWith(() => buffer.resize(8)) };
        }
    ],
    [
        'a buffer that shrinks under a length defined as the message is written',
        () => {
            const { column, buffer } = resizableColumn();
            const shrink = (): void => {
                Object.defineProperty(column, 'length', { value: ROWS });
                buffer.resize(8);
            };
            return { ...documentOf({ b: column }), x: numberWith(shrink) };
        }
    ],
    [
        'a buffer that a lookup of the prototype shrinks',
        () => {
            const { column, buffer } = resizableColumn();
            const prototype = new Proxy(Float32Array.prototype, {
                getPrototypeOf(): object {
                    buffer.resize(0);
                    return Float32Array.prototype;
                }
            });
            return documentOf({ b: Object.setPrototypeOf(column, prototype) as Float32Array });
        }
    ],
    [
        'a buffer that is detached as the message is written',
        () => {
            const column = new Float32Array(ROWS);
            return {
                ...documentOf({ b: column }),
                x: numberWith(() => column.buffer.transfer())
            };
        }
    ]
];

/** The bytes that `write` returns, or `undefined` if it throws */
function bytesOf(write: () => Uint8Array): Uint8Array | undefined {
    try {
        return write();
    } catch (error) {
        expect(error).toBeInstanceOf(Error);
        return undefined;
    }
}

const FLOATS = fc
    .tuple(fc.nat({ max: 40_000 }), fc.float(), fc.constantFrom('typed', 'subarray', 'numbers'))
    .map(([length, value, kind]): ArrayLike<number> => {
        const floats = new Float32Array(length + 2).fill(value);
        floats[length] = -0;
        if (kind === 'subarray') {
            return floats.subarray(1);
        }
        return kind === 'typed' ? floats : Array.from(floats);
    });

describe.each(TARGETS)('%s', target => {
    const shapes = SCHEMAS.shapes[target];

    it.prop([fc.string({ unit: 'binary' }), FLOATS, FLOATS, fc.boolean()], { numRuns: 25 })(
        'should write a large message as into bytes of the caller, in a buffer of its own',
        (name, a, b, empty) => {
            const keys = new Uint32Array(empty ? 0 : ROWS).fill(0xc0fe_f00d);
            const fields = { x: -0, y: 1.5, name, columns: { base: -1n, keys, a, b } };

            const bytes = shapes.Document.serialize(fields);
            const reused = new Uint8Array(bytes.length + 9).fill(UNWRITTEN);
            expect(bytes).toStrictEqual(shapes.Document.serializeInto(fields, reused));
            expect(bytes.buffer.byteLength).toBe(bytes.length);
            expect(Object.getPrototypeOf(bytes)).toBe(Uint8Array.prototype);
        }
    );

    it.each(SHORTENED)('should never return bytes that it did not write, for %s', (_, fields) => {
        const bytes = bytesOf(() => shapes.Document.serialize(fields()));
        const buffer = new Uint8Array(bytes?.buffer ?? new ArrayBuffer());
        expect(buffer.includes(UNWRITTEN)).toBe(false);
    });
});

it('should write the header and strings before arrays that the message itself holds', () => {
    const values = new Uint16Array(ROWS + 1).fill(0xfeed);
    const fields = { id: 7, name: '雪🦀', values };

    const bytes = Uint32OffsetsSized.serialize(fields);
    const reused = new Uint8Array(bytes.length).fill(UNWRITTEN);
    expect(bytes).toStrictEqual(Uint32OffsetsSized.serializeInto(fields, reused));
});
