import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import * as tafla from 'tafla';
import { setFloat64Array, writeFloat16, TableBuilder, TableWriter } from 'tafla';
import { sliceOf, SLICES } from './conformance/arbitraries.ts';
import { setAttempts, writeAttempts, SCALAR_WRITES } from './scalars.ts';

type NumberArrayType =
    | 'Float16'
    | 'Float32'
    | 'Float64'
    | 'Int8'
    | 'Int16'
    | 'Int32'
    | 'Uint8'
    | 'Uint16'
    | 'Uint32';

const numberTypes = [
    ['Float16', Float16Array],
    ['Float32', Float32Array],
    ['Float64', Float64Array],
    ['Int8', Int8Array],
    ['Int16', Int16Array],
    ['Int32', Int32Array],
    ['Uint8', Uint8Array],
    ['Uint16', Uint16Array],
    ['Uint32', Uint32Array]
] as const;

/** The input kinds that `values` can arrive as, holding the same numbers */
function numberInputs(values: number[]): Array<[string, ArrayLike<number>]> {
    const holey = new Array<number>(values.length);
    for (let i = 0; i < values.length; i++) {
        holey[i] = values[i];
    }

    const smis = values.map(value => (Number.isFinite(value) ? value | 0 : 0));

    return [
        ['number[] of doubles', values],
        ['number[] of SMIs', smis],
        ['holey number[]', holey],
        // oxlint-disable-next-line typescript/no-misused-spread -- An array-like object of the elements
        ['array-like object', { ...values, length: values.length }],
        ['Float64Array', Float64Array.from(values)],
        ['Float32Array', Float32Array.from(values)],
        ['Float16Array', Float16Array.from(values)],
        ['Int32Array', Int32Array.from(values)],
        ['Uint8Array', Uint8Array.from(values)]
    ];
}

const doubles = fc.array(
    fc.oneof(
        fc.double(),
        fc.constantFrom(-0, Number.NaN, 2 ** 31, -(2 ** 31) - 1, 2 ** 32),
        fc.integer()
    )
);

/** Writes `values` with the builder and reads them back with the reader */
function roundTrip(type: NumberArrayType, values: ArrayLike<number>): ArrayLike<number> {
    const builder = new TableBuilder(1);
    builder[`set${type}Array`](values);

    const reader = builder.finalize();
    return tafla[`get${type}Array`](reader, reader.rootOffset(0));
}

function expectElements(
    actual: ArrayLike<unknown>,
    expected: ArrayLike<unknown>,
    kind?: string
): void {
    expect(actual, kind).toHaveLength(expected.length);

    // toBe compares with Object.is, so -0 and NaN must match exactly
    for (let i = 0; i < expected.length; i++) {
        expect(actual[i], kind).toBe(expected[i]);
    }
}

describe.each(numberTypes)('set%sArray()', (type, TypedArray) => {
    it.prop([doubles])(
        'should convert every input kind like the typed array constructor',
        values => {
            // The element type's own typed array is copied as bytes
            const inputs = [...numberInputs(values), [type, TypedArray.from(values)] as const];

            for (const [, input] of inputs) {
                expectElements(roundTrip(type, input), TypedArray.from(input));
            }
        }
    );

    it('should convert holes like the typed array constructor', () => {
        // oxlint-disable-next-line eslint/no-sparse-arrays -- Holes are the input
        const values = [1.5, , -0, Number.NaN] as number[];

        expectElements(roundTrip(type, values), TypedArray.from(values));
    });
});

describe.each([
    ['Int64', BigInt64Array],
    ['Uint64', BigUint64Array]
] as const)('set%sArray()', (type, TypedArray) => {
    it.prop([fc.array(fc.bigInt({ min: -(2n ** 64n), max: 2n ** 64n }))])(
        'should convert every input kind like the typed array constructor',
        values => {
            const inputs: Array<ArrayLike<bigint>> = [
                values,
                // oxlint-disable-next-line typescript/no-misused-spread -- An array-like object of the elements
                { ...values, length: values.length },
                BigInt64Array.from(values, value => BigInt.asIntN(64, value)),
                BigUint64Array.from(values, value => BigInt.asUintN(64, value))
            ];

            for (const input of inputs) {
                const builder = new TableBuilder(1);
                builder[`set${type}Array`](input);

                const reader = builder.finalize();
                expectElements(
                    tafla[`get${type}Array`](reader, reader.rootOffset(0)),
                    TypedArray.from(input)
                );
            }
        }
    );

    it('should reject numbers', () => {
        const builder = new TableBuilder(1);

        expect(() => {
            builder[`set${type}Array`]([1] as unknown as bigint[]);
            builder.finalize();
        }).toThrow(TypeError);
    });
});

it.prop([doubles, fc.integer({ min: 1, max: 7 })])(
    'should convert into a slice that is unaligned for the element type',
    (values, byteOffset) => {
        // The array's offset, its count at 4, and its elements from 8
        const length = 8 + values.length * 8;

        for (const [, input] of numberInputs(values)) {
            const aligned = writeFloat64Array(new Uint8Array(length), input);

            const backing = new Uint8Array(byteOffset + length);
            const unaligned = writeFloat64Array(backing.subarray(byteOffset), input);

            expect(unaligned).toStrictEqual(aligned);
        }
    }
);

