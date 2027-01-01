package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.narrow_vectors.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import org.jspecify.annotations.Nullable;

import java.util.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * The code generated from {@code rust/gen/tests/java_narrow_vectors.tafla}, whose vectors of tables
 * of fixed size have ends of each offset type and items of each, with tables of their own and of
 * another offset type nested in them. Their writer reserves each vector at once, and writes the
 * ends in the offset type of the table that holds the vector, and each table's offsets in its own.
 *
 * <p>Every table is written three ways, to the same bytes: by the generated code, by
 * {@link TableBuilder}, and field by field, with the {@code size()} and {@code write()} of each
 * item between {@link TableWriter#setVector} and {@link TableWriter#setItemEnd}, as the generated
 * code wrote these vectors before it reserved them at once. Each item takes its fields from a row
 * of bytes.</p>
 */
public class NarrowVectorsTest {
    /** The bytes of an item's fields: its id, the two fields of each of its pairs, and its flag */
    private static final int ROW_LENGTH = 9;

    // The items of each vector, by the offset type of their own offsets and of their vector's ends

    private static final Kind<Item8In8.Fields, Item8In8> ITEM8_IN8 = new Kind<>(
        row -> new Item8In8.Fields(id(row), pair8(row, 2), pair16(row, 5), flag(row)),
        item -> new Item8In8.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT8, OffsetType.UINT16),
        Item8In8::size,
        Item8In8::write
    );

    private static final Kind<Item16In8.Fields, Item16In8> ITEM16_IN8 = new Kind<>(
        row -> new Item16In8.Fields(id(row), pair16(row, 2), pair32(row, 5), flag(row)),
        item -> new Item16In8.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT16, OffsetType.UINT32),
        Item16In8::size,
        Item16In8::write
    );

    private static final Kind<Item32In8.Fields, Item32In8> ITEM32_IN8 = new Kind<>(
        row -> new Item32In8.Fields(id(row), pair32(row, 2), pair8(row, 5), flag(row)),
        item -> new Item32In8.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT32, OffsetType.UINT8),
        Item32In8::size,
        Item32In8::write
    );

    private static final Kind<Item8In16.Fields, Item8In16> ITEM8_IN16 = new Kind<>(
        row -> new Item8In16.Fields(id(row), pair8(row, 2), pair16(row, 5), flag(row)),
        item -> new Item8In16.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT8, OffsetType.UINT16),
        Item8In16::size,
        Item8In16::write
    );

    private static final Kind<Item16In16.Fields, Item16In16> ITEM16_IN16 = new Kind<>(
        row -> new Item16In16.Fields(id(row), pair16(row, 2), pair32(row, 5), flag(row)),
        item -> new Item16In16.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT16, OffsetType.UINT32),
        Item16In16::size,
        Item16In16::write
    );

    private static final Kind<Item32In16.Fields, Item32In16> ITEM32_IN16 = new Kind<>(
        row -> new Item32In16.Fields(id(row), pair32(row, 2), pair8(row, 5), flag(row)),
        item -> new Item32In16.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT32, OffsetType.UINT8),
        Item32In16::size,
        Item32In16::write
    );

    private static final Kind<Item8In32.Fields, Item8In32> ITEM8_IN32 = new Kind<>(
        row -> new Item8In32.Fields(id(row), pair8(row, 2), pair16(row, 5), flag(row)),
        item -> new Item8In32.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT8, OffsetType.UINT16),
        Item8In32::size,
        Item8In32::write
    );

    private static final Kind<Item16In32.Fields, Item16In32> ITEM16_IN32 = new Kind<>(
        row -> new Item16In32.Fields(id(row), pair16(row, 2), pair32(row, 5), flag(row)),
        item -> new Item16In32.Fields(item.id(), fieldsOf(item.own()), fieldsOf(item.other()), item.flag()),
        row -> itemBuilder(row, OffsetType.UINT16, OffsetType.UINT32),
        Item16In32::size,
        Item16In32::write
    );

    /** The item of vectors of two offset types, which the generated code writes field by field */
    private static final Kind<Shared.Fields, Shared> SHARED = new Kind<>(
        row -> new Shared.Fields(id(row)),
        item -> new Shared.Fields(item.id()),
        row -> {
            var item = new TableBuilder(1);
            item.setUint16(id(row));

            return item;
        },
        Shared::size,
        Shared::write
    );

    // Any items

    @Property
    void uint8_ends_hold_the_bytes_that_TableBuilder_and_writing_by_field_write_and_read_back(
        @ForAll("fewRows") List<byte[]> same,
        @ForAll("fewRows") List<byte[]> wider,
        @ForAll("fewRows") List<byte[]> widest,
        @ForAll("extras") Optional<Short> extra,
        @ForAll @IntRange(max = 16) int room,
        @ForAll byte fill
    ) {
        var ends = ends8(same, wider, widest, extra.orElse(null));
        var fields = ends8Fields(ends);

        var bytes = Ends8.serialize(fields);
        assertArrayEquals(ends.builder().bytes(), bytes, "TableBuilder");
        assertArrayEquals(ends.writtenByField(), bytes, "By field");
        GivenBytesAssertions.assertWrittenInto(bytes, given -> Ends8.serializeInto(fields, given), room, fill);
        assertEquals(fields, read(new Ends8(bytes)));
    }

    @Property
    void uint16_ends_hold_the_bytes_that_TableBuilder_and_writing_by_field_write_and_read_back(
        @ForAll("rows") List<byte[]> narrower,
        @ForAll("rows") List<byte[]> same,
        @ForAll("rows") List<byte[]> wider,
        @ForAll("extras") Optional<Short> extra,
        @ForAll @IntRange(max = 16) int room,
        @ForAll byte fill
    ) {
        var ends = ends16(narrower, same, wider, extra.orElse(null));
        var fields = ends16Fields(ends);

        var bytes = Ends16.serialize(fields);
        assertArrayEquals(ends.builder().bytes(), bytes, "TableBuilder");
        assertArrayEquals(ends.writtenByField(), bytes, "By field");
        GivenBytesAssertions.assertWrittenInto(bytes, given -> Ends16.serializeInto(fields, given), room, fill);
        assertEquals(fields, read(new Ends16(bytes)));
    }

    @Property
    void uint32_ends_of_narrow_items_hold_the_bytes_that_TableBuilder_and_writing_by_field_write_and_read_back(
        @ForAll("rows") List<byte[]> narrowest,
        @ForAll("rows") List<byte[]> narrower,
        @ForAll("rows") List<byte[]> shared,
        @ForAll("extras") Optional<Short> extra,
        @ForAll @IntRange(max = 16) int room,
        @ForAll byte fill
    ) {
        var ends = new Ends(
            OffsetType.UINT32,
            List.of(
                new Items<>(ITEM8_IN32, narrowest),
                new Items<>(ITEM16_IN32, narrower),
                new Items<>(SHARED, shared)
            ),
            extra.orElse(null)
        );
        var fields = new Ends32.Fields(
            ITEM8_IN32.fields(narrowest),
            ITEM16_IN32.fields(narrower),
            SHARED.fields(shared),
            extra.orElse(null)
        );

        var bytes = Ends32.serialize(fields);
        assertArrayEquals(ends.builder().bytes(), bytes, "TableBuilder");
        assertArrayEquals(ends.writtenByField(), bytes, "By field");
        GivenBytesAssertions.assertWrittenInto(bytes, given -> Ends32.serializeInto(fields, given), room, fill);

        var message = new Ends32(bytes);
        var read = new Ends32.Fields(
            ITEM8_IN32.read(message.narrowest()),
            ITEM16_IN32.read(message.narrower()),
            SHARED.read(message.shared()),
            message.hasExtra() ? message.extra() : null
        );
        assertEquals(fields, read);
    }

    @Property
    void vectors_in_nested_tables_of_narrow_offsets_hold_the_bytes_that_TableBuilder_and_writing_by_field_write(
        @ForAll("fewRows") List<byte[]> rows8,
        @ForAll("rows") List<byte[]> rows16,
        @ForAll("extras") Optional<Short> extra,
        @ForAll @IntRange(max = 16) int room,
        @ForAll byte fill
    ) {
        // Each vector of a table holds some of the table's rows, from another start
        var held = new HeldTables(
            ends8(rows8, skip(rows8, 1), skip(rows8, 2), extra.orElse(null)),
            held16(rows16, skip(rows16, 1), skip(rows16, 2), skip(rows16, 3), extra.orElse(null))
        );
        var fields = held.fields();

        var bytes = Held.serialize(fields);
        assertArrayEquals(held.builder().bytes(), bytes, "TableBuilder");
        assertArrayEquals(held.writtenByField(), bytes, "By field");
        GivenBytesAssertions.assertWrittenInto(bytes, given -> Held.serializeInto(fields, given), room, fill);
        assertEquals(fields, read(new Held(bytes)));
    }

    @Example
    void vectors_without_items_hold_their_counts_alone() {
        var none = List.<byte[]>of();

        var ends8 = ends8(none, none, none, null);
        assertArrayEquals(ends8.builder().bytes(), Ends8.serialize(ends8Fields(ends8)));
        // Four offsets, and then each vector's count of 0
        assertArrayEquals(new byte[] {4, 5, 6, 0, 0, 0, 0}, Ends8.serialize(ends8Fields(ends8)));

        var ends16 = ends16(none, none, none, null);
        assertArrayEquals(ends16.builder().bytes(), Ends16.serialize(ends16Fields(ends16)));
        assertArrayEquals(
            new byte[] {8, 0, 10, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0},
            Ends16.serialize(ends16Fields(ends16))
        );

        var held = new HeldTables(ends8, held16(none, none, none, none, null));
        assertArrayEquals(held.builder().bytes(), Held.serialize(held.fields()));
    }

    // The longest tables

    /**
     * A message of uint8 or uint16 offsets whose vectors' items end at its last byte, 255 or
     * 65,535, is written at once to the bytes that the builder and the fields write, and its last
     * end is the largest that the ends hold from where their vector starts. An optional byte after
     * them makes it a byte too long, which the sizer rejects as it does the fields written one by
     * one.
     */
    @Example
    void a_message_whose_vectors_end_at_its_offset_types_last_byte_is_written_and_a_byte_more_is_rejected() {
        var counts8 = countsFilling(255, (same, wider, widest) -> ends8(
            rows(same, 1), rows(wider, 2), rows(widest, 3), null
        ).writtenByField().length);
        var longest8 = ends8(rows(counts8[0], 1), rows(counts8[1], 2), rows(counts8[2], 3), null);
        var bytes8 = Ends8.serialize(ends8Fields(longest8));

        assertEquals(255, bytes8.length);
        assertArrayEquals(longest8.builder().bytes(), bytes8, "TableBuilder");
        assertArrayEquals(longest8.writtenByField(), bytes8, "By field");
        assertEquals(ends8Fields(longest8), read(new Ends8(bytes8)));
        assertEquals(255, lastEnd(bytes8, longest8), "The last vector's last end, from the table's start");

        var past8 = longest8.withExtra((short) 7);
        assertRejectedAlike(
            () -> Ends8.serialize(ends8Fields(past8)),
            past8::writtenByField,
            OffsetType.UINT8,
            256
        );
        assertRejectedAlike(
            () -> Ends8.serializeInto(ends8Fields(past8), new byte[1024]),
            past8::writtenByField,
            OffsetType.UINT8,
            256
        );
        assertEquals(OffsetType.UINT8, assertThrows(BuildException.class, past8::builder).offsetType());

        var counts16 = countsFilling(65_535, (narrower, same, wider) -> ends16(
            rows(narrower, 1), rows(same, 2), rows(wider, 3), null
        ).writtenByField().length);
        var longest16 = ends16(rows(counts16[0], 1), rows(counts16[1], 2), rows(counts16[2], 3), null);
        var bytes16 = Ends16.serialize(ends16Fields(longest16));

        assertEquals(65_535, bytes16.length);
        assertArrayEquals(longest16.builder().bytes(), bytes16, "TableBuilder");
        assertArrayEquals(longest16.writtenByField(), bytes16, "By field");
        assertEquals(ends16Fields(longest16), read(new Ends16(bytes16)));
        assertEquals(65_535, lastEnd(bytes16, longest16), "The last vector's last end, from the table's start");

        var past16 = longest16.withExtra((short) 7);
        assertRejectedAlike(
            () -> Ends16.serialize(ends16Fields(past16)),
            past16::writtenByField,
            OffsetType.UINT16,
            65_536
        );
        assertRejectedAlike(
            () -> Ends16.serializeInto(ends16Fields(past16), new byte[1 << 17]),
            past16::writtenByField,
            OffsetType.UINT16,
            65_536
        );
        assertEquals(OffsetType.UINT16, assertThrows(BuildException.class, past16::builder).offsetType());
    }

    /**
     * A nested table of uint8 or uint16 offsets in a message of uint32 offsets is as long as its
     * own offset type addresses with its vectors, and no longer: the sizer checks it where it ends,
     * against the length that the vectors' items added at once
     */
    @Example
    void a_nested_table_whose_vectors_end_at_its_offset_types_last_byte_is_written_and_a_byte_more_is_rejected() {
        var none = List.<byte[]>of();
        var empty16 = held16(none, none, none, none, null);

        var counts8 = countsFilling(255, (same, wider, widest) -> ends8(
            rows(same, 1), rows(wider, 2), rows(widest, 3), null
        ).writtenByField().length);
        var longest8 = ends8(rows(counts8[0], 1), rows(counts8[1], 2), rows(counts8[2], 3), null);
        assertEquals(255, longest8.writtenByField().length);
        assertWrittenAlike(new HeldTables(longest8, empty16));
        assertRejectedAlike(new HeldTables(longest8.withExtra((short) 7), empty16), OffsetType.UINT8, 256);

        var counts16 = countsFilling(65_535, (narrower, same, wider) -> held16(
            rows(narrower, 1), rows(same, 2), rows(wider, 3), rows(2, 4), null
        ).writtenByField().length);
        var longest16 = held16(
            rows(counts16[0], 1), rows(counts16[1], 2), rows(counts16[2], 3), rows(2, 4), null
        );
        var empty8 = ends8(none, none, none, null);
        assertEquals(65_535, longest16.writtenByField().length);
        assertWrittenAlike(new HeldTables(empty8, longest16));
        assertRejectedAlike(new HeldTables(empty8, longest16.withExtra((short) 7)), OffsetType.UINT16, 65_536);
    }

    private static void assertWrittenAlike(HeldTables held) {
        var bytes = Held.serialize(held.fields());

        assertArrayEquals(held.builder().bytes(), bytes, "TableBuilder");
        assertArrayEquals(held.writtenByField(), bytes, "By field");
        assertEquals(held.fields(), read(new Held(bytes)));
    }

    private static void assertRejectedAlike(HeldTables held, OffsetType offsetType, long length) {
        assertRejectedAlike(() -> Held.serialize(held.fields()), held::writtenByField, offsetType, length);
        assertRejectedAlike(
            () -> Held.serializeInto(held.fields(), new byte[1 << 17]),
            held::writtenByField,
            offsetType,
            length
        );
        assertEquals(offsetType, assertThrows(BuildException.class, held::builder).offsetType());
    }

    /**
     * Asserts that the generated code rejects a table as too long for {@code offsetType} at
     * {@code length} bytes, with what the sizer reports of the same fields added one by one
     */
    private static void assertRejectedAlike(
        Supplier<?> generated,
        Supplier<?> byField,
        OffsetType offsetType,
        long length
    ) {
        var thrown = assertThrows(BuildException.class, generated::get);
        var expected = assertThrows(BuildException.class, byField::get);

        assertEquals(BuildException.Kind.TOO_LONG, thrown.kind());
        assertEquals(offsetType, thrown.offsetType());
        assertEquals(length, thrown.length());
        assertEquals(expected.index(), thrown.index());
        assertEquals(expected.getMessage(), thrown.getMessage());
    }

    /**
     * {@return how many items three vectors hold in a table of exactly {@code length} bytes}, whose
     * length {@code lengthOf} gives for any counts, and grows by a constant with each item of a
     * vector. The counts with the fewest empty vectors, and then the most even ones.
     */
    private static int[] countsFilling(int length, Lengths lengthOf) {
        var base = lengthOf.of(0, 0, 0);
        var room = length - base;
        var first = lengthOf.of(1, 0, 0) - base;
        var second = lengthOf.of(0, 1, 0) - base;
        var third = lengthOf.of(0, 0, 1) - base;

        int @Nullable [] best = null;
        for (var a = 0; a * first <= room; a++) {
            for (var b = 0; a * first + b * second <= room; b++) {
                var rest = room - a * first - b * second;
                if (rest % third != 0) {
                    continue;
                }

                var counts = new int[] {a, b, rest / third};
                if (best == null || evenness(counts) > evenness(best)) {
                    best = counts;
                }
            }
        }

        return Objects.requireNonNull(best, "No counts fill the table");
    }

    /** {@return a rank of counts}: first by how many aren't 0, and then by the smallest of them */
    private static long evenness(int[] counts) {
        var present = Arrays.stream(counts).filter(count -> count > 0).count();

        return present << Integer.SIZE | Arrays.stream(counts).min().orElse(0);
    }

    @FunctionalInterface
    private interface Lengths {
        int of(int first, int second, int third);
    }

    /**
     * {@return the end of the last item of a table's last vector that has any, from the table's
     * start}: the vector's position, from its offset, and the last of its ends, which follows its
     * count and the other ends
     */
    private static int lastEnd(byte[] bytes, Ends ends) {
        var width = ends.offsets().size();
        var last = -1;
        for (var index = 0; index < ends.vectors().size(); index++) {
            if (!ends.vectors().get(index).rows().isEmpty()) {
                last = index;
            }
        }

        var vector = unsigned(bytes, last * width, width);
        var count = unsigned(bytes, vector, width);
        assertEquals(ends.vectors().get(last).rows().size(), count);

        return vector + unsigned(bytes, vector + count * width, width);
    }

    private static int unsigned(byte[] bytes, int at, int width) {
        var value = 0;
        for (var index = width - 1; index >= 0; index--) {
            value = value << Byte.SIZE | Byte.toUnsignedInt(bytes[at + index]);
        }

        return value;
    }

    // Rows

    @Provide
    Arbitrary<List<byte[]>> rows() {
        return Arbitraries.bytes().array(byte[].class).ofSize(ROW_LENGTH).list().ofMaxSize(6);
    }

    /** As many rows as three vectors of them hold in a table of uint8 offsets */
    @Provide
    Arbitrary<List<byte[]>> fewRows() {
        return Arbitraries.bytes().array(byte[].class).ofSize(ROW_LENGTH).list().ofMaxSize(2);
    }

    @Provide
    Arbitrary<Optional<Short>> extras() {
        return Arbitraries.shorts().between((short) 0, (short) 255).optional();
    }

    /** {@return {@code count} rows that differ from one another}, and from those of another seed */
    private static List<byte[]> rows(int count, int seed) {
        var random = new Random(seed);
        var rows = new ArrayList<byte[]>(count);
        for (var index = 0; index < count; index++) {
            var row = new byte[ROW_LENGTH];
            random.nextBytes(row);
            rows.add(row);
        }

        return rows;
    }

    private static List<byte[]> skip(List<byte[]> rows, int count) {
        return rows.subList(Math.min(count, rows.size()), rows.size());
    }

    private static int id(byte[] row) {
        return uint16(row, 0);
    }

    private static boolean flag(byte[] row) {
        return row[8] != 0;
    }

    private static short uint8(byte[] row, int at) {
        return (short) Byte.toUnsignedInt(row[at]);
    }

    private static int uint16(byte[] row, int at) {
        return Byte.toUnsignedInt(row[at]) | Byte.toUnsignedInt(row[at + 1]) << Byte.SIZE;
    }

    // A pair takes the three bytes at its place in a row, of which a Pair8 holds the first two

    private static Pair8.Fields pair8(byte[] row, int at) {
        return new Pair8.Fields(uint8(row, at), uint8(row, at + 1));
    }

    private static Pair16.Fields pair16(byte[] row, int at) {
        return new Pair16.Fields(uint8(row, at), uint16(row, at + 1));
    }

    private static Pair32.Fields pair32(byte[] row, int at) {
        return new Pair32.Fields(uint8(row, at), uint16(row, at + 1));
    }

    private static Pair8.Fields fieldsOf(Pair8 pair) {
        return new Pair8.Fields(pair.a(), pair.b());
    }

    private static Pair16.Fields fieldsOf(Pair16 pair) {
        return new Pair16.Fields(pair.a(), pair.b());
    }

    private static Pair32.Fields fieldsOf(Pair32 pair) {
        return new Pair32.Fields(pair.a(), pair.b());
    }

    // The same tables, built

    private static TableLayout layout(OffsetType offsets) {
        return TableLayout.builder().offsetType(offsets).build();
    }

    /** {@return a builder of an item of {@code offsets}}, whose second pair has those of {@code other} */
    private static TableBuilder itemBuilder(byte[] row, OffsetType offsets, OffsetType other) {
        var item = new TableBuilder(4, layout(offsets));
        item.setUint16(id(row));
        item.setTable(pairBuilder(row, 2, offsets));
        item.setTable(pairBuilder(row, 5, other));
        item.setUint8((short) (flag(row) ? 1 : 0));

        return item;
    }

    private static TableBuilder pairBuilder(byte[] row, int at, OffsetType offsets) {
        var pair = new TableBuilder(2, layout(offsets));
        pair.setUint8(uint8(row, at));
        if (offsets == OffsetType.UINT8) {
            pair.setUint8(uint8(row, at + 1));
        } else {
            pair.setUint16(uint16(row, at + 1));
        }

        return pair;
    }

    /**
     * A table of items: its generated fields from a row, and read back from the table, its builder,
     * and the generated methods that size and write it field by field in its parent's
     */
    private record Kind<F, I>(
        Function<byte[], F> toFields,
        Function<I, F> readFields,
        Function<byte[], TableBuilder> builder,
        BiConsumer<TableSizer, F> size,
        BiConsumer<TableWriter, F> write
    ) {
        List<F> fields(List<byte[]> rows) {
            return rows.stream().map(toFields).toList();
        }

        List<F> read(List<I> items) {
            return items.stream().map(readFields).toList();
        }
    }

    /** A vector of the items of a kind, one for each row */
    private record Items<F, I>(Kind<F, I> kind, List<byte[]> rows) {
        List<F> fields() {
            return kind.fields(rows);
        }

        void set(TableBuilder parent) {
            parent.setVector(rows.stream().map(kind.builder()).toList());
        }

        void size(TableSizer sizer) {
            sizer.addVector(rows.size());
            for (var item : fields()) {
                kind.size().accept(sizer, item);
            }
        }

        void write(TableWriter writer, int index) {
            var vector = writer.setVector(index, rows.size());
            var written = 0;
            for (var item : fields()) {
                kind.write().accept(writer, item);
                writer.setItemEnd(vector, written++);
            }
        }
    }

    /** A table of {@code offsets} that holds the vectors, and then a byte that may be absent */
    private record Ends(OffsetType offsets, List<Items<?, ?>> vectors, @Nullable Short extra) {
        Ends withExtra(short extra) {
            return new Ends(offsets, vectors, extra);
        }

        int fieldCount() {
            return vectors.size() + 1;
        }

        TableBuilder builder() {
            var builder = new TableBuilder(fieldCount(), layout(offsets));
            vectors.forEach(vector -> vector.set(builder));
            if (extra == null) {
                builder.setAbsent();
            } else {
                builder.setUint8(extra);
            }

            return builder;
        }

        /** Adds the fields to the table's sizer, after its start */
        void size(TableSizer sizer) {
            vectors.forEach(vector -> vector.size(sizer));
            if (extra != null) {
                sizer.addUint8();
            }
        }

        /** Writes the fields with the table's writer, after its start */
        void write(TableWriter writer) {
            for (var index = 0; index < vectors.size(); index++) {
                vectors.get(index).write(writer, index);
            }

            if (extra == null) {
                writer.setAbsent(vectors.size());
            } else {
                writer.setUint8(vectors.size(), extra);
            }
        }

        /** {@return the table as a message}, its vectors written item by item and field by field */
        byte[] writtenByField() {
            var sizer = new TableSizer(fieldCount(), layout(offsets));
            size(sizer);

            var writer = sizer.writer();
            write(writer);

            return writer.bytes();
        }

        @SuppressWarnings("unchecked")
        <F> List<F> fieldsOf(int vector) {
            return (List<F>) vectors.get(vector).fields();
        }
    }

    private static Ends ends8(List<byte[]> same, List<byte[]> wider, List<byte[]> widest, @Nullable Short extra) {
        return new Ends(
            OffsetType.UINT8,
            List.of(new Items<>(ITEM8_IN8, same), new Items<>(ITEM16_IN8, wider), new Items<>(ITEM32_IN8, widest)),
            extra
        );
    }

    private static Ends8.Fields ends8Fields(Ends ends) {
        return new Ends8.Fields(ends.fieldsOf(0), ends.fieldsOf(1), ends.fieldsOf(2), ends.extra());
    }

    private static Held8.Fields held8Fields(Ends ends) {
        return new Held8.Fields(ends.fieldsOf(0), ends.fieldsOf(1), ends.fieldsOf(2), ends.extra());
    }

    private static Ends ends16(
        List<byte[]> narrower,
        List<byte[]> same,
        List<byte[]> wider,
        @Nullable Short extra
    ) {
        return new Ends(
            OffsetType.UINT16,
            List.of(
                new Items<>(ITEM8_IN16, narrower),
                new Items<>(ITEM16_IN16, same),
                new Items<>(ITEM32_IN16, wider)
            ),
            extra
        );
    }

    private static Ends16.Fields ends16Fields(Ends ends) {
        return new Ends16.Fields(ends.fieldsOf(0), ends.fieldsOf(1), ends.fieldsOf(2), ends.extra());
    }

    /** The vectors of an {@code Ends16}, and one of the items that vectors of uint32 ends hold too */
    private static Ends held16(
        List<byte[]> narrower,
        List<byte[]> same,
        List<byte[]> wider,
        List<byte[]> shared,
        @Nullable Short extra
    ) {
        return new Ends(
            OffsetType.UINT16,
            List.of(
                new Items<>(ITEM8_IN16, narrower),
                new Items<>(ITEM16_IN16, same),
                new Items<>(ITEM32_IN16, wider),
                new Items<>(SHARED, shared)
            ),
            extra
        );
    }

    private static Held16.Fields held16Fields(Ends ends) {
        return new Held16.Fields(
            ends.fieldsOf(0),
            ends.fieldsOf(1),
            ends.fieldsOf(2),
            ends.fieldsOf(3),
            ends.extra()
        );
    }

    /** A {@code Held}: a table of uint8 offsets and one of uint16 offsets in a message of uint32 offsets */
    private record HeldTables(Ends ends8, Ends ends16) {
        Held.Fields fields() {
            return new Held.Fields(held8Fields(ends8), held16Fields(ends16));
        }

        TableBuilder builder() {
            var builder = new TableBuilder(2);
            builder.setTable(ends8.builder());
            builder.setTable(ends16.builder());

            return builder;
        }

        byte[] writtenByField() {
            var tables = List.of(ends8, ends16);

            var sizer = new TableSizer(tables.size());
            for (var table : tables) {
                sizer.addTable(1);
                var parent = sizer.startTable(table.fieldCount(), table.offsets());
                table.size(sizer);
                sizer.endTableWithOffsetType(parent);
            }

            var writer = sizer.writer();
            for (var index = 0; index < tables.size(); index++) {
                var table = tables.get(index);
                writer.setTable(index, 1);
                var parent = writer.startTable(table.fieldCount(), table.offsets());
                table.write(writer);
                writer.endTableWithOffsetType(parent);
            }

            return writer.bytes();
        }
    }

    // The fields read back through each table's getters

    private static Ends8.Fields read(Ends8 message) {
        return new Ends8.Fields(
            ITEM8_IN8.read(message.same()),
            ITEM16_IN8.read(message.wider()),
            ITEM32_IN8.read(message.widest()),
            message.hasExtra() ? message.extra() : null
        );
    }

    private static Ends16.Fields read(Ends16 message) {
        return new Ends16.Fields(
            ITEM8_IN16.read(message.narrower()),
            ITEM16_IN16.read(message.same()),
            ITEM32_IN16.read(message.wider()),
            message.hasExtra() ? message.extra() : null
        );
    }

    private static Held.Fields read(Held message) {
        var ends8 = message.ends8();
        var ends16 = message.ends16();

        return new Held.Fields(
            new Held8.Fields(
                ITEM8_IN8.read(ends8.same()),
                ITEM16_IN8.read(ends8.wider()),
                ITEM32_IN8.read(ends8.widest()),
                ends8.hasExtra() ? ends8.extra() : null
            ),
            new Held16.Fields(
                ITEM8_IN16.read(ends16.narrower()),
                ITEM16_IN16.read(ends16.same()),
                ITEM32_IN16.read(ends16.wider()),
                SHARED.read(ends16.shared()),
                ends16.hasExtra() ? ends16.extra() : null
            )
        );
    }
}
