import { describe, expect, vi } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import {
    BuildError,
    TableBuilder,
    TableLayout,
    TableReader,
    TableSizer,
    type TableItem
} from 'tafla';
import { fitsItsLayout, tables, MAX_VALUES } from './conformance/arbitraries.ts';
import type {
    FieldDescription,
    NestedTable,
    ScalarType,
    TableDescription
} from './conformance/description.ts';
import {
    alignmentOf,
    buildTable,
    buildTableInPlace,
    createBuilder,
    nestedInPlace,
    readTable,
    setField,
    writeTable
} from './conformance/tables.ts';

/**
 * Fields of about 1 KiB, and strings of about 1,000 code units of two or
 * three bytes of UTF-8 each
 */
const KIB_FIELDS: fc.Arbitrary<FieldDescription> = fc.oneof(
    fc.integer({ min: 1000, max: 1100 }).map(length => arrayField('uint8', length)),
    fc.integer({ min: 120, max: 140 }).map(length => arrayField('float64', length)),
    fc.integer({ min: 100, max: 130 }).map((count): FieldDescription => ({
        type: 'struct[]',
        fields: ['float64', 'uint8'],
        items: Array.from({ length: count }, () => [1, 2])
    })),
    fc
        .integer({ min: 1000, max: 1100 })
        .map((length): FieldDescription => ({ type: 'string', value: 'é'.repeat(length) })),
    fc.integer({ min: 330, max: 370 }).map((length): FieldDescription => ({
        type: 'string[]',
        value: ['a', 'é'.repeat(length), '', 'é'.repeat(length)]
    })),
    fc.integer({ min: 1000, max: 1100 }).map((length): FieldDescription => ({
        type: 'bool[]',
        value: Array.from({ length }, (_, i) => i % 3 === 0)
    }))
);

/** Tables, nested from builders or bytes, with fields of about 1 KiB */
const tablesWithKibFields = fc
    .tuple(
        tables({ offsetTypes: ['uint16', 'uint32'] }),
        fc.array(KIB_FIELDS, { minLength: 1, maxLength: 2 })
    )
    .map(withFields)
    .filter(fitsItsLayout);

/** A copy of the table with the fields after its own */
function withFields([table, fields]: [TableDescription, FieldDescription[]]): TableDescription {
    return { ...table, fields: [...table.fields, ...fields] };
}

it('should reject setting a field after finalizing', () => {
    const builder = new TableBuilder(0);
    builder.finalize();

    expect(() => builder.setInt8(1)).toThrow(TypeError);
});

it('should finalize once and return the same reader', () => {
    const builder = new TableBuilder(1);
    builder.setString('once');

    expect(builder.finalize()).toBe(builder.finalize());
    expect(builder.bytes()).toBe(builder.finalize().bytes());
});

it('should write values as they are when finalizing', () => {
    const values = new Float32Array([1, 2]);
    const builder = new TableBuilder(1);
    builder.setFloat32Array(values);
    values[0] = 3;

    const reader = builder.finalize();
    expect(reader.getFloat32Array(reader.rootOffset(0))).toStrictEqual(new Float32Array([3, 2]));
});

describe('arrays whose length changes before finalizing', () => {
    // A float64[] of 3 after the header at 8: its count at 8, 4 bytes of
    // padding and its elements at 16, and then a uint8 at 40
    function builderOf(values: ArrayLike<number>): TableBuilder {
        const builder = new TableBuilder(2);
        builder.setFloat64Array(values);
        builder.setUint8(7);
        return builder;
    }

    const EXPECTED = builderOf([1, 2, 3]).bytes();

    it.each([
        [
            'grew',
            [1, 2, 3, 4],
            new RangeError("The fields need 48 bytes, more than the table's 41")
        ],
        ['shrank', [1, 2], new BuildError({ kind: 'not-as-sized', written: 33, length: 41 })]
    ])(
        'should throw %o for an array that %s, and finalize once it is restored',
        (_, changed, error) => {
            const values = [1, 2, 3];
            const builder = builderOf(values);

            values.splice(0, values.length, ...changed);
            expect(() => builder.bytes()).toThrow(error);
            expect(() => builder.finalize()).toThrow(error);

            values.splice(0, values.length, 1, 2, 3);
            expect(builder.bytes()).toStrictEqual(EXPECTED);
        }
    );

    it('should throw the TypeError of copying a typed array whose buffer was transferred', () => {
        const values = new Float64Array([1, 2, 3]);
        const builder = builderOf(values);

        values.buffer.transfer();
        expect(() => builder.finalize()).toThrow(TypeError);
        // It's still unfinalized, so a field past its last is a RangeError
        // rather than a finalized table's TypeError
        expect(() => builder.setUint8(1)).toThrow(RangeError);
    });
});

