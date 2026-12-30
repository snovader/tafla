// Bundles exports of the package's build, as a consumer's bundler would,
// checks that a consumer that only reads leaves out the writers, and that
// each bundle writes and reads the tables that the build itself does, with
// the errors that it throws. `yarn package:check` runs it, and prints the
// bundles' sizes.
import assert from 'node:assert/strict';
import type { OutputOptions } from 'rolldown';
import type * as Tafla from 'tafla';
import {
    TableBuilder,
    type BuildErrorDetail,
    type DecodeErrorDetail
} from 'tafla';
import type * as Generated from 'tafla/generated';
import { Consumer, type ConsumerBundle } from './consumer.ts';

/** The exports of the package's entries, as a bundle of some of them exports them */
type Exports = Partial<typeof Tafla & typeof Generated>;

/**
 * An entry module, which only exports what it names from tafla, and from
 * `tafla/generated` if it names any of that entry's, so that its bundle's
 * size is tafla's code alone, the check of the values that its bundle writes
 * and reads, which runs in this process, and how the bundle is minified, if
 * not with rolldown's defaults
 */
interface Entry {
    exports: string;
    generated?: string;
    check: (bundle: Exports) => void;
    minify?: OutputOptions['minify'];
}

/** The entry that exports every export of the package */
const EVERY_EXPORT = 'every export';
const DEFAULT_TABLES = 'reader, sizer and writer';
const NESTED_OFFSET_TYPES = 'with nested offset types';
const CLASSES = 'TableLayout, TableReader, TableSizer, TableWriter';

const ENTRIES: Record<string, Entry> = {
    SIZEOF_8: { exports: '{ SIZEOF_8 }', check: checkConstant },
    readUint32: { exports: '{ readUint32 }', check: checkReadUint32 },
    TableReader: { exports: '{ TableReader }', check: checkReader },
    TableWriter: { exports: '{ TableWriter }', check: checkWriter },
    TableBuilder: { exports: '{ TableBuilder }', check: checkBuilder },
    [DEFAULT_TABLES]: {
        exports: `{ ${CLASSES} }`,
        check: checkReader
    },
    [NESTED_OFFSET_TYPES]: {
        exports: `{ ${CLASSES} }`,
        generated: '*',
        check: checkGeneratedEntry
    },
    [EVERY_EXPORT]: { exports: '*', check: checkEveryExport },
    'every export of both entries': {
        exports: '*',
        generated: '*',
        check: checkBothEntries
    },
    // A minifier that renames properties renames the fields that the
    // package's classes keep private to TypeScript, as `_bytes`, wherever
    // they're read and written by name. Every access to them, such as
    // `TableWriter.reserveScalar()`'s to another writer's, must be renamed
    // alike, which a name in brackets isn't.
    'every export, _ properties renamed': {
        exports: '*',
        check: checkEveryExport,
        minify: {
            compress: true,
            mangle: true,
            codegen: { removeWhitespace: true },
            mangleProps: { include: /^_/ }
        }
    }
};

/**
 * The largest share of the bundle of every export that the bundle of each
 * of these entries takes.
 *
 * `SIZEOF_8` is a constant that needs nothing else, so its bundle is 32
 * bytes. Whatever more it holds runs as the module loads, and lacks the
 * `@__PURE__` annotation that tells a bundler it's unused: the shortest,
 * `new TextEncoder()`, takes the bundle to 48 bytes, past its share of 42.
 * Rolldown drops `CHECKED`, the string scratch, `codeUnits` and `words64` even
 * without theirs, which webpack needs, so this can't tell that those are
 * missing.
 *
 * `readUint32` takes about 2.5%, up to 10% if the default layout and string
 * setup stay in the bundle. `TableReader` takes about 33%, up to 64% if it
 * keeps `TableWriter` and all its writes.
 */
const MAX_SHARES = new Map([
    ['SIZEOF_8', 0.001],
    ['readUint32', 0.04],
    ['TableReader', 0.5]
]);

/** The values of the table that the checks write and read */
const NUMBER = 0x0102_0304;
const STRING = 'tafla';
const STRINGS = ['a', 'b€', '😀'];
const NESTED_NUMBER = 7;

const bundles = new Map<string, ConsumerBundle>();
const consumer = Consumer.create();

try {
    for (const [name, entry] of Object.entries(ENTRIES)) {
        const { exports, generated, check, minify } = entry;
        consumer.write(
            'entry.js',
            `export ${exports} from 'tafla';\n${generated == null ? '' : `export ${generated} from 'tafla/generated';\n`}`
        );
        const bundle = await consumer.bundle('entry.js', minify);

        checkBundle(name, await consumer.run(bundle), check);
        bundles.set(name, bundle);
    }
} finally {
    consumer.remove();
}

const every = bundles.get(EVERY_EXPORT)!.bytes;
console.table(
    [...bundles].map(([entry, { bytes, gzipBytes }]) => ({
        entry,
        bytes,
        gzipBytes,
        share: (bytes / every).toFixed(2)
    }))
);

