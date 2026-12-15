package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import io.github.snovader.tafla.test.generated.presence.*;
// Rather than java.lang.Record, which every class imports too
import io.github.snovader.tafla.test.generated.presence.Record;
import net.jqwik.api.*;
import org.jspecify.annotations.Nullable;

import java.nio.ByteBuffer;
import java.nio.DoubleBuffer;
import java.nio.ShortBuffer;
import java.util.*;
import java.util.function.*;

import static io.github.snovader.tafla.test.FieldValues.*;
import static io.github.snovader.tafla.test.GeneratedDescriptions.*;
import static org.junit.jupiter.api.Assertions.*;

/**
 * The code generated from {@code schemas/presence.tafla}, whose optional fields its
 * writers leave out with an offset of 0, and whose readers find the fields that a later version of
 * a message or a later revision of a table appends missing from the tables that don't hold them:
 * how tests read its messages back, describe their tables in the conformance suite's model, and
 * generate their fields.
 *
 * <p>A table read back describes each field that a getter finds missing, absent or of a later
 * version or revision, as an {@link AbsentField}, so that it equals the description of the table
 * written, whose absent fields are those left out. Reading a scalar that may be missing also
 * checks that its getter returns the schema's default where {@code has<Field>()} doesn't find it,
 * and reading an array, that its view is {@code null} exactly where the array is.</p>
 */
final class PresenceTables {
    /** The layout of a {@code Record} and a {@code RecordV1}, from their attributes: sized and versioned */
    static final LayoutDescription RECORD_LAYOUT = new LayoutDescription(true, true, OffsetType.UINT32);

    // The defaults that the schema gives the scalars that may be missing
    static final BoolField FLAG_DEFAULT = new BoolField(true);
    static final ScalarField TOTAL_DEFAULT = int64(-1);
    static final ScalarField Z_DEFAULT = float64(-0.5);
    static final ScalarField WEIGHT_DEFAULT = float32(0.1f);
    static final ScalarField COUNT_DEFAULT = uint16(7);
    static final ScalarField RATIO_DEFAULT = float16(1.5f);

    /** The value that a float16 without a default reads as where the table doesn't hold it */
    private static final ScalarField FLOAT16_ZERO = float16(0.0f);

    /** The layout of a {@code Measured} and a {@code MeasuredV1}, from their attributes: sized and versioned */
    static final LayoutDescription MEASURED_LAYOUT = new LayoutDescription(true, true, OffsetType.UINT32);

    private static final AbsentField ABSENT = new AbsentField();

    private PresenceTables() {}

    // Reading every field, nested tables and vector items included

    /** {@return the fields of a record, as {@link #describeRecord} describes the fields written} */
    static List<FieldDescription> readRecord(Record record) {
        var extent = record.extent();
        var label = record.label();

        var fields = new ArrayList<>(readFirstVersion(
            record.id(),
            record.name(),
            record.values(),
            record.valuesView(),
            scalar(record.hasFlag(), new BoolField(record.flag()), FLAG_DEFAULT),
            scalar(record.hasTotal(), int64(record.total()), TOTAL_DEFAULT)
        ));
        fields.set(3, nullable(record.origin(), PresenceTables::readPoint));
        fields.set(5, nullable(record.entries(), entries -> vector(entries.stream().map(PresenceTables::readEntry).toList())));
        fields.add(label == null ? ABSENT : string(label));
        fields.add(extent == null ? ABSENT : describeExtent(extent));

        return fields;
    }

    /** {@return the fields of a record of the first version, as {@link #describeRecordV1} describes them} */
    static List<FieldDescription> readRecordV1(RecordV1 record) {
        var fields = new ArrayList<>(readFirstVersion(
            record.id(),
            record.name(),
            record.values(),
            record.valuesView(),
            scalar(record.hasFlag(), new BoolField(record.flag()), FLAG_DEFAULT),
            scalar(record.hasTotal(), int64(record.total()), TOTAL_DEFAULT)
        ));
        fields.set(3, nullable(record.origin(), point -> table(float64(point.x()), float64(point.y()))));
        fields.set(5, nullable(record.entries(), entries -> vector(entries.stream().map(PresenceTables::readEntryV1).toList())));

        return fields;
    }

