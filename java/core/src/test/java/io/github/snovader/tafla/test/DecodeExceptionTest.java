package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import org.junit.jupiter.api.function.Executable;

import java.nio.ByteOrder;
import java.nio.charset.*;
import java.util.*;

import static io.github.snovader.tafla.test.DecodeAssertions.*;
import static org.junit.jupiter.api.Assertions.*;

/** Reading untrusted bytes returns values or throws {@link DecodeException}, and nothing else */
public class DecodeExceptionTest {
    // Every length of each table, so fewer of them
    @Property(tries = 250)
    void reading_a_truncated_table_returns_the_described_values_or_throws_DecodeException(
        @ForAll("tables") TableDescription table
    ) {
        var bytes = Tables.build(table).bytes();
        var fields = table.fields();

        for (int length = 0; length < bytes.length; length++) {
            // A copy, so that no read can reach the bytes after the cut
            var reader = DescriptionReader.lenient(Arrays.copyOf(bytes, length), table.layout());

            assertValuesOrDecodeException(() -> assertEquals(table.version(), reader.readHeader()));
            for (int index = 0; index < fields.size(); index++) {
                var field = fields.get(index);
                var fieldIndex = index;

                assertValuesOrDecodeException(() -> assertEquals(field, reader.readRootField(fieldIndex, field)));
            }
        }
    }

    @Property
    void reading_a_table_with_overwritten_bytes_returns_values_or_throws_DecodeException(
        @ForAll("tables") TableDescription table,
        @ForAll @IntRange(min = 0, max = Integer.MAX_VALUE) int at,
        @ForAll @Size(min = 1, max = 4) byte[] overwrite
    ) {
        var bytes = Tables.build(table).bytes();
        Assume.that(bytes.length > 0);

        // Any position in the table, and as many of the bytes as fit after it
        var position = at % bytes.length;
        System.arraycopy(overwrite, 0, bytes, position, Math.min(overwrite.length, bytes.length - position));

        var reader = DescriptionReader.lenient(bytes, table.layout());
        var fields = table.fields();

        assertValuesOrDecodeException(reader::readHeader);
        for (int index = 0; index < fields.size(); index++) {
            var fieldIndex = index;
            assertValuesOrDecodeException(() -> reader.readRootField(fieldIndex, fields.get(fieldIndex)));
        }
    }

    @Property
    void reading_any_bytes_with_any_getter_returns_a_value_or_throws_DecodeException(
        @ForAll @Size(max = 64) byte[] bytes,
        @ForAll("layouts") LayoutDescription layout,
        @ForAll("getters") Getter getter,
        @ForAll("positions") Position position
    ) {
        var reader = new TableReader(bytes, layout.tableLayout());

        assertValuesOrDecodeException(reader::getSize);
        if (layout.versioned()) {
            assertValuesOrDecodeException(reader::getVersion);
        }

        assertValuesOrDecodeException(() -> getter.read().at(reader, position.of(reader)));
    }

    @Property
    void finding_a_vector_item_from_any_count_finds_it_within_the_bytes_or_throws_DecodeException(
        @ForAll @Size(max = 64) byte[] bytes,
        @ForAll("layouts") LayoutDescription layout,
        @ForAll @IntRange(min = 0, max = 72) int position,
        @ForAll @IntRange(min = 1) int count,
        @ForAll @IntRange(min = 0, max = 20) int at
    ) {
        // A count other than the vector's reads other bytes as the item's ends
        var reader = new TableReader(bytes, layout.tableLayout());
        var index = Math.min(at, count - 1);

        assertValuesOrDecodeException(() -> {
            var item = reader.getVectorItemOffset(position, count, index);
            assertTrue(item >= position && item <= bytes.length, () -> "Item " + index + " at " + item);
        });
    }

    @Property
    void a_vector_items_end_from_any_index_and_start_lies_within_the_bytes_or_throws_DecodeException(
        @ForAll @Size(max = 64) byte[] bytes,
        @ForAll("layouts") LayoutDescription layout,
        @ForAll @IntRange(min = 0, max = 72) int position,
        @ForAll @IntRange(min = -2, max = 20) int index,
        @ForAll("nearPositions") int start
    ) {
        // An index past the count, or a start other than the previous item's end, reads other bytes
        // as the item's end, or checks it against another start
        var reader = new TableReader(bytes, layout.tableLayout());

        assertValuesOrDecodeException(() -> {
            var end = reader.getVectorItemEnd(position, index, start);
            assertTrue(end >= start && end <= bytes.length, () -> "Item " + index + " ends at " + end);
        });
    }

