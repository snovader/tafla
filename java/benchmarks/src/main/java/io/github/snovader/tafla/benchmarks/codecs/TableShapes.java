package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.Shape;
import io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.Variant;

import java.util.*;
import java.util.function.*;

import static io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.expectEqual;
import static io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.expectString;

/**
 * The shapes of tables that later changes to {@link TableBuilder} must hold, which the builder
 * benchmarks time after {@link BuilderShapes}' own: tables of arrays and strings at the sizes where
 * a builder could switch between copying and keeping a value, many short strings and scalars,
 * vectors of many small tables, and a vector too long for its table. Each table is nested in a
 * root, and written in the suite's two ways: from a builder of its own, nested with
 * {@link TableBuilder#setTable(TableBuilder)} or {@link TableBuilder#setVector(List)}, and in
 * place, with {@link TableBuilder#setTable(int, Consumer)} or
 * {@link TableBuilder#setVector(int, int, ObjIntConsumer)}.
 *
 * <p>The shapes and their values are those of every language's builder benchmarks. As in
 * {@link BuilderShapes}, each variant captures its shape's counts, arrays and strings rather than
 * reading constants, and the tables' numbers of fields and the scalars that every item holds alike
 * are literals.</p>
 */
final class TableShapes {
    /** The byte of each uint8 array of the tables of arrays */
    private static final short ARRAY_BYTE = 9;
    /** The elements of each array of the tables of arrays of 1000 elements */
    private static final int ARRAY_ELEMENTS = 1000;
    /** The string of each table of short strings: 8 bytes of ASCII */
    private static final String SHORT_STRING = "h".repeat(8);
    /** The rows of the padded document */
    private static final int DOCUMENT_ROWS = 1000;

    /** The layout of the vector that's rejected, whose uint16 offsets limit a table to 65,535 bytes */
    private static final TableLayout UINT16_LAYOUT = TableLayout.builder().offsetType(OffsetType.UINT16).build();
    /** The bytes of the uint8 array of each item of the vector that's rejected */
    private static final int REJECTED_BYTES = 996;
    /** The items of the vector that's rejected, which make it about 2 MB */
    private static final int REJECTED_ITEMS = 2000;

    /**
     * The length that the vector that's rejected makes its root: the offset of the root's one field,
     * the vector's count and the end of each item, and the items, each of an offset, its array's
     * count and the array
     */
    private static final int REJECTED_LENGTH = 2 + 2 + REJECTED_ITEMS * (2 + 2 + 2 + REJECTED_BYTES);

    /** The builder's error for the vector that's rejected, for the root's one field */
    private static final String REJECTED_MESSAGE =
        "Field 1 makes the table " + REJECTED_LENGTH + " bytes, too long for uint16 offsets";

    /** What a variant of a shape whose table is rejected returns, once it's checked */
    private static final byte[] REJECTED = new byte[0];

    /** Every shape, in the order of the benchmarks' rows */
    static final List<Shape> ALL = List.of(
        uint8Arrays(1000, 63),
        uint8Arrays(1000, 255),
        int16Arrays(100),
        float64Arrays(100),
        strings(2000, 63),
        strings(2000, 64),
        strings(2000, 255),
        strings(2000, 256),
        paddedDocument(),
        shortStrings(16),
        shortStrings(100),
        shortStrings(20_000),
        smallTables(5000),
        largeTables(1000),
        uint32s(20_000),
        rejectedVector()
    );

    private TableShapes() {}

    /** Throws an {@link IllegalStateException} unless the table at {@code table} holds the shape's values */
    @FunctionalInterface
    private interface TableCheck {
        void check(TableReader reader, int table);
    }

    /** Throws an {@link IllegalStateException} unless the item at {@code item} holds item {@code index}'s values */
    @FunctionalInterface
    private interface ItemCheck {
        void check(TableReader reader, int item, int index);
    }

    /**
     * {@return a shape of a root of one field, a table of {@code fields} fields}, which
     * {@code fromBuilders} sets on a builder of its own, nested with
     * {@link TableBuilder#setTable(TableBuilder)}, and {@code inPlace} sets in place, with
     * {@link TableBuilder#setTable(int, Consumer)}
     */
    private static Shape nested(
        String name,
        int fields,
        Consumer<TableBuilder> fromBuilders,
        Consumer<TableBuilder.Item> inPlace,
        TableCheck check
    ) {
        Consumer<byte[]> checkRoot = bytes -> {
            var reader = new TableReader(bytes);
            check.check(reader, reader.rootOffset(0));
        };

        return new Shape(
            new Variant(name + " from builders", () -> nestedFromBuilders(fields, fromBuilders), checkRoot),
            new Variant(name + " in place", () -> nestedInPlace(fields, inPlace), checkRoot)
        );
    }

