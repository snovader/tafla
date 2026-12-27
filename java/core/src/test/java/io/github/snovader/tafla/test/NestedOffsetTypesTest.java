package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import io.github.snovader.tafla.test.generated.fixed_fields.Series;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import net.jqwik.api.statistics.Statistics;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import java.util.function.*;

import static io.github.snovader.tafla.test.DecodeAssertions.*;
import static org.junit.jupiter.api.Assertions.*;

/**
 * Nested tables and vector items whose offset type isn't that of the table that holds them, as
 * {@code SPEC.md} sets them out under "Reading nested tables": {@link TableBuilder} and a
 * {@link TableSizer}'s {@link TableWriter} write each in its own offset type and to the same bytes,
 * each is as long as its own offset type addresses and no longer, and a vector item is read within
 * its end, whatever its bytes hold, by the reader from {@link TableReader#forVectorItem}.
 */
public class NestedOffsetTypesTest {
    private static final List<OffsetType> NARROW = List.of(OffsetType.UINT8, OffsetType.UINT16);

    // Writing and reading back

    @Property
    void tables_nested_in_tables_of_other_offset_types_are_built_and_written_alike_and_read_back(
        @ForAll("mixedTables") TableDescription table
    ) {
        var bytes = Tables.build(table).bytes();

        assertEquals(table, DescriptionReader.strict(bytes, table.layout()).readTable(table));
        assertArrayEquals(bytes, Tables.write(table));

        var changes = changesOfOffsetType(table);
        Statistics.label("narrower").collect(changes.narrower());
        Statistics.label("wider").collect(changes.wider());
        Statistics.label("depth").collect(changes.depth());
        Statistics.label("narrower").coverage(coverage -> coverage.check(true).percentage(p -> p > 25));
        Statistics.label("wider").coverage(coverage -> coverage.check(true).percentage(p -> p > 25));
        Statistics.label("depth").coverage(coverage -> coverage.check(2).percentage(p -> p > 10));
    }

    /**
     * Whether a table nests one of a narrower and of a wider offset type than its parent, and how
     * many tables deep the offset type changes at every level
     */
    private record Changes(boolean narrower, boolean wider, int depth) {}

    private static Changes changesOfOffsetType(TableDescription table) {
        var narrower = false;
        var wider = false;
        var depth = 0;

        for (var nested : nestedTables(table)) {
            var change = Integer.compare(nested.layout().width(), table.layout().width());
            var within = changesOfOffsetType(nested);

            narrower |= change < 0 || within.narrower();
            wider |= change > 0 || within.wider();
            if (change != 0) {
                depth = Math.max(depth, 1 + within.depth());
            }
        }

        return new Changes(narrower, wider, depth);
    }

    private static List<TableDescription> nestedTables(TableDescription table) {
        var nested = new ArrayList<TableDescription>();
        for (var field : table.fields()) {
            switch (field) {
                case TableField tableField -> nested.add(tableField.table());
                case VectorField vector -> vector.items().forEach(item -> nested.add(item.table()));
                default -> {}
            }
        }

        return nested;
    }

    @Example
    void a_nested_table_started_with_its_parents_own_offset_type_is_written_as_one_started_without() {
        for (var offsetType : OffsetType.values()) {
            var layout = TableLayout.builder().offsetType(offsetType).build();

            var plain = new TableSizer(2, layout);
            plain.addTable(1);
            var plainParent = plain.startTable(1);
            plain.addString("in");
            plain.endTable(plainParent);
            plain.addString("after");

            var plainWriter = plain.writer();
            plainWriter.setTable(0, 1);
            var plainWriterParent = plainWriter.startTable(1);
            plainWriter.setString(0, "in");
            plainWriter.endTable(plainWriterParent);
            plainWriter.setString(1, "after");

            var typed = new TableSizer(2, layout);
            typed.addTable(1);
            var typedParent = typed.startTable(1, offsetType);
            typed.addString("in");
            typed.endTableWithOffsetType(typedParent);
            typed.addString("after");

            var typedWriter = typed.writer();
            typedWriter.setTable(0, 1);
            var typedWriterParent = typedWriter.startTable(1, offsetType);
            typedWriter.setString(0, "in");
            typedWriter.endTableWithOffsetType(typedWriterParent);
            typedWriter.setString(1, "after");

            assertArrayEquals(plainWriter.bytes(), typedWriter.bytes(), offsetType.toString());
        }
    }

