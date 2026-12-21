import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import {
    copyScratchStrings,
    encodeScratchString,
    encodeScratchUtf8,
    holdsScratchStrings,
    takeStringScratch,
    BuildError,
    TableBuilder,
    TableLayout,
    TableReader,
    TableSizer,
    TableWriter
} from 'tafla';
import { growing } from './array-likes.ts';
import {
    fitsItsLayout,
    sliceOf,
    tables,
    ARRAY_FIELDS,
    FIELDS,
    MAX_VALUES,
    OFFSET_TYPES,
    SLICES
} from './conformance/arbitraries.ts';
import {
    elementTypeOf,
    fromJsonNumber,
    isArrayField,
    type ArrayField,
    type FieldDescription,
    type OffsetType,
    type TableDescription
} from './conformance/description.ts';
import { OFFSET_SIZES } from './conformance/format.ts';
import {
    addField,
    buildTable,
    nestedInPlace,
    readTable,
    structAlignment,
    writeTable,
    writeTableFromScratch,
    writeTableInto,
    writeTableReserving,
    writeTableThrough,
    writeTableWithStringScratch,
    writtenLayoutOf,
    ELEMENT_SIZES
} from './conformance/tables.ts';
import { LONG_STRINGS, SHORTFALL_STRINGS } from './long-strings.ts';

/** Tables whose nested tables a TableWriter writes in place */
function inPlaceTables(offsetTypes?: OffsetType[]): fc.Arbitrary<TableDescription> {
    return tables({ offsetTypes }).map(nestedInPlace).filter(fitsItsLayout);
}

/** The bytes that `write` returns, or the class of the error that it throws */
function outcomeOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write();
    } catch (error) {
        return error instanceof Error ? error.constructor.name : String(error);
    }
}

// TableBuilder writes through a TableWriter too, so these compare the sizer's
// count of each table, padding included, with the builder's, and the calls
// that a sizer's writer takes with those that the builder makes. The bytes
// themselves are the conformance suite's.

it.prop([inPlaceTables()])(
    'should count each table as long as TableBuilder does, and write the same bytes',
    table => {
        expect(writeTable(table)).toStrictEqual(buildTable(table).bytes());
    }
);

it('should count the padding of a struct array, a nested table and a vector as TableBuilder does', () => {
    // A uint8 leaves a uint32[] 3 bytes short of its alignment, and a uint16
    // a nested table of float64s 1 byte short of its own
    const table: TableDescription = {
        layout: { sized: true, versioned: true, offsetType: 'uint16' },
        version: 7,
        fields: [
            { type: 'uint8', value: 1 },
            { type: 'uint32[]', value: [2, 3] },
            { type: 'struct[]', fields: ['uint16', 'float64'], items: [[4, 5]] },
            {
                type: 'table',
                from: 'builder',
                table: {
                    layout: { sized: false, versioned: false, offsetType: 'uint16' },
                    fields: [{ type: 'float64[]', value: [6] }]
                }
            },
            {
                type: 'vector',
                items: [
                    {
                        from: 'builder',
                        table: {
                            layout: { sized: false, versioned: false, offsetType: 'uint16' },
                            fields: [{ type: 'string', value: '🦀' }]
                        }
                    }
                ]
            }
        ]
    };

    const bytes = writeTable(table);
    expect(bytes).toStrictEqual(buildTable(table).bytes());
    expect(readTable(bytes, table)).toStrictEqual(table);
});

describe('strings', () => {
    // Any UTF-16 code units, lone surrogates too, around the length up to
    // which strings are written a byte at a time when they're ASCII, and
    // strings long enough that TextEncoder.encodeInto() stops short of some
    const codeUnits = fc.integer({ min: 0, max: 0xffff }).map(unit => String.fromCharCode(unit));
    const strings = fc.oneof(
        fc.string({ unit: 'binary-ascii', maxLength: 80 }),
        fc.string({ unit: codeUnits, maxLength: 80 }),
        fc.string({ unit: 'binary', maxLength: 40 }),
        LONG_STRINGS
    );

    function stringTable(value: string, offsetType: OffsetType): TableDescription {
        return {
            layout: { sized: false, versioned: false, offsetType },
            fields: [{ type: 'string', value }]
        };
    }

    /**
     * Expects the writer and the builder to write a table of `value` alone as
     * TextEncoder encodes it, rather than as TableBuilder does, which encodes
     * through the writer
     */
    function expectEncoded(value: string, offsetType: OffsetType): void {
        // The field's offset and its length, little-endian and as wide as
        // the offset type, and then its bytes
        const size = OFFSET_SIZES[offsetType];
        const unsigned = (integer: number): number[] =>
            Array.from({ length: size }, (_, i) => (integer >>> (8 * i)) & 0xff);
        const encoded = new TextEncoder().encode(value);
        const expected = Uint8Array.from([
            ...unsigned(size),
            ...unsigned(encoded.length),
            ...encoded
        ]);

        const table = stringTable(value, offsetType);
        expect(writeTable(table)).toStrictEqual(expected);
        expect(buildTable(table).bytes()).toStrictEqual(expected);
    }

    it.prop([strings, fc.constantFrom(...OFFSET_TYPES)])(
        'should write any string as TextEncoder encodes it, with lone surrogates as U+FFFD',
        (value, offsetType) => {
            fc.pre(fitsItsLayout(stringTable(value, offsetType)));
            expectEncoded(value, offsetType);
        }
    );

    // The sizer counts the string's UTF-8, so the writer has no bytes past
    // it when it's the table's last field
    it.each(Object.entries(SHORTFALL_STRINGS))(
        'should write a %s string that encodeInto() stops short of as the last field',
        (_, value) => {
            expectEncoded(value, 'uint16');
        }
    );
});