    @Property
    void reading_a_vectors_items_in_order_finds_them_within_the_bytes_or_throws_DecodeException(
        @ForAll @Size(max = 64) byte[] bytes,
        @ForAll("layouts") LayoutDescription layout,
        @ForAll @IntRange(min = 0, max = 72) int position
    ) {
        // As a generated vector view's iterator reads them, from where the items start
        var reader = new TableReader(bytes, layout.tableLayout());

        assertValuesOrDecodeException(() -> {
            var count = reader.getVectorLength(position);
            var start = reader.getVectorItemsStart(position, count);
            assertTrue(start > position && start <= bytes.length, "The items start within the bytes");

            for (int index = 0; index < count; index++) {
                var item = start;
                start = reader.getVectorItemEnd(position, index, item);
                assertTrue(start >= item && start <= bytes.length, "Item " + index + " ends within the bytes");
            }
        });
    }

    @Property
    void a_scalar_read_outside_the_bytes_throws_DecodeException_naming_the_read_and_the_bytes_available(
        @ForAll @Size(max = 16) byte[] bytes,
        @ForAll ScalarType type,
        @ForAll("nearPositions") int position
    ) {
        Assume.that(position < 0 || (long) position + type.size() > bytes.length);

        var reader = new TableReader(bytes);
        var exception = assertThrows(DecodeException.class, () -> type.read(reader, position));

        assertEquals(
            String.format("Read exceeds the supplied buffer: %d bytes at %d of %d", type.size(), position, bytes.length),
            exception.getMessage()
        );
    }

    @Example
    void should_throw_DecodeException_for_invalid_strings() {
        var invalid = List.of(
            new byte[] {(byte) 0x80}, // A lone continuation byte
            new byte[] {(byte) 0xE2, (byte) 0x82}, // A truncated sequence
            new byte[] {(byte) 0xC0, (byte) 0xAF}, // An overlong encoding
            new byte[] {(byte) 0xED, (byte) 0xA0, (byte) 0x80}, // An encoded surrogate
            new byte[] {(byte) 0xEF, (byte) 0xBF, (byte) 0xBD, (byte) 0xFF} // U+FFFD, then an invalid byte
        );

        for (var utf8 : invalid) {
            var reader = new TableReader(stringTable(utf8));

            assertThrowsForInvalidUtf8(() -> reader.getString(0));
        }
    }

    /**
     * Bytes that are mostly UTF-8, of 0 to about 140 bytes, with the forms that a decoder must
     * reject among them, read as a string field and as the one string of a vector of strings,
     * which has no count of its own
     */
    @Property(tries = 2000)
    void any_string_reads_as_a_strict_decoder_decodes_it_or_throws_DecodeException(
        @ForAll("mostlyUtf8") byte[] utf8
    ) {
        var reader = new TableReader(stringTable(utf8));
        var vectorReader = new TableReader(stringVectorTable(utf8));

        String expected;
        try {
            expected = StandardCharsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(utf8)).toString();
        } catch (CharacterCodingException ex) {
            assertThrowsForInvalidUtf8(() -> reader.getString(0));
            assertThrowsForInvalidUtf8(() -> vectorReader.getStringVector(0));
            assertThrowsForInvalidUtf8(() -> vectorReader.getStringVectorItem(0, 1, 0));
            return;
        }