    // The longest tables

    /**
     * A table of uint8 or uint16 offsets in a table of wider ones, as a field and as a vector's
     * item, is written when it's as long as its own offset type addresses, 255 bytes or 65,535,
     * and read back, and rejected when it's a byte longer, by its builder and by the sizer, which
     * names its last field
     */
    @Example
    void a_nested_table_is_as_long_as_its_own_offset_type_addresses_and_no_longer() {
        for (var childType : NARROW) {
            for (var parentType : OffsetType.values()) {
                if (parentType.size() <= childType.size()) {
                    continue;
                }

                for (var holder : Holder.values()) {
                    var max = (int) childType.maxValue();
                    // The table's one offset and its array's count, and then the bytes
                    var room = max - 2 * childType.size();
                    IntFunction<TableDescription> parentOf = length -> new TableDescription(
                        LayoutDescription.headerless(parentType),
                        OptionalLong.empty(),
                        List.of(scalar(7), holder.hold(bytesTable(childType, length)), scalar(9))
                    );
                    var name = childType + " in " + parentType + " as " + holder;

                    assertLongest(parentOf.apply(room), holder, max, name);
                    assertTooLong(parentOf.apply(room + 1), childType, name);
                }
            }
        }
    }

    /**
     * A table of uint8 or uint16 offsets that holds one of wider offsets is itself as long as its
     * own offset type addresses and no longer, though the table that it holds, a few bytes shorter,
     * fits its own: the sizer checks each table against its own offset type when it ends
     */
    @Example
    void a_table_is_rejected_for_its_own_offset_type_when_the_wider_table_that_it_holds_fits() {
        for (var middleType : NARROW) {
            for (var childType : OffsetType.values()) {
                if (childType.size() <= middleType.size()) {
                    continue;
                }

                for (var holder : Holder.values()) {
                    var max = (int) middleType.maxValue();
                    // The middle table's one offset, and the child's offset and count
                    var room = max - middleType.size() - 2 * childType.size();
                    IntFunction<TableDescription> rootOf = length -> {
                        var child = new TableField(Source.BUILDER, bytesTable(childType, length), OptionalInt.empty());
                        var middle = new TableDescription(
                            LayoutDescription.headerless(middleType),
                            OptionalLong.empty(),
                            List.of(child)
                        );

                        return new TableDescription(
                            LayoutDescription.headerless(OffsetType.UINT32),
                            OptionalLong.empty(),
                            List.of(scalar(7), holder.hold(middle), scalar(9))
                        );
                    };
                    var name = childType + " in " + middleType + " as " + holder;

                    assertLongest(rootOf.apply(room), holder, max, name);
                    assertTooLong(rootOf.apply(room + 1), middleType, name);
                }
            }
        }
    }

    /**
     * Asserts that the builder and the sizer's writer write the root, whose second field holds a
     * table of {@code max} bytes, to the same bytes, which read back
     */
    private static void assertLongest(TableDescription root, Holder holder, int max, String name) {
        var bytes = Tables.build(root).bytes();

        assertArrayEquals(bytes, Tables.write(root), name);
        assertEquals(root, DescriptionReader.strict(bytes, root.layout()).readTable(root), name);
        assertEquals(max, nestedLength(bytes, root, holder), name);
    }

