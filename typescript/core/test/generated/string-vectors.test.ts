import { describe, expect, it } from 'hypotes';
import { DecodeError, TableReader } from 'tafla';
import { SCHEMAS, TARGETS } from './schemas.ts';

// What's specific to the vectors of strings of schemas/all_types.tafla,
// whose getters return a StringVector. messages.test.ts checks
// StringVectors and NarrowStringVectors as every message.

describe.each(TARGETS)('%s', target => {
    const allTypes = SCHEMAS.all_types[target];

    it('should stop at each string’s end when the next field starts with invalid UTF-8', () => {
        const bytes = allTypes.serializeNarrowStringVectors({
            names: ['é', '', '東'],
            count: 0xff
        });
        const names = new allTypes.NarrowStringVectors(bytes).names();

        expect(names.get(2)).toBe('東');
        expect(names.get(1)).toBe('');
        expect(names.get(0)).toBe('é');
    });

    it('should throw RangeError for NarrowStringVectors too long for uint16 offsets', () => {
        const names = ['a'.repeat(0x8000), 'b'.repeat(0x8000)];

        expect(() => allTypes.serializeNarrowStringVectors({ names, count: 0 })).toThrow(
            RangeError
        );
    });

    it('should throw DecodeError for a tag that isn’t valid UTF-8, and read the others', () => {
        const bytes = allTypes.serializeStringVectors({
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
