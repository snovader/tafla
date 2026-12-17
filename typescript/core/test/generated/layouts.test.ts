import { describe, expect, it } from 'hypotes';
import { readFields, IN_ORDER } from './kinds.ts';
import { messageNamed } from './messages.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';

// The limit of uint16 offsets in the code generated from
// schemas/layouts.tafla. messages.test.ts checks its messages, the same
// fields in each layout that the other example schemas don't use, as every
// message.

const UINT16_OFFSETS_SIZED = messageNamed('layouts.Uint16OffsetsSized');

describe.each(TARGETS)('%s', target => {
    const layouts = SCHEMAS.layouts[target];

    it('should write the longest table that uint16 offsets address, and throw RangeError for a longer one', () => {
        // The table's length, 3 offsets, the id, an empty string's length and
        // the array's count take 16 bytes, which leave 65,519 for 32,759
        // elements
        const longest = { id: 0, name: '', values: new Array<number>(32_759).fill(0xffff) };
        const tooLong = { ...longest, values: [...longest.values, 0] };

        const bytes = layouts.Uint16OffsetsSized.serialize(longest);
        expect(bytes).toHaveLength(65_534);
        expect(
            readFields(UINT16_OFFSETS_SIZED.shape, new layouts.Uint16OffsetsSized(bytes), IN_ORDER)
        ).toEqual(longest);
        expect(() => layouts.Uint16OffsetsSized.serialize(tooLong)).toThrow(RangeError);
    });
});