    /**
     * {@return the fields that both versions of a record hold, with the nested table and the vector
     * left for each version to read}, after checking that the view of the values is {@code null}
     * exactly where they are, and holds them otherwise
     */
    private static List<FieldDescription> readFirstVersion(
        long id,
        @Nullable String name,
        double @Nullable [] values,
        @Nullable DoubleBuffer valuesView,
        FieldDescription flag,
        FieldDescription total
    ) {
        assertEquals(values == null, valuesView == null, "The view of the values is null as they are");
        if (values != null && valuesView != null) {
            var viewed = new double[valuesView.remaining()];
            valuesView.get(viewed);
            assertEquals(float64Array(values), float64Array(viewed), "The view of the values");
        }

        return List.of(
            uint32(id),
            nullable(name, GeneratedDescriptions::string),
            nullable(values, GeneratedDescriptions::float64Array),
            ABSENT,
            flag,
            ABSENT,
            total
        );
    }

    private static TableField readPoint(Point point) {
        return table(
            float64(point.x()),
            float64(point.y()),
            scalar(point.hasZ(), float64(point.z()), Z_DEFAULT),
            nullable(point.label(), GeneratedDescriptions::string)
        );
    }

    private static NestedTable readEntry(Entry entry) {
        return vectorItem(
            uint16(entry.key()),
            nullable(entry.note(), GeneratedDescriptions::string),
            scalar(entry.hasWeight(), float32(entry.weight()), WEIGHT_DEFAULT)
        );
    }

    private static NestedTable readEntryV1(EntryV1 entry) {
        return vectorItem(uint16(entry.key()), nullable(entry.note(), GeneratedDescriptions::string));
    }

    /** {@return the fields of a sample, its count absent where {@code hasCount()} doesn't find it} */
    static List<FieldDescription> readSample(Sample sample) {
        return List.of(uint32(sample.key()), scalar(sample.hasCount(), uint16(sample.count()), COUNT_DEFAULT));
    }

    /** {@return the fields of a measured message, as {@link #describeMeasured} describes the fields written} */
    static List<FieldDescription> readMeasured(Measured measured) {
        var tags = measured.tags();

        var fields = new ArrayList<>(readMeasuredFirstVersion(
            measured.id(),
            scalar(measured.hasRatio(), readFloat16(measured.ratio()), RATIO_DEFAULT),
            measured.ratios(),
            measured.ratiosView(),
            measured.flags(),
            measured.flagsView(),
            measured.names()
        ));
        fields.add(nullable(measured.detail(), PresenceTables::readDetail));
        fields.add(tags == null ? ABSENT : stringVector(List.copyOf(tags)));
        fields.add(scalar(measured.hasScale(), readFloat16(measured.scale()), FLOAT16_ZERO));

        return fields;
    }

    /** {@return the fields of a measured message of the first version, as {@link #describeMeasuredV1} describes them} */
    static List<FieldDescription> readMeasuredV1(MeasuredV1 measured) {
        var fields = new ArrayList<>(readMeasuredFirstVersion(
            measured.id(),
            scalar(measured.hasRatio(), readFloat16(measured.ratio()), RATIO_DEFAULT),
            measured.ratios(),
            measured.ratiosView(),
            measured.flags(),
            measured.flagsView(),
            measured.names()
        ));
        fields.add(nullable(measured.detail(), detail -> table(uint8(detail.count()))));

        return fields;
    }