    /**
     * Asserts that the builder and the sizer reject the root for a nested table of
     * {@code offsetType} that's a byte longer than it addresses, and that the sizer names that
     * table's last field, its only one, and its length
     */
    private static void assertTooLong(TableDescription root, OffsetType offsetType, String name) {
        var fromBuilder = assertThrows(BuildException.class, () -> Tables.build(root), name);
        assertEquals(BuildException.Kind.TOO_LONG, fromBuilder.kind(), name);
        assertEquals(offsetType, fromBuilder.offsetType(), name);

        var fromSizer = assertThrows(BuildException.class, () -> Tables.size(root), name);
        assertEquals(BuildException.Kind.TOO_LONG, fromSizer.kind(), name);
        assertEquals(offsetType, fromSizer.offsetType(), name);
        assertEquals(offsetType.maxValue() + 1, fromSizer.length(), name);
        assertEquals(0, fromSizer.index(), name);
    }

    /** How a table holds the nested table of a limit's example, between two uint8s */
    private enum Holder {
        FIELD {
            @Override
            FieldDescription hold(TableDescription table) {
                return new TableField(Source.BUILDER, table, OptionalInt.empty());
            }
        },
        VECTOR_ITEM {
            @Override
            FieldDescription hold(TableDescription table) {
                return new VectorField(List.of(new NestedTable(Source.BUILDER, table)));
            }
        };

        abstract FieldDescription hold(TableDescription table);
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

    /**
     * {@return the length of the table that the root's second field holds}, from the root's last
     * field, a uint8 that follows it without padding, or from its ends as the vector's one item
     */
    private static int nestedLength(byte[] bytes, TableDescription root, Holder holder) {
        var reader = new TableReader(bytes, root.layout().tableLayout());
        var position = reader.rootOffset(1);

        return switch (holder) {
            case FIELD -> reader.rootOffset(2) - position;
            case VECTOR_ITEM -> {
                var range = reader.getVectorItemRange(position, 1, 0);
                yield (int) (range >>> Integer.SIZE) - (int) range;
            }
        };
    }

    // Reading within an item's end

    /**
     * An item of another offset type than its vector's table reads the same values, or throws the
     * same decode error, from its own bytes, whatever they hold, whether the bytes after its end
     * are those written, any others, or none: no read of its fields, or of the tables nested in it,
     * reaches them
     */
    @Property
    void an_item_of_another_offset_type_reads_the_same_whatever_lies_after_its_end(
        @ForAll("tablesOfBoundedItems") TableDescription table,
        @ForAll @IntRange(min = 0) int chosen,
        @ForAll @Size(min = 1, max = 3) List<@From("overwrites") Corruption> overwrites,
        @ForAll long seed
    ) {
        var bytes = Tables.build(table).bytes();
        var items = ((VectorField) table.fields().get(1)).items();
        var index = chosen % items.size();

        var reader = new TableReader(bytes, table.layout().tableLayout());
        var range = reader.getVectorItemRange(reader.rootOffset(1), items.size(), index);
        var start = (int) range;
        var end = (int) (range >>> Integer.SIZE);

        // Any bytes within the item alone, which leave its ends in the vector as they were
        var item = Arrays.copyOfRange(bytes, start, end);
        for (var overwrite : overwrites) {
            item = overwrite.applyTo(item);
        }
        System.arraycopy(item, 0, bytes, start, item.length);

        var followedByOthers = bytes.clone();
        var others = new byte[bytes.length - end];
        new Random(seed).nextBytes(others);
        System.arraycopy(others, 0, followedByOthers, end, others.length);
        var followedByNone = Arrays.copyOf(bytes, end);

        var described = items.get(index).table();
        var outcome = itemOutcome(bytes, table.layout(), index, described);
        assertEquals(outcome, itemOutcome(followedByOthers, table.layout(), index, described));
        assertEquals(outcome, itemOutcome(followedByNone, table.layout(), index, described));

        Statistics.collect(outcome instanceof TableDescription ? "values" : "decode error");
        Statistics.coverage(coverage -> {
            coverage.check("values").percentage(p -> p > 10);
            coverage.check("decode error").percentage(p -> p > 10);
        });
    }

