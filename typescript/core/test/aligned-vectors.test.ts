import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import {
    addTable,
    addUint16Array,
    addVector,
    setUint16Array,
    BuildError,
    TableBuilder,
    TableLayout,
    TableReader,
    TableSizer
} from 'tafla';
import { setItemEndAligned, setVectorAligned } from 'tafla/generated';
import { fitsItsLayout, tables, MAX_VALUES } from './conformance/arbitraries.ts';
import { thrownBy } from './conformance/checked-in.ts';
import type {
    Alignment,
    FieldDescription,
    NestedTable,
    OffsetType,
    TableDescription
} from './conformance/description.ts';
import { readUnsigned, tablesIn, OFFSET_SIZES } from './conformance/format.ts';
import {
    buildTable,
    nestedHeaderless,
    readTable,
    writeTable,
    writeTableForward
} from './conformance/tables.ts';

// Vectors of tables whose items are padded to an alignment from the start of
// the table that holds them: `TableBuilder.setVector(items, alignment)`, and
// `setVectorAligned()` and `setItemEndAligned()` of `tafla/generated`, which a
// sizer pairs with `addVector()` and an `addTable(alignment)` before each item.

/** A headerless layout of an offset type, as a nested table has */
function headerless(offsetType: OffsetType): TableDescription['layout'] {
    return { sized: false, versioned: false, offsetType };
}

/** A table of one uint8 array, whose bytes make it `length` bytes long */
function tableOf(offsetType: OffsetType, length: number): TableDescription {
    // The array's offset and its count, and then its bytes
    const bytes = length - 2 * OFFSET_SIZES[offsetType];

    return {
        layout: headerless(offsetType),
        fields: [{ type: 'uint8[]', value: new Array<number>(bytes).fill(1) }]
    };
}

/** A table of `offsetType` that holds a vector of `items`, aligned or not */
function holding(
    offsetType: OffsetType,
    items: TableDescription[],
    alignment?: Alignment
): TableDescription {
    const nested = items.map((table): NestedTable => ({ from: 'builder', table }));
    const field: FieldDescription =
        alignment == null
            ? { type: 'vector', items: nested }
            : { type: 'vector', items: nested, alignment };

    return { layout: headerless(offsetType), fields: [field] };
}

/** A vector of a table, with where its bytes lie from the table's start */
interface VectorAt {
    field: Extract<FieldDescription, { type: 'vector' }>;
    /** The bytes of the table that holds the vector */
    bytes: Uint8Array;
    /** Where each item starts, and where the last one ends */
    bounds: number[];
}

/** The vectors of tables in a table's bytes, at any depth */
function* vectorsIn(bytes: Uint8Array, table: TableDescription): Generator<VectorAt> {
    for (const at of tablesIn(bytes, table)) {
        const offsetSize = OFFSET_SIZES[at.table.layout.offsetType];

        for (const [index, field] of at.table.fields.entries()) {
            if (field.type !== 'vector') {
                continue;
            }

            const position = at.offsets[index];
            const count = field.items.length;
            const bounds = [position + (count + 1) * offsetSize];
            for (let item = 0; item < count; item++) {
                const slot = position + (item + 1) * offsetSize;
                bounds.push(position + readUnsigned(at.bytes, slot, offsetSize));
            }

            yield { field, bytes: at.bytes, bounds };
        }
    }
}

/** How many bytes an item takes when it's written on its own */
function lengthOf({ table }: NestedTable): number {
    return buildTable(table).bytes().length;
}

/** Whether a table holds an aligned vector whose items needed padding */
function hasPaddedItems(table: TableDescription): boolean {
    const bytes = buildTable(table).bytes();

    return [...vectorsIn(bytes, table)].some(
        ({ field, bounds }) =>
            (field.alignment ?? 1) > 1 &&
            field.items.some((item, index) => bounds[index + 1] - bounds[index] > lengthOf(item))
    );
}

const TABLES = tables();
/** Tables that a sizer and its writer write too, with headerless nested tables */
const HEADERLESS_TABLES = tables().map(nestedHeaderless).filter(fitsItsLayout);

