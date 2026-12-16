package io.github.snovader.tafla.test;

import io.github.snovader.tafla.TableReader;
import io.github.snovader.tafla.test.GeneratedFields.ViewOrder;
import io.github.snovader.tafla.test.generated.all_types.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * What is particular to the code generated from {@code schemas/all_types.tafla}, of every type of
 * field: how it widens unsigned integers, rounds float16s and reads bools, and views of nothing.
 * {@link GeneratedMessagesTest} and {@link GeneratedStructsTest} check its messages and structs as
 * they check every other. Its {@code Arrays} hides {@link java.util.Arrays} here.
 */
public class AllTypesTest {
    private static final GeneratedMessage SCALARS = GeneratedCode.messageNamed("all_types.Scalars");
    private static final GeneratedMessage ARRAYS = GeneratedCode.messageNamed("all_types.Arrays");
    private static final GeneratedStruct PACKED = GeneratedCode.structNamed("all_types.Packed");

    // Scalars

    @Example
    void unsigned_integers_read_back_widened_and_a_uint64_as_the_bits_of_a_long() {
        // The largest value of each unsigned type
        var fields = new Scalars.Fields(
            (byte) 0,
            (short) 0xff,
            (short) 0,
            0xffff,
            0,
            0xffff_ffffL,
            0,
            -1L,
            0,
            0,
            false,
            0
        );

        var scalars = new Scalars(Scalars.serialize(fields));
        var packed = Packed.read(packedOf(fields).serialize(), 0);

        assertEquals(255, scalars.uint8());
        assertEquals(65_535, scalars.uint16());
        assertEquals(4_294_967_295L, scalars.uint32());
        assertEquals("18446744073709551615", Long.toUnsignedString(scalars.uint64()));

        assertEquals(255, packed.uint8());
        assertEquals(65_535, packed.uint16());
        assertEquals(4_294_967_295L, packed.uint32());
        assertEquals("18446744073709551615", Long.toUnsignedString(packed.uint64()));
    }

    @Example
    void a_float16_is_written_rounded_to_the_nearest_and_a_NaN_as_the_quiet_NaN_of_its_sign() {
        // 0.1 rounds to 0x2e66, and 65,520 to infinity
        var nan = Float.intBitsToFloat(0x7f80_2001);
        var negativeNaN = Float.intBitsToFloat(0xffff_ffff);
        float[] values = {0.1f, 65_520, nan, negativeNaN};
        short[] expected = {0x2e66, 0x7c00, 0x7e00, (short) 0xfe00};

        for (int i = 0; i < values.length; i++) {
            var fields = new Scalars.Fields((byte) 0, (short) 0, (short) 0, 0, 0, 0, 0, 0, 0, 0, false, values[i]);
            var bytes = Scalars.serialize(fields);
            var reader = new TableReader(bytes);
            var packed = packedOf(fields).serialize();

            assertEquals(expected[i], reader.getInt16(reader.rootOffset(11)), "Scalars " + i);
            assertEquals(Float.float16ToFloat(expected[i]), new Scalars(bytes).float16(), "Scalars " + i);
            assertEquals(expected[i], new TableReader(packed).getInt16(43), "Packed " + i);
            assertEquals(Float.float16ToFloat(expected[i]), Packed.read(packed, 0).float16(), "Packed " + i);
        }

        var arrays = new Arrays(Arrays.serialize(arraysOfFloat16s(values)));
        assertEquals(java.nio.ShortBuffer.wrap(expected), arrays.float16View());
        for (int i = 0; i < values.length; i++) {
            assertEquals(Float.float16ToFloat(expected[i]), arrays.float16()[i], "Arrays " + i);
        }
    }

    /** {@return the fields of an {@code Arrays} of these float16s, and of no other elements} */
    private static Arrays.Fields arraysOfFloat16s(float[] float16s) {
        return new Arrays.Fields(
            new byte[0],
            new short[0],
            new short[0],
            new int[0],
            new int[0],
            new long[0],
            new long[0],
            new long[0],
            new float[0],
            new double[0],
            new boolean[0],
            float16s
        );
    }

    // Bools