    /** {@return what the item reads as}: the values of its fields, or its decode error's kind and numbers */
    private static Object itemOutcome(byte[] bytes, LayoutDescription layout, int index, TableDescription item) {
        var reader = DescriptionReader.lenient(bytes, layout);
        try {
            return reader.readRootVectorItem(1, index, item);
        } catch (DecodeException exception) {
            return Rejections.describe(exception);
        }
    }

    @Property
    void reading_corrupted_tables_of_other_offset_types_returns_values_or_throws_DecodeException(
        @ForAll("mixedTables") TableDescription table,
        @ForAll @Size(min = 1, max = 3) List<@From("corruptions") Corruption> corruptions
    ) {
        var bytes = Tables.build(table).bytes();
        for (var corruption : corruptions) {
            bytes = corruption.applyTo(bytes);
        }

        var reader = DescriptionReader.lenient(bytes, table.layout());
        var fields = table.fields();

        assertValuesOrDecodeException(reader::readHeader);
        for (int index = 0; index < fields.size(); index++) {
            var fieldIndex = index;
            assertValuesOrDecodeException(() -> reader.readRootField(fieldIndex, fields.get(fieldIndex)));
        }
    }

    /**
     * Generated code reads a struct of a reading, an item of uint8 offsets in a vector of uint16
     * ends, within the reading's end, by index and in order: the suite's first reading, cut short
     * in the middle of its struct, throws, where the bytes that follow would read as the struct
     */
    @Example
    void a_struct_of_an_item_of_another_offset_type_is_read_within_the_items_end() throws IOException {
        var directory = Path.of(System.getProperty("tafla.conformance"));
        var bytes = Files.readAllBytes(directory.resolve("valid/mixed-width-readings.bin"));
        var readings = new Series(bytes).readings();
        assertEquals(1.5f, readings.getFirst().origin().x());

        // The first reading's end, a uint16 after the vector's count, which counts from the vector
        var reader = new TableReader(bytes, TableLayout.builder().offsetType(OffsetType.UINT16).build());
        var vector = reader.rootOffset(0);
        var struct = new TableReader(bytes, TableLayout.builder().offsetType(OffsetType.UINT8).build())
            .fieldOffset(reader.getVectorItemOffset(vector, 2, 0), 0);
        bytes[vector + Short.BYTES] = (byte) (struct + Float.BYTES - vector);

        var cut = new Series(bytes).readings();
        assertThrows(DecodeException.class, () -> cut.get(0).origin());
        assertThrows(DecodeException.class, () -> cut.iterator().next().origin());
    }

    // The readers of nested tables of other offset types

    @Example
    void an_item_of_the_readers_own_offset_type_is_read_by_the_reader_itself_and_another_within_its_end() {
        var bytes = new byte[] {1, 2, 3, 4, 5, 6, 7, 8};
        var reader = new TableReader(bytes);

        assertSame(reader, reader.forVectorItem(OffsetType.UINT32, 4));
        // An end that isn't used isn't checked either
        assertSame(reader, reader.forVectorItem(OffsetType.UINT32, 9));

        var item = reader.forVectorItem(OffsetType.UINT8, 4);
        assertSame(bytes, item.bytes());
        assertEquals(4, item.getUint8(3));
        assertEquals(0x0403, item.getUint16(2));
        assertThrows(DecodeException.class, () -> item.getUint8(4));
        assertThrows(DecodeException.class, () -> item.getUint16(3));

        // A count of 1 at position 0, and one of 3 at position 2, whose bytes end past the item
        assertArrayEquals(new byte[] {2}, item.getInt8Array(0));
        assertThrows(DecodeException.class, () -> item.getInt8Array(2));

        assertEquals(1, item.structOffset(1, 3));
        assertThrows(DecodeException.class, () -> item.structOffset(1, 4));
        assertThrows(DecodeException.class, () -> item.structOffset(-1, 1));
        assertThrows(DecodeException.class, () -> item.getStruct(1, 4));

        assertThrows(DecodeException.class, () -> reader.forVectorItem(OffsetType.UINT8, 9));
        assertThrows(DecodeException.class, () -> reader.forVectorItem(OffsetType.UINT8, -1));
    }