describe('scalars that fail when finalizing', () => {
    // The builder writes its scalars through one path of the writer's, which
    // must throw what each type's setter throws, in the same order: for a
    // value of the wrong type, for a scalar that an array that grew pushed
    // out of the table, and for both
    const TYPES = [
        'Int8',
        'Uint8',
        'Int16',
        'Uint16',
        'Int32',
        'Uint32',
        'Int64',
        'Uint64',
        'Float32',
        'Float64'
    ] as const;
    type ScalarType = (typeof TYPES)[number];

    const isInt64 = (type: ScalarType): boolean => type === 'Int64' || type === 'Uint64';

    /** The class and message of the error that `write` throws */
    function errorOf(write: () => unknown): string {
        try {
            write();
        } catch (error) {
            return error instanceof Error
                ? `${error.constructor.name}: ${error.message}`
                : String(error);
        }
        return 'none';
    }

    /**
     * The errors of a TableBuilder and of a TableWriter that write a uint8[]
     * of 3, which then has `elements` elements, and a `type` of `value`
     */
    function errorsOf(type: ScalarType, value: unknown, elements: number): [string, string] {
        const values = [1, 2, 3];
        const builder = new TableBuilder(2);
        builder.setUint8Array(values);
        (builder as unknown as Record<string, (value: unknown) => void>)[`set${type}`](value);

        const sizer = new TableSizer(2);
        sizer.addUint8Array(values.length);
        (sizer as unknown as Record<string, () => void>)[`add${type}`]();
        const writer = sizer.writer();

        values.push(...Array.from({ length: elements - values.length }, () => 4));
        writer.setUint8Array(0, values);
        const writerError = errorOf(() =>
            (writer as unknown as Record<string, (index: number, value: unknown) => void>)[
                `set${type}`
            ](1, value)
        );

        return [errorOf(() => builder.bytes()), writerError];
    }

    it.each(TYPES)('should throw the TypeError of set%s() for a value of the wrong type', type => {
        const [builderError, writerError] = errorsOf(type, isInt64(type) ? 1 : 1n, 3);

        expect(builderError).toMatch(/^TypeError: /);
        expect(builderError).toBe(writerError);
    });

    it.each(TYPES)(
        'should throw the RangeError of set%s() for a scalar that no longer fits',
        type => {
            const [builderError, writerError] = errorsOf(type, isInt64(type) ? 1n : 1, 4);

            expect(builderError).toMatch(/^RangeError: The fields need/);
            expect(builderError).toBe(writerError);
        }
    );

    it.each(TYPES)('should throw what set%s() throws first for a value that is both', type => {
        const [builderError, writerError] = errorsOf(type, isInt64(type) ? 1 : 1n, 4);

        expect(builderError).not.toBe('none');
        expect(builderError).toBe(writerError);
    });
});

describe('arrays of structs', () => {
    // The conformance suite gives the errors of bytes that aren't whole
    // structs, and of a size of 0, which no bytes are a whole number of
    it.each([
        [new Uint8Array(5), 2, BuildError],
        [new Uint8Array(4), 0, BuildError],
        [new Uint8Array(4), 1.5, RangeError]
    ])(
        'should reject %s bytes of %s-byte structs with %o, and leave the builder as it was',
        (bytes, size, ErrorClass) => {
            const builder = new TableBuilder(1);

            expect(() => builder.setStructArray(bytes, size, 1)).toThrow(ErrorClass);
            builder.setStructArray(new Uint8Array([1, 2, 3, 4]), 2, 2);
            expect(builder.bytes()).toStrictEqual(
                new Uint8Array([4, 0, 0, 0, 2, 0, 0, 0, 1, 2, 3, 4])
            );
        }
    );

    it('should count structs, and pad so that they start at a multiple of their alignment', () => {
        const builder = new TableBuilder(2);
        builder.setUint8(7);
        builder.setStructArray(new Uint8Array(16), 8, 8);

        // The count goes at 12, after the uint8 at 8 and 3 bytes of padding,
        // so that the structs start at 16
        const reader = builder.finalize();
        expect(reader.rootOffset(1)).toBe(12);
        expect(reader.getStructArray(12, 8)).toHaveLength(16);
        expect(reader.getUint32(12)).toBe(2);
    });
});

