/**
 * Times `TableBuilder` writing tables of nested tables, from a builder for
 * each nested table and with each recorded in place, in the shapes that
 * every language's suite of nested builders writes. `--long` adds the long
 * shape, the vector of 100,000 tables of a uint32. `benchmarks/README.md`
 * describes the suite.
 */
import { bench, parseOptions, type Group } from 'benk';
import { TableReader } from 'tafla';
import { SHAPES, type Shape } from './shapes.ts';

/** The option that adds the long shape, which benk's options leave out */
const LONG = '--long';

/**
 * Checks that each shape's two ways write the same bytes, and that they read
 * back as the shape's values
 */
function checkShapes(shapes: readonly Shape[]): void {
    for (const { name, builders, inPlace, check } of shapes) {
        const built = builders();
        const recorded = inPlace();
        const same =
            built.length === recorded.length &&
            built.every((byte, i) => byte === recorded[i]);

        if (!same) {
            throw new Error(
                `The tables in place didn't write the builders' ${name}`
            );
        }

        check(new TableReader(built));
    }
}

function groups(shapes: readonly Shape[]): Group[] {
    return shapes.map(({ name, builders, inPlace }) => ({
        name,
        variants: [
            { name: 'builders', run: builders },
            { name: 'in place', run: inPlace }
        ]
    }));
}

function printSizes(
    shapes: readonly Shape[],
    print: (line: string) => void
): void {
    print('\nEncoded size (bytes)');

    for (const { name, builders } of shapes) {
        print(
            `  ${name.padEnd(40)}${builders().length.toLocaleString('en-US').padStart(12)}`
        );
    }
}

/**
 * Prints a line where benk prints its tables: to stdout, or to stderr when
 * `--json -` writes the results there
 */
function printer(args: readonly string[]): (line: string) => void {
    const { json } = parseOptions(args);

    return json === '-'
        ? line => console.error(line)
        : line => console.log(line);
}

const allArgs = process.argv.slice(2);
const args = allArgs.filter(arg => arg !== LONG);
const shapes = allArgs.includes(LONG)
    ? SHAPES
    : SHAPES.filter(shape => !shape.long);
const print = printer(args);

checkShapes(shapes);
await bench(groups(shapes), { args, print });
printSizes(shapes, print);
