package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.Shape;
import io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.Variant;

import java.util.*;
import java.util.function.*;

import static io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.expectEqual;
import static io.github.snovader.tafla.benchmarks.codecs.BuilderShapes.expectString;

/**
 * The vectors of tables that later changes to {@link TableBuilder} must hold, which the builder
 * benchmarks time after {@link BuilderShapes}' own: vectors of many small and of many large
 * tables, and a vector too long for its table. Each vector is nested in a root of one field, and
 * written in the suite's two ways: from a builder of each table, nested with
 * {@link TableBuilder#setVector(List)}, and in place, with
 * {@link TableBuilder#setVector(int, int, ObjIntConsumer)}.
 *
 * <p>The shapes and their values are those of TypeScript's and Python's suites of nested builders.
 * As in {@link BuilderShapes}, each variant captures its shape's counts, arrays and strings rather
 * than reading constants, and the tables' numbers of fields and the scalars that every item holds
 * alike are literals.</p>
 */
final class TableShapes {
    /** The layout of the vector that's rejected, whose uint16 offsets limit a table to 65,535 bytes */
    private static final TableLayout UINT16_LAYOUT = TableLayout.builder().offsetType(OffsetType.UINT16).build();
    /** The byte of each uint8 array of the vector that's rejected */
    private static final short REJECTED_BYTE = 9;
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
    static final List<Shape> ALL = List.of(smallTables(5000), largeTables(1000), rejectedVector());

    private TableShapes() {}

    /** Throws an {@link IllegalStateException} unless the item at {@code item} holds item {@code index}'s values */
    @FunctionalInterface
    private interface ItemCheck {
        void check(TableReader reader, int item, int index);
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

    // The rejected vector: a root of uint16 offsets, of a vector of 2000 tables of 1000 bytes,
    // each of a uint8 array of 996 bytes of 9, which the builder rejects: the items make the
    // table far longer than uint16 offsets reach. Each variant checks that it's rejected, and
    // returns no bytes.

    private static Shape rejectedVector() {
        var count = REJECTED_ITEMS;
        var bytes = new short[REJECTED_BYTES];
        Arrays.fill(bytes, REJECTED_BYTE);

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
