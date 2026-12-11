package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.*;

import java.util.*;
import java.util.function.*;

/**
 * Tables nested in one another by {@link TableBuilder}, which the builder benchmarks time: chains
 * and trees of nested tables, vectors of many small tables, and chains of padded tables around a
 * large one, and then the tables of arrays, strings, scalars and small tables of
 * {@code TableShapes}. Each shape is written in two ways, from a builder of each nested table and
 * in place, with {@link TableBuilder#setTable(int, Consumer)} and
 * {@link TableBuilder#setVector(int, int, ObjIntConsumer)}, which write the same bytes.
 *
 * <p>The shapes and their values are those of every language's builder benchmarks. Each variant
 * captures its shape's lengths, depths, fanouts and counts, its strings and the innermost table's
 * arrays, rather than reading constants, so that the JIT can't fold them into the code. The
 * leaves' uint32 and float64, the string items' uint32, the levels' uint8 and the tables' numbers
 * of fields are literals.</p>
 */
public final class BuilderShapes {
    /** The number of strings in the vector of builders of a string */
    private static final int STRING_ITEMS = 5000;
    /** The number of tables in the vector of builders of a uint32 */
    private static final int UINT32_ITEMS = 100_000;
    /** The number of arrays of bytes of the innermost table of each padded nesting */
    private static final int PADDED_ARRAYS = 500;

    private static final int OFFSET_SIZE = TableLayout.DEFAULT.offsetSize();

    /**
     * A way of writing a shape's table, which a row of the benchmarks times
     *
     * @param name the row's name, which the benchmarks' parameter takes
     * @param build writes the table
     * @param check throws an {@link IllegalStateException} unless the reader reads the shape's
     *     tables and values from the bytes
     */
    public record Variant(String name, Supplier<byte[]> build, Consumer<byte[]> check) {
        /**
         * {@return the table's bytes}, checked
         *
         * @throws IllegalStateException if the reader doesn't read the shape back from them
         */
        public byte[] buildChecked() {
            var bytes = build.get();
            check.accept(bytes);

            return bytes;
        }

        /** {@return the variant's name}, which names it in test reports rather than its lambdas */
        @Override
        public String toString() {
            return name;
        }
    }

    /**
     * A table written in two ways, which write the same bytes
     *
     * @param fromBuilders writes each nested table from a builder of its own
     * @param inPlace writes each nested table in place, in its parent's builder
     */
    public record Shape(Variant fromBuilders, Variant inPlace) {
        /** {@return the variants' names}, which name the shape in test reports */
        @Override
        public String toString() {
            return fromBuilders.name() + " and " + inPlace.name();
        }
    }

    /** Every shape, in the order of the benchmarks' rows, and then those of {@code TableShapes} */
    public static final List<Shape> ALL = withTableShapes(
        chain(10),
        chain(200),
        chain(400),
        tree("deep", 12, 2),
        tree("wide", 4, 10),
        uint32Vector(),
        stringVector(),
        paddedNesting(1),
        paddedNesting(10),
        paddedNesting(100),
        paddedNesting(400)
    );

    private BuilderShapes() {}

    private static List<Shape> withTableShapes(Shape... shapes) {
        var all = new ArrayList<Shape>(shapes.length + TableShapes.ALL.size());
        Collections.addAll(all, shapes);
        all.addAll(TableShapes.ALL);

        return List.copyOf(all);
    }

    /**
     * {@return the variant of that name}
     *
     * @throws IllegalArgumentException if no variant has that name
     */
    public static Variant variant(String name) {
        for (var shape : ALL) {
            for (var variant : List.of(shape.fromBuilders(), shape.inPlace())) {
                if (variant.name().equals(name)) {
                    return variant;
                }
            }
        }

        throw new IllegalArgumentException("No variant is named " + name);
    }

    // Chains: N tables of a string and the table before it, around a table of the string alone.
    // The outermost is the root, N + 1 tables in all.

    private static Shape chain(int tables) {
        var string = "c".repeat(100);
        Consumer<byte[]> check = bytes -> checkChain(bytes, tables, string);

        return new Shape(
            new Variant("chain of " + tables + " builders", () -> chainFromBuilders(tables, string), check),
            new Variant("chain of " + tables + " tables in place", () -> chainInPlace(tables, string), check)
        );
    }

    private static byte[] chainFromBuilders(int tables, String string) {
        var table = new TableBuilder(1);
        table.setString(string);
        for (int i = 0; i < tables; i++) {
            var parent = new TableBuilder(2);
            parent.setString(string);
            parent.setTable(table);
            table = parent;
        }

        return table.bytes();
    }

