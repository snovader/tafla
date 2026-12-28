package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.GeneratedFields.ViewOrder;
import io.github.snovader.tafla.test.generated.fixed_fields.Range;
import io.github.snovader.tafla.test.generated.fixed_fields.Reading;
import io.github.snovader.tafla.test.generated.fixed_fields.Series;
import io.github.snovader.tafla.test.generated.fixed_fields.Vec2;
import io.github.snovader.tafla.test.generated.layouts.*;
import net.jqwik.api.*;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * The limits of the offsets of the code generated from {@code schemas/layouts.tafla}, a message of
 * the same fields in each layout that the other example schemas don't declare: uint8 offsets after
 * a version, uint16 offsets after the table's length or a version, and uint32 offsets after the
 * table's length. {@link GeneratedMessagesTest} checks each as it checks every other message.
 */
public class LayoutsTest {
    /**
     * Generated code writes the suite's readings, of uint8 offsets in a vector of uint16 ends, each
     * with a range of uint32 offsets, and reads a range within the end of the reading that holds
     * it, by index and in order
     */
    @Example
    void the_end_of_a_reading_also_bounds_its_range() throws IOException {
        var directory = Path.of(System.getProperty("tafla.conformance"));
        var readings = List.of(
            new Reading.Fields(new Vec2(1.5f, -0.0f), new Range.Fields(7, 42)),
            new Reading.Fields(new Vec2(-2, 3), new Range.Fields(42, 0xffff_ffffL))
        );
        var expected = Files.readAllBytes(directory.resolve("valid/mixed-width-readings.bin"));
        assertArrayEquals(expected, Series.serialize(new Series.Fields(readings)));

        var cut = Files.readAllBytes(directory.resolve("invalid/nested-range-cut-short.bin"));
        var items = new Series(cut).readings();
        var range = items.getFirst().range();
        assertEquals(7, range.start());
        assertThrows(DecodeException.class, range::end);
        assertThrows(DecodeException.class, () -> items.iterator().next().range().end());
    }

    /**
     * Pages of uint8 offsets in a batch of uint16 offsets, one of them holding a page of its own,
     * are written as {@link TableBuilder} writes them, into new bytes and into given ones, and
     * each reads within its end: an end moved into a page's values fails the read of them, by
     * index and in order, and leaves the pages around it as they were
     */
    @Example
    void pages_have_their_own_offset_type_and_read_within_their_ends() {
        var first = new Page.Fields(new double[] {1.5}, "a", List.of());
        var child = new Page.Fields(new double[] {-2}, "bc", List.of());
        var second = new Page.Fields(new double[0], "", List.of(child));
        var fields = new Batch.Fields((short) 7, List.of(first, second), (short) 9);

        var message = GeneratedCode.messageNamed("layouts.Batch");
        var expected = Tables.build(message.describe(fields)).bytes();
        assertArrayEquals(expected, Batch.serialize(fields));

        var reused = new byte[expected.length];
        Arrays.fill(reused, (byte) 0xff);
        assertEquals(expected.length, Batch.serializeInto(fields, reused));
        assertArrayEquals(expected, reused);

        var pages = new Batch(reused).pages();
        assertTrue(Objects.requireNonNull(pages.getFirst().children()).isEmpty());
        assertEquals("bc", Objects.requireNonNull(pages.getLast().children()).getFirst().label());

        // The first page's end, a uint16 after the vector's count, moved to its last float64's
        // last byte
        var reader = new TableReader(expected, TableLayout.builder().sized(true).offsetType(OffsetType.UINT16).build());
        var vector = reader.rootOffset(1);
        var firstEnd = reader.getVectorItemEnd(vector, 0, reader.getVectorItemOffset(vector, 2, 0));
        var label = new TableReader(expected, TableLayout.builder().offsetType(OffsetType.UINT8).build())
            .fieldOffset(reader.getVectorItemOffset(vector, 2, 0), 1);
        var cut = expected.clone();
        cut[vector + Short.BYTES] = (byte) (label - 1 - vector);
        assertTrue(label - 1 < firstEnd);

        var broken = new Batch(cut).pages();
        assertThrows(DecodeException.class, () -> broken.get(0).values());
        assertThrows(DecodeException.class, () -> broken.iterator().next().valuesView());
        assertEquals(7, new Batch(cut).tag());
    }

    /**
     * Generated code writes the suite's batch, whose pages and their own pages the schema declares
     * {@code (aligned)}, byte for byte, into new bytes and into given ones, and reads a page within
     * its end, which the padding after it is part of
     */
    @Example
    void generated_code_writes_the_suites_aligned_pages_and_reads_each_within_its_end() throws IOException {
        var directory = Path.of(System.getProperty("tafla.conformance"));
        var first = new Page.Fields(new double[] {1.5}, "a", List.of());
        var child = new Page.Fields(new double[] {-2}, "bc", List.of());
        var second = new Page.Fields(new double[0], "", List.of(child));
        var fields = new Batch.Fields((short) 7, List.of(first, second), (short) 9);

        var expected = Files.readAllBytes(directory.resolve("valid/aligned-pages.bin"));
        assertArrayEquals(expected, Batch.serialize(fields));

        var reused = new byte[expected.length];
        Arrays.fill(reused, (byte) 0xff);
        assertEquals(expected.length, Batch.serializeInto(fields, reused));
        assertArrayEquals(expected, reused);

        var cut = Files.readAllBytes(directory.resolve("invalid/aligned-page-cut-short.bin"));
        var broken = new Batch(cut).pages();
        assertThrows(DecodeException.class, () -> broken.get(0).values());
        assertThrows(DecodeException.class, () -> broken.iterator().next().valuesView());
    }

