import { readdir, readFile } from 'node:fs/promises';
import { describe, expect, it } from 'hypotes';
import { DecodeError } from 'tafla';
import type { InvalidCase, Suite, ValidCase } from './description.ts';
import type { SuiteFiles } from './files.ts';
import { buildTable, readTable, DescriptionReader } from './tables.ts';

/**
 * The checked-in files of a directory of cases, which the other
 * implementations of tafla load too
 */
export interface CheckedInFiles extends SuiteFiles {
    /** The bytes of the table at `path`, relative to the description */
    bytesOf(path: string): Uint8Array;
}

/** A directory of checked-in tables, beside their description */
type TableDirectory = 'valid/' | 'equivalent/' | 'invalid/' | 'shapes/';

/**
 * Reads the text of a directory's description, and the bytes of every file
 * in the directories of its tables, whatever the description names
 */
export async function readCheckedIn(
    directory: URL,
    description: 'cases.json' | 'shapes.json',
    subdirectories: TableDirectory[]
): Promise<CheckedInFiles> {
    const json = await readFile(new URL(description, directory), 'utf8');

    const tables = new Map<string, Uint8Array>();
    for (const subdirectory of subdirectories) {
        for (const name of await readdir(new URL(subdirectory, directory))) {
            const path = `${subdirectory}${name}`;
            const bytes = await readFile(new URL(path, directory));
            // A plain Uint8Array rather than a Buffer, to compare with tafla's
            tables.set(path, new Uint8Array(bytes));
        }
    }

    const bytesOf = (path: string): Uint8Array => {
        const bytes = tables.get(path);
        if (bytes == null) {
            throw new Error(`There's no ${path} in ${directory.pathname}`);
        }

        return bytes;
    };

    return { json, tables, bytesOf };
}

/**
 * Tests that the checked-in files are the ones that `writer` writes, as
 * `generated` holds them: the description's text, the path of every table,
 * and every table's bytes
 */
export function testCheckedIn(
    files: CheckedInFiles,
    writer: string,
    generated: SuiteFiles
): void {
    it(`should describe the cases that ${writer} writes`, () => {
        expect(files.json).toBe(generated.json);
    });

    it(`should hold the tables that ${writer} writes`, () => {
        const paths = [...files.tables.keys()];
        const expected = [...generated.tables.keys()];
        expect({
            unexpected: paths.filter(path => !generated.tables.has(path)),
            missing: expected.filter(path => !files.tables.has(path))
        }).toStrictEqual({ unexpected: [], missing: [] });

        for (const [path, bytes] of generated.tables) {
            expect(files.tables.get(path), path).toStrictEqual(bytes);
        }
    });
}

/**
 * Tests a suite's valid and invalid cases with its checked-in tables: each
 * valid table reads as its description sets it out and rebuilds byte for
 * byte, and each invalid one reads as {@link expectInvalid} expects
 */
export function testCases(
    label: string,
    suite: Suite,
    files: CheckedInFiles
): void {
    describe(`valid ${label}`, () => {
        it.each(suite.valid)('should read $name', ({ file, table }) => {
            expect(readTable(files.bytesOf(file), table)).toStrictEqual(table);
        });

        it.each(suite.valid)('should rebuild $name byte for byte', valid => {
            const bytes = files.bytesOf(valid.file);
            expect(buildTable(valid.table).bytes()).toStrictEqual(bytes);
        });
    });

    describe(`invalid ${label}`, () => {
        it.each(suite.invalid)(
            'should read $name up to field $field and then throw its DecodeError',
            invalid => expectInvalid(invalid, suite, files)
        );
    });
}

/**
 * Expects an invalid case to read the fields of its valid case up to its
 * bad field, which throws a DecodeError with the detail that it gives
 */
function expectInvalid(
    { file, case: name, field, error }: InvalidCase,
    suite: Suite,
    files: CheckedInFiles
): void {
    const { table } = validCaseNamed(suite, name);
    const reader = new DescriptionReader(files.bytesOf(file), table.layout);

    for (const [index, value] of table.fields.slice(0, field).entries()) {
        expect(reader.readRootField(index, value)).toStrictEqual(value);
    }

    const bad = table.fields[field];
    const thrown = thrownBy(() => reader.readRootField(field, bad));
    expect(thrown).toBeInstanceOf(DecodeError);
    if (error != null) {
        expect((thrown as DecodeError).detail).toStrictEqual(error);
    }
}

/** The valid case of a suite that is named `name` */
export function validCaseNamed(suite: Suite, name: string): ValidCase {
    const validCase = suite.valid.find(validCase => validCase.name === name);
    if (validCase == null) {
        throw new Error(`There's no valid case ${name}`);
    }

    return validCase;
}

/** The error that `call` throws, or undefined when it returns */
export function thrownBy(call: () => unknown): unknown {
    try {
        call();
    } catch (error) {
        return error;
    }

    return undefined;
}