    /**
     * {@return the fields that both versions of a measured message hold, but the detail, whose
     * tables differ}: the float16s by the bits of their view, after checking that the floats read
     * are what those bits widen to, and the bools as read, after checking that their view holds
     * the 1 or 0 that writers write each as
     */
    private static List<FieldDescription> readMeasuredFirstVersion(
        long id,
        FieldDescription ratio,
        float @Nullable [] ratios,
        @Nullable ShortBuffer ratiosView,
        boolean @Nullable [] flags,
        @Nullable ByteBuffer flagsView,
        @Nullable StringVector names
    ) {
        return List.of(
            uint32(id),
            ratio,
            readFloat16s(ratios, ratiosView),
            readFlags(flags, flagsView),
            nullable(names, strings -> stringVector(List.copyOf(strings)))
        );
    }

    private static TableField readDetail(Detail detail) {
        return table(
            uint8(detail.count()),
            nullable(detail.names(), names -> stringVector(List.copyOf(names))),
            readFlags(detail.flags(), detail.flagsView()),
            scalar(detail.hasRatio(), readFloat16(detail.ratio()), FLOAT16_ZERO)
        );
    }

    /**
     * {@return a float16 that a getter widened}, after checking that it's the float that a float16
     * widens to, and a NaN the quiet NaN of its sign, which is how writers write one
     */
    private static ScalarField readFloat16(float value) {
        var float16 = float16(value);

        var widened = Float.float16ToFloat((short) float16.value());
        assertEquals(Float.floatToRawIntBits(widened), Float.floatToRawIntBits(value), "A float16 widened");
        return float16;
    }

    /**
     * {@return the float16s of an array that may be missing, by the bits that its view holds}, after
     * checking that the view is {@code null} exactly where the array is, and that each float of the
     * array is what its bits widen to
     */
    private static FieldDescription readFloat16s(float @Nullable [] values, @Nullable ShortBuffer view) {
        assertEquals(values == null, view == null, "The view of the float16s is null as they are");
        if (values == null || view == null) {
            return ABSENT;
        }

        var bits = new long[view.remaining()];
        var widened = new float[bits.length];
        for (int i = 0; i < bits.length; i++) {
            var element = view.get(view.position() + i);
            bits[i] = element & 0xffff;
            widened[i] = Float.float16ToFloat(element);
        }
        assertEquals(float32Array(widened), float32Array(values), "The floats that the float16s widen to");

        return new ArrayField(ScalarType.FLOAT16, bits);
    }

    /**
     * {@return the bools of an array that may be missing}, after checking that its view is
     * {@code null} exactly where the array is, and holds 1 for each true and 0 for each false
     */
    private static FieldDescription readFlags(boolean @Nullable [] flags, @Nullable ByteBuffer view) {
        assertEquals(flags == null, view == null, "The view of the bools is null as they are");
        if (flags == null || view == null) {
            return ABSENT;
        }

        var expected = new byte[flags.length];
        for (int i = 0; i < flags.length; i++) {
            expected[i] = (byte) (flags[i] ? 1 : 0);
        }
        var viewed = new byte[view.remaining()];
        view.duplicate().get(viewed);
        assertArrayEquals(expected, viewed, "The bytes of the bools");

        return boolArray(flags);
    }

    /**
     * {@return a scalar that may be missing, or an absent field where the table doesn't hold it},
     * after checking that its getter returned its default then
     */
    private static FieldDescription scalar(boolean has, FieldDescription value, FieldDescription defaultValue) {
        if (has) {
            return value;
        }

        assertEquals(defaultValue, value, "The default of a scalar that the table doesn't hold");
        return ABSENT;
    }

    /** {@return the description of a value that may be {@code null}, or an absent field} */
    private static <T> FieldDescription nullable(@Nullable T value, Function<T, ? extends FieldDescription> describe) {
        return value == null ? ABSENT : describe.apply(value);
    }

    // The tables that the generated code writes, in the conformance suite's model

    static TableDescription describeRecord(Record.Fields record) {
        var origin = record.origin();
        var entries = record.entries();

        return message(
            RECORD_LAYOUT,
            Record.FORMAT_VERSION,
            uint32(record.id()),
            nullable(record.name(), GeneratedDescriptions::string),
            nullable(record.values(), GeneratedDescriptions::float64Array),
            origin == null ? ABSENT : describePoint(origin),
            nullable(record.flag(), BoolField::new),
            entries == null ? ABSENT : vector(entries.stream().map(PresenceTables::describeEntry).toList()),
            nullable(record.total(), GeneratedDescriptions::int64),
            string(record.label()),
            nullable(record.extent(), PresenceTables::describeExtent)
        );
    }

