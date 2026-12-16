import { describe, it as example, expect } from 'hypotes';
import { TableScratch } from 'tafla';
import type { EntryFields, RecordFields } from './presence/typescript/presence.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';
import type { ItemFields } from './shapes/typescript/shapes.ts';

// A message's serializeBorrowed() given fields that change between its
// reads, as getters may: it writes into a scratch that holds the bytes of
// the message that it lent before, so it must write every byte of the
// table that it lends, or throw, and never lend bytes that it left as they
// were. messages.test.ts checks the bytes that it writes of fields that
// read the same each time.

/** A getter's values: `first` for its first `reads` reads, and `then` after them */
function changing<T>(first: T, then: T, reads = 1): () => T {
    let count = 0;
    return () => (count++ < reads ? first : then);
}

/** The error that `action` throws, by its class and its message, or `undefined` */
/** `values` behind a `Proxy` whose length reads as `length()` returns it */
function withLength<T>(values: T[], length: () => number): T[] {
    return new Proxy(values, {
        get: (target, key): unknown => {
            const value: unknown = Reflect.get(target, key);
            return key === 'length' ? length() : value;
        }
    });
}

function errorOf(action: () => unknown): string | undefined {
    try {
        action();
        return undefined;
    } catch (error) {
        return error instanceof Error
            ? `${error.constructor.name}: ${error.message}`
            : String(error);
    }
}

const ITEM: ItemFields = { value: 7.5, pair: { first: 1, second: 2 } };

describe.each(TARGETS)('%s', target => {
    const { ItemList } = SCHEMAS.shapes[target];
    const { Measured, Record } = SCHEMAS.presence[target];
    const scratch = new TableScratch();

    example(
        'should write as many items of a vector as it reserves, from the array that it reserves them for, rather than leave what the scratch held',
        () => {
            ItemList.serializeBorrowed(scratch, {
                items: [{ value: -1, pair: { first: 3, second: 4 } }]
            });
            // An item for its room and its reservation, and none after: the
            // code that read the vector a third time to write its items wrote
            // none, and lent the item above
            const items = changing([ITEM], [], 2);

            const lent = ItemList.serializeBorrowed(scratch, {
                get items() {
                    return items();
                }
            });

            expect(lent).toStrictEqual(ItemList.serialize({ items: [ITEM] }));
        }
    );

    example(
        'should throw for a vector whose length reads shorter after it reserves its items, rather than lend what the scratch held',
        () => {
            ItemList.serializeBorrowed(scratch, {
                items: [{ value: -1, pair: { first: 3, second: 4 } }]
            });
            // A length of 1 for the room and the reservation, and 0 after:
            // writeItemsAt() that read it a third time wrote no item, and
            // lent the item above
            const items = withLength([ITEM], changing(1, 0, 2));

            expect(() => ItemList.serializeBorrowed(scratch, { items })).toThrow(
                new TypeError('The array holds 0 Items, where 1 were reserved')
            );
        }
    );

    example(
        'should throw for a vector of tables that a getter of an item shortens while it’s written, as serialize() does',
        () => {
            const fields = (): RecordFields => {
                const entries: EntryFields[] = [];
                entries.push(
                    {
                        get key() {
                            entries.pop();
                            return 1;
                        },
                        weight: 0.5
                    },
                    { key: 2, weight: 0.5 }
                );
                return { id: 1, label: 'a', entries };
            };
            Record.serializeBorrowed(scratch, {
                id: 1,
                label: 'a',
                entries: [
                    { key: 3, weight: 0.5 },
                    { key: 4, weight: 0.5 }
                ]
            });

            const borrowed = errorOf(() => Record.serializeBorrowed(scratch, fields()));

            expect(borrowed).toMatch(/^TypeError: /);
            expect(borrowed).toBe(errorOf(() => Record.serialize(fields())));
        }
    );

    example.each([1.5, -1])(
        'should reject arrays of a length of %d as serialize() rejects them',
        length => {
            const values = { length, 0: 2, 1: 3 };
            const flags = { length, 0: true, 1: false } as unknown as boolean[];
            Record.serializeBorrowed(scratch, {
                id: 1,
                label: 'z'.repeat(64),
                values: [1, 2, 3, 4]
            });

            const record = { id: 1, label: 'a', values };
            const flagged = { id: 1, flags, tags: [], scale: 1 };

            expect(errorOf(() => Record.serializeBorrowed(scratch, record))).toBe(
                errorOf(() => Record.serialize(record))
            );
            expect(errorOf(() => Measured.serializeBorrowed(scratch, flagged))).toBe(
                errorOf(() => Measured.serialize(flagged))
            );
            expect(errorOf(() => Record.serialize(record))).toMatch(/^RangeError: /);
        }
    );
    describe('an array that holds fewer values than its length said', () => {
        /** A typed array of `values` whose `length` says it holds `length` */
        const longer = (values: number[], length: number): Float64Array => {
            const array = new Float64Array(values);
            Object.defineProperty(array, 'length', { value: length });
            return array;
        };

        /**
         * An array of `values` whose length reads `length` twice, for the
         * room and the count, and then theirs, for the write
         */
        const shrinking = (values: number[], length: number): number[] => {
            return withLength(values, changing(length, values.length, 2));
        };

        example.each([
            ['a typed array whose length is overridden', () => longer([7], 2)],
            ['a Proxy whose length shrinks after it’s read', () => shrinking([7], 2)]
        ])(
            'should write zero for the values that %s leaves out, as serialize() does, rather than what the scratch held',
            (_, values) => {
                Record.serializeBorrowed(scratch, { id: 1, label: 'a', values: [10, 99] });

                const lent = Record.serializeBorrowed(scratch, {
                    id: 1,
                    label: 'a',
                    values: values()
                });

                expect(lent).toStrictEqual(
                    Record.serialize({ id: 1, label: 'a', values: values() })
                );
                expect(Array.from(new Record(lent).values() ?? [])).toStrictEqual([7, 0]);
            }
        );

        example(
            'should write a last value that ends in the byte that marks an unwritten array',
            () => {
                // A negative float64 near 2^-431, whose last byte, little-endian, is 0xa5
                const marked = new Float64Array(
                    new Uint8Array([0, 0, 0, 0, 0, 0, 0x50, 0xa5]).buffer
                )[0];
                const values = [1, marked];
                Record.serializeBorrowed(scratch, { id: 1, label: 'a', values: [10, 99] });

                const lent = Record.serializeBorrowed(scratch, { id: 1, label: 'a', values });

                expect(lent).toStrictEqual(Record.serialize({ id: 1, label: 'a', values }));
            }
        );
    });
});