describe('vectors of tables of any alignment', () => {
    it.prop([TABLES])(
        'should start each item of an aligned vector at a multiple of its alignment, pad with zeros, and leave the last item unpadded',
        table => {
            const bytes = buildTable(table).bytes();

            for (const { field, bytes: within, bounds } of vectorsIn(bytes, table)) {
                const alignment = field.alignment ?? 1;
                const last = field.items.length - 1;

                for (const [index, item] of field.items.entries()) {
                    const start = bounds[index];
                    const end = start + lengthOf(item);
                    const padding = within.subarray(end, bounds[index + 1]);

                    expect(start % alignment).toBe(0);
                    // Up to the next multiple, and none after the last item
                    expect(padding).toHaveLength(index === last ? 0 : -end & (alignment - 1));
                    expect(padding.every(byte => byte === 0)).toBe(true);
                }
            }
        }
    );

    it.prop([HEADERLESS_TABLES])(
        'should be written alike by TableBuilder, by a sizer and its writer, and forward, and read back',
        table => {
            const expected = buildTable(table).bytes();
            const room = new Uint8Array(expected.length).fill(0xff);

            expect(writeTable(table)).toStrictEqual(expected);
            expect(writeTableForward(table, room)).toStrictEqual(expected);
            expect(readTable(expected, table)).toStrictEqual(table);
        }
    );

    it('should draw aligned vectors whose items need padding, for each alignment', async () => {
        // Otherwise the properties above would hold of unpadded items alone
        const sample = await fc.sample(HEADERLESS_TABLES, { numRuns: 400, seed: 1 });
        const alignments = new Set(
            sample.flatMap(table =>
                [...vectorsIn(buildTable(table).bytes(), table)].map(({ field }) => field.alignment)
            )
        );

        expect(sample.filter(hasPaddedItems).length).toBeGreaterThan(20);
        for (const alignment of [1, 2, 4, 8, undefined] as const) {
            expect(alignments.has(alignment)).toBe(true);
        }
    });
});

describe('aligned vectors written through the builder', () => {
    it('should pad nothing for an alignment of 1, as without one', () => {
        const items = (): TableBuilder[] =>
            [3, 0, 2].map(length => {
                const item = new TableBuilder(2);
                item.setUint8Array(new Uint8Array(length));
                item.setFloat64Array([1.5]);
                return item;
            });

        const plain = new TableBuilder(2);
        plain.setUint8(7);
        plain.setVector(items());

        const one = new TableBuilder(2);
        one.setUint8(7);
        one.setVector(items(), 1);

        expect(one.bytes()).toStrictEqual(plain.bytes());
    });

    it.each([2, 4] as const)(
        'should pad before the count for the first item, and each item for the next, for an alignment of %s',
        alignment => {
            const layout = TableLayout.create({ offsetType: 'uint8' });
            // The two offsets, the string and a byte of padding, and then
            // the vector at 5, whose first item follows its ends at 8
            const start = [2, 5, 1, 0x61, 0];
            const first = [1, 3, 9, 9, 9];
            const second = [1, 1, 8];
            const expected = new Map<Alignment, number[]>([
                // The second item at 14, a byte after the first
                [2, [...start, 2, 9, 12, ...first, 0, ...second]],
                // The second item at 16, three bytes after the first
                [4, [...start, 2, 11, 14, ...first, 0, 0, 0, ...second]]
            ]).get(alignment);

            const builder = new TableBuilder(2, layout);
            builder.setString('a');
            builder.setVector(
                [[9, 9, 9], [8]].map(values => {
                    const item = new TableBuilder(1, layout);
                    item.setUint8Array(values);
                    return item;
                }),
                alignment
            );

            expect([...builder.bytes()]).toStrictEqual(expected);
        }
    );

    it('should align the table that holds an aligned vector, even an empty one, when it is nested', () => {
        const nested = new TableBuilder(1);
        nested.setVector([], 8);

        const builder = new TableBuilder(2);
        builder.setUint8(7);
        builder.setTable(nested);

        // Two offsets and the uint8 take 9 bytes, and the table starts at 16
        expect(new TableReader(builder.bytes()).rootOffset(1)).toBe(16);
    });

    it('should set an aligned vector in a table recorded in place, as in its own builder', () => {
        const items = (): TableBuilder[] =>
            [[1.5], [], [-2, 3]].map(values => {
                const item = new TableBuilder(2);
                item.setFloat64Array(values);
                item.setUint8(values.length);
                return item;
            });

        const nested = new TableBuilder(2);
        nested.setUint8(1);
        nested.setVector(items(), 8);
        const expected = new TableBuilder(2);
        expected.setUint8(7);
        expected.setTable(nested);

        const builder = new TableBuilder(2);
        builder.setUint8(7);
        builder.setTableInPlace(2, table => {
            table.setUint8(1);
            table.setVector(items(), 8);
        });

        expect(builder.bytes()).toStrictEqual(expected.bytes());
    });
});

const NARROW_OFFSET_TYPES = ['uint8', 'uint16'] as const;