for (const [name, maxShare] of MAX_SHARES) {
    const { bytes } = bundles.get(name)!;

    assert.ok(
        bytes <= maxShare * every,
        `The bundle of ${name} is ${bytes} bytes, more than ${maxShare} of every export's ${every}`
    );
}

// A bundle of the classes alone leaves out the functions of
// `tafla/generated`, for nested tables of another offset type and for
// aligned vectors. Exporting their names alone accounts for less than 1% of
// the larger bundle.
const defaults = bundles.get(DEFAULT_TABLES)!.bytes;
const nested = bundles.get(NESTED_OFFSET_TYPES)!.bytes;
assert.ok(
    defaults <= 0.97 * nested,
    `Default tables take ${defaults} of ${nested} bytes with nested offset types`
);

/**
 * Runs the check of the bundle of entry `name`
 *
 * @throws {Error} If it throws, with that error as its cause.
 */
function checkBundle(
    name: string,
    bundle: Exports,
    check: (bundle: Exports) => void
): void {
    try {
        check(bundle);
    } catch (error) {
        // Rethrown from here, since Node would print the line of minified
        // code that threw, the whole bundle
        throw new Error(`The bundle of ${name} failed its check`, {
            cause: error
        });
    }
}

/** A root table of a uint32, a string and a nested table, by the build */
function nestedTable(): Uint8Array {
    const nested = new TableBuilder(1);
    nested.setUint32(NESTED_NUMBER);

    const builder = new TableBuilder(3);
    builder.setUint32(NUMBER);
    builder.setString(STRING);
    builder.setTable(nested.bytes());
    return builder.bytes();
}

/** A root table of a uint32, a string and a vector of strings, by the build */
function stringsTable(): Uint8Array {
    const builder = new TableBuilder(3);
    builder.setUint32(NUMBER);
    builder.setString(STRING);
    builder.setStringVector(STRINGS);
    return builder.bytes();
}

function checkConstant({ SIZEOF_8 }: Exports): void {
    assert.equal(SIZEOF_8, 1);
}

function checkReadUint32({ readUint32 }: Exports): void {
    const bytes = Uint8Array.of(0, 4, 3, 2, 1);

    assert.equal(readUint32!(bytes, 1), NUMBER);
    assertThrows(() => readUint32!(bytes, 2), 'DecodeError', 'out-of-range');
}

/** Reads the nested table that the build wrote, and a truncated one */
function checkReader({ TableReader }: Exports): void {
    const bytes = nestedTable();
    const reader = new TableReader!(bytes);
    const nested = reader.rootOffset(2);

    assert.equal(reader.getUint32(reader.rootOffset(0)), NUMBER);
    assert.equal(reader.getString(reader.rootOffset(1)), STRING);
    assert.equal(
        reader.getUint32(reader.fieldOffset(nested, 0)),
        NESTED_NUMBER
    );
    assertThrows(
        () => reader.getString(reader.rootOffset(1) - 2),
        'DecodeError',
        'out-of-range'
    );
}

/** Writes the strings table forward, without the builder or the sizer */
function checkWriter({ TableWriter }: Exports): void {
    const expected = stringsTable();
    const writer = new TableWriter!(new Uint8Array(expected.length), 3);
    writer.setUint32(0, NUMBER);
    writer.setString(1, STRING);
    writer.setStringVector(2, STRINGS);

    assert.deepEqual(writer.bytes(), expected);

    // A string longer than the bytes throws before it's written
    const short = new TableWriter!(new Uint8Array(8), 1);
    assertThrows(() => short.setString(0, STRING), 'RangeError');
}

/**
 * Sizes, writes and reads a vector of two tables of uint8 offsets in a table
 * of uint32 offsets, each within its own end
 */
function checkNestedOffsetTypes(bundle: Exports): void {
    const sizer = new bundle.TableSizer!(1);
    sizer.addVector(2);
    for (let i = 0; i < 2; i++) {
        const parent = sizer.startTable(1, 'uint8');
        sizer.addUint32();
        bundle.endTableWithOffsetType!(sizer, parent);
    }

    const writer = sizer.writer();
    const vector = writer.setVector(0, 2);
    for (let i = 0; i < 2; i++) {
        const parent = writer.startTable(1, 'uint8');
        writer.setUint32(0, i + 1);
        bundle.endTableWithOffsetType!(writer, parent);
        writer.setItemEnd(vector, i);
    }

    const reader = new bundle.TableReader!(writer.bytes());
    const position = reader.rootOffset(0);
    const count = reader.getVectorLength(position);
    const values = [];
    let start = position + (count + 1) * reader.offsetSize();
    for (let i = 0; i < count; i++) {
        const end = bundle.getVectorItemEnd!(reader, position, i, start);
        assert.deepEqual(
            bundle.getVectorItemBounds32!(reader, position, count, i),
            { start, end }
        );
        const field = bundle.fieldOffset8!(reader, start, 0, end, 4);
        values.push(reader.getUint32(field));
        start = end;
    }
    assert.deepEqual(values, [1, 2]);

    // A table of 256 bytes is one too long for uint8 offsets
    const long = new bundle.TableSizer!(1);
    long.addTable(1);
    const parent = long.startTable(1, 'uint8');
    long.addUint8Array(254);
    assertThrows(
        () => bundle.endTableWithOffsetType!(long, parent),
        'BuildError',
        'too-long'
    );
}

