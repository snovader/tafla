package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.benchmarks.*;

import java.lang.invoke.*;
import java.nio.ByteOrder;
import java.util.*;

/**
 * tafla's tables, written by {@link TableBuilder}s that record their nested tables in place. The
 * runtime writes tables, and leaves records at fixed offsets to the standard library, as its
 * package documentation says. The fixed-size record is written through little-endian
 * {@link VarHandle}s and read with {@link TableReader}'s getters at fixed positions. An array of
 * structs is written through them too, into bytes that {@link TableBuilder#setStructArray} takes,
 * and read from {@link TableReader#getStructArray}'s view, as tafla-gen's code reads it. tafla-gen's
 * code writes each struct straight into the table, with {@link TableWriter#setStructs}.
 */
public final class TaflaCodec {
    private static final int DOCUMENT_VERSION = 1;
    private static final TableLayout DOCUMENT_LAYOUT = TableLayout.builder()
        .sized(true)
        .version(DOCUMENT_VERSION)
        .build();

    /** The fixed-size record: a uint32 and two float32s */
    private static final int SAMPLE_SIZE = Integer.BYTES + 2 * Float.BYTES;

    /** An item as a struct: its three float32s, aligned to 4 in an array */
    private static final int ITEM_SIZE = 3 * Float.BYTES;
    private static final int ITEM_ALIGNMENT = Float.BYTES;

    // Views of byte arrays as arrays of wider values, which write at any index, little-endian
    private static final VarHandle INT32 =
        MethodHandles.byteArrayViewVarHandle(int[].class, ByteOrder.LITTLE_ENDIAN);
    private static final VarHandle FLOAT32 =
        MethodHandles.byteArrayViewVarHandle(float[].class, ByteOrder.LITTLE_ENDIAN);

    /** The strategy of the codec's own writes, which nest every table in place */
    public static final String IN_PLACE = "in place";

    /** The strategy of writes that nest every table from a builder of its own */
    public static final String SEPARATE_BUILDERS = "separate builders";

    private TaflaCodec() {}

    public static Codec create() {
        return new Codec(
            "tafla",
            new Records(),
            new Documents(),
            new Lists(),
            new Structs(),
            new Samples(),
            new StringTables()
        );
    }

    /**
     * {@return new writes of the document by strategy, {@link #IN_PLACE} first, which the nested
     * writes compare the others with} Each strategy writes the same bytes, and reads them with the
     * codec's reader.
     */
    public static SequencedMap<String, DocumentWorkload> nestedDocumentWrites() {
        var writes = new LinkedHashMap<String, DocumentWorkload>();
        writes.put(IN_PLACE, new Documents());
        writes.put(SEPARATE_BUILDERS, new DocumentsFromBuilders());

        return writes;
    }

    /**
     * {@return new writes of the vector of nested tables by strategy, {@link #IN_PLACE} first, as
     * {@link #nestedDocumentWrites()} returns the document's}
     */
    public static SequencedMap<String, Workload<ListInput>> nestedListWrites() {
        var writes = new LinkedHashMap<String, Workload<ListInput>>();
        writes.put(IN_PLACE, new Lists());
        writes.put(SEPARATE_BUILDERS, new ListsFromBuilders());

        return writes;
    }

    private static final class Records implements Workload<RecordInput> {
        @Override
        public byte[] serialize(RecordInput input) {
            var builder = new TableBuilder(4);
            builder.setFloat64(input.x());
            builder.setFloat64(input.y());
            builder.setInt64(input.id());
            builder.setString(input.name());

            return builder.bytes();
        }

        @Override
        public RecordInput deserialize(byte[] bytes) {
            var reader = new TableReader(bytes);

            return new RecordInput(
                reader.getFloat64(reader.rootOffset(0)),
                reader.getFloat64(reader.rootOffset(1)),
                reader.getInt64(reader.rootOffset(2)),
                reader.getString(reader.rootOffset(3))
            );
        }
    }