    private static byte[] chainInPlace(int tables, String string) {
        var builder = new TableBuilder(2);
        builder.setString(string);
        builder.setTable(chainFields(tables - 1), table -> chainLevelInPlace(table, tables - 1, string));

        return builder.bytes();
    }

    /** Sets the fields of the chain's table {@code level} tables above its innermost */
    private static void chainLevelInPlace(TableBuilder.Item table, int level, String string) {
        table.setString(string);
        if (level > 0) {
            table.setTable(chainFields(level - 1), nested -> chainLevelInPlace(nested, level - 1, string));
        }
    }

    /** {@return the number of fields of the chain's table {@code level} tables above its innermost} */
    private static int chainFields(int level) {
        return level == 0 ? 1 : 2;
    }

    private static void checkChain(byte[] bytes, int tables, String string) {
        var reader = new TableReader(bytes);

        expectFields(0, 2, reader.rootOffset(0));
        expectString(reader, reader.rootOffset(0), string);
        var table = reader.rootOffset(1);
        for (int level = tables - 1; level > 0; level--) {
            expectFields(table, 2, reader.fieldOffset(table, 0));
            expectString(reader, reader.fieldOffset(table, 0), string);
            table = reader.fieldOffset(table, 1);
        }
        expectFields(table, 1, reader.fieldOffset(table, 0));
        expectString(reader, reader.fieldOffset(table, 0), string);
    }

    // Trees: a node of level d > 0 holds the uint32 d and a vector of `fanout` nodes of level
    // d - 1, and a leaf, of level 0, holds the uint32 1, the float64 2 and a string. The root is
    // the node of level `depth`.

    private static Shape tree(String kind, int depth, int fanout) {
        var leafString = "d".repeat(20);
        var name = kind + " tree (depth " + depth + " and fanout " + fanout + ")";
        Consumer<byte[]> check = bytes -> checkTree(bytes, depth, fanout, leafString);

        return new Shape(
            new Variant(name + " of builders", () -> treeFromBuilders(depth, fanout, leafString), check),
            new Variant(name + " in place", () -> treeInPlace(depth, fanout, leafString), check)
        );
    }

    private static byte[] treeFromBuilders(int depth, int fanout, String leafString) {
        var builder = new TableBuilder(2);
        builder.setUint32(depth);
        builder.setVector(nodesFromBuilders(depth - 1, fanout, leafString));

        return builder.bytes();
    }

    /** {@return the builders of {@code fanout} nodes of level {@code level}} */
    private static List<TableBuilder> nodesFromBuilders(int level, int fanout, String leafString) {
        var nodes = new ArrayList<TableBuilder>(fanout);
        for (int i = 0; i < fanout; i++) {
            if (level == 0) {
                var leaf = new TableBuilder(3);
                leaf.setUint32(1);
                leaf.setFloat64(2);
                leaf.setString(leafString);
                nodes.add(leaf);
            } else {
                var node = new TableBuilder(2);
                node.setUint32(level);
                node.setVector(nodesFromBuilders(level - 1, fanout, leafString));
                nodes.add(node);
            }
        }

        return nodes;
    }

    /**
     * {@return the tree of depth {@code depth}, at least 2, as the shapes' trees are, so that the
     * root's nodes are nodes of 2 fields rather than leaves}
     */
    private static byte[] treeInPlace(int depth, int fanout, String leafString) {
        var builder = new TableBuilder(2);
        builder.setUint32(depth);
        builder.setVector(fanout, 2, (node, i) -> nodeInPlace(node, depth - 1, fanout, leafString));

        return builder.bytes();
    }

    /**
     * Sets the fields of a node of level {@code level}, at least 1, and in place, its vector of
     * nodes or leaves
     */
    private static void nodeInPlace(TableBuilder.Item node, int level, int fanout, String leafString) {
        node.setUint32(level);
        if (level > 1) {
            node.setVector(fanout, 2, (child, i) -> nodeInPlace(child, level - 1, fanout, leafString));
            return;
        }

        node.setVector(fanout, 3, (leaf, i) -> {
            leaf.setUint32(1);
            leaf.setFloat64(2);
            leaf.setString(leafString);
        });
    }

    private static void checkTree(byte[] bytes, int depth, int fanout, String leafString) {
        var reader = new TableReader(bytes);

        expectEqual(depth, reader.getUint32(reader.rootOffset(0)), "the root's level");
        var leaves = countLeaves(reader, reader.rootOffset(1), depth - 1, fanout, leafString);
        expectEqual((long) Math.pow(fanout, depth), leaves, "the tree's leaves");
    }