describe('tables longer than the offsets address', () => {
    const NARROW_OFFSET_TYPES: OffsetType[] = ['uint8', 'uint16'];

    // Fields after which a table's length doesn't depend on where they start
    const unpaddedFields = FIELDS.filter(
        field =>
            field.type !== 'table' &&
            !(isArrayField(field) && ELEMENT_SIZES[elementTypeOf(field.type)] > 1) &&
            !(field.type === 'struct[]' && structAlignment(field.fields) > 1)
    ).map(field => nestedInPlace({ layout: UINT8_LAYOUT, fields: [field] }).fields[0]);

    const tablesWithLastFields = fc.oneof(
        ...NARROW_OFFSET_TYPES.map(offsetType =>
            fc.record({ table: inPlaceTables([offsetType]), last: unpaddedFields })
        )
    );

    // Each run writes and builds tables of up to 64 KiB
    it.prop([tablesWithLastFields], { numRuns: 30 })(
        'should write a table as long as its offset type addresses, and throw BuildError for one a byte longer',
        ({ table, last }) => {
            const max = MAX_VALUES[table.layout.offsetType];
            const withBytes = (length: number): TableDescription =>
                nestedInPlace({ ...table, fields: [...table.fields, bytesField(length), last] });

            const shortest = withBytes(0);
            fc.pre(fitsItsLayout(shortest));
            const room = max - buildTable(shortest).bytes().length;

            const longest = withBytes(room);
            const bytes = writeTable(longest);
            expect(bytes).toHaveLength(max);
            // Compared in a loop, since the matcher compares 64 KiB slowly
            expect(sameBytes(bytes, buildTable(longest).bytes())).toBe(true);

            const tooLong = withBytes(room + 1);
            expect(() => writeTable(tooLong)).toThrow(
                new BuildError({
                    kind: 'too-long',
                    length: max + 1,
                    offsetType: table.layout.offsetType
                })
            );
        }
    );

    it.prop([inPlaceTables(NARROW_OFFSET_TYPES), fc.nat({ max: 300 })])(
        'should throw RangeError for any table that TableBuilder rejects as too long',
        (table, length) => {
            const longer = { ...table, fields: [...table.fields, bytesField(length)] };

            expect(outcomeOf(() => writeTable(longer))).toStrictEqual(
                outcomeOf(() => buildTable(longer).bytes())
            );
        }
    );

    it('should reject a table of uint32 offsets past 4 GiB before allocating it', () => {
        // The table would hold its offset, its length and 2^32 elements
        const sizer = new TableSizer(1);
        sizer.addInt8Array(MAX_VALUES.uint32 + 1);

        expect(() => sizer.writer()).toThrow(
            new BuildError({ kind: 'too-long', length: 4_294_967_304, offsetType: 'uint32' })
        );
    });

    it.each(['uint8', 'uint16'] as const)(
        'should reject a header longer than %s offsets address, as TableBuilder does',
        offsetType => {
            const max = MAX_VALUES[offsetType];

            for (const sized of [false, true]) {
                const layout = TableLayout.create({ sized, offsetType });
                const fields = Math.floor(max / OFFSET_SIZES[offsetType]) - (sized ? 1 : 0);

                const error = `A header of ${fields + 1} fields doesn't fit in ${offsetType} offsets`;

                expect(() => new TableSizer(fields, layout)).not.toThrow();
                expect(() => new TableSizer(fields + 1, layout)).toThrow(error);
                expect(() => new TableWriter(new Uint8Array(max), fields, layout)).not.toThrow();
                expect(() => new TableWriter(new Uint8Array(max), fields + 1, layout)).toThrow(
                    error
                );
            }
        }
    );

    it.each(['uint8', 'uint16'] as const)(
        'should reject bytes longer than %s offsets address before writing the header',
        offsetType => {
            const max = MAX_VALUES[offsetType];
            const layout = TableLayout.create({ sized: true, offsetType });
            const bytes = new Uint8Array(max + 1).fill(99);
            const lengthSlot = bytes.subarray(0, OFFSET_SIZES[offsetType]);

            expect(() => new TableWriter(new Uint8Array(max), 0, layout)).not.toThrow();
            expect(() => new TableWriter(bytes, 0, layout)).toThrow(
                new RangeError(`A table of ${max + 1} bytes is too long for ${offsetType} offsets`)
            );
            expect(lengthSlot).toStrictEqual(new Uint8Array(lengthSlot.length).fill(99));
        }
    );
});

describe('versions', () => {
    it.each([
        ['uint8', 0],
        ['uint8', 255],
        ['uint16', 65_535],
        ['uint32', 0xffff_ffff]
    ] as const)(
        "should write a %s layout's version (%s) from the builder, the sizer's writer, a writer and tableBytes()",
        (offsetType, version) => {
            const layout = TableLayout.create({ version, offsetType });
            const size = layout.offsetSize();

            const tables = [
                new TableBuilder(0, layout).bytes(),
                new TableSizer(0, layout).writer().bytes(),
                new TableWriter(new Uint8Array(size), 0, layout).bytes(),
                TableWriter.tableBytes(0, layout, size)
            ];

            for (const table of tables) {
                expect(new TableReader(table, layout).version()).toBe(version);
            }
        }
    );

    it('should check the count before the header, as TableBuilder does', () => {
        const layout = TableLayout.create({ version: 1, offsetType: 'uint8' });
        const count = new RangeError('A count must be a non-negative integer, not -1');
        const header = new BuildError({
            kind: 'header-too-long',
            fields: 300,
            offsetType: 'uint8'
        });

        expect(() => new TableBuilder(-1, layout)).toThrow(count);
        expect(() => new TableSizer(-1, layout)).toThrow(count);
        expect(() => TableWriter.tableBytes(-1, layout, 1)).toThrow(count);
        expect(() => new TableBuilder(300, layout)).toThrow(header);
        expect(() => new TableSizer(300, layout)).toThrow(header);
        expect(() => TableWriter.tableBytes(300, layout, 1)).toThrow(header);
    });
});

describe('counts and sizes', () => {
    // Negative, fractional and non-finite numbers, and integers past those
    // that a double holds exactly
    const invalidCounts = fc.double().filter(count => !(Number.isSafeInteger(count) && count >= 0));

    it.prop([invalidCounts])(
        'should reject a number of fields that is not a non-negative integer, as TableBuilder does',
        fields => {
            const error = new RangeError(`A count must be a non-negative integer, not ${fields}`);

            expect(() => new TableBuilder(fields)).toThrow(error);
            expect(() => new TableSizer(fields)).toThrow(error);
            expect(() => new TableWriter(new Uint8Array(0), fields)).toThrow(error);
        }
    );

    it.prop([invalidCounts])(
        'should reject a count that is not a non-negative integer, and leave the sizer and writer as they were',
        count => {
            const sizer = new TableSizer(2);
            expect(() => sizer.addUint16Array(count)).toThrow(RangeError);
            expect(() => sizer.addStructArray(count, 2, 2)).toThrow(RangeError);
            expect(() => sizer.addVector(count)).toThrow(RangeError);
            expect(() => sizer.startTable(count)).toThrow(RangeError);
            sizer.addUint16Array(1);
            sizer.addVector(0);

            const writer = sizer.writer();
            expect(() => writer.setVector(1, count)).toThrow(RangeError);
            expect(() => writer.startTable(count)).toThrow(RangeError);
            writer.setUint16Array(0, [7]);
            writer.setVector(1, 0);

            const builder = new TableBuilder(2);
            builder.setUint16Array([7]);
            builder.setVector([]);
            expect(writer.bytes()).toStrictEqual(builder.bytes());
        }
    );

    it.each([0, -2, 1.5, Number.NaN, Number.POSITIVE_INFINITY])(
        'should reject an array of structs of %s bytes, as the writer does',
        size => {
            // No bytes are a whole number of structs of 0 bytes, and no struct
            // has the other sizes
            const error =
                size === 0
                    ? new BuildError({ kind: 'not-whole-structs', length: 0, size })
                    : new RangeError(`A struct's size must be a positive integer, not ${size}`);

            expect(() => new TableSizer(1).addStructArray(1, size, 1)).toThrow(error);
            expect(() =>
                new TableSizer(1).writer().setStructArray(0, new Uint8Array(0), size, 1)
            ).toThrow(error);
        }
    );

    it.each([-2, 1.5, Number.NaN, Number.POSITIVE_INFINITY])(
        'should reject a struct of %s bytes',
        size => {
            expect(() => new TableSizer(1).addStruct(size)).toThrow(
                new RangeError(`A struct's size must be a non-negative integer, not ${size}`)
            );
        }
    );

    it('should write a struct of 0 bytes as TableBuilder does', () => {
        const sizer = new TableSizer(2);
        sizer.addStruct(0);
        sizer.addUint8();
        const writer = sizer.writer();
        writer.setStruct(0, new Uint8Array(0));
        writer.setUint8(1, 7);

        const builder = new TableBuilder(2);
        builder.setStruct(new Uint8Array(0));
        builder.setUint8(7);
        expect(writer.bytes()).toStrictEqual(builder.bytes());
    });
});

/** A field padded to an alignment, which a test sizes, writes and builds */
interface FieldKind {
    name: string;
    add(sizer: TableSizer): void;
    set(writer: TableWriter, index: number): void;
    build(builder: TableBuilder): void;
}

const STRUCT = Uint8Array.of(1, 2, 3, 4);