    private static class Documents implements DocumentWorkload {
        @Override
        public byte[] serialize(DocumentInput input) {
            var document = new TableBuilder(4, DOCUMENT_LAYOUT);
            document.setFloat64(input.x());
            document.setFloat64(input.y());
            document.setString(input.name());
            document.setTable(4, columns -> {
                columns.setInt64(input.base());
                columns.setUint32Array(input.keys());
                columns.setFloat32Array(input.a());
                columns.setFloat32Array(input.b());
            });

            return document.bytes();
        }

        @Override
        public DocumentInput deserialize(byte[] bytes) {
            var reader = openDocument(bytes);
            var columns = reader.rootOffset(3);

            return new DocumentInput(
                reader.getFloat64(reader.rootOffset(0)),
                reader.getFloat64(reader.rootOffset(1)),
                reader.getString(reader.rootOffset(2)),
                reader.getInt64(reader.fieldOffset(columns, 0)),
                reader.getUint32Array(reader.fieldOffset(columns, 1)),
                reader.getFloat32Array(reader.fieldOffset(columns, 2)),
                reader.getFloat32Array(reader.fieldOffset(columns, 3))
            );
        }

        @Override
        public double sumA(byte[] bytes) {
            var reader = openDocument(bytes);
            var a = reader.fieldOffset(reader.rootOffset(3), 2);

            // The elements follow their count, which is of the layout's offset type, uint32. The
            // loop advances the position up to an int end, as TableReader's array loops do, which
            // makes it a counted loop that C2 unrolls with the elements' offsets folded into its
            // loads. A long count made summing 100 elements 2.8 times slower, and an index times the
            // element size 1.11 times, since C2 then added each unrolled offset on its own.
            var elements = a + Integer.BYTES;
            var end = Math.toIntExact(elements + reader.getUint32(a) * Float.BYTES);

            double sum = 0;
            for (int position = elements; position < end; position += Float.BYTES) {
                sum += reader.getFloat32(position);
            }

            return sum;
        }

        /** @throws IllegalStateException if the document is in another version */
        private static TableReader openDocument(byte[] bytes) {
            var reader = new TableReader(bytes, DOCUMENT_LAYOUT);
            if (reader.version() != DOCUMENT_VERSION) {
                throw new IllegalStateException("Unsupported document version " + reader.version());
            }

            return reader;
        }
    }

    private static class Lists implements Workload<ListInput> {
        @Override
        public byte[] serialize(ListInput input) {
            var items = input.items();

            var builder = new TableBuilder(1);
            builder.setVector(items.size(), 2, (item, index) -> setItem(item, items.get(index)));

            return builder.bytes();
        }

        @Override
        public ListInput deserialize(byte[] bytes) {
            var reader = new TableReader(bytes);
            var offsets = reader.getVectorOffsets(reader.rootOffset(0));

            var items = new ItemInput[offsets.length];
            for (int i = 0; i < offsets.length; i++) {
                var item = offsets[i];
                var pair = reader.fieldOffset(item, 1);

                items[i] = new ItemInput(
                    reader.getFloat32(reader.fieldOffset(item, 0)),
                    reader.getFloat32(reader.fieldOffset(pair, 0)),
                    reader.getFloat32(reader.fieldOffset(pair, 1))
                );
            }

            return new ListInput(Arrays.asList(items));
        }

        private static void setItem(TableBuilder.Item item, ItemInput input) {
            item.setFloat32(input.value());
            item.setTable(2, pair -> {
                pair.setFloat32(input.first());
                pair.setFloat32(input.second());
            });
        }
    }

    /**
     * The document written with a builder of its own for the nested table of columns, which
     * {@link TableBuilder#setTable(TableBuilder)} nests, and read as {@link Documents} reads it
     */
    private static final class DocumentsFromBuilders extends Documents {
        @Override
        public byte[] serialize(DocumentInput input) {
            var document = new TableBuilder(4, DOCUMENT_LAYOUT);
            document.setFloat64(input.x());
            document.setFloat64(input.y());
            document.setString(input.name());

            var columns = new TableBuilder(4);
            columns.setInt64(input.base());
            columns.setUint32Array(input.keys());
            columns.setFloat32Array(input.a());
            columns.setFloat32Array(input.b());
            document.setTable(columns);

            return document.bytes();
        }
    }

