import { Buffer } from 'node:buffer';
import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { DecodeError } from 'tafla';
import { corruptionOf, sliceOf, BYTE_OFFSETS, CORRUPTIONS } from '../conformance/arbitraries.ts';
import { corrupt } from '../conformance/description.ts';
import { fieldsOf, readFields, structBytes, IN_ORDER, SHORT, type TableShape } from './kinds.ts';
import { messageNamed } from './messages.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';
import { ITEM, SAMPLE } from './shapes-tables.ts';
import type { ItemListFields } from './shapes/typescript/shapes.ts';

// What's specific to the code generated from schemas/shapes.tafla: the
// bytes that serializeInto() returns, the items of a view read one at a
// time from corrupted bytes, and a struct whose fields run code as it's
// written. messages.test.ts checks its messages as every message,
// structs.test.ts its structs, and shapes-cases.test.ts the tables that it
// writes for every language.

const POINT = messageNamed('shapes.Point');
const ITEM_LIST = messageNamed('shapes.ItemList');

const ITEM_LIST_FIELDS = fieldsOf(ITEM_LIST.shape as TableShape<ItemListFields>, SHORT);
const SAMPLE_FIELDS = fieldsOf(SAMPLE, SHORT);

/** The view of the items of an ItemList, in either target */
type ItemList = InstanceType<(typeof SCHEMAS.shapes)[keyof typeof SCHEMAS.shapes]['ItemList']>;

const readPoint = (point: object): unknown => readFields(POINT.shape, point, IN_ORDER);
const readItem = (item: object): unknown => readFields(ITEM, item, IN_ORDER);
const readItemList = (itemList: object): unknown => readFields(ITEM_LIST.shape, itemList, IN_ORDER);
const sampleBytes = (fields: object): Uint8Array => structBytes(SAMPLE, fields);

