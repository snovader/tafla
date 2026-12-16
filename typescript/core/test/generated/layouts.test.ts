import { describe, expect, it } from 'hypotes';
import { readFields, IN_ORDER } from './kinds.ts';
import { messageNamed } from './messages.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';

// The limit of uint16 offsets in the code generated from
// schemas/layouts.tafla. messages.test.ts checks its messages, the same
// fields in every layout, as every message.

const UINT16_OFFSETS = messageNamed('layouts.Uint16Offsets');

describe.each(TARGETS)('%s', target => {
    const layouts = SCHEMAS.layouts[target];

    it('should write the longest table that uint16 offsets address, and throw RangeError for a longer one', () => {
        // 3 offsets, the id, an empty string's length and the array's count
        // take 14 bytes, which leave 65,521 for 32,760 elements
        const longest = { id: 0, name: '', values: new Array<number>(32_760).fill(0xffff) };
        const tooLong = { ...longest, values: [...longest.values, 0] };

        const bytes = layouts.Uint16Offsets.serialize(longest);
        expect(bytes).toHaveLength(65_534);
        expect(
            readFields(UINT16_OFFSETS.shape, new layouts.Uint16Offsets(bytes), IN_ORDER)
        ).toEqual(longest);
        expect(() => layouts.Uint16Offsets.serialize(tooLong)).toThrow(RangeError);
    });
});
