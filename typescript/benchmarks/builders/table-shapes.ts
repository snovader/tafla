/**
 * The shapes of tables that later changes to `TableBuilder` must hold, as
 * the suite of nested builders writes them: tables of arrays and strings at
 * the sizes where a builder could switch between copying and keeping a
 * value, many short strings and scalars, vectors of many small tables, and a
 * vector too long for its table. Each table is nested in a root, and written
 * in the suite's two ways: from a `TableBuilder` of its own, nested with
 * `setTable()` or `setVector()`, and in place, with `setTableInPlace()` or
 * `setVectorInPlace()`. Every language's suite writes the same shapes with
 * the same values, except the last three, which are TypeScript's own.
 */
import {
    TableBuilder,
    TableLayout,
    type TableItem,
    type TableReader
} from 'tafla';
import { assertArray, assertRead, thousands, type Shape } from './shapes.ts';

/** The byte of each uint8 array of the tables of arrays */
const ARRAY_BYTE = 9;
/** The elements of each array of the tables of arrays of 1,000 elements */
const ARRAY_ELEMENTS = 1000;
/** The character of each string of the tables of strings */
const STRING_CHARACTER = 's';
/** The string of each table of short strings: 8 bytes of ASCII */
const SHORT_STRING = 'h'.repeat(8);
/** The rows of the padded document */
const DOCUMENT_ROWS = 1000;

/**
 * The layout of the vector that's rejected, whose uint16 offsets limit a
 * table to 65,535 bytes
 */
const UINT16_LAYOUT = TableLayout.create({ offsetType: 'uint16' });
/** The bytes of the uint8 array of each item of the vector that's rejected */
const REJECTED_BYTES = new Uint8Array(996).fill(ARRAY_BYTE);
/** The items of the vector that's rejected, which make it about 2 MB */
const REJECTED_ITEMS = 2000;
/**
 * The length that the vector that's rejected makes its root: the offset of
 * the root's one field, the vector's count and the end of each item, and the
 * items, each of an offset, its array's count and the array
 */
const REJECTED_LENGTH =
    2 + 2 + REJECTED_ITEMS * (2 + 2 + 2 + REJECTED_BYTES.length);
/** The builder's error for the vector that's rejected, for the root's field */
const REJECTED_MESSAGE = `Field 1 makes the table ${REJECTED_LENGTH} bytes, too long for uint16 offsets`;

/** What a way of a shape whose table is rejected returns, once it's checked */
const REJECTED = new Uint8Array(0);

/** The string of each record, of 16 bytes of ASCII */
const RECORD_STRING = 'r'.repeat(16);
/** The fields of a record */
const RECORD_FIELDS = 6;
/** The records of the vector of records that builders fill interleaved */
const INTERLEAVED_RECORDS = 8;

/** The int32 fields of the table of int32s held as doubles */
const HELD_INT32S = 100;

/**
 * The values of the table of int32s, each an integer, in an array that V8
 * holds as doubles: filled with 0.5 first, it keeps its elements as doubles
 * once they're integers, so that an optimized setter reads each as a double
 * rather than as a small integer
 */
const INT32S_AS_DOUBLES = heldAsDoubles(HELD_INT32S);

/**
 * The shapes, each with the length of its table, which every language's
 * suite checks
 */
export const TABLE_SHAPES: readonly Shape[] = [
    uint8ArraysShape(1000, 63, 71_004),
    uint8ArraysShape(1000, 255, 263_004),
    int16ArraysShape(100, 200_804),
    float64ArraysShape(100, 801_216),
    stringsShape(2000, 63, 142_004),
    stringsShape(2000, 64, 144_004),
    stringsShape(2000, 255, 526_004),
    stringsShape(2000, 256, 528_004),
    paddedDocumentShape(12_040),
    shortStringsShape(16, 260),
    shortStringsShape(100, 1604),
    shortStringsShape(20_000, 320_004),
    smallTablesShape(5000, 180_008),
    largeTablesShape(1000, 516_008),
    uint32sShape(20_000, 160_004),
    rejectedVectorShape(),
    interleavedShape(544),
    abandonedShape(67),
    int32sAsDoublesShape(804)
];

