package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import net.jqwik.api.statistics.*;

import java.io.*;
import java.nio.*;
import java.nio.charset.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

public class TableBuilderTest {

    // Tables of up to 64 KiB, so fewer of them
    @Property(tries = 250)
    void a_field_too_long_for_the_offset_type_throws_from_its_setter_and_leaves_the_builder_as_it_was(
        @ForAll("narrowTables") TableDescription described,
        @ForAll GrowingField growing,
        @ForAll Source from,
        @ForAll @IntRange(min = 1, max = 100) int excess,
        @ForAll boolean inPlace
    ) {
        // With every nested table written in place if `inPlace`, where its own fields make it, and
        // so its parent, too long
        UnaryOperator<TableDescription> shaped = inPlace ? Tables::nestedInPlace : UnaryOperator.identity();
        var table = shaped.apply(described);
        var offsetType = table.layout().offsetType();
        var max = offsetType.maxValue();
        var empty = shaped.apply(described.withField(growing.ofLength(0, from)));
        Assume.that(Descriptions.maxLength(empty) <= max);

        // The longest field that fits, and one longer by `excess` elements
        var longest = (int) (max - Tables.build(empty).bytes().length) / growing.unit(offsetType);
        var longestTable = shaped.apply(described.withField(growing.ofLength(longest, from)));
        var fits = longestTable.fields().getLast();
        var tooLong = shaped.apply(described.withField(growing.ofLength(longest + excess, from))).fields().getLast();

        var builder = Tables.createBuilder(longestTable);
        var setters = new InPlaceTables();
        for (var field : table.fields()) {
            setters.setField(builder, field, offsetType);
        }

        var exception = assertThrows(IllegalArgumentException.class, () -> setters.setField(builder, tooLong, offsetType));
        var message = String.valueOf(exception.getMessage());
        assertTrue(message.endsWith(String.format(" bytes, too long for %s offsets", offsetType)), message);
        setters.setField(builder, fits, offsetType);

        // The longest table reads back, and the rejected field left no trace in it
        var bytes = builder.bytes();
        assertArrayEquals(Tables.build(longestTable).bytes(), bytes);
        assertEquals(longestTable, DescriptionReader.strict(bytes, table.layout()).readTable(longestTable));
    }

    @Provide
    Arbitrary<TableDescription> narrowTables() {
        return Descriptions.narrowTables();
    }

    /** A field of any length, which grows by the same bytes with each element */
    enum GrowingField {
        INT8_ARRAY,
        FLOAT64_ARRAY,
        BOOL_ARRAY,
        STRING,
        STRUCT_ARRAY,
        NESTED_TABLE,
        VECTOR_ITEMS,
        VECTOR_ITEM,
        STRING_VECTOR_ITEMS,
        STRING_VECTOR_STRING;

        /** The scalars of the structs of {@link #STRUCT_ARRAY}: 3 bytes, aligned to 2 */
        private static final List<ScalarType> STRUCT = List.of(ScalarType.UINT16, ScalarType.UINT8);

        /** An empty table, which takes no bytes and is read in place */
        private static final TableDescription EMPTY = new TableDescription(
            LayoutDescription.headerless(OffsetType.UINT32),
            OptionalLong.empty(),
            List.of()
        );

        /** {@return the bytes that each element adds in a table of offsets of {@code offsetType}} */
        int unit(OffsetType offsetType) {
            return switch (this) {
                case FLOAT64_ARRAY -> Double.BYTES;
                case STRUCT_ARRAY -> StructBytes.size(STRUCT);
                // Each item's end
                case VECTOR_ITEMS, STRING_VECTOR_ITEMS -> offsetType.size();
                default -> Byte.BYTES;
            };
        }

        /** {@return the field with {@code length} elements, nesting tables from {@code from}} */
        FieldDescription ofLength(int length, Source from) {
            return switch (this) {
                case INT8_ARRAY -> new ArrayField(ScalarType.INT8, new long[length]);
                case FLOAT64_ARRAY -> new ArrayField(ScalarType.FLOAT64, new long[length]);
                case BOOL_ARRAY -> new BoolArrayField(new boolean[length]);
                case STRING -> new StringField("a".repeat(length));
                case STRUCT_ARRAY -> new StructArrayField(STRUCT, Collections.nCopies(length, List.of(1L, 2L)));
                case NESTED_TABLE -> new TableField(from, tableOfBytes(length), OptionalInt.empty());
                case VECTOR_ITEMS -> new VectorField(Collections.nCopies(length, new NestedTable(from, EMPTY)));
                case VECTOR_ITEM -> new VectorField(List.of(new NestedTable(from, tableOfBytes(length))));
                case STRING_VECTOR_ITEMS -> new StringVectorField(Collections.nCopies(length, ""));
                case STRING_VECTOR_STRING -> new StringVectorField(List.of("a".repeat(length)));
            };
        }

        /** {@return a table of an array of {@code length} bytes} */
        private static TableDescription tableOfBytes(int length) {
            var bytes = new ArrayField(ScalarType.INT8, new long[length]);
            return new TableDescription(EMPTY.layout(), OptionalLong.empty(), List.of(bytes));
        }
    }

    @Property
    void a_complete_builder_writes_the_same_table_wherever_it_is_nested_and_when_written_itself(
        @ForAll("headerlessTables") TableDescription table
    ) {
        var nested = Tables.build(table);

        // Copied into its parent before it's written itself, and from its bytes after
        var beforeWritten = parentOf(nested);
        var written = nested.bytes();
        var afterWritten = parentOf(nested);

        assertArrayEquals(Tables.build(table).bytes(), written);
        assertArrayEquals(beforeWritten, afterWritten);
    }

    private static byte[] parentOf(TableBuilder nested) {
        var parent = new TableBuilder(2);
        parent.setTable(nested);
        parent.setVector(List.of(nested, nested));

        return parent.bytes();
    }

    @Provide
    Arbitrary<TableDescription> headerlessTables() {
        return Descriptions.headerlessTables();
    }

    @Property
    void tables_written_in_place_write_the_bytes_and_throw_the_exceptions_of_nested_builders(
        @ForAll("tablesToWriteInPlace") TableDescription described
    ) {
        var table = Tables.nestedInPlace(described);
        var inPlace = new InPlaceTables();

        var inPlaceBytes = outcome(() -> inPlace.build(table).bytes());
        var fromBuilders = outcome(() -> Tables.build(table).bytes());

        // Both outcomes, so that the property compares exceptions too
        Statistics.collect(fromBuilders.startsWith("java.") ? "exception" : "bytes");
        Statistics.coverage(coverage -> {
            coverage.check("bytes").percentage(percentage -> percentage > 50);
            coverage.check("exception").percentage(percentage -> percentage > 5);
        });

        // Except that a vector whose items' ends and offsets alone make its table too long fails
        // before its items are written, with the length of those rather than of the whole vector
        if (!inPlaceBytes.equals(fromBuilders) && inPlace.failedBeforeItems()) {
            var tooLong = String.format(" bytes, too long for %s offsets", table.layout().offsetType());
            assertTrue(inPlaceBytes.endsWith(tooLong), inPlaceBytes);
            assertTrue(fromBuilders.endsWith(tooLong), fromBuilders);
        } else {
            assertEquals(fromBuilders, inPlaceBytes);
        }
    }

    @Provide
    Arbitrary<TableDescription> tablesToWriteInPlace() {
        // Tables that fit their layout, and their fields in tables of uint8 offsets, which they
        // often make too long, from a field of a nested table or item too
        var tables = Descriptions.nestingTables();
        return Arbitraries.oneOf(tables, tables.map(TableBuilderTest::withUint8Offsets));
    }