    /**
     * A page as long as its uint8 offsets address, 255 bytes, is written before another page of an
     * aligned vector, though the byte of padding between them makes its end lie 256 bytes from its
     * start: the padding counts towards the batch. A page a byte longer is rejected for its own
     * offset type.
     */
    @Example
    void generated_code_charges_the_padding_after_a_full_page_to_the_batch() {
        var empty = new Page.Fields(new double[0], null, null);
        // Three offsets, the padded count of no values, and the label's count before its bytes
        var full = new Page.Fields(new double[0], "a".repeat(255 - 8 - 1), null);
        var longer = new Page.Fields(new double[0], "a".repeat(256 - 8 - 1), null);

        var fields = new Batch.Fields((short) 7, List.of(full, empty), (short) 9);
        var bytes = Batch.serialize(fields);
        var message = GeneratedCode.messageNamed("layouts.Batch");
        assertArrayEquals(Tables.build(message.describe(fields)).bytes(), bytes);
        // The pages start at 16, and the second at the next multiple of 8 after the first's 255 bytes
        assertEquals(16 + 256 + 8 + 1, bytes.length);

        var pages = new Batch(bytes).pages();
        assertEquals(full.label(), pages.get(0).label());
        assertArrayEquals(new double[0], pages.get(1).values());

        var tooLong = new Batch.Fields((short) 7, List.of(longer, empty), (short) 9);
        var exception = assertThrows(BuildException.class, () -> Batch.serialize(tooLong));
        assertEquals(OffsetType.UINT8, exception.offsetType());
        assertEquals(256, exception.length());
    }

    /**
     * A page in a vector of its own offset type reads in place, as the format reads it, so its end
     * doesn't bound it: one that an end cuts short still reads its values
     */
    @Example
    void a_page_with_the_same_offsets_as_its_parent_reads_in_place() {
        var first = new Page.Fields(new double[0], null, null);
        var item = new Page.Fields(new double[] {1.5}, null, null);
        var bytes = SmallBatch.serialize(new SmallBatch.Fields(first, List.of(item)));
        bytes[Byte.toUnsignedInt(bytes[1]) + 1] = 2 + 8;
        var pages = new SmallBatch(bytes).pages();
        assertArrayEquals(item.values(), pages.getFirst().values());
        assertArrayEquals(item.values(), pages.iterator().next().values());
    }

    /** {@return the messages of uint8 and uint16 offsets, whose limits a test can reach} */
    private static List<GeneratedMessage> narrowMessages() {
        return GeneratedCode.LAYOUTS.stream()
            .filter(message -> message.layout().offsetType() != OffsetType.UINT32)
            .toList();
    }

    @Example
    void layouts_of_uint8_and_uint16_offsets_read_back_fields_at_offsets_with_the_top_bit_set() {
        for (var message : narrowMessages()) {
            var offsetType = message.layout().offsetType();

            // A name that ends past 2^7 or 2^15 bytes, before the values
            var name = "a".repeat((int) (offsetType.maxValue() / 2) + 1);
            var fields = named(message, name);
            var bytes = message.serialize(fields);

            assertArrayEquals(Tables.build(message.describe(fields)).bytes(), bytes, message.name());
            assertEquals(message.describe(fields).fields(), message.read(bytes, ViewOrder.ITERATED), message.name());
        }
    }

    @Example
    void layouts_of_uint8_and_uint16_offsets_write_tables_as_long_as_they_address_and_throw_IllegalArgumentException_past_them() {
        for (var message : narrowMessages()) {
            var max = message.layout().offsetType().maxValue();
            var withoutName = Tables.build(message.describe(named(message, ""))).bytes().length;

            // Names that make the table a few bytes shorter than the longest it can be, to a few longer
            var longest = 0;
            var rejected = 0;
            for (var length = max - withoutName - 3; length <= max - withoutName + 3; length++) {
                var fields = named(message, "a".repeat((int) length));

                byte[] byHand;
                try {
                    byHand = Tables.build(message.describe(fields)).bytes();
                } catch (IllegalArgumentException tooLong) {
                    assertThrows(IllegalArgumentException.class, () -> message.serialize(fields), message.name());
                    rejected++;
                    continue;
                }

                assertArrayEquals(byHand, message.serialize(fields), message.name());
                longest = Math.max(longest, byHand.length);
            }

            // The padding before the uint16s takes a byte or none, so the longest table is either
            // as long as the offsets address or a byte shorter
            assertTrue(longest >= max - 1, message.name() + "'s longest table is " + longest);
            assertTrue(rejected > 0, message.name());
        }
    }

    /** {@return the fields of a message named {@code name}, with the largest id and values} */
    private static Object named(GeneratedMessage message, String name) {
        return message.fieldsOf(0xffff_ffffL, name, new int[] {0, 0xffff});
    }
}
