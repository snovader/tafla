import { readdir, readFile } from 'node:fs/promises';
import { describe, expect, it } from 'hypotes';
import {
    writeFloat16,
    BuildError,
    DecodeError,
    StructWriter,
    TableBuilder,
    TableReader,
    TableSizer
} from 'tafla';
import { SUITE } from './cases.ts';
import { fromJsonNumber, type Suite, type ValidCase } from './description.ts';
import { writeSuite, SUITE_DIRECTORY } from './files.ts';
import { performRead } from './reads.ts';
import { buildTo } from './rejections.ts';
import { buildTable, readTable, DescriptionReader } from './tables.ts';

const directory = SUITE_DIRECTORY;

// The checked-in suite, which the other implementations of tafla load too
const json = await readFile(new URL('cases.json', directory), 'utf8');
const suite = JSON.parse(json) as Suite;
const tables = await readTables();

async function readTables(): Promise<Map<string, Uint8Array>> {
    const tables = new Map<string, Uint8Array>();

    for (const subdirectory of ['valid/', 'equivalent/', 'invalid/']) {
        for (const name of await readdir(new URL(subdirectory, directory))) {
            const path = `${subdirectory}${name}`;
            // A plain Uint8Array rather than a Buffer, to compare with tafla's
            tables.set(path, new Uint8Array(await readFile(new URL(path, directory))));
        }
    }

    return tables;
}

function validCaseNamed(name: string): ValidCase {
    const validCase = suite.valid.find(validCase => validCase.name === name);
    if (validCase == null) {
        throw new Error(`There's no valid case ${name}`);
    }

    return validCase;
}

function bytesOf(file: string): Uint8Array {
    const bytes = tables.get(file);
    if (bytes == null) {
        throw new Error(`Missing ${file}`);
    }

    return bytes;
}

describe('the checked-in suite (run `yarn conformance:generate` to update it)', () => {
    const generated = writeSuite(SUITE);

    it('should describe the cases that the generator writes', () => {
        expect(json).toBe(generated.json);
    });

    it('should hold the tables that the generator writes', () => {
        expect(new Set(tables.keys())).toStrictEqual(new Set(generated.tables.keys()));

        for (const [path, bytes] of generated.tables) {
            expect(tables.get(path), path).toStrictEqual(bytes);
        }
    });
});

describe('valid cases', () => {
    it.each(suite.valid)('should read $name', ({ file, table }) => {
        expect(readTable(bytesOf(file), table)).toStrictEqual(table);
    });

    it.each(suite.valid)('should rebuild $name byte for byte', ({ file, table }) => {
        expect(buildTable(table).bytes()).toStrictEqual(bytesOf(file));
    });
});

describe('equivalent cases', () => {
    it.each(suite.equivalent)('should read $name as $case', ({ file, case: name }) => {
        const { table } = validCaseNamed(name);
        expect(readTable(bytesOf(file), table)).toStrictEqual(table);
    });
});

describe('invalid cases', () => {
    it.each(suite.invalid)(
        'should read $name up to field $field and then throw its DecodeError',
        ({ file, case: name, field, error }) => {
            const { table } = validCaseNamed(name);
            const reader = new DescriptionReader(bytesOf(file), table.layout);

            for (let index = 0; index < field; index++) {
                const read = reader.readRootField(index, table.fields[index]);
                expect(read).toStrictEqual(table.fields[index]);
            }

            const thrown = thrownBy(() => reader.readRootField(field, table.fields[field]));
            expect(thrown).toBeInstanceOf(DecodeError);
            if (error != null) {
                expect((thrown as DecodeError).detail).toStrictEqual(error);
            }
        }
    );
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

            if (neighbour != null) {
                const built = buildTo(neighbour.table, fails, neighbour.length != null);
                expect(built?.length).toBe(neighbour.length);
            }
        }
    );
});

/** The error that `call` throws, or undefined when it returns */
function thrownBy(call: () => unknown): unknown {
    try {
        call();
    } catch (error) {
        return error;
    }

    return undefined;
}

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
        const { table } = validCaseNamed('string-vectors');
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

    return reader.getVector(reader.rootOffset(0)).map(item => item.slice());
}
