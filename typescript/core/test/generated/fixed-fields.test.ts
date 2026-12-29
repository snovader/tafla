import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'hypotes';
import { DecodeError, TableReader } from 'tafla';
import { SUITE_DIRECTORY } from '../conformance/files.ts';
import { buildTable } from '../conformance/tables.ts';
import { message, scalar, struct } from './descriptions.ts';
import { SCHEMAS } from './schemas.ts';

// What's specific to the code generated from schemas/fixed_fields.tafla,
// which writes its messages and nested tables of fixed fields whole, at
// positions that the generator works out: the limits of their offsets, and
// Overflow, whose fixed fields alone are too long for its offsets, so that
// it can never be written. messages.test.ts checks every other message as
// every message, and structs.test.ts every struct.

const QUAD = { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7, h: 8 };
const BLOCK = { first: QUAD, second: QUAD, third: QUAD, fourth: QUAD };
const ORIGIN = { x: 1.5, y: -0 };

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

describe('TypeScript', () => {
    const fixed = SCHEMAS.fixed_fields.TypeScript;

    it('should read a range in place when its vector has the same offset type', () => {
        const range = { start: 7, end: 42 };
        const frame = { origin: ORIGIN, range, flags: 1 };
        const fields = { name: 'span', range, frame, ranges: [range] };
        const bytes = fixed.Span.serialize(fields);
        const vector = new TableReader(bytes).rootOffset(3);

        // Leave the item only its offsets. Range also appears in a Reading
        // with narrower offsets, where its fields must stay within the item.
        const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
        view.setUint32(vector + 4, 8 + 8, true);

        const span = new fixed.Span(bytes);
        const item = span.ranges().get(0);
        expect(item).toBeInstanceOf(fixed.Range);
        expect(item.end()).toBe(42);
        expect(item.fields()).toStrictEqual(range);
        expect(span.fields()).toStrictEqual(fields);
    });

    it('should honor an explicit end when reading a shared table directly', () => {
        const fields = { start: 7, end: 42 };
        const bytes = new Uint8Array(fixed.Range.SIZE);
        fixed.Range.writeAt(bytes, 0, fields);
        const reader = new TableReader(bytes);
        const end = bytes.length - 1;

        expect(fixed.Range.read(reader, 0)).toStrictEqual(fields);
        expect(fixed.Range.read(reader, 0, bytes.length)).toStrictEqual(fields);
        expect(() => fixed.Range.read(reader, 0, end)).toThrow(DecodeError);

        const range = new fixed.Range(reader, 0, end);
        expect(range.start()).toBe(7);
        expect(() => range.end()).toThrow(DecodeError);
        expect(() => range.fields()).toThrow(DecodeError);
    });

    it('should keep the nested range within each mixed-width item', async () => {
        const readings = [
            { origin: ORIGIN, range: { start: 7, end: 42 } },
            { origin: { x: -2, y: 3 }, range: { start: 42, end: 0xffff_ffff } }
        ];
        const valid = new URL('valid/mixed-width-readings.bin', SUITE_DIRECTORY);
        const invalid = new URL('invalid/nested-range-cut-short.bin', SUITE_DIRECTORY);
        const bytes = fixed.Series.serialize({ readings });
        expect(bytes).toStrictEqual(new Uint8Array(await readFile(valid)));
        const series = new fixed.Series(bytes);
        expect(series.fields()).toStrictEqual({ readings });
        expect(Object.is(series.readings().get(0).origin().y(), -0)).toBe(true);

        const cut = new fixed.Series(await readFile(invalid));
        const first = cut.readings().get(0);
        const range = first.range();
        expect(range).toBeInstanceOf(fixed.Range);
        expect(range.start()).toBe(7);
        expect(() => range.end()).toThrow(DecodeError);
        expect(() => range.fields()).toThrow(DecodeError);
        expect(() => first.fields()).toThrow(DecodeError);
        expect(() => cut.fields()).toThrow(DecodeError);

        // A shorter item leaves its struct incomplete, then its first slot.
        bytes[4] = 6 + 9;
        expect(() => series.readings().get(0).origin()).toThrow(DecodeError);
        bytes[4] = 6;
        expect(() => series.readings().get(0).range()).toThrow(DecodeError);
    });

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
        expect(byHand).toBe('BuildError');
        expect(() =>
            fixed.Overflow.serializeInto({ id: 1, block: BLOCK }, new Uint8Array(512))
        ).toThrow(written.slice('BuildError: '.length));
    });
});
