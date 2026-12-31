import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import {
    addString,
    addTable,
    getStruct,
    setString,
    setTable,
    BuildError,
    DecodeError,
    TableReader,
    TableSizer
} from 'tafla';
import {
    endTableWithOffsetType,
    fieldOffset8,
    fieldOffset16,
    fieldOffset32,
    getVectorItemBounds,
    getVectorItemBounds8,
    getVectorItemBounds16,
    getVectorItemBounds32,
    getVectorItemReader
} from 'tafla/generated';
import { fitsItsLayout, tables, MAX_VALUES, OFFSET_TYPES } from './conformance/arbitraries.ts';
import { thrownBy } from './conformance/checked-in.ts';
import type {
    FieldDescription,
    NestedTable,
    OffsetType,
    TableDescription
} from './conformance/description.ts';
import { OFFSET_SIZES } from './conformance/format.ts';
import {
    buildTable,
    layoutOf,
    nestedHeaderless,
    readTable,
    writeTable,
    writeTableForward,
    DescriptionMismatch,
    DescriptionReader
} from './conformance/tables.ts';

// Nested tables whose offset type differs from their parent's: the tables
// that a `TableSizer` and a `TableWriter` start with an offset type, which
// `TableBuilder` writes through them, and the reads of `tafla/generated`,
// which keep such a table within its item's end.

const FIELD_OFFSETS = {
    uint8: fieldOffset8,
    uint16: fieldOffset16,
    uint32: fieldOffset32
};

const ITEM_BOUNDS = {
    uint8: getVectorItemBounds8,
    uint16: getVectorItemBounds16,
    uint32: getVectorItemBounds32
};

/** A headerless layout of an offset type, as a nested table has */
function headerless(offsetType: OffsetType): TableDescription['layout'] {
    return { sized: false, versioned: false, offsetType };
}

/** Whether a table nested in `table`, at any depth, changes the offset type */
function changesOffsetType({ layout, fields }: TableDescription): boolean {
    const changes = ({ table }: NestedTable): boolean =>
        table.layout.offsetType !== layout.offsetType || changesOffsetType(table);

    return fields.some(
        field =>
            (field.type === 'table' && changes(field)) ||
            (field.type === 'vector' && field.items.some(changes))
    );
}

/** Whether a table nested in a table nested in `table` changes the offset type */
function changesOffsetTypeTwoDeep({ fields }: TableDescription): boolean {
    return fields.some(
        field =>
            (field.type === 'table' && changesOffsetType(field.table)) ||
            (field.type === 'vector' && field.items.some(item => changesOffsetType(item.table)))
    );
}

/**
 * Tables whose nested tables, two deep, have no header and any offset type
 * each: narrower than their parent's, wider, or the same
 */
const MIXED_TABLES = tables().map(nestedHeaderless).filter(fitsItsLayout);

describe('tables of mixed offset types', () => {
    it.prop([MIXED_TABLES])(
        'should be written alike by TableBuilder, by a sizer and its writer, and forward, and read back',
        table => {
            const expected = buildTable(table).bytes();
            const room = new Uint8Array(expected.length);

            expect(writeTable(table)).toStrictEqual(expected);
            expect(writeTableForward(table, room)).toStrictEqual(expected);
            expect(readTable(expected, table)).toStrictEqual(table);
        }
    );

    it('should draw tables that change the offset type, also two deep', async () => {
        // Otherwise the property above would hold of tables of one offset
        // type alone
        const sample = await fc.sample(MIXED_TABLES, { numRuns: 200, seed: 1 });

        expect(sample.filter(changesOffsetType).length).toBeGreaterThan(20);
        expect(sample.filter(changesOffsetTypeTwoDeep).length).toBeGreaterThan(5);
    });
});

/** A vector of items of one offset type in a table of another */
interface ItemsOfAnotherOffsetType {
    table: TableDescription;
    /** The item that's corrupted and read */
    index: number;
}

/** The table that holds `items`, of another offset type, and then `tail` */
function tableOfItems(
    parentType: OffsetType,
    items: TableDescription[],
    tail: Uint8Array
): TableDescription {
    return {
        layout: headerless(parentType),
        fields: [
            {
                type: 'vector',
                items: items.map((table): NestedTable => ({
                    from: 'builder',
                    table: nestedHeaderless(table)
                }))
            },
            { type: 'uint8[]', value: [...tail] }
        ]
    };
}