const ALIGNED_KINDS: FieldKind[] = [
    {
        name: 'struct[]',
        add: sizer => sizer.addStructArray(1, STRUCT.length, 4),
        set: (writer, index) => writer.setStructArray(index, STRUCT, STRUCT.length, 4),
        build: builder => builder.setStructArray(STRUCT, STRUCT.length, 4)
    },
    {
        name: 'table',
        add: sizer => {
            sizer.addTable(8);
            sizer.endTable(sizer.startTable(0));
        },
        set: (writer, index) => {
            writer.setTable(index, 8);
            writer.endTable(writer.startTable(0));
        },
        build: builder => builder.setTable(new TableBuilder(0), 8)
    }
];

/**
 * Writes a table of a uint8, a field of `kind` and a uint8, calling `before`
 * once the first uint8 is written, and returns its bytes, which it checks
 * are TableBuilder's
 */
function writeAround(kind: FieldKind, before: (writer: TableWriter) => void): Uint8Array {
    const sizer = new TableSizer(3);
    sizer.addUint8();
    kind.add(sizer);
    sizer.addUint8();

    const writer = sizer.writer();
    writer.setUint8(0, 9);
    before(writer);
    kind.set(writer, 1);
    writer.setUint8(2, 8);

    const builder = new TableBuilder(3);
    builder.setUint8(9);
    kind.build(builder);
    builder.setUint8(8);
    expect(writer.bytes()).toStrictEqual(builder.bytes());

    return writer.bytes();
}

describe('alignments', () => {
    const ALIGNMENTS = [0, 3, -4, 16, 1.5, Number.NaN];

    it.each(ALIGNMENTS)(
        'should reject an alignment of %s from the sizer and builder',
        alignment => {
            const error = new RangeError(`An alignment of ${alignment} isn't 1, 2, 4 or 8 bytes`);
            const invalid = alignment as 1;

            expect(() => new TableSizer(1).addTable(invalid)).toThrow(error);
            expect(() => new TableSizer(1).addStructArray(1, 4, invalid)).toThrow(error);
            expect(() => new TableBuilder(1).setTable(new Uint8Array(0), invalid)).toThrow(error);
            expect(() => new TableBuilder(1).setStructArray(STRUCT, 4, invalid)).toThrow(error);
        }
    );

    it.each(ALIGNMENTS.flatMap(alignment => ALIGNED_KINDS.map(kind => [alignment, kind] as const)))(
        'should reject an alignment of %s from the writer, and leave it where it was',
        (alignment, kind) => {
            const error = new RangeError(`An alignment of ${alignment} isn't 1, 2, 4 or 8 bytes`);
            const invalid = alignment as 1;

            writeAround(kind, writer => {
                if (kind.name === 'table') {
                    expect(() => writer.setTable(1, invalid)).toThrow(error);
                } else {
                    expect(() => writer.setStructArray(1, STRUCT, STRUCT.length, invalid)).toThrow(
                        error
                    );
                }
            });
        }
    );
});

describe('bytes that are part of a larger buffer', () => {
    it.prop([inPlaceTables(), fc.integer({ min: 1, max: 255 })])(
        'should write zero padding into bytes that are not zero',
        (table, fill) => {
            const expected = buildTable(table).bytes();
            const bytes = new Uint8Array(expected.length).fill(fill);

            expect(writeTableInto(table, bytes)).toStrictEqual(expected);
        }
    );

    it('should zero the padding before an array and a nested table in reused bytes', () => {
        // A uint8 leaves the uint32[]'s count 3 bytes short of its alignment,
        // and a uint16 the nested table of float64s 1 byte short of its own
        const table: TableDescription = {
            fields: [
                { type: 'uint8', value: 1 },
                { type: 'uint32[]', value: [2] },
                { type: 'uint16', value: 3 },
                {
                    type: 'table',
                    from: 'builder',
                    table: {
                        layout: { sized: false, versioned: false, offsetType: 'uint32' },
                        fields: [{ type: 'float64[]', value: [4] }]
                    }
                }
            ],
            layout: { sized: false, versioned: false, offsetType: 'uint32' }
        };
        const expected = buildTable(table).bytes();

        expect(writeTableInto(table, new Uint8Array(expected.length).fill(0xee))).toStrictEqual(
            expected
        );
    });

    it.prop([inPlaceTables(), SLICES])(
        'should write a table into a slice of a larger buffer, and nothing around it',
        (table, slice) => {
            const expected = writeTable(table);
            const bytes = sliceOf(new Uint8Array(expected.length), slice);

            expect(writeTableInto(table, bytes)).toStrictEqual(expected);
            expect(bytesAround(bytes)).toStrictEqual(filled(bytes, slice.fill));
        }
    );

    it.prop([inPlaceTables(), SLICES, fc.nat()])(
        'should throw RangeError for a slice shorter than the table, and write nothing past it',
        (table, slice, cut) => {
            const length = writeTable(table).length;
            fc.pre(length > 0);
            const bytes = sliceOf(new Uint8Array(length - 1 - (cut % length)), slice);

            expect(() => writeTableInto(table, bytes)).toThrow(RangeError);
            expect(bytesAround(bytes)).toStrictEqual(filled(bytes, slice.fill));
        }
    );

    it.prop([inPlaceTables(), fc.nat({ max: 64 }), fc.nat({ max: 0xff })])(
        "should write a table into the start of the sizer's writer's bytes, as into new bytes, and leave the rest of them as they were",
        (table, extra, fill) => {
            const expected = writeTable(table);
            const bytes = new Uint8Array(expected.length + extra).fill(fill);
            const written = writeTable(table, bytes);

            expect(written).toStrictEqual(expected);
            expect(written.buffer).toBe(bytes.buffer);
            expect(written.byteOffset).toBe(bytes.byteOffset);
            expect(bytes.subarray(expected.length)).toStrictEqual(new Uint8Array(extra).fill(fill));
        }
    );

    it.prop([inPlaceTables(), fc.nat(), fc.nat({ max: 0xff })])(
        "should throw RangeError, naming the table's length, for the sizer's writer of bytes shorter than the table, and write none of them",
        (table, cut, fill) => {
            const length = writeTable(table).length;
            fc.pre(length > 0);
            const bytes = new Uint8Array(length - 1 - (cut % length)).fill(fill);

            expect(() => writeTable(table, bytes)).toThrow(
                new RangeError(
                    `The table is ${length} bytes, longer than the ${bytes.length} bytes given`
                )
            );
            expect(bytes).toStrictEqual(new Uint8Array(bytes.length).fill(fill));
        }
    );

    it('should throw RangeError for an array past the slice before writing it', () => {
        const buffer = new Uint8Array(32).fill(99);
        const writer = new TableWriter(buffer.subarray(0, 8), 1);

        expect(() => writer.setUint8Array(0, Uint8Array.of(42, 43, 44, 45))).toThrow(
            new RangeError("The fields need 12 bytes, more than the table's 8")
        );
        expect(buffer.subarray(8)).toStrictEqual(new Uint8Array(24).fill(99));
    });
});

describe('arrays that grow after they are counted', () => {
    // Bytes whose offset in their buffer covers aligned and unaligned arrays
    it.prop([ARRAY_FIELDS, fc.nat(), fc.constantFrom(...OFFSET_TYPES), SLICES])(
        'should throw RangeError and write nothing in or past the bytes, leaving the writer where it was',
        (field, cut, offsetType, slice) => {
            fc.pre(field.value.length > 0);
            const counted = { ...field, value: field.value.slice(0, cut % field.value.length) };
            const table: TableDescription = {
                layout: { sized: false, versioned: false, offsetType },
                fields: [counted]
            };
            fc.pre(fitsItsLayout(table));

            const expected = writeTable(table);
            const bytes = sliceOf(new Uint8Array(expected.length), slice);
            const writer = new TableWriter(bytes, 1, TableLayout.create({ offsetType }));
            const before = new Uint8Array(bytes.buffer.slice(0));

            const grown = growing(valuesOf(field), counted.value.length);
            expect(() => setArray(writer, field, grown)).toThrow(RangeError);
            expect(new Uint8Array(bytes.buffer)).toStrictEqual(before);

            setArray(writer, counted, valuesOf(counted));
            expect(writer.bytes()).toStrictEqual(expected);
        }
    );

    it('should throw RangeError for an array-like whose length grows past the bytes', () => {
        const buffer = new Uint8Array(24).fill(99);
        const writer = new TableWriter(buffer.subarray(0, 9), 1);
        const values = growing([42, 43, 44, 45], 1);

        expect(() => writer.setUint8Array(0, values)).toThrow(RangeError);
        expect(buffer.subarray(4)).toStrictEqual(new Uint8Array(20).fill(99));
    });
});

