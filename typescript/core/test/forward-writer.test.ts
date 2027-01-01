import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { setAbsent, setTable, BuildError, TableLayout, TableSizer } from 'tafla';
import { arrayRoom, finishTable, forwardWriter, stringVectorRoom } from 'tafla/generated';
import {
    fitsItsLayout,
    tables,
    BYTE_OFFSETS,
    MAX_VALUES,
    OFFSET_TYPES
} from './conformance/arbitraries.ts';
import type { FieldDescription, OffsetType, TableDescription } from './conformance/description.ts';
import { OFFSET_SIZES } from './conformance/format.ts';
import { buildTable, nestedInPlace, writeTable, writeTableForward } from './conformance/tables.ts';

// A writer from `forwardWriter()`, with which the `serializeXInto()`
// that tafla-gen generates writes a message straight into the caller's
// bytes, when they have room for the most bytes that its fields can take,
// and the rooms that the generated code adds up. A table written forward
// must hold the bytes that a sizer and its writer write, and leave the
// bytes past it as they were.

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

/** A uint8[] of `length` bytes */
function bytesField(length: number): FieldDescription {
    return { type: 'uint8[]', value: new Array<number>(length).fill(7) };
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

describe('tables written forward', () => {
    it.prop([IN_PLACE_TABLES, BYTE_OFFSETS, fc.nat({ max: 0xff })])(
        'should write the bytes that TableBuilder writes into bytes of room, wherever they lie, and leave every other byte of their buffer as it was',
        (table, byteOffset, fill) => {
            const expected = buildTable(table).bytes();
            // Room for any table that the builder wrote, which holds no
            // string longer than its UTF-8
            const bytes = bytesIn(3 * expected.length + 16, byteOffset, fill);

            const written = writeTableForward(table, bytes);

            expect(written).toStrictEqual(expected);
            expect(written).toStrictEqual(writeTable(table));
            expect(written.buffer).toBe(bytes.buffer);
            expect(written.byteOffset).toBe(byteOffset);
            const all = new Uint8Array(bytes.buffer);
            expect(all.subarray(0, byteOffset)).toStrictEqual(
                new Uint8Array(byteOffset).fill(fill)
            );
            expect(all.subarray(byteOffset + written.length)).toStrictEqual(
                new Uint8Array(all.length - byteOffset - written.length).fill(fill)
            );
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
            const bytes = new Uint8Array(2 * max);

            expect(writeTableForward(longest, bytes)).toStrictEqual(writeTable(longest));
            expect(outcomeOf(() => writeTableForward(withBytes(max - 3 * size + 1), bytes))).toBe(
                outcomeOf(() => writeTable(withBytes(max - 3 * size + 1)))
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
        const forward = errorOf(() => forwardWriter(new Uint8Array(8), fields, layout));

        expect(forward).toStrictEqual(errorOf(() => new TableSizer(fields, layout)));
        expect(forward).toMatch(/^RangeError: /);
    });

    it('should reject a header longer than uint8 offsets address as a sizer rejects it', () => {
        const layout = TableLayout.create({ offsetType: 'uint8', sized: true });
        const forward = errorOf(() => forwardWriter(new Uint8Array(8), 255, layout));

        expect(forward).toStrictEqual(errorOf(() => new TableSizer(255, layout)));
        expect(forward).toMatch(/^BuildError: /);
    });

    it('should throw a BuildError for fields that end past the bytes, rather than cut the table short', () => {
        // A nested table's offsets are written without a check, so that
        // those past the end are dropped
        const writer = forwardWriter(new Uint8Array(16), 1, TableLayout.DEFAULT);
        setTable(writer, 0, 4);
        const parent = writer.startTable(4);
        setAbsent(writer, 3);
        writer.endTable(parent);

        // The root's offset, and the nested table's 4
        expect(errorOf(() => finishTable(writer, TableLayout.DEFAULT))).toBe(
            errorOf(() => {
                throw new BuildError({ kind: 'not-as-sized', written: 20, length: 16 });
            })
        );
        expect(errorOf(() => finishTable(writer, TableLayout.DEFAULT))).toBe(
            'BuildError: The fields wrote 20 bytes, more than the 16 bytes given'
        );
    });
});

describe('rooms', () => {
    it.prop([fc.nat(), fc.constantFrom(1, 2, 4, 8, 12)])(
        "should be the elements' bytes for an array of a count",
        (count, size) => {
            expect(arrayRoom(count, size)).toBe(count * size);
        }
    );

    it.prop([
        fc.oneof(
            fc.integer({ max: -1 }),
            fc.constant(1.5),
            fc.constant(Number.NaN),
            fc.constant(Number.POSITIVE_INFINITY),
            fc.constant(2 ** 53)
        )
    ])('should be NaN, which fits no bytes, for an array of a count that isn’t one', count => {
        const room = arrayRoom(count, 4);

        expect(room).toBeNaN();
        expect(16 + room <= 1024).toBe(false);
    });

    it.each([
        ['uint8', 16],
        ['uint16', 20],
        ['uint32', 28]
    ] as const)(
        'should be the count of a vector of strings, the end of each string, and 3 bytes a code unit in %s offsets',
        (offsetType, room) => {
            expect(stringVectorRoom(['a', '€😀', ''], OFFSET_SIZES[offsetType])).toBe(room);
        }
    );

    it.prop([fc.array(fc.string({ unit: 'binary' })), fc.constantFrom(...OFFSET_TYPES)])(
        'should hold a vector of strings, its count, ends and UTF-8',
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