describe('tables nested from their builders', () => {
    // The nested table follows a uint8[] of any length up to 7, which
    // starts it at any offset from an alignment of 8
    it.prop([tables({ headerless: true }), fc.nat({ max: 7 })])(
        'should write the same bytes as nesting the bytes that the builder writes, at the same alignment',
        (table, length) => {
            const parent: TableDescription = {
                layout: { sized: false, versioned: false, offsetType: 'uint32' },
                fields: [
                    { type: 'uint8[]', value: new Array<number>(length).fill(0) },
                    { type: 'table', from: 'builder', table }
                ]
            };

            expect(buildTable(nestedTheOtherWay(parent)).bytes()).toStrictEqual(
                buildTable(parent).bytes()
            );
        }
    );

    // A builder that was finalized, or whose layout has a header or another
    // offset type than its parent's, is copied as a table nested as bytes is
    it.prop([tables(), fc.nat({ max: 7 })])(
        'should write a builder that was finalized, or of any layout, as the bytes that it writes',
        (table, length) => {
            const bytes = buildTable(table).bytes();
            const finalized = buildTable(table);
            finalized.finalize();

            const expected = parentOf(() => bytes, length);
            expect(parentOf(() => buildTable(table), length)).toStrictEqual(expected);
            expect(parentOf(() => finalized, length)).toStrictEqual(expected);

            const reader = new TableReader(expected);
            expect(reader.getVectorItemBytes(reader.rootOffset(2))).toStrictEqual([bytes, bytes]);
        }
    );

    it('should reject a builder with fields left to set, and leave the table as it was', () => {
        const nested = new TableBuilder(2);
        nested.setUint8(1);

        const parent = new TableBuilder(2);
        expect(() => parent.setTable(nested)).toThrow("Only 1 of the table's 2 fields were set");
        expect(() => parent.setVector([new Uint8Array(1), nested])).toThrow(RangeError);

        nested.setUint8(2);
        parent.setTable(nested);
        parent.setVector([nested]);

        const reader = parent.finalize();
        const table = reader.rootOffset(0);
        expect(reader.getUint8(reader.fieldOffset(table, 1))).toBe(2);
        expect(reader.getVectorItemBytes(reader.rootOffset(1))).toStrictEqual([nested.bytes()]);
    });

    it('should write a builder nested several times, or finalized itself, the same each time', () => {
        const nested = new TableBuilder(2);
        nested.setFloat64Array([1, 2]);
        nested.setString('nested');

        // Written straight into the parent, and then copied once finalized
        const first = new TableBuilder(2);
        first.setTable(nested);
        first.setVector([nested, nested]);
        const written = first.bytes();

        const own = nested.bytes();
        const second = new TableBuilder(2);
        second.setTable(nested);
        second.setVector([nested, nested]);

        expect(second.bytes()).toStrictEqual(written);

        const reader = second.finalize();
        expect(reader.getVectorItemBytes(reader.rootOffset(1))).toStrictEqual([own, own]);
    });

    // Each builder is written into its parent, which is written into its
    // own in turn. Each nested table follows a uint8 and holds a float64[],
    // so that each is padded to start at a multiple of 8
    it.each([2, 128])(
        'should write tables nested from builders 64 deep, each padded, with a float64[] of %i, as the writer does, and read them back',
        elements => {
            let table = tableOf([{ type: 'float64[]', value: [0] }]);
            for (let depth = 1; depth <= 64; depth++) {
                table = tableOf([
                    { type: 'uint8', value: depth },
                    { type: 'table', from: 'builder', table },
                    { type: 'float64[]', value: new Array<number>(elements).fill(depth) }
                ]);
            }

            const bytes = buildTable(table).bytes();
            expect(bytes).toStrictEqual(writeTable(table));
            expect(readTable(bytes, table)).toStrictEqual(table);
        }
    );

    it("should write a nested builder's values as they are when its parent is finalized", () => {
        const values = new Float32Array([1, 2]);
        const nested = new TableBuilder(1);
        nested.setFloat32Array(values);

        const parent = new TableBuilder(1);
        parent.setTable(nested);
        values[0] = 3;

        const reader = parent.finalize();
        const read = reader.getFloat32Array(reader.fieldOffset(reader.rootOffset(0), 0));
        expect(read).toStrictEqual(new Float32Array([3, 2]));
    });
});