/** The detail of the BuildError that a write throws */
function buildErrorOf(write: () => unknown): unknown {
    const thrown = thrownBy(write);
    expect(thrown).toBeInstanceOf(BuildError);

    return (thrown as BuildError).detail;
}

describe('the length that the padding of an aligned vector adds', () => {
    it.each(NARROW_OFFSET_TYPES)(
        'should reject a %s table that the padding alone makes too long, whose items fit without it',
        offsetType => {
            const max = MAX_VALUES[offsetType];
            const size = OFFSET_SIZES[offsetType];
            // The vector's offset, its count and its two ends, and a first
            // item of an odd length, so that the second needs padding
            const first = 2 * size + 1;
            const second = max - 4 * size - first;
            const items = [tableOf(offsetType, first), tableOf(offsetType, second)];

            const unpadded = holding(offsetType, items);
            const bytes = buildTable(unpadded).bytes();
            expect(bytes).toHaveLength(max);
            expect(writeTable(unpadded)).toStrictEqual(bytes);

            const padded = holding(offsetType, items, 8);
            const room = new Uint8Array(max + 16);
            // Up to 8 for the first item, and then for the second
            const length = Math.ceil((Math.ceil((4 * size) / 8) * 8 + first) / 8) * 8 + second;
            expect(length).toBeGreaterThan(max);
            expect(buildErrorOf(() => buildTable(padded))).toStrictEqual({
                kind: 'too-long',
                index: 0,
                length,
                offsetType
            });
            expect(buildErrorOf(() => writeTable(padded))).toStrictEqual({
                kind: 'too-long',
                length,
                offsetType
            });
            expect(buildErrorOf(() => writeTableForward(padded, room))).toStrictEqual({
                kind: 'too-long',
                length,
                offsetType
            });
        }
    );

    it.each(NARROW_OFFSET_TYPES)(
        'should not charge a %s item of its longest for the padding after it, and reject one byte more',
        offsetType => {
            const max = MAX_VALUES[offsetType];
            const within = (length: number): TableDescription =>
                holding('uint32', [tableOf(offsetType, length), tableOf(offsetType, 8)], 8);

            // The limits are odd, so the next item is padded
            const longest = within(max);
            const bytes = buildTable(longest).bytes();
            const [{ bounds }] = vectorsIn(bytes, longest);
            expect(bounds[1] - bounds[0]).toBe(max + 1);
            expect(writeTable(longest)).toStrictEqual(bytes);
            expect(readTable(bytes, longest)).toStrictEqual(longest);

            const tooLong = within(max + 1);
            const detail = { kind: 'too-long', length: max + 1, offsetType };
            expect(buildErrorOf(() => writeTable(tooLong))).toStrictEqual(detail);
            expect(thrownBy(() => buildTable(tooLong))).toBeInstanceOf(BuildError);
        }
    );
});

describe('aligned vectors written through a sizer and its writer', () => {
    it.each([1, 2, 4, 8] as const)(
        'should size the padding of an alignment of %s after the count, where the writer puts it before',
        alignment => {
            const values = [[1], [], [2, 3]];
            const sizer = new TableSizer(2);
            sizer.addUint8();
            addVector(sizer, values.length);
            for (const value of values) {
                addTable(sizer, alignment);
                const parent = sizer.startTable(2);
                addUint16Array(sizer, value.length);
                sizer.addUint8();
                sizer.endTable(parent);
            }

            const writer = sizer.writer();
            writer.setUint8(0, 7);
            const vector = setVectorAligned(writer, 1, values.length, alignment);
            for (const [item, value] of values.entries()) {
                const parent = writer.startTable(2);
                setUint16Array(writer, 0, value);
                writer.setUint8(1, item);
                writer.endTable(parent);
                setItemEndAligned(writer, vector, item, values.length, alignment);
            }

            const builder = new TableBuilder(2);
            builder.setUint8(7);
            builder.setVector(
                values.map((value, item) => {
                    const table = new TableBuilder(2);
                    table.setUint16Array(value);
                    table.setUint8(item);
                    return table;
                }),
                alignment
            );

            // The writer throws unless it wrote exactly the bytes sized
            expect(writer.bytes()).toStrictEqual(builder.bytes());
        }
    );

    it('should take no padding for an empty vector', () => {
        const sizer = new TableSizer(2);
        sizer.addUint8();
        addVector(sizer, 0);

        const writer = sizer.writer();
        writer.setUint8(0, 7);
        setVectorAligned(writer, 1, 0, 8);

        const builder = new TableBuilder(2);
        builder.setUint8(7);
        builder.setVector([]);
        expect(writer.bytes()).toStrictEqual(builder.bytes());
    });
});