    private static TableDescription withUint8Offsets(TableDescription table) {
        var layout = new LayoutDescription(table.layout().sized(), false, OffsetType.UINT8);
        return new TableDescription(layout, OptionalLong.empty(), table.fields());
    }

    /** {@return the table's bytes in hexadecimal, or the exception that building them threw} */
    private static String outcome(Supplier<byte[]> build) {
        try {
            return HexFormat.of().formatHex(build.get());
        } catch (IllegalArgumentException | IllegalStateException e) {
            return e.toString();
        }
    }

    /**
     * Arrays, strings and arrays of structs of 64 bytes or more, and nested tables as long, which
     * grow the builder's buffer, read back and hold the writer's bytes, from builders, from bytes
     * and in place
     */
    @Property(tries = 300)
    void a_table_of_long_arrays_and_strings_reads_back_and_holds_the_bytes_that_a_table_writer_writes(
        @ForAll("anyTables") TableDescription described,
        @ForAll @IntRange(min = 1, max = 64) int times
    ) {
        var table = Descriptions.lengthened(described, times);
        Statistics.collect(longestRun(table) >= 64 ? "a run of 64 bytes or more" : "shorter runs");
        Statistics.coverage(coverage -> coverage.check("a run of 64 bytes or more").percentage(p -> p > 30));

        var bytes = Tables.build(table).bytes();
        assertEquals(table, DescriptionReader.strict(bytes, table.layout()).readTable(table));

        var inPlace = Tables.nestedInPlace(table);
        var written = Tables.write(inPlace);
        assertArrayEquals(written, Tables.build(inPlace).bytes());
        assertArrayEquals(written, new InPlaceTables().build(inPlace).bytes());
    }

    /** {@return the bytes of the table's longest array, string or array of structs, nested ones too} */
    private static long longestRun(TableDescription table) {
        long longest = 0;
        for (var field : table.fields()) {
            longest = Math.max(longest, switch (field) {
                case ArrayField array -> (long) array.values().length * array.type().size();
                case BoolArrayField array -> array.values().length;
                case StringField string -> string.value().getBytes(StandardCharsets.UTF_8).length;
                case StringVectorField vector -> vector.values().stream()
                    .mapToLong(string -> string.getBytes(StandardCharsets.UTF_8).length)
                    .max()
                    .orElse(0);
                case StructArrayField array -> (long) array.items().size() * StructBytes.size(array.fields());
                case TableField nested -> longestRun(nested.table());
                case VectorField vector -> vector.items().stream().mapToLong(item -> longestRun(item.table())).max().orElse(0);
                case ScalarField ignored -> 0;
                case BoolField ignored -> 0;
                case StructField ignored -> 0;
            });
        }

        return longest;
    }

    /**
     * Each root field is set, in place where it can be, and set again without the fault if it
     * throws. The table then holds what a builder whose fills never failed holds only if each
     * failure left the builder as it was: fills that throw, leave a field unset or set one too
     * many, in tables and vectors written in place at any depth, in tables of every offset type,
     * with runs of 64 bytes or more too, tables declared with a field more or fewer than set,
     * tables in place with an alignment declared, or none, and nested builders, copied or kept,
     * in tables in place, where the table nested in them has another layout.
     */
    @Property(tries = 1000)
    void a_fill_that_fails_leaves_the_builder_as_it_was(
        @ForAll("tablesToFail") TableDescription described,
        @ForAll @IntRange(min = -1, max = 1) int extraFields,
        @ForAll FillFaults.Kind fault,
        @ForAll @IntRange(max = 3) int faultAt,
        @ForAll("declaredAlignments") int declaredAlignment,
        @ForAll("mostly") boolean everyTableInPlace
    ) {
        var table = everyTableInPlace ? Tables.nestedInPlace(described) : described;
        var fields = table.fields().size() + extraFields;
        Assume.that(fields >= 0);

        var expected = settings(table, fields, FillFaults.none(), declaredAlignment);
        var actual = settings(table, fields, new FillFaults(fault, faultAt), declaredAlignment);

        Statistics.label("fill").collect(actual.failures() > expected.failures() ? "failed" : "didn't fail");
        var written = expected.outcomes().get(expected.outcomes().size() - 2);
        Statistics.label("table").collect(written.startsWith("java") ? "exception" : "bytes");
        Statistics.label("fill").coverage(coverage -> coverage.check("failed").percentage(p -> p > 10));
        Statistics.label("table").coverage(coverage -> coverage.check("bytes").percentage(p -> p > 30));

        assertEquals(expected.outcomes(), actual.outcomes());
    }

    @Provide
    Arbitrary<TableDescription> tablesToFail() {
        // Tables that fit their layout, with long runs too, and their fields in tables of uint8
        // offsets, which they often make too long, from a field of a nested table or item too
        var tables = Descriptions.nestingTables();
        return Arbitraries.oneOf(
            tables,
            tables.map(table -> Descriptions.lengthened(table, 40)),
            tables.map(TableBuilderTest::withUint8Offsets),
            Descriptions.narrowTables()
        );
    }

    /**
     * What setting each of a table's fields did, "set" or the exception that it threw, set again
     * without faults if it threw, followed by the table's bytes in hexadecimal or the exception
     * that writing them threw, then those of a parent that nests its builder after a byte, which
     * pads it to its alignment, and how many fields threw the first time
     */
    private record Settings(List<String> outcomes, int failures) {}

    @Provide
    Arbitrary<Boolean> mostly() {
        // True three times in four, which leaves fills to fail in most tables
        return Arbitraries.frequency(Tuple.of(3, true), Tuple.of(1, false));
    }

    @Provide
    Arbitrary<Integer> declaredAlignments() {
        // None, or one of the alignments that a table can need
        return Arbitraries.of(0, 1, 2, 4, 8);
    }

    private static Settings settings(TableDescription table, int fields, FillFaults faults, int declaredAlignment) {
        var builder = Tables.createBuilder(table, fields);
        var setters = new InPlaceTables(faults, declaredAlignment);
        var offsetType = table.layout().offsetType();

        var outcomes = new ArrayList<String>();
        var failures = 0;
        for (var field : table.fields()) {
            Supplier<String> set = () -> settingOutcome(() -> setters.setField(builder, field, offsetType));

            var outcome = set.get();
            if (!outcome.equals("set")) {
                failures++;
                outcome = faults.paused(set);
            }
            outcomes.add(outcome);
        }
        outcomes.add(outcome(builder::bytes));
        outcomes.add(outcome(() -> {
            var parent = new TableBuilder(2);
            parent.setUint8((short) 1);
            parent.setTable(builder);
            return parent.bytes();
        }));

        return new Settings(outcomes, failures);
    }

    private static String settingOutcome(Runnable set) {
        try {
            set.run();
            return "set";
        } catch (RuntimeException e) {
            return e.toString();
        }
    }

    /**
     * A string of fewer than 64 chars, which the builder encodes before it knows its length if it
     * has fewer than 32, at the end of a table of bytes, or of one written in place, which it fits
     * or makes too long by up to 200 bytes. A string that doesn't fit throws from its setter, and
     * an empty one takes its place.
     */
    @Property(tries = 500)
    void a_short_string_at_the_end_of_a_table_is_written_if_it_fits_and_otherwise_leaves_the_builder_as_it_was(
        @ForAll("limitedTypes") OffsetType offsetType,
        @ForAll @IntRange(max = 200) int room,
        @ForAll @StringLength(max = 63) String string,
        @ForAll boolean nested
    ) {
        var table = endingIn(offsetType, room, string, nested);
        var empty = endingIn(offsetType, room, "", nested);

        var builder = Tables.createBuilder(table);
        var setters = new InPlaceTables();
        var fits = true;
        for (int i = 0; i < table.fields().size(); i++) {
            try {
                setters.setField(builder, table.fields().get(i), offsetType);
            } catch (IllegalArgumentException exception) {
                var message = String.valueOf(exception.getMessage());
                assertTrue(message.endsWith(String.format(" bytes, too long for %s offsets", offsetType)), message);

                setters.setField(builder, empty.fields().get(i), offsetType);
                fits = false;
            }
        }

        Statistics.collect(fits ? "fits" : "too long");
        Statistics.coverage(coverage -> {
            coverage.check("fits").percentage(p -> p > 10);
            coverage.check("too long").percentage(p -> p > 10);
        });

        // The writer counts the string first, and writes it only if it fits
        assertEquals(fits, !outcome(() -> Tables.write(table)).startsWith("java."));
        assertArrayEquals(Tables.write(fits ? table : empty), builder.bytes());
    }