describe('tables recorded in place', () => {
    // Every nested table is made one that a builder writes in place, so
    // that it's recorded in place too, except those with an alignment of
    // their own and vectors of items of different numbers of fields
    it.prop([tables()])(
        'should write the bytes of the builders that they replace, and fail as they fail',
        table => {
            const nested = nestedInPlace(table);

            expect(outcomeOf(() => buildTableInPlace(nested).bytes())).toStrictEqual(
                outcomeOf(() => buildTable(nested).bytes())
            );
        }
    );

    // Each table follows a uint8, and the deepest holds a float64[], so that
    // each is padded to start at a multiple of 8
    it.each([1, 10, 100])(
        'should write tables %i deep, each padded, as the writer does, and read them back',
        depth => {
            let table = tableOf([{ type: 'float64[]', value: [1.5, 2.5] }]);
            for (let i = 0; i < depth; i++) {
                table = tableOf([
                    { type: 'uint8', value: i },
                    { type: 'table', from: 'builder', table }
                ]);
            }

            const bytes = buildTableInPlace(table).bytes();
            expect(bytes).toStrictEqual(writeTable(table));
            expect(readTable(bytes, table)).toStrictEqual(table);
        }
    );

    // The vector of nested tables that the benchmarks write: items of a
    // float32 and a nested pair of float32s
    const VALUES = [1, 2, 3];

    function setItems(builder: TableBuilder): void {
        builder.setVectorInPlace(VALUES.length, 2, (item, index) => {
            item.setFloat32(VALUES[index]);
            item.setTableInPlace(2, pair => {
                pair.setFloat32(VALUES[index] + 1);
                pair.setFloat32(VALUES[index] + 2);
            });
        });
    }

    function itemsFromBuilders(): Uint8Array {
        const items = VALUES.map(value => {
            const pair = new TableBuilder(2);
            pair.setFloat32(value + 1);
            pair.setFloat32(value + 2);

            const item = new TableBuilder(2);
            item.setFloat32(value);
            item.setTable(pair);

            return item;
        });

        const builder = new TableBuilder(1);
        builder.setVector(items);

        return builder.bytes();
    }

    const EXPECTED = itemsFromBuilders();

    it("should pass on what fill throws, and leave the builder without the vector's items", () => {
        const builder = new TableBuilder(1);
        const thrown = new Error("The caller's");

        expect(() =>
            builder.setVectorInPlace(3, 2, (item, index) => {
                item.setFloat32(1);
                if (index === 2) {
                    throw thrown;
                }
                item.setFloat32(2);
            })
        ).toThrow(thrown);

        setItems(builder);
        expect(builder.bytes()).toStrictEqual(EXPECTED);
    });

    it('should reject an item with fields left to set, and leave the builder as it was', () => {
        const builder = new TableBuilder(1);

        expect(() =>
            builder.setVectorInPlace(3, 2, (item, index) => {
                item.setFloat32(1);
                if (index !== 1) {
                    item.setFloat32(2);
                }
            })
        ).toThrow(new BuildError({ kind: 'incomplete', set: 1, fields: 2 }));

        setItems(builder);
        expect(builder.bytes()).toStrictEqual(EXPECTED);
    });

    it('should reject a table with fields left to set within an item, and leave the builder as it was', () => {
        const builder = new TableBuilder(1);

        expect(() =>
            builder.setVectorInPlace(3, 2, item => {
                item.setFloat32(1);
                item.setTableInPlace(2, pair => pair.setFloat32(2));
            })
        ).toThrow(new BuildError({ kind: 'incomplete', set: 1, fields: 2 }));

        setItems(builder);
        expect(builder.bytes()).toStrictEqual(EXPECTED);
    });

    it('should reject a field beyond the number a table recorded in place holds', () => {
        const builder = new TableBuilder(1);

        expect(() =>
            builder.setTableInPlace(1, table => {
                table.setUint8(1);
                table.setUint8(2);
            })
        ).toThrow(new BuildError({ kind: 'too-many-fields', fields: 1 }));

        // The root's offset, and then the nested table's and its uint8
        builder.setTableInPlace(1, table => table.setUint8(1));
        expect(builder.bytes()).toStrictEqual(new Uint8Array([4, 0, 0, 0, 4, 0, 0, 0, 1]));
    });

    it("should reject a vector whose count, item ends and items' offsets make the table too long before recording any item", () => {
        const layout = TableLayout.create({ offsetType: 'uint8' });
        const fill = vi.fn<(item: TableItem, index: number) => void>();
        const builder = new TableBuilder(1, layout);

        // The table's offset and the vector's count and 254 ends
        expect(() => builder.setVectorInPlace(254, 0, fill)).toThrow(
            new BuildError({ kind: 'too-long', index: 0, length: 256, offsetType: 'uint8' })
        );
        // The vector's count and 100 ends, and two offsets in each item
        expect(() => builder.setVectorInPlace(100, 2, fill)).toThrow(
            new BuildError({ kind: 'too-long', index: 0, length: 302, offsetType: 'uint8' })
        );
        expect(fill).not.toHaveBeenCalled();

        builder.setVectorInPlace(253, 0, fill);
        expect(fill).toHaveBeenCalledTimes(253);
        expect(builder.bytes()).toHaveLength(MAX_VALUES.uint8);
    });

    it('should reject a vector whose items make the table too long once recorded, as it rejects their builders, and leave the builder as it was', () => {
        const layout = TableLayout.create({ offsetType: 'uint8' });
        const fill = (item: TableItem): void => {
            item.setUint8Array(new Uint8Array(100).fill(9));
        };
        const items = [0, 1, 2].map(() => {
            const item = new TableBuilder(1, layout);
            fill(item);
            return item;
        });

        // The table's offset, the vector's count and 3 ends, and 3 items of
        // an offset, a count and 100 bytes
        const error = new BuildError({
            kind: 'too-long',
            index: 0,
            length: 311,
            offsetType: 'uint8'
        });
        const builder = new TableBuilder(1, layout);
        expect(() => builder.setVector(items)).toThrow(error);
        expect(() => builder.setVectorInPlace(3, 1, fill)).toThrow(error);

        builder.setVectorInPlace(2, 1, fill);
        const expected = new TableBuilder(1, layout);
        expected.setVector(items.slice(0, 2));
        expect(builder.bytes()).toStrictEqual(expected.bytes());
    });

    it('should reject finalizing or nesting a builder while it records a table in place', () => {
        const builder = new TableBuilder(1);
        const message =
            "A table can't be finalized or nested while a table is recorded in place in it";

        expect(() => builder.setTableInPlace(0, () => builder.finalize())).toThrow(
            new TypeError(message)
        );
        expect(() =>
            builder.setTableInPlace(0, () => new TableBuilder(1).setTable(builder))
        ).toThrow(new TypeError(message));

        builder.setTableInPlace(0, () => {});
        expect(builder.bytes()).toStrictEqual(new Uint8Array([4, 0, 0, 0]));
    });

    // Builders that have written their tables share the array of records that
    // they're left with, so a write that succeeded while `fill` ran would let
    // the builder record the rest of its fields for every one of them
    describe('writing a builder from a fill', () => {
        const UINT8S = tableOf([
            { type: 'uint8', value: 1 },
            { type: 'uint8', value: 2 }
        ]);
        const NESTED: NestedTable = { from: 'builder', table: UINT8S };
        const WRITES: Array<[string, (builder: TableBuilder) => unknown]> = [
            ['bytes()', builder => builder.bytes()],
            ['finalize()', builder => builder.finalize()]
        ];

        /** Sets the fields of `UINT8S`, and tries the write after each */
        function setUint8s(item: TableItem, tryWrite: () => void): void {
            tryWrite();
            item.setUint8(1);
            tryWrite();
            item.setUint8(2);
            tryWrite();
        }

        /** Tables written later, by other builders, separately and in place */
        function expectOthersWritten(): void {
            const table = tableOf([
                { type: 'uint8', value: 3 },
                { type: 'string', value: 'other' },
                { type: 'table', ...NESTED },
                { type: 'vector', items: [NESTED, NESTED] }
            ]);
            const expected = writeTable(table);

            expect(buildTable(table).bytes()).toStrictEqual(expected);
            expect(buildTableInPlace(table).bytes()).toStrictEqual(expected);
        }

        for (const [name, write] of WRITES) {
            it(`should reject ${name} in a table, even once its fields are all set, and write it and later tables as they are`, () => {
                const builder = new TableBuilder(2);
                const tryWrite = (): void => {
                    expect(() => write(builder)).toThrow(TypeError);
                };
                builder.setTableInPlace(2, table => setUint8s(table, tryWrite));
                builder.setString('after');

                expect(builder.bytes()).toStrictEqual(
                    writeTable(
                        tableOf([
                            { type: 'table', ...NESTED },
                            { type: 'string', value: 'after' }
                        ])
                    )
                );
                expectOthersWritten();
            });

            it(`should reject ${name} in a vector, even once an item's fields are all set, and write it and later tables as they are`, () => {
                const builder = new TableBuilder(2);
                const tryWrite = (): void => {
                    expect(() => write(builder)).toThrow(TypeError);
                };
                builder.setVectorInPlace(2, 2, item => setUint8s(item, tryWrite));
                builder.setString('after');

                expect(builder.bytes()).toStrictEqual(
                    writeTable(
                        tableOf([
                            { type: 'vector', items: [NESTED, NESTED] },
                            { type: 'string', value: 'after' }
                        ])
                    )
                );
                expectOthersWritten();
            });

            it(`should leave the builder as it was when fill passes on what ${name} throws, and write later tables as they are`, () => {
                const builder = new TableBuilder(1);

                expect(() =>
                    builder.setTableInPlace(2, table => setUint8s(table, () => write(builder)))
                ).toThrow(TypeError);
                expect(() =>
                    builder.setVectorInPlace(2, 2, item => setUint8s(item, () => write(builder)))
                ).toThrow(TypeError);

                builder.setTableInPlace(2, table => setUint8s(table, () => {}));
                expect(builder.bytes()).toStrictEqual(
                    writeTable(tableOf([{ type: 'table', ...NESTED }]))
                );
                expectOthersWritten();
            });
        }
    });
});

