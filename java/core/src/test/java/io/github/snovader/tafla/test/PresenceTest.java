package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.generated.presence.*;
// Rather than java.lang.Record, which every class imports too
import io.github.snovader.tafla.test.generated.presence.Record;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

import static io.github.snovader.tafla.test.DecodeAssertions.*;
import static io.github.snovader.tafla.test.GivenBytesAssertions.*;
import static io.github.snovader.tafla.test.PresenceTables.*;
import static org.junit.jupiter.api.Assertions.*;

/**
 * The code generated from {@code schemas/presence.tafla}: optional fields, which its
 * writers leave out with an offset of 0, and fields that a later version of a message or a later
 * revision of a table appends, which its readers find missing from the tables that don't hold
 * them. Their getters return {@code null}, or a scalar's default, which {@code has<Field>()}
 * tells apart from a value that the table holds.
 */
public class PresenceTest {
    // Optional fields

    @Property
    void a_record_reads_back_its_fields_and_null_or_the_default_for_each_absent_one(
        @ForAll("records") Record.Fields fields
    ) {
        var bytes = Record.serialize(fields);

        assertEquals(describeRecord(fields).fields(), readRecord(new Record(bytes)));
    }

    @Property
    void a_record_is_written_with_its_absent_fields_as_TableBuilder_setAbsent_writes_them(
        @ForAll("records") Record.Fields fields
    ) {
        var byHand = Tables.build(describeRecord(fields)).bytes();

        assertArrayEquals(byHand, Record.serialize(fields), () -> describeRecord(fields).toString());
    }

    @Property
    void a_record_written_into_reused_bytes_holds_what_serialize_writes_absent_fields_included(
        @ForAll("records") Record.Fields fields,
        @ForAll @IntRange(max = 16) int extra,
        @ForAll byte fill
    ) {
        assertWrittenInto(Record.serialize(fields), bytes -> Record.serializeInto(fields, bytes), extra, fill);
    }

    @Example
    void a_record_of_absent_fields_is_its_header_offsets_and_required_fields() {
        var fields = new Record.Fields(7, null, null, null, null, null, null, "a", null);
        var record = new Record(Record.serialize(fields));

        assertNull(record.name());
        assertNull(record.values());
        assertNull(record.valuesView());
        assertNull(record.origin());
        assertTrue(record.flag());
        assertFalse(record.hasFlag());
        assertNull(record.entries());
        assertEquals(-1, record.total());
        assertFalse(record.hasTotal());
        assertEquals("a", record.label());
        assertNull(record.extent());

        // A sized and versioned header, nine offsets, the uint32 and the string
        assertEquals(8 + 9 * 4 + 4 + 4 + 1, Record.serialize(fields).length);
    }

    @Property
    void a_first_version_record_reads_back_its_fields(@ForAll("records") Record.Fields fields) {
        var first = firstVersionOf(fields);
        var bytes = RecordV1.serialize(first);

        assertEquals(describeRecordV1(first).fields(), readRecordV1(new RecordV1(bytes)));
        assertArrayEquals(Tables.build(describeRecordV1(first)).bytes(), bytes);
    }

    // Float16s, arrays of bools and vectors of strings that may be missing

    @Property
    void a_measured_message_reads_back_its_float16s_bools_and_strings_and_null_or_the_default_for_each_absent_one(
        @ForAll("measured") Measured.Fields fields
    ) {
        var bytes = Measured.serialize(fields);

        assertEquals(describeMeasured(fields).fields(), readMeasured(new Measured(bytes)));
    }

    @Property
    void a_measured_message_is_written_as_TableBuilder_writes_it(@ForAll("measured") Measured.Fields fields) {
        var byHand = Tables.build(describeMeasured(fields)).bytes();

        assertArrayEquals(byHand, Measured.serialize(fields), () -> describeMeasured(fields).toString());
    }

    @Property
    void a_measured_message_written_into_reused_bytes_holds_what_serialize_writes(
        @ForAll("measured") Measured.Fields fields,
        @ForAll @IntRange(max = 16) int extra,
        @ForAll byte fill
    ) {
        assertWrittenInto(Measured.serialize(fields), bytes -> Measured.serializeInto(fields, bytes), extra, fill);
    }

    @Property
    void a_first_version_measured_message_reads_back_its_fields(@ForAll("measured") Measured.Fields fields) {
        var first = firstVersionOf(fields);
        var bytes = MeasuredV1.serialize(first);

        assertEquals(describeMeasuredV1(first).fields(), readMeasuredV1(new MeasuredV1(bytes)));
        assertArrayEquals(Tables.build(describeMeasuredV1(first)).bytes(), bytes);
    }

    // Versions and revisions

    @Property
    void a_record_reads_a_first_version_table_with_the_fields_that_the_second_added_missing_in_nested_tables_too(
        @ForAll("records") Record.Fields fields
    ) {
        var first = firstVersionOf(fields);
        var bytes = RecordV1.serialize(first);

        assertEquals(describeFromFirstVersion(first), readRecord(new Record(bytes)));
    }

    @Property
    void a_measured_message_reads_a_first_version_table_with_the_fields_that_the_second_version_and_revision_added_missing(
        @ForAll("measured") Measured.Fields fields
    ) {
        var first = firstVersionOf(fields);
        var bytes = MeasuredV1.serialize(first);

        assertEquals(1, Measured.versionOf(bytes));
        assertEquals(describeMeasuredFromFirstVersion(first), readMeasured(new Measured(bytes)));
    }