    /** {@return the number of leaves under the vector of nodes of level {@code level}}, checked */
    private static long countLeaves(TableReader reader, int vector, int level, int fanout, String leafString) {
        var nodes = reader.getVectorOffsets(vector);
        expectEqual(fanout, nodes.length, "the nodes of level " + level);

        long leaves = 0;
        for (var node : nodes) {
            if (level == 0) {
                expectEqual(1, reader.getUint32(reader.fieldOffset(node, 0)), "a leaf's uint32");
                expectEqual(2.0, reader.getFloat64(reader.fieldOffset(node, 1)), "a leaf's float64");
                expectString(reader, reader.fieldOffset(node, 2), leafString);
                leaves++;
            } else {
                expectEqual(level, reader.getUint32(reader.fieldOffset(node, 0)), "a node's level");
                leaves += countLeaves(reader, reader.fieldOffset(node, 1), level - 1, fanout, leafString);
            }
        }

        return leaves;
    }

    // Vectors of many small tables, in a root of the vector alone

    private static Shape uint32Vector() {
        var count = UINT32_ITEMS;
        Consumer<byte[]> check = bytes -> checkUint32Vector(bytes, count);

        return new Shape(
            new Variant("vector of " + count + " builders of a uint32", () -> uint32VectorFromBuilders(count), check),
            new Variant("vector of " + count + " tables of a uint32 in place", () -> uint32VectorInPlace(count), check)
        );
    }

    /** A vector of {@code count} tables of their index, each from a builder of its own */
    private static byte[] uint32VectorFromBuilders(int count) {
        var items = new ArrayList<TableBuilder>(count);
        for (int i = 0; i < count; i++) {
            var item = new TableBuilder(1);
            item.setUint32(i);
            items.add(item);
        }

        var builder = new TableBuilder(1);
        builder.setVector(items);

        return builder.bytes();
    }

    private static byte[] uint32VectorInPlace(int count) {
        var builder = new TableBuilder(1);
        builder.setVector(count, 1, (item, i) -> item.setUint32(i));

        return builder.bytes();
    }

    private static void checkUint32Vector(byte[] bytes, int count) {
        var reader = new TableReader(bytes);
        var items = reader.getVectorOffsets(reader.rootOffset(0));

        expectEqual(count, items.length, "the vector's items");
        for (int i = 0; i < items.length; i++) {
            expectEqual(i, reader.getUint32(reader.fieldOffset(items[i], 0)), "item " + i);
        }
    }

    private static Shape stringVector() {
        var count = STRING_ITEMS;
        var string = "e".repeat(300);
        Consumer<byte[]> check = bytes -> checkStringVector(bytes, count, string);

        return new Shape(
            new Variant(
                "vector of " + count + " builders of a string",
                () -> stringVectorFromBuilders(count, string),
                check
            ),
            new Variant(
                "vector of " + count + " tables of a string in place",
                () -> stringVectorInPlace(count, string),
                check
            )
        );
    }

    /** A vector of {@code count} tables of the uint32 1 and a string, each from a builder of its own */
    private static byte[] stringVectorFromBuilders(int count, String string) {
        var items = new ArrayList<TableBuilder>(count);
        for (int i = 0; i < count; i++) {
            var item = new TableBuilder(2);
            item.setUint32(1);
            item.setString(string);
            items.add(item);
        }

        var builder = new TableBuilder(1);
        builder.setVector(items);

        return builder.bytes();
    }

    private static byte[] stringVectorInPlace(int count, String string) {
        var builder = new TableBuilder(1);
        builder.setVector(count, 2, (item, i) -> {
            item.setUint32(1);
            item.setString(string);
        });

        return builder.bytes();
    }

    private static void checkStringVector(byte[] bytes, int count, String string) {
        var reader = new TableReader(bytes);
        var items = reader.getVectorOffsets(reader.rootOffset(0));

        expectEqual(count, items.length, "the vector's items");
        for (var item : items) {
            expectEqual(1, reader.getUint32(reader.fieldOffset(item, 0)), "an item's uint32");
            expectString(reader, reader.fieldOffset(item, 1), string);
        }
    }

    // Padded nestings: a root of one table of level `depth`, where the table of level k holds the
    // uint8 1 and the table of level k - 1, and the table of level 0 holds the innermost table: a
    // float64 array, which makes every table around it need 8-byte alignment, and 500 arrays of
    // 200 bytes. So every table is padded after its uint8, and the innermost is about 100 KB.