    /**
     * {@return a table of {@code offsetType} offsets of bytes and then {@code string}, or of a bool
     * and then that table nested in place}, whose bytes leave {@code room} bytes for the string's
     * UTF-8 within the offset type's reach
     */
    private static TableDescription endingIn(OffsetType offsetType, int room, String string, boolean nested) {
        var width = offsetType.size();
        // The offsets, counts and bool besides the bytes and the string's UTF-8
        var others = nested ? 6 * width + 1 : 4 * width;
        var bytes = new ArrayField(ScalarType.INT8, new long[(int) offsetType.maxValue() - others - room]);

        var layout = LayoutDescription.headerless(offsetType);
        var table = new TableDescription(layout, OptionalLong.empty(), List.of(bytes, new StringField(string)));
        if (!nested) {
            return table;
        }

        var nestedTable = new TableField(Source.BUILDER, table, OptionalInt.empty());
        return new TableDescription(layout, OptionalLong.empty(), List.of(new BoolField(true), nestedTable));
    }

    @Example
    void should_pass_on_what_a_fill_throws_and_leave_the_builder_as_it_was() {
        var failure = new IllegalStateException("The fill failed");
        var builder = uint8Before();

        // From the second item, once it and the first were written, with a table nested in each
        var thrown = assertThrows(IllegalStateException.class, () -> builder.setVector(2, 2, (item, index) -> {
            item.setFloat32(index);
            item.setTable(1, pair -> pair.setFloat32(index));
            if (index == 1) {
                throw failure;
            }
        }));
        assertSame(failure, thrown);

        thrown = assertThrows(IllegalStateException.class, () -> builder.setTable(1, table -> {
            table.setFloat32(1);
            throw failure;
        }));
        assertSame(failure, thrown);

        setItems(builder);
        assertArrayEquals(uint8AndItems(), builder.bytes());
    }

    @Example
    void should_reject_an_item_or_a_table_in_it_with_fields_left_to_set_and_leave_the_builder_as_it_was() {
        var builder = uint8Before();

        var exception = assertThrows(IllegalArgumentException.class, () -> builder.setVector(2, 2, (item, index) -> {
            item.setFloat32(index);
            if (index == 0) {
                item.setTable(1, pair -> pair.setFloat32(index));
            }
        }));
        assertEquals("Only 1 of the nested table's 2 fields were set", exception.getMessage());

        exception = assertThrows(IllegalArgumentException.class, () -> builder.setVector(2, 2, (item, index) -> {
            item.setFloat32(index);
            item.setTable(2, pair -> pair.setFloat32(index));
        }));
        assertEquals("Only 1 of the nested table's 2 fields were set", exception.getMessage());

        exception = assertThrows(IllegalArgumentException.class, () -> builder.setTable(1, table -> {}));
        assertEquals("Only 0 of the nested table's 1 fields were set", exception.getMessage());

        setItems(builder);
        assertArrayEquals(uint8AndItems(), builder.bytes());
    }

    @Example
    void should_reject_a_field_past_an_items_count_and_leave_the_builder_as_it_was() {
        var builder = uint8Before();

        var exception = assertThrows(IllegalStateException.class, () -> builder.setVector(1, 1, (item, index) -> {
            item.setFloat32(1);
            item.setFloat32(2);
        }));
        assertEquals("Can't add field 2 to a table of 1", exception.getMessage());

        setItems(builder);
        assertArrayEquals(uint8AndItems(), builder.bytes());
    }

    @Example
    void should_reject_a_vector_whose_items_ends_and_offsets_are_too_long_before_writing_any_item() {
        var layout = TableLayout.builder().offsetType(OffsetType.UINT8).build();

        // The field's offset, then the count and 100 ends, and 2 offsets in each item: 302 bytes
        var builder = new TableBuilder(1, layout);
        var exception = assertThrows(IllegalArgumentException.class, () -> builder.setVector(100, 2, (item, index) -> {
            throw new AssertionError("Item " + index + " was written");
        }));

        var offsets = new TableBuilder(1, layout);
        var expected = assertThrows(IllegalArgumentException.class, () -> offsets.setVector(new byte[100][2]));
        assertEquals("Field 1 makes the table 302 bytes, too long for uint8 offsets", expected.getMessage());
        assertEquals(expected.getMessage(), exception.getMessage());

        assertThrows(IllegalArgumentException.class, () -> builder.setVector(-1, 0, (item, index) -> {}));
        assertThrows(IllegalArgumentException.class, () -> builder.setVector(0, -1, (item, index) -> {}));
        assertThrows(IllegalArgumentException.class, () -> builder.setTable(-1, table -> {}));
        exception = assertThrows(IllegalArgumentException.class, () -> builder.setTable(256, table -> {}));
        assertEquals("A header of 256 fields doesn't fit in uint8 offsets", exception.getMessage());

        builder.setVector(0, 0, (item, index) -> {});
        assertArrayEquals(new byte[] {1, 0}, builder.bytes());
    }

    /**
     * A vector in place whose items make it longer than the table can address is rejected with its
     * whole length once every item is filled, without keeping the items past that: 16,000 items of
     * 51 KB, in a table of uint16 offsets, would take 813 MB
     */
    @Example
    void should_reject_a_vector_in_place_whose_items_make_it_too_long_without_keeping_them() {
        var layout = TableLayout.builder().offsetType(OffsetType.UINT16).build();
        var bytes = new byte[250];
        var filled = new int[1];
        ObjIntConsumer<TableBuilder.Item> fill = (item, index) -> {
            filled[0]++;
            item.setTable(200, table -> {
                for (int i = 0; i < 200; i++) {
                    table.setInt8Array(bytes);
                }
            });
        };

        // An item's bytes, after the field's offset, the vector's count and the item's end
        var one = new TableBuilder(1, layout);
        one.setVector(1, 1, fill);
        var itemLength = one.bytes().length - 3 * Short.BYTES;

        var count = 16_000;
        var builder = new TableBuilder(1, layout);
        filled[0] = 0;
        var exception = assertThrows(IllegalArgumentException.class, () -> builder.setVector(count, 1, fill));
        var length = 2 * Short.BYTES + (long) count * (Short.BYTES + itemLength);
        assertEquals(String.format("Field 1 makes the table %d bytes, too long for uint16 offsets", length), exception.getMessage());
        assertEquals(count, filled[0]);

        builder.setVector(1, 1, fill);
        assertArrayEquals(one.bytes(), builder.bytes());
    }