// Builders whose fields are set and whose tables are written in turns, so
// that state that they shared would show as one table's bytes in another
describe('builders written at the same time', () => {
    it.prop([interleavings(false)], { numRuns: 200 })(
        'should write each table as a builder on its own does, whatever the order of their fields and of their writing',
        expectInterleaved
    );

    it.prop([interleavings(true)], { numRuns: 200 })(
        'should write each table as a builder on its own does, with other builders left unwritten',
        expectInterleaved
    );

    it('should write a table whose nested builder is written itself, and other builders after it, before the table is', () => {
        const parent = new TableBuilder(1);
        const nested = new TableBuilder(2);
        nested.setString('n'.repeat(1500));
        nested.setUint8(1);
        parent.setTable(nested);

        const own = nested.bytes().slice();
        for (let i = 0; i < 3; i++) {
            const other = new TableBuilder(1);
            other.setString('x'.repeat(1200));
            other.bytes();
        }

        const nestedTable = tableOf([
            { type: 'string', value: 'n'.repeat(1500) },
            { type: 'uint8', value: 1 }
        ]);
        expect(own).toStrictEqual(writeTable(nestedTable));
        expect(parent.bytes()).toStrictEqual(
            writeTable(tableOf([{ type: 'table', from: 'builder', table: nestedTable }]))
        );
    });

    it('should write the tables of 60 builders whose fields are set in turns, and written in another order', () => {
        // Strings of about 1,500 characters, about 90 KB in all
        const strings = Array.from({ length: 60 }, (_, index) =>
            String.fromCodePoint(97 + (index % 26)).repeat(1500 + index)
        );
        const builders = strings.map(() => new TableBuilder(3));

        for (const [index, builder] of builders.entries()) {
            builder.setUint32(index);
        }
        for (const [index, builder] of builders.entries()) {
            builder.setString(strings[index]);
        }
        for (const [index, builder] of builders.entries()) {
            builder.setFloat64Array([index, -index]);
        }

        // The odd ones first, and then the even ones from the last
        const order = [
            ...builders.keys().filter(index => index % 2 === 1),
            ...builders.keys().filter(index => index % 2 === 0)
        ];
        order.reverse();

        for (const index of order) {
            expect(builders[index].bytes()).toStrictEqual(
                writeTable(
                    tableOf([
                        { type: 'uint32', value: index },
                        { type: 'string', value: strings[index] },
                        { type: 'float64[]', value: [index, -index] }
                    ])
                )
            );
        }
    });

    it('should write a table recorded in place while other builders are made and given fields', () => {
        const parent = new TableBuilder(3);
        parent.setUint8(1);

        const other = new TableBuilder(1);
        const made: TableBuilder[] = [];

        parent.setTableInPlace(3, table => {
            table.setUint8(2);

            const another = new TableBuilder(1);
            another.setString('x'.repeat(300));
            made.push(another);

            table.setFloat64Array(new Array<number>(40).fill(1.5));
            table.setString('s'.repeat(200));
        });
        other.setString('other');
        parent.setString('parent');

        expect(parent.bytes()).toStrictEqual(
            writeTable(
                tableOf([
                    { type: 'uint8', value: 1 },
                    {
                        type: 'table',
                        from: 'builder',
                        table: tableOf([
                            { type: 'uint8', value: 2 },
                            { type: 'float64[]', value: new Array<number>(40).fill(1.5) },
                            { type: 'string', value: 's'.repeat(200) }
                        ])
                    },
                    { type: 'string', value: 'parent' }
                ])
            )
        );
        expect(other.bytes()).toStrictEqual(
            writeTable(tableOf([{ type: 'string', value: 'other' }]))
        );
        expect(made[0].bytes()).toStrictEqual(
            writeTable(tableOf([{ type: 'string', value: 'x'.repeat(300) }]))
        );
    });

    it('should finish a write when an array element reads the same table', () => {
        const builder = new TableBuilder(2);
        let reading = false;
        let nested: Uint8Array | undefined;
        builder.setUint16Array({
            length: 1,
            get 0(): number {
                if (!reading) {
                    reading = true;
                    nested = builder.bytes();
                }
                return 42;
            }
        });
        builder.setString('after');

        const expected = writeTable(
            tableOf([
                { type: 'uint16[]', value: [42] },
                { type: 'string', value: 'after' }
            ])
        );
        expect(builder.bytes()).toStrictEqual(expected);
        expect(nested).toStrictEqual(expected);
    });

    // Numbers and elements whose conversion makes and writes other builders,
    // whenever the builder reads them
    it('should write tables whose values make and write other builders as they are read', () => {
        const left: Array<[TableBuilder, number]> = [];
        const written: Array<[Uint8Array, number]> = [];

        // Leaves a builder of a string of `length` characters unwritten, and
        // writes a table of as many bytes
        const makeBuilders = (length: number): void => {
            const builder = new TableBuilder(1);
            builder.setString('o'.repeat(length));
            left.push([builder, length]);

            const other = new TableBuilder(1);
            other.setUint8Array(new Uint8Array(length).fill(length));
            written.push([other.bytes(), length]);
        };
        const numberThatMakes = (value: number, length: number): number =>
            ({
                valueOf(): number {
                    makeBuilders(length);
                    return value;
                }
            }) as unknown as number;

        const builder = new TableBuilder(5);
        builder.setInt32(numberThatMakes(7, 100));
        builder.setFloat64(numberThatMakes(1.5, 3000));
        builder.setFloat64Array({
            length: 2,
            get 0(): number {
                makeBuilders(70_000);
                return 1;
            },
            1: 2
        });
        builder.setUint16Array([numberThatMakes(3, 500), 4]);
        builder.setString('after');

        expect(builder.bytes()).toStrictEqual(
            writeTable(
                tableOf([
                    { type: 'int32', value: 7 },
                    { type: 'float64', value: 1.5 },
                    { type: 'float64[]', value: [1, 2] },
                    { type: 'uint16[]', value: [3, 4] },
                    { type: 'string', value: 'after' }
                ])
            )
        );
        for (const [other, length] of left) {
            expect(other.bytes()).toStrictEqual(
                writeTable(tableOf([{ type: 'string', value: 'o'.repeat(length) }]))
            );
        }
        for (const [table, length] of written) {
            expect(table).toStrictEqual(
                writeTable(
                    tableOf([
                        { type: 'uint8[]', value: new Array<number>(length).fill(length % 256) }
                    ])
                )
            );
        }
    });
});