/** What a shape whose table is nested in a root of one field is made of */
interface NestedTable {
    readonly name: string;
    readonly size: number;
    /** The fields of the nested table */
    readonly fields: number;
    /** Sets the nested table's fields */
    readonly fill: (table: TableItem) => void;
    /** Throws unless the nested table at `table` holds the shape's values */
    readonly check: (reader: TableReader, table: number) => void;
    /** Runs before each way writes the table, apart from it */
    readonly before?: () => void;
}

/**
 * A shape of a root of one field, a table that `fill` sets: from its own
 * builder, nested with `setTable()`, or in place, with `setTableInPlace()`
 */
function nestedShape({
    name,
    size,
    fields,
    fill,
    check,
    before = () => {}
}: NestedTable): Shape {
    return {
        name,
        long: false,
        size,
        builders: () => {
            before();

            const table = new TableBuilder(fields);
            fill(table);

            const root = new TableBuilder(1);
            root.setTable(table);

            return root.bytes();
        },
        inPlace: () => {
            before();

            const root = new TableBuilder(1);
            root.setTableInPlace(fields, fill);

            return root.bytes();
        },
        check: reader => {
            check(reader, reader.rootOffset(0));
        }
    };
}

/** A table of `count` uint8 arrays, each of `length` bytes of 9 */
function uint8ArraysShape(count: number, length: number, size: number): Shape {
    const bytes = new Uint8Array(length).fill(ARRAY_BYTE);

    return nestedShape({
        name: `table of ${thousands(count)} uint8 arrays of ${length} B`,
        size,
        fields: count,
        fill: table => {
            for (let i = 0; i < count; i++) {
                table.setUint8Array(bytes);
            }
        },
        check: (reader, table) => {
            for (let i = 0; i < count; i++) {
                const field = reader.fieldOffset(table, i);
                assertArray(reader.getUint8Array(field), bytes, `array ${i}`);
            }
        }
    });
}

/** A table of `count` int16 arrays of 1,000 elements, each its index - 500 */
function int16ArraysShape(count: number, size: number): Shape {
    const elements = Int16Array.from(
        { length: ARRAY_ELEMENTS },
        (_, j) => j - 500
    );

    return nestedShape({
        name: `table of ${thousands(count)} int16 arrays of ${thousands(ARRAY_ELEMENTS)}`,
        size,
        fields: count,
        fill: table => {
            for (let i = 0; i < count; i++) {
                table.setInt16Array(elements);
            }
        },
        check: (reader, table) => {
            for (let i = 0; i < count; i++) {
                const field = reader.fieldOffset(table, i);
                assertArray(
                    reader.getInt16Array(field),
                    elements,
                    `array ${i}`
                );
            }
        }
    });
}

/**
 * A table of `count` float64 arrays of 1,000 elements, each its index + 0.5,
 * after a uint8, 1, so that the first array is padded
 */
function float64ArraysShape(count: number, size: number): Shape {
    const elements = Float64Array.from(
        { length: ARRAY_ELEMENTS },
        (_, j) => j + 0.5
    );

    return nestedShape({
        name: `table of ${thousands(count)} float64 arrays of ${thousands(ARRAY_ELEMENTS)}`,
        size,
        fields: 1 + count,
        fill: table => {
            table.setUint8(1);
            for (let i = 0; i < count; i++) {
                table.setFloat64Array(elements);
            }
        },
        check: (reader, table) => {
            assertRead(
                reader.getUint8(reader.fieldOffset(table, 0)),
                1,
                'uint8'
            );

            for (let i = 1; i <= count; i++) {
                const field = reader.fieldOffset(table, i);
                assertRead((field + 4) % 8, 0, `alignment of array ${i}`);
                assertArray(
                    reader.getFloat64Array(field),
                    elements,
                    `array ${i}`
                );
            }
        }
    });
}

/** A table of `count` strings, each of `length` bytes of ASCII */
function stringsShape(count: number, length: number, size: number): Shape {
    return stringTableShape(
        `table of ${thousands(count)} strings of ${length} B`,
        count,
        STRING_CHARACTER.repeat(length),
        size
    );
}

