package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.benchmarks.*;

import java.nio.ByteBuffer;
import java.util.*;
import java.util.function.*;

/**
 * Tables written with what {@link TableBuilder} offers beyond {@link BuilderShapes}' calls: a
 * builder reused with {@code reset()} whose table is viewed with {@code finish()}, a view of a new
 * builder's table rather than a copy, a buffer started with {@code withCapacity()}, and tables in
 * place with their alignment declared. Each shape's table must equal the one that it writes with
 * {@code BuilderShapes}' calls alone, which a builder of the same name in another version writes.
 */
public final class BufferBuilderShapes {
    private static final TableLayout DOCUMENT_LAYOUT = TableLayout.builder().sized(true).version(1).build();
    private static final long[] INT64_4 = {1, -2, 3, -4};
    private static final byte[] INT8_100 = new byte[100];
    private static final byte[] INT8_200 = new byte[200];
    private static final double[] FLOAT64_100 = new double[100];

    /**
     * A table that a builder writes with this version's calls, and that {@code expected} writes
     * with {@link BuilderShapes}' calls alone
     *
     * @param build writes the table, as the benchmark times it, as a {@code byte[]} or a
     *     {@link ByteBuffer}
     */
    public record Shape(Supplier<Object> build, Supplier<byte[]> expected) {}

    private BufferBuilderShapes() {}

    /** {@return a new shape of each name, in the order that the benchmark lists them} */
    public static SequencedMap<String, Shape> all() {
        var shapes = new LinkedHashMap<String, Shape>();
        var record = Workloads.RECORD;
        var records = TaflaCodec.create().record();
        shapes.put("record view", new Shape(() -> record(new TableBuilder(4)).finish(), () -> records.serialize(record)));
        var reusedRecord = new TableBuilder(4);
        shapes.put("reused record", new Shape(() -> {
            reusedRecord.reset(4);
            return record(reusedRecord).finish();
        }, () -> records.serialize(record)));

        var documents = TaflaCodec.create().document();
        for (var rows : Workloads.DOCUMENT_ROWS) {
            var input = Workloads.documentInput(rows);
            var reused = new TableBuilder(4, DOCUMENT_LAYOUT);
            shapes.put("document of " + rows + " rows view", new Shape(
                () -> document(new TableBuilder(4, DOCUMENT_LAYOUT), input).finish(),
                () -> documents.serialize(input)
            ));
            shapes.put("reused document of " + rows + " rows", new Shape(() -> {
                reused.reset(4, DOCUMENT_LAYOUT);
                return document(reused, input).finish();
            }, () -> documents.serialize(input)));
            shapes.put("document of " + rows + " rows with capacity", new Shape(
                () -> document(TableBuilder.withCapacity(4, DOCUMENT_LAYOUT, capacityOf(input)), input).bytes(),
                () -> documents.serialize(input)
            ));
            shapes.put("declared padded document of " + rows + " rows", new Shape(
                () -> declaredPaddedDocument(input),
                () -> BuilderShapes.paddedDocumentFromBuilder(input)
            ));
            shapes.put("document of " + rows + " rows from builders view", new Shape(
                () -> documentFromBuilders(input).finish(),
                () -> documents.serialize(input)
            ));
        }

        var list = Workloads.listInput(Workloads.LIST_ITEMS);
        var lists = TaflaCodec.create().list();
        var reusedList = new TableBuilder(1);
        shapes.put("reused vector of 100 tables", new Shape(() -> {
            reusedList.reset(1);
            return vector(reusedList, list.items()).finish();
        }, () -> lists.serialize(list)));

        shapes.put("reused 4 int8[100]", reusedArrays(
            4,
            builder -> builder.setInt8Array(INT8_100),
            sizer -> sizer.addInt8Array(INT8_100.length),
            (writer, i) -> writer.setInt8Array(i, INT8_100)
        ));
        shapes.put("reused 5 float64[100]", reusedArrays(
            5,
            builder -> builder.setFloat64Array(FLOAT64_100),
            sizer -> sizer.addFloat64Array(FLOAT64_100.length),
            (writer, i) -> writer.setFloat64Array(i, FLOAT64_100)
        ));

        var reusedParent = new TableBuilder(2);
        var reusedNested = new TableBuilder(1);
        shapes.put("reused nested builder", new Shape(() -> {
            reusedParent.reset(2);
            reusedNested.reset(1);
            reusedNested.setInt8Array(INT8_200);
            reusedParent.setUint8((short) 1);
            reusedParent.setTable(reusedNested);
            return reusedParent.finish();
        }, BufferBuilderShapes::nestedInPlace));
        var reusedInPlace = new TableBuilder(2);
        shapes.put("reused table in place", new Shape(() -> {
            reusedInPlace.reset(2);
            reusedInPlace.setUint8((short) 1);
            reusedInPlace.setTable(1, table -> table.setInt8Array(INT8_200));
            return reusedInPlace.finish();
        }, BufferBuilderShapes::nestedInPlace));

        for (var depth : List.of(10, 100, 1000)) {
            var name = depth == 1000 ? "declared padded chain in place" : "declared padded chain in place of " + depth;
            shapes.put(name, new Shape(() -> declaredPaddedChain(depth), () -> BuilderShapes.paddedBuilderChain(depth)));
        }

        return shapes;
    }

