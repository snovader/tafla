import { describe, expect, it } from 'hypotes';
import {
    getFloat64Array,
    getString,
    getStruct,
    getStructArray,
    getUint8Array,
    getVectorItemBytes,
    getVectorOffsets,
    DecodeError,
    TableBuilder,
    TableLayout,
    TableReader,
    type DecodeErrorDetail
} from 'tafla';
import {
    fieldOffset8,
    fieldOffset16,
    fieldOffset32,
    getTableReader,
    getVectorItemBounds,
    getVectorItemBounds32,
    getVectorItemEnd,
    getVectorItemReader
} from 'tafla/generated';

// The conformance suite gives the kind and numbers of each decode error, and
// these the class, its messages and what only JavaScript's numbers can be
describe('DecodeError', () => {
    it('should be a RangeError named DecodeError', () => {
        const error = new DecodeError({ kind: 'invalid-utf8', position: 4 });

        expect(error).toBeInstanceOf(RangeError);
        expect(error.name).toBe('DecodeError');
        expect(error.detail).toStrictEqual({ kind: 'invalid-utf8', position: 4 });
    });

    it('should have no detail when it is built from a message', () => {
        const error = new DecodeError('Expected format version 2, got 3');

        expect(error.message).toBe('Expected format version 2, got 3');
        expect(error.detail).toBeUndefined();
    });

    it.each<[DecodeErrorDetail, string]>([
        [
            { kind: 'out-of-range', position: 8, byteLength: 13, available: 8 },
            'Read exceeds the supplied buffer: 13 bytes at 8 of 8'
        ],
        [{ kind: 'invalid-utf8', position: 0 }, "The string at 0 isn't valid UTF-8"],
        [
            { kind: 'item-ends-before-start', position: 12, end: 11 },
            'The vector item at 12 ends before it starts, at 11'
        ],
        [
            { kind: 'unsupported-version', version: 3, supported: 2 },
            'Unsupported format version 3; the reader reads version 2'
        ],
        [
            { kind: 'version-outside-range', version: 4, first: 1, last: 3 },
            'Unsupported format version 4; the reader reads versions 1 to 3'
        ]
    ])('should describe %o as %s', (detail, message) => {
        expect(new DecodeError(detail).message).toBe(message);
    });

    it('should give a negative position, which no table has, as it was read', () => {
        const reader = new TableReader(new Uint8Array(8));

        expect(() => reader.getInt64(-1)).toThrow(
            expect.objectContaining({
                detail: { kind: 'out-of-range', position: -1, byteLength: 8, available: 8 }
            })
        );
    });

    it('should report a buffer transferred before construction as out of range', () => {
        const bytes = new Uint8Array(4);
        bytes.buffer.transfer();

        const construct = (): TableReader => new TableReader(bytes);
        expect(construct).toThrow(DecodeError);
        expect(construct).toThrow(
            expect.objectContaining({
                detail: { kind: 'out-of-range', position: 0, byteLength: 0, available: 0 },
                message: 'Cannot read from a detached buffer',
                cause: expect.any(TypeError)
            })
        );
    });

    it('should keep the original error as the cause of an invalid string', () => {
        const reader = new TableReader(new Uint8Array([1, 0, 0, 0, 0xff]));

        expect(() => getString(reader, 0)).toThrow(
            expect.objectContaining({ cause: expect.any(TypeError) })
        );
    });
});

/** A table with a field of each kind that has a getter */
const TABLE = (() => {
    const builder = new TableBuilder(6);
    builder.setUint32(7);
    builder.setFloat64Array([1.5, 2.5]);
    builder.setString('🦀');
    builder.setStruct(Uint8Array.of(1, 2, 3, 4));
    builder.setStructArray(Uint8Array.of(1, 2, 3, 4), 2, 2);
    builder.setVector([Uint8Array.of(1, 5), Uint8Array.of(1, 7)]);

    return builder.bytes();
})();