    /**
     * A vector in place whose first item is far longer than the others takes no room for as many
     * items of the first one's length, which uint32 offsets could address: the first item's 572
     * bytes, of arrays shorter than 64 bytes, which the builder copies as they're set, 4,000,000
     * times would take 2.3 GB, where the vector takes 32 MB
     */
    @Example
    void should_write_a_vector_in_place_whose_first_item_is_far_longer_than_the_others() {
        var count = 4_000_000;
        var bytes = new byte[63];

        var builder = new TableBuilder(1);
        builder.setVector(count, 1, (item, index) -> {
            var arrays = index == 0 ? 8 : 0;
            item.setTable(arrays, table -> {
                for (int i = 0; i < arrays; i++) {
                    table.setInt8Array(bytes);
                }
            });
        });

        var reader = new TableReader(builder.bytes());
        var vector = reader.rootOffset(0);
        assertEquals(count, reader.getVectorLength(vector));
        var first = reader.fieldOffset(reader.getVectorOffset(vector, 0), 0);
        assertArrayEquals(bytes, reader.getInt8Array(reader.fieldOffset(first, 7)));
    }

    /**
     * A builder whose fill is writing a table in it holds that table's fields so far, and only
     * some of its own, so it can't be nested, as it can't be written
     */
    @Example
    void should_reject_nesting_a_builder_while_a_fill_writes_a_table_in_it() {
        var builder = new TableBuilder(2);
        var parent = new TableBuilder(2);
        var message = "The table can't be written while a fill writes a table in it";

        builder.setTable(1, table -> {
            table.setInt8((byte) 7);
            assertEquals(message, assertThrows(IllegalArgumentException.class, () -> parent.setTable(builder)).getMessage());
        });
        builder.setVector(1, 1, (item, index) -> {
            item.setInt8((byte) 8);
            var items = List.of(builder);
            assertEquals(message, assertThrows(IllegalArgumentException.class, () -> parent.setVector(items)).getMessage());
        });

        parent.setTable(builder);
        parent.setVector(List.of(builder));
        var reader = new TableReader(parent.bytes());
        assertArrayEquals(new byte[][] {builder.bytes()}, reader.getVector(reader.rootOffset(1)));
    }

    /**
     * A chain of builders, each nested in the next, with an array in each, writes what a writer
     * writes for the same tables nested in one another, whether each builder is written after the
     * next nests it or not at all, and whatever the array's length
     */
    @Example
    void should_write_a_chain_of_nested_builders_as_a_writer_writes_it() {
        var depth = 2_000;
        for (var length : List.of(0, 63, 100)) {
            var values = new byte[length];
            Arrays.fill(values, (byte) 7);
            var table = builderChain(depth, values, true);

            assertArrayEquals(writtenChain(depth, values), table.bytes(), length + " bytes");
        }
    }

    /**
     * {@return a chain of {@code depth} builders} from its outermost, each of {@code values} and
     * the next, but for the innermost, which holds {@code values} alone, with every third written
     * after the next nests it if {@code writeSome}
     */
    private static TableBuilder builderChain(int depth, byte[] values, boolean writeSome) {
        var table = new TableBuilder(1);
        table.setInt8Array(values);
        for (int i = 0; i < depth; i++) {
            var parent = new TableBuilder(2);
            parent.setInt8Array(values);
            parent.setTable(table);
            if (writeSome && i % 3 == 0) {
                table.bytes();
            }
            table = parent;
        }

        return table;
    }

    /**
     * {@return a chain of {@code depth} tables} from its outermost table, each of {@code values}
     * and the next table, but for the innermost, which holds {@code values} alone
     */
    private static byte[] writtenChain(int depth, byte[] values) {
        var sizer = new TableSizer(2);
        var sized = new long[depth];
        for (int i = 0; i < depth; i++) {
            sizer.addInt8Array(values.length);
            sizer.addTable(1);
            sized[i] = sizer.startTable(i == depth - 1 ? 1 : 2);
        }
        sizer.addInt8Array(values.length);
        for (int i = depth - 1; i >= 0; i--) {
            sizer.endTable(sized[i]);
        }

        var writer = sizer.writer();
        var written = new int[depth];
        for (int i = 0; i < depth; i++) {
            writer.setInt8Array(0, values);
            writer.setTable(1, 1);
            written[i] = writer.startTable(i == depth - 1 ? 1 : 2);
        }
        writer.setInt8Array(0, values);
        for (int i = depth - 1; i >= 0; i--) {
            writer.endTable(written[i]);
        }

        return writer.bytes();
    }

    @Example
    void should_reject_writing_the_builder_within_a_fill() {
        var builder = new TableBuilder(1);

        assertThrows(IllegalStateException.class, () -> builder.setTable(0, table -> builder.bytes()));

        builder.setTable(0, table -> {});
        assertArrayEquals(new byte[] {4, 0, 0, 0}, builder.bytes());
    }

    /** {@return a builder of a uint8 and then a vector} */
    private static TableBuilder uint8Before() {
        var builder = new TableBuilder(2);
        builder.setUint8((short) 1);

        return builder;
    }

    /** Records a vector of two items in place, each a float32 and a table of a float32 */
    private static void setItems(TableBuilder builder) {
        builder.setVector(2, 2, (item, index) -> {
            item.setFloat32(index);
            item.setTable(1, pair -> pair.setFloat32(index + 0.5f));
        });
    }

    /** {@return the bytes of {@link #uint8Before} with the items of {@link #setItems}, from builders} */
    private static byte[] uint8AndItems() {
        var items = new ArrayList<TableBuilder>();
        for (int index = 0; index < 2; index++) {
            var pair = new TableBuilder(1);
            pair.setFloat32(index + 0.5f);

            var item = new TableBuilder(2);
            item.setFloat32(index);
            item.setTable(pair);
            items.add(item);
        }

        var builder = uint8Before();
        builder.setVector(items);
        return builder.bytes();
    }

    @Property
    void a_table_nested_as_a_fresh_builder_a_written_builder_or_its_bytes_writes_the_same_parent(
        @ForAll("anyTables") TableDescription described,
        @ForAll @IntRange(min = 1, max = 64) int times,
        @ForAll @IntRange(max = 7) int before
    ) {
        // Long enough, often, that the parent keeps the builder's table rather than copying it
        var table = Descriptions.lengthened(described, times);
        var bytes = Tables.build(table).bytes();
        // Of the table's offset type when the parent fits in it, and otherwise of uint32 offsets
        var offsetType = table.layout().offsetType();
        if (longestParent(offsetType, before, bytes.length) > offsetType.maxValue()) {
            offsetType = OffsetType.UINT32;
        }
        var layout = TableLayout.builder().offsetType(offsetType).build();

        // A fresh builder is copied from the bytes it has written so far, of any layout, and a
        // written one from its bytes
        var fresh = parentOf(Tables.build(table), before, layout);
        var written = Tables.build(table);
        written.bytes();
        var fromWritten = parentOf(written, before, layout);
        var fromBytes = parentOf(bytes, before, layout);

        assertArrayEquals(fromBytes, fresh);
        assertArrayEquals(fromBytes, fromWritten);

        var reader = new TableReader(fromBytes, layout);
        var nested = reader.rootOffset(1);
        assertEquals(0, nested % 8);
        assertArrayEquals(bytes, Arrays.copyOfRange(fromBytes, nested, nested + bytes.length));
        assertArrayEquals(new byte[][] {bytes, bytes}, reader.getVector(reader.rootOffset(2)));
    }

    @Provide
    Arbitrary<TableDescription> anyTables() {
        return Arbitraries.oneOf(Descriptions.tables(), Descriptions.nestingTables());
    }

    /**
     * {@return a parent of {@code before} bytes in a {@code uint8[]}, the table at alignment 8,
     * and a vector of the table twice}
     */
    private static byte[] parentOf(TableBuilder table, int before, TableLayout layout) {
        var parent = parentBefore(before, layout);
        parent.setTable(table, Long.BYTES);
        parent.setVector(List.of(table, table));

        return parent.bytes();
    }

