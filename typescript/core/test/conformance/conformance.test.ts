import { describe, expect, it } from 'hypotes';
import {
    float16Bits,
    getVectorItemBytes,
    writeFloat16,
    BuildError,
    DecodeError,
    StructWriter,
    TableBuilder,
    TableReader,
    TableSizer
} from 'tafla';
import { SUITE } from './cases.ts';
import { readCheckedIn, testCases, testCheckedIn, thrownBy, validCaseNamed } from './checked-in.ts';
import { fromJsonNumber, type Suite, type TableDescription } from './description.ts';
import { writeSuite, SUITE_DIRECTORY } from './files.ts';
import { performRead } from './reads.ts';
import { buildTo } from './rejections.ts';
import {
    buildTable,
    readTable,
    writeTable,
    writeTableForward,
    DescriptionReader
} from './tables.ts';

// The checked-in suite, which the other implementations of tafla load too
const files = await readCheckedIn(SUITE_DIRECTORY, 'cases.json', [
    'valid/',
    'equivalent/',
    'invalid/'
]);
const suite = JSON.parse(files.json) as Suite;

describe('the checked-in suite (run `yarn conformance:generate` to update it)', () => {
    testCheckedIn(files, 'the generator', writeSuite(SUITE));
});

testCases('cases', suite, files);

/**
 * Whether every table nested in `table` has no header, so that a
 * `TableWriter` writes it between `startTable()` and its end, with its own
 * offset type where that differs from its parent's
 */
function nestsWithoutHeaders({ fields }: TableDescription): boolean {
    const headerless = (nested: TableDescription): boolean =>
        !nested.layout.sized && !nested.layout.versioned && nestsWithoutHeaders(nested);

    return fields.every(
        field =>
            (field.type !== 'table' || headerless(field.table)) &&
            (field.type !== 'vector' || field.items.every(item => headerless(item.table)))
    );
}

describe('valid cases whose nested tables have no header', () => {
    const cases = suite.valid.filter(({ table }) => nestsWithoutHeaders(table));

    it('should include the cases of nested tables of other offset types', () => {
        expect(cases.map(({ name }) => name)).toEqual(
            expect.arrayContaining([
                'mixed-width-readings',
                'wide-items-in-narrow-table',
                'nested-table-widths'
            ])
        );
    });

    it.each(cases)(
        'should write $name byte for byte with a sizer and its writer, and forward, each nested table with its offset type',
        ({ file, table }) => {
            const bytes = files.bytesOf(file);

            expect(writeTable(table)).toStrictEqual(bytes);
            expect(writeTableForward(table, new Uint8Array(bytes.length))).toStrictEqual(bytes);
        }
    );
});

describe('equivalent cases', () => {
    it.each(suite.equivalent)('should read $name as $case', ({ file, case: name }) => {
        const { table } = validCaseNamed(suite, name);
        expect(readTable(files.bytesOf(file), table)).toStrictEqual(table);
    });
});

describe('reads', () => {
    it.each(suite.reads)('should read $name as its value or its DecodeError', read => {
        if (read.error == null) {
            expect(performRead(read)).toStrictEqual(read.value);
            return;
        }

        const thrown = thrownBy(() => performRead(read));
        expect(thrown).toBeInstanceOf(DecodeError);
        expect((thrown as DecodeError).detail).toStrictEqual(read.error);
    });
});

describe('rejections', () => {
    it.each(suite.rejections)(
        'should reject $name with its BuildError and build its neighbour',
        ({ table, fails, error, neighbour }) => {
            const thrown = thrownBy(() => buildTo(table, fails, false));
            expect(thrown).toBeInstanceOf(BuildError);
            expect((thrown as BuildError).detail).toStrictEqual(error);

            const built = buildTo(neighbour.table, fails, neighbour.length != null);
            expect(built?.length).toBe(neighbour.length);
        }
    );
});

describe('conversions to float16', () => {
    it.each(suite.conversions)('should write $name as its bytes', ({ value, bytes }) => {
        const number = fromJsonNumber(value);
        const field = new Uint8Array([4, 0, 0, 0, ...bytes]);

        const sizer = new TableSizer(1);
        sizer.addFloat16();
        const writer = sizer.writer();
        writer.setFloat16(0, number);
        expect(writer.bytes()).toStrictEqual(field);

        const builder = new TableBuilder(1);
        builder.setFloat16(number);
        expect(builder.bytes()).toStrictEqual(field);

        const array = new TableBuilder(1);
        array.setFloat16Array([number]);
        expect(array.bytes()).toStrictEqual(new Uint8Array([4, 0, 0, 0, 1, 0, 0, 0, ...bytes]));

        const struct = new StructWriter(new Uint8Array(2));
        struct.setFloat16(number);
        expect(struct.bytes()).toStrictEqual(new Uint8Array(bytes));

        const written = new Uint8Array(2);
        writeFloat16(written, 0, number);
        expect(written).toStrictEqual(new Uint8Array(bytes));

        expect(float16Bits(number)).toBe(bytes[0] | (bytes[1] << 8));
    });

    it.each(suite.conversions)(
        'should read the bytes of $name as the float16 that it rounds to',
        ({ value, bytes }) => {
            const reader = new TableReader(new Uint8Array([4, 0, 0, 0, ...bytes]));

            // toBe() compares with Object.is, so NaN equals NaN and -0 isn't 0
            expect(reader.getFloat16(reader.rootOffset(0))).toBe(
                Math.f16round(fromJsonNumber(value))
            );
        }
    );
});

describe('the vector of strings', () => {
    it('should hold the bytes of a vector of items that are each string’s UTF-8', () => {
        // What a vector of strings adds to the format is how its items are
        // read, so the builders that write vectors from bytes write it too
        const { table } = validCaseNamed(suite, 'string-vectors');
        const [strings] = table.fields;
        if (strings.type !== 'string[]') {
            throw new Error('The first field of string-vectors is its strings');
        }

        const encoder = new TextEncoder();
        const built = buildTable({ ...table, fields: [strings] }).bytes();
        const reader = new DescriptionReader(built, table.layout);
        const items = strings.value.map(string => encoder.encode(string));

        expect(itemsOf(built)).toStrictEqual(items);
        expect(reader.readRootField(0, strings)).toStrictEqual(strings);
    });
});

/** The items of the vector that is the first field of a table of `bytes` */
function itemsOf(bytes: Uint8Array): Uint8Array[] {
    const reader = new TableReader(bytes);

    return getVectorItemBytes(reader, reader.rootOffset(0)).map(item => item.slice());
}