    @Property
    void a_record_reads_its_first_and_second_versions_and_rejects_every_other_with_DecodeException(
        @ForAll("records") Record.Fields fields,
        @ForAll @LongRange(max = 0xffff_ffffL) long version
    ) {
        var bytes = Record.serialize(fields);
        ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).putInt(4, (int) version);

        if (version >= Record.FIRST_VERSION && version <= Record.FORMAT_VERSION) {
            assertDoesNotThrow(() -> new Record(bytes));
        } else {
            var error = assertThrows(DecodeException.class, () -> new Record(bytes));
            assertEquals(DecodeException.Kind.VERSION_OUTSIDE_RANGE, error.kind());
            assertEquals(version, error.version());
            assertEquals(Record.FIRST_VERSION, error.first());
            assertEquals(Record.FORMAT_VERSION, error.last());
        }
        assertEquals(version, Record.versionOf(bytes));
    }

    @Property
    void a_reader_of_one_version_rejects_every_other(@ForAll("records") Record.Fields fields) {
        var bytes = Record.serialize(fields);

        assertThrows(DecodeException.class, () -> new RecordV1(bytes));
    }

    @Property
    void a_sample_without_a_version_reads_a_first_revision_table_with_the_default_for_the_field_that_the_second_appended(
        @ForAll("uint32s") long key,
        @ForAll("uint16s") int count
    ) {
        var first = SampleV1.serialize(new SampleV1.Fields(key));
        var second = Sample.serialize(new Sample.Fields(key, count));

        assertEquals(key, new Sample(first).key());
        assertEquals(COUNT_DEFAULT.value(), new Sample(first).count());
        assertFalse(new Sample(first).hasCount());
        assertEquals(count, new Sample(second).count());
        assertTrue(new Sample(second).hasCount());

        // A reader of the first revision reads its fields of a later one
        assertEquals(key, new SampleV1(second).key());
    }

    @Property
    void a_wide_message_compares_versions_past_the_largest_int_to_find_the_fields_that_a_later_version_added(
        @ForAll("uint32s") long id,
        @ForAll String label,
        @ForAll("uint32s") long count
    ) {
        var earlier = WideV1.serialize(new WideV1.Fields(id));
        var later = Wide.serialize(new Wide.Fields(id, label, count));

        assertEquals(2_147_483_647L, Wide.versionOf(earlier));
        assertEquals(id, new Wide(earlier).id());
        assertNull(new Wide(earlier).label());
        assertEquals(7, new Wide(earlier).count());
        assertFalse(new Wide(earlier).hasCount());

        assertEquals(4_294_967_295L, Wide.versionOf(later));
        assertEquals(label, new Wide(later).label());
        assertEquals(count, new Wide(later).count());
        assertTrue(new Wide(later).hasCount());
    }

    @Property
    void an_interval_whose_fields_both_versions_hold_reads_either_version_and_rejects_every_other(
        @ForAll int start,
        @ForAll int stop
    ) {
        var first = new Interval(IntervalV1.serialize(new IntervalV1.Fields(start, stop)));
        assertEquals(start, first.start());
        assertEquals(stop, first.stop());

        for (long version : new long[] {0, 1, 2, 3, 0xffff_ffffL}) {
            var bytes = Interval.serialize(new Interval.Fields(start, stop));
            ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).putInt(0, (int) version);

            if (version == 1 || version == 2) {
                assertEquals(stop, new Interval(bytes).stop());
            } else {
                assertThrows(DecodeException.class, () -> new Interval(bytes));
            }
        }
    }

    // Untrusted bytes

    @Property
    void a_corrupted_record_reads_as_values_null_or_defaults_or_throws_DecodeException(
        @ForAll("records") Record.Fields fields,
        @ForAll("corruptions") Corruption first,
        @ForAll("corruptions") Corruption second
    ) {
        var bytes = second.applyTo(first.applyTo(Record.serialize(fields)));

        assertValuesOrDecodeException(() -> readRecord(new Record(bytes)));
    }

    @Property
    void a_corrupted_first_version_record_reads_as_a_second_version_record_or_throws_DecodeException(
        @ForAll("records") Record.Fields fields,
        @ForAll("corruptions") Corruption corruption
    ) {
        var bytes = corruption.applyTo(RecordV1.serialize(firstVersionOf(fields)));

        assertValuesOrDecodeException(() -> readRecord(new Record(bytes)));
    }

    @Property
    void any_bytes_read_as_a_sample_without_a_version_or_a_record_or_throw_DecodeException(
        @ForAll @Size(max = 48) byte[] bytes
    ) {
        assertValuesOrDecodeException(() -> readSample(new Sample(bytes)));
        assertValuesOrDecodeException(() -> readRecord(new Record(bytes)));
    }

    @Provide
    Arbitrary<Record.Fields> records() {
        return recordFields();
    }

    @Provide
    Arbitrary<Measured.Fields> measured() {
        return measuredFields();
    }

    @Provide
    Arbitrary<Long> uint32s() {
        return FieldValues.uint32s();
    }

    @Provide
    Arbitrary<Integer> uint16s() {
        return FieldValues.uint16s();
    }

    @Provide
    Arbitrary<Corruption> corruptions() {
        return Corruption.corruptions();
    }
}