    private static byte[] nestedFromBuilders(int fields, Consumer<TableBuilder> fill) {
        var table = new TableBuilder(fields);
        fill.accept(table);

        var root = new TableBuilder(1);
        root.setTable(table);

        return root.bytes();
    }

    private static byte[] nestedInPlace(int fields, Consumer<TableBuilder.Item> fill) {
        var root = new TableBuilder(1);
        root.setTable(fields, fill);

        return root.bytes();
    }

    /**
     * {@return a shape of a root of one field, a vector of {@code count} tables of {@code fields}
     * fields}, which {@code fromBuilders} sets on a builder of each, nested with
     * {@link TableBuilder#setVector(List)}, and {@code inPlace} sets in place, with
     * {@link TableBuilder#setVector(int, int, ObjIntConsumer)}
     */
    private static Shape vector(
        String name,
        int count,
        int fields,
        ObjIntConsumer<TableBuilder> fromBuilders,
        ObjIntConsumer<TableBuilder.Item> inPlace,
        ItemCheck check
    ) {
        Consumer<byte[]> checkItems = bytes -> {
            var reader = new TableReader(bytes);
            var items = reader.getVectorOffsets(reader.rootOffset(0));

            expectEqual(count, items.length, "the vector's items");
            for (int i = 0; i < items.length; i++) {
                check.check(reader, items[i], i);
            }
        };

        return new Shape(
            new Variant(name + " from builders", () -> vectorFromBuilders(count, fields, fromBuilders), checkItems),
            new Variant(name + " in place", () -> vectorInPlace(count, fields, inPlace), checkItems)
        );
    }

    private static byte[] vectorFromBuilders(int count, int fields, ObjIntConsumer<TableBuilder> fill) {
        var items = new ArrayList<TableBuilder>(count);
        for (int i = 0; i < count; i++) {
            var item = new TableBuilder(fields);
            fill.accept(item, i);
            items.add(item);
        }

        var root = new TableBuilder(1);
        root.setVector(items);

        return root.bytes();
    }

    private static byte[] vectorInPlace(int count, int fields, ObjIntConsumer<TableBuilder.Item> fill) {
        var root = new TableBuilder(1);
        root.setVector(count, fields, fill);

        return root.bytes();
    }

    // Tables of arrays

