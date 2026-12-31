import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { DecodeError, TableReader } from 'tafla';
import type { ArraysFields } from './all_types/typescript/all-types.ts';
import { fieldsOf, SHORT, type TableShape } from './kinds.ts';
import { messageNamed } from './messages.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';

const ARRAYS = messageNamed('all_types.Arrays');
const FIELDS = fieldsOf(ARRAYS.shape as TableShape<ArraysFields>, SHORT);
const MULTIBYTE = [
    'int16',
    'uint16',
    'int32',
    'uint32',
    'int64',
    'uint64',
    'float16',
    'float32',
    'float64'
] as const;

describe.each(TARGETS)('%s', target => {
    const { Arrays, Nested, serializeArrays, serializeNested } = SCHEMAS.all_types[target];

    it.prop([FIELDS, fc.integer({ min: 0, max: 7 })])(
        'should read each element as the array getter does at any alignment',
        (fields, shift) => {
            const bytes = serializeArrays(fields);
            const slice = new Uint8Array(shift + bytes.length).subarray(shift);
            slice.set(bytes);

            const arrays = new Arrays(slice);
            for (const name of MULTIBYTE) {
                const values = arrays[name]();
                const view = arrays[`${name}View`]();
                expect(view.length()).toBe(values.length);
                for (let i = 0; i < values.length; i++) {
                    expect(view.get(i)).toBe(values[i]);
                }
                expect(() => view.get(values.length)).toThrow(RangeError);
            }
        }
    );

    it('should distinguish missing, empty and present arrays in an earlier version', () => {
        const { Record, serializeRecordV1 } = SCHEMAS.presence[target];
        const absent = new Record(serializeRecordV1({ id: 1 }));
        const empty = new Record(serializeRecordV1({ id: 2, values: [] }));
        const present = new Record(serializeRecordV1({ id: 3, values: [1, -0] }));

        expect(absent.valuesView()).toBeUndefined();
        expect(empty.valuesView()?.length()).toBe(0);
        expect(() => empty.valuesView()?.get(0)).toThrow(RangeError);
        expect(present.valuesView()?.length()).toBe(2);
        expect(present.valuesView()?.get(1)).toBe(-0);
    });

    it('should read signed zero and NaN from a nested table', () => {
        const bytes = serializeNested({
            label: '',
            outer: { count: 2, inner: { name: '', values: [-0, Number.NaN] } },
            trees: []
        });
        const view = new Nested(bytes).outer().inner().valuesView();

        expect(view.get(0)).toBe(-0);
        expect(view.get(1)).toBeNaN();
    });

    it.prop([FIELDS])(
        'should reject a truncated array even when its first element fits',
        fields => {
            const bytes = serializeArrays({ ...fields, float16: [0.5, 1] });
            const offset = new TableReader(bytes).rootOffset(11);
            const arrays = new Arrays(bytes.subarray(0, offset + 7));

            expect(() => arrays.float16View()).toThrow(DecodeError);
        }
    );
});