/** A table of `count` strings of 8 bytes */
function shortStringsShape(count: number, size: number): Shape {
    return stringTableShape(
        `table of ${thousands(count)} strings of 8 B`,
        count,
        SHORT_STRING,
        size
    );
}

function stringTableShape(
    name: string,
    count: number,
    string: string,
    size: number
): Shape {
    return nestedShape({
        name,
        size,
        fields: count,
        fill: table => {
            for (let i = 0; i < count; i++) {
                table.setString(string);
            }
        },
        check: (reader, table) => {
            for (let i = 0; i < count; i++) {
                const field = reader.fieldOffset(table, i);
                assertRead(reader.getString(field), string, `string ${i}`);
            }
        }
    });
}

/**
 * A root of a uint8 array of one byte, 1, and a document: a uint32, its
 * count of rows, and an int32 column, each row's index, and a float64
 * column, each row's index + 0.5. The float64 column makes the document need
 * 8-byte alignment, which the array before it doesn't leave, so it's padded.
 */
function paddedDocumentShape(size: number): Shape {
    const ints = Int32Array.from({ length: DOCUMENT_ROWS }, (_, row) => row);
    const floats = Float64Array.from(
        { length: DOCUMENT_ROWS },
        (_, row) => row + 0.5
    );
    const prefix = new Uint8Array([1]);

    const fillDocument = (document: TableItem): void => {
        document.setUint32(DOCUMENT_ROWS);
        document.setInt32Array(ints);
        document.setFloat64Array(floats);
    };

    return {
        name: `padded document of ${thousands(DOCUMENT_ROWS)} rows`,
        long: false,
        size,
        builders: () => {
            const document = new TableBuilder(3);
            fillDocument(document);

            const root = new TableBuilder(2);
            root.setUint8Array(prefix);
            root.setTable(document);

            return root.bytes();
        },
        inPlace: () => {
            const root = new TableBuilder(2);
            root.setUint8Array(prefix);
            root.setTableInPlace(3, fillDocument);

            return root.bytes();
        },
        check: reader => {
            assertArray(
                reader.getUint8Array(reader.rootOffset(0)),
                prefix,
                'prefix'
            );

            const document = reader.rootOffset(1);
            assertRead(document % 8, 0, 'alignment of the document');
            assertRead(
                reader.getUint32(reader.fieldOffset(document, 0)),
                DOCUMENT_ROWS,
                'rows'
            );
            assertArray(
                reader.getInt32Array(reader.fieldOffset(document, 1)),
                ints,
                'int32 column'
            );

            const column = reader.fieldOffset(document, 2);
            assertRead((column + 4) % 8, 0, 'alignment of the float64 column');
            assertArray(
                reader.getFloat64Array(column),
                floats,
                'float64 column'
            );
        }
    };
}

/**
 * A root of a vector of `count` tables of 32 bytes, each of a uint32, its
 * index, and a string of 16 bytes
 */
function smallTablesShape(count: number, size: number): Shape {
    const string = RECORD_STRING;

    return vectorShape({
        name: `vector of ${thousands(count)} tables of 32 B`,
        size,
        count,
        fields: 2,
        fill: (item, index) => {
            item.setUint32(index);
            item.setString(string);
        },
        check: (reader, item, index) => {
            assertRead(
                reader.getUint32(reader.fieldOffset(item, 0)),
                index,
                `uint32 of item ${index}`
            );
            assertRead(
                reader.getString(reader.fieldOffset(item, 1)),
                string,
                `string of item ${index}`
            );
        }
    });
}

/**
 * A root of a vector of `count` tables of 512 bytes, each of a uint32, its
 * index, and a float32 array of 124 elements, each its index + 0.25
 */
function largeTablesShape(count: number, size: number): Shape {
    const elements = Float32Array.from({ length: 124 }, (_, j) => j + 0.25);

    return vectorShape({
        name: `vector of ${thousands(count)} tables of 512 B`,
        size,
        count,
        fields: 2,
        fill: (item, index) => {
            item.setUint32(index);
            item.setFloat32Array(elements);
        },
        check: (reader, item, index) => {
            assertRead(
                reader.getUint32(reader.fieldOffset(item, 0)),
                index,
                `uint32 of item ${index}`
            );
            assertArray(
                reader.getFloat32Array(reader.fieldOffset(item, 1)),
                elements,
                `float32 array of item ${index}`
            );
        }
    });
}

