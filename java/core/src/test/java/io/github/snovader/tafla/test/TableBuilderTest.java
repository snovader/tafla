package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import net.jqwik.api.statistics.*;

import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

public class TableBuilderTest {

    // Tables of up to 64 KiB, so fewer of them
    @Property(tries = 250)
    void a_field_too_long_for_the_offset_type_throws_from_its_setter_and_leaves_the_builder_as_it_was(
        @ForAll("narrowTables") TableDescription table,
        @ForAll GrowingField growing,
        @ForAll Source from,
        @ForAll @IntRange(min = 1, max = 100) int excess
    ) {
        var offsetType = table.layout().offsetType();
        var max = offsetType.maxValue();
        Assume.that(Descriptions.maxLength(table.withField(growing.ofLength(0, from))) <= max);

        // The longest field that fits, and one longer by `excess` elements
        var empty = Tables.build(table.withField(growing.ofLength(0, from))).bytes();
        var longest = (int) (max - empty.length) / growing.unit(offsetType);
        var fits = growing.ofLength(longest, from);
        var tooLong = growing.ofLength(longest + excess, from);

        var builder = Tables.createBuilder(table.withField(fits));
        for (var field : table.fields()) {
            Tables.setField(builder, field);
        }

        var exception = assertThrows(IllegalArgumentException.class, () -> Tables.setField(builder, tooLong));
        var message = String.valueOf(exception.getMessage());
        assertTrue(message.endsWith(String.format(" bytes, too long for %s offsets", offsetType)), message);
        Tables.setField(builder, fits);

        // The longest table reads back, and the rejected field left no trace in it
        var longestTable = table.withField(fits);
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

        // Written straight into its parent, before it's written itself, and then copied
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
    void tables_recorded_in_place_write_the_bytes_and_throw_the_exceptions_of_nested_builders(
        @ForAll("tablesToRecordInPlace") TableDescription described
    ) {
        var table = Tables.nestedInPlace(described);
        var inPlace = new InPlaceTables();

        var recorded = outcome(() -> inPlace.build(table).bytes());
        var fromBuilders = outcome(() -> Tables.build(table).bytes());

        // Both outcomes, so that the property compares exceptions too
        Statistics.collect(fromBuilders.matches("\\p{XDigit}*") ? "bytes" : "exception");
        Statistics.coverage(coverage -> {
            coverage.check("bytes").percentage(percentage -> percentage > 50);
            coverage.check("exception").percentage(percentage -> percentage > 5);
        });

        // Except that a vector whose items' ends and offsets alone make its table too long fails
        // before its items are recorded, with the length of those rather than of the whole vector
        if (!recorded.equals(fromBuilders) && inPlace.failedBeforeItems()) {
            var tooLong = String.format(" bytes, too long for %s offsets", table.layout().offsetType());
            assertTrue(recorded.endsWith(tooLong), recorded);
            assertTrue(fromBuilders.endsWith(tooLong), fromBuilders);
        } else {
            assertEquals(fromBuilders, recorded);
        }
    }

    @Provide
    Arbitrary<TableDescription> tablesToRecordInPlace() {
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
     * Each root field is set, in place where it can be, and set again without the fault if it
     * throws. The table then holds what a builder whose fills never failed holds only if each
     * failure left the builder as it was: fills that throw, leave a field unset or set one too
     * many, in tables and vectors recorded in place at any depth, in tables of every offset type,
     * with long arrays and strings too, and tables declared with a field more or fewer than set.
     *
     * <p>Setting the field again would restore what its failure left of the field's own, such as
     * the alignment that it raised, so the fields are also set once, each that throws, a field too
     * long included, set absent in its stead. The table, and the parent that pads it to its
     * alignment, then hold what a builder that set those fields absent and never called their
     * setters holds.</p>
     */
    @Property(tries = 1000)
    void a_fill_that_fails_leaves_the_builder_as_it_was(
        @ForAll("tablesToFail") TableDescription described,
        @ForAll @IntRange(min = -1, max = 1) int extraFields,
        @ForAll FillFaults.Kind fault,
        @ForAll @IntRange(max = 3) int faultAt
    ) {
        var table = Tables.nestedInPlace(described);
        var fields = table.fields().size() + extraFields;
        Assume.that(fields >= 0);

        var expected = settings(table, fields, FillFaults.none(), Retry.AGAIN, Set.of());
        var actual = settings(table, fields, new FillFaults(fault, faultAt), Retry.AGAIN, Set.of());
        var failedOnce = settings(table, fields, new FillFaults(fault, faultAt), Retry.ABSENT, Set.of());
        var neverCalled = settings(table, fields, FillFaults.none(), Retry.ABSENT, failedOnce.failed());

        var failed = actual.failed().size() > expected.failed().size();
        Statistics.label("fill").collect(failed ? "failed" : "didn't fail");
        var written = expected.outcomes().get(expected.outcomes().size() - 2);
        Statistics.label("table").collect(written.startsWith("java") ? "exception" : "bytes");
        Statistics.label("fill").coverage(coverage -> coverage.check("failed").percentage(p -> p > 10));
        Statistics.label("table").coverage(coverage -> coverage.check("bytes").percentage(p -> p > 30));

        assertEquals(expected.outcomes(), actual.outcomes());
        assertEquals(neverCalled.outcomes(), failedOnce.outcomes());
    }

    @Provide
    Arbitrary<TableDescription> tablesToFail() {
        // Tables that fit their layout, with long arrays and strings too, and their fields in
        // tables of uint8 offsets, which they often make too long, from a field of a nested table
        // or item too
        var tables = Descriptions.nestingTables();
        return Arbitraries.oneOf(
            tables,
            tables.map(table -> Descriptions.lengthened(table, 40)),
            tables.map(TableBuilderTest::withUint8Offsets),
            Descriptions.narrowTables()
        );
    }

    /** What a field whose setter throws is followed by */
    private enum Retry {
        /** The setter again, without faults */
        AGAIN,
        /** An absent field in its stead */
        ABSENT
    }

    /**
     * What setting each of a table's fields did, "set" or the exception that it threw, then what
     * {@link Retry} did if it threw, followed by the table's bytes in hexadecimal or the exception
     * that writing them threw, then those of a parent that nests its builder after a byte, which
     * pads it to its alignment, and the indexes of the fields that threw the first time
     */
    private record Settings(List<String> outcomes, Set<Integer> failed) {}

    /** {@return the {@link Settings} of the table's fields}, those {@code absent} set absent */
    private static Settings settings(
        TableDescription table,
        int fields,
        FillFaults faults,
        Retry retry,
        Set<Integer> absent
    ) {
        var builder = Tables.createBuilder(table, fields);
        var setters = new InPlaceTables(faults);
        var offsetType = table.layout().offsetType();

        var outcomes = new ArrayList<String>();
        var failed = new HashSet<Integer>();
        for (int i = 0; i < table.fields().size(); i++) {
            var field = table.fields().get(i);
            Supplier<String> set = () -> settingOutcome(() -> setters.setField(builder, field, offsetType));
            Supplier<String> setAbsent = () -> "absent: " + settingOutcome(builder::setAbsent);

            if (absent.contains(i)) {
                outcomes.add(setAbsent.get());
                continue;
            }

            var outcome = set.get();
            if (!outcome.equals("set")) {
                failed.add(i);
                outcome = switch (retry) {
                    case AGAIN -> faults.paused(set);
                    case ABSENT -> setAbsent.get();
                };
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

        return new Settings(outcomes, failed);
    }

    private static String settingOutcome(Runnable set) {
        try {
            set.run();
            return "set";
        } catch (RuntimeException e) {
            return e.toString();
        }
    }

    @Example
    void should_pass_on_what_a_fill_throws_and_leave_the_builder_as_it_was() {
        var failure = new IllegalStateException("The fill failed");
        var builder = uint8Before();

        // From the second item, once it and the first were recorded, with a table nested in each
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

        var exception = assertThrows(BuildException.class, () -> builder.setVector(1, 1, (item, index) -> {
            item.setFloat32(1);
            item.setFloat32(2);
        }));
        assertEquals("Can't add field 2 to a table of 1", exception.getMessage());

        setItems(builder);
        assertArrayEquals(uint8AndItems(), builder.bytes());
    }

    @Example
    void should_reject_a_vector_whose_items_ends_and_offsets_are_too_long_before_recording_any_item() {
        var layout = TableLayout.builder().offsetType(OffsetType.UINT8).build();

        // The field's offset, then the count and 100 ends, and 2 offsets in each item: 302 bytes
        var builder = new TableBuilder(1, layout);
        var exception = assertThrows(IllegalArgumentException.class, () -> builder.setVector(100, 2, (item, index) -> {
            throw new AssertionError("Item " + index + " was recorded");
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

    @Example
    void should_reject_writing_the_builder_within_a_fill() {
        var builder = new TableBuilder(1);

        assertThrows(IllegalStateException.class, () -> builder.setTable(0, table -> builder.bytes()));

        builder.setTable(0, table -> {});
        assertArrayEquals(new byte[] {4, 0, 0, 0}, builder.bytes());
    }

    private static final String NESTED_IN_FILL = "The table can't be nested while a fill records a table in it";

    /**
     * A builder whose fill is recording a table in it holds that table's fields so far, and only
     * some of its own, so it can't be nested, as it can't be written, even once that table has all
     * its fields
     */
    @Example
    void should_reject_nesting_a_builder_while_a_fill_records_a_table_in_it() {
        var builder = new TableBuilder(2);
        var parent = new TableBuilder(2);

        builder.setTable(1, table -> {
            table.setInt8((byte) 7);
            var exception = assertThrows(IllegalArgumentException.class, () -> parent.setTable(builder));
            assertEquals(NESTED_IN_FILL, exception.getMessage());
        });
        builder.setVector(1, 1, (item, index) -> {
            item.setInt8((byte) 8);
            var items = List.of(builder);
            var exception = assertThrows(IllegalArgumentException.class, () -> parent.setVector(items));
            assertEquals(NESTED_IN_FILL, exception.getMessage());
        });

        parent.setTable(builder);
        parent.setVector(List.of(builder));
        var reader = new TableReader(parent.bytes());
        assertArrayEquals(new byte[][] {builder.bytes()}, reader.getVectorItemBytes(reader.rootOffset(1)));
    }

    /**
     * A builder is rejected before, between and after the fields that a fill records in it, and
     * leaves its parent as it was. Once the fill returns, the builder nests the same whether it's
     * new, written or read as its bytes.
     */
    @Property
    void a_builder_is_rejected_while_a_fill_records_a_table_in_it_and_then_nests_the_same_new_written_or_as_bytes(
        @ForAll("headerlessTables") TableDescription table,
        @ForAll boolean asItem
    ) {
        var parent = parentBefore(0, TableLayout.DEFAULT);
        var fresh = recordedInPlace(table, asItem, builder -> {
            var exception = assertThrows(IllegalArgumentException.class, () -> parent.setTable(builder, Long.BYTES));
            assertEquals(NESTED_IN_FILL, exception.getMessage());

            var items = List.of(builder, builder);
            exception = assertThrows(IllegalArgumentException.class, () -> parent.setVector(items));
            assertEquals(NESTED_IN_FILL, exception.getMessage());
        });
        parent.setTable(fresh, Long.BYTES);
        parent.setVector(List.of(fresh, fresh));
        var fromFresh = parent.bytes();

        var written = recordedInPlace(table, asItem, builder -> {});
        var bytes = written.bytes();
        var fromWritten = parentOf(written, 0, TableLayout.DEFAULT);
        var fromBytes = parentOf(bytes, 0, TableLayout.DEFAULT);

        assertArrayEquals(Tables.build(inPlaceIn(table, asItem)).bytes(), bytes);
        assertArrayEquals(bytes, fresh.bytes());
        assertArrayEquals(fromBytes, fromFresh);
        assertArrayEquals(fromBytes, fromWritten);
    }

    /**
     * {@return a builder of {@link TableLayout#DEFAULT} that records the table's fields in place},
     * as its one field or the one item of its vector, and gives itself to {@code duringFill} before
     * each field and after the last
     */
    private static TableBuilder recordedInPlace(
        TableDescription table,
        boolean asItem,
        Consumer<TableBuilder> duringFill
    ) {
        var builder = new TableBuilder(1);
        var fields = table.fields();

        // An item's setters are the builder's, so the fields are set on the builder
        Runnable fill = () -> {
            for (var field : fields) {
                duringFill.accept(builder);
                Tables.setField(builder, field);
            }
            duringFill.accept(builder);
        };
        if (asItem) {
            builder.setVector(1, fields.size(), (item, index) -> fill.run());
        } else {
            builder.setTable(fields.size(), item -> fill.run());
        }

        return builder;
    }

    /** {@return the table that {@link #recordedInPlace} records, nested from a builder} */
    private static TableDescription inPlaceIn(TableDescription table, boolean asItem) {
        var layout = LayoutDescription.headerless(OffsetType.UINT32);
        var nested = new TableDescription(layout, OptionalLong.empty(), table.fields());

        FieldDescription field = asItem
            ? new VectorField(List.of(new NestedTable(Source.BUILDER, nested)))
            : new TableField(Source.BUILDER, nested, OptionalInt.empty());
        return new TableDescription(layout, OptionalLong.empty(), List.of(field));
    }

    /** How a chain of tables nests each in the next */
    enum Chain {
        /** Builders, each nested as a field of the next */
        FIELDS,
        /** Builders, each nested as the one item of a vector in the next */
        ITEMS,
        /** Tables recorded in place, each as a field of the next */
        FIELDS_IN_PLACE,
        /** Tables recorded in place, each as the one item of a vector in the next */
        ITEMS_IN_PLACE;

        boolean asItems() {
            return this == ITEMS || this == ITEMS_IN_PLACE;
        }
    }

    /**
     * A chain of builders writes what a writer writes for the same tables nested in one another,
     * whether each is written after the next nests it or not at all. The tables recorded in place
     * are recorded on a large stack, since their fills call one another.
     */
    @Property(generation = GenerationMode.EXHAUSTIVE)
    void a_chain_of_nested_builders_writes_what_a_writer_writes_whether_some_were_written_or_not(
        @ForAll Chain chain,
        @ForAll boolean writeSome
    ) throws Exception {
        var depth = 2_000;
        Assume.that(!writeSome || chain == Chain.FIELDS || chain == Chain.ITEMS);

        var table = onStack(LARGE_STACK, () -> chainOf(depth, chain, writeSome));

        assertArrayEquals(writtenChain(depth, chain.asItems()), table.bytes());
    }

    /**
     * A chain deeper than a small thread stack holds, if each table were written from within the
     * next, writes what a writer writes. The tables recorded in place are recorded on a large
     * stack, since their fills call one another.
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, tries = 4)
    void a_chain_deeper_than_the_stack_allows_writes_what_a_writer_writes(@ForAll Chain chain) throws Exception {
        var depth = 50_000;
        var table = onStack(LARGE_STACK, () -> chainOf(depth, chain, false));

        var bytes = onStack(SMALL_STACK, table::bytes);

        assertArrayEquals(writtenChain(depth, chain.asItems()), bytes);
    }

    /**
     * A deep chain of builders whose layouts alternate between one without a header, which is
     * written straight into its parent, and one with a length, whose bytes are written on their own
     * and copied, writes on a small stack what it writes on a large one. Each table with a length
     * holds the bytes of those it nests, so the chain takes memory in proportion to the square of
     * its depth, and is shorter than the others.
     */
    @Example
    void should_write_a_deep_chain_of_builders_of_alternating_layouts() throws Exception {
        var depth = 3_000;
        var deep = alternatingChain(depth);
        var expected = onStack(LARGE_STACK, () -> alternatingChain(depth).bytes());

        assertArrayEquals(expected, onStack(SMALL_STACK, deep::bytes));

        // The outermost table, and the start of the one with a length that it nests
        var reader = new TableReader(expected);
        assertArrayEquals(CHAIN_VALUES, reader.getInt8Array(reader.rootOffset(0)));
        var nested = reader.rootOffset(1);
        assertEquals(expected.length - nested, reader.getUint32(nested));
    }

    @Example
    void a_deep_vector_restores_its_own_offsets_after_each_item() throws Exception {
        var narrow = TableLayout.builder().offsetType(OffsetType.UINT16).build();
        var child = new TableBuilder(0);
        var expected = new byte[0];

        for (int i = 0; i < 80; i++) {
            var layout = i % 2 == 0 ? narrow : TableLayout.DEFAULT;
            var sibling = new TableBuilder(0, layout);

            var parent = new TableBuilder(2, layout);
            parent.setVector(List.of(child, sibling), 8);
            parent.setString("after");

            var fromBytes = new TableBuilder(2, layout);
            fromBytes.setVector(new byte[][] {expected, new byte[0]}, 8);
            fromBytes.setString("after");
            expected = fromBytes.bytes();
            child = parent;
        }

        assertArrayEquals(expected, onStack(SMALL_STACK, child::bytes));
    }

    /**
     * A table nested about as deep as tables are written by recursion writes the same parent from
     * its builder, with the tables that it nests from builders or in place, as from its bytes,
     * which were written on their own. From a depth of 31, the loop writes the tables nested in it,
     * and from 32 the table too, among them the items of vectors, those copied from written
     * builders, and those of another layout, which are written to their own bytes. The chain
     * around it nests each table in the next as {@code chain} says, among other items in a vector,
     * from its builder, and for the bytes expected from its bytes, which no table is nested deep in.
     */
    @Property
    void a_table_nested_about_as_deep_as_recursion_goes_writes_the_same_from_its_builder_as_from_its_bytes(
        @ForAll("anyTables") TableDescription table,
        @ForAll boolean inPlace,
        @ForAll @IntRange(min = 29, max = 34) int depth,
        @ForAll Chain chain
    ) {
        var bytes = Tables.build(table).bytes();
        var builder = inPlace ? new InPlaceTables().build(table) : Tables.build(table);

        var fromBuilder = parentBefore(0, TableLayout.DEFAULT);
        fromBuilder.setTable(builder, Long.BYTES);
        fromBuilder.setVector(List.of(builder, builder));

        var fromBytes = parentBefore(0, TableLayout.DEFAULT);
        fromBytes.setTable(bytes, Long.BYTES);
        fromBytes.setVector(new byte[][] {bytes, bytes});

        var expected = chainAround(fromBytes, depth, chain, true);
        assertArrayEquals(expected, chainAround(fromBuilder, depth, chain, false));
    }

    /**
     * An empty string, which the builder writes as its count alone, is written in a table that
     * the loop writes, 34 tables deep, as in one written on its own, in every kind of chain
     */
    @Example
    void an_empty_string_nested_deeper_than_recursion_goes_writes_the_same_from_its_builder_as_from_its_bytes() {
        var layout = LayoutDescription.headerless(OffsetType.UINT32);
        var fields = List.<FieldDescription>of(new StringField(""), new StringField("a"), new StringField(""));
        var table = new TableDescription(layout, OptionalLong.empty(), fields);

        for (var chain : Chain.values()) {
            for (var inPlace : new boolean[] {false, true}) {
                a_table_nested_about_as_deep_as_recursion_goes_writes_the_same_from_its_builder_as_from_its_bytes(
                    table,
                    inPlace,
                    34,
                    chain
                );
            }
        }
    }

    private static final long SMALL_STACK = 256 * 1024;
    private static final long LARGE_STACK = 1L << 30;

    /** The array in each table of a chain */
    private static final byte[] CHAIN_VALUES = {1, 2, 3, 4, 5, 6, 7};

    /** {@return what {@code write} returns}, from a thread of a stack of {@code stackSize} bytes */
    private static <T> T onStack(long stackSize, Callable<T> write) throws Exception {
        var task = new FutureTask<>(write);
        new Thread(null, task, "chain", stackSize).start();

        return task.get();
    }

    /**
     * {@return a chain of {@code depth} tables after the innermost} from its outermost, each of
     * {@link #CHAIN_VALUES} and the next, but for the innermost, which holds the values alone, with
     * every third builder written after the next nests it if {@code writeSome}
     */
    private static TableBuilder chainOf(int depth, Chain chain, boolean writeSome) {
        if (chain == Chain.FIELDS_IN_PLACE || chain == Chain.ITEMS_IN_PLACE) {
            var root = new TableBuilder(2);
            root.setInt8Array(CHAIN_VALUES);
            recordChain(root, depth - 1, chain.asItems());
            return root;
        }

        var table = new TableBuilder(1);
        table.setInt8Array(CHAIN_VALUES);
        for (int i = 0; i < depth; i++) {
            var parent = new TableBuilder(2);
            parent.setInt8Array(CHAIN_VALUES);
            if (chain.asItems()) {
                parent.setVector(List.of(table));
            } else {
                parent.setTable(table);
            }
            if (writeSome && i % 3 == 0) {
                table.bytes();
            }
            table = parent;
        }

        return table;
    }

    /**
     * Records a chain of {@code remaining} tables and the innermost in place in the builder, whose
     * item's setters are the builder's
     */
    private static void recordChain(TableBuilder builder, int remaining, boolean asItems) {
        var fields = remaining == 0 ? 1 : 2;
        Runnable fill = () -> {
            builder.setInt8Array(CHAIN_VALUES);
            if (remaining > 0) {
                recordChain(builder, remaining - 1, asItems);
            }
        };

        if (asItems) {
            builder.setVector(1, fields, (item, index) -> fill.run());
        } else {
            builder.setTable(fields, table -> fill.run());
        }
    }

    /**
     * {@return a chain of {@code depth} tables after the innermost} from its outermost table, each
     * of {@link #CHAIN_VALUES} and the next, but for the innermost, which holds the values alone
     */
    private static byte[] writtenChain(int depth, boolean asItems) {
        var sizer = new TableSizer(2);
        var sized = new long[depth];
        for (int i = 0; i < depth; i++) {
            sizer.addInt8Array(CHAIN_VALUES.length);
            if (asItems) {
                sizer.addVector(1);
            } else {
                sizer.addTable(1);
            }
            sized[i] = sizer.startTable(i == depth - 1 ? 1 : 2);
        }
        sizer.addInt8Array(CHAIN_VALUES.length);
        for (int i = depth - 1; i >= 0; i--) {
            sizer.endTable(sized[i]);
        }

        var writer = sizer.writer();
        var vectors = new int[depth];
        var written = new int[depth];
        for (int i = 0; i < depth; i++) {
            writer.setInt8Array(0, CHAIN_VALUES);
            if (asItems) {
                vectors[i] = writer.setVector(1, 1);
            } else {
                writer.setTable(1, 1);
            }
            written[i] = writer.startTable(i == depth - 1 ? 1 : 2);
        }
        writer.setInt8Array(0, CHAIN_VALUES);
        for (int i = depth - 1; i >= 0; i--) {
            writer.endTable(written[i]);
            if (asItems) {
                writer.setItemEnd(vectors[i], 0);
            }
        }

        return writer.bytes();
    }

    /**
     * {@return the bytes of the outermost of a chain of builders around {@code innermost}}, whose
     * table is padded to 8 bytes, which nests it at least {@code depth} tables deep. Each builder
     * holds {@link #CHAIN_VALUES} and the next: as a field, as the second item of a vector, between
     * a new builder and a written one, or as a field of a table recorded in place, which is its
     * field or the second of the three items of its vector. Each is nested from its builder, or if
     * {@code fromBytes} from its bytes, so that every table is written before the next nests it.
     */
    private static byte[] chainAround(TableBuilder innermost, int depth, Chain chain, boolean fromBytes) {
        var table = innermost;
        var alignment = Long.BYTES;
        // A table recorded in place, and the builder that it holds, are a table deeper each
        var tables = chain == Chain.FIELDS_IN_PLACE || chain == Chain.ITEMS_IN_PLACE ? 2 : 1;

        for (int i = 0; i < depth; i += tables) {
            var parent = new TableBuilder(2);
            parent.setInt8Array(CHAIN_VALUES);
            nest(parent, table, alignment, chain, fromBytes);

            // A field pads a table to its alignment, which is then its own, and a vector pads no item
            if (chain.asItems()) {
                alignment = Byte.BYTES;
            }
            table = parent;
        }

        return table.bytes();
    }

    /**
     * Nests the table, whose largest alignment is {@code alignment}, in the builder: a link of the
     * chain that {@link #chainAround} makes
     */
    private static void nest(TableBuilder parent, TableBuilder table, int alignment, Chain chain, boolean fromBytes) {
        switch (chain) {
            case FIELDS -> setTable(parent, table, alignment, fromBytes);
            case ITEMS -> {
                var written = chainItem();
                written.bytes();
                if (fromBytes) {
                    parent.setVector(new byte[][] {chainItem().bytes(), table.bytes(), written.bytes()});
                } else {
                    parent.setVector(List.of(chainItem(), table, written));
                }
            }
            // An item's setters are the builder's, so the fields are set on the builder
            case FIELDS_IN_PLACE -> parent.setTable(2, item -> {
                parent.setInt8Array(CHAIN_VALUES);
                setTable(parent, table, alignment, fromBytes);
            });
            case ITEMS_IN_PLACE -> parent.setVector(3, 2, (item, index) -> {
                parent.setInt8((byte) index);
                if (index == 1) {
                    setTable(parent, table, alignment, fromBytes);
                } else {
                    parent.setInt8Array(CHAIN_VALUES);
                }
            });
        }
    }

    /** Sets a table from its builder, or from its bytes at the alignment that its builder has */
    private static void setTable(TableBuilder parent, TableBuilder table, int alignment, boolean fromBytes) {
        if (fromBytes) {
            parent.setTable(table.bytes(), alignment);
        } else {
            parent.setTable(table);
        }
    }

    /** {@return a builder of {@link #CHAIN_VALUES} alone} */
    private static TableBuilder chainItem() {
        var item = new TableBuilder(1);
        item.setInt8Array(CHAIN_VALUES);

        return item;
    }

    /**
     * {@return a chain of {@code depth} builders after the innermost}, as {@link #chainOf} builds,
     * of {@link TableLayout#DEFAULT} and of a layout with a length, in turn, from the outermost,
     * which is of the default layout
     */
    private static TableBuilder alternatingChain(int depth) {
        var sized = TableLayout.builder().sized(true).build();

        var table = new TableBuilder(1, sized);
        table.setInt8Array(CHAIN_VALUES);
        for (int i = 0; i < depth; i++) {
            var parent = new TableBuilder(2, (depth - 1 - i) % 2 == 0 ? TableLayout.DEFAULT : sized);
            parent.setInt8Array(CHAIN_VALUES);
            parent.setTable(table);
            table = parent;
        }

        return table;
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
        @ForAll("anyTables") TableDescription table,
        @ForAll @IntRange(max = 7) int before
    ) {
        var bytes = Tables.build(table).bytes();
        // Use the child's offset type when the parent fits in it.
        var offsetType = table.layout().offsetType();
        if (longestParent(offsetType, before, bytes.length) > offsetType.maxValue()) {
            offsetType = OffsetType.UINT32;
        }
        var layout = TableLayout.builder().offsetType(offsetType).build();

        // A fresh builder is written in place unless its layout has a header.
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
        assertArrayEquals(new byte[][] {bytes, bytes}, reader.getVectorItemBytes(reader.rootOffset(2)));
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
        assertEquals(max, reader.version());

        var exception = assertThrows(BuildException.class, () -> layout.withVersion(max + 1));
        assertEquals(String.format("Version %d doesn't fit in a %s slot", max + 1, offsetType), exception.getMessage());
        assertEquals(max + 1, exception.version());
        var options = TableLayout.builder().offsetType(offsetType).version(max + 1);
        assertEquals(exception.getMessage(), assertThrows(BuildException.class, options::build).getMessage());
        assertThrows(IllegalArgumentException.class, () -> layout.withVersion(-1));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void an_alignment_other_than_1_2_4_or_8_is_rejected(@ForAll @IntRange(min = -16, max = 64) int alignment) {
        Assume.that(alignment != 1 && alignment != 2 && alignment != 4 && alignment != 8);
        var builder = new TableBuilder(1);

        assertThrows(IllegalArgumentException.class, () -> builder.setTable(new byte[0], alignment));
        assertThrows(IllegalArgumentException.class, () -> builder.setTable(new TableBuilder(0), alignment));
        assertThrows(IllegalArgumentException.class, () -> builder.setVector(List.of(), alignment));
        assertThrows(IllegalArgumentException.class, () -> builder.setVector(new byte[0][], alignment));
        assertThrows(IllegalArgumentException.class, () -> builder.setStructArray(new byte[0], 1, alignment));
    }

    @Example
    void should_reject_a_struct_size_below_1_or_bytes_that_arent_whole_structs_and_leave_the_builder_as_it_was() {
        var builder = new TableBuilder(1);

        var exception = assertThrows(BuildException.class, () -> builder.setStructArray(new byte[5], 2, 1));
        assertEquals("5 bytes aren't a whole number of 2-byte structs", exception.getMessage());
        exception = assertThrows(BuildException.class, () -> builder.setStructArray(new byte[4], 0, 1));
        assertEquals("A struct's size must be positive, not 0", exception.getMessage());
        // A negative size is a mistake of the caller's rather than a table that can't be written
        var negative = assertThrows(IllegalArgumentException.class, () -> builder.setStructArray(new byte[4], -1, 1));
        assertFalse(negative instanceof BuildException);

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
    void should_write_a_struct_unpadded_as_its_bytes_are_when_writing() {
        var struct = new byte[] {1, 2, 3};
        var builder = new TableBuilder(2);
        builder.setUint8((short) 7);
        builder.setStruct(struct);
        struct[0] = 4;

        assertArrayEquals(new byte[] {8, 0, 0, 0, 9, 0, 0, 0, 7, 4, 2, 3}, builder.bytes());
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
    void should_reject_a_field_beyond_the_number_the_table_holds_and_leave_the_builder_as_it_was() {
        var builder = new TableBuilder(1);
        builder.setUint8((short) 1);

        var exception = assertThrows(BuildException.class, () -> builder.setUint8((short) 2));
        assertEquals("Can't add field 2 to a table of 1", exception.getMessage());
        assertArrayEquals(new byte[] {4, 0, 0, 0, 1}, builder.bytes());
    }

    @Example
    void should_reject_writing_before_every_field_is_set_and_then_write_once_they_are() {
        var builder = new TableBuilder(2);
        builder.setFloat64(1);

        var exception = assertThrows(BuildException.class, builder::bytes);
        assertEquals("Only 1 of the table's 2 fields were set", exception.getMessage());
        builder.setFloat64(2);
        assertEquals(2 * Integer.BYTES + 2 * Double.BYTES, builder.bytes().length);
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
    void should_write_array_elements_as_they_are_when_writing() {
        var values = new float[] {1, 2};
        var builder = new TableBuilder(1);
        builder.setFloat32Array(values);
        values[0] = 3;

        var reader = new TableReader(builder.bytes());
        assertArrayEquals(new float[] {3, 2}, reader.getFloat32Array(reader.rootOffset(0)));
    }

    @Example
    void should_write_a_lone_surrogate_as_the_replacement_character() {
        var builder = new TableBuilder(1);
        builder.setString("a\uD800b\uDC00\uD83D\uDE00");

        var reader = new TableReader(builder.bytes());
        assertEquals("a\uFFFDb\uFFFD\uD83D\uDE00", reader.getString(reader.rootOffset(0)));
    }

    @Example
    void should_reject_a_header_longer_than_the_offsets_address() {
        var layout = TableLayout.builder().offsetType(OffsetType.UINT8).build();

        var exception = assertThrows(BuildException.class, () -> new TableBuilder(256, layout));
        assertEquals("A header of 256 fields doesn't fit in uint8 offsets", exception.getMessage());
    }

    @Example
    void should_reject_a_table_of_uint32_offsets_longer_than_a_java_array_before_allocating_it() {
        // One mebibyte, repeated past 2 GiB
        var item = new byte[1 << 20];
        var vector = new byte[2048][];
        Arrays.fill(vector, item);

        var builder = new TableBuilder(1);
        var exception = assertThrows(BuildException.class, () -> builder.setVector(vector));
        assertEquals(BuildException.Kind.TOO_LONG, exception.kind());
        assertEquals(OffsetType.UINT32, exception.offsetType());

        builder.setVector(new byte[][] {{1}});
        var reader = new TableReader(builder.bytes());
        assertArrayEquals(new byte[][] {{1}}, reader.getVectorItemBytes(reader.rootOffset(0)));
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
        var exception = assertThrows(BuildException.class, () -> parent.setTable(nested));
        assertEquals("Only 1 of the nested table's 2 fields were set", exception.getMessage());
        assertThrows(BuildException.class, () -> parent.setVector(List.of(nested)));

        nested.setUint8((short) 2);
        parent.setTable(nested);
        parent.setVector(List.of(nested));

        var reader = new TableReader(parent.bytes());
        var table = reader.rootOffset(0);
        assertEquals(2, reader.getUint8(reader.fieldOffset(table, 1)));
        assertArrayEquals(new byte[][] {nested.bytes()}, reader.getVectorItemBytes(reader.rootOffset(1)));
    }

    @Example
    void should_write_a_nested_builders_array_elements_as_they_are_when_its_parent_is_written() {
        var values = new float[] {1, 2};
        var nested = new TableBuilder(1);
        nested.setFloat32Array(values);

        var parent = new TableBuilder(1);
        parent.setTable(nested);
        values[0] = 3;

        var reader = new TableReader(parent.bytes());
        var read = reader.getFloat32Array(reader.fieldOffset(reader.rootOffset(0), 0));
        assertArrayEquals(new float[] {3, 2}, read);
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

    private static TableLayout versioned(OffsetType offsetType) {
        return TableLayout.builder().version(0).offsetType(offsetType).build();
    }
}
