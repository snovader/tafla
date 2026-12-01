/**
 * Times `TableBuilder` writing tables of nested tables, from a builder for
 * each nested table and with each recorded in place, in the shapes that
 * every language's suite of nested builders writes. `--long` adds the long
 * shape, the vector of 100,000 tables of a uint32. `benchmarks/README.md`
 * describes the suite.
 */
import { bench, parseOptions, type Group } from 'benk';
import { TableReader } from 'tafla';
import { printer } from '../print.ts';
import { SHAPES, type Shape } from './shapes.ts';
import { TABLE_SHAPES } from './table-shapes.ts';

/** The option that adds the long shape, which benk's options leave out */
const LONG = '--long';

/**
 * Checks that each shape's two ways write the same bytes, of the shape's
 * length, and that they read back as the shape's values
 */
function checkShapes(shapes: readonly Shape[]): void {
    for (const { name, size, rejected, builders, inPlace, check } of shapes) {
        const built = builders();
        const recorded = inPlace();

        if (built.length !== size) {
            throw new Error(
                `The builders wrote ${built.length} bytes of the ${name}, not ${size}`
            );
        }

        const same =
            built.length === recorded.length &&
            built.every((byte, i) => byte === recorded[i]);

        if (!same) {
            throw new Error(
                `The tables in place didn't write the builders' ${name}`
            );
        }

        if (!rejected) {
            check(new TableReader(built));
        }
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
            `  ${name.padEnd(44)}${builders().length.toLocaleString('en-US').padStart(12)}`
        );
    }
}

/**
 * The shapes that benk times: those whose name matches `--filter`, as benk
 * matches it, or all of them. The check runs only these, so that the other
 * shapes' callbacks don't reach the builder's call sites before timing.
 */
function timedShapes(
    shapes: readonly Shape[],
    filter: RegExp | undefined
): readonly Shape[] {
    return filter ? shapes.filter(shape => filter.test(shape.name)) : shapes;
}

const ALL_SHAPES = [...SHAPES, ...TABLE_SHAPES];

const allArgs = process.argv.slice(2);
const args = allArgs.filter(arg => arg !== LONG);
const { filter } = parseOptions(args);
const shapes = timedShapes(
    allArgs.includes(LONG)
        ? ALL_SHAPES
        : ALL_SHAPES.filter(shape => !shape.long),
    filter
);
const print = printer(args);

checkShapes(shapes);
await bench(groups(shapes), { args, print });
printSizes(shapes, print);
