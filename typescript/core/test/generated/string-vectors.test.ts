import { describe, expect, it } from 'hypotes';
import { DecodeError, TableReader } from 'tafla';
import { SCHEMAS, TARGETS } from './schemas.ts';

// What's specific to the vectors of strings of schemas/all_types.tafla,
// whose getters return a StringVector: a table too long for its offsets,
// and a string that isn't valid UTF-8. messages.test.ts checks
// StringVectors and NarrowStringVectors as every message.

describe.each(TARGETS)('%s', target => {
    const allTypes = SCHEMAS.all_types[target];

    it('should throw RangeError for NarrowStringVectors too long for uint16 offsets', () => {
        const names = ['a'.repeat(0x8000), 'b'.repeat(0x8000)];

        expect(() => allTypes.NarrowStringVectors.serialize({ names, count: 0 })).toThrow(
            RangeError
        );
    });

    it('should throw DecodeError for a tag that isn’t valid UTF-8, and read the others', () => {
        const bytes = allTypes.StringVectors.serialize({
            id: 1,
            tags: ['ok', 'bad'],
            labels: { values: [] },
            entries: []
        });
        const table = new allTypes.StringVectors(bytes);
        // The second tag's first byte, after the count, two ends and 'ok'
        const reader = new TableReader(bytes);
        bytes[reader.rootOffset(1) + 3 * 4 + 2] = 0xc0;

        expect(table.tags().get(0)).toBe('ok');
        expect(() => table.tags().get(1)).toThrow(DecodeError);
        expect(() => table.tags().toArray()).toThrow(DecodeError);
    });
});