describe.each(TARGETS)('%s', target => {
    const shapes = SCHEMAS.shapes[target];

    it('should read the stored offsets even when the fields lie in another order', () => {
        const point = { x: -0, y: 1.25, id: -1n, name: 'Å🦀' };
        const bytes = shapes.Point.serialize(point);
        const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
        const x = view.getUint32(0, true);
        view.setUint32(0, view.getUint32(4, true), true);
        view.setUint32(4, x, true);

        const read = shapes.Point.read(bytes);
        expect(read.x).toBe(point.y);
        expect(read.y).toBe(-0);
        expect(read).toEqual(new shapes.Point(bytes).fields());
    });

    it('should reject a buffer transferred before reading a message', () => {
        const bytes = new Uint8Array(16);
        bytes.buffer.transfer();

        expect(() => shapes.Point.read(bytes)).toThrow(DecodeError);
        expect(() => shapes.ItemList.read(bytes)).toThrow(DecodeError);
    });

    describe('bytes of the caller', () => {
        const point = { x: 1.5, y: 2.5, id: 1n, name: 'Å🦀'.repeat(16) };

        it('should serialize into a fresh plain Uint8Array of exactly the table length', () => {
            const first = shapes.Point.serialize(point);
            const second = shapes.Point.serialize(point);

            expect(Object.getPrototypeOf(first)).toBe(Uint8Array.prototype);
            expect(first.byteOffset).toBe(0);
            expect(first.buffer.byteLength).toBe(first.length);
            expect(first.buffer).not.toBe(second.buffer);
            first.fill(0);
            expect(shapes.Point.read(second)).toEqual(point);
        });

        it.each([0, 256])(
            'should write into a slice of a Node Buffer with %s extra bytes and leave the rest untouched',
            extra => {
                const table = shapes.Point.serialize(point);
                const buffer = Buffer.alloc(7 + table.length + extra + 9, 0xa5);
                const target = buffer.subarray(7, -9);
                const expected = Buffer.from(buffer);
                expected.set(table, 7);

                const written = shapes.Point.serializeInto(point, target);

                expect(written.buffer).toBe(target.buffer);
                expect(written.byteOffset).toBe(target.byteOffset);
                expect(written).toHaveLength(table.length);
                expect(buffer).toStrictEqual(expected);
                expect(shapes.Point.read(written)).toEqual(point);
            }
        );

        it('should return a view that the next serializeInto() into the same bytes overwrites', () => {
            const first = { x: 1.5, y: 2.5, id: 1n, name: 'a' };
            const second = { x: 3.5, y: 4.5, id: 2n, name: 'b' };
            const bytes = new Uint8Array(64);

            const written = shapes.Point.serializeInto(first, bytes);
            expect(readPoint(new shapes.Point(written))).toEqual(first);

            shapes.Point.serializeInto(second, bytes);
            expect(readPoint(new shapes.Point(written))).toEqual(second);
        });
    });

    describe('views', () => {
        it.prop([ITEM_LIST_FIELDS, CORRUPTIONS, BYTE_OFFSETS])(
            'should read each Item of a corrupted ItemList through its view as values or throw DecodeError, within its bytes',
            (fields, corruption, byteOffset) => {
                const bytes = shapes.ItemList.serialize(fields);
                const corrupted = corrupt(bytes, corruptionOf(corruption, bytes.length));

                expectViewReadsWithin(bytes => new shapes.ItemList(bytes), corrupted, byteOffset);
            }
        );

        it.prop([fc.uint8Array({ maxLength: 64 }), BYTE_OFFSETS])(
            'should read each Item of arbitrary bytes through an ItemList view as values or throw DecodeError, within the bytes',
            (bytes, byteOffset) => {
                expectViewReadsWithin(bytes => new shapes.ItemList(bytes), bytes, byteOffset);
            }
        );

        it('should view a vector with a corrupt item, and throw DecodeError when that item is read', () => {
            const items = [
                { value: 1.5, pair: { first: 2.5, second: 3.5 } },
                { value: 4.5, pair: { first: 5.5, second: 6.5 } }
            ];
            const bytes = shapes.ItemList.serialize({ items });
            // The vector at 4 holds its count and its items' ends, the second's
            // at 12, which then ends past the bytes
            expect(bytes.subarray(4, 8)).toStrictEqual(new Uint8Array([2, 0, 0, 0]));
            bytes.set([0xff, 0xff, 0, 0], 12);
            const view = new shapes.ItemList(bytes).items();

            expect(view.length()).toBe(2);
            expect(readItem(view.get(0))).toEqual(items[0]);
            expect(() => view.get(1)).toThrow(DecodeError);
        });

        it('should read an Item in place, past its end, within the bytes of its ItemList', () => {
            const item = { value: 1.5, pair: { first: 2.5, second: 3.5 } };
            const bytes = shapes.ItemList.serialize({ items: [item] });
            // The vector at 4 holds its count and the item's end, 36, and then
            // the item at 12: its two offsets, its value at 20 and its Pair at
            // 24. An end of 16 leaves the item only its offsets, which point
            // past it.
            expect(bytes.subarray(8, 12)).toStrictEqual(new Uint8Array([36, 0, 0, 0]));
            bytes.set([16, 0, 0, 0], 8);
            const itemList = new shapes.ItemList(bytes);

            expect(readItemList(itemList)).toEqual({ items: [item] });
        });
    });

    describe('struct', () => {
        it("should throw an out-of-range DecodeError for the first field of a Sample that the bytes don't hold", () => {
            const bytes = shapes.Sample.serialize({ key: 1, a: 2.5, b: 3.5 }).subarray(0, 10);

            expect(() => shapes.Sample.read(bytes)).toThrow(
                expect.objectContaining({
                    detail: { kind: 'out-of-range', position: 8, byteLength: 4, available: 10 }
                })
            );
        });

        it.prop([SAMPLE_FIELDS, SAMPLE_FIELDS])(
            'should write the next Sample after a serialize() that threw',
            (first, second) => {
                // Throws once `key` and `a` are written
                const unreadable = {
                    ...first,
                    get b(): number {
                        throw new Error('An unreadable field');
                    }
                };

                expect(() => shapes.Sample.serialize(unreadable)).toThrow('An unreadable field');
                expect(shapes.Sample.serialize(second)).toStrictEqual(sampleBytes(second));
            }
        );

        it.prop([SAMPLE_FIELDS, SAMPLE_FIELDS])(
            'should write a Sample whose field getter serializes another Sample',
            (outer, inner) => {
                let innerBytes: Uint8Array | undefined;
                // Reads `b` once `key` and `a` are written
                const reentrant = {
                    ...outer,
                    get b(): number {
                        innerBytes = shapes.Sample.serialize(inner);
                        return outer.b;
                    }
                };

                expect(shapes.Sample.serialize(reentrant)).toStrictEqual(sampleBytes(outer));
                expect(innerBytes).toStrictEqual(sampleBytes(inner));
            }
        );

        it.prop([SAMPLE_FIELDS, SAMPLE_FIELDS])(
            "should write a Sample whose field's valueOf() serializes another Sample",
            (outer, inner) => {
                let innerBytes: Uint8Array | undefined;
                // The setter converts `a` once `key` is written
                const a = {
                    valueOf(): number {
                        innerBytes = shapes.Sample.serialize(inner);
                        return outer.a;
                    }
                };
                const reentrant = { ...outer, a: a as unknown as number };

                expect(shapes.Sample.serialize(reentrant)).toStrictEqual(sampleBytes(outer));
                expect(innerBytes).toStrictEqual(sampleBytes(inner));
            }
        );

        it.prop([SAMPLE_FIELDS, SAMPLE_FIELDS])(
            'should write a Sample whose field getter catches a serialize() of another that threw',
            (outer, inner) => {
                const unreadable = {
                    ...inner,
                    get b(): number {
                        throw new Error('An unreadable field');
                    }
                };
                const reentrant = {
                    ...outer,
                    get b(): number {
                        expect(() => shapes.Sample.serialize(unreadable)).toThrow(
                            'An unreadable field'
                        );
                        return outer.b;
                    }
                };

                expect(shapes.Sample.serialize(reentrant)).toStrictEqual(sampleBytes(outer));
                expect(shapes.Sample.serialize(inner)).toStrictEqual(sampleBytes(inner));
            }
        );
    });
});