/**
 * Tables to build at the same time: `turns` names the table whose builder
 * sets its next field, making it first if it isn't made, and `written` the
 * tables that are then given their other fields and written, in that order.
 * The others' builders are left as they are.
 */
interface Interleaving {
    tables: TableDescription[];
    turns: number[];
    written: number[];
}

/**
 * Tables to build at the same time, all of which are written unless
 * `leavingSome`
 */
function interleavings(leavingSome: boolean): fc.Arbitrary<Interleaving> {
    const table = fc.oneof(
        { arbitrary: tables(), weight: 3 },
        { arbitrary: tablesWithKibFields, weight: 1 }
    );

    return fc.array(table, { minLength: 2, maxLength: 6 }).chain(all =>
        fc.record({
            tables: fc.constant(all),
            turns: fc.array(fc.nat({ max: all.length - 1 }), { maxLength: 40 }),
            written: fc.shuffledSubarray(
                all.map((_, index) => index),
                { minLength: leavingSome ? 0 : all.length }
            )
        })
    );
}

/**
 * Builds the tables at the same time, and expects each one written to be
 * the table that a builder on its own writes
 */
function expectInterleaved({ tables: all, turns, written }: Interleaving): void {
    // Copies, so that tables written into one buffer that a later table
    // overwrites wouldn't compare equal through it
    const expected = all.map(table => buildTable(table).bytes().slice());

    const builders: Array<TableBuilder | undefined> = [];
    const set = all.map(() => 0);
    const builderOf = (index: number): TableBuilder =>
        (builders[index] ??= createBuilder(all[index]));
    const setNext = (index: number): void => {
        const builder = builderOf(index);
        if (set[index] < all[index].fields.length) {
            setField(builder, all[index].fields[set[index]]);
            set[index]++;
        }
    };

    for (const index of turns) {
        setNext(index);
    }

    const tablesWritten = written.map(index => {
        while (set[index] < all[index].fields.length) {
            setNext(index);
        }

        return builderOf(index).bytes();
    });

    expect(tablesWritten).toStrictEqual(written.map(index => expected[index]));
}

