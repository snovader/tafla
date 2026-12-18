package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.GeneratedFields.ViewOrder;
import net.jqwik.api.*;

import java.util.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * The limits of the offsets of the code generated from {@code schemas/layouts.tafla}, a message of
 * the same fields in each layout that the other example schemas don't declare: uint8 offsets after
 * a version, uint16 offsets after the table's length or a version, and uint32 offsets after the
 * table's length. {@link GeneratedMessagesTest} checks each as it checks every other message.
 */
public class LayoutsTest {
    /** {@return the messages of uint8 and uint16 offsets, whose limits a test can reach} */
    private static List<GeneratedMessage> narrowMessages() {
        return GeneratedCode.MESSAGES.stream()
            .filter(message -> message.name().startsWith("layouts."))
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