/** What a shape of a root of a vector of tables is made of */
interface VectorOfTables {
    readonly name: string;
    readonly size: number;
    readonly count: number;
    /** The fields of each item */
    readonly fields: number;
    /** Sets the fields of item `index` */
    readonly fill: (item: TableItem, index: number) => void;
    /** Throws unless the item at `item` holds item `index`'s values */
    readonly check: (reader: TableReader, item: number, index: number) => void;
}

/**
 * A shape of a root of one field, a vector of tables that `fill` sets: from
 * a builder for each, nested with `setVector()`, or in place, with
 * `setVectorInPlace()`
 */
function vectorShape({
    name,
    size,
    count,
    fields,
    fill,
    check
}: VectorOfTables): Shape {
    return {
        name,
        long: false,
        size,
        builders: () => {
            const items: TableBuilder[] = [];
            for (let i = 0; i < count; i++) {
                const item = new TableBuilder(fields);
                fill(item, i);
                items.push(item);
            }

            const root = new TableBuilder(1);
            root.setVector(items);

            return root.bytes();
        },
        inPlace: () => {
            const root = new TableBuilder(1);
            root.setVectorInPlace(count, fields, fill);

            return root.bytes();
        },
        check: reader => {
            const items = reader.getVectorOffsets(reader.rootOffset(0));
            assertRead(items.length, count, 'items');

            items.forEach((item, index) => {
                check(reader, item, index);
            });
        }
    };
}

/** A table of `count` uint32s, each its index */
function uint32sShape(count: number, size: number): Shape {
    return nestedShape({
        name: `table of ${thousands(count)} uint32s`,
        size,
        fields: count,
        fill: table => {
            for (let i = 0; i < count; i++) {
                table.setUint32(i);
            }
        },
        check: (reader, table) => {
            for (let i = 0; i < count; i++) {
                const field = reader.fieldOffset(table, i);
                assertRead(reader.getUint32(field), i, `uint32 ${i}`);
            }
        }
    });
}

/**
 * A root of uint16 offsets, of a vector of 2,000 tables of 1,000 bytes,
 * each of a uint8 array of 996 bytes of 9, which the builder rejects: the
 * items make the table far longer than uint16 offsets reach. Each way
 * checks that it's rejected, and returns an empty array.
 */
function rejectedVectorShape(): Shape {
    const fillItem = (item: TableItem): void => {
        item.setUint8Array(REJECTED_BYTES);
    };

    return {
        name: `rejected vector of ${thousands(REJECTED_ITEMS)} tables of 1,000 B`,
        long: false,
        size: 0,
        rejected: true,
        builders: () => {
            const items: TableBuilder[] = [];
            for (let i = 0; i < REJECTED_ITEMS; i++) {
                const item = new TableBuilder(1, UINT16_LAYOUT);
                fillItem(item);
                items.push(item);
            }

            const root = new TableBuilder(1, UINT16_LAYOUT);

            return rejected(() => {
                root.setVector(items);
            });
        },
        inPlace: () => {
            const root = new TableBuilder(1, UINT16_LAYOUT);

            return rejected(() => {
                root.setVectorInPlace(REJECTED_ITEMS, 1, fillItem);
            });
        },
        check: () => {}
    };
}

/**
 * Returns {@link REJECTED} once `set` throws the builder's error for the
 * rejected vector's root, {@link REJECTED_MESSAGE}, and throws otherwise, as
 * for an item's own error
 */
function rejected(set: () => void): Uint8Array {
    try {
        set();
    } catch (error) {
        if (error instanceof RangeError && error.message === REJECTED_MESSAGE) {
            return REJECTED;
        }

        throw error;
    }

    throw new Error('The builder wrote a vector too long for uint16 offsets');
}

/**
 * A root of a vector of 8 records. Builders set each field of every record
 * before the next field, with all 8 builders alive at once, where the items
 * in place are recorded one after another.
 */