    private static TableField describePoint(Point.Fields point) {
        return table(
            float64(point.x()),
            float64(point.y()),
            float64(point.z()),
            nullable(point.label(), GeneratedDescriptions::string)
        );
    }

    private static NestedTable describeEntry(Entry.Fields entry) {
        return vectorItem(
            uint16(entry.key()),
            nullable(entry.note(), GeneratedDescriptions::string),
            float32(entry.weight())
        );
    }

    private static StructField describeExtent(Extent extent) {
        return struct(List.of(float32(extent.width()), float32(extent.height())));
    }

    static TableDescription describeRecordV1(RecordV1.Fields record) {
        var origin = record.origin();
        var entries = record.entries();

        return message(
            RECORD_LAYOUT,
            RecordV1.FORMAT_VERSION,
            uint32(record.id()),
            nullable(record.name(), GeneratedDescriptions::string),
            nullable(record.values(), GeneratedDescriptions::float64Array),
            origin == null ? ABSENT : table(float64(origin.x()), float64(origin.y())),
            nullable(record.flag(), BoolField::new),
            entries == null ? ABSENT : vector(entries.stream().map(PresenceTables::describeEntryV1).toList()),
            nullable(record.total(), GeneratedDescriptions::int64)
        );
    }

    private static NestedTable describeEntryV1(EntryV1.Fields entry) {
        return vectorItem(uint16(entry.key()), nullable(entry.note(), GeneratedDescriptions::string));
    }

    /**
     * {@return the fields of a record of the first version as a reader of the second reads them}:
     * the fields that the second version added, to the record and to its nested tables, missing
     */
    static List<FieldDescription> describeFromFirstVersion(RecordV1.Fields record) {
        var origin = record.origin();
        var entries = record.entries();

        var fields = new ArrayList<>(describeRecordV1(record).fields());
        fields.set(3, origin == null ? ABSENT : table(float64(origin.x()), float64(origin.y()), ABSENT, ABSENT));
        fields.set(5, entries == null ? ABSENT : vector(entries.stream().map(PresenceTables::describeEntryFromV1).toList()));
        fields.add(ABSENT);
        fields.add(ABSENT);

        return fields;
    }

    private static NestedTable describeEntryFromV1(EntryV1.Fields entry) {
        return vectorItem(uint16(entry.key()), nullable(entry.note(), GeneratedDescriptions::string), ABSENT);
    }

    /** {@return the fields of a record of the first version, without those that the second added} */
    static RecordV1.Fields firstVersionOf(Record.Fields record) {
        var origin = record.origin();
        var entries = record.entries();

        return new RecordV1.Fields(
            record.id(),
            record.name(),
            record.values(),
            origin == null ? null : new PointV1.Fields(origin.x(), origin.y()),
            record.flag(),
            entries == null ? null : entries.stream().map(entry -> new EntryV1.Fields(entry.key(), entry.note())).toList(),
            record.total()
        );
    }

    static TableDescription describeMeasured(Measured.Fields measured) {
        return message(
            MEASURED_LAYOUT,
            Measured.FORMAT_VERSION,
            uint32(measured.id()),
            nullable(measured.ratio(), GeneratedDescriptions::float16),
            nullable(measured.ratios(), GeneratedDescriptions::float16Array),
            nullable(measured.flags(), GeneratedDescriptions::boolArray),
            nullable(measured.names(), GeneratedDescriptions::stringVector),
            nullable(measured.detail(), PresenceTables::describeDetail),
            stringVector(measured.tags()),
            float16(measured.scale())
        );
    }