    /**
     * {@return a new shape by its name}
     *
     * @throws IllegalArgumentException if no shape has that name
     */
    public static Shape named(String name) {
        var shape = all().get(name);
        if (shape == null) {
            throw new IllegalArgumentException("No shape is named " + name);
        }

        return shape;
    }

    /**
     * {@return the bytes of a shape's table}, checked
     *
     * @throws IllegalStateException if they aren't the bytes that the shape writes otherwise
     */
    public static byte[] buildChecked(String name, Shape shape) {
        var bytes = bytesOf(shape.build().get());
        if (!Arrays.equals(bytes, shape.expected().get())) {
            throw new IllegalStateException("The builder wrote other bytes for " + name);
        }

        return bytes;
    }

    private static byte[] bytesOf(Object table) {
        if (table instanceof byte[] bytes) {
            return bytes;
        }

        var view = (ByteBuffer) table;
        var bytes = new byte[view.remaining()];
        view.duplicate().get(bytes);

        return bytes;
    }

    /** Sets the record's fields, as {@link TaflaCodec} sets them */
    private static TableBuilder record(TableBuilder builder) {
        var record = Workloads.RECORD;
        builder.setFloat64(record.x());
        builder.setFloat64(record.y());
        builder.setInt64(record.id());
        builder.setString(record.name());

        return builder;
    }

    /** Sets the document's fields, as {@link TaflaCodec} sets them */
    private static TableBuilder document(TableBuilder document, DocumentInput input) {
        document.setFloat64(input.x());
        document.setFloat64(input.y());
        document.setString(input.name());
        document.setTable(4, columns -> {
            columns.setInt64(input.base());
            columns.setUint32Array(input.keys());
            columns.setFloat32Array(input.a());
            columns.setFloat32Array(input.b());
        });

        return document;
    }

    /**
     * {@return the room that the document takes}, as a codec that knows its fields counts it:
     * its header and scalars, its name's UTF-8 and its columns, with room for their padding
     */
    private static int capacityOf(DocumentInput input) {
        var columns = input.keys().length + input.a().length + input.b().length;
        return 64 + 3 * input.name().length() + Float.BYTES * columns;
    }

    /** {@return the padded document}, with its columns' alignment declared */
    private static byte[] declaredPaddedDocument(DocumentInput input) {
        var document = new TableBuilder(4, DOCUMENT_LAYOUT);
        document.setFloat64(input.x());
        document.setFloat64(input.y());
        document.setString(BuilderShapes.PADDING_NAME);
        document.setTable(4, Integer.BYTES, columns -> {
            columns.setInt64(input.base());
            columns.setUint32Array(input.keys());
            columns.setFloat32Array(input.a());
            columns.setFloat32Array(input.b());
        });

        return document.bytes();
    }

    /** The document with its columns nested from a builder, as {@code BuilderShapes} writes it */
    private static TableBuilder documentFromBuilders(DocumentInput input) {
        var columns = new TableBuilder(4);
        columns.setInt64(input.base());
        columns.setUint32Array(input.keys());
        columns.setFloat32Array(input.a());
        columns.setFloat32Array(input.b());

        var document = new TableBuilder(4, DOCUMENT_LAYOUT);
        document.setFloat64(input.x());
        document.setFloat64(input.y());
        document.setString(input.name());
        document.setTable(columns);

        return document;
    }

    /** A table of a uint8 and a table of an int8 array of 200 bytes, written in place */
    private static byte[] nestedInPlace() {
        var builder = new TableBuilder(2);
        builder.setUint8((short) 1);
        builder.setTable(1, table -> table.setInt8Array(INT8_200));

        return builder.bytes();
    }

    /** Sets the vector of nested tables, as {@link TaflaCodec} sets it */
    private static TableBuilder vector(TableBuilder builder, List<ItemInput> items) {
        builder.setVector(items.size(), 2, (item, index) -> {
            var input = items.get(index);
            item.setFloat32(input.value());
            item.setTable(2, pair -> {
                pair.setFloat32(input.first());
                pair.setFloat32(input.second());
            });
        });

        return builder;
    }

    /** A table of {@code fields} arrays, each set by {@code set}, from a builder that's reused */
    private static Shape reusedArrays(
        int fields,
        Consumer<TableBuilder> set,
        Consumer<TableSizer> add,
        ObjIntConsumer<TableWriter> write
    ) {
        var builder = new TableBuilder(fields);
        Supplier<Object> build = () -> {
            builder.reset(fields);
            for (int i = 0; i < fields; i++) {
                set.accept(builder);
            }

            return builder.finish();
        };
        Supplier<byte[]> expected = () -> {
            var sizer = new TableSizer(fields);
            for (int i = 0; i < fields; i++) {
                add.accept(sizer);
            }

            var writer = sizer.writer();
            for (int i = 0; i < fields; i++) {
                write.accept(writer, i);
            }

            return writer.bytes();
        };

        return new Shape(build, expected);
    }

    /** The padded chain in place of {@link BuilderShapes}, with each table's alignment declared */
    private static byte[] declaredPaddedChain(int depth) {
        var builder = new TableBuilder(1);
        builder.setTable(2, Long.BYTES, table -> declaredPaddedChain(table, depth));

        return builder.bytes();
    }

    private static void declaredPaddedChain(TableBuilder.Item table, int depth) {
        table.setInt8((byte) depth);
        if (depth == 0) {
            table.setInt64Array(INT64_4);
        } else {
            table.setTable(2, Long.BYTES, nested -> declaredPaddedChain(nested, depth - 1));
        }
    }
}