describe('a table ending in large numeric arrays', () => {
    const samples = new Float64Array(32_768).fill(-0);

    function sized(): TableSizer {
        const sizer = new TableSizer(5, TableLayout.create({ sized: true, version: 7 }));
        sizer.addUint8();
        sizer.startArrays();
        sizer.addFloat64Array(samples.length);
        sizer.addUint16Array(0);
        sizer.addUint8Array(3);
        return sizer;
    }

    function start(writer: TableWriter): void {
        writer.setUint8(0, 9);
        writer.setAbsent(1);
        writer.setFloat64Array(2, samples);
        writer.setUint16Array(3, []);
    }

    it.prop([ARRAY_FIELDS, fc.boolean()])(
        'should write each numeric array and the padding before the next as into reused bytes',
        (field, sizedHeader) => {
            const layout = TableLayout.create({ sized: sizedHeader });
            const sizer = new TableSizer(2, layout);
            sizer.startArrays();
            addField(sizer, field);
            sizer.addFloat64Array(samples.length);

            const expected = sizer.writer(new Uint8Array(sizer.byteLength()).fill(0xa7));
            const writer = sizer.arrayWriter();
            for (const destination of [expected, writer]) {
                setArray(destination, field, valuesOf(field));
                destination.setFloat64Array(1, samples);
            }

            expect(sameBytes(writer.bytes(), expected.bytes())).toBe(true);
        }
    );

    it('should initialize padding, an absent offset, an empty array and a shortened array-like', () => {
        const sizer = sized();
        const expected = sizer.writer(new Uint8Array(sizer.byteLength()).fill(0xaf));
        start(expected);
        expected.setUint8Array(4, [42, 0, 0]);

        const writer = sizer.arrayWriter();
        start(writer);
        writer.setUint8Array(4, growing([42], 3));
        expect(writer.bytes()).toStrictEqual(expected.bytes());
    });

    it('should fill the rest of a typed array whose own length exceeds its element count', () => {
        const writer = sized().arrayWriter();
        start(writer);
        const values = Uint8Array.of(7);
        Object.defineProperty(values, 'length', { value: 3 });
        writer.setUint8Array(4, values);
        expect(writer.bytes().slice(-3)).toStrictEqual(Uint8Array.of(7, 0, 0));
    });

    it('should copy float16s before a prototype lookup can shrink their buffer', () => {
        const length = 65_536;
        const size = length * Float16Array.BYTES_PER_ELEMENT;
        const buffer = new ArrayBuffer(size, { maxByteLength: size });
        const values = new Float16Array(buffer).fill(-0);
        // An instanceof check may run user code even on a typed array.
        Object.setPrototypeOf(
            values,
            new Proxy(Float16Array.prototype, {
                getPrototypeOf() {
                    buffer.resize(0);
                    return Float16Array.prototype;
                }
            })
        );

        const sizer = new TableSizer(1);
        sizer.startArrays();
        sizer.addFloat16Array(length);
        const writer = sizer.arrayWriter();
        expect(() => writer.bytes()).toThrow(BuildError);
        writer.setFloat16Array(0, values);

        const read = new TableReader(writer.bytes()).getFloat16Array(4);
        expect(read).toHaveLength(length);
        expect(read.every(element => Object.is(element, -0))).toBe(true);
    });

    it('should reject incomplete writes and allow a retry after an element throws', () => {
        const sizer = sized();
        const writer = sizer.arrayWriter();
        const target = writer.target();
        expect(target.byteOffset).toBe(0);
        expect(target.buffer.byteLength).toBe(target.byteLength);
        expect(target).toStrictEqual(sizer.writer().target().subarray(0, target.length));
        expect(() => writer.bytes()).toThrow(BuildError);
        start(writer);
        expect(() => writer.setUint8Array(4, growing([1, 2, 3, 4], 3))).toThrow(RangeError);
        const failure = new Error('failed to read the next element');
        const values = {
            length: 3,
            0: 42,
            get 1(): number {
                throw failure;
            }
        };
        expect(() => writer.setUint8Array(4, values)).toThrow(failure);
        expect(() => writer.bytes()).toThrow(BuildError);
        writer.setUint8Array(4, [1, 2, 3]);
        const bytes = writer.bytes();
        expect(bytes).toHaveLength(sizer.byteLength());
        expect(bytes.slice(-3)).toStrictEqual(Uint8Array.of(1, 2, 3));
    });
});

describe('fields that differ from those sized', () => {
    it('should throw RangeError for an array longer than the one sized, and write none of it', () => {
        const sizer = new TableSizer(2);
        sizer.addUint16Array(1);
        sizer.addUint8();
        const writer = sizer.writer();

        expect(() => writer.setUint16Array(0, [1, 2, 3])).toThrow(
            new RangeError("The fields need 18 bytes, more than the table's 15")
        );
        writer.setUint16Array(0, [7]);
        writer.setUint8(1, 8);

        const builder = new TableBuilder(2);
        builder.setUint16Array([7]);
        builder.setUint8(8);
        expect(writer.bytes()).toStrictEqual(builder.bytes());
    });

    it('should throw RangeError for a string longer than the one sized', () => {
        const sizer = new TableSizer(1);
        sizer.addString('a');
        const writer = sizer.writer();

        expect(() => writer.setString(0, 'ab')).toThrow(RangeError);
    });

    it('should throw BuildError from bytes() for fields shorter than those sized', () => {
        const sizer = new TableSizer(1);
        sizer.addString('ab');
        const writer = sizer.writer();
        writer.setString(0, 'a');

        expect(() => writer.bytes()).toThrow(
            new BuildError({ kind: 'not-as-sized', written: 9, length: 10 })
        );
    });
});

describe('indices and item ends outside their table', () => {
    // The table's bytes are undefined then, but the writer's bytes bound them
    const positions = fc.oneof(
        fc.integer({ min: -4, max: 64 }),
        fc.integer({ min: -(2 ** 33), max: 2 ** 33 })
    );

    it.prop([inPlaceTables(), SLICES, fc.nat(), positions])(
        'should write nothing outside the bytes, whatever the index of a field or the item of an end',
        (table, slice, call, position) => {
            const length = writeTable(table).length;
            const counter = new IndexReplacer(-1, 0);
            writeTableThrough(table, new Uint8Array(length), writer => counter.wrap(writer));
            fc.pre(counter.calls() > 0);

            const replacer = new IndexReplacer(call % counter.calls(), position);
            const bytes = sliceOf(new Uint8Array(length), slice);
            const outcome = outcomeOf(() =>
                writeTableThrough(table, bytes, writer => replacer.wrap(writer))
            );

            expect(outcome instanceof Uint8Array || outcome === 'RangeError').toBe(true);
            expect(bytesAround(bytes)).toStrictEqual(filled(bytes, slice.fill));
        }
    );
});

/**
 * Passes a writer its calls, with the index of one field or the item of one
 * end replaced by another, as a caller other than the generated code might
 * pass it
 */
class IndexReplacer {
    readonly #call: number;
    readonly #value: number;
    #calls = 0;