function itemTablesIn(parentType: OffsetType): fc.Arbitrary<ItemsOfAnotherOffsetType> {
    const offsetTypes = OFFSET_TYPES.filter(type => type !== parentType);
    const items = fc.array(tables({ offsetTypes, headerless: true, minFields: 1 }), {
        minLength: 1,
        maxLength: 3
    });

    return fc
        .tuple(items, fc.nat(), fc.uint8Array({ maxLength: 8 }))
        .map(([items, index, tail]): ItemsOfAnotherOffsetType => ({
            table: tableOfItems(parentType, items, tail),
            index: index % items.length
        }));
}

const ITEM_TABLES: fc.Arbitrary<ItemsOfAnotherOffsetType> = fc
    .constantFrom(...OFFSET_TYPES)
    .chain(itemTablesIn)
    .filter(({ table }) => fitsItsLayout(table));

/** Bytes written at an offset into an item, which wraps to its length */
const ITEM_CORRUPTIONS = fc.array(
    fc.record({
        at: fc.nat(),
        bytes: fc.array(fc.oneof(fc.integer({ min: 0, max: 0xff }), fc.constant(0xff)), {
            minLength: 1,
            maxLength: 4
        })
    }),
    { maxLength: 3 }
);

describe('a vector item of another offset type than its table', () => {
    it.each(OFFSET_TYPES)(
        'should allow a %s slot and a scalar to end exactly at the item boundary',
        offsetType => {
            const width = OFFSET_SIZES[offsetType];
            const table = 1;
            const value = table + width;
            const end = value + 4;
            const bytes = new Uint8Array(end + 1);
            bytes[table] = width;
            const reader = new TableReader(bytes);
            const offset = FIELD_OFFSETS[offsetType];

            expect(offset(reader, table, 0, value)).toBe(value);
            expect(() => offset(reader, table, 0, value - 1)).toThrow(DecodeError);
            expect(offset(reader, table, 0, end, 4)).toBe(value);
            expect(() => offset(reader, table, 0, end - 1, 4)).toThrow(DecodeError);

            bytes.buffer.transfer();
            expect(() => offset(reader, table, 0, end, 4)).toThrow(DecodeError);
        }
    );

    it.prop([ITEM_TABLES, ITEM_CORRUPTIONS, fc.uint8Array({ maxLength: 64 })])(
        'should read every field as the same value or DecodeError whatever its bytes hold and whatever follows its end',
        ({ table, index }, corruptions, tail) => {
            const bytes = buildTable(table).bytes();
            const { start, end } = boundsOf(bytes, table, index);

            // Any bytes within the item, and then any bytes after it, in
            // place of the items and the field that follow
            const corrupted = bytes.slice();
            for (const { at, bytes: written } of corruptions) {
                const position = start + (at % (end - start));
                corrupted.set(written.slice(0, end - position), position);
            }
            const followed = new Uint8Array(end + tail.length);
            followed.set(corrupted.subarray(0, end));
            followed.set(tail, end);

            const read = readItem(corrupted, table, index);
            expect(readItem(followed, table, index)).toStrictEqual(read);
            expect(readItem(corrupted.slice(0, end), table, index)).toStrictEqual(read);
        }
    );

    it.prop([ITEM_TABLES])(
        'should have the same bounds from the read of its vector’s offset type, which end where the next item starts',
        ({ table, index }) => {
            const bytes = buildTable(table).bytes();
            const reader = new TableReader(bytes, layoutOf(table.layout));
            const position = reader.rootOffset(0);
            const count = reader.getVectorLength(position);
            const bounds = ITEM_BOUNDS[table.layout.offsetType];

            const item = getVectorItemBounds(reader, position, count, index);
            expect(bounds(reader, position, count, index)).toStrictEqual(item);
            expect(item.start).toBe(reader.getVectorItemOffset(position, count, index));
            if (index + 1 < count) {
                expect(item.end).toBe(reader.getVectorItemOffset(position, count, index + 1));
            }
        }
    );
});

/** The start and end of item `index` of the vector that is a table's first field */
function boundsOf(
    bytes: Uint8Array,
    table: TableDescription,
    index: number
): { start: number; end: number } {
    const reader = new TableReader(bytes, layoutOf(table.layout));
    const position = reader.rootOffset(0);
    const count = reader.getVectorLength(position);

    return getVectorItemBounds(reader, position, count, index);
}

/**
 * Reads item `index` of the vector that is a table's first field, within
 * its bounds: every field as its description sets it out, through a reader
 * of the item's layout, and every field's position and a scalar or struct
 * of each size there, through the vector's reader and the item's end.
 * Returns the value, the detail of the DecodeError, or the mismatch of each.
 */