    @Property
    void a_bool_reads_any_byte_but_0_as_true(
        @ForAll("scalars") Scalars.Fields fields,
        @ForAll @IntRange(min = 2, max = 0xff) int value
    ) {
        var bytes = Scalars.serialize(withBool(fields, false));
        bytes[new TableReader(bytes).rootOffset(10)] = (byte) value;

        assertEquals(SCALARS.describe(withBool(fields, true)).fields(), SCALARS.read(bytes, ViewOrder.ITERATED));
    }

    @Property
    void an_array_of_bools_reads_any_byte_but_0_as_true_and_views_its_bytes_as_they_are(
        @ForAll("arrays") Arrays.Fields fields,
        @ForAll @IntRange(min = 2, max = 0xff) int value
    ) {
        // The bytes of the true bools, which are written as 1, overwritten with another
        var bools = fields.bool();
        var elements = new byte[bools.length];
        for (int i = 0; i < bools.length; i++) {
            elements[i] = (byte) (bools[i] ? value : 0);
        }

        var bytes = Arrays.serialize(fields);
        System.arraycopy(elements, 0, bytes, new TableReader(bytes).rootOffset(10) + Integer.BYTES, elements.length);

        assertEquals(ARRAYS.describe(fields).fields(), ARRAYS.read(bytes, ViewOrder.ITERATED));
        assertEquals(java.nio.ByteBuffer.wrap(elements), new Arrays(bytes).boolView());
    }

    @Property
    void a_packed_reads_any_byte_of_its_bool_but_0_as_true(
        @ForAll("scalars") Scalars.Fields fields,
        @ForAll @IntRange(min = 2, max = 0xff) int value
    ) {
        var bytes = packedOf(withBool(fields, false)).serialize();
        bytes[42] = (byte) value;

        assertEquals(PACKED.describe(packedOf(withBool(fields, true))), PACKED.describe(Packed.read(bytes, 0)));
    }

    // Views

    @Example
    void views_of_empty_vectors_and_arrays_of_structs_hold_no_items() {
        var point = new Point(0, 0);
        var nested = new Nested(
            Nested.serialize(new Nested.Fields("", new Outer.Fields(0, new Inner.Fields("", new double[0])), List.of()))
        );
        var structs = new Structs(
            Structs.serialize(
                new Structs.Fields(
                    new Packed((byte) 0, (short) 0, (short) 0, 0, 0, 0, 0, 0, 0, 0, false, 0),
                    new Documented[0],
                    new Segment(point, point),
                    new Segment[0],
                    new Path.Fields(point, new Point[0])
                )
            )
        );

        var views = List.<List<?>>of(
            nested.trees(),
            structs.documented(),
            structs.segments(),
            structs.path().points()
        );
        for (var view : views) {
            assertTrue(view.isEmpty());
            assertThrows(IndexOutOfBoundsException.class, () -> view.get(0));
        }
    }

    /** {@return a {@code Packed} of the values of {@code Scalars}, which it holds in the same order} */
    private static Packed packedOf(Scalars.Fields scalars) {
        return new Packed(
            scalars.int8(),
            scalars.uint8(),
            scalars.int16(),
            scalars.uint16(),
            scalars.int32(),
            scalars.uint32(),
            scalars.int64(),
            scalars.uint64(),
            scalars.float32(),
            scalars.float64(),
            scalars.bool(),
            scalars.float16()
        );
    }

    /** {@return the fields with another bool} */
    private static Scalars.Fields withBool(Scalars.Fields fields, boolean bool) {
        return new Scalars.Fields(
            fields.int8(),
            fields.uint8(),
            fields.int16(),
            fields.uint16(),
            fields.int32(),
            fields.uint32(),
            fields.int64(),
            fields.uint64(),
            fields.float32(),
            fields.float64(),
            bool,
            fields.float16()
        );
    }

    @Provide
    Arbitrary<Scalars.Fields> scalars() {
        return SCALARS.fields().map(Scalars.Fields.class::cast);
    }

    @Provide
    Arbitrary<Arrays.Fields> arrays() {
        return ARRAYS.fields().map(Arrays.Fields.class::cast);
    }
}