    /** Replaces the index or item of call `call` of those that take one */
    constructor(call: number, value: number) {
        this.#call = call;
        this.#value = value;
    }

    /** The calls that took an index or item */
    calls(): number {
        return this.#calls;
    }

    wrap(writer: TableWriter): TableWriter {
        return new Proxy(writer, {
            get: (target, name) => {
                const member: unknown = Reflect.get(target, name);
                if (typeof member !== 'function') {
                    return member;
                }

                const method = member as (...args: unknown[]) => unknown;
                return (...args: unknown[]) => this.#forward(target, method, name, args);
            }
        });
    }

    #forward(
        writer: TableWriter,
        method: (...args: unknown[]) => unknown,
        name: string | symbol,
        args: unknown[]
    ): unknown {
        // setItemEnd(vector, item), and every other setter set*(index, ...)
        const argument = name === 'setItemEnd' ? 1 : String(name).startsWith('set') ? 0 : -1;
        if (argument >= 0 && this.#calls++ === this.#call) {
            args[argument] = this.#value;
        }

        return method.apply(writer, args);
    }
}

const UINT8_LAYOUT = { sized: false, versioned: false, offsetType: 'uint8' } as const;

/** A uint8[] of `length` bytes */
function bytesField(length: number): FieldDescription {
    return { type: 'uint8[]', value: new Array<number>(length).fill(0) };
}

/** The values of an array field, as its setter takes them */
function valuesOf({ type, value }: ArrayField): Array<number | bigint> {
    return type === 'int64[]' || type === 'uint64[]'
        ? value.map(element => BigInt(element))
        : value.map(fromJsonNumber);
}

/** Writes an array field, field 0, with its type's setter */
function setArray(
    writer: TableWriter,
    { type }: ArrayField,
    values: ArrayLike<number | bigint>
): void {
    const element = elementTypeOf(type);
    const setter = `set${element[0].toUpperCase()}${element.slice(1)}Array`;

    (writer[setter as keyof TableWriter] as (index: number, values: unknown) => void).call(
        writer,
        0,
        values
    );
}

/** The bytes of the buffer before and after `bytes` */
function bytesAround(bytes: Uint8Array): Uint8Array {
    const buffer = new Uint8Array(bytes.buffer);
    const end = bytes.byteOffset + bytes.length;

    return Uint8Array.of(...buffer.subarray(0, bytes.byteOffset), ...buffer.subarray(end));
}

/** As many bytes as there are around `bytes`, each `fill` */
function filled(bytes: Uint8Array, fill: number): Uint8Array {
    return new Uint8Array(bytes.buffer.byteLength - bytes.length).fill(fill);
}

function sameBytes(left: Uint8Array, right: Uint8Array): boolean {
    return left.length === right.length && left.every((byte, index) => byte === right[index]);
}

describe("conversions, as the README's table states them", () => {
    /** The bytes of field 0's value, from a builder and a writer of one field */
    function written(
        add: (sizer: TableSizer) => void,
        set: (writer: TableWriter) => void,
        build: (builder: TableBuilder) => void
    ): number[] {
        const sizer = new TableSizer(1);
        add(sizer);
        const writer = sizer.writer();
        set(writer);

        const builder = new TableBuilder(1);
        build(builder);
        expect(writer.bytes()).toStrictEqual(builder.bytes());

        return Array.from(builder.bytes().subarray(4));
    }

    it('should wrap an integer outside its field’s range', () => {
        for (const [value, byte] of [
            [300, 44],
            [-1, 255]
        ]) {
            expect(
                written(
                    sizer => sizer.addUint8(),
                    writer => writer.setUint8(0, value),
                    builder => builder.setUint8(value)
                )
            ).toStrictEqual([byte]);
        }
        expect(
            written(
                sizer => sizer.addUint8Array(2),
                writer => writer.setUint8Array(0, [300, -1]),
                builder => builder.setUint8Array([300, -1])
            )
        ).toStrictEqual([2, 0, 0, 0, 44, 255]);
        expect(
            written(
                sizer => sizer.addUint64(),
                writer => writer.setUint64(0, 2n ** 64n + 5n),
                builder => builder.setUint64(2n ** 64n + 5n)
            )
        ).toStrictEqual([5, 0, 0, 0, 0, 0, 0, 0]);
    });

    it('should truncate a fraction or NaN for an integer field', () => {
        expect(
            written(
                sizer => sizer.addUint8Array(2),
                writer => writer.setUint8Array(0, [1.5, Number.NaN]),
                builder => builder.setUint8Array([1.5, Number.NaN])
            )
        ).toStrictEqual([2, 0, 0, 0, 1, 0]);
        for (const [value, byte] of [
            [1.5, 1],
            [Number.NaN, 0]
        ]) {
            expect(
                written(
                    sizer => sizer.addUint8(),
                    writer => writer.setUint8(0, value),
                    builder => builder.setUint8(value)
                )
            ).toStrictEqual([byte]);
        }
    });

    it('should write a number too large for a float32 as infinity', () => {
        // Little-endian, as the format writes them on every host
        const infinity = [0x00, 0x00, 0x80, 0x7f];
        const negativeInfinity = [0x00, 0x00, 0x80, 0xff];

        expect(
            written(
                sizer => sizer.addFloat32(),
                writer => writer.setFloat32(0, 1e300),
                builder => builder.setFloat32(1e300)
            )
        ).toStrictEqual(infinity);
        expect(
            written(
                sizer => sizer.addFloat32Array(1),
                writer => writer.setFloat32Array(0, [-1e300]),
                builder => builder.setFloat32Array([-1e300])
            )
        ).toStrictEqual([1, 0, 0, 0, ...negativeInfinity]);
    });

    it('should write a number too large for a float16 as infinity', () => {
        // 65,520 is halfway from the largest float16 to 2^16, and rounds to
        // infinity, as 1e300 does
        for (const value of [65_520, 1e300]) {
            expect(
                written(
                    sizer => sizer.addFloat16(),
                    writer => writer.setFloat16(0, value),
                    builder => builder.setFloat16(value)
                )
            ).toStrictEqual([0x00, 0x7c]);
            expect(
                written(
                    sizer => sizer.addFloat16Array(1),
                    writer => writer.setFloat16Array(0, [-value]),
                    builder => builder.setFloat16Array([-value])
                )
            ).toStrictEqual([1, 0, 0, 0, 0x00, 0xfc]);
        }
    });

    it('should write every NaN as the quiet NaN, without its sign or payload', () => {
        // A float64 NaN with a payload, and one with its sign bit set
        const nans = new Float64Array(2);
        new BigUint64Array(nans.buffer).set([0x7ff4_0000_0000_0001n, 0xfff8_0000_0000_0000n]);

        for (const value of nans) {
            expect(
                written(
                    sizer => sizer.addFloat16(),
                    writer => writer.setFloat16(0, value),
                    builder => builder.setFloat16(value)
                )
            ).toStrictEqual([0x00, 0x7e]);
        }
    });

    it('should write the NaNs of arrays that it converts as the quiet NaN', () => {
        // NaNs with payloads and sign bits, whose bits an engine may keep
        // when a typed array converts them, and 1.5 between them
        const float64s = new Float64Array(3);
        new BigUint64Array(float64s.buffer).set([
            0x7ffc_0000_0012_3456n,
            0x3ff8_0000_0000_0000n,
            0xfff0_0400_0000_0000n
        ]);
        const float32s = new Float32Array(3);
        new Uint32Array(float32s.buffer).set([0x7f80_0001, 0x3fc0_0000, 0xffc1_2345]);

        for (const values of [float64s, float32s, [...float64s]]) {
            expect(
                written(
                    sizer => sizer.addFloat16Array(3),
                    writer => writer.setFloat16Array(0, values),
                    builder => builder.setFloat16Array(values)
                )
            ).toStrictEqual([3, 0, 0, 0, 0x00, 0x7e, 0x00, 0x3e, 0x00, 0x7e]);
        }

        // A NaN at each position of arrays of 1 to 9 float16s, among
        // infinities, which share its exponent, so that it's found first,
        // last, with and without a float16 beside it
        for (let count = 1; count <= 9; count++) {
            for (let at = 0; at < count; at++) {
                const values = new Float64Array(count).fill(-Infinity);
                values[at] = float64s[2];
                const expected = Array.from({ length: count }, (_, index) =>
                    index === at ? [0x00, 0x7e] : [0x00, 0xfc]
                ).flat();

                expect(
                    written(
                        sizer => sizer.addFloat16Array(count),
                        writer => writer.setFloat16Array(0, values),
                        builder => builder.setFloat16Array(values)
                    )
                ).toStrictEqual([count, 0, 0, 0, ...expected]);
            }
        }
    });

    it('should copy a Float16Array as its bytes, payloads of NaNs too', () => {
        const values = new Float16Array(2);
        new Uint16Array(values.buffer).set([0x7d01, 0xffff]);

        expect(
            written(
                sizer => sizer.addFloat16Array(2),
                writer => writer.setFloat16Array(0, values),
                builder => builder.setFloat16Array(values)
            )
        ).toStrictEqual([2, 0, 0, 0, 0x01, 0x7d, 0xff, 0xff]);
    });

    it('should write a lone surrogate as U+FFFD', () => {
        expect(
            written(
                sizer => sizer.addString('\ud800'),
                writer => writer.setString(0, '\ud800'),
                builder => builder.setString('\ud800')
            )
        ).toStrictEqual([3, 0, 0, 0, 0xef, 0xbf, 0xbd]);
    });

    it('should throw TypeError for a number for a 64-bit integer, or a bigint for another type', () => {
        const writer = (add: (sizer: TableSizer) => void): TableWriter => {
            const sizer = new TableSizer(1);
            add(sizer);
            return sizer.writer();
        };

        const builder = (set: (builder: TableBuilder) => void): TableBuilder => {
            const built = new TableBuilder(1);
            set(built);
            return built;
        };

        expect(() => builder(built => built.setInt64(1 as unknown as bigint)).bytes()).toThrow(
            TypeError
        );
        expect(() =>
            writer(sizer => sizer.addUint64()).setUint64(0, 1 as unknown as bigint)
        ).toThrow(TypeError);
        expect(() =>
            builder(built => built.setUint8Array([1n] as unknown as number[])).bytes()
        ).toThrow(TypeError);
        expect(() =>
            writer(sizer => sizer.addFloat64()).setFloat64(0, 1n as unknown as number)
        ).toThrow(TypeError);
        expect(() =>
            writer(sizer => sizer.addInt64Array(1)).setInt64Array(0, [1] as unknown as bigint[])
        ).toThrow(TypeError);
    });
});