function readItem(bytes: Uint8Array, table: TableDescription, index: number): unknown[] {
    const [vector] = table.fields;
    if (vector.type !== 'vector') {
        throw new TypeError('The first field is the vector');
    }
    const item = vector.items[index].table;

    const reader = new TableReader(bytes, layoutOf(table.layout));
    const position = reader.rootOffset(0);
    const count = reader.getVectorLength(position);
    const { start, end } = getVectorItemBounds(reader, position, count, index);

    const itemReader = getVectorItemReader(reader, position, count, index, layoutOf(item.layout));
    const description = new DescriptionReader(itemReader.bytes(), item.layout);
    const fieldOffset = FIELD_OFFSETS[item.layout.offsetType];
    const readBytes = (fieldIndex: number, size: number): number[] => {
        const at = fieldOffset(reader, start, fieldIndex, end, size);
        return [...getStruct(reader, at, size)];
    };

    const sizes = [1, 2, 4, 8];

    return item.fields.map((field, fieldIndex) => ({
        value: outcomeOf(() => readRootField(description, fieldIndex, field)),
        offset: outcomeOf(() => fieldOffset(reader, start, fieldIndex, end) - start),
        bytes: sizes.map(size => outcomeOf(() => readBytes(fieldIndex, size)))
    }));
}

/** A field as its description sets it out, or how the bytes read differ */
function readRootField(reader: DescriptionReader, index: number, field: FieldDescription): unknown {
    try {
        return reader.readRootField(index, field);
    } catch (error) {
        if (error instanceof DescriptionMismatch) {
            return { mismatch: error.message };
        }

        throw error;
    }
}

/** What a read returns, or the detail of the DecodeError that it throws */
function outcomeOf(read: () => unknown): unknown {
    try {
        return read();
    } catch (error) {
        // Neither a RangeError, which DecodeError extends, nor any other error
        expect(error).toBeInstanceOf(DecodeError);
        return { detail: (error as DecodeError).detail };
    }
}

/**
 * A headerless table of exactly `length` bytes: the offset and the count of
 * a `uint8[]`, and its elements
 */
function tableOf(offsetType: OffsetType, length: number): TableDescription {
    const elements = length - 2 * OFFSET_SIZES[offsetType];
    const value = new Array<number>(elements).fill(7);

    return { layout: headerless(offsetType), fields: [{ type: 'uint8[]', value }] };
}

/** A headerless table that holds `child` alone, in a field or as an item */
function holding(
    offsetType: OffsetType,
    child: TableDescription,
    inVector: boolean
): TableDescription {
    const nested: NestedTable = { from: 'builder', table: child };
    const field: FieldDescription = inVector
        ? { type: 'vector', items: [nested] }
        : { type: 'table', alignment: 1, ...nested };

    return { layout: headerless(offsetType), fields: [field] };
}

/** The bytes before a lone child: the offset, and a vector's count and end */
function bytesBefore(offsetType: OffsetType, inVector: boolean): number {
    return (inVector ? 3 : 1) * OFFSET_SIZES[offsetType];
}

/** The detail of the BuildError that a write throws */
function buildErrorOf(write: () => unknown): unknown {
    const thrown = thrownBy(write);
    expect(thrown).toBeInstanceOf(BuildError);

    return (thrown as BuildError).detail;
}

const NARROW_OFFSET_TYPES = ['uint8', 'uint16'] as const;
const LIMITS = NARROW_OFFSET_TYPES.flatMap(offsetType => [
    { offsetType, place: 'field', inVector: false },
    { offsetType, place: 'vector', inVector: true }
]);

