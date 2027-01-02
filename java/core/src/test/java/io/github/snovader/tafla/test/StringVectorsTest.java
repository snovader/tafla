package io.github.snovader.tafla.test;

import io.github.snovader.tafla.DecodeException;
import io.github.snovader.tafla.TableReader;
import io.github.snovader.tafla.test.generated.all_types.*;
import net.jqwik.api.*;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * What is particular to the vectors of strings of {@code schemas/all_types.tafla}, whose getters
 * return the runtime's {@code StringVector}, and whose {@code Fields} records hold a {@code List}
 * of the strings.
 * {@link GeneratedMessagesTest} checks their messages as it checks every other.
 */
public class StringVectorsTest {
    @Example
    void a_lookup_stops_at_each_strings_end_when_the_next_field_starts_with_invalid_UTF_8() {
        var fields = new NarrowStringVectors.Fields(List.of("é", "", "東"), (short) 0xff);
        var names = new NarrowStringVectors(NarrowStringVectors.serialize(fields)).names();

        assertEquals("東", names.get(2));
        assertEquals("", names.get(1));
        assertEquals("é", names.get(0));
    }

    // Tables that writers reject

    @Example
    void narrow_string_vectors_too_long_for_uint16_offsets_throws_IllegalArgumentException() {
        var fields = new NarrowStringVectors.Fields(List.of("a".repeat(0x8000), "b".repeat(0x8000)), (short) 0);

        var exception = assertThrows(IllegalArgumentException.class, () -> NarrowStringVectors.serialize(fields));
        // Two offsets, the count and two ends, the strings and the uint8
        assertEquals(
            "The table's fields make it 65547 bytes, too long for uint16 offsets",
            exception.getMessage()
        );
    }

    // Decode exceptions

    @Example
    void a_tag_that_isnt_valid_UTF_8_throws_DecodeException_and_leaves_the_others_to_read() {
        var bytes = StringVectors.serialize(
            new StringVectors.Fields(1, List.of("ok", "bad", "fine"), new Labels.Fields(List.of()), List.of())
        );
        var table = new StringVectors(bytes);
        // The second tag's first byte, after the count, three ends and "ok"
        bytes[new TableReader(bytes).rootOffset(1) + 4 * 4 + 2] = (byte) 0xc0;

        var tags = table.tags();
        assertEquals(3, tags.size());
        assertEquals("ok", tags.get(0));
        assertThrows(DecodeException.class, () -> tags.get(1));
        assertEquals("fine", tags.get(2));
        assertThrows(DecodeException.class, () -> List.copyOf(tags));
        assertEquals(1, table.id());
    }
}