describe('fields that generated code writes into the room reserved for them', () => {
    /** The bytes of a table's header, which `tableBytes()` writes */
    const headerOf = ({ layout }: TableDescription): number =>
        (Number(layout.sized) + Number(layout.versioned)) * OFFSET_SIZES[layout.offsetType];

    /** `tableBytes()` of the table's layout */
    const tableBytesOf = (
        table: TableDescription,
        length: number,
        bytes?: Uint8Array
    ): Uint8Array => {
        return TableWriter.tableBytes(table.fields.length, writtenLayoutOf(table), length, bytes);
    };

    it.prop([inPlaceTables()])(
        'should write the bytes of TableBuilder with nested tables, vectors of tables of one length and arrays of structs written whole where the writer reserves them',
        table => {
            expect(outcomeOf(() => writeTableReserving(table))).toStrictEqual(
                outcomeOf(() => writeTable(table))
            );
        }
    );

    it('should write a vector of tables of one length whole, with the end of each', () => {
        const item: TableDescription = {
            layout: UINT8_LAYOUT,
            fields: [
                { type: 'uint16', value: 7 },
                { type: 'uint8', value: 9 }
            ]
        };
        const table: TableDescription = {
            layout: { sized: true, versioned: false, offsetType: 'uint8' },
            fields: [
                { type: 'uint8', value: 1 },
                {
                    type: 'vector',
                    items: [0, 1, 2].map(() => ({ from: 'builder' as const, table: item }))
                }
            ]
        };

        const bytes = writeTableReserving(table);
        expect(bytes).toStrictEqual(buildTable(table).bytes());
        // The length, 2 offsets, the uint8, the count, 3 ends and 3 items of 5 bytes
        expect(bytes).toHaveLength(23);
        expect([...bytes.subarray(4, 8)]).toStrictEqual([3, 9, 14, 19]);
    });

    it.prop([inPlaceTables(), fc.nat({ max: 16 }), fc.nat({ max: 0xff })])(
        'should return bytes of a table with the header that TableBuilder writes, new or at the start of the given bytes',
        (table, extra, fill) => {
            const built = buildTable(table).bytes();
            const header = headerOf(table);

            const written = tableBytesOf(table, built.length);
            expect(written).toHaveLength(built.length);
            expect(written.subarray(0, header)).toStrictEqual(built.subarray(0, header));
            expect(written.subarray(header)).toStrictEqual(new Uint8Array(built.length - header));

            const bytes = new Uint8Array(built.length + extra).fill(fill);
            const into = tableBytesOf(table, built.length, bytes);
            expect(into.buffer).toBe(bytes.buffer);
            expect(into).toHaveLength(built.length);
            expect(into.subarray(0, header)).toStrictEqual(built.subarray(0, header));
            expect(bytes.subarray(header)).toStrictEqual(
                new Uint8Array(bytes.length - header).fill(fill)
            );
        }
    );

    it.each(OFFSET_TYPES)(
        'should return bytes as long as %s offsets address, and throw the sizer’s BuildError for a byte more',
        offsetType => {
            const max = MAX_VALUES[offsetType];
            const layout = TableLayout.create({ sized: true, offsetType });
            const sizer = new TableSizer(1, layout);
            sizer.addTableBytes(1, max + 1 - 2 * OFFSET_SIZES[offsetType]);

            if (offsetType !== 'uint32') {
                expect(TableWriter.tableBytes(1, layout, max)).toHaveLength(max);
            }
            expect(() => sizer.byteLength()).toThrow(
                `The table's fields make it ${max + 1} bytes, too long for ${offsetType} offsets`
            );
            expect(() => TableWriter.tableBytes(1, layout, max + 1)).toThrow(
                new BuildError({ kind: 'too-long', length: max + 1, offsetType })
            );
        }
    );

    it('should check the header as the sizer does, and bytes as its writer does, before writing any', () => {
        const versioned = TableLayout.create({ version: 9, offsetType: 'uint8' });
        const bytes = new Uint8Array(4).fill(7);

        expect(() => TableWriter.tableBytes(-1, TableLayout.DEFAULT, 1)).toThrow(RangeError);
        expect(() => TableWriter.tableBytes(1, versioned, 5, bytes)).toThrow(
            new RangeError('The table is 5 bytes, longer than the 4 bytes given')
        );
        expect(bytes).toStrictEqual(new Uint8Array(4).fill(7));
    });

    it('should throw RangeError for a nested table that does not fit, without moving', () => {
        const sizer = new TableSizer(2);
        sizer.addTable(1);
        sizer.addTableBytes(1, 4);
        sizer.addUint8();
        const writer = sizer.writer();
        writer.setTable(0, 1);

        expect(() => writer.reserveTableBytes(6)).toThrow(
            new RangeError("The fields need 14 bytes, more than the table's 13")
        );
        expect(writer.reserveTableBytes(4)).toBe(8);
        writer.setUint8(1, 3);
        expect(writer.bytes()).toHaveLength(13);
    });

    it('should throw RangeError for a vector of tables of an invalid count, or one that does not fit, writing none of it', () => {
        const sizer = new TableSizer(1);
        sizer.addVector(2);
        sizer.addTableBytes(2, 3);
        const writer = sizer.writer();
        const before = writer.target().slice();

        expect(() => writer.reserveTableVector(0, -1, 3)).toThrow(RangeError);
        expect(() => writer.reserveTableVector(0, 0.5, 3)).toThrow(RangeError);
        expect(() => writer.reserveTableVector(0, 2, 4)).toThrow(RangeError);
        expect(() => writer.reserveTableVector(0, 3, 3)).toThrow(RangeError);
        expect(writer.target()).toStrictEqual(before);

        expect(writer.reserveTableVector(0, 2, 3)).toBe(16);
        expect([...writer.bytes().subarray(0, 16)]).toStrictEqual([
            4, 0, 0, 0, 2, 0, 0, 0, 15, 0, 0, 0, 18, 0, 0, 0
        ]);
    });

    it('should throw RangeError for an array of structs of an invalid size or alignment, or one that does not fit, writing none of it', () => {
        const sizer = new TableSizer(1);
        sizer.addStructArray(2, 6, 2);
        const writer = sizer.writer();
        const before = writer.target().slice();

        expect(() => writer.reserveStructArray(0, 2, 0, 2)).toThrow(RangeError);
        expect(() => writer.reserveStructArray(0, 2, 6, 3 as never)).toThrow(RangeError);
        expect(() => writer.reserveStructArray(0, -1, 6, 2)).toThrow(RangeError);
        expect(() => writer.reserveStructArray(0, 3, 6, 2)).toThrow(RangeError);
        expect(writer.target()).toStrictEqual(before);

        expect(writer.reserveStructArray(0, 2, 6, 2)).toBe(8);
        writer.target().fill(1, 8);
        expect([...writer.bytes()]).toStrictEqual([
            4, 0, 0, 0, 2, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1
        ]);
    });
});

