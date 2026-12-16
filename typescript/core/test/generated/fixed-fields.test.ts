import { describe, expect, it } from 'hypotes';
import { TableScratch } from 'tafla';
import { buildTable } from '../conformance/tables.ts';
import { message, scalar, struct } from './descriptions.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';

// What's specific to the code generated from schemas/fixed_fields.tafla,
// which writes its messages and nested tables of fixed fields whole, at
// positions that the generator works out: the limits of their offsets, and
// Overflow, whose fixed fields alone are too long for its offsets, so that
// it can never be written. messages.test.ts checks every other message as
// every message, and structs.test.ts every struct.

const QUAD = { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7, h: 8 };
const BLOCK = { first: QUAD, second: QUAD, third: QUAD, fourth: QUAD };
const ORIGIN = { x: 1.5, y: -0 };

/** The scratch that messages are lent from */
const scratch = new TableScratch();

/** The layout of Overflow, from its attributes */
const OVERFLOW = { sized: false, versioned: false, offsetType: 'uint8' } as const;

/** The bytes that `write` returns, or the class and message of what it throws */
function outcomeOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write();
    } catch (error) {
        return error instanceof Error
            ? `${error.constructor.name}: ${error.message}`
            : String(error);
    }
}

/** The class of what `write` throws, or its bytes */
function classOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write();
    } catch (error) {
        return error instanceof Error ? error.constructor.name : String(error);
    }
}

describe.each(TARGETS)('%s', target => {
    const fixed = SCHEMAS.fixed_fields[target];

    it('should write a Tagged of 255 bytes, and throw the sizer’s BuildError for one more byte of label', () => {
        // The header, offsets, fields and length take 18 of the 255 bytes
        const fits = fixed.Tagged.serialize({ id: 1, position: ORIGIN, label: 'a'.repeat(237) });
        expect(fits).toHaveLength(255);
        expect(new fixed.Tagged(fits).label()).toBe('a'.repeat(237));

        expect(
            outcomeOf(() =>
                fixed.Tagged.serialize({ id: 1, position: ORIGIN, label: 'a'.repeat(238) })
            )
        ).toBe("BuildError: The table's fields make it 256 bytes, too long for uint8 offsets");
        expect(
            outcomeOf(() =>
                fixed.Tagged.serializeBorrowed(scratch, {
                    id: 1,
                    position: ORIGIN,
                    label: 'a'.repeat(238)
                })
            )
        ).toBe("BuildError: The table's fields make it 256 bytes, too long for uint8 offsets");
    });

    it('should write Overflow, whose fixed fields alone are too long for uint8 offsets, field by field and throw as TableBuilder does', () => {
        const byHand = classOf(() =>
            buildTable(
                message(OVERFLOW, [
                    scalar('uint8', 1),
                    struct(Array.from({ length: 32 }, (_, i) => ['float64', (i % 8) + 1] as const))
                ])
            ).bytes()
        );

        // The offsets, the id and then the block's 256 bytes
        const written = outcomeOf(() => fixed.Overflow.serialize({ id: 1, block: BLOCK }));
        expect(written).toBe(
            "BuildError: The table's fields make it 259 bytes, too long for uint8 offsets"
        );
        expect(
            outcomeOf(() => fixed.Overflow.serializeBorrowed(scratch, { id: 1, block: BLOCK }))
        ).toBe(written);
        expect(byHand).toBe('BuildError');
        expect(() =>
            fixed.Overflow.serializeInto({ id: 1, block: BLOCK }, new Uint8Array(512))
        ).toThrow(written.slice('BuildError: '.length));
    });
});
