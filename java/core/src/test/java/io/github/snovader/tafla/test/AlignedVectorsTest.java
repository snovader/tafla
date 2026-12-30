package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import net.jqwik.api.*;
import net.jqwik.api.statistics.Statistics;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Vectors of tables whose items are padded to an alignment, as {@code SPEC.md} sets them out under
 * "Alignment of nested tables": each item starts at a multiple of the alignment from the start of
 * the table that holds the vector, after padding that lies before the vector's count for the first
 * item and that the end of the item before includes for the others, and none follows the last.
 * {@link TableBuilder#setVector(List, int)} and a {@link TableSizer}'s {@link TableWriter}, with
 * {@link TableWriter#setVectorAligned} and {@link TableWriter#setItemEndAligned}, write them to the
 * same bytes. The padding counts towards the table that holds the vector, and not towards the items.
 */
public class AlignedVectorsTest {
    private static final List<OffsetType> NARROW = List.of(OffsetType.UINT8, OffsetType.UINT16);

    // Writing and reading back

    @Property
    void every_item_starts_at_a_multiple_of_the_alignment_and_the_last_ends_where_its_bytes_do(
        @ForAll("tablesOfAlignedItems") TableDescription table
    ) {
        var bytes = Tables.build(table).bytes();
        assertEquals(table, DescriptionReader.strict(bytes, table.layout()).readTable(table));

        var vector = (VectorField) table.fields().get(1);
        var alignment = vector.alignment().orElseThrow();
        var items = vector.items();

        var reader = new TableReader(bytes, table.layout().tableLayout());
        var position = reader.rootOffset(1);
        var starts = reader.getVectorOffsets(position);
        assertEquals(items.size(), starts.length);

        for (int index = 0; index < starts.length; index++) {
            var start = starts[index];
            var end = reader.getVectorItemEnd(position, index, start);
            var length = Tables.build(items.get(index).table()).bytes().length;
            var last = index + 1 == starts.length;
            var padding = last ? 0 : Math.floorMod(-(start + length), alignment);

            assertEquals(0, start % alignment, "The start of item " + index);
            assertEquals(start + length + padding, end, "The end of item " + index);
            assertArraysAligned(reader, items.get(index).table(), start, end, alignment);
        }

        var unpadded = new ArrayList<>(table.fields());
        unpadded.set(1, new VectorField(items));
        var unpaddedTable = new TableDescription(table.layout(), table.version(), unpadded);
        Statistics.label("padding").collect(bytes.length > Tables.build(unpaddedTable).bytes().length);
        Statistics.label("padding").coverage(coverage -> coverage.check(true).percentage(p -> p > 25));
        Statistics.label("alignment").collect(alignment);
        Statistics.label("items").collect(items.size());
    }

    /**
     * Asserts that every array of the item at {@code start}, whose elements are no larger than the
     * vector's alignment, has its elements at a multiple of their size in the bytes of the table
     * that holds the vector, which is what the padding is for
     */
    private static void assertArraysAligned(
        TableReader reader,
        TableDescription item,
        int start,
        int end,
        int alignment
    ) {
        var itemReader = reader.forVectorItem(item.layout().offsetType(), end);
        var fields = item.fields();

        for (int index = 0; index < fields.size(); index++) {
            if (fields.get(index) instanceof ArrayField array && array.type().size() <= alignment) {
                var elements = itemReader.fieldOffset(start, index) + item.layout().width();
                assertEquals(0, elements % array.type().size(), "The elements of field " + index + " of " + item);
            }
        }
    }

    @Property
    void the_builder_and_the_writer_write_aligned_vectors_to_the_same_bytes_which_read_back(
        @ForAll("tablesOfAlignedItems") TableDescription table,
        @ForAll boolean inPlace
    ) {
        var headerless = Tables.nestedHeaderless(table);
        var bytes = Tables.build(headerless).bytes();

        assertArrayEquals(bytes, Tables.write(headerless));
        assertArrayEquals(bytes, new InPlaceTables().build(headerless).bytes());
        assertEquals(headerless, DescriptionReader.strict(bytes, headerless.layout()).readTable(headerless));

        // Into bytes that aren't zero, whose padding the writer writes
        var reused = new byte[bytes.length + 3];
        Arrays.fill(reused, (byte) 0xff);
        var writer = Tables.size(headerless).writer(reused);
        Tables.writeFields(writer, headerless);
        assertEquals(bytes.length, writer.byteLength());
        assertArrayEquals(bytes, Arrays.copyOf(reused, bytes.length));
    }

    @Property
    void an_alignment_of_1_writes_the_bytes_of_a_vector_without_an_alignment(
        @ForAll("nestingTables") TableDescription table
    ) {
        var unpadded = Tables.nestedHeaderless(withAlignments(table, OptionalInt.empty()));
        var aligned = Tables.nestedHeaderless(withAlignments(table, OptionalInt.of(1)));
        var bytes = Tables.build(unpadded).bytes();

        assertArrayEquals(bytes, Tables.build(aligned).bytes());
        assertArrayEquals(bytes, Tables.write(unpadded));
        assertArrayEquals(bytes, Tables.write(aligned));
    }

    /** {@return the table with every vector in it, at any depth, of the alignment given} */
    private static TableDescription withAlignments(TableDescription table, OptionalInt alignment) {
        var fields = table.fields().stream().map(field -> switch (field) {
            case TableField nested -> new TableField(
                nested.from(),
                withAlignments(nested.table(), alignment),
                nested.alignment()
            );
            case VectorField vector -> new VectorField(
                vector.items().stream()
                    .map(item -> new NestedTable(item.from(), withAlignments(item.table(), alignment)))
                    .toList(),
                alignment
            );
            default -> field;
        }).toList();

        return new TableDescription(table.layout(), table.version(), fields, table.missing());
    }

    /**
     * The suite's vectors aligned to 2 and to 4, written call by call: the sizer adds the vector
     * and then a table of the alignment before each item, the writer pads before the count and
     * after each item but the last, and the builder takes the alignment with the items
     */
    @Example
    void vectors_aligned_to_2_and_to_4_are_written_call_by_call_as_the_suite_holds_them() throws IOException {
        var directory = Path.of(System.getProperty("tafla.conformance"));
        var expected = Files.readAllBytes(directory.resolve("valid/aligned-narrow-arrays.bin"));
        var layout = TableLayout.builder().offsetType(OffsetType.UINT8).build();
        var uint16s = new int[][] {{1, 65535}, {}};
        var float32s = new float[][] {{1.5f}, {-2, 0.25f}};

        var sizer = new TableSizer(3, layout);
        sizer.addUint8();
        sizer.addVector(2);
        for (var values : uint16s) {
            sizer.addTable(2);
            var parent = sizer.startTable(2);
            sizer.addUint16Array(values.length);
            sizer.addUint8();
            sizer.endTable(parent);
        }
        sizer.addVector(2);
        for (var values : float32s) {
            sizer.addTable(4);
            var parent = sizer.startTable(2);
            sizer.addFloat32Array(values.length);
            sizer.addUint8();
            sizer.endTable(parent);
        }

        var writer = sizer.writer();
        writer.setUint8(0, (short) 7);
        var narrow = writer.setVectorAligned(1, 2, 2);
        for (int i = 0; i < 2; i++) {
            var parent = writer.startTable(2);
            writer.setUint16Array(0, uint16s[i]);
            writer.setUint8(1, (short) (2 + i));
            writer.endTable(parent);
            writer.setItemEndAligned(narrow, i, 2, 2);
        }
        var wide = writer.setVectorAligned(2, 2, 4);
        for (int i = 0; i < 2; i++) {
            var parent = writer.startTable(2);
            writer.setFloat32Array(0, float32s[i]);
            writer.setUint8(1, (short) (4 + i));
            writer.endTable(parent);
            writer.setItemEndAligned(wide, i, 2, 4);
        }
        assertArrayEquals(expected, writer.bytes());

        var builder = new TableBuilder(3, layout);
        builder.setUint8((short) 7);
        var narrowItems = new ArrayList<TableBuilder>();
        for (int i = 0; i < 2; i++) {
            var item = new TableBuilder(2, layout);
            item.setUint16Array(uint16s[i]);
            item.setUint8((short) (2 + i));
            narrowItems.add(item);
        }
        builder.setVector(narrowItems, 2);
        var wideItems = new byte[2][];
        for (int i = 0; i < 2; i++) {
            var item = new TableBuilder(2, layout);
            item.setFloat32Array(float32s[i]);
            item.setUint8((short) (4 + i));
            wideItems[i] = item.bytes();
        }
        builder.setVector(wideItems, 4);
        assertArrayEquals(expected, builder.bytes());

        // A byte before the first count and one between its items, then two and three, and none
        // after either last item, so the float32s of every item lie at a multiple of 4
        var reader = new TableReader(expected, layout);
        assertArrayEquals(new int[] {8, 18}, reader.getVectorOffsets(reader.rootOffset(1)));
        assertArrayEquals(new int[] {28, 40}, reader.getVectorOffsets(reader.rootOffset(2)));
        assertEquals(23, reader.getVectorItemEnd(reader.rootOffset(1), 1, 18));
        assertEquals(expected.length, reader.getVectorItemEnd(reader.rootOffset(2), 1, 40));
        assertEquals(44, reader.fieldOffset(40, 0) + 1);
        assertArrayEquals(float32s[1], reader.getFloat32Array(reader.fieldOffset(40, 0)));
    }

    /**
     * A vector without items has no padding, whatever its alignment, and its count lies where an
     * unaligned vector's does. The builder that holds it still takes the alignment as its own.
     */
    @Example
    void a_vector_without_items_is_not_padded_and_aligns_the_builder_that_holds_it() {
        for (var alignment : new int[] {1, 2, 4, 8}) {
            var unpadded = new TableBuilder(2);
            unpadded.setUint8((short) 1);
            unpadded.setVector(List.of());

            var aligned = new TableBuilder(2);
            aligned.setUint8((short) 1);
            aligned.setVector(List.of(), alignment);
            assertArrayEquals(unpadded.bytes(), aligned.bytes());

            var fromBytes = new TableBuilder(2);
            fromBytes.setUint8((short) 1);
            fromBytes.setVector(new byte[0][], alignment);
            assertArrayEquals(unpadded.bytes(), fromBytes.bytes());

            var sizer = new TableSizer(2);
            sizer.addUint8();
            sizer.addVector(0);
            var writer = sizer.writer();
            writer.setUint8(0, (short) 1);
            writer.setVectorAligned(1, 0, alignment);
            assertArrayEquals(unpadded.bytes(), writer.bytes());

            // After a uint8, the builder is nested at a multiple of the alignment
            var parent = new TableBuilder(2);
            parent.setUint8((short) 1);
            parent.setTable(aligned);
            var reader = new TableReader(parent.bytes());
            assertEquals(0, reader.rootOffset(1) % alignment, "A table of a vector aligned to " + alignment);
            assertEquals(alignment == 1, reader.rootOffset(1) == reader.rootOffset(0) + 1);
        }
    }

    // Limits

    /**
     * A table of uint8 or uint16 offsets that an aligned vector's padding alone makes a byte too
     * long is rejected, by the builder's setter and by the sizer, as too long for its offset type,
     * and the same items without the padding fit. A byte shorter, the padded table is as long as
     * its offset type addresses, and reads back.
     */
    @Example
    void a_table_that_padding_alone_makes_too_long_is_rejected_and_fits_without_it() {
        for (var offsetType : NARROW) {
            for (var alignment : new int[] {2, 4, 8}) {
                var max = (int) offsetType.maxValue();
                var name = offsetType + " aligned to " + alignment;

                var longest = longestWithPadding(offsetType, alignment, 0);
                var bytes = Tables.build(longest).bytes();
                assertEquals(max, bytes.length, name);
                assertArrayEquals(bytes, Tables.write(longest), name);
                assertEquals(longest, DescriptionReader.strict(bytes, longest.layout()).readTable(longest), name);

                var tooLong = longestWithPadding(offsetType, alignment, 1);
                var fromBuilder = assertThrows(BuildException.class, () -> Tables.build(tooLong), name);
                assertEquals(BuildException.Kind.TOO_LONG, fromBuilder.kind(), name);
                assertEquals(offsetType, fromBuilder.offsetType(), name);
                assertEquals(max + 1L, fromBuilder.length(), name);
                assertEquals(1, fromBuilder.index(), name);

                var fromSizer = assertThrows(BuildException.class, () -> Tables.size(tooLong).writer(), name);
                assertEquals(BuildException.Kind.TOO_LONG, fromSizer.kind(), name);
                assertEquals(offsetType, fromSizer.offsetType(), name);
                assertEquals(max + 1L, fromSizer.length(), name);

                var unpadded = withAlignments(tooLong, OptionalInt.empty());
                var shorter = Tables.build(unpadded).bytes();
                assertTrue(shorter.length <= max, name);
                assertArrayEquals(shorter, Tables.write(unpadded), name);
            }
        }
    }

    /**
     * {@return a table of a uint8 and a vector of two items padded to {@code alignment}: a table of
     * a string of a byte, which needs padding after it, and one of bytes that make the whole table
     * {@code extra} bytes longer than its offset type addresses}
     */
    private static TableDescription longestWithPadding(OffsetType offsetType, int alignment, int extra) {
        var layout = LayoutDescription.headerless(offsetType);
        var width = offsetType.size();
        var first = new TableDescription(layout, OptionalLong.empty(), List.of(new StringField("a")));

        // The table's two offsets and its uint8, the count and two ends, and the padding
        var firstStart = aligned(2 * width + 1 + 3 * width, alignment);
        // The first item's offset, and its string's count and byte, an odd length, and its padding
        var secondStart = aligned(firstStart + 2 * width + 1, alignment);
        // The second item's offset and its array's count
        var room = (int) offsetType.maxValue() - secondStart - 2 * width;

        var items = List.of(
            new NestedTable(Source.BUILDER, first),
            new NestedTable(Source.BUILDER, bytesTable(offsetType, room + extra))
        );
        return new TableDescription(
            layout,
            OptionalLong.empty(),
            List.of(scalar(1), new VectorField(items, OptionalInt.of(alignment)))
        );
    }

    private static int aligned(int offset, int alignment) {
        return offset + Math.floorMod(-offset, alignment);
    }

    /**
     * An item of uint8 or uint16 offsets that's as long as its own offset type addresses is
     * written before another item, though the padding between them makes its end lie further from
     * its start than that: the padding belongs to the table that holds the vector. A byte longer,
     * the item is rejected for its own offset type.
     */
    @Example
    void an_item_as_long_as_its_offset_type_addresses_is_not_charged_for_the_padding_after_it() {
        for (var itemType : NARROW) {
            for (var alignment : new int[] {2, 4, 8}) {
                var max = (int) itemType.maxValue();
                var name = itemType + " aligned to " + alignment;

                // The item's one offset and its array's count, and then the bytes: an odd length
                var full = paddedAfter(bytesTable(itemType, max - 2 * itemType.size()), alignment);
                var bytes = Tables.build(full).bytes();
                assertArrayEquals(bytes, Tables.write(full), name);
                assertEquals(full, DescriptionReader.strict(bytes, full.layout()).readTable(full), name);

                var reader = new TableReader(bytes);
                var position = reader.rootOffset(0);
                var start = reader.getVectorOffset(position, 0);
                var end = reader.getVectorItemEnd(position, 0, start);
                assertEquals(max + 1, end - start, name);
                assertEquals(end, reader.getVectorOffset(position, 1), name);

                var tooLong = paddedAfter(bytesTable(itemType, max - 2 * itemType.size() + 1), alignment);
                var fromBuilder = assertThrows(BuildException.class, () -> Tables.build(tooLong), name);
                assertEquals(itemType, fromBuilder.offsetType(), name);
                var fromSizer = assertThrows(BuildException.class, () -> Tables.size(tooLong), name);
                assertEquals(itemType, fromSizer.offsetType(), name);
                assertEquals(max + 1L, fromSizer.length(), name);
            }
        }
    }

    /** {@return a table of uint32 offsets with a vector of {@code item} and an empty table after it} */
    private static TableDescription paddedAfter(TableDescription item, int alignment) {
        var empty = new TableDescription(item.layout(), OptionalLong.empty(), List.of());
        var items = List.of(new NestedTable(Source.BUILDER, item), new NestedTable(Source.BUILDER, empty));

        return new TableDescription(
            LayoutDescription.headerless(OffsetType.UINT32),
            OptionalLong.empty(),
            List.of(new VectorField(items, OptionalInt.of(alignment)))
        );
    }

    // Tables nested deeper than recursion writes them

    /**
     * A vector of builders padded to an alignment is written the same by the loop that writes
     * tables nested deeper than 32 as from its items' bytes, in a chain of alternating offset
     * types: each table holds a short item, the table before it and another short item, each
     * followed by padding but the last
     */
    @Example
    void a_deep_chain_of_aligned_vectors_writes_the_same_from_builders_as_from_bytes() {
        var narrow = TableLayout.builder().offsetType(OffsetType.UINT16).build();

        for (var alignment : new int[] {1, 2, 4, 8}) {
            var child = new TableBuilder(0);
            var expected = new byte[0];

            for (int i = 0; i < 80; i++) {
                var layout = i % 2 == 0 ? narrow : TableLayout.DEFAULT;
                var sibling = new TableBuilder(1, layout);
                sibling.setUint8((short) i);

                var parent = new TableBuilder(2, layout);
                parent.setVector(List.of(sibling, child, sibling), alignment);
                parent.setString("after");

                var fromBytes = new TableBuilder(2, layout);
                fromBytes.setVector(new byte[][] {sibling.bytes(), expected, sibling.bytes()}, alignment);
                fromBytes.setString("after");
                expected = fromBytes.bytes();
                child = parent;
            }

            assertArrayEquals(expected, child.bytes(), "Aligned to " + alignment);
        }
    }

    // Arguments

    @Example
    void the_writers_aligned_calls_reject_an_alignment_other_than_1_2_4_or_8() {
        var sizer = new TableSizer(1);
        sizer.addVector(1);
        sizer.addTable(8);
        sizer.endTable(sizer.startTable(0));

        var writer = sizer.writer();
        for (var alignment : new int[] {-8, 0, 3, 5, 6, 7, 16}) {
            assertThrows(IllegalArgumentException.class, () -> writer.setVectorAligned(0, 1, alignment));
            assertThrows(IllegalArgumentException.class, () -> writer.setVectorAligned(0, 0, alignment));
        }
        assertThrows(IllegalArgumentException.class, () -> writer.setVectorAligned(0, -1, 8));

        var vector = writer.setVectorAligned(0, 1, 8);
        writer.endTable(writer.startTable(0));
        for (var alignment : new int[] {-8, 0, 3, 5, 6, 7, 16}) {
            assertThrows(IllegalArgumentException.class, () -> writer.setItemEndAligned(vector, 0, 1, alignment));
        }
        writer.setItemEndAligned(vector, 0, 1, 8);

        // The offset, the count after 4 bytes of padding, and the end of an item without bytes
        assertArrayEquals(new byte[] {8, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 8, 0, 0, 0}, writer.bytes());
    }

    @Example
    void a_rejected_aligned_vector_leaves_the_builder_as_it_was() {
        var incomplete = new TableBuilder(1);
        var complete = new TableBuilder(1);
        complete.setUint8((short) 2);

        var builder = new TableBuilder(2);
        builder.setUint8((short) 1);
        assertThrows(IllegalArgumentException.class, () -> builder.setVector(List.of(complete), 3));
        assertThrows(IllegalArgumentException.class, () -> builder.setVector(new byte[][] {{1}}, 3));
        assertThrows(BuildException.class, () -> builder.setVector(List.of(complete, incomplete), 8));
        builder.setVector(List.of(complete), 1);

        var expected = new TableBuilder(2);
        expected.setUint8((short) 1);
        expected.setVector(List.of(complete));
        assertArrayEquals(expected.bytes(), builder.bytes());

        // The alignment of the vectors that failed isn't the builder's: it's nested unpadded
        var parent = new TableBuilder(2);
        parent.setUint8((short) 1);
        parent.setTable(builder);
        var reader = new TableReader(parent.bytes());
        assertEquals(reader.rootOffset(0) + 1, reader.rootOffset(1));
    }

    @Provide
    Arbitrary<TableDescription> tablesOfAlignedItems() {
        return Descriptions.tablesOfAlignedItems();
    }

    @Provide
    Arbitrary<TableDescription> nestingTables() {
        return Descriptions.nestingTables();
    }

    /** {@return a table without a header that holds {@code length} bytes in an unpadded array} */
    private static TableDescription bytesTable(OffsetType offsetType, int length) {
        return new TableDescription(
            LayoutDescription.headerless(offsetType),
            OptionalLong.empty(),
            List.of(new ArrayField(ScalarType.INT8, new long[length]))
        );
    }

    private static FieldDescription scalar(int value) {
        return new ScalarField(ScalarType.UINT8, value);
    }
}