describe('strings that generated code encodes into the string scratch', () => {
    /** A string of any units, lone surrogates too, short or long */
    const scratchStrings = fc.oneof(
        fc.string({ unit: fc.constantFrom('a', 'é', '€', '😀', '\ud800', '\udc00') }),
        LONG_STRINGS
    );

    /** Tables of strings in runs, among fields that pad the arrays after them */
    const stringTables = fc
        .tuple(
            fc.constantFrom(...OFFSET_TYPES),
            fc.array(
                fc.oneof(
                    {
                        weight: 3,
                        arbitrary: scratchStrings.map(value => ({ type: 'string', value }))
                    },
                    { weight: 1, arbitrary: FIELDS }
                ) as fc.Arbitrary<FieldDescription>,
                { maxLength: 8 }
            )
        )
        .map(([offsetType, fields]): TableDescription =>
            nestedInPlace({ layout: { sized: false, versioned: false, offsetType }, fields })
        );

    it.prop([inPlaceTables()])(
        'should write the bytes of a sizer that counts each string, or throw as it does',
        table => {
            expect(outcomeOf(() => writeTableFromScratch(table))).toStrictEqual(
                outcomeOf(() => writeTable(table))
            );
        }
    );

    it.prop([stringTables])(
        'should write the bytes of TableBuilder for runs of any strings, or throw as it does for a table too long for its offsets',
        table => {
            expect(outcomeOf(() => writeTableFromScratch(table))).toStrictEqual(
                outcomeOf(() => buildTable(table).bytes())
            );
        }
    );

    it.each(Object.entries(SHORTFALL_STRINGS))(
        'should encode a %s string that encodeInto() stops short of whole',
        (_, string) => {
            const table: TableDescription = {
                layout: { sized: false, versioned: false, offsetType: 'uint32' },
                fields: [
                    { type: 'string', value: string },
                    { type: 'string', value: string }
                ]
            };

            expect(writeTableFromScratch(table)).toStrictEqual(buildTable(table).bytes());
        }
    );

    it('should take the scratch for strings that need up to 64 KiB of room, 3 bytes a code unit and a character more, and no longer', () => {
        // 3 bytes for each of 21,840 units, 12 of counts and 4 more are 64 KiB
        expect(takeStringScratch(21_840, 12)).toBeGreaterThan(0);
        expect(takeStringScratch(21_840, 13)).toBe(0);
        expect(takeStringScratch(21_841, 12)).toBe(0);
        expect(takeStringScratch(Number.NaN, 0)).toBe(0);
    });

    it('should hold a take’s strings until the scratch is taken again', () => {
        const first = takeStringScratch(1, 4);
        expect(holdsScratchStrings(first)).toBe(true);

        // Strings that may not fit don't take it
        expect(takeStringScratch(1_000_000, 4)).toBe(0);
        expect(holdsScratchStrings(first)).toBe(true);

        const second = takeStringScratch(1, 4);
        expect(holdsScratchStrings(first)).toBe(false);
        expect(holdsScratchStrings(second)).toBe(true);
    });

    it('should encode a string as its count and its UTF-8, and copy a run to a position', () => {
        takeStringScratch(3, 3);
        const first = encodeScratchString(0, 'a€', 2);
        const end = encodeScratchString(first, '\ud800', 1);
        const target = new Uint8Array(12).fill(0xaa);
        copyScratchStrings(0, end, target, 1);

        expect(first).toBe(6);
        expect(end).toBe(10);
        // U+FFFD for the lone surrogate
        expect([...target]).toStrictEqual([
            0xaa, 4, 0, 0x61, 0xe2, 0x82, 0xac, 3, 0xef, 0xbf, 0xbd, 0xaa
        ]);
    });

    it('should copy runs of every length to 300 bytes, from any position', () => {
        takeStringScratch(400, 8);
        const string = Array.from({ length: 300 }, (_, i) =>
            String.fromCharCode(0x21 + (i % 90))
        ).join('');
        const end = encodeScratchString(0, string, 4);
        const expected = new TextEncoder().encode(string);

        for (let length = 0; length <= 300; length++) {
            const start = end - length;
            const target = new Uint8Array(length + 2).fill(0xaa);
            copyScratchStrings(start, end, target, 1);

            expect(target.subarray(1, 1 + length)).toStrictEqual(expected.subarray(300 - length));
            expect([target[0], target[length + 1]]).toStrictEqual([0xaa, 0xaa]);
        }
    });

    it.each([63, 64, 65])(
        'should copy a run into a %d-byte view and leave the rest intact',
        size => {
            const text = '€'.repeat(16);
            takeStringScratch(text.length, 0);
            const end = encodeScratchUtf8(0, text);
            const bytes = new Uint8Array(128).fill(0xaa);
            const expected = bytes.slice();
            expected.set(new TextEncoder().encode(text), 10);

            copyScratchStrings(0, end, bytes.subarray(3, 3 + size), 7);
            expect(bytes).toStrictEqual(expected);
        }
    );

    it('should throw RangeError for a run that does not fit, without moving', () => {
        const sizer = new TableSizer(2);
        expect(sizer.addStringRun(5)).toBe(8);
        sizer.addUint8();
        const writer = sizer.writer();

        expect(() => writer.reserveStringRun(7)).toThrow(
            new RangeError("The fields need 15 bytes, more than the table's 14")
        );
        expect(writer.reserveStringRun(5)).toBe(8);
        writer.setUint8(1, 3);
        expect(writer.bytes()).toHaveLength(14);
    });

    it("should encode a string's UTF-8 alone as it does after its count", () => {
        for (const string of Object.values(SHORTFALL_STRINGS)) {
            takeStringScratch(2 * string.length, 4);
            const end = encodeScratchString(0, string, 4);
            const length = encodeScratchUtf8(end, string);

            const counted = new Uint8Array(end);
            copyScratchStrings(0, end, counted, 0);
            const alone = new Uint8Array(length);
            copyScratchStrings(end, end + length, alone, 0);

            expect(alone).toStrictEqual(counted.subarray(4));
            expect(new DataView(counted.buffer).getUint32(0, true)).toBe(length);
        }
    });
});