    /**
     * The vector of nested tables written with a builder of its own for each item and for each
     * item's pair, which {@link TableBuilder#setVector(List)} and
     * {@link TableBuilder#setTable(TableBuilder)} nest, and read as {@link Lists} reads it
     */
    private static final class ListsFromBuilders extends Lists {
        @Override
        public byte[] serialize(ListInput input) {
            var items = input.items();

            var tables = new ArrayList<TableBuilder>(items.size());
            for (var item : items) {
                tables.add(itemBuilder(item));
            }

            var builder = new TableBuilder(1);
            builder.setVector(tables);

            return builder.bytes();
        }

        private static TableBuilder itemBuilder(ItemInput input) {
            var pair = new TableBuilder(2);
            pair.setFloat32(input.first());
            pair.setFloat32(input.second());

            var item = new TableBuilder(2);
            item.setFloat32(input.value());
            item.setTable(pair);

            return item;
        }
    }

    private static final class Structs implements Workload<ListInput> {
        @Override
        public byte[] serialize(ListInput input) {
            var items = input.items();
            var structs = new byte[items.size() * ITEM_SIZE];
            for (int i = 0; i < items.size(); i++) {
                writeItem(items.get(i), structs, i * ITEM_SIZE);
            }

            var builder = new TableBuilder(1);
            builder.setStructArray(structs, ITEM_SIZE, ITEM_ALIGNMENT);

            return builder.bytes();
        }

        @Override
        public ListInput deserialize(byte[] bytes) {
            var reader = new TableReader(bytes);
            var view = reader.getStructArray(reader.rootOffset(0), ITEM_SIZE);

            var items = new ItemInput[view.remaining() / ITEM_SIZE];
            for (int i = 0; i < items.length; i++) {
                var offset = i * ITEM_SIZE;
                items[i] = new ItemInput(
                    view.getFloat(offset),
                    view.getFloat(offset + Float.BYTES),
                    view.getFloat(offset + 2 * Float.BYTES)
                );
            }

            return new ListInput(Arrays.asList(items));
        }

        private static void writeItem(ItemInput item, byte[] bytes, int offset) {
            FLOAT32.set(bytes, offset, item.value());
            FLOAT32.set(bytes, offset + Float.BYTES, item.first());
            FLOAT32.set(bytes, offset + 2 * Float.BYTES, item.second());
        }
    }

    private static final class Samples implements Workload<SampleInput> {
        @Override
        public byte[] serialize(SampleInput input) {
            var bytes = new byte[SAMPLE_SIZE];
            INT32.set(bytes, 0, (int) input.key());
            FLOAT32.set(bytes, Integer.BYTES, input.a());
            FLOAT32.set(bytes, Integer.BYTES + Float.BYTES, input.b());

            return bytes;
        }

        @Override
        public SampleInput deserialize(byte[] bytes) {
            var reader = new TableReader(bytes);

            return new SampleInput(
                reader.getUint32(0),
                reader.getFloat32(Integer.BYTES),
                reader.getFloat32(Integer.BYTES + Float.BYTES)
            );
        }
    }

    /** A table of 16 string fields, which the strings suite times, rather than a vector of strings */
    private static final class StringTables implements Workload<List<String>> {
        @Override
        public byte[] serialize(List<String> strings) {
            var builder = new TableBuilder(strings.size());
            for (var string : strings) {
                builder.setString(string);
            }

            return builder.bytes();
        }

        @Override
        public List<String> deserialize(byte[] bytes) {
            var reader = new TableReader(bytes);

            var strings = new String[StringShapes.COUNT];
            for (int i = 0; i < strings.length; i++) {
                strings[i] = reader.getString(reader.rootOffset(i));
            }

            return Arrays.asList(strings);
        }
    }
}