    private static TableField describeDetail(Detail.Fields detail) {
        return table(
            uint8(detail.count()),
            nullable(detail.names(), GeneratedDescriptions::stringVector),
            nullable(detail.flags(), GeneratedDescriptions::boolArray),
            nullable(detail.ratio(), GeneratedDescriptions::float16)
        );
    }

    static TableDescription describeMeasuredV1(MeasuredV1.Fields measured) {
        return message(
            MEASURED_LAYOUT,
            MeasuredV1.FORMAT_VERSION,
            uint32(measured.id()),
            nullable(measured.ratio(), GeneratedDescriptions::float16),
            nullable(measured.ratios(), GeneratedDescriptions::float16Array),
            nullable(measured.flags(), GeneratedDescriptions::boolArray),
            nullable(measured.names(), GeneratedDescriptions::stringVector),
            nullable(measured.detail(), detail -> table(uint8(detail.count())))
        );
    }

    /**
     * {@return the fields of a measured message of the first version as a reader of the second
     * reads them}: the vector of strings and the float16 that the second version added, and the
     * fields that the second revision of the detail appended, missing
     */
    static List<FieldDescription> describeMeasuredFromFirstVersion(MeasuredV1.Fields measured) {
        var detail = measured.detail();

        var fields = new ArrayList<>(describeMeasuredV1(measured).fields());
        fields.set(5, detail == null ? ABSENT : table(uint8(detail.count()), ABSENT, ABSENT, ABSENT));
        fields.add(ABSENT);
        fields.add(ABSENT);

        return fields;
    }

    /** {@return the fields of a measured message's first version, with a detail of the first revision} */
    static MeasuredV1.Fields firstVersionOf(Measured.Fields measured) {
        var detail = measured.detail();

        return new MeasuredV1.Fields(
            measured.id(),
            measured.ratio(),
            measured.ratios(),
            measured.flags(),
            measured.names(),
            detail == null ? null : new DetailV1.Fields(detail.count())
        );
    }

    // Arbitrary values of the fields, each of those that may be left out null half the time

    static Arbitrary<Record.Fields> recordFields() {
        var points = Combinators.combine(float64s(), float64s(), float64s(), optional(strings())).as(Point.Fields::new);
        var entries = Combinators.combine(uint16s(), optional(strings()), float32s()).as(Entry.Fields::new);
        var extents = Combinators.combine(float32s(), float32s()).as(Extent::new);

        // jqwik combines at most 8 arbitraries with their types
        var heads = Combinators.combine(uint32s(), optional(strings()), optional(float64Arrays()), optional(points))
            .as(Head::new);

        return Combinators.combine(
            heads,
            optional(Arbitraries.of(true, false)),
            optional(vectorsOf(entries)),
            optional(int64s()),
            strings(),
            optional(extents)
        ).as((head, flag, entryList, total, label, extent) -> new Record.Fields(
            head.id(),
            head.name(),
            head.values(),
            head.origin(),
            flag,
            entryList,
            total,
            label,
            extent
        ));
    }

    /**
     * {@return a measured message's fields}: float16s, which writers round to the nearest, and
     * float32s, arrays of them and of bools, vectors of strings, and a detail of them
     */
    static Arbitrary<Measured.Fields> measuredFields() {
        var strings = vectorsOf(strings());
        var details = Combinators.combine(uint8s(), optional(strings), optional(boolArrays()), optional(float16s()))
            .as(Detail.Fields::new);

        return Combinators.combine(
            uint32s(),
            optional(float16s()),
            optional(float16Arrays()),
            optional(boolArrays()),
            optional(strings),
            optional(details),
            strings,
            float16s()
        ).as(Measured.Fields::new);
    }

    /** The first fields of a record, which jqwik generates apart from the others */
    @SuppressWarnings("ArrayRecordComponent") // Written, not compared
    private record Head(long id, @Nullable String name, double @Nullable [] values, Point.@Nullable Fields origin) {}

    private static <T> Arbitrary<@Nullable T> optional(Arbitrary<T> values) {
        return values.injectNull(0.5);
    }
}
