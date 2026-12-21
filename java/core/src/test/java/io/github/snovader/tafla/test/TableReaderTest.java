package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;

import java.nio.ByteOrder;
import java.nio.ReadOnlyBufferException;
import java.nio.charset.*;
import java.util.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Tests of {@link TableReader}'s reads, from bytes that the JDK's own little-endian buffer writes as
 * {@code SPEC.md} lays them out, so that they don't depend on tafla's writers.
 */
public class TableReaderTest {
    /**
     * Values are written after {@code start} bytes, so that scalars, and the views of arrays and
     * structs, lie at any alignment and start within the bytes, as in tables
     */
    @Property
    void a_buffer_reads_back_any_value_written_little_endian_at_its_position(
        @ForAll("values") FieldDescription field,
        @ForAll("layouts") LayoutDescription layout,
        @ForAll @IntRange(max = 9) int start
    ) {
        // A vector of strings' ends count its bytes, which may be more than uint8 holds
        Assume.that(Descriptions.maxLength(field, layout.width()) <= layout.offsetType().maxValue());

        assertReadsBack(field, layout, start);
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void a_buffer_reads_back_the_limits_of_every_type_as_scalars_and_in_arrays(@ForAll("limits") ScalarField limit) {
        var layout = LayoutDescription.headerless(OffsetType.UINT32);

        assertReadsBack(limit, layout, 0);
        assertReadsBack(new ArrayField(limit.type(), new long[] {limit.value()}), layout, 0);
    }

    private static void assertReadsBack(FieldDescription field, LayoutDescription layout, int start) {
        var bytes = new byte[start + (int) Descriptions.maxLength(field, layout.width())];
        Arrays.fill(bytes, 0, start, (byte) 0xff);
        put(littleEndian(bytes).position(start), field, layout.width());
        var reader = new TableReader(bytes, layout.tableLayout());

        assertEquals(field, readAt(reader, start, field));

        // After a count of 1 or 2 bytes, the elements aren't aligned
        if (field instanceof ArrayField array) {
            assertArrayEquals(array.values(), array.type().readArrayView(reader, start));
        }
    }

    /**
     * {@return the scalar, array, array of bools, string, struct, array of structs or vector of
     * strings of the field's type at {@code position}}
     */
    private static FieldDescription readAt(TableReader reader, int position, FieldDescription field) {
        return switch (field) {
            case ScalarField scalar -> new ScalarField(scalar.type(), scalar.type().read(reader, position));
            case ArrayField array -> new ArrayField(array.type(), array.type().readArray(reader, position));
            case BoolArrayField ignored -> new BoolArrayField(reader.getBoolArray(position));
            case StringField ignored -> new StringField(reader.getString(position));
            case StructField struct -> StructBytes.read(reader, position, struct.types());
            case StructArrayField array -> StructBytes.readArray(reader, position, array.fields());
            case StringVectorField ignored -> new StringVectorField(List.of(reader.getStrings(position)));
            default -> throw new IllegalArgumentException("Not a value: " + field);
        };
    }

    @Property
    void a_buffer_reads_every_item_of_any_vector(
        @ForAll @Size(max = 10) List<@Size(max = 20) byte[]> items,
        @ForAll OffsetType offsetType
    ) {
        // At most 244 bytes, which even uint8 ends hold
        var width = offsetType.size();
        var byteLength = (items.size() + 1) * width + items.stream().mapToInt(item -> item.length).sum();

        var bytes = new byte[byteLength];
        putVector(littleEndian(bytes), items, width);
        var reader = new TableReader(bytes, TableLayout.builder().offsetType(offsetType).build());

        var vector = items.toArray(byte[][]::new);
        int[] offsets = reader.getVectorOffsets(0);
        for (int i = 0; i < vector.length; i++) {
            assertArrayEquals(vector[i], Arrays.copyOfRange(reader.bytes(), offsets[i], offsets[i] + vector[i].length));
            assertEquals(offsets[i], reader.getVectorOffset(0, i));
        }

        // In order, each item starting at the end of the one before it
        var start = reader.getVectorItemsStart(0, reader.getVectorLength(0));
        for (int i = 0; i < vector.length; i++) {
            assertEquals(offsets[i], start, "Item " + i);
            start = reader.getVectorItemEnd(0, i, start);
            assertEquals(offsets[i] + vector[i].length, start, "The end of item " + i);
        }
        assertEquals(vector.length, reader.getVectorLength(0));
        assertArrayEquals(vector, reader.getVectorItemBytes(0));
    }

    // Values as SPEC.md lays them out, put with the JDK's buffer, with counts, offsets and ends of
    // `width` bytes

    /** {@return the JDK's little-endian buffer over the bytes, to put values into from their start} */
    private static java.nio.ByteBuffer littleEndian(byte[] bytes) {
        return java.nio.ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
    }

    /**
     * Puts a scalar, array, array of bools, string, struct, array of structs or vector of strings
     */
    private static void put(java.nio.ByteBuffer bytes, FieldDescription field, int width) {
        switch (field) {
            case ScalarField scalar -> scalar.type().put(bytes, scalar.value());
            case ArrayField array -> {
                putUnsigned(bytes, array.values().length, width);
                for (var value : array.values()) {
                    array.type().put(bytes, value);
                }
            }
            case BoolArrayField array -> {
                putUnsigned(bytes, array.values().length, width);
                for (var value : array.values()) {
                    bytes.put((byte) (value ? 1 : 0));
                }
            }
            case StringField string -> {
                var utf8 = string.value().getBytes(StandardCharsets.UTF_8);
                putUnsigned(bytes, utf8.length, width);
                bytes.put(utf8);
            }
            case StructField struct -> bytes.put(StructBytes.pack(struct.types(), List.of(struct.values())));
            case StructArrayField array -> {
                putUnsigned(bytes, array.items().size(), width);
                bytes.put(StructBytes.pack(array.fields(), array.items()));
            }
            case StringVectorField vector -> putVector(
                bytes,
                vector.values().stream().map(string -> string.getBytes(StandardCharsets.UTF_8)).toList(),
                width
            );
            default -> throw new IllegalArgumentException("Not a value: " + field);
        }
    }

    /** Puts a vector's count, the end of each item, counted from the count, and then the items */
    private static void putVector(java.nio.ByteBuffer bytes, List<byte[]> items, int width) {
        putUnsigned(bytes, items.size(), width);

        long end = (items.size() + 1L) * width;
        for (var item : items) {
            end += item.length;
            putUnsigned(bytes, end, width);
        }

        for (var item : items) {
            bytes.put(item);
        }
    }

    /** Puts an unsigned count, offset or end of {@code width} bytes */
    private static void putUnsigned(java.nio.ByteBuffer bytes, long value, int width) {
        switch (width) {
            case Byte.BYTES -> bytes.put((byte) value);
            case Short.BYTES -> bytes.putShort((short) value);
            default -> bytes.putInt((int) value);
        }
    }

    @Provide
    Arbitrary<FieldDescription> values() {
        return Descriptions.values();
    }

    @Provide
    Arbitrary<LayoutDescription> layouts() {
        return Descriptions.layouts();
    }

    @Provide
    Arbitrary<ScalarField> limits() {
        var limits = new ArrayList<ScalarField>();
        for (var type : ScalarType.values()) {
            for (var value : Descriptions.limits(type)) {
                limits.add(new ScalarField(type, value));
            }
        }

        return Arbitraries.of(limits);
    }

    @Example
    void should_find_each_vector_item_from_its_ends_as_reading_every_item_finds_it() {
        var builder = new TableBuilder(1);
        builder.setVector(new byte[][] {{1}, {}, {2, 3}});
        var reader = new TableReader(builder.bytes());
        var vector = reader.rootOffset(0);

        // The count at 4 and the three ends, 17, 17 and 19 from there, then the items from 20
        var countAndEnds = new byte[] {3, 0, 0, 0, 17, 0, 0, 0, 17, 0, 0, 0, 19, 0, 0, 0};
        assertArrayEquals(countAndEnds, Arrays.copyOfRange(reader.bytes(), vector, 20));

        var offsets = new int[] {20, 21, 21};
        assertArrayEquals(offsets, reader.getVectorOffsets(vector));
        for (int i = 0; i < offsets.length; i++) {
            assertEquals(offsets[i], reader.getVectorOffset(vector, i), "Item " + i);
            assertEquals(offsets[i], reader.getVectorItemOffset(vector, 3, i), "Item " + i + " of 3");
        }
        assertEquals(3, reader.getVectorLength(vector));
        assertArrayEquals(new byte[][] {{1}, {}, {2, 3}}, reader.getVectorItemBytes(vector));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_reject_an_item_outside_a_vector_with_IndexOutOfBoundsException(
        @ForAll @IntRange(min = -2, max = 4) int index
    ) {
        Assume.that(index < 0 || index >= 2);

        var builder = new TableBuilder(1);
        builder.setVector(new byte[][] {{1}, {2, 3}});
        var reader = new TableReader(builder.bytes());

        var exception = assertThrows(IndexOutOfBoundsException.class, () -> reader.getVectorOffset(4, index));
        assertEquals(String.format("Item %d is outside the vector of 2 at 4", index), exception.getMessage());
        exception = assertThrows(IndexOutOfBoundsException.class, () -> reader.getVectorItemOffset(4, 2, index));
        assertEquals(String.format("Item %d is outside the vector of 2 at 4", index), exception.getMessage());
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_reject_a_vector_count_that_the_bytes_cant_hold_before_the_index(
        @ForAll @IntRange(min = 0, max = 3) int index
    ) {
        // A count of 3, whose ends need 12 bytes after it, where 4 are left
        var reader = new TableReader(new byte[] {3, 0, 0, 0, 8, 0, 0, 0});

        assertThrows(DecodeException.class, () -> reader.getVectorOffset(0, index));
    }

    @Example
    void struct_views_are_read_only_little_endian_and_start_at_the_struct() {
        // A uint8 field, and then a struct of a uint16 and a float32
        var builder = new TableBuilder(2);
        builder.setUint8((short) 7);
        builder.setStruct(new byte[] {0x34, 0x12, 0, 0, (byte) 0xc0, 0x3f});
        var reader = new TableReader(builder.bytes());

        var struct = reader.getStruct(reader.rootOffset(1), 6);
        assertTrue(struct.isReadOnly());
        assertEquals(ByteOrder.LITTLE_ENDIAN, struct.order());
        assertEquals(6, struct.remaining());
        assertEquals(0x1234, struct.getShort(0));
        assertEquals(1.5f, struct.getFloat(2));
        assertThrows(ReadOnlyBufferException.class, () -> struct.put(0, (byte) 1));
    }

    @Example
    void struct_array_views_hold_every_struct_after_the_count() {
        // A uint16 count of 2, and then structs of a uint16 and a uint8
        var layout = TableLayout.builder().offsetType(OffsetType.UINT16).build();
        var reader = new TableReader(new byte[] {2, 0, 1, 0, 2, 3, 0, 4}, layout);

        var structs = reader.getStructArray(0, 3);
        assertTrue(structs.isReadOnly());
        assertEquals(ByteOrder.LITTLE_ENDIAN, structs.order());
        assertEquals(2, structs.remaining() / 3);
        assertEquals(1, structs.getShort(0));
        assertEquals(2, structs.get(2));
        assertEquals(3, structs.getShort(3));
        assertEquals(4, structs.get(5));
    }

    @Example
    void should_reject_a_struct_size_below_1_or_below_0_for_a_single_struct() {
        var reader = new TableReader(new byte[Integer.BYTES + 4]);

        var exception = assertThrows(IllegalArgumentException.class, () -> reader.getStructArray(0, 0));
        assertEquals("A struct's size must be positive, not 0", exception.getMessage());
        assertThrows(IllegalArgumentException.class, () -> reader.getStructArray(0, -2));
        assertThrows(IllegalArgumentException.class, () -> reader.getStruct(0, -1));
        assertEquals(0, reader.getStruct(8, 0).remaining());
    }

    @Example
    void should_reject_a_size_beyond_the_buffer_before_allocating_for_it() {
        var reader = new TableReader(withSize(Integer.MAX_VALUE, 4));

        assertThrows(DecodeException.class, () -> reader.getUint8Array(0));
        assertThrows(DecodeException.class, () -> reader.getUint16Array(0));
        assertThrows(DecodeException.class, () -> reader.getUint32Array(0));
        assertThrows(DecodeException.class, () -> reader.getUint8ArrayView(0));
        assertThrows(DecodeException.class, () -> reader.getUint32ArrayView(0));
        assertThrows(DecodeException.class, () -> reader.getBoolArray(0));
        assertThrows(DecodeException.class, () -> reader.getFloat16Array(0));
        assertThrows(DecodeException.class, () -> reader.getFloat16ArrayView(0));
        assertThrows(DecodeException.class, () -> reader.getString(0));
        assertThrows(DecodeException.class, () -> reader.getStructArray(0, 1));
        assertThrows(DecodeException.class, () -> reader.getVectorLength(0));
        assertThrows(DecodeException.class, () -> reader.getVectorOffset(0, 0));
        assertThrows(DecodeException.class, () -> reader.getVectorOffsets(0));
        assertThrows(DecodeException.class, () -> reader.getVectorItemBytes(0));
    }

    @Example
    void should_reject_a_size_whose_byte_length_overflows_an_int() {
        // 2^29 + 1 doubles take 2^32 + 8 bytes, which an int wraps around to 8
        var reader = new TableReader(withSize((1 << 29) + 1, Double.BYTES));

        assertThrows(DecodeException.class, () -> reader.getFloat64Array(0));
        assertThrows(DecodeException.class, () -> reader.getFloat64ArrayView(0));
        assertThrows(DecodeException.class, () -> reader.getStructArray(0, Double.BYTES));
    }

    @Example
    void array_views_are_read_only_and_show_later_writes_to_the_bytes() {
        var bytes = new byte[Integer.BYTES + 2 * Float.BYTES];
        littleEndian(bytes).putInt(2).putFloat(1).putFloat(2);
        var reader = new TableReader(bytes);
        var view = reader.getFloat32ArrayView(0);

        assertTrue(view.isReadOnly());
        assertThrows(ReadOnlyBufferException.class, () -> view.put(0, 3));

        // 1.0f is 0x3f800000, and 0x40800000 is 4.0f
        bytes[Integer.BYTES + 3] = 0x40;
        assertEquals(4, view.get(0));
        assertEquals(2, view.get(1));
    }

    @Example
    void views_of_the_same_array_have_independent_positions_and_limits() {
        var reader = new TableReader(new byte[] {2, 0, 0, 0, 1, 0, 2, 0});
        var first = reader.getInt16ArrayView(0);
        first.limit(1);
        assertEquals(1, first.get());

        var second = reader.getInt16ArrayView(0);
        assertEquals(2, second.remaining());
        assertEquals(1, second.get());
        assertEquals(2, second.get());
        assertArrayEquals(new short[] {1, 2}, reader.getInt16Array(0));
    }

    @Example
    void an_array_of_bools_reads_every_byte_but_0_as_true_and_its_bytes_as_a_uint8_array() {
        // A uint8 count of 5, and then bytes other than 1 too
        var layout = TableLayout.builder().offsetType(OffsetType.UINT8).build();
        var reader = new TableReader(new byte[] {5, 1, 0, 2, (byte) 0x80, (byte) 0xff}, layout);

        assertArrayEquals(new boolean[] {true, false, true, true, true}, reader.getBoolArray(0));
        assertArrayEquals(new short[] {1, 0, 2, 0x80, 0xff}, reader.getUint8Array(0));
        assertEquals(java.nio.ByteBuffer.wrap(new byte[] {1, 0, 2, (byte) 0x80, (byte) 0xff}), reader.getUint8ArrayView(0));
    }

    @Example
    void an_empty_array_of_bools_reads_as_no_bools_and_a_count_past_the_end_throws_DecodeException() {
        // A count of 0, and a count of 3 with two bytes after it
        var reader = new TableReader(new byte[] {0, 0, 0, 0, 3, 0, 0, 0, 1, 1});

        assertArrayEquals(new boolean[0], reader.getBoolArray(0));
        var exception = assertThrows(DecodeException.class, () -> reader.getBoolArray(4));
        assertEquals("Read exceeds the supplied buffer: 3 bytes at 8 of 10", exception.getMessage());
    }

    /** The bits of float16s, and the floats that they widen to exactly, but for the NaNs */
    private static final short[] FLOAT16_BITS = {
        0x3c00, (short) 0xbe00, 0x2e66, 0x0000, (short) 0x8000, 0x7c00, (short) 0xfc00,
        0x7bff, (short) 0xfbff, 0x0400, 0x03ff, 0x0001, (short) 0x8001
    };
    private static final float[] FLOAT16_VALUES = {
        1, -1.5f, 0x1.998p-4f, 0, -0.0f, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY,
        65_504, -65_504, 0x1p-14f, 0x3ffp-24f, 0x1p-24f, -0x1p-24f
    };

    @Example
    void float16s_widen_exactly_at_any_alignment_with_their_sign_and_infinities_and_subnormals() {
        // After one byte, so that every float16 and the array's elements lie at odd positions
        var bytes = new byte[1 + FLOAT16_BITS.length * Short.BYTES + Integer.BYTES + FLOAT16_BITS.length * Short.BYTES];
        var buffer = littleEndian(bytes).put((byte) 7);
        for (var bits : FLOAT16_BITS) {
            buffer.putShort(bits);
        }
        var array = buffer.position();
        buffer.putInt(FLOAT16_BITS.length);
        for (var bits : FLOAT16_BITS) {
            buffer.putShort(bits);
        }
        var reader = new TableReader(bytes);

        for (int i = 0; i < FLOAT16_BITS.length; i++) {
            // Compared by their bits, so that -0 isn't 0
            assertEquals(Float.floatToRawIntBits(FLOAT16_VALUES[i]), Float.floatToRawIntBits(reader.getFloat16(1 + i * 2)));
        }
        assertArrayEquals(FLOAT16_VALUES, reader.getFloat16Array(array));
        assertEquals(java.nio.ShortBuffer.wrap(FLOAT16_BITS), reader.getFloat16ArrayView(array));
    }

    @Example
    void float16_NaNs_read_as_NaNs_of_their_sign_and_their_bits_as_they_are() {
        // The quiet NaN, a signaling NaN, the quiet NaN with its sign bit set, and a NaN of all ones
        short[] nans = {0x7e00, 0x7c01, (short) 0xfe00, (short) 0xffff};
        var bytes = new byte[Integer.BYTES + nans.length * Short.BYTES];
        var buffer = littleEndian(bytes).putInt(nans.length);
        for (var bits : nans) {
            buffer.putShort(bits);
        }
        var reader = new TableReader(bytes);

        var values = reader.getFloat16Array(0);
        for (int i = 0; i < nans.length; i++) {
            var value = reader.getFloat16(Integer.BYTES + i * Short.BYTES);
            assertTrue(Float.isNaN(value), "NaN " + i);
            assertEquals(nans[i] < 0, Float.floatToRawIntBits(value) < 0, "the sign of NaN " + i);
            assertTrue(Float.isNaN(values[i]), "element " + i);
            assertEquals(nans[i], reader.getInt16(Integer.BYTES + i * Short.BYTES));
        }
        assertEquals(java.nio.ShortBuffer.wrap(nans), reader.getFloat16ArrayView(0));
    }

    @Example
    void an_empty_array_of_float16s_reads_as_none_and_one_past_the_end_throws_DecodeException() {
        // A count of 0, a count of 2 with one float16 after it, and a float16 cut by the end
        var reader = new TableReader(new byte[] {0, 0, 0, 0, 2, 0, 0, 0, 0, 0x3c, 0});

        assertArrayEquals(new float[0], reader.getFloat16Array(0));
        assertEquals(0, reader.getFloat16ArrayView(0).remaining());
        var exception = assertThrows(DecodeException.class, () -> reader.getFloat16Array(4));
        assertEquals("Read exceeds the supplied buffer: 4 bytes at 8 of 11", exception.getMessage());
        assertThrows(DecodeException.class, () -> reader.getFloat16ArrayView(4));
        assertEquals(1.0f, reader.getFloat16(8));
        assertThrows(DecodeException.class, () -> reader.getFloat16(10));
        assertThrows(DecodeException.class, () -> reader.getFloat16(-1));
    }

    @Example
    void should_read_the_size_of_a_sized_table_and_the_length_of_another() {
        var layout = TableLayout.builder().sized(true).build();
        var builder = new TableBuilder(1, layout);
        builder.setFloat64(1.5);
        var bytes = Arrays.copyOf(builder.bytes(), 20);

        assertEquals(16, new TableReader(bytes, layout).size());
        assertEquals(20, new TableReader(bytes).size());
    }

    @Example
    void should_reject_reading_the_version_of_an_unversioned_table() {
        var layout = TableLayout.builder().sized(true).build();
        var reader = new TableReader(new TableBuilder(0, layout).bytes(), layout);

        assertThrows(IllegalStateException.class, reader::version);
    }

    // A 32-bit size followed by `length` bytes
    private static byte[] withSize(int size, int length) {
        var bytes = new byte[Integer.BYTES + length];
        java.nio.ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).putInt(0, size);
        return bytes;
    }
}