// A sizer that `withStringScratch()` gives a take of the scratch encodes each
// vector of strings into it as it's added, and its writer copies them, in the
// same order, as the code that tafla-gen generates has them do. It must write
// the bytes of a sizer that counts each vector.
describe('vectors of strings that a sizer encodes into the string scratch', () => {
    /** A table of a vector of strings for each of `vectors` */
    function vectorsTable(
        vectors: string[][],
        offsetType: OffsetType = 'uint32'
    ): TableDescription {
        return {
            layout: { sized: false, versioned: false, offsetType },
            fields: vectors.map(value => ({ type: 'string[]', value }))
        };
    }

    const VECTORS = [['a', 'b€'], [], ['', '😀'], ['\ud800c']];

    it('should preserve earlier strings when later vectors need more room', () => {
        const table = vectorsTable([
            ['a', 'b€'],
            ['😀'.repeat(50)],
            ['東'.repeat(1500)],
            ['x'.repeat(22_000)],
            ['last']
        ]);

        expect(writeTableWithStringScratch(table)).toStrictEqual(writeTable(table));
    });

    it.prop([inPlaceTables(), fc.nat({ max: 0x1_0000 })])(
        'should write the bytes of a sizer that counts each vector, or throw as it does',
        (table, position) => {
            expect(outcomeOf(() => writeTableWithStringScratch(table, position))).toStrictEqual(
                outcomeOf(() => writeTable(table))
            );
        }
    );

    it.prop([inPlaceTables()])('should write the same bytes into bytes given', table => {
        const room = (): Uint8Array => new Uint8Array(0x1_0000).fill(0xaa);

        expect(outcomeOf(() => writeTableWithStringScratch(table, 0, room()))).toStrictEqual(
            outcomeOf(() => writeTable(table, room()))
        );
    });

    it('should count every vector for a take of 0', () => {
        const table = vectorsTable(VECTORS);
        const sizer = TableSizer.withStringScratch(VECTORS.length, TableLayout.DEFAULT, 0, 0);
        for (const vector of VECTORS) {
            sizer.addStringVector(vector);
        }
        const writer = sizer.stringScratchWriter();
        for (const [index, vector] of VECTORS.entries()) {
            writer.setStringVector(index, vector);
        }

        expect(writer.bytes()).toStrictEqual(writeTable(table));
    });

    it('should write the vectors with each writer of the sizer, into new bytes and into bytes given', () => {
        const sizer = TableSizer.withStringScratch(
            VECTORS.length,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        for (const vector of VECTORS) {
            sizer.addStringVector(vector);
        }

        const writers = [
            sizer.stringScratchWriter(),
            sizer.writer(new Uint8Array(100).fill(0xaa)),
            sizer.writer(),
            sizer.stringScratchWriter()
        ];
        for (const writer of writers) {
            for (const [index, vector] of VECTORS.entries()) {
                writer.setStringVector(index, vector);
            }
        }

        const expected = writeTable(vectorsTable(VECTORS));
        for (const writer of writers) {
            expect(writer.bytes()).toStrictEqual(expected);
        }
    });

    it('should encode the vectors that the writer is given, from the first that is another array than the sizer was given', () => {
        const sized = [['a', 'b'], ['c'], ['d', 'e']];
        const written = [sized[0], ['x'], sized[2]];
        const sizer = TableSizer.withStringScratch(
            sized.length,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        for (const vector of sized) {
            sizer.addStringVector(vector);
        }
        sized[2][0] = 'f';
        const writer = sizer.stringScratchWriter();
        for (const [index, vector] of written.entries()) {
            writer.setStringVector(index, vector);
        }

        expect(writer.bytes()).toStrictEqual(writeTable(vectorsTable(written)));
    });

    it('should write a vector as the sizer encoded it when the writer is given the same array, changed since', () => {
        const vector = ['a', 'b'];
        const sizer = TableSizer.withStringScratch(
            1,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        sizer.addStringVector(vector);
        vector[1] = 'c';
        const writer = sizer.stringScratchWriter();
        writer.setStringVector(0, vector);

        expect(writer.bytes()).toStrictEqual(writeTable(vectorsTable([['a', 'b']])));
    });

    it('should have each writer of the sizer copy the vectors that it is given, whatever the other writes', () => {
        const [a, b] = [['a'], ['b']];
        const sizer = TableSizer.withStringScratch(
            2,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        sizer.addStringVector(a);
        sizer.addStringVector(b);
        const first = sizer.stringScratchWriter();
        const second = sizer.stringScratchWriter();

        first.setStringVector(0, a);
        second.setStringVector(0, b);
        first.setStringVector(1, b);
        second.setStringVector(1, a);

        expect(first.bytes()).toStrictEqual(writeTable(vectorsTable([['a'], ['b']])));
        expect(second.bytes()).toStrictEqual(writeTable(vectorsTable([['b'], ['a']])));
    });

    it('should have every writer of the sizer write an array changed since as the sizer encoded it', () => {
        const vector = ['a', 'b'];
        const sizer = TableSizer.withStringScratch(
            1,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        sizer.addStringVector(vector);
        vector[1] = 'c';

        const expected = writeTable(vectorsTable([['a', 'b']]));
        for (let i = 0; i < 3; i++) {
            const writer = sizer.stringScratchWriter();
            writer.setStringVector(0, vector);
            expect(writer.bytes()).toStrictEqual(expected);
        }
    });

    it('should count the vectors added once the scratch was taken since, rather than write over the vectors of whoever took it', () => {
        const outer = TableSizer.withStringScratch(
            2,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        outer.addStringVector(['a']);

        const innerVector = ['inner'];
        const inner = TableSizer.withStringScratch(
            1,
            TableLayout.DEFAULT,
            takeStringScratch(0, 0),
            0
        );
        inner.addStringVector(innerVector);
        const innerWriter = inner.stringScratchWriter();

        const outerVector = ['outer'];
        outer.addStringVector(outerVector);
        innerWriter.setStringVector(0, innerVector);
        const outerWriter = outer.stringScratchWriter();
        outerWriter.setStringVector(0, ['a']);
        outerWriter.setStringVector(1, outerVector);

        expect(innerWriter.bytes()).toStrictEqual(writeTable(vectorsTable([['inner']])));
        expect(outerWriter.bytes()).toStrictEqual(writeTable(vectorsTable([['a'], ['outer']])));
    });

    it.each([-1, -4, 0.5, 3.5, Number.NaN, Infinity, -Infinity, 2 ** 32 + 1])(
        'should count every vector from a position of %d, as for a take of 0',
        position => {
            for (const offsetType of OFFSET_TYPES) {
                const table = vectorsTable(VECTORS, offsetType);

                expect(writeTableWithStringScratch(table, position)).toStrictEqual(
                    writeTable(table)
                );
            }
        }
    );

    // A vector that doesn't fit has the sizer count it and every vector after
    // it, even from the last position whose complement is 0
    it.each([0x1_0000, 2 ** 31, 2 ** 32 - 1])(
        'should count every vector from a position of %d, past the room that the scratch keeps',
        position => {
            const vector = ['a'];
            const table = vectorsTable([vector, vector, []]);

            expect(outcomeOf(() => writeTableWithStringScratch(table, position))).toStrictEqual(
                outcomeOf(() => writeTable(table))
            );
        }
    );
});
