import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import {
    lendTableScratch,
    stringVectorRoom,
    takeTableScratch,
    BuildError,
    MAX_TABLE_SCRATCH_BYTES,
    TableLayout,
    TableScratch,
    TableSizer,
    TableWriter
} from 'tafla';
import { fitsItsLayout, tables, MAX_VALUES, OFFSET_TYPES } from './conformance/arbitraries.ts';
import type { FieldDescription, OffsetType, TableDescription } from './conformance/description.ts';
import { OFFSET_SIZES } from './conformance/format.ts';
import { buildTable, nestedInPlace, writeTable, writeTableForward } from './conformance/tables.ts';

// A table scratch, into which the code that tafla-gen generates writes a
// whole message forward, with `TableWriter.forward()`, and which it lends
// to its caller, who holds the scratch. A table written so must hold the bytes that a sizer and
// its writer write, and be rejected as they reject it.

/** Tables whose nested tables a TableWriter writes in place */
const IN_PLACE_TABLES: fc.Arbitrary<TableDescription> = tables()
    .map(nestedInPlace)
    .filter(fitsItsLayout);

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

/** The error that `action` throws, by its class and its message, or `undefined` */
function errorOf(action: () => unknown): string | undefined {
    try {
        action();
        return undefined;
    } catch (error) {
        return error instanceof Error
            ? `${error.constructor.name}: ${error.message}`
            : String(error);
    }
}

/** The scratch that tables are written forward into */
const forwardScratch = new TableScratch();

/**
 * Writes a table forward into a table scratch, taken with the most room
 * that it has, and returns a copy of the table that it lends
 */
