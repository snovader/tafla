import { describe, it as example, expect } from 'hypotes';
import { it } from 'hypotes/fast-check';
import { TableReader } from 'tafla';
import { SCALAR_VALUES } from '../conformance/arbitraries.ts';
import type { EnumsFields } from './all_types/typescript/all-types.ts';
import { fieldsOf, readFields, IN_ORDER, SHORT, type TableShape } from './kinds.ts';
import { messageNamed, structNamed } from './messages.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';

// The enums of schemas/all_types.tafla: names for some of the integers of a
// type, which the generated code stores as that type, so a field of an enum
// reads any integer of it, named or not. messages.test.ts checks Enums as
// every message, schemas.test.ts the constants of every enum.

const ENUMS = messageNamed('all_types.Enums');
const MARK = structNamed('all_types.Mark');

const ENUMS_FIELDS = fieldsOf(ENUMS.shape as TableShape<EnumsFields>, SHORT);

describe.each(TARGETS)('%s', target => {
    const allTypes = SCHEMAS.all_types[target];

    it.prop([ENUMS_FIELDS])(
        'should read an array of enums in place, as an array of their integer type',
        fields => {
            const bytes = allTypes.Enums.serialize(fields);
            const enums = new allTypes.Enums(bytes);

            expect(enums.units()).toBeInstanceOf(Uint16Array);
            expect(enums.units().buffer).toBe(bytes.buffer);
            expect(enums.masks()).toBeInstanceOf(BigUint64Array);
            expect(enums.masks().buffer).toBe(bytes.buffer);
        }
    );

    it.prop([ENUMS_FIELDS])(
        'should read named and unnamed integers from an array of enums by index',
        fields => {
            const enums = new allTypes.Enums(allTypes.Enums.serialize(fields));
            const units = enums.unitsView();
            const masks = enums.masksView();

            for (const [index, unit] of enums.units().entries()) {
                expect(units.get(index)).toBe(unit);
            }
            for (const [index, mask] of enums.masks().entries()) {
                expect(masks.get(index)).toBe(mask);
            }
        }
    );

    it.prop([ENUMS_FIELDS, SCALAR_VALUES.uint8])(
        'should read any byte of an enum of uint8 as its value',
        (fields, byte) => {
            const bytes = allTypes.Enums.serialize(fields);
            bytes[new TableReader(bytes).rootOffset(0)] = byte;

            expect(new allTypes.Enums(bytes).level()).toBe(byte);
        }
    );

    example('should write the values that an enum names', () => {
        const { Level, Direction, Mask, Extent } = allTypes;
        const mark = {
            level: Level.High,
            change: allTypes.Change.Least,
            weight: 0.5,
            extent: Extent.Greatest,
            turn: { direction: Direction.Backward, mask: Mask.BeyondFloat64 }
        };

        const read = readFields(
            MARK.shape,
            new allTypes.Mark(allTypes.Mark.serialize(mark)),
            IN_ORDER
        );

        expect(read).toStrictEqual({
            level: 2,
            change: -32_768,
            weight: 0.5,
            extent: 2n ** 63n - 1n,
            turn: { direction: -1, mask: 9_007_199_254_740_993n }
        });
    });
});