/**
 * Sizes and writes a uint8 and a vector of two tables of a float64 array,
 * each padded to 8 from the table's start, and reads the arrays in place.
 * The first table's padding lies before the vector's count, and the last
 * table has none after it.
 */
function checkAlignedVector(bundle: Exports): void {
    const values = [1.5, -2];
    const sizer = new bundle.TableSizer!(2);
    sizer.addUint8();
    sizer.addVector(values.length);
    for (let i = 0; i < values.length; i++) {
        sizer.addTable(8);
        const parent = sizer.startTable(2);
        sizer.addFloat64Array(1);
        sizer.addUint8();
        sizer.endTable(parent);
    }

    const writer = sizer.writer();
    writer.setUint8(0, 7);
    const vector = bundle.setVectorAligned!(writer, 1, values.length, 8);
    for (const [i, value] of values.entries()) {
        const parent = writer.startTable(2);
        writer.setFloat64Array(0, [value]);
        writer.setUint8(1, i);
        writer.endTable(parent);
        bundle.setItemEndAligned!(writer, vector, i, values.length, 8);
    }

    const bytes = writer.bytes();
    const reader = new bundle.TableReader!(bytes);
    const position = reader.rootOffset(1);
    const count = reader.getVectorLength(position);
    let start = position + (count + 1) * reader.offsetSize();
    for (let i = 0; i < count; i++) {
        const end = bundle.getVectorItemEnd!(reader, position, i, start);
        const array = reader.getFloat64Array(reader.fieldOffset(start, 0));

        assert.equal(start % 8, 0);
        assert.deepEqual([...array], [values[i]]);
        assert.equal(array.buffer, bytes.buffer);
        start = end;
    }
    // The last table ends with its uint8, which no padding follows
    assert.equal(start, bytes.length);
    assert.equal(bytes.length % 8, 1);
}

/** Checks every export of `tafla/generated`, with the classes of `tafla` */
function checkGeneratedEntry(bundle: Exports): void {
    checkNestedOffsetTypes(bundle);
    checkAlignedVector(bundle);
}

/** Checks every export of `tafla` and of `tafla/generated` */
function checkBothEntries(bundle: Exports): void {
    checkEveryExport(bundle);
    checkGeneratedEntry(bundle);
}

/**
 * Builds the nested table, which copies the nested table's bytes and
 * reserves its scalars, and one with a field left to set
 */
function checkBuilder({ TableBuilder: Builder }: Exports): void {
    const nested = new Builder!(1);
    nested.setUint32(NESTED_NUMBER);

    const builder = new Builder!(3);
    builder.setUint32(NUMBER);
    builder.setString(STRING);
    builder.setTable(nested.bytes());
    assert.deepEqual(builder.bytes(), nestedTable());

    const incomplete = new Builder!(2);
    incomplete.setUint32(NUMBER);
    assertThrows(() => incomplete.bytes(), 'BuildError', 'incomplete');
}

/**
 * Writes the strings table through a sizer that encodes its vector into the
 * string scratch, which its writer copies, and reads it back, besides the
 * checks of each other entry. A vector changed after the sizer encoded it is
 * written as the sizer encoded it, which only a writer that copies it does.
 */
function checkEveryExport(bundle: Exports): void {
    checkReadUint32(bundle);
    checkReader(bundle);
    checkWriter(bundle);
    checkBuilder(bundle);

    const strings = [...STRINGS];
    // Each string's count and the vector's, of 4 bytes
    const take = bundle.takeStringScratch!(
        strings.join('').length,
        (strings.length + 1) * 4
    );
    assert.ok(take > 0, "takeStringScratch() didn't take the scratch");

    const sizer = bundle.TableSizer!.withStringScratch(
        3,
        bundle.TableLayout!.DEFAULT,
        take,
        0
    );
    sizer.addUint32();
    sizer.addString(STRING);
    sizer.addStringVector(strings);
    const writer = sizer.stringScratchWriter();
    strings[0] = 'z';
    writer.setUint32(0, NUMBER);
    writer.setString(1, STRING);
    writer.setStringVector(2, strings);
    const bytes = writer.bytes();
    assert.deepEqual(bytes, stringsTable());

    const reader = new bundle.TableReader!(bytes);
    assert.deepEqual(reader.getStrings(reader.rootOffset(2)), STRINGS);
}

/**
 * Checks that `run` throws a `RangeError` named `name`, whose detail is of
 * `kind`, or which has none. The bundle's error classes aren't the build's,
 * so they're checked by their name.
 */
function assertThrows(
    run: () => unknown,
    name: string,
    kind?: BuildErrorDetail['kind'] | DecodeErrorDetail['kind']
): void {
    assert.throws(
        run,
        (error: unknown) =>
            error instanceof RangeError &&
            error.name === name &&
            (error as { detail?: { kind: string } }).detail?.kind === kind
    );
}
