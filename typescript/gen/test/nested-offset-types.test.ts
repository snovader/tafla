import { expect, it } from 'hypotes';
import { generated, RUNTIME, TARGETS } from './generated.ts';

const SCHEMA = `
message Batch { items: [Item]; }
table Item { value: uint32; details: Details; }
table Details {
    a: uint32; b: uint32; c: uint32; d: uint32; e: uint32;
    f: uint32; g: uint32; h: uint32; last: uint32;
}
`;
const NARROW = 'message Narrow (offset_type: uint16) { items: [Item]; }';
const TINY = 'message Tiny (offset_type: uint8) { items: [Item]; }';
const FIELDS = {
    items: [{ value: 7, details: { a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7, h: 8, last: 9 } }]
};

interface Item {
    value(): number;
    details(): { last(): number };
    fields(): unknown;
}

interface Items {
    get(index: number): Item;
    fields(): unknown[];
}

interface Message {
    new (bytes: Uint8Array): { items(): Items };
    serialize(fields: typeof FIELDS): Uint8Array;
    read(bytes: Uint8Array): unknown;
}

interface Generated {
    Batch: Message;
    Narrow: Message;
    ItemVector: new (reader: unknown, position: number) => Items;
}

const { BuildError, DecodeError, TableLayout, TableReader } = (await import(RUNTIME)) as {
    BuildError: typeof Error;
    DecodeError: typeof Error;
    TableLayout: { create(options: { offsetType: string }): unknown };
    TableReader: new (bytes: Uint8Array, layout: unknown) => unknown;
};

function expectItemBounds(Root: Message, width: number, ItemVector: Generated['ItemVector']): void {
    const bytes = Uint8Array.from(Root.serialize(FIELDS));
    expect(Root.read(bytes)).toStrictEqual(FIELDS);
    const items = new Root(bytes).items();
    expect(items).toBeInstanceOf(ItemVector);
    expect(items.fields()).toStrictEqual(FIELDS.items);
    expect(() => items.get(1)).toThrow(RangeError);

    // The first three slots are the vector's offset, its count and the
    // item's end. All lengths fit in one byte. Shorten only the
    // end, leaving the last byte of Details available to an in-place read.
    bytes[2 * width] -= 1;
    const layout = TableLayout.create({ offsetType: `uint${8 * width}` });
    const direct = new ItemVector(new TableReader(bytes, layout), width);
    for (const vector of [new Root(bytes).items(), direct]) {
        const item = vector.get(0);
        expect(item.value()).toBe(7);
        if (width === 4) {
            expect(item.details().last()).toBe(9);
            expect(item.fields()).toStrictEqual(FIELDS.items[0]);
            expect(vector.fields()).toStrictEqual(FIELDS.items);
        } else {
            expect(() => item.details().last()).toThrow(DecodeError);
            expect(() => item.fields()).toThrow(DecodeError);
            expect(() => vector.fields()).toThrow(DecodeError);
        }
    }

    if (width === 4) {
        expect(Root.read(bytes)).toStrictEqual(FIELDS);
    } else {
        expect(() => Root.read(bytes)).toThrow(DecodeError);
    }

    const item = items.get(0);
    const details = item.details();
    bytes.buffer.transfer();
    expect(() => item.value()).toThrow(DecodeError);
    expect(() => item.details()).toThrow(DecodeError);
    expect(() => details.last()).toThrow(DecodeError);
}

it.each(TARGETS)(
    "should keep each parent's item bounds when two or three widths share a table in %s",
    async target => {
        const two = (await generated('items.tafla', SCHEMA + NARROW, target)) as Generated;
        const three = (await generated(
            'items.tafla',
            SCHEMA + NARROW + TINY,
            target
        )) as Generated & {
            Tiny: Message;
        };

        for (const { Batch, Narrow, ItemVector } of [two, three]) {
            expectItemBounds(Batch, 4, ItemVector);
            expectItemBounds(Narrow, 2, ItemVector);
        }
        expectItemBounds(three.Tiny, 1, three.ItemVector);
    }
);

it.each(TARGETS)(
    'should read items in order when another parent holds the table as a field in %s',
    async target => {
        const schema = SCHEMA + 'message Other (offset_type: uint16) { item: Item; }';
        const { Batch, ItemVector } = (await generated('field.tafla', schema, target)) as Pick<
            Generated,
            'Batch' | 'ItemVector'
        >;

        expectItemBounds(Batch, 4, ItemVector);

        const item = FIELDS.items[0];
        const bytes = Uint8Array.from(Batch.serialize({ items: [item, item] }));
        // After the root offset, count and two ends, the first item's value
        // points outside the bytes. The second item's end is also invalid.
        bytes[16] = 255;
        bytes[12] = 0;
        expect(() => Batch.read(bytes)).toThrow(
            expect.objectContaining({ detail: expect.objectContaining({ kind: 'out-of-range' }) })
        );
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
