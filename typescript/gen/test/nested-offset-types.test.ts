import { expect, it } from 'hypotes';
import { generated, RUNTIME, TARGETS } from './generated.ts';

const SCHEMA = `
message Batch { items: [Item]; }
message Narrow (offset_type: uint16) { items: [Item]; }
table Item { value: uint32; details: Details; }
table Details {
    a: uint32; b: uint32; c: uint32; d: uint32; e: uint32;
    f: uint32; g: uint32; h: uint32; last: uint32;
}
`;
const TINY = 'message Tiny (offset_type: uint8) { items: [Item]; }';
const FIELDS = {
    items: [{ value: 7, details: { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7, h: 8, last: 9 } }]
};

interface Item {
    value(): number;
    details(): { last(): number };
    fields(): unknown;
}

interface Message {
    new (bytes: Uint8Array): { items(): { get(index: number): Item } };
    serialize(fields: typeof FIELDS): Uint8Array;
    read(bytes: Uint8Array): unknown;
}

interface Generated {
    Batch: Message;
    Narrow: Message;
}

const { BuildError, DecodeError } = (await import(RUNTIME)) as {
    BuildError: typeof Error;
    DecodeError: typeof Error;
};

function expectItemBounds(Root: Message, width: number): void {
    const bytes = Root.serialize(FIELDS);
    expect(Root.read(bytes)).toStrictEqual(FIELDS);

    // The first three slots are the vector's offset, its count and the
    // item's end. All lengths fit in one byte. Shorten only the
    // end, leaving the last byte of Details available to an in-place read.
    bytes[2 * width] -= 1;
    const item = new Root(bytes).items().get(0);
    expect(item.value()).toBe(7);

    if (width === 4) {
        expect(item.details().last()).toBe(9);
        expect(item.fields()).toStrictEqual(FIELDS.items[0]);
        expect(Root.read(bytes)).toStrictEqual(FIELDS);
    } else {
        expect(() => item.details().last()).toThrow(DecodeError);
        expect(() => item.fields()).toThrow(DecodeError);
        expect(() => Root.read(bytes)).toThrow(DecodeError);
    }
}

it.each(TARGETS)(
    "should keep each parent's item bounds when two or three widths share a table in %s",
    async target => {
        const two = (await generated('items.tafla', SCHEMA, target)) as Generated;
        const three = (await generated('items.tafla', SCHEMA + TINY, target)) as Generated & {
            Tiny: Message;
        };

        for (const { Batch, Narrow } of [two, three]) {
            expectItemBounds(Batch, 4);
            expectItemBounds(Narrow, 2);
        }
        expectItemBounds(three.Tiny, 1);
    }
);

interface TextBatch {
    serialize(fields: { items: Array<{ text: string }> }): Uint8Array;
}

it.each(TARGETS)(
    'should write the same 8-bit items with the vector ends of each parent in %s',
    async target => {
        const schema = `
            message Batch { items: [Item]; }
            ${TINY}
            table Item (offset_type: uint8) { text: string; }
        `;
        const { Batch, Tiny } = (await generated('text.tafla', schema, target)) as {
            Batch: TextBatch;
            Tiny: TextBatch;
        };
        const fields = { items: [{ text: 'é' }, { text: '' }] };
        const items = [1, 2, 0xc3, 0xa9, 1, 0];

        // Ends count from the vector's count and include both slots.
        expect(Tiny.serialize(fields)).toStrictEqual(Uint8Array.of(1, 2, 7, 9, ...items));
        expect(Batch.serialize(fields)).toStrictEqual(
            Uint8Array.of(4, 0, 0, 0, 2, 0, 0, 0, 16, 0, 0, 0, 18, 0, 0, 0, ...items)
        );

        // The text length fits in a byte. Its item needs 256 bytes.
        fields.items[0].text = 'a'.repeat(254);
        expect(() => Batch.serialize(fields)).toThrow(BuildError);
    }
);