/** Writes a table of one float64 array into `bytes`, which it fills */
function writeFloat64Array(bytes: Uint8Array, values: ArrayLike<number>): Uint8Array {
    const writer = new TableWriter(bytes, 1);
    setFloat64Array(writer, 0, values);

    return writer.bytes();
}

describe.each(SCALAR_WRITES)('$type scalars', writes => {
    const { size, one, wrongType, write, set: setter } = writes;

    it.prop([writes.values, fc.nat({ max: 8 }), SLICES])(
        "should write any value with the write function as DataView's setter writes it little-endian, but a float16 NaN as the quiet NaN, or throw its error, writing nothing",
        (value, offset, slice) => {
            const bytes = sliceOf(new Uint8Array(offset + size), slice);
            const { actual, expected } = writeAttempts(writes, bytes, offset, value);

            expect(actual).toStrictEqual(expected);
        }
    );

    it.prop([writes.values, fc.nat({ max: 0xff })])(
        "should set any value with TableWriter as DataView's setter writes it little-endian, but a float16 NaN as the quiet NaN, or throw its error, writing neither the field nor its offset",
        (value, fill) => {
            const { actual, expected } = setAttempts(writes, value, fill);

            expect(actual).toStrictEqual(expected);
        }
    );

    it('should convert a value once, with the write function and with TableWriter', () => {
        const written = counting(one);
        write(new Uint8Array(size), 0, written.value);
        expect(written.conversions).toBe(1);

        const set = counting(one);
        setter(new TableWriter(new Uint8Array(4 + size), 1), 0, set.value);
        expect(set.conversions).toBe(1);
    });

    it('should throw RangeError for a write past the bytes before converting its value, and TypeError for one of the wrong type within them, writing nothing', () => {
        const bytes = new Uint8Array(size).fill(7);

        const past = counting(wrongType);
        expect(() => write(bytes, 1, past.value)).toThrow(
            new RangeError(`Write exceeds the supplied buffer: ${size} bytes at 1 of ${size}`)
        );
        expect(past.conversions).toBe(0);

        const within = counting(wrongType);
        expect(() => write(bytes, 0, within.value)).toThrow(TypeError);
        expect(within.conversions).toBe(1);

        expect(bytes).toStrictEqual(new Uint8Array(size).fill(7));
    });

    it("should throw TableWriter's RangeError for a field that doesn't fit before converting its value, and TypeError for one of the wrong type that fits, writing neither the field nor its offset", () => {
        // A table of one field, whose offset takes 4 bytes
        const short = new Uint8Array(3 + size).fill(7);
        const past = counting(wrongType);
        expect(() => setter(new TableWriter(short, 1), 0, past.value)).toThrow(
            new RangeError(`The fields need ${4 + size} bytes, more than the table's ${3 + size}`)
        );
        expect(past.conversions).toBe(0);
        expect(short).toStrictEqual(new Uint8Array(3 + size).fill(7));

        const bytes = new Uint8Array(4 + size).fill(7);
        const within = counting(wrongType);
        expect(() => setter(new TableWriter(bytes, 1), 0, within.value)).toThrow(TypeError);
        expect(within.conversions).toBe(1);
        expect(bytes).toStrictEqual(new Uint8Array(4 + size).fill(7));
    });
});

/** The float64 of `bits` */
function float64Of(bits: bigint): number {
    return new Float64Array(BigUint64Array.of(bits).buffer)[0];
}

describe('float16 NaNs', () => {
    // Values that convert to NaNs whose sign and payload an engine may keep,
    // as DataView's setter keeps the sign of undefined's NaN in Node 26
    const nans: Array<[string, unknown]> = [
        ['undefined', undefined],
        ['NaN', Number.NaN],
        ['a quiet NaN with its sign bit set', float64Of(0xfff8_0000_0000_0000n)],
        ['a quiet NaN with a payload', float64Of(0x7fff_ffff_ffff_ffffn)],
        ['a signaling NaN with a payload', float64Of(0x7ff0_0000_0000_0001n)],
        ['a signaling NaN with its sign bit set and a payload', float64Of(0xfff7_e000_0000_0000n)],
        [
            'an object that converts to a NaN with its sign bit set',
            { valueOf: () => float64Of(0xfffc_0000_0000_0001n) }
        ]
    ];

    it.each(nans)('should write %s as 0x7e00 with writeFloat16()', (_, value) => {
        const bytes = new Uint8Array(4).fill(7);
        writeFloat16(bytes, 1, value as number);

        expect(bytes).toStrictEqual(Uint8Array.of(7, 0x00, 0x7e, 7));
    });

    it.each(nans)('should set %s as 0x7e00 with TableWriter.setFloat16()', (_, value) => {
        const bytes = new Uint8Array(6).fill(7);
        new TableWriter(bytes, 1).setFloat16(0, value as number);

        expect(bytes).toStrictEqual(Uint8Array.of(4, 0, 0, 0, 0x00, 0x7e));
    });
});

/** A value that converts to `converted`, and counts its conversions */
function counting(converted: unknown): { conversions: number; value: unknown } {
    const counted = {
        conversions: 0,
        value: {
            valueOf: (): unknown => {
                counted.conversions++;
                return converted;
            }
        }
    };

    return counted;
}