    private static byte[] parentOf(byte[] table, int before, TableLayout layout) {
        var parent = parentBefore(before, layout);
        parent.setTable(table, Long.BYTES);
        parent.setVector(new byte[][] {table, table});

        return parent.bytes();
    }

    private static TableBuilder parentBefore(int before, TableLayout layout) {
        var parent = new TableBuilder(3, layout);
        parent.setUint8Array(new short[before]);

        return parent;
    }

    /** {@return the most bytes that a parent of offsets of {@code offsetType} takes} */
    private static long longestParent(OffsetType offsetType, int before, int length) {
        long width = offsetType.size();
        var offsets = 3 * width;
        var array = width + before;
        var table = (Long.BYTES - 1) + (long) length;
        var vector = 3 * width + 2L * length;

        return offsets + array + table + vector;
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void a_version_is_written_up_to_the_largest_that_its_slot_holds_and_rejected_beyond(
        @ForAll OffsetType offsetType
    ) {
        var layout = versioned(offsetType);
        var max = offsetType.maxValue();

        // A reader reads a table of any version, whatever its layout's
        var reader = new TableReader(new TableBuilder(0, layout.withVersion(max)).bytes(), layout);
        assertEquals(max, reader.getVersion());

        var exception = assertThrows(IllegalArgumentException.class, () -> layout.withVersion(max + 1));
        assertEquals(String.format("Version %d doesn't fit in a %s slot", max + 1, offsetType), exception.getMessage());
        var options = TableLayout.builder().offsetType(offsetType).version(max + 1);
        assertEquals(exception.getMessage(), assertThrows(IllegalArgumentException.class, options::build).getMessage());
        assertThrows(IllegalArgumentException.class, () -> layout.withVersion(-1));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void an_alignment_other_than_1_2_4_or_8_is_rejected(@ForAll @IntRange(min = -16, max = 64) int alignment) {
        Assume.that(alignment != 1 && alignment != 2 && alignment != 4 && alignment != 8);
        var builder = new TableBuilder(1);

        assertThrows(IllegalArgumentException.class, () -> builder.setTable(new byte[0], alignment));
        assertThrows(IllegalArgumentException.class, () -> builder.setTable(new TableBuilder(0), alignment));
        assertThrows(IllegalArgumentException.class, () -> builder.setStructArray(new byte[0], 1, alignment));
    }

    @Example
    void should_reject_a_struct_size_below_1_or_bytes_that_arent_whole_structs_and_leave_the_builder_as_it_was() {
        var builder = new TableBuilder(1);

        var exception = assertThrows(IllegalArgumentException.class, () -> builder.setStructArray(new byte[5], 2, 1));
        assertEquals("5 bytes aren't a whole number of 2-byte structs", exception.getMessage());
        exception = assertThrows(IllegalArgumentException.class, () -> builder.setStructArray(new byte[4], 0, 1));
        assertEquals("A struct's size must be positive, not 0", exception.getMessage());
        assertThrows(IllegalArgumentException.class, () -> builder.setStructArray(new byte[4], -1, 1));

        builder.setStructArray(new byte[] {1, 2, 3, 4}, 2, 2);
        assertArrayEquals(new byte[] {4, 0, 0, 0, 2, 0, 0, 0, 1, 2, 3, 4}, builder.bytes());
    }

    @Example
    void should_count_structs_and_pad_so_that_they_start_at_a_multiple_of_their_alignment() {
        var builder = new TableBuilder(2);
        builder.setUint8((short) 7);
        builder.setStructArray(new byte[16], 8, 8);

        // The count goes at 12, after the uint8 at 8 and 3 bytes of padding, so that the structs
        // start at 16
        var reader = new TableReader(builder.bytes());
        assertEquals(12, reader.rootOffset(1));
        assertEquals(2, reader.getUint32(12));
        assertEquals(16, reader.getStructArray(12, 8).remaining());
    }

    @Example
    void should_write_a_struct_unpadded() {
        var builder = new TableBuilder(2);
        builder.setUint8((short) 7);
        builder.setStruct(new byte[] {1, 2, 3});

        assertArrayEquals(new byte[] {8, 0, 0, 0, 9, 0, 0, 0, 7, 1, 2, 3}, builder.bytes());
    }

    @Example
    void should_pad_a_builder_to_the_alignment_of_its_arrays_of_structs() {
        var nested = new TableBuilder(1);
        nested.setStructArray(new byte[9], 9, 8);

        var parent = new TableBuilder(2);
        parent.setUint8((short) 1);
        parent.setTable(nested);

        // After the uint8 at 8, padded to 16
        assertEquals(16, new TableReader(parent.bytes()).rootOffset(1));
    }

    @Example
    void should_reject_a_field_beyond_the_number_the_table_holds() {
        var builder = new TableBuilder(1);
        builder.setUint8((short) 1);

        assertThrows(IllegalStateException.class, () -> builder.setUint8((short) 2));
        assertArrayEquals(new byte[] {4, 0, 0, 0, 1}, builder.bytes());
    }

    @Property
    void should_reject_writing_before_every_field_is_set(@ForAll @IntRange(max = 4) int set) {
        var builder = new TableBuilder(set + 1);
        for (int i = 0; i < set; i++) {
            builder.setFloat64(i);
        }

        var exception = assertThrows(IllegalStateException.class, builder::bytes);
        assertEquals(
            String.format("Only %d of the table's %d fields were set", set, set + 1),
            exception.getMessage()
        );
    }

    @Example
    void should_reject_setting_a_field_after_writing() {
        var builder = new TableBuilder(0);
        builder.bytes();

        assertThrows(IllegalStateException.class, () -> builder.setInt8((byte) 1));
    }

    @Example
    void should_write_once_and_return_the_same_bytes() {
        var builder = new TableBuilder(1);
        builder.setString("once");

        assertSame(builder.bytes(), builder.bytes());
    }

    @Example
    void should_write_a_lone_surrogate_as_the_replacement_character() {
        var builder = new TableBuilder(1);
        builder.setString("a\uD800b\uDC00\uD83D\uDE00");

        var reader = new TableReader(builder.bytes());
        assertEquals("a\uFFFDb\uFFFD\uD83D\uDE00", reader.getString(reader.rootOffset(0)));
    }

    @Property
    void should_reject_a_header_longer_than_the_offsets_address(
        @ForAll("limitedTypes") OffsetType offsetType,
        @ForAll boolean sized
    ) {
        var layout = TableLayout.builder().sized(sized).offsetType(offsetType).build();
        var fields = (int) (offsetType.maxValue() / offsetType.size()) - (sized ? 1 : 0);

        assertDoesNotThrow(() -> new TableBuilder(fields, layout));
        var exception = assertThrows(IllegalArgumentException.class, () -> new TableBuilder(fields + 1, layout));
        assertEquals(
            String.format("A header of %d fields doesn't fit in %s offsets", fields + 1, offsetType),
            exception.getMessage()
        );
    }

    @Provide
    Arbitrary<OffsetType> limitedTypes() {
        return Arbitraries.of(OffsetType.UINT8, OffsetType.UINT16);
    }

    @Example
    void should_reject_a_table_of_uint32_offsets_longer_than_a_java_array_before_allocating_it() {
        // One mebibyte, repeated past 2 GiB
        var item = new byte[1 << 20];
        var vector = new byte[2048][];
        Arrays.fill(vector, item);

        var builder = new TableBuilder(1);
        assertThrows(IllegalArgumentException.class, () -> builder.setVector(vector));

        builder.setVector(new byte[][] {{1}});
        var reader = new TableReader(builder.bytes());
        assertArrayEquals(new byte[][] {{1}}, reader.getVector(reader.rootOffset(0)));
    }

    @Example
    void should_pad_a_builder_without_arrays_by_nothing() {
        var nested = new TableBuilder(1);
        nested.setFloat64(1.5);

        var parent = new TableBuilder(2);
        parent.setUint8((short) 1);
        parent.setTable(nested);

        assertEquals(2 * Integer.BYTES + 1, new TableReader(parent.bytes()).rootOffset(1));
    }

    @Example
    void should_reject_a_builder_with_fields_left_to_set_and_leave_the_table_as_it_was() {
        var nested = new TableBuilder(2);
        nested.setUint8((short) 1);

        var parent = new TableBuilder(2);
        var exception = assertThrows(IllegalArgumentException.class, () -> parent.setTable(nested));
        assertEquals("Only 1 of the nested table's 2 fields were set", exception.getMessage());
        assertThrows(IllegalArgumentException.class, () -> parent.setVector(List.of(nested)));

        nested.setUint8((short) 2);
        parent.setTable(nested);
        parent.setVector(List.of(nested));

        var reader = new TableReader(parent.bytes());
        var table = reader.rootOffset(0);
        assertEquals(2, reader.getUint8(reader.fieldOffset(table, 1)));
        assertArrayEquals(new byte[][] {nested.bytes()}, reader.getVector(reader.rootOffset(1)));
    }

    @Example
    void should_write_a_vector_as_it_was_set() {
        var items = new ArrayList<TableBuilder>();
        items.add(new TableBuilder(0));

        var parent = new TableBuilder(1);
        parent.setVector(items);
        items.add(new TableBuilder(0));

        var reader = new TableReader(parent.bytes());
        assertEquals(1, reader.getVectorOffsets(reader.rootOffset(0)).length);
    }

    /**
     * Each setter copies what it's given, so changing an array, a struct's bytes, a nested table's
     * bytes, a vector or a list once its setter returns, or resetting a nested builder, changes
     * nothing in the table
     */
    @Example
    void should_copy_each_value_when_its_set() {
        var values = new SetValues();
        var builder = new TableBuilder(SetValues.FIELDS);
        values.setOn(builder);
        values.change();

        var unchanged = new TableBuilder(SetValues.FIELDS);
        new SetValues().setOn(unchanged);
        assertArrayEquals(unchanged.bytes(), builder.bytes());
    }

    /** A value for each setter that takes an array, a list or a builder, which can change after it */
    private static final class SetValues {
        static final int FIELDS = 17;

        final byte[] int8 = {1, -2};
        final short[] uint8 = {1, 255};
        final short[] int16 = {1, -2};
        final int[] uint16 = {1, 65_535};
        final int[] int32 = {1, -2};
        final long[] uint32 = {1, 4_294_967_295L};
        final long[] int64 = {1, -2};
        final float[] float32 = {1.5f, -2};
        final double[] float64 = {1.5, -2};
        final boolean[] bools = {true, false};
        final byte[] struct = {1, 2, 3};
        final byte[] structs = {1, 2, 3, 4};
        /** A table of one uint8, 7 */
        final byte[] table = {4, 0, 0, 0, 7};
        final byte[][] tables = {{4, 0, 0, 0, 8}};
        final TableBuilder nested = new TableBuilder(1);
        final List<TableBuilder> builders = new ArrayList<>();
        final List<String> strings = new ArrayList<>(List.of("a", "bc"));

        SetValues() {
            nested.setUint8((short) 9);
            builders.add(nested);
        }

        void setOn(TableBuilder builder) {
            builder.setInt8Array(int8);
            builder.setUint8Array(uint8);
            builder.setInt16Array(int16);
            builder.setUint16Array(uint16);
            builder.setInt32Array(int32);
            builder.setUint32Array(uint32);
            builder.setInt64Array(int64);
            builder.setFloat32Array(float32);
            builder.setFloat64Array(float64);
            builder.setBoolArray(bools);
            builder.setStruct(struct);
            builder.setStructArray(structs, 2, 2);
            builder.setTable(table);
            builder.setVector(tables);
            builder.setTable(nested);
            builder.setVector(builders);
            builder.setStringVector(strings);
        }

        void change() {
            int8[0] = 9;
            uint8[0] = 9;
            int16[0] = 9;
            uint16[0] = 9;
            int32[0] = 9;
            uint32[0] = 9;
            int64[0] = 9;
            float32[0] = 9;
            float64[0] = 9;
            bools[0] = false;
            struct[0] = 9;
            structs[0] = 9;
            table[4] = 9;
            tables[0][4] = 9;
            tables[0] = new byte[0];
            nested.reset(1);
            nested.setUint8((short) 1);
            builders.add(new TableBuilder(0));
            strings.set(0, "z");
            strings.add("y");
        }
    }

    /**
     * The table that {@code finish()} views, that {@code writeTo()} writes and that {@code bytes()}
     * copies is the same, in either order, with nested builders' tables kept in it too, and the
     * view is read-only, little-endian and holds the table alone
     */
    @Property
    void finish_write_to_and_bytes_give_the_same_table(
        @ForAll("anyTables") TableDescription described,
        @ForAll @IntRange(min = 1, max = 64) int times
    ) throws IOException {
        var table = Descriptions.lengthened(described, times);
        var builder = Tables.build(table);

        var view = builder.finish();
        var out = new ByteArrayOutputStream();
        builder.writeTo(out);
        var bytes = builder.bytes();

        assertArrayEquals(bytes, out.toByteArray());
        assertTrue(view.isReadOnly());
        assertEquals(ByteOrder.LITTLE_ENDIAN, view.order());
        assertEquals(0, view.position());
        assertEquals(bytes.length, view.capacity());

        var viewed = new byte[view.remaining()];
        view.get(viewed);
        assertArrayEquals(bytes, viewed);
        assertArrayEquals(bytes, bytesOf(builder.finish()));

        var copiedFirst = Tables.build(table);
        assertArrayEquals(bytes, copiedFirst.bytes());
        assertArrayEquals(bytes, bytesOf(copiedFirst.finish()));
    }

    /** What's done with a nested builder once its parent has set it */
    enum NestedUse {
        /** Reset, and another table, of an array longer than it keeps, written in it */
        RESET,
        FINISH,
        WRITE_TO,
        BYTES;

        private static final byte[] OTHER_VALUES = filled(300, (byte) 0x5a);

        void apply(TableBuilder nested) {
            switch (this) {
                case RESET -> {
                    nested.reset(1);
                    nested.setInt8Array(OTHER_VALUES);
                }
                case FINISH -> nested.finish();
                case WRITE_TO -> {
                    try {
                        nested.writeTo(OutputStream.nullOutputStream());
                    } catch (IOException e) {
                        throw new UncheckedIOException(e);
                    }
                }
                case BYTES -> nested.bytes();
            }
        }
    }

    /**
     * A parent holds each nested builder's table as it was when the parent set it, whether it
     * copied the table or kept it, at any depth, whatever is done with the builder after: reset
     * and another table written in it, its table viewed, written or copied
     */
    @Property(tries = 500)
    void a_parent_holds_each_nested_table_as_it_was_set_whatever_its_builder_does_after(
        @ForAll("nestingTables") TableDescription described,
        @ForAll @IntRange(min = 1, max = 64) int times,
        @ForAll NestedUse use
    ) {
        var table = Descriptions.lengthened(described, times);
        var longest = new int[1];
        var expected = Tables.build(table, nested -> longest[0] = Math.max(longest[0], nested.bytes().length)).bytes();
        Statistics.collect(longest[0] >= 512 ? "a nested table kept" : "nested tables copied");
        Statistics.coverage(coverage -> coverage.check("a nested table kept").percentage(p -> p > 30));

        var nested = new ArrayList<TableBuilder>();
        var builder = Tables.build(table, nested::add);
        for (var each : nested) {
            use.apply(each);
        }

        assertArrayEquals(expected, builder.bytes());
    }

    @Provide
    Arbitrary<TableDescription> nestingTables() {
        return Descriptions.nestingTables();
    }

    /**
     * A builder writes the tables that it keeps into its own buffer when that has room for them,
     * as a new builder's {@code finish()} does, and again after a reset, in the same buffer
     */
    @Property
    void a_builder_with_room_writes_the_tables_that_it_keeps_into_its_own_buffer(
        @ForAll("nestingTables") TableDescription described,
        @ForAll @IntRange(min = 1, max = 64) int times
    ) {
        var table = Descriptions.lengthened(described, times);
        var expected = Tables.build(table).bytes();
        var fields = table.fields().size();
        var builder = TableBuilder.withCapacity(fields, table.writtenLayout(), 2 * expected.length);

        for (int i = 0; i < 2; i++) {
            builder.reset(fields, table.writtenLayout());
            for (var field : table.fields()) {
                Tables.setField(builder, field);
            }

            assertArrayEquals(expected, bytesOf(builder.finish()), "table " + i);
            assertArrayEquals(expected, bytesOf(builder.finish()), "table " + i + " again");
        }
    }

    /**
     * A builder whose table a parent keeps writes its next table, after a reset, as a new builder
     * does, and the parent's table stays as it was set
     */
    @Example
    void should_write_the_next_table_of_a_builder_whose_table_is_kept_in_a_buffer_of_its_own() {
        var nested = new TableBuilder(1);
        nested.setInt8Array(filled(600, (byte) 1));
        var parent = new TableBuilder(2);
        parent.setTable(nested);
        parent.setVector(List.of(nested, nested));

        nested.reset(1);
        nested.setInt8Array(filled(600, (byte) 2));
        var next = new TableBuilder(1);
        next.setInt8Array(filled(600, (byte) 2));

        assertArrayEquals(next.bytes(), nested.bytes());
        var table = parentWritten(filled(600, (byte) 1));
        assertArrayEquals(table, parent.bytes());
        assertArrayEquals(table, bytesOf(parent.finish()));
    }

    /** {@return a parent of a table of {@code values} and a vector of it twice}, written by a writer */
    private static byte[] parentWritten(byte[] values) {
        var sizer = new TableSizer(2);
        sizer.addTable(1);
        addTableOf(sizer, values);
        sizer.addVector(2);
        addTableOf(sizer, values);
        addTableOf(sizer, values);

        var writer = sizer.writer();
        writer.setTable(0, 1);
        writeTableOf(writer, values);
        var vector = writer.setVector(1, 2);
        for (int i = 0; i < 2; i++) {
            writeTableOf(writer, values);
            writer.setItemEnd(vector, i);
        }

        return writer.bytes();
    }

    private static void addTableOf(TableSizer sizer, byte[] values) {
        var table = sizer.startTable(1);
        sizer.addInt8Array(values.length);
        sizer.endTable(table);
    }

    private static void writeTableOf(TableWriter writer, byte[] values) {
        var table = writer.startTable(1);
        writer.setInt8Array(0, values);
        writer.endTable(table);
    }

    /**
     * A chain of builders, each kept in the next, deeper than a small thread stack holds if each
     * were written from within the next, writes what a writer writes, with each table written
     * into the outermost once
     */
    @Example
    void should_write_a_chain_of_nested_builders_deeper_than_the_stack_allows_as_a_writer_writes_it()
        throws Exception {
        var depth = 50_000;
        var values = filled(20, (byte) 3);
        var table = builderChain(depth, values, false);

        var bytes = new FutureTask<>(table::bytes);
        var view = new FutureTask<>(() -> bytesOf(table.finish()));
        new Thread(null, () -> {
            bytes.run();
            view.run();
        }, "chain", 256 * 1024).start();

        var written = writtenChain(depth, values);
        assertArrayEquals(written, bytes.get());
        assertArrayEquals(written, view.get());
    }

    /**
     * A table in place that keeps a nested builder's table, and is then moved by its padding,
     * moves the kept table with it, as a table in place with its alignment declared writes it
     */
    @Example
    void should_move_a_kept_table_with_the_table_in_place_that_holds_it() {
        var nested = new TableBuilder(1);
        nested.setInt8Array(filled(600, (byte) 4));
        var longs = new long[] {1, -2};

        var moved = new TableBuilder(3);
        var declared = new TableBuilder(3);
        for (var builder : List.of(moved, declared)) {
            builder.setUint8((short) 1);
            builder.setTable(nested);
        }
        moved.setTable(3, table -> {
            table.setUint8((short) 2);
            table.setTable(nested);
            table.setInt64Array(longs);
        });
        declared.setTable(3, Long.BYTES, table -> {
            table.setUint8((short) 2);
            table.setTable(nested);
            table.setInt64Array(longs);
        });

        var inner = new TableBuilder(3);
        inner.setUint8((short) 2);
        inner.setTable(nested);
        inner.setInt64Array(longs);
        var fromBuilder = new TableBuilder(3);
        fromBuilder.setUint8((short) 1);
        fromBuilder.setTable(nested);
        fromBuilder.setTable(inner);

        assertArrayEquals(fromBuilder.bytes(), declared.bytes());
        assertArrayEquals(fromBuilder.bytes(), moved.bytes());
    }

    /**
     * A vector in place whose items keep nested builders' tables, and make it too long, is rejected
     * with its whole length, and leaves the builder as it was, as items that copied them would
     */
    @Example
    void should_reject_a_vector_in_place_whose_items_keep_tables_too_long_for_it_and_leave_the_builder_as_it_was() {
        var layout = TableLayout.builder().offsetType(OffsetType.UINT16).build();
        var nested = new TableBuilder(1, layout);
        nested.setInt8Array(filled(600, (byte) 5));
        var nestedBytes = nested.bytes();

        var keeping = new TableBuilder(2, layout);
        var copying = new TableBuilder(2, layout);
        var keepingFailure = assertThrows(
            IllegalArgumentException.class,
            () -> keeping.setVector(120, 1, (item, i) -> item.setTable(nested))
        );
        var copyingFailure = assertThrows(
            IllegalArgumentException.class,
            () -> copying.setVector(120, 1, (item, i) -> item.setTable(nestedBytes, 1))
        );
        assertEquals(copyingFailure.getMessage(), keepingFailure.getMessage());

        for (var builder : List.of(keeping, copying)) {
            builder.setVector(2, 1, (item, i) -> item.setTable(nested));
            builder.setUint8((short) 6);
        }
        assertArrayEquals(copying.bytes(), keeping.bytes());
    }

    private static byte[] filled(int length, byte value) {
        var bytes = new byte[length];
        Arrays.fill(bytes, value);

        return bytes;
    }

    private static byte[] bytesOf(ByteBuffer view) {
        var bytes = new byte[view.remaining()];
        view.get(bytes);

        return bytes;
    }

    @Example
    void should_reject_finishing_a_table_with_fields_left_to_set_or_while_a_fill_writes_a_table_in_it() {
        var builder = new TableBuilder(2);
        builder.setUint8((short) 1);

        var message = "Only 1 of the table's 2 fields were set";
        assertEquals(message, assertThrows(IllegalStateException.class, builder::finish).getMessage());
        assertEquals(
            message,
            assertThrows(IllegalStateException.class, () -> builder.writeTo(OutputStream.nullOutputStream())).getMessage()
        );

        var writing = "The table can't be written while a fill writes a table in it";
        builder.setTable(0, table -> {
            assertEquals(writing, assertThrows(IllegalStateException.class, builder::finish).getMessage());
            var stream = OutputStream.nullOutputStream();
            assertEquals(writing, assertThrows(IllegalStateException.class, () -> builder.writeTo(stream)).getMessage());
        });
        assertArrayEquals(new byte[] {8, 0, 0, 0, 9, 0, 0, 0, 1}, bytesOf(builder.finish()));
    }

    /** How far a builder got with a table before it was reset */
    enum Stage {
        WRITTEN,
        COMPLETE,
        INCOMPLETE,
        FAILED
    }

    /**
     * A builder reset after a table, written, complete, incomplete or after a fill failed, writes
     * the next table, of any layout, as a new builder does, into a buffer that held other bytes,
     * and the bytes that it wrote before stay the caller's
     */
    @Property
    void a_reset_builder_writes_the_next_table_as_a_new_builder_does(
        @ForAll("anyTables") TableDescription first,
        @ForAll("anyTables") TableDescription next,
        @ForAll Stage stage
    ) {
        var builder = Tables.createBuilder(first);
        var fields = first.fields();
        var set = stage == Stage.WRITTEN || stage == Stage.COMPLETE ? fields.size() : Math.max(0, fields.size() - 1);
        var setters = new InPlaceTables();
        for (var field : fields.subList(0, set)) {
            setters.setField(builder, field, first.layout().offsetType());
        }

        var written = stage == Stage.WRITTEN ? builder.bytes() : new byte[0];
        var copy = written.clone();
        if (stage == Stage.FAILED) {
            assertThrows(RuntimeException.class, () -> builder.setTable(1, table -> {
                table.setUint8((short) 1);
                throw new FillFaults.FillFailure();
            }));
        }

        builder.reset(next.fields().size(), next.writtenLayout());
        for (var field : next.fields()) {
            setters.setField(builder, field, next.layout().offsetType());
        }

        assertArrayEquals(Tables.build(next).bytes(), builder.bytes());
        assertArrayEquals(copy, written);
    }

    @Example
    void a_reset_that_fails_leaves_the_builder_as_it_was() {
        var builder = new TableBuilder(2);
        builder.setUint8((short) 1);

        var exception = assertThrows(IllegalArgumentException.class, () -> builder.reset(-1));
        assertEquals("A table can't hold -1 fields", exception.getMessage());
        var narrow = TableLayout.builder().offsetType(OffsetType.UINT8).build();
        assertThrows(IllegalArgumentException.class, () -> builder.reset(256, narrow));

        builder.setUint8((short) 2);
        assertArrayEquals(new byte[] {8, 0, 0, 0, 9, 0, 0, 0, 1, 2}, builder.bytes());
    }

    @Example
    void should_reject_resetting_the_builder_within_a_fill_and_leave_it_as_it_was() {
        var builder = new TableBuilder(1);

        var exception = assertThrows(IllegalStateException.class, () -> builder.setTable(1, table -> {
            table.setUint8((short) 1);
            builder.reset(1);
        }));
        assertEquals("The builder can't be reset while a fill writes a table in it", exception.getMessage());

        builder.setTable(1, table -> table.setUint8((short) 2));
        assertArrayEquals(new byte[] {4, 0, 0, 0, 4, 0, 0, 0, 2}, builder.bytes());
    }

    @Example
    void should_write_a_new_array_after_a_reset() {
        var builder = new TableBuilder(1);
        builder.setUint8((short) 1);
        var first = builder.bytes();

        builder.reset(1);
        builder.setUint8((short) 2);

        assertNotSame(first, builder.bytes());
        assertArrayEquals(new byte[] {4, 0, 0, 0, 1}, first);
        assertArrayEquals(new byte[] {4, 0, 0, 0, 2}, builder.bytes());
    }

    @Property
    void a_builder_of_any_capacity_writes_the_same_table(
        @ForAll("anyTables") TableDescription table,
        @ForAll @IntRange(max = 1 << 16) int capacity
    ) {
        var builder = TableBuilder.withCapacity(table.fields().size(), table.writtenLayout(), capacity);
        var setters = new InPlaceTables();
        for (var field : table.fields()) {
            setters.setField(builder, field, table.layout().offsetType());
        }

        assertArrayEquals(Tables.build(table).bytes(), builder.bytes());
    }

    @Example
    void should_reject_a_negative_capacity() {
        var exception = assertThrows(
            IllegalArgumentException.class,
            () -> TableBuilder.withCapacity(1, TableLayout.DEFAULT, -1)
        );
        assertEquals("A capacity must not be negative, not -1", exception.getMessage());
    }

    /**
     * A table written in place with an alignment declared writes what a builder nested at that
     * alignment writes, or at its own if its fields need more, and throws what that throws, at
     * any depth
     */
    @Property
    void a_table_in_place_with_an_alignment_declared_writes_what_a_builder_nested_at_it_or_its_own_writes(
        @ForAll("tablesToWriteInPlace") TableDescription described,
        @ForAll("alignments") int declared
    ) {
        var table = Tables.nestedInPlace(described);
        var inPlace = new InPlaceTables(FillFaults.none(), declared);

        var inPlaceBytes = outcome(() -> inPlace.build(table).bytes());
        var fromBuilders = outcome(() -> Tables.build(alignedAtLeast(table, declared)).bytes());

        // As for tables in place without an alignment declared
        if (!inPlaceBytes.equals(fromBuilders) && inPlace.failedBeforeItems()) {
            var tooLong = String.format(" bytes, too long for %s offsets", table.layout().offsetType());
            assertTrue(inPlaceBytes.endsWith(tooLong), inPlaceBytes);
            assertTrue(fromBuilders.endsWith(tooLong), fromBuilders);
        } else {
            assertEquals(fromBuilders, inPlaceBytes);
        }
    }

    @Provide
    Arbitrary<Integer> alignments() {
        return Arbitraries.of(1, 2, 4, 8);
    }

    /**
     * {@return the table with each nested table that {@link InPlaceTables} writes in place given
     * an alignment}: {@code alignment}, or its own if that's larger
     */
    private static TableDescription alignedAtLeast(TableDescription table, int alignment) {
        var offsetType = table.layout().offsetType();
        var fields = table.fields().stream().map(field -> alignedAtLeast(field, alignment, offsetType)).toList();

        return new TableDescription(table.layout(), table.version(), fields);
    }

    private static FieldDescription alignedAtLeast(FieldDescription field, int alignment, OffsetType offsetType) {
        return switch (field) {
            case TableField nested when InPlaceTables.writesInPlace(nested, offsetType) -> {
                var aligned = alignedAtLeast(nested.table(), alignment);
                var own = Tables.alignmentOf(new TableField(nested.from(), aligned, OptionalInt.empty()));
                yield new TableField(nested.from(), aligned, OptionalInt.of(Math.max(alignment, own)));
            }
            case VectorField vector when InPlaceTables.writesInPlace(vector, offsetType) ->
                new VectorField(vector.items().stream()
                    .map(item -> new NestedTable(item.from(), alignedAtLeast(item.table(), alignment)))
                    .toList());
            default -> field;
        };
    }

    @Example
    void should_pad_a_table_in_place_to_the_alignment_declared_for_it_or_to_its_own_if_larger() {
        for (var declared : new int[] {1, 2, 4, 8}) {
            var builder = new TableBuilder(2);
            builder.setUint8((short) 1);
            builder.setTable(1, declared, table -> table.setInt32Array(new int[] {7}));

            // After the uint8 at 8, padded to the declared alignment or the int32 array's 4
            var reader = new TableReader(builder.bytes());
            var table = reader.rootOffset(1);
            assertEquals(declared == 8 ? 16 : 12, table, "declared " + declared);
            assertArrayEquals(new int[] {7}, reader.getInt32Array(reader.fieldOffset(table, 0)));
        }
    }

    private static TableLayout versioned(OffsetType offsetType) {
        return TableLayout.builder().version(0).offsetType(offsetType).build();
    }
}
