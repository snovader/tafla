package io.github.snovader.tafla.test;

import io.github.snovader.tafla.DecodeException;
import io.github.snovader.tafla.TableReader;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import org.junit.jupiter.api.function.Executable;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.List;

import static io.github.snovader.tafla.test.GeneratedCode.*;
import static io.github.snovader.tafla.test.GeneratedDescriptions.*;
import static org.junit.jupiter.api.Assertions.*;

/**
 * Every struct of the code that tafla-gen generates from the example schemas, which
 * {@link GeneratedCode#STRUCTS} lists: it's written in its {@code SIZE} bytes, its scalars
 * little-endian at fixed offsets, one struct after another in an array, and read back at any
 * offset in bytes and in a view of them, which fail with {@link DecodeException} where they end
 * before it does. Structs compare by their scalars' descriptions, which compare floats by their
 * bits.
 */
public class GeneratedStructsTest {
    @Example
    void every_struct_gives_its_size_the_sum_of_its_scalars_and_its_alignment_the_largest_of_them() {
        for (var struct : STRUCTS) {
            assertEquals(StructBytes.size(struct.types()), struct.size(), () -> struct + "'s size");
            assertEquals(StructBytes.alignment(struct.types()), struct.alignment(), () -> struct + "'s alignment");
        }
    }

    @ForEveryStruct
    void is_written_in_its_size_little_endian_at_fixed_offsets_and_not_read_from_fewer_bytes(
        GeneratedStruct struct,
        @ForAll("structs") Object value
    ) {
        var bytes = struct.serialize(value);

        assertArrayEquals(structBytes(struct.describe(value)), bytes);
        assertEquals(struct.size(), bytes.length);

        var shorter = Arrays.copyOf(bytes, bytes.length - 1);
        assertOutOfRange(struct, () -> struct.read(shorter, 0), 0, shorter.length);
    }

    @ForEveryStruct
    void is_read_back_at_any_offset_in_longer_bytes_and_in_a_view_of_them(
        GeneratedStruct struct,
        @ForAll("structs") Object value,
        @ForAll @Size(max = 16) byte[] before,
        @ForAll @Size(max = 8) byte[] after
    ) {
        var bytes = ByteBuffer.allocate(before.length + struct.size() + after.length)
            .put(before)
            .put(struct.serialize(value))
            .put(after)
            .array();
        // tafla's read-only, little-endian view, which a view of an array of structs holds
        var view = new TableReader(bytes).getStruct(0, bytes.length);

        assertEquals(struct.describe(value), struct.describe(struct.read(bytes, before.length)), "From the bytes");
        assertEquals(struct.describe(value), struct.describe(struct.read(view, before.length)), "From the view");
    }

    @ForEveryStruct
    void reading_throws_an_out_of_range_DecodeException_where_the_struct_ends_past_the_bytes_or_the_view(
        GeneratedStruct struct,
        @ForAll("bytes") byte[] bytes,
        @ForAll("offsets") int offset
    ) {
        // The view ends where the bytes do, within longer bytes, as a view of an array of structs does
        var view = ByteBuffer.wrap(Arrays.copyOf(bytes, bytes.length + struct.size()))
            .slice(0, bytes.length)
            .order(ByteOrder.LITTLE_ENDIAN);
        var reads = List.<Executable>of(() -> struct.read(bytes, offset), () -> struct.read(view, offset));

        for (var read : reads) {
            if (offset >= 0 && (long) offset + struct.size() <= bytes.length) {
                assertDoesNotThrow(read);
            } else {
                assertOutOfRange(struct, read, offset, bytes.length);
            }
        }
    }

    @ForEveryStruct
    void serializeArray_writes_each_structs_bytes_one_after_another(
        GeneratedStruct struct,
        @ForAll("arrays") List<Object> values
    ) {
        var bytes = ByteBuffer.allocate(values.size() * struct.size());
        for (var value : values) {
            bytes.put(struct.serialize(value));
        }

        assertArrayEquals(bytes.array(), struct.serializeArray(values));
    }

    @ForEveryStruct
    void the_static_write_of_its_values_writes_what_the_struct_writes(
        GeneratedStruct struct,
        @ForAll("structs") Object value,
        @ForAll @IntRange(max = 16) int offset,
        @ForAll byte fill
    ) {
        var expected = new byte[offset + struct.size() + 8];
        Arrays.fill(expected, fill);
        struct.write(value, expected, offset);

        var written = new byte[expected.length];
        Arrays.fill(written, fill);
        struct.writeValues(value, written, offset);

        assertArrayEquals(expected, written);
    }

    /** Asserts that a read of a struct at {@code offset} throws, as of {@code available} bytes */
    private static void assertOutOfRange(GeneratedStruct struct, Executable read, int offset, int available) {
        var error = assertThrows(DecodeException.class, read);
        assertEquals(DecodeException.Kind.OUT_OF_RANGE, error.kind());
        assertEquals(offset, error.position());
        assertEquals(struct.size(), error.byteLength());
        assertEquals(available, error.available());
    }

    // Arbitraries of the struct whose tries are running

    @Provide
    Arbitrary<Object> structs() {
        return ForEveryGenerated.struct().values();
    }

    @Provide
    Arbitrary<List<Object>> arrays() {
        return ForEveryGenerated.struct().values().list().ofMaxSize(Descriptions.MAX_STRUCTS);
    }

    /** {@return bytes that hold up to two structs} */
    @Provide
    Arbitrary<byte[]> bytes() {
        return Arbitraries.bytes().array(byte[].class).ofMaxSize(2 * ForEveryGenerated.struct().size());
    }

    /** {@return offsets mostly within or around bytes of two structs, and sometimes any int} */
    @Provide
    Arbitrary<Integer> offsets() {
        var size = ForEveryGenerated.struct().size();
        return Arbitraries.frequencyOf(
            Tuple.of(4, Arbitraries.integers().between(-8, 2 * size + 8)),
            Tuple.of(1, Arbitraries.integers())
        );
    }
}