function interleavedShape(size: number): Shape {
    return {
        name: `vector of ${INTERLEAVED_RECORDS} records, interleaved`,
        long: false,
        size,
        builders: () => {
            const records: TableBuilder[] = [];
            for (let i = 0; i < INTERLEAVED_RECORDS; i++) {
                records.push(new TableBuilder(RECORD_FIELDS));
            }

            for (let field = 0; field < RECORD_FIELDS; field++) {
                for (let i = 0; i < INTERLEAVED_RECORDS; i++) {
                    setRecordField(records[i], field, i);
                }
            }

            const root = new TableBuilder(1);
            root.setVector(records);

            return root.bytes();
        },
        inPlace: () => {
            const root = new TableBuilder(1);
            root.setVectorInPlace(
                INTERLEAVED_RECORDS,
                RECORD_FIELDS,
                fillRecord
            );

            return root.bytes();
        },
        check: reader => {
            const records = reader.getVectorOffsets(reader.rootOffset(0));
            assertRead(records.length, INTERLEAVED_RECORDS, 'records');

            records.forEach((record, index) => {
                checkRecord(reader, record, index);
            });
        }
    };
}

/**
 * A root of a record, written after a builder of a record that's abandoned
 * with half its fields set
 */
function abandonedShape(size: number): Shape {
    return nestedShape({
        name: 'record after an abandoned builder',
        size,
        fields: RECORD_FIELDS,
        fill: record => {
            fillRecord(record, 0);
        },
        check: (reader, record) => {
            checkRecord(reader, record, 0);
        },
        before: abandonRecord
    });
}

function abandonRecord(): void {
    const abandoned = new TableBuilder(RECORD_FIELDS);
    for (let field = 0; field < RECORD_FIELDS / 2; field++) {
        setRecordField(abandoned, field, 0);
    }
}

function fillRecord(record: TableItem, index: number): void {
    for (let field = 0; field < RECORD_FIELDS; field++) {
        setRecordField(record, field, index);
    }
}

/**
 * Sets field `field` of record `index`: a uint8, the index, a uint16, 1,000,
 * a uint32, 100,000, an int32, -1 - the index, a float64, the index + 0.25,
 * and a string of 16 bytes
 */
function setRecordField(record: TableItem, field: number, index: number): void {
    switch (field) {
        case 0:
            record.setUint8(index);
            break;
        case 1:
            record.setUint16(1000);
            break;
        case 2:
            record.setUint32(100_000);
            break;
        case 3:
            record.setInt32(-1 - index);
            break;
        case 4:
            record.setFloat64(index + 0.25);
            break;
        default:
            record.setString(RECORD_STRING);
    }
}

function checkRecord(reader: TableReader, record: number, index: number): void {
    const field = (i: number): number => reader.fieldOffset(record, i);
    const what = `of record ${index}`;

    assertRead(reader.getUint8(field(0)), index, `uint8 ${what}`);
    assertRead(reader.getUint16(field(1)), 1000, `uint16 ${what}`);
    assertRead(reader.getUint32(field(2)), 100_000, `uint32 ${what}`);
    assertRead(reader.getInt32(field(3)), -1 - index, `int32 ${what}`);
    assertRead(reader.getFloat64(field(4)), index + 0.25, `float64 ${what}`);
    assertRead(reader.getString(field(5)), RECORD_STRING, `string ${what}`);
}

/** A table of 100 int32s, each its index × 1,000 - 50,000, held as doubles */
function int32sAsDoublesShape(size: number): Shape {
    return nestedShape({
        name: `table of ${HELD_INT32S} int32s held as doubles`,
        size,
        fields: HELD_INT32S,
        fill: table => {
            for (let i = 0; i < HELD_INT32S; i++) {
                table.setInt32(INT32S_AS_DOUBLES[i]);
            }
        },
        check: (reader, table) => {
            for (let i = 0; i < HELD_INT32S; i++) {
                const field = reader.fieldOffset(table, i);
                assertRead(
                    reader.getInt32(field),
                    i * 1000 - 50_000,
                    `int32 ${i}`
                );
            }
        }
    });
}

function heldAsDoubles(count: number): number[] {
    const values = new Array<number>(count).fill(0.5);
    for (let i = 0; i < count; i++) {
        values[i] = i * 1000 - 50_000;
    }

    return values;
}
