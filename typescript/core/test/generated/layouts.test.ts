import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'hypotes';
import { BuildError, DecodeError, TableLayout } from 'tafla';
import { SUITE_DIRECTORY } from '../conformance/files.ts';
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

    it('should export a TableLayout that checks versions against the offset type of Page', () => {
        const layout = layouts.PAGE_LAYOUT;
        expect(layout).toBeInstanceOf(TableLayout);
        expect(layout.withVersion(255).version()).toBe(255);
        expect(() => layout.withVersion(256)).toThrow(BuildError);
        expect(layout.isVersioned()).toBe(false);
    });

    it('should find array elements after counts of each offset size', () => {
        const fields = { id: 0, name: '', values: [9, 0xffff] };
        for (const { Message, serialize } of [
            {
                Message: layouts.Uint8OffsetsVersioned,
                serialize: layouts.serializeUint8OffsetsVersioned
            },
            { Message: layouts.Uint16OffsetsSized, serialize: layouts.serializeUint16OffsetsSized },
            { Message: layouts.Uint32OffsetsSized, serialize: layouts.serializeUint32OffsetsSized }
        ]) {
            const message = new Message(serialize(fields));
            expect(message.valuesView().get(1)).toBe(0xffff);
        }
    });

    it('should write the longest table that uint16 offsets address, and throw RangeError for a longer one', () => {
        // The table's length, 3 offsets, the id, an empty string's length and
        // the array's count take 16 bytes, which leave 65,519 for 32,759
        // elements
        const longest = { id: 0, name: '', values: new Array<number>(32_759).fill(0xffff) };
        const tooLong = { ...longest, values: [...longest.values, 0] };

        const bytes = layouts.serializeUint16OffsetsSized(longest);
        expect(bytes).toHaveLength(65_534);
        expect(
            readFields(UINT16_OFFSETS_SIZED.shape, new layouts.Uint16OffsetsSized(bytes), IN_ORDER)
        ).toEqual(longest);
        expect(() => layouts.serializeUint16OffsetsSized(tooLong)).toThrow(RangeError);
    });

    it('should write the aligned pages of the suite, even into nonzero bytes', async () => {
        const fields = {
            tag: 7,
            pages: [
                { values: [1.5], label: 'a', children: [] },
                { values: [], label: '', children: [{ values: [-2], label: 'bc', children: [] }] }
            ],
            tail: 9
        };
        const file = new URL('valid/aligned-pages.bin', SUITE_DIRECTORY);
        const expected = new Uint8Array(await readFile(file));
        expect(layouts.serializeBatch(fields)).toStrictEqual(expected);
        for (const room of [0, 1000]) {
            const bytes = new Uint8Array(expected.length + room).fill(0xff);
            expect(layouts.serializeBatchInto(fields, bytes)).toStrictEqual(expected);
        }

        const pages = new layouts.Batch(expected).pages();
        expect(pages.get(0).values()).toStrictEqual(new Float64Array([1.5]));
        expect(pages.get(0).valuesView().get(0)).toBe(1.5);
        const child = pages.get(1).children()?.get(0);
        expect(child?.values()).toStrictEqual(new Float64Array([-2]));
        expect(child?.valuesView().get(0)).toBe(-2);
    });

    it('should bound a narrower page by its end and read a page of its parent’s offset type in place', async () => {
        const file = new URL('invalid/aligned-page-cut-short.bin', SUITE_DIRECTORY);
        const pages = new layouts.Batch(await readFile(file)).pages();
        expect(() => pages.get(0).values()).toThrow(DecodeError);
        expect(() => pages.get(0).valuesView()).toThrow(DecodeError);

        const bytes = layouts.serializeSmallBatch({
            first: { values: [] },
            pages: [{ values: [1.5] }]
        });
        // The vector count and item end take two bytes, then eight up to the array elements.
        bytes[bytes[1] + 1] = 2 + 8;
        const page = new layouts.SmallBatch(bytes).pages().get(0);
        expect(page.values()).toStrictEqual(new Float64Array([1.5]));
        expect(page.valuesView().get(0)).toBe(1.5);
    });

    it('should read a child past its own end only within the enclosing page', () => {
        const bytes = layouts.serializeBatch({
            tag: 0,
            pages: [{ values: [], children: [{ values: [], label: 'abc' }] }],
            tail: 0
        });
        function label(): string | undefined {
            return new layouts.Batch(bytes).pages().get(0).children()?.get(0).label();
        }

        // The batch's length and first offset precede the pages offset.
        // One count and one end precede the page, whose third offset is children.
        const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
        const pages = view.getUint16(4, true);
        const page = pages + 4;
        const children = page + bytes[page + 2];

        // Both items end with the label. The child shares the page's uint8
        // offsets, while the page has its own bounds in the uint16 batch.
        bytes[children + 1] -= 1;
        expect(label()).toBe('abc');

        view.setUint16(pages + 2, view.getUint16(pages + 2, true) - 1, true);
        expect(label).toThrow(DecodeError);
    });

    it('should read an earlier revision of a page from its first offset', () => {
        // The first page in a SmallBatch has one field. With no padding,
        // reading a later slot would read the array count as an offset.
        const first = new Uint8Array([2, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f]);
        const page = new layouts.SmallBatch(first).first();
        expect(page.values()).toStrictEqual(new Float64Array([1.5]));
        expect(page.label()).toBeUndefined();
        expect(page.children()).toBeUndefined();
    });

    it('should charge the padding after a 255-byte page to the batch alone and reject a 256-byte page before writing', () => {
        const page = { values: [], label: 'a'.repeat(246) };
        const fields = { tag: 7, pages: [page, { values: [] }], tail: 9 };
        const bytes = layouts.serializeBatch(fields);
        expect(new layouts.Batch(bytes).pages().get(0).label()).toBe(page.label);
        const into = new Uint8Array(1000).fill(0xff);
        expect(layouts.serializeBatchInto(fields, into)).toStrictEqual(bytes);
        const before = into.slice();
        page.label += 'b';
        expect(() => layouts.serializeBatch(fields)).toThrow(BuildError);
        expect(() => layouts.serializeBatchInto(fields, into)).toThrow(BuildError);
        expect(into).toStrictEqual(before);
    });

    it('should enforce the 255-byte limit of a batch even when both pages fit', () => {
        // The aligned first page ends at 16. The vector takes two bytes
        // before its page, which takes nine before its label's text.
        const page = { values: [], label: 'a'.repeat(228) };
        const fields = { first: { values: [] }, pages: [page] };
        const bytes = layouts.serializeSmallBatch(fields);
        expect(bytes).toHaveLength(255);
        expect(new layouts.SmallBatch(bytes).pages().get(0).label()).toBe(page.label);

        const into = new Uint8Array(512).fill(0xff);
        expect(layouts.serializeSmallBatchInto(fields, into)).toStrictEqual(bytes);
        const before = into.slice();
        page.label += 'b';
        expect(() => layouts.serializeSmallBatch(fields)).toThrow(BuildError);
        expect(() => layouts.serializeSmallBatchInto(fields, into)).toThrow(BuildError);
        expect(into).toStrictEqual(before);
    });
});