/**
 * Expects each Item of an ItemList's view, read with `get(i)` from slices of
 * two buffers that hold different bytes around the ItemList, to be the same
 * fields or DecodeErrors, which a read outside the bytes would make differ
 */
function expectViewReadsWithin(
    read: (bytes: Uint8Array) => ItemList,
    bytes: Uint8Array,
    byteOffset: number
): void {
    expect(readItemsView(read(sliceOf(bytes, { byteOffset, fill: 0x00 })))).toStrictEqual(
        readItemsView(read(sliceOf(bytes, { byteOffset, fill: 0xff })))
    );
}

/**
 * Reads each Item of an ItemList through its view, one `get(i)` at a time,
 * and returns its fields or the DecodeError that reading it threw, or the
 * DecodeError of the view itself
 */
function readItemsView(itemList: ItemList): unknown[] {
    let view: ReturnType<ItemList['items']>;
    try {
        view = itemList.items();
    } catch (error) {
        expect(error).toBeInstanceOf(DecodeError);
        return [error];
    }

    const items: unknown[] = [];
    for (let i = 0; i < view.length(); i++) {
        items.push(readOrDecodeError(() => readItem(view.get(i))));
    }

    return items;
}

/** What `read` returns, or the DecodeError that it throws */
function readOrDecodeError(read: () => unknown): unknown {
    try {
        return read();
    } catch (error) {
        // Neither a RangeError, which DecodeError extends, nor any other error
        expect(error).toBeInstanceOf(DecodeError);
        return error;
    }
}