    @Example
    void a_reader_of_another_offset_type_reads_as_far_as_the_reader_that_it_comes_from() {
        var bytes = new byte[] {1, 2, 3, 4, 5, 6, 7, 8};
        var reader = new TableReader(bytes);

        var field = reader.withOffsetType(OffsetType.UINT8);
        assertNotSame(reader, field);
        assertEquals(8, field.getUint8(7));
        // The offset of field 1 of a table at 2, a uint8 that counts from the table
        assertEquals(2 + 4, field.fieldOffset(2, 1));
        assertThrows(DecodeException.class, () -> field.getUint8(8));

        var withinItem = reader.forVectorItem(OffsetType.UINT16, 6).withOffsetType(OffsetType.UINT8);
        assertEquals(6, withinItem.getUint8(5));
        assertThrows(DecodeException.class, () -> withinItem.getUint8(6));
        assertSame(withinItem, withinItem.forVectorItem(OffsetType.UINT8, 3));
    }

    /**
     * A reader of nested tables has no table of its own, so its {@code size()} is where its reads
     * end: the end of the item that bounds it, or the length of the bytes
     */
    @Example
    void the_size_of_a_reader_of_nested_tables_is_where_its_reads_end() {
        var sized = TableLayout.builder().sized(true).offsetType(OffsetType.UINT8).build();
        var bytes = new byte[] {5, 2, 3, 4, 5, 6, 7, 8};
        var reader = new TableReader(bytes, sized);

        assertEquals(5, reader.size());
        assertEquals(8, reader.withOffsetType(OffsetType.UINT16).size());
        assertEquals(6, reader.forVectorItem(OffsetType.UINT16, 6).size());
        assertEquals(6, reader.forVectorItem(OffsetType.UINT16, 6).withOffsetType(OffsetType.UINT32).size());
    }

    /**
     * An item's start and end read together are those that {@code getVectorItemOffset()} and
     * {@code getVectorItemEnd()} read one after the other, from any bytes, and fail as they fail
     */
    @Property
    void an_items_range_is_its_offset_and_its_end_or_fails_as_they_fail(
        @ForAll @Size(max = 48) byte[] bytes,
        @ForAll("offsetTypes") OffsetType offsetType,
        @ForAll @IntRange(min = -2, max = 50) int position,
        @ForAll @IntRange(min = -1, max = 6) int count,
        @ForAll @IntRange(min = -1, max = 6) int index
    ) {
        var reader = new TableReader(bytes, TableLayout.builder().offsetType(offsetType).build());

        Supplier<Object> separately = () -> {
            var offset = reader.getVectorItemOffset(position, count, index);
            return List.of(offset, reader.getVectorItemEnd(position, index, offset));
        };
        Supplier<Object> together = () -> {
            var range = reader.getVectorItemRange(position, count, index);
            return List.of((int) range, (int) (range >>> Integer.SIZE));
        };

        assertEquals(rangeOutcome(separately), rangeOutcome(together));
    }

    private static Object rangeOutcome(Supplier<Object> read) {
        try {
            return read.get();
        } catch (DecodeException exception) {
            return Rejections.describe(exception);
        } catch (IndexOutOfBoundsException exception) {
            return IndexOutOfBoundsException.class;
        }
    }

    @Provide
    Arbitrary<TableDescription> mixedTables() {
        return Descriptions.mixedOffsetTypeTables();
    }

    @Provide
    Arbitrary<TableDescription> tablesOfBoundedItems() {
        return Descriptions.tablesOfBoundedItems();
    }

    @Provide
    Arbitrary<OffsetType> offsetTypes() {
        return Arbitraries.of(OffsetType.class);
    }

    @Provide
    Arbitrary<Corruption> corruptions() {
        return Corruption.corruptions();
    }

    /** {@return bytes written over others}, which keep their number, as a truncation doesn't */
    @Provide
    Arbitrary<Corruption> overwrites() {
        return Corruption.corruptions().filter(corruption -> corruption instanceof Corruption.Overwrite);
    }
}