/** A table of `fields`, with the default layout */
function tableOf(fields: FieldDescription[]): TableDescription {
    return { layout: { sized: false, versioned: false, offsetType: 'uint32' }, fields };
}

/** An array of `length` elements of 1 */
function arrayField(type: ScalarType, length: number): FieldDescription {
    const value = type === 'int64' || type === 'uint64' ? '1' : 1;
    return { type: `${type}[]`, value: new Array(length).fill(value) };
}

/**
 * What building a table gives: its bytes, or the class and message of its
 * error. A vector recorded in place checks its count, its item ends and its
 * items' offsets before its items, and fails with the table's length up to
 * them, rather than with the items' whole lengths, so the length is left out
 * of a message of a table too long.
 */
function outcomeOf(build: () => Uint8Array): unknown {
    try {
        return build();
    } catch (error) {
        const thrown = error as Error;
        const message = thrown.message.replace(
            / makes the table \d+ bytes,/,
            ' makes the table too long,'
        );

        return [thrown.constructor, message];
    }
}

/**
 * A table of a uint8[] of `length` zeros, which starts the next field at any
 * offset from an alignment of 8, and then the table that `nested` returns,
 * nested with `setTable()` at an alignment of 8 and twice in a vector
 */
function parentOf(nested: () => TableBuilder | Uint8Array, length: number): Uint8Array {
    const parent = new TableBuilder(3);
    parent.setUint8Array(new Uint8Array(length));
    parent.setTable(nested(), 8);
    parent.setVector([nested(), nested()]);

    return parent.bytes();
}

/**
 * Returns the table with every nested table passed the other way: a builder
 * as its bytes and bytes as their builder, at the alignment that it had
 */
function nestedTheOtherWay(table: TableDescription): TableDescription {
    return { ...table, fields: table.fields.map(fieldNestedTheOtherWay) };
}

function fieldNestedTheOtherWay(field: FieldDescription): FieldDescription {
    switch (field.type) {
        case 'table':
            return {
                type: 'table',
                from: field.from === 'builder' ? 'bytes' : 'builder',
                alignment: alignmentOf(field),
                table: nestedTheOtherWay(field.table)
            };

        case 'vector':
            return {
                type: 'vector',
                items: field.items.map(({ from, table }) => ({
                    from: from === 'builder' ? 'bytes' : 'builder',
                    table: nestedTheOtherWay(table)
                }))
            };

        default:
            return field;
    }
}
