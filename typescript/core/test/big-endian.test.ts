import { expect, vi } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { TableLayout, TableWriter } from 'tafla';
import { dataViewOf, growing, misdescribed, proxied, typedArrayOf } from './array-likes.ts';
import { fitsItsLayout, sliceOf, tables, ARRAY_FIELDS, SLICES } from './conformance/arbitraries.ts';
import { elementTypeOf, fromJsonNumber, type TableDescription } from './conformance/description.ts';
import { readScalar, readUnsigned } from './conformance/format.ts';
import {
    buildTable,
    nestedInPlace,
    readTable,
    writeTable,
    ELEMENT_SIZES
} from './conformance/tables.ts';
import { setAttempts, writeAttempts, SCALAR_WRITES } from './scalars.ts';

// Runs tafla as if on a big-endian host. This host is little-endian, so the
// arrays it writes must come out in reverse byte order per element, which is
// little-endian on a big-endian host. The factory is synchronous, since an
// async one leaves the constants undefined while TableLayout.DEFAULT is built.
vi.mock('../source/constants.ts', () => ({
    SIZEOF_8: 1,
    SIZEOF_16: 2,
    SIZEOF_32: 4,
    SIZEOF_64: 8,
    IS_LITTLE_ENDIAN: false
}));

// A table of one float array holds its offset, its count at 4, and its
// elements from 8
const ELEMENTS = 8;

it.prop([fc.array(fc.double()), fc.boolean()])(
    'should byte-swap each element, copied or converted, on a big-endian host',
    (values, typed) => {
        const writer = new TableWriter(new Uint8Array(ELEMENTS + values.length * 4), 1);
        writer.setFloat32Array(0, typed ? Float32Array.from(values) : values);
        const bytes = writer.bytes();

        const native = new Uint8Array(Float32Array.from(values).buffer);
        const swapped = native.map((_, i) => native[i - (i % 4) + 3 - (i % 4)]);

        expect(new DataView(bytes.buffer).getUint32(4, true)).toBe(values.length);
        expect(bytes.subarray(ELEMENTS)).toStrictEqual(swapped);
    }
);

it.prop([fc.array(fc.double(), { minLength: 1, maxLength: 8 }), fc.nat(), SLICES])(
    'should throw a RangeError for an array that grows after it is counted on a big-endian host, writing nothing',
    (values, cut, slice) => {
        const counted = cut % values.length;
        // Room for the grown array, so that the count must bound the write
        const bytes = sliceOf(new Uint8Array(ELEMENTS + values.length * 8), slice);
        const writer = new TableWriter(bytes, 1);
        const before = new Uint8Array(bytes.buffer.slice(0));

        expect(() => writer.setFloat64Array(0, growing(values, counted))).toThrow(RangeError);
        expect(new Uint8Array(bytes.buffer)).toStrictEqual(before);
    }
);

it.prop([ARRAY_FIELDS])(
    'should byte-swap the elements of every array type on a big-endian host',
    field => {
        const table: TableDescription = {
            layout: { sized: false, versioned: false, offsetType: 'uint32' },
            fields: [field]
        };
        const bytes = buildTable(table).bytes();

        // Its lengths are written with DataView, little-endian on any host
        const position = readUnsigned(bytes, 0, 4);
        const type = elementTypeOf(field.type);
        const values = field.value.map((_, index) =>
            readScalar(bytes, type, position + 4 + index * ELEMENT_SIZES[type], false)
        );

        expect(values).toStrictEqual(field.value);
    }
);

const DISGUISES = { misdescribed, proxied, dataViewOf };

it.prop([
    ARRAY_FIELDS,
    fc.boolean(),
    fc.constantFrom('misdescribed' as const, 'proxied' as const, 'dataViewOf' as const)
])(
    'should byte-swap an array as its values on a big-endian host, whatever its own properties say',
    (field, forward, disguise) => {
        const type = elementTypeOf(field.type);
        const setter = `set${type[0].toUpperCase()}${type.slice(1)}Array` as const;
        const typed = (): ArrayLike<number | bigint> =>
            typedArrayOf(
                type,
                field.value.map(value =>
                    type === 'int64' || type === 'uint64' ? BigInt(value) : fromJsonNumber(value)
                )
            );
        const written = (values: ArrayLike<number | bigint>): Uint8Array => {
            const bytes = new Uint8Array(ELEMENTS + field.value.length * 8);
            const writer = forward
                ? TableWriter.forward(bytes, 1, TableLayout.DEFAULT)
                : new TableWriter(bytes, 1);
            (writer[setter as keyof TableWriter] as (index: number, values: unknown) => void).call(
                writer,
                0,
                values
            );
            return bytes;
        };

        const expected = written(disguise === 'misdescribed' ? typed() : Array.from(typed()));

        expect(written(DISGUISES[disguise](typed()))).toStrictEqual(expected);
    }
);

/** A scalar type's writes, and a value of any type for them */
const SCALAR_WRITES_OF_VALUES = fc.oneof(
    ...SCALAR_WRITES.map(writes => writes.values.map(value => ({ writes, value })))
);

it.prop([SCALAR_WRITES_OF_VALUES, fc.nat({ max: 8 }), SLICES])(
    "should write scalars little-endian on a big-endian host, as DataView's setters write them but a float16 NaN as the quiet NaN, with the write functions and TableWriter",
    ({ writes, value }, offset, slice) => {
        const bytes = sliceOf(new Uint8Array(offset + writes.size), slice);
        const written = writeAttempts(writes, bytes, offset, value);
        const set = setAttempts(writes, value, slice.fill);

        expect(written.actual).toStrictEqual(written.expected);
        expect(set.actual).toStrictEqual(set.expected);
    }
);

it.prop([tables(), SLICES])(
    'should read back the values of a table built from any description on a big-endian host',
    (table, slice) => {
        const bytes = sliceOf(buildTable(table).bytes(), slice);

        expect(readTable(bytes, table)).toStrictEqual(table);
    }
);

// TableBuilder writes through a TableWriter too, so this compares the sizer's
// count of each table with the builder's, and their calls of the writer. The
// tests above check the bytes that the builder writes through it.
it.prop([tables().map(nestedInPlace).filter(fitsItsLayout)])(
    'should count each table as long as TableBuilder does on a big-endian host, and write the same bytes',
    table => {
        expect(writeTable(table)).toStrictEqual(buildTable(table).bytes());
    }
);