describe('the length that a nested table’s offset type addresses', () => {
    it.each(LIMITS)(
        'should write and read a $offsetType table of its longest in a $place of a uint32 table, and reject one byte more',
        ({ offsetType, inVector }) => {
            const max = MAX_VALUES[offsetType];
            const within = (length: number): TableDescription =>
                holding('uint32', tableOf(offsetType, length), inVector);

            const longest = within(max);
            const bytes = writeTable(longest);
            const room = new Uint8Array(bytes.length + 1);
            expect(bytes).toHaveLength(bytesBefore('uint32', inVector) + max);
            expect(buildTable(longest).bytes()).toStrictEqual(bytes);
            expect(writeTableForward(longest, room)).toStrictEqual(bytes);
            expect(readTable(bytes, longest)).toStrictEqual(longest);

            const tooLong = within(max + 1);
            const detail = { kind: 'too-long', length: max + 1, offsetType };
            expect(buildErrorOf(() => writeTable(tooLong))).toStrictEqual(detail);
            expect(buildErrorOf(() => writeTableForward(tooLong, room))).toStrictEqual(detail);
            expect(thrownBy(() => buildTable(tooLong))).toBeInstanceOf(BuildError);
        }
    );

    it.each(LIMITS)(
        'should reject a $offsetType table that a wider table in its $place makes one byte too long, though that table fits its own offsets',
        ({ offsetType, inVector }) => {
            const max = MAX_VALUES[offsetType];
            const longestChild = max - bytesBefore(offsetType, inVector);
            const within = (length: number): TableDescription => {
                const child = tableOf('uint32', length);
                const parent = holding(offsetType, child, inVector);

                return holding('uint32', parent, false);
            };

            const longest = within(longestChild);
            const bytes = writeTable(longest);
            const room = new Uint8Array(bytes.length + 1);
            expect(bytes).toHaveLength(4 + max);
            expect(buildTable(longest).bytes()).toStrictEqual(bytes);
            expect(readTable(bytes, longest)).toStrictEqual(longest);

            const tooLong = within(longestChild + 1);
            const detail = { kind: 'too-long', length: max + 1, offsetType };
            expect(buildErrorOf(() => writeTable(tooLong))).toStrictEqual(detail);
            expect(buildErrorOf(() => writeTableForward(tooLong, room))).toStrictEqual(detail);
            expect(thrownBy(() => buildTable(tooLong))).toBeInstanceOf(BuildError);
        }
    );

    it.each(LIMITS)(
        'should reject a $offsetType root that a wider table in its $place makes one byte too long',
        ({ offsetType, inVector }) => {
            const max = MAX_VALUES[offsetType];
            const longestChild = max - bytesBefore(offsetType, inVector);
            const root = (length: number): TableDescription =>
                holding(offsetType, tableOf('uint32', length), inVector);

            const longest = root(longestChild);
            const bytes = writeTable(longest);
            expect(bytes).toHaveLength(max);
            expect(buildTable(longest).bytes()).toStrictEqual(bytes);

            expect(buildErrorOf(() => writeTable(root(longestChild + 1)))).toStrictEqual({
                kind: 'too-long',
                length: max + 1,
                offsetType
            });
        }
    );

    it('should check a table against its own offset type before the padding of what follows it', () => {
        // A uint8 table of 255 bytes, and then a float64[], whose count is
        // padded to align its elements
        const table: TableDescription = {
            layout: headerless('uint32'),
            fields: [
                {
                    type: 'table',
                    from: 'builder',
                    alignment: 1,
                    table: tableOf('uint8', 255)
                },
                { type: 'float64[]', value: [1.5] }
            ]
        };

        const bytes = writeTable(table);
        expect(buildTable(table).bytes()).toStrictEqual(bytes);
        expect(readTable(bytes, table)).toStrictEqual(table);
    });
});

describe('startTable() with an offset type', () => {
    it('should throw RangeError for a value that is no offset type, on the sizer and the writer', () => {
        const sizer = new TableSizer(1);
        addTable(sizer, 1);
        expect(() => sizer.startTable(1, 'uint64' as OffsetType)).toThrow(RangeError);
        expect(() => sizer.startTable(1, 1 as unknown as OffsetType)).toThrow(RangeError);

        const parent = sizer.startTable(1, 'uint8');
        sizer.addUint8();
        endTableWithOffsetType(sizer, parent);

        const writer = sizer.writer();
        setTable(writer, 0, 1);
        expect(() => writer.startTable(1, 'uint64' as OffsetType)).toThrow(RangeError);
    });

    it('should give the parent its offset type back, for the fields that follow the table', () => {
        // After a table of 1-byte offsets that holds one of 2-byte offsets
        // and a string, the root's string has a 4-byte length again
        const sizer = new TableSizer(2);
        addTable(sizer, 1);
        const outer = sizer.startTable(2, 'uint8');
        addTable(sizer, 1);
        const inner = sizer.startTable(1, 'uint16');
        sizer.addUint8();
        endTableWithOffsetType(sizer, inner);
        addString(sizer, 'a');
        endTableWithOffsetType(sizer, outer);
        addString(sizer, 'bc');

        const writer = sizer.writer();
        setTable(writer, 0, 1);
        const writerOuter = writer.startTable(2, 'uint8');
        setTable(writer, 0, 1);
        const writerInner = writer.startTable(1, 'uint16');
        writer.setUint8(0, 5);
        endTableWithOffsetType(writer, writerInner);
        setString(writer, 1, 'a');
        endTableWithOffsetType(writer, writerOuter);
        setString(writer, 1, 'bc');

        // The root's offsets, 8 and 15. The outer table's, 2 and 5, the
        // inner table's offset, 2, and uint8, and the string 'a'. Then 'bc'.
        const expected = [
            [8, 0, 0, 0, 15, 0, 0, 0],
            [2, 5, 2, 0, 5, 1, 97],
            [2, 0, 0, 0, 98, 99]
        ];
        expect(writer.bytes()).toStrictEqual(new Uint8Array(expected.flat()));
    });
});