function writtenInScratch(table: TableDescription): Uint8Array {
    const scratch = forwardScratch;
    const bytes = takeTableScratch(scratch, MAX_TABLE_SCRATCH_BYTES);
    if (bytes === undefined) {
        throw new TypeError('The scratch has room for 64 KiB');
    }

    return lendTableScratch(
        scratch,
        bytes,
        MAX_TABLE_SCRATCH_BYTES,
        writeTableForward(table, bytes)
    ).slice();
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

/** A uint8[] of `length` bytes */
function bytesField(length: number): FieldDescription {
    return { type: 'uint8[]', value: new Array<number>(length).fill(7) };
}

describe('tables written forward', () => {
    it.prop([IN_PLACE_TABLES])(
        'should write the bytes that TableBuilder writes, or throw as a sizer does for a table too long for its offsets',
        table => {
            const forward = outcomeOf(() => writtenInScratch(table));

            expect(forward).toStrictEqual(outcomeOf(() => writeTable(table)));
            if (typeof forward !== 'string') {
                expect(forward).toStrictEqual(buildTable(table).bytes());
            }
        }
    );

    it.each(['uint8', 'uint16'] as const)(
        'should write a table as long as %s offsets address, and throw the sizer’s BuildError for one a byte longer',
        (offsetType: OffsetType) => {
            const max = MAX_VALUES[offsetType];
            const size = OFFSET_SIZES[offsetType];
            // The sized header, the offset and the array's count
            const withBytes = (length: number): TableDescription => ({
                layout: { sized: true, versioned: false, offsetType },
                fields: [bytesField(length)]
            });
            const longest = withBytes(max - 3 * size);

            expect(writtenInScratch(longest)).toStrictEqual(writeTable(longest));
            expect(outcomeOf(() => writtenInScratch(withBytes(max - 3 * size + 1)))).toBe(
                `BuildError: The table's fields make it ${max + 1} bytes, too long for ${offsetType} offsets`
            );
        }
    );

    it('should write the header of its layout, its length and version, over bytes of any content', () => {
        const table: TableDescription = {
            layout: { sized: true, versioned: true, offsetType: 'uint16' },
            version: 3,
            fields: [
                { type: 'uint8', value: 1 },
                { type: 'string', value: 'tafla' }
            ]
        };
        const bytes = new Uint8Array(64).fill(0xa5);

        const written = writeTableForward(table, bytes);

        expect(written).toStrictEqual(buildTable(table).bytes());
        expect(written.buffer).toBe(bytes.buffer);
        expect(bytes.subarray(written.length)).toStrictEqual(
            new Uint8Array(64 - written.length).fill(0xa5)
        );
    });

    it.prop([
        fc.oneof(fc.integer({ max: -1 }), fc.constant(0.5), fc.constant(Number.NaN)),
        fc.constantFrom(...OFFSET_TYPES)
    ])('should reject a number of fields as a sizer rejects it', (fields, offsetType) => {
        const layout = TableLayout.create({ offsetType });
        const forward = errorOf(() => TableWriter.forward(new Uint8Array(8), fields, layout));

        expect(forward).toStrictEqual(errorOf(() => new TableSizer(fields, layout)));
        expect(forward).toMatch(/^RangeError: /);
    });

    it.prop([fc.oneof(fc.integer({ max: -1 }), fc.constant(1.5), fc.constant(Number.NaN))])(
        'should reject the count of an array as a sizer rejects it, writing nothing',
        count => {
            const bytes = new Uint8Array(64).fill(0xa5);
            const values = { length: count, 0: 1, 1: 2 };
            const sizer = new TableSizer(1);

            const forward = errorOf(() =>
                TableWriter.forward(bytes, 1, TableLayout.DEFAULT).setFloat64Array(0, values)
            );
            const sized = errorOf(() => sizer.addFloat64Array(count));

            expect(forward).toStrictEqual(sized);
            expect(forward).toMatch(/^RangeError: /);
            expect(
                errorOf(() =>
                    TableWriter.forward(bytes, 1, TableLayout.DEFAULT).setBoolArray(0, {
                        length: count,
                        0: true
                    })
                )
            ).toStrictEqual(errorOf(() => sizer.addBoolArray(count)));
            // The header and the offset, and none of the elements
            expect(bytes.subarray(8)).toStrictEqual(new Uint8Array(56).fill(0xa5));
        }
    );

    it('should throw a BuildError for fields that end past the bytes, rather than cut the table short', () => {
        // A nested table's offsets are written without a check, so that
        // those past the end are dropped
        const writer = TableWriter.forward(new Uint8Array(16), 1, TableLayout.DEFAULT);
        writer.setTable(0, 4);
        const parent = writer.startTable(4);
        writer.setAbsent(3);
        writer.endTable(parent);

        // The root's offset, and the nested table's 4
        expect(errorOf(() => writer.finish(TableLayout.DEFAULT))).toBe(
            errorOf(() => {
                throw new BuildError({ kind: 'not-as-sized', written: 20, length: 16 });
            })
        );
    });

    it('should reject a header longer than uint8 offsets address as a sizer rejects it', () => {
        const layout = TableLayout.create({ offsetType: 'uint8', sized: true });
        const forward = errorOf(() => TableWriter.forward(new Uint8Array(8), 255, layout));

        expect(forward).toStrictEqual(errorOf(() => new TableSizer(255, layout)));
        expect(forward).toMatch(/^BuildError: /);
    });
});

describe('a scratch', () => {
    it.each([MAX_TABLE_SCRATCH_BYTES + 1, Number.NaN, Number.POSITIVE_INFINITY])(
        'should not be taken for a room of %d bytes, for a table to be written into new bytes',
        room => {
            const scratch = new TableScratch();
            expect(takeTableScratch(scratch, room)).toBeUndefined();
        }
    );

    it.each([0, 1, 4096, 4097, MAX_TABLE_SCRATCH_BYTES])(
        'should have room for %i bytes, and be given back',
        room => {
            const scratch = new TableScratch();
            const bytes = takeTableScratch(scratch, room);

            expect(bytes?.length).toBeGreaterThanOrEqual(room);
            expect(bytes?.length).toBeLessThanOrEqual(MAX_TABLE_SCRATCH_BYTES);
            if (bytes !== undefined) {
                const table = bytes.subarray(0, room);
                expect(lendTableScratch(scratch, bytes, room, table)).toBe(table);
                expect(takeTableScratch(scratch, room)).toBe(bytes);
                lendTableScratch(scratch, bytes, room, table);
            }
        }
    );

    it('should give a take while its bytes are taken bytes of its own, and keep those given back last', () => {
        const scratch = new TableScratch();
        const outer = takeTableScratch(scratch, 16);
        const inner = takeTableScratch(scratch, 16);
        if (outer === undefined || inner === undefined) {
            throw new TypeError('The scratch has room for 16 bytes');
        }

        expect(inner).not.toBe(outer);
        lendTableScratch(scratch, inner, 16, inner.subarray(0, 4));
        lendTableScratch(scratch, outer, 16, outer.subarray(0, 4));

        const next = takeTableScratch(scratch, 16);
        expect(next).toBe(outer);
        if (next !== undefined) {
            lendTableScratch(scratch, next, 16, next.subarray(0, 4));
        }
    });

    it('should throw BuildError for a table longer than its room, and keep the scratch', () => {
        const scratch = new TableScratch();
        const bytes = takeTableScratch(scratch, 16);
        if (bytes === undefined) {
            throw new TypeError('The scratch has room for 16 bytes');
        }

        expect(() => lendTableScratch(scratch, bytes, 16, bytes.subarray(0, 17))).toThrow(
            new BuildError({ kind: 'not-as-sized', written: 17, length: 16 })
        );

        const next = takeTableScratch(scratch, 16);
        expect(next).toBe(bytes);
        if (next !== undefined) {
            lendTableScratch(scratch, next, 16, next.subarray(0, 4));
        }
    });

    it('should keep bytes of its own, apart from every other scratch', () => {
        const scratch = new TableScratch();
        const other = new TableScratch();
        const bytes = takeTableScratch(scratch, 16);
        const others = takeTableScratch(other, 16);
        if (bytes === undefined || others === undefined) {
            throw new TypeError('A scratch has room for 16 bytes');
        }
        lendTableScratch(scratch, bytes, 16, bytes.subarray(0, 4));
        lendTableScratch(other, others, 16, others.subarray(0, 4));

        expect(others).not.toBe(bytes);
        expect(takeTableScratch(scratch, 16)).toBe(bytes);
        expect(takeTableScratch(other, 16)).toBe(others);
    });

    it('should hold no bytes before its first table, and those of the longest after', () => {
        const scratch = new TableScratch();
        expect(scratch.retainedBytes()).toBe(0);

        const bytes = takeTableScratch(scratch, 5000);
        if (bytes === undefined) {
            throw new TypeError('A scratch has room for 5,000 bytes');
        }
        expect(scratch.retainedBytes()).toBe(0);
        lendTableScratch(scratch, bytes, 5000, bytes.subarray(0, 4));

        expect(scratch.retainedBytes()).toBe(8192);
    });

    it('should drop its bytes on release(), and allocate them again, leaving the table lent as it was', () => {
        const scratch = new TableScratch();
        const bytes = takeTableScratch(scratch, 16);
        if (bytes === undefined) {
            throw new TypeError('A scratch has room for 16 bytes');
        }
        const lent = lendTableScratch(scratch, bytes, 16, bytes.subarray(0, 4).fill(9));

        scratch.release();
        const next = takeTableScratch(scratch, 16);

        expect(scratch.retainedBytes()).toBe(0);
        expect(next).not.toBe(bytes);
        expect(lent).toStrictEqual(new Uint8Array(4).fill(9));
    });

    it('should keep the bytes given back after a release() while they were taken', () => {
        const scratch = new TableScratch();
        const bytes = takeTableScratch(scratch, 16);
        if (bytes === undefined) {
            throw new TypeError('A scratch has room for 16 bytes');
        }

        scratch.release();
        lendTableScratch(scratch, bytes, 16, bytes.subarray(0, 4));

        expect(scratch.retainedBytes()).toBe(bytes.length);
        expect(takeTableScratch(scratch, 16)).toBe(bytes);
    });

    // A caller may transfer the buffer of a table that was lent, against
    // the documented rule, which detaches the bytes that the scratch keeps
    it.each([16, 4097, MAX_TABLE_SCRATCH_BYTES])(
        'should be allocated anew for %i bytes after the buffer of the one kept was transferred',
        room => {
            const scratch = new TableScratch();
            const lent = takeTableScratch(scratch, 16);
            if (lent === undefined) {
                throw new TypeError('The scratch has room for 16 bytes');
            }
            transferBuffer(lendTableScratch(scratch, lent, 16, lent.subarray(0, 4)));

            const bytes = takeTableScratch(scratch, room);

            expect(bytes?.length).toBeGreaterThanOrEqual(room);
            if (bytes !== undefined) {
                lendTableScratch(scratch, bytes, room, bytes.subarray(0, 4));
            }
        }
    );
});

describe('the room of a vector of strings', () => {
    it.each([
        ['uint8', 16],
        ['uint16', 20],
        ['uint32', 28]
    ] as const)(
        'should be its count, the end of each string, and 3 bytes a code unit in %s offsets',
        (offsetType, room) => {
            expect(stringVectorRoom(['a', '€😀', ''], OFFSET_SIZES[offsetType])).toBe(room);
        }
    );

    it.prop([fc.array(fc.string({ unit: 'binary' })), fc.constantFrom(...OFFSET_TYPES)])(
        'should hold the vector, its count, ends and UTF-8',
        (strings, offsetType) => {
            const size = OFFSET_SIZES[offsetType];
            const encoder = new TextEncoder();
            const utf8 = strings.reduce(
                (length, string) => length + encoder.encode(string).length,
                0
            );

            expect(stringVectorRoom(strings, size)).toBeGreaterThanOrEqual(
                (strings.length + 1) * size + utf8
            );
        }
    );
});
