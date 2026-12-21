import { describe, expect, it } from 'hypotes';
import { readFields, IN_ORDER } from './kinds.ts';
import { messageNamed } from './messages.ts';
import { SCHEMAS } from './schemas.ts';

// The limit of uint16 offsets in the code generated from
// schemas/layouts.tafla. messages.test.ts checks its messages, the same
// fields in each layout that the other example schemas don't use, as every
// message.

const UINT16_OFFSETS_SIZED = messageNamed('layouts.Uint16OffsetsSized');

describe('TypeScript', () => {
    const layouts = SCHEMAS.layouts.TypeScript;

    it('should find array elements after counts of each offset size', () => {
        const fields = { id: 0, name: '', values: [9, 0xffff] };
        for (const Message of [
            layouts.Uint8OffsetsVersioned,
            layouts.Uint16OffsetsSized,
            layouts.Uint32OffsetsSized
        ]) {
            const message = new Message(Message.serialize(fields));
            expect(message.valuesView().get(1)).toBe(0xffff);
        }
    });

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
