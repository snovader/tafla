// Bundles exports of the package's build, as a consumer's bundler would,
// checks that a consumer that only reads leaves out the writers, and that
// each bundle writes and reads the tables that the build itself does, with
// the errors that it throws. `yarn package:check` runs it, and prints the
// bundles' sizes.
import type * as Tafla from 'tafla';
import {
    TableBuilder,
    type BuildErrorDetail,
    type DecodeErrorDetail
} from 'tafla';
import { Consumer, type ConsumerBundle } from './consumer.ts';

/** The package's exports, as a bundle of some of them exports them */
type Exports = Partial<typeof Tafla>;

/**
 * An entry module, which only exports what it names from tafla, so that its
 * bundle's size is tafla's code alone, and the check of the values that its
 * bundle writes and reads, which runs in this process
 */
interface Entry {
    exports: string;
    check: (bundle: Exports) => void;
}

/** The entry that exports every export of the package */
const EVERY_EXPORT = 'every export';

const ENTRIES: Record<string, Entry> = {
    readUint32: { exports: '{ readUint32 }', check: checkReadUint32 },
    TableReader: { exports: '{ TableReader }', check: checkReader },
    TableWriter: { exports: '{ TableWriter }', check: checkWriter },
    TableBuilder: { exports: '{ TableBuilder }', check: checkBuilder },
    [EVERY_EXPORT]: { exports: '*', check: checkEveryExport }
};

/**
 * The largest share of the bundle of every export that the bundle of each
 * reading entry takes. They take 11% for `readUint32` and 35% for
 * `TableReader`, and 41% and 64% when they keep `TableWriter`, as they did
 * while a static block of the class assigned the package's writes into its
 * fields, which kept the class and every write that it calls.
 */
const MAX_SHARES = new Map([
    ['readUint32', 0.25],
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
    for (const [name, { exports, check }] of Object.entries(ENTRIES)) {
        consumer.write('entry.js', `export ${exports} from 'tafla';\n`);
        const bundle = await consumer.bundle('entry.js');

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

    if (bytes > maxShare * every) {
        throw new Error(
            `The bundle of ${name} is ${bytes} bytes, more than ${maxShare} of every export's ${every}`
        );
    }
}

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

function checkReadUint32({ readUint32 }: Exports): void {
    const bytes = Uint8Array.of(0, 4, 3, 2, 1);

    assertEqual(readUint32!(bytes, 1), NUMBER, 'readUint32() read');
    assertThrows(
        () => readUint32!(bytes, 2),
        RangeError,
        'DecodeError',
        'out-of-range'
    );
}

/** Reads the nested table that the build wrote, and a truncated one */
function checkReader({ TableReader }: Exports): void {
    const bytes = nestedTable();
    const reader = new TableReader!(bytes);
    const nested = reader.rootOffset(2);

    assertEqual(reader.getUint32(reader.rootOffset(0)), NUMBER, 'uint32');
    assertEqual(reader.getString(reader.rootOffset(1)), STRING, 'string');
    assertEqual(
        reader.getUint32(reader.fieldOffset(nested, 0)),
        NESTED_NUMBER,
        'nested uint32'
    );
    assertThrows(
        () => reader.getString(reader.rootOffset(1) - 2),
        RangeError,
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

    assertBytes(writer.bytes(), expected, 'TableWriter');

    // A string longer than the bytes throws before it's written
    const short = new TableWriter!(new Uint8Array(8), 1);
    assertThrows(() => short.setString(0, STRING), RangeError, 'RangeError');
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
    assertBytes(builder.bytes(), nestedTable(), 'TableBuilder');

    const incomplete = new Builder!(2);
    incomplete.setUint32(NUMBER);
    assertThrows(
        () => incomplete.bytes(),
        RangeError,
        'BuildError',
        'incomplete'
    );
}

/**
 * Writes the strings table through a sizer that encodes its vector into the
 * string scratch, which its writer copies, and reads it back, besides the
 * checks of each other entry
 */
function checkEveryExport(bundle: Exports): void {
    checkReadUint32(bundle);
    checkReader(bundle);
    checkWriter(bundle);
    checkBuilder(bundle);

    // Each string's count and the vector's, of 4 bytes
    const take = bundle.takeStringScratch!(
        STRINGS.join('').length,
        (STRINGS.length + 1) * 4
    );
    assertEqual(take > 0, true, 'takeStringScratch() took the scratch');

    const sizer = bundle.TableSizer!.withStringScratch(
        3,
        bundle.TableLayout!.DEFAULT,
        take,
        0
    );
    sizer.addUint32();
    sizer.addString(STRING);
    sizer.addStringVector(STRINGS);
    const writer = sizer.stringScratchWriter();
    writer.setUint32(0, NUMBER);
    writer.setString(1, STRING);
    writer.setStringVector(2, STRINGS);
    const bytes = writer.bytes();
    assertBytes(bytes, stringsTable(), 'TableSizer.withStringScratch()');

    const reader = new bundle.TableReader!(bytes);
    assertEqual(
        reader.getStrings(reader.rootOffset(2)).join(),
        STRINGS.join(),
        'vector of strings'
    );
}

function assertEqual<Value extends boolean | number | string>(
    actual: Value,
    expected: Value,
    what: string
): void {
    if (!Object.is(actual, expected)) {
        throw new Error(`The bundle's ${what} is ${actual}, not ${expected}`);
    }
}

function assertBytes(
    actual: Uint8Array,
    expected: Uint8Array,
    what: string
): void {
    if (
        actual.length !== expected.length ||
        actual.some((byte, i) => byte !== expected[i])
    ) {
        throw new Error(
            `The bundle's ${what} wrote [${actual.join()}], not the build's [${expected.join()}]`
        );
    }
}

/**
 * Checks that `run` throws an error of `type` named `name`, whose detail is
 * of `kind`, or which has none. The bundle's error classes aren't the
 * build's, so they're checked by their name.
 */
function assertThrows(
    run: () => unknown,
    type: new (...args: never[]) => Error,
    name: string,
    kind?: BuildErrorDetail['kind'] | DecodeErrorDetail['kind']
): void {
    let error: unknown;
    try {
        run();
    } catch (thrown) {
        error = thrown;
    }

    if (
        !(error instanceof type) ||
        error.name !== name ||
        (error as { detail?: { kind: string } }).detail?.kind !== kind
    ) {
        throw new Error(`The bundle didn't throw its ${name}`, {
            cause: error
        });
    }
}
