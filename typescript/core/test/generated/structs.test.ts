import { describe, it as example, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { DecodeError } from 'tafla';
import { sliceOf, SLICES } from '../conformance/arbitraries.ts';
import { ELEMENT_SIZES } from '../conformance/tables.ts';
import { fieldsOf, readFields, structBytes, structTypes, IN_ORDER, SHORT } from './kinds.ts';
import { STRUCTS } from './messages.ts';
import { heldIn, TARGETS } from './schemas.ts';

// Every struct of the example schemas, which messages.ts lists, in the
// generated TypeScript and JavaScript: it writes its scalars little-endian
// at fixed offsets without padding, one struct after another in an array,
// and reads them back wherever they lie, and throws DecodeError for bytes
// that end before it.

const FILLS = fc.nat({ max: 0xff });

describe.each(TARGETS)('%s', target => {
    describe.each(heldIn(STRUCTS, target))('$name', struct => {
        const Struct = struct.classIn(target);
        const fields = fieldsOf(struct.shape, SHORT);
        const bytesOf = (values: object): Uint8Array => structBytes(struct.shape, values);

        example('should give its size, and the alignment of its largest scalar', () => {
            const sizes = structTypes(struct.shape).map(type => ELEMENT_SIZES[type]);

            expect(Struct.SIZE).toBe(sizes.reduce((sum, size) => sum + size, 0));
            expect(Struct.ALIGNMENT).toBe(Math.max(...sizes));
        });

        it.prop([fields, SLICES])(
            'should write its scalars in its SIZE bytes, little-endian at fixed offsets, and read them back wherever they lie',
            (values, slice) => {
                const bytes = Struct.serialize(values);
                const sliced = sliceOf(bytes, slice);

                expect(bytes).toStrictEqual(bytesOf(values));
                expect(readFields(struct.shape, new Struct(sliced), IN_ORDER)).toEqual(values);
                expect(Struct.read(sliced)).toEqual(values);
            }
        );

        it.prop([
            fields,
            fc.uint8Array({ maxLength: 16 }),
            fc.uint8Array({ minLength: 1, maxLength: 8 })
        ])(
            'should read its fields at any offset in longer bytes, and from their start, with its constructor and read()',
            (values, before, after) => {
                const bytes = new Uint8Array([...before, ...bytesOf(values), ...after]);
                const offset = before.length;
                const read = (at: object): unknown => readFields(struct.shape, at, IN_ORDER);

                expect(read(new Struct(bytes, offset))).toEqual(values);
                expect(Struct.read(bytes, offset)).toEqual(values);
                expect(read(new Struct(bytes.subarray(offset)))).toEqual(values);
                expect(Struct.read(bytes.subarray(offset))).toEqual(values);
            }
        );

        it.prop([
            fc.uint8Array({ maxLength: 2 * Struct.SIZE }),
            fc.oneof(fc.constant(0), fc.integer({ min: -16, max: 2 * Struct.SIZE }))
        ])("should throw DecodeError for a struct that the bytes don't hold", (bytes, offset) => {
            fc.pre(offset < 0 || offset + Struct.SIZE > bytes.length);

            expect(() => new Struct(bytes, offset)).toThrow(DecodeError);
            expect(() => Struct.read(bytes, offset)).toThrow(DecodeError);
        });

        it.prop([fc.array(fields, { maxLength: 32, size: 'max' })])(
            'should write short and long arrays of structs one after another',
            items => {
                const expected = new Uint8Array(items.flatMap(values => [...bytesOf(values)]));

                expect(Struct.serializeArray(items)).toStrictEqual(expected);
            }
        );

        it.prop([fc.array(fields, { minLength: 2, maxLength: 32, size: 'max' })])(
            'should follow the iteration order of an array of structs',
            items => {
                const reversed = items.toReversed();
                items[Symbol.iterator] = () => reversed.values();

                expect(Struct.serializeArray(items)).toStrictEqual(Struct.serializeArray(reversed));
            }
        );

        it.prop([fields, fc.nat({ max: 16 }), fc.nat({ max: 8 }), FILLS])(
            'should write at any offset in longer bytes, and leave the others as they were',
            (values, offset, after, fill) => {
                const bytes = new Uint8Array(offset + Struct.SIZE + after).fill(fill);
                Struct.writeAt(bytes, offset, values);

                const expected = new Uint8Array(bytes.length).fill(fill);
                expected.set(bytesOf(values), offset);
                expect(bytes).toStrictEqual(expected);
            }
        );

        it.prop([fields, fc.nat({ max: Struct.SIZE - 1 }), fc.nat({ max: 16 })])(
            'should throw RangeError writing past the end of the bytes',
            (values, short, offset) => {
                const bytes = new Uint8Array(offset + short);

                expect(() => Struct.writeAt(bytes, offset, values)).toThrow(RangeError);
            }
        );

        it.prop([fields, fields])(
            'should return bytes of its own from each serialize()',
            (first, second) => {
                const bytes = Struct.serialize(first);
                Struct.serialize(second);

                expect(bytes).toStrictEqual(bytesOf(first));
            }
        );
    });
});