/** The getters that read each field of {@link TABLE} through `reader` */
function gettersOf(reader: TableReader): Record<string, () => unknown> {
    const table = new TableReader(TABLE);
    const [scalar, array, string, struct, structArray, vector] = [0, 1, 2, 3, 4, 5].map(index =>
        table.rootOffset(index)
    );
    const count = table.getVectorLength(vector);
    const item = table.getVectorItemOffset(vector, count, 1);
    const layout = TableLayout.create({ offsetType: 'uint8' });

    return {
        'rootOffset()': () => reader.rootOffset(0),
        'getUint32()': () => reader.getUint32(scalar),
        'getFloat64()': () => reader.getFloat64(array),
        'getFloat64Array()': () => getFloat64Array(reader, array),
        'getUint8Array()': () => getUint8Array(reader, string),
        'getString()': () => getString(reader, string),
        'getStruct()': () => getStruct(reader, struct, 4),
        // Reads no bytes, so only the lost slice can fail it
        'getStruct() of no bytes': () => getStruct(reader, 0, 0),
        'getStructArray()': () => getStructArray(reader, structArray, 2),
        'getVectorLength()': () => reader.getVectorLength(vector),
        'getVectorOffset()': () => reader.getVectorOffset(vector, 1),
        'getVectorItemOffset()': () => reader.getVectorItemOffset(vector, count, 1),
        'getVectorItemBounds()': () => getVectorItemBounds(reader, vector, count, 1, 1),
        'getVectorItemBounds32()': () => getVectorItemBounds32(reader, vector, count, 1),
        'getVectorItemEnd()': () => getVectorItemEnd(reader, vector, 1, item),
        'getVectorItemReader()': () =>
            getVectorItemReader(reader, vector, count, 1, layout).rootOffset(0),
        'getTableReader()': () => getTableReader(reader, item, layout).rootOffset(0),
        // The root's first offset fits in the first byte of its slot.
        'fieldOffset8()': () => fieldOffset8(reader, item, 0, TABLE.length, 1),
        'fieldOffset16()': () => fieldOffset16(reader, 0, 0, TABLE.length, 4),
        'fieldOffset32()': () => fieldOffset32(reader, 0, 0, TABLE.length, 4),
        'getVectorOffsets()': () => getVectorOffsets(reader, vector),
        'getVectorItemBytes()': () => getVectorItemBytes(reader, vector)
    };
}

const GETTERS = Object.keys(gettersOf(new TableReader(TABLE)));
const EXPECTED = gettersOf(new TableReader(TABLE));

/**
 * Bytes of a resizable buffer: a slice of fixed length, or one made without
 * a length, which tracks the buffer's
 */
type Slice = 'fixed-length' | 'length-tracking';

/**
 * The getters of {@link TABLE} in a resizable buffer with room around it,
 * read through a slice of that kind, which starts 8 bytes in
 */
function resizableTable(slice: Slice): [ArrayBuffer, Record<string, () => unknown>] {
    const buffer = new ArrayBuffer(8 + TABLE.length + 8, { maxByteLength: 1024 });
    new Uint8Array(buffer, 8, TABLE.length).set(TABLE);
    const bytes =
        slice === 'fixed-length'
            ? new Uint8Array(buffer, 8, TABLE.length)
            : new Uint8Array(buffer, 8);

    return [buffer, gettersOf(new TableReader(bytes))];
}

/**
 * Expects each getter to return what it reads from the whole table, or to
 * throw DecodeError, through a slice that held `held` bytes of it
 */
function expectReadsOrDecodeErrors(getters: Record<string, () => unknown>, held: number): void {
    for (const getter of GETTERS) {
        const message = `${getter} with ${held} bytes`;
        let value: unknown;
        try {
            value = getters[getter]();
        } catch (error) {
            expect(error, message).toBeInstanceOf(DecodeError);
            continue;
        }

        expect(value, message).toStrictEqual(EXPECTED[getter]());
    }
}

describe('bytes lost after the reader was made', () => {
    const CASES = (['fixed-length', 'length-tracking'] as const).flatMap(slice =>
        GETTERS.map(getter => [getter, slice] as const)
    );

    it.each(CASES)(
        'should read the table with %s through a %s slice before its buffer changes',
        (getter, slice) => {
            const [, getters] = resizableTable(slice);

            expect(getters[getter]()).toStrictEqual(EXPECTED[getter]());
        }
    );

    it.each(CASES)(
        'should read the table with %s through a %s slice once its buffer grows',
        (getter, slice) => {
            const [buffer, getters] = resizableTable(slice);
            buffer.resize(buffer.byteLength + 64);

            expect(getters[getter]()).toStrictEqual(EXPECTED[getter]());
        }
    );

    it.each(CASES)(
        'should throw DecodeError from %s through a %s slice once the buffer has shrunk below the table',
        (getter, slice) => {
            const [buffer, getters] = resizableTable(slice);
            buffer.resize(12);

            expect(getters[getter]).toThrow(DecodeError);
        }
    );

    it.each(CASES)(
        'should throw DecodeError from %s through a %s slice once the buffer is detached',
        (getter, slice) => {
            const [buffer, getters] = resizableTable(slice);
            buffer.transfer();

            expect(getters[getter]).toThrow(DecodeError);
        }
    );

    // A length-tracking slice follows its buffer, so these hold for every
    // length that the slice had when the reader was made, or has now
    it('should read what a length-tracking slice holds, or throw DecodeError, once it grows to hold the table', () => {
        for (let held = 0; held < TABLE.length; held++) {
            const buffer = new ArrayBuffer(8 + held, { maxByteLength: 1024 });
            const bytes = new Uint8Array(buffer, 8);
            bytes.set(TABLE.subarray(0, held));
            const getters = gettersOf(new TableReader(bytes));

            buffer.resize(8 + TABLE.length);
            bytes.set(TABLE);

            expectReadsOrDecodeErrors(getters, held);
        }
    });

    it('should read what a length-tracking slice holds, or throw DecodeError, once it shrinks within the table', () => {
        for (let held = 0; held < TABLE.length; held++) {
            const [buffer, getters] = resizableTable('length-tracking');
            buffer.resize(8 + held);

            expectReadsOrDecodeErrors(getters, held);
        }
    });
});