        assertEquals(expected, reader.getString(0));
        assertArrayEquals(new String[] {expected}, vectorReader.getStringVector(0));
        assertEquals(expected, vectorReader.getStringVectorItem(0, 1, 0));
    }

    private static void assertThrowsForInvalidUtf8(Executable read) {
        var exception = assertThrows(DecodeException.class, read);
        assertInstanceOf(CharacterCodingException.class, exception.getCause());
    }

    @Provide
    Arbitrary<byte[]> mostlyUtf8() {
        var pieces = Arbitraries.frequencyOf(
            // ASCII runs, so that a non-ASCII byte lands at any offset
            Tuple.of(4, Arbitraries.bytes().between((byte) 0, (byte) 0x7f).array(byte[].class).ofMaxSize(17)),
            Tuple.of(4, validCodePoints().map(DecodeExceptionTest::utf8Of)),
            // A truncated sequence: a valid one without its last bytes
            Tuple.of(1, validCodePoints().filter(codePoint -> codePoint >= 0x80).flatMap(codePoint -> {
                var utf8 = utf8Of(codePoint);
                return Arbitraries.integers().between(1, utf8.length - 1).map(length -> Arrays.copyOf(utf8, length));
            })),
            Tuple.of(1, Arbitraries.bytes().map(b -> new byte[] {b})),
            Tuple.of(1, Arbitraries.of(INVALID_SEQUENCES))
        );

        return pieces.list().ofMaxSize(40).map(DecodeExceptionTest::concatenate).filter(bytes -> bytes.length <= 140);
    }

    private static Arbitrary<Integer> validCodePoints() {
        return Arbitraries.oneOf(
            Arbitraries.integers().between(0x80, 0x7ff),
            Arbitraries.integers().between(0x800, 0xffff).filter(codePoint -> !Character.isSurrogate((char) (int) codePoint)),
            Arbitraries.integers().between(0x1_0000, Character.MAX_CODE_POINT),
            // The bounds of each length, U+FEFF, and U+FFFD, which a reader must tell from bytes
            // that the JDK replaces with it
            Arbitraries.of(0x7f, 0x80, 0x7ff, 0x800, 0xd7ff, 0xe000, 0xfeff, 0xfffd, 0xffff, 0x1_0000, 0x10_ffff)
        );
    }

    private static byte[] utf8Of(int codePoint) {
        return Character.toString(codePoint).getBytes(StandardCharsets.UTF_8);
    }

    private static byte[] concatenate(List<byte[]> pieces) {
        var bytes = new java.io.ByteArrayOutputStream();
        pieces.forEach(bytes::writeBytes);

        return bytes.toByteArray();
    }

    /** A table of one string, its count and then its bytes */
    private static byte[] stringTable(byte[] utf8) {
        return java.nio.ByteBuffer.allocate(Integer.BYTES + utf8.length)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(utf8.length)
            .put(utf8)
            .array();
    }

    /** A table of one vector of one string: its count, the string's end, and then its bytes */
    private static byte[] stringVectorTable(byte[] utf8) {
        var itemsStart = 2 * Integer.BYTES;

        return java.nio.ByteBuffer.allocate(itemsStart + utf8.length)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(1)
            .putInt(itemsStart + utf8.length)
            .put(utf8)
            .array();
    }

    /** Forms that no UTF-8 holds, which the reader must reject wherever they are */
    private static final List<byte[]> INVALID_SEQUENCES = List.of(
        new byte[] {(byte) 0x80}, // A lone continuation byte
        new byte[] {(byte) 0xbf},
        new byte[] {(byte) 0xc0, (byte) 0xaf}, // Overlong forms of 2, 3 and 4 bytes
        new byte[] {(byte) 0xc1, (byte) 0xbf},
        new byte[] {(byte) 0xe0, (byte) 0x80, (byte) 0xaf},
        new byte[] {(byte) 0xe0, (byte) 0x9f, (byte) 0xbf},
        new byte[] {(byte) 0xf0, (byte) 0x80, (byte) 0x80, (byte) 0xaf},
        new byte[] {(byte) 0xf0, (byte) 0x8f, (byte) 0xbf, (byte) 0xbf},
        new byte[] {(byte) 0xed, (byte) 0xa0, (byte) 0x80}, // Encoded surrogates, high and low
        new byte[] {(byte) 0xed, (byte) 0xbf, (byte) 0xbf},
        new byte[] {(byte) 0xed, (byte) 0xa0, (byte) 0xbd, (byte) 0xed, (byte) 0xb8, (byte) 0x80}, // An encoded pair
        new byte[] {(byte) 0xf4, (byte) 0x90, (byte) 0x80, (byte) 0x80}, // Past U+10FFFF
        new byte[] {(byte) 0xf5, (byte) 0x80, (byte) 0x80, (byte) 0x80},
        new byte[] {(byte) 0xf8, (byte) 0x88, (byte) 0x80, (byte) 0x80, (byte) 0x80},
        new byte[] {(byte) 0xff},
        new byte[] {(byte) 0xe2, (byte) 0x28, (byte) 0xa1} // A lead byte followed by ASCII
    );

    @Example
    void should_read_U_FFFD_and_a_leading_U_FEFF_in_the_bytes_as_themselves() {
        for (var string : List.of("\uFFFD", "a\uFFFD", "\uFEFFa", "\uFEFF\u4e00", "\uFEFF" + "a".repeat(100))) {
            var reader = new TableReader(stringTable(string.getBytes(StandardCharsets.UTF_8)));

            assertEquals(string, reader.getString(0));
        }
    }

    @Example
    void should_throw_DecodeException_for_a_vector_item_that_ends_before_it_starts() {
        // A count of 2 puts the first item after the ends, at 12, but it ends at 11
        var reader = new TableReader(new byte[] {2, 0, 0, 0, 11, 0, 0, 0, 12, 0, 0, 0});

        var exception = assertThrows(DecodeException.class, () -> reader.getVector(0));
        assertEquals("The vector item at 12 ends before it starts, at 11", exception.getMessage());
        assertThrows(DecodeException.class, () -> reader.getVectorOffsets(0));
        assertThrows(DecodeException.class, () -> reader.getVectorOffset(0, 0));
        exception = assertThrows(
            DecodeException.class,
            () -> reader.getVectorItemEnd(0, 0, reader.getVectorItemsStart(0, 2))
        );
        assertEquals("The vector item at 12 ends before it starts, at 11", exception.getMessage());
    }

    @Example
    void should_throw_DecodeException_for_a_vector_item_that_ends_past_the_bytes() {
        // A vector of one item, which would end at 9 from the vector's position, of 8 bytes
        var reader = new TableReader(new byte[] {1, 0, 0, 0, 9, 0, 0, 0});

        var exception = assertThrows(DecodeException.class, () -> reader.getVectorOffset(0, 0));
        assertEquals("Read exceeds the supplied buffer: 1 bytes at 8 of 8", exception.getMessage());
        assertThrows(DecodeException.class, () -> reader.getVectorOffsets(0));
        assertThrows(DecodeException.class, () -> reader.getVector(0));
        exception = assertThrows(
            DecodeException.class,
            () -> reader.getVectorItemEnd(0, 0, reader.getVectorItemsStart(0, 1))
        );
        assertEquals("Read exceeds the supplied buffer: 1 bytes at 8 of 8", exception.getMessage());
    }

    @Example
    void should_throw_DecodeException_for_a_struct_or_structs_past_the_bytes() {
        // A count of 2 and then 5 bytes, which hold one struct of 3 bytes but not two
        var reader = new TableReader(new byte[] {2, 0, 0, 0, 1, 2, 3, 4, 5});

        var exception = assertThrows(DecodeException.class, () -> reader.getStructArray(0, 3));
        assertEquals("Read exceeds the supplied buffer: 6 bytes at 4 of 9", exception.getMessage());
        exception = assertThrows(DecodeException.class, () -> reader.getStruct(4, 6));
        assertEquals("Read exceeds the supplied buffer: 6 bytes at 4 of 9", exception.getMessage());
        assertThrows(DecodeException.class, () -> reader.getStruct(-1, 1));
        assertThrows(DecodeException.class, () -> reader.getStruct(Integer.MAX_VALUE, 1));
        assertEquals(5, reader.getStruct(4, 5).remaining());
    }

    @Example
    void should_throw_DecodeException_for_an_offset_or_count_beyond_the_largest_int() {
        // 2^32 - 1, which once threw an AssertionError as an offset, and then four bytes
        var bytes = new byte[] {-1, -1, -1, -1, 0, 0, 0, 0};

        assertThrows(DecodeException.class, () -> new TableReader(bytes).rootOffset(0));
        assertThrows(DecodeException.class, () -> new TableReader(bytes).fieldOffset(0, 0));
        assertThrows(DecodeException.class, () -> new TableReader(bytes).getInt8Array(0));
        assertEquals(4294967295L, new TableReader(bytes, TableLayout.builder().sized(true).build()).getSize());
    }

    @Provide
    Arbitrary<TableDescription> tables() {
        return Descriptions.tables();
    }

    @Provide
    Arbitrary<LayoutDescription> layouts() {
        return Descriptions.layouts();
    }

    /** A getter of {@link TableReader}'s, which shows as its type when a property fails */
    record Getter(String type, Read read) {
        @Override
        public String toString() {
            return type;
        }
    }

    @FunctionalInterface
    interface Read {
        void at(TableReader reader, int position);
    }

    @Provide
    Arbitrary<Getter> getters() {
        var getters = new ArrayList<Getter>();
        for (var type : ScalarType.values()) {
            getters.add(new Getter(type.jsonName(), type::read));
            getters.add(new Getter(type.jsonName() + "[]", type::readArray));
        }

        getters.add(new Getter("bool[]", TableReader::getBoolArray));
        getters.add(new Getter("string", TableReader::getString));
        getters.add(new Getter("struct of 9 bytes", (reader, position) -> reader.getStruct(position, 9)));
        getters.add(new Getter("structs of 3 bytes", (reader, position) -> reader.getStructArray(position, 3)));
        getters.add(new Getter("vector", TableReader::getVector));
        getters.add(new Getter("vector length", TableReader::getVectorLength));
        getters.add(new Getter("vector offsets", TableReader::getVectorOffsets));
        getters.add(new Getter("last vector offset", DecodeExceptionTest::getLastVectorOffset));
        getters.add(new Getter("vector offsets from the count", DecodeExceptionTest::getEachVectorItemOffset));
        getters.add(new Getter("vector of strings", TableReader::getStringVector));
        getters.add(new Getter("last string of a vector", DecodeExceptionTest::getLastStringVectorItem));
        getters.add(new Getter("strings of a vector from the count", DecodeExceptionTest::getEachStringVectorItem));
        getters.add(new Getter("strings of a vector in order", DecodeExceptionTest::iterateStringVector));

        return Arbitraries.of(getters);
    }

    /** Reads the last string of a vector of strings, from the ends before and after it, if it has any */
    private static void getLastStringVectorItem(TableReader reader, int position) {
        var length = reader.getVectorLength(position);
        if (length > 0) {
            reader.getStringVectorItem(position, length, length - 1);
        }
    }

    /**
     * Reads each string of a vector of strings from its count, read once, as a
     * {@link StringVector}'s {@code get()} does, and each on its own, so that a string that throws
     * leaves the others to read
     */
    private static void getEachStringVectorItem(TableReader reader, int position) {
        var count = reader.getVectorLength(position);
        for (int index = 0; index < count; index++) {
            var itemIndex = index;
            assertValuesOrDecodeException(() -> reader.getStringVectorItem(position, count, itemIndex));
        }
    }

    /**
     * Reads each string of a vector of strings in order, through a {@link StringVector}'s iterator,
     * and goes on after a string that throws
     */
    private static void iterateStringVector(TableReader reader, int position) {
        var strings = new StringVector(reader, position).iterator();
        while (strings.hasNext()) {
            assertValuesOrDecodeException(strings::next);
        }
    }

    /** Finds the last item of a vector, which reads the ends before and after it, if it has any */
    private static void getLastVectorOffset(TableReader reader, int position) {
        var length = reader.getVectorLength(position);
        if (length > 0) {
            reader.getVectorOffset(position, length - 1);
        }
    }

    /**
     * Finds each item of a vector from its count, read once, as a view of the vector does, and each
     * on its own, so that an item that throws leaves the others to find
     */
    private static void getEachVectorItemOffset(TableReader reader, int position) {
        var count = reader.getVectorLength(position);
        for (int index = 0; index < count; index++) {
            var itemIndex = index;
            assertValuesOrDecodeException(() -> reader.getVectorItemOffset(position, count, itemIndex));
        }
    }

    /** Where a getter reads: at a root field's offset, at the offset of a field of a nested table, or anywhere */
    sealed interface Position {
        int of(TableReader reader);

        record RootOffset(int index) implements Position {
            @Override
            public int of(TableReader reader) {
                return reader.rootOffset(index);
            }
        }

        /** A field of the table at root field {@code tableIndex}, read in place */
        record FieldOffset(int tableIndex, int index) implements Position {
            @Override
            public int of(TableReader reader) {
                return reader.fieldOffset(reader.rootOffset(tableIndex), index);
            }
        }

        record At(int position) implements Position {
            @Override
            public int of(TableReader reader) {
                return position;
            }
        }
    }

    @Provide
    Arbitrary<Position> positions() {
        var indices = Arbitraries.frequencyOf(
            Tuple.of(4, Arbitraries.integers().between(0, 16)),
            Tuple.of(1, Arbitraries.integers())
        );

        return Arbitraries.oneOf(
            indices.map(Position.RootOffset::new),
            Combinators.combine(indices, indices).as(Position.FieldOffset::new),
            nearPositions().map(Position.At::new)
        );
    }

    /** {@return positions mostly within or around a few dozen bytes, and sometimes any int} */
    @Provide
    Arbitrary<Integer> nearPositions() {
        return Arbitraries.frequencyOf(
            Tuple.of(4, Arbitraries.integers().between(-8, 72)),
            Tuple.of(1, Arbitraries.integers())
        );
    }
}