    /** A table of {@code count} uint8 arrays, each of {@code length} bytes of 9 */
    private static Shape uint8Arrays(int count, int length) {
        var bytes = new short[length];
        Arrays.fill(bytes, ARRAY_BYTE);

        return nested(
            "table of " + count + " uint8 arrays of " + length + " B",
            count,
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setUint8Array(bytes);
                }
            },
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setUint8Array(bytes);
                }
            },
            (reader, table) -> {
                for (int i = 0; i < count; i++) {
                    var array = reader.getUint8Array(reader.fieldOffset(table, i));
                    expectArray(Arrays.equals(bytes, array), "array " + i);
                }
            }
        );
    }

    /** A table of {@code count} int16 arrays of 1000 elements, each its index - 500 */
    private static Shape int16Arrays(int count) {
        var elements = new short[ARRAY_ELEMENTS];
        for (int j = 0; j < elements.length; j++) {
            elements[j] = (short) (j - 500);
        }

        return nested(
            "table of " + count + " int16 arrays of " + elements.length,
            count,
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setInt16Array(elements);
                }
            },
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setInt16Array(elements);
                }
            },
            (reader, table) -> {
                for (int i = 0; i < count; i++) {
                    var array = reader.getInt16Array(reader.fieldOffset(table, i));
                    expectArray(Arrays.equals(elements, array), "array " + i);
                }
            }
        );
    }

    /**
     * A table of {@code count} float64 arrays of 1000 elements, each its index + 0.5, after the
     * uint8 1, so that the first array is padded
     */
    private static Shape float64Arrays(int count) {
        var elements = new double[ARRAY_ELEMENTS];
        for (int j = 0; j < elements.length; j++) {
            elements[j] = j + 0.5;
        }

        return nested(
            "table of " + count + " float64 arrays of " + elements.length,
            1 + count,
            table -> {
                table.setUint8((short) 1);
                for (int i = 0; i < count; i++) {
                    table.setFloat64Array(elements);
                }
            },
            table -> {
                table.setUint8((short) 1);
                for (int i = 0; i < count; i++) {
                    table.setFloat64Array(elements);
                }
            },
            (reader, table) -> checkFloat64Arrays(reader, table, count, elements)
        );
    }

    private static void checkFloat64Arrays(TableReader reader, int table, int count, double[] elements) {
        expectEqual(1, reader.getUint8(reader.fieldOffset(table, 0)), "the uint8");

        for (int i = 1; i <= count; i++) {
            var field = reader.fieldOffset(table, i);
            // The elements, after the array's uint32 count, are aligned from the root's start
            expectEqual(0, (field + Integer.BYTES) % Double.BYTES, "the alignment of array " + i);
            expectArray(Arrays.equals(elements, reader.getFloat64Array(field)), "array " + i);
        }
    }

    // Tables of strings

    /** A table of {@code count} strings, each of {@code length} bytes of ASCII */
    private static Shape strings(int count, int length) {
        return stringTable(count, "s".repeat(length));
    }

    /** A table of {@code count} strings of 8 bytes */
    private static Shape shortStrings(int count) {
        return stringTable(count, SHORT_STRING);
    }

    private static Shape stringTable(int count, String string) {
        return nested(
            "table of " + count + " strings of " + string.length() + " B",
            count,
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setString(string);
                }
            },
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setString(string);
                }
            },
            (reader, table) -> {
                for (int i = 0; i < count; i++) {
                    expectString(reader, reader.fieldOffset(table, i), string);
                }
            }
        );
    }

    // The padded document: a root of a uint8 array of one byte, 1, and a document of a uint32,
    // its count of rows, an int32 column, each row's index, and a float64 column, each row's index
    // + 0.5. The float64 column makes the document need 8-byte alignment, which the array before
    // it doesn't leave, so it's padded.

    /** The values of the padded document */
    // The arrays are what the builder writes, and the record is never compared
    @SuppressWarnings("ArrayRecordComponent")
    private record Document(short[] prefix, int rows, int[] ints, double[] floats) {
        static Document create() {
            var ints = new int[DOCUMENT_ROWS];
            var floats = new double[DOCUMENT_ROWS];
            for (int row = 0; row < DOCUMENT_ROWS; row++) {
                ints[row] = row;
                floats[row] = row + 0.5;
            }

            return new Document(new short[] {1}, DOCUMENT_ROWS, ints, floats);
        }
    }

    private static Shape paddedDocument() {
        var document = Document.create();
        var name = "padded document of " + document.rows() + " rows";
        Consumer<byte[]> check = bytes -> checkPaddedDocument(bytes, document);

        return new Shape(
            new Variant(name + " from builders", () -> paddedDocumentFromBuilders(document), check),
            new Variant(name + " in place", () -> paddedDocumentInPlace(document), check)
        );
    }

    private static byte[] paddedDocumentFromBuilders(Document document) {
        var table = new TableBuilder(3);
        table.setUint32(document.rows());
        table.setInt32Array(document.ints());
        table.setFloat64Array(document.floats());

        var root = new TableBuilder(2);
        root.setUint8Array(document.prefix());
        root.setTable(table);

        return root.bytes();
    }

    private static byte[] paddedDocumentInPlace(Document document) {
        var root = new TableBuilder(2);
        root.setUint8Array(document.prefix());
        root.setTable(3, table -> {
            table.setUint32(document.rows());
            table.setInt32Array(document.ints());
            table.setFloat64Array(document.floats());
        });

        return root.bytes();
    }

    private static void checkPaddedDocument(byte[] bytes, Document document) {
        var reader = new TableReader(bytes);

        var prefix = reader.getUint8Array(reader.rootOffset(0));
        expectArray(Arrays.equals(document.prefix(), prefix), "the root's uint8 array");

        var table = reader.rootOffset(1);
        expectEqual(0, table % Double.BYTES, "the alignment of the document");
        expectEqual(document.rows(), reader.getUint32(reader.fieldOffset(table, 0)), "the document's rows");
        var ints = reader.getInt32Array(reader.fieldOffset(table, 1));
        expectArray(Arrays.equals(document.ints(), ints), "the int32 column");

        var column = reader.fieldOffset(table, 2);
        expectEqual(0, (column + Integer.BYTES) % Double.BYTES, "the alignment of the float64 column");
        expectArray(Arrays.equals(document.floats(), reader.getFloat64Array(column)), "the float64 column");
    }

    // Vectors of tables

    /** A root of a vector of {@code count} tables of 32 bytes, each of its index and a string of 16 bytes */
    private static Shape smallTables(int count) {
        var string = "r".repeat(16);

        return vector(
            "vector of " + count + " tables of 32 B",
            count,
            2,
            (item, i) -> {
                item.setUint32(i);
                item.setString(string);
            },
            (item, i) -> {
                item.setUint32(i);
                item.setString(string);
            },
            (reader, item, i) -> {
                expectEqual(i, reader.getUint32(reader.fieldOffset(item, 0)), "the uint32 of item " + i);
                expectString(reader, reader.fieldOffset(item, 1), string);
            }
        );
    }

    /**
     * A root of a vector of {@code count} tables of 512 bytes, each of its index and a float32
     * array of 124 elements, each its index + 0.25
     */
    private static Shape largeTables(int count) {
        var elements = new float[124];
        for (int j = 0; j < elements.length; j++) {
            elements[j] = j + 0.25f;
        }

        return vector(
            "vector of " + count + " tables of 512 B",
            count,
            2,
            (item, i) -> {
                item.setUint32(i);
                item.setFloat32Array(elements);
            },
            (item, i) -> {
                item.setUint32(i);
                item.setFloat32Array(elements);
            },
            (reader, item, i) -> {
                expectEqual(i, reader.getUint32(reader.fieldOffset(item, 0)), "the uint32 of item " + i);
                var array = reader.getFloat32Array(reader.fieldOffset(item, 1));
                expectArray(Arrays.equals(elements, array), "the float32 array of item " + i);
            }
        );
    }

    // A table of scalars

    /** A table of {@code count} uint32s, each its index */
    private static Shape uint32s(int count) {
        return nested(
            "table of " + count + " uint32s",
            count,
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setUint32(i);
                }
            },
            table -> {
                for (int i = 0; i < count; i++) {
                    table.setUint32(i);
                }
            },
            (reader, table) -> {
                for (int i = 0; i < count; i++) {
                    expectEqual(i, reader.getUint32(reader.fieldOffset(table, i)), "uint32 " + i);
                }
            }
        );
    }

    // The rejected vector: a root of uint16 offsets, of a vector of 2000 tables of 1000 bytes,
    // each of a uint8 array of 996 bytes of 9, which the builder rejects: the items make the
    // table far longer than uint16 offsets reach. Each variant checks that it's rejected, and
    // returns no bytes.

    private static Shape rejectedVector() {
        var count = REJECTED_ITEMS;
        var bytes = new short[REJECTED_BYTES];
        Arrays.fill(bytes, ARRAY_BYTE);

        var name = "rejected vector of " + count + " tables of 1000 B";
        Consumer<byte[]> check = written -> expectEqual(0, written.length, "the bytes of the rejected vector");

        return new Shape(
            new Variant(name + " from builders", () -> rejectedFromBuilders(count, bytes), check),
            new Variant(name + " in place", () -> rejectedInPlace(count, bytes), check)
        );
    }

    private static byte[] rejectedFromBuilders(int count, short[] bytes) {
        var items = new ArrayList<TableBuilder>(count);
        for (int i = 0; i < count; i++) {
            var item = new TableBuilder(1, UINT16_LAYOUT);
            item.setUint8Array(bytes);
            items.add(item);
        }

        var root = new TableBuilder(1, UINT16_LAYOUT);

        return rejected(() -> root.setVector(items));
    }

    private static byte[] rejectedInPlace(int count, short[] bytes) {
        var root = new TableBuilder(1, UINT16_LAYOUT);

        return rejected(() -> root.setVector(count, 1, (item, i) -> item.setUint8Array(bytes)));
    }

    /**
     * {@return {@link #REJECTED}} once {@code set} throws the builder's error for the rejected
     * vector's root, {@link #REJECTED_MESSAGE}
     *
     * @throws IllegalArgumentException if {@code set} throws another, such as an item's own
     * @throws IllegalStateException if {@code set} doesn't throw
     */
    private static byte[] rejected(Runnable set) {
        try {
            set.run();
        } catch (IllegalArgumentException e) {
            if (REJECTED_MESSAGE.equals(e.getMessage())) {
                return REJECTED;
            }

            throw e;
        }

        throw new IllegalStateException("The builder accepted a vector too long for uint16 offsets");
    }

    // Checks

    /** Throws unless the array read, which {@code equal} compares with the one written, is equal to it */
    private static void expectArray(boolean equal, String what) {
        if (!equal) {
            throw new IllegalStateException(what + " isn't the one written");
        }
    }
}