    /** The values of the innermost table of a padded nesting */
    // The arrays are what the builder writes, and the record is never compared
    @SuppressWarnings("ArrayRecordComponent")
    private record Innermost(double[] float64s, short[] bytes) {
        static Innermost create() {
            var float64s = new double[4];
            Arrays.fill(float64s, 1.5);
            var bytes = new short[200];
            Arrays.fill(bytes, (short) 7);

            return new Innermost(float64s, bytes);
        }
    }

    private static Shape paddedNesting(int depth) {
        var innermost = Innermost.create();
        var name = "padded nesting of depth " + depth;
        Consumer<byte[]> check = bytes -> checkPaddedNesting(bytes, depth, innermost);

        return new Shape(
            new Variant(name + " from builders", () -> paddedNestingFromBuilders(depth, innermost), check),
            new Variant(name + " in place", () -> paddedNestingInPlace(depth, innermost), check)
        );
    }

    private static byte[] paddedNestingFromBuilders(int depth, Innermost innermost) {
        var table = new TableBuilder(1 + PADDED_ARRAYS);
        table.setFloat64Array(innermost.float64s());
        for (int i = 0; i < PADDED_ARRAYS; i++) {
            table.setUint8Array(innermost.bytes());
        }

        for (int level = 0; level <= depth; level++) {
            var parent = new TableBuilder(2);
            parent.setUint8((short) 1);
            parent.setTable(table);
            table = parent;
        }

        var builder = new TableBuilder(1);
        builder.setTable(table);

        return builder.bytes();
    }

    private static byte[] paddedNestingInPlace(int depth, Innermost innermost) {
        var builder = new TableBuilder(1);
        builder.setTable(2, table -> paddedLevelInPlace(table, depth, innermost));

        return builder.bytes();
    }

    /** Sets the fields of the padded nesting's table of level {@code level} */
    private static void paddedLevelInPlace(TableBuilder.Item table, int level, Innermost innermost) {
        table.setUint8((short) 1);
        if (level > 0) {
            table.setTable(2, nested -> paddedLevelInPlace(nested, level - 1, innermost));
            return;
        }

        table.setTable(1 + PADDED_ARRAYS, nested -> {
            nested.setFloat64Array(innermost.float64s());
            for (int i = 0; i < PADDED_ARRAYS; i++) {
                nested.setUint8Array(innermost.bytes());
            }
        });
    }

    private static void checkPaddedNesting(byte[] bytes, int depth, Innermost innermost) {
        var reader = new TableReader(bytes);

        var table = reader.rootOffset(0);
        for (int level = depth; level >= 0; level--) {
            expectEqual(0, table % Double.BYTES, "the alignment of the table of level " + level);
            expectFields(table, 2, reader.fieldOffset(table, 0));
            expectEqual(1, reader.getUint8(reader.fieldOffset(table, 0)), "the uint8 of level " + level);
            table = reader.fieldOffset(table, 1);
        }

        expectEqual(0, table % Double.BYTES, "the alignment of the innermost table");
        if (!Arrays.equals(innermost.float64s(), reader.getFloat64Array(reader.fieldOffset(table, 0)))) {
            throw new IllegalStateException("The innermost table's float64 array isn't the one written");
        }
        for (int i = 1; i <= PADDED_ARRAYS; i++) {
            if (!Arrays.equals(innermost.bytes(), reader.getUint8Array(reader.fieldOffset(table, i)))) {
                throw new IllegalStateException("The innermost table's array " + i + " isn't the one written");
            }
        }
    }

    // Checks

    /**
     * Checks that the table at {@code table} holds {@code fields} fields, from where its first
     * field starts: right after the field's offsets, for a first field that isn't padded
     */
    private static void expectFields(int table, int fields, int firstField) {
        expectEqual((long) fields * OFFSET_SIZE, firstField - table, "the offsets' bytes of the table at " + table);
    }

    static void expectString(TableReader reader, int position, String expected) {
        var string = reader.getString(position);
        if (!string.equals(expected)) {
            throw new IllegalStateException("The string at " + position + " is " + string + ", not " + expected);
        }
    }

    static void expectEqual(long expected, long actual, String what) {
        if (actual != expected) {
            throw new IllegalStateException(what + " is " + actual + ", not " + expected);
        }
    }

    static void expectEqual(double expected, double actual, String what) {
        if (Double.doubleToRawLongBits(actual) != Double.doubleToRawLongBits(expected)) {
            throw new IllegalStateException(what + " is " + actual + ", not " + expected);
        }
    }
}
