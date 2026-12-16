import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { DecodeError, TableReader, TableScratch } from 'tafla';
import { PACKED } from './all-types-tables.ts';
import { fieldsOf, fromLast, readFields, structBytes, IN_ORDER, SHORT } from './kinds.ts';
import { messageNamed } from './messages.ts';
import { SCHEMAS, TARGETS } from './schemas.ts';

// What's specific to the code generated from schemas/all_types.tafla: bools
// of any byte, trees that hold themselves, and empty views. messages.test.ts
// and structs.test.ts check what every message and struct does.

const SCALARS = messageNamed('all_types.Scalars');
const NESTED = messageNamed('all_types.Nested');

const SCALARS_FIELDS = fieldsOf(PACKED, SHORT);

/** The scratch that messages are lent from */
const scratch = new TableScratch();

/** A byte of a bool other than the 0 and 1 that writers write */
const TRUE_BYTES = fc.integer({ min: 2, max: 0xff });

/** The offset of the bool of a Packed */
const PACKED_BOOL = 42;

const EMPTY_POINT = { x: 0, y: 0 };

const EMPTY_PACKED = {
    int8: 0,
    uint8: 0,
    int16: 0,
    uint16: 0,
    int32: 0,
    uint32: 0,
    int64: 0n,
    uint64: 0n,
    float32: 0,
    float64: 0,
    bool: false,
    float16: 0
};

const EMPTY_NESTED = { label: '', outer: { count: 0, inner: { name: '', values: [] } } };

describe.each(TARGETS)('%s', target => {
    const allTypes = SCHEMAS.all_types[target];

    describe('bools', () => {
        it.prop([SCALARS_FIELDS, TRUE_BYTES])(
            'should read any byte of a bool but 0 as true',
            (fields, byte) => {
                const bytes = allTypes.Scalars.serialize({ ...fields, bool: false });
                bytes[new TableReader(bytes).rootOffset(10)] = byte;
                const scalars = new allTypes.Scalars(bytes);

                expect(readFields(SCALARS.shape, scalars, IN_ORDER)).toEqual({
                    ...fields,
                    bool: true
                });
            }
        );

        it.prop([SCALARS_FIELDS, TRUE_BYTES])(
            'should read any byte of the bool of Packed but 0 as true, with its constructor and read()',
            (fields, byte) => {
                const bytes = structBytes(PACKED, { ...fields, bool: false });
                bytes[PACKED_BOOL] = byte;

                const expected = { ...fields, bool: true };
                expect(readFields(PACKED, new allTypes.Packed(bytes), IN_ORDER)).toEqual(expected);
                expect(allTypes.Packed.read(bytes)).toEqual(expected);
            }
        );
    });

    describe('trees', () => {
        it('should leave out fields() of the tables that hold trees, which can hold themselves', () => {
            for (const reader of [allTypes.Nested, allTypes.Tree, allTypes.TreeVector]) {
                expect(reader.prototype).not.toHaveProperty('fields');
            }
            expect(allTypes.Tree).not.toHaveProperty('read');
        });

        it("should throw DecodeError for a vector whose count the bytes can't hold", () => {
            const bytes = allTypes.Nested.serialize({
                ...EMPTY_NESTED,
                trees: [{ value: 0, children: [] }]
            });
            // A count of 2^31 in the tree's empty vector of children, its count
            // alone, which ends the bytes
            bytes.set([0, 0, 0, 0x80], bytes.length - 4);
            const tree = new allTypes.Nested(bytes).trees().get(0);

            expect(() => tree.children()).toThrow(DecodeError);
        });

        it('should read a tree that holds itself from the last item, where reading the trees from the first throws DecodeError', () => {
            const bytes = allTypes.Nested.serialize({
                ...EMPTY_NESTED,
                trees: [
                    { value: 0, children: [] },
                    { value: 0, children: [] }
                ]
            });
            // End 0 for the first tree, which then ends before it starts. The
            // second starts at the trees' count, and reads the count and this
            // end as its offsets, so its children are the trees, and it's the
            // second of them.
            const trees = new TableReader(bytes).rootOffset(2);
            bytes.set([0, 0, 0, 0], trees + 4);
            const nested = new allTypes.Nested(bytes);

            const top = nested.trees().get(1);
            let tree = top;
            for (let level = 0; level < bytes.length; level++) {
                tree = tree.children().get(1);
            }

            expect(tree.value()).toBe(top.value());
            expect(tree.children().length()).toBe(2);
            expect(() => nested.trees().get(0)).toThrow(DecodeError);
            expect(() => readFields(NESTED.shape, nested, IN_ORDER)).toThrow(DecodeError);
            expect(() => readFields(NESTED.shape, nested, fromLast(bytes.length))).toThrow(
                DecodeError
            );
        });
    });

    // Its room counts the most padding before each nested table, 7 bytes for
    // one of float64s, and 3 bytes for each code unit of a string. A
    // character of 3 bytes takes all 3, so some of these lengths pad each
    // table by 7 bytes, and leave only the room's 4 spare bytes unused.
    it('should lend a Nested whose tables take the most padding, as serialize() writes it', () => {
        for (let label = 0; label < 8; label++) {
            for (let name = 0; name < 8; name++) {
                const fields = {
                    label: '€'.repeat(label),
                    outer: { count: 1, inner: { name: '€'.repeat(name), values: [1.5] } },
                    trees: []
                };

                expect(allTypes.Nested.serializeBorrowed(scratch, fields).slice()).toStrictEqual(
                    allTypes.Nested.serialize(fields)
                );
            }
        }
    });

    it('should view empty vectors and arrays of structs', () => {
        const nested = new allTypes.Nested(
            allTypes.Nested.serialize({ ...EMPTY_NESTED, trees: [] })
        );
        const structs = new allTypes.Structs(
            allTypes.Structs.serialize({
                packed: EMPTY_PACKED,
                documented: [],
                segment: { start: EMPTY_POINT, end: EMPTY_POINT },
                segments: [],
                path: { start: EMPTY_POINT, points: [] }
            })
        );

        expect(nested.trees().length()).toBe(0);
        expect(() => nested.trees().get(0)).toThrow(RangeError);
        for (const view of [structs.documented(), structs.segments(), structs.path().points()]) {
            expect(view.length()).toBe(0);
            expect(() => view.get(0)).toThrow(DecodeError);
        }
    });
});
