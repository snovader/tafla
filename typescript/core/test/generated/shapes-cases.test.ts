import { describe, expect, it } from 'hypotes';
import { readCheckedIn, testCheckedIn } from '../conformance/checked-in.ts';
import { TARGETS } from './schemas.ts';
import {
    read,
    serialize,
    writeShapesCases,
    SHAPES_CASES,
    SHAPES_DIRECTORY
} from './shapes-cases.ts';

// The code generated from schemas/shapes.tafla writes the tables of
// conformance/generated, which the code generated in every language writes
// and reads too

// The checked-in cases, which the other languages' tests load too
const files = await readCheckedIn(SHAPES_DIRECTORY, 'shapes.json', ['shapes/']);

function bytesOf(name: string): Uint8Array {
    return files.bytesOf(`shapes/${name}.bin`);
}

describe('the checked-in cases (run `yarn conformance:generate` to update them)', () => {
    testCheckedIn(files, 'the generated TypeScript', writeShapesCases(SHAPES_CASES));
});

describe.each(TARGETS)('%s', target => {
    it.each(SHAPES_CASES)('should write $name byte for byte', shapesCase => {
        expect(serialize(target, shapesCase)).toStrictEqual(bytesOf(shapesCase.name));
    });

    it.each(SHAPES_CASES)('should read back the fields of $name', ({ name, type, fields }) => {
        expect(read(target, type, bytesOf(name))).toEqual(fields);
    });
});
