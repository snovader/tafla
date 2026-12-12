/**
 * Compares how tafla and other libraries write and read strings. Each table
 * holds 16 distinct strings of one shape and nothing else, so that a call
 * spends its time on their UTF-8, and the 16 empty strings time what a call
 * takes without any. `benchmarks/README.md` describes the suite.
 */
import { bench, type Group } from '@snovader/benk';
import { printer } from '../print.ts';
import { tafla, taflaGen, CODECS, type Codec } from './codecs.ts';
import { COUNT, SHAPES } from './shapes.ts';

/** Checks that every codec reads back each shape's strings, in order */
function checkRoundTrips(codecs: Codec[]): void {
    for (const { name, strings } of SHAPES) {
        for (const codec of codecs) {
            const read = codec.deserialize(codec.serialize(strings));
            const valid =
                read.length === COUNT &&
                read.every((string, i) => string === strings[i]);

            if (!valid) {
                throw new Error(`${codec.name} didn't read back ${name}`);
            }
        }
    }
}

/**
 * Checks that tafla-gen's code writes the same tables as `TableBuilder`, and
 * lends them from the table scratch
 */
function checkSameTables(): void {
    for (const { name, strings } of SHAPES) {
        const built = tafla.serialize(strings);
        const generated = taflaGen.serialize(strings);
        const lent = taflaGen.serializeBorrowed?.(strings);

        if (!sameBytes(built, generated)) {
            throw new Error(`tafla-gen didn't write TableBuilder's ${name}`);
        }
        if (lent == null || !sameBytes(built, lent)) {
            throw new Error(`tafla-gen didn't lend TableBuilder's ${name}`);
        }
    }
}

function sameBytes(left: Uint8Array, right: Uint8Array): boolean {
    return (
        left.length === right.length &&
        left.every((byte, i) => byte === right[i])
    );
}

function groups(codecs: Codec[]): Group[] {
    return SHAPES.flatMap(({ name, strings }) => [
        {
            name: `16 × ${name}: serialize`,
            variants: codecs.map(codec => ({
                name: codec.name,
                run: () => codec.serialize(strings)
            }))
        },
        {
            name: `16 × ${name}: deserialize`,
            variants: codecs.map(codec => {
                const bytes = codec.serialize(strings);
                return {
                    name: codec.name,
                    run: () => codec.deserialize(bytes)
                };
            })
        },
        ...borrowedGroups(codecs, name, strings)
    ]);
}

/**
 * Writes into bytes that the library keeps, with each codec that can, beside
 * its write into new bytes, which the ratio compares with, and that write's
 * A/A copy
 */
function borrowedGroups(
    codecs: Codec[],
    name: string,
    strings: string[]
): Group[] {
    return codecs.flatMap(codec => {
        const { serializeBorrowed } = codec;
        if (serializeBorrowed == null) {
            return [];
        }

        const variants = [
            { name: codec.name, run: () => codec.serialize(strings) },
            {
                name: `${codec.name} borrowed`,
                run: () => serializeBorrowed(strings)
            }
        ];
        return [{ name: `16 × ${name}: borrowed`, variants, aa: true }];
    });
}

function printSizes(codecs: Codec[], print: (line: string) => void): void {
    print(
        `\nEncoded size (bytes)\n  ${''.padEnd(26)}${codecs.map(c => c.name.padStart(12)).join('')}`
    );

    for (const { name, strings } of SHAPES) {
        const sizes = codecs.map(codec =>
            String(codec.serialize(strings).length).padStart(12)
        );
        print(`  ${name.padEnd(26)}${sizes.join('')}`);
    }
}

const args = process.argv.slice(2);
const print = printer(args);

checkRoundTrips(CODECS);
checkSameTables();
await bench(groups(CODECS), { args, print });
printSizes(CODECS, print);
