package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import jakarta.json.*;
import net.jqwik.api.*;
import org.jspecify.annotations.*;

import java.io.*;
import java.nio.charset.*;
import java.nio.file.*;
import java.util.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Reads and rebuilds the tables of tafla's conformance suite, which the TypeScript runtime writes,
 * and its cases of presence, which lie apart from them in {@code presence/}: tables with absent
 * fields, and tables that a reader of a later revision reads. See {@code conformance/README.md} at
 * the root of the repository for the format of their descriptions in {@code cases.json}, which
 * {@link DescriptionJson} reads.
 */
public class ConformanceTest {
    private static final Path CONFORMANCE = Path.of(System.getProperty("tafla.conformance"));
    private static final Suite SUITE = Suite.read(CONFORMANCE);
    private static final List<Suite> SUITES = List.of(SUITE, Suite.read(CONFORMANCE.resolve("presence")));

    /** The cases of a {@code cases.json}, whose files lie in its directory */
    record Suite(Path directory, JsonObject json) {
        static Suite read(Path directory) {
            try (var reader = Json.createReader(
                Files.newBufferedReader(directory.resolve("cases.json"), StandardCharsets.UTF_8)
            )) {
                return new Suite(directory, reader.readObject());
            } catch (IOException ex) {
                throw new UncheckedIOException(ex);
            }
        }

        List<Case> cases(String kind) {
            return json.getJsonArray(kind).stream().map(value -> new Case(this, value.asJsonObject())).toList();
        }
    }

    /** A case of a suite, which shows as its name when a property fails */
    record Case(Suite suite, JsonObject description) {
        String name() {
            return description.getString("name");
        }

        byte[] bytes() {
            try {
                return Files.readAllBytes(suite.directory().resolve(description.getString("file")));
            } catch (IOException ex) {
                throw new UncheckedIOException(ex);
            }
        }

        @Override
        public String toString() {
            return name();
        }
    }

    /**
     * A conversion of the main suite: a value that a writer converts to a {@code type} that doesn't
     * hold it, and the bytes that it writes, which shows as its name when a property fails
     */
    record Conversion(JsonObject description) {
        String name() {
            return description.getString("name");
        }

        String type() {
            return description.getString("type");
        }

        /** {@return the value, which is exact as a {@code float} as well as a {@code double}} */
        float value() {
            var value = DescriptionJson.float64(Objects.requireNonNull(description.get("value")));
            var narrowed = (float) value;
            if (Double.doubleToRawLongBits(narrowed) != Double.doubleToRawLongBits(value) && !Double.isNaN(value)) {
                throw new IllegalArgumentException(String.format("%s isn't exact as a float: %s", name(), value));
            }

            return narrowed;
        }

        byte[] bytes() {
            var json = description.getJsonArray("bytes");
            var bytes = new byte[json.size()];
            for (int i = 0; i < bytes.length; i++) {
                bytes[i] = (byte) json.getInt(i);
            }

            return bytes;
        }

        @Override
        public String toString() {
            return name();
        }
    }

    /** A read or a rejection of the main suite, which shows as its name when a property fails */
    record Described(JsonObject description) {
        @Override
        public String toString() {
            return description.getString("name");
        }
    }

    /** {@return the cases of a kind, of every suite} */
    private static List<Case> cases(String kind) {
        return SUITES.stream().flatMap(suite -> suite.cases(kind).stream()).toList();
    }

    /**
     * {@return the valid case of its own suite whose table description reads an equivalent or
     * invalid case's bytes}
     */
    private static Case validCaseOf(Case otherCase) {
        var name = otherCase.description().getString("case");

        return otherCase.suite().cases("valid").stream()
            .filter(candidate -> candidate.name().equals(name))
            .findFirst()
            .orElseThrow(() -> new IllegalArgumentException("There's no valid case " + name));
    }

    /** {@return the description of the valid case's table} */
    private static TableDescription tableOf(Case validCase) {
        return DescriptionJson.readTable(validCase.description().getJsonObject("table"));
    }

    @Provide
    Arbitrary<Conversion> conversions() {
        return Arbitraries.of(
            SUITE.json().getJsonArray("conversions").stream().map(value -> new Conversion(value.asJsonObject())).toList()
        );
    }

    @Provide
    Arbitrary<Case> validCases() {
        return Arbitraries.of(cases("valid"));
    }

    @Provide
    Arbitrary<Case> equivalentCases() {
        return Arbitraries.of(cases("equivalent"));
    }

    @Provide
    Arbitrary<Case> invalidCases() {
        return Arbitraries.of(cases("invalid"));
    }

    @Provide
    Arbitrary<Described> reads() {
        return Arbitraries.of(described("reads"));
    }

    @Provide
    Arbitrary<Described> rejections() {
        return Arbitraries.of(described("rejections"));
    }

    /** {@return the descriptions of the main suite's section}, such as its reads */
    private static List<Described> described(String section) {
        return SUITE.json().getJsonArray(section).stream().map(value -> new Described(value.asJsonObject())).toList();
    }

    /**
     * Each value read back as described, each absent field's offset 0, and a table that describes
     * the fields that a later revision appends without them
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_read_every_valid_table(@ForAll("validCases") Case validCase) {
        var table = tableOf(validCase);

        assertEquals(table, DescriptionReader.strict(validCase.bytes(), table.layout()).readTable(table));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_rebuild_every_valid_table_byte_for_byte(@ForAll("validCases") Case validCase) {
        var table = tableOf(validCase);
        assertArrayEquals(validCase.bytes(), Tables.build(table).bytes());

        // The sizer and the writer write nested tables straight into their parent, each in its own
        // offset type, so they write every case but those that nest a table with a header
        if (Tables.nestsHeaderless(table)) {
            assertArrayEquals(validCase.bytes(), Tables.write(table));
        }
    }

    /**
     * Bytes that differ from a valid case's read the values that it describes, header included,
     * since readers accept more than writers write, such as any byte other than 0 as a true bool
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_read_every_equivalent_table_as_its_valid_case(@ForAll("equivalentCases") Case equivalentCase) {
        var table = tableOf(validCaseOf(equivalentCase));

        assertEquals(table, DescriptionReader.strict(equivalentCase.bytes(), table.layout()).readTable(table));
    }

    /**
     * The fields before the case's field read as described, and the field throws a
     * {@code DecodeException}, of the case's error's kind and numbers when it has one
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_read_invalid_tables_up_to_the_field_that_throws(@ForAll("invalidCases") Case invalidCase) {
        var table = tableOf(validCaseOf(invalidCase));
        var fields = table.fields();
        var field = invalidCase.description().getInt("field");
        var reader = DescriptionReader.strict(invalidCase.bytes(), table.layout());

        for (int index = 0; index < field; index++) {
            assertEquals(fields.get(index), reader.readRootField(index, fields.get(index)), "field " + index);
        }

        var exception = assertThrows(DecodeException.class, () -> reader.readRootField(field, fields.get(field)));
        if (invalidCase.description().get("error") instanceof JsonObject error) {
            assertEquals(error, reader.describe(exception));
        }
    }

    /**
     * Each read of bytes that aren't a table's returns its value, as the suite describes values, or
     * throws a {@code DecodeException} of its error's kind and numbers
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_return_the_value_or_throw_the_error_of_every_read(@ForAll("reads") Described read) {
        var description = read.description();
        var expected = description.get("error") instanceof JsonObject error
            ? outcome(null, error)
            : outcome(description.get("value"), null);

        assertEquals(expected, Reads.outcomeOf(() -> Reads.perform(description)));
    }

    /**
     * Each rejection's table throws a {@code BuildException} of its error's kind and numbers at its
     * step, and its neighbour builds to that step, and when it has a length, writes that many bytes.
     * A Java array holds a table of up to 2^31 - 9 bytes, so a neighbour without a length may be
     * longer than one, which its builder rejects as too long.
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_reject_every_rejection_and_build_its_neighbour(@ForAll("rejections") Described rejection) {
        var description = rejection.description();
        var step = Rejections.readStep(description.getJsonObject("fails"));
        var table = Rejections.readTable(description.getJsonObject("table"));

        var exception = assertThrows(BuildException.class, () -> Rejections.buildTo(table, step, false));
        assertEquals(description.getJsonObject("error"), Rejections.describe(exception));

        var neighbour = Objects.requireNonNull(description.getJsonObject("neighbour"), "Every rejection has a neighbour");
        var neighbourTable = Rejections.readTable(neighbour.getJsonObject("table"));
        if (neighbour.get("length") instanceof JsonNumber length) {
            var bytes = Rejections.buildTo(neighbourTable, step, true).orElseThrow();
            assertEquals(length.longValueExact(), bytes.length);
        } else {
            try {
                Rejections.buildTo(neighbourTable, step, false);
            } catch (BuildException tooLong) {
                assertEquals(BuildException.Kind.TOO_LONG, tooLong.kind(), tooLong::getMessage);
                assertTrue(tooLong.length() > Integer.MAX_VALUE - 8, tooLong::getMessage);
            }
        }
    }

    /** {@return a read's or a value's outcome as the suite describes it}: its value, or its error */
    static JsonObject outcome(@Nullable JsonValue value, @Nullable JsonObject error) {
        var json = Json.createObjectBuilder();
        if (error != null) {
            return json.add("error", error).build();
        }

        return json.add("value", Objects.requireNonNull(value)).build();
    }

    /**
     * Writes each conversion's value as a float16 field and as an array's element, with the sizer's
     * writer and with the builder, and as the bits of {@link TableWriter#float16Bits}, which
     * generated structs write, and reads the bytes back as the value rounded
     */
    @Property(generation = GenerationMode.EXHAUSTIVE, shrinking = ShrinkingMode.OFF)
    void should_write_every_conversion_as_its_bytes_and_read_them_back_rounded(
        @ForAll("conversions") Conversion conversion
    ) {
        assertEquals("float16", conversion.type());
        var value = conversion.value();
        var expected = conversion.bytes();
        var bits = (short) ((expected[0] & 0xff) | (expected[1] & 0xff) << Byte.SIZE);

        var sizer = new TableSizer(2);
        sizer.addFloat16();
        sizer.addFloat16Array(1);
        var writer = sizer.writer();
        writer.setFloat16(0, value);
        writer.setFloat16Array(1, new float[] {value});
        var bytes = writer.bytes();

        var builder = new TableBuilder(2);
        builder.setFloat16(value);
        builder.setFloat16Array(new float[] {value});

        var reader = new TableReader(bytes);
        var field = reader.rootOffset(0);
        var array = reader.rootOffset(1);
        var element = array + Integer.BYTES;

        assertArrayEquals(bytes, builder.bytes());
        assertArrayEquals(expected, Arrays.copyOfRange(bytes, field, field + Short.BYTES));
        assertArrayEquals(expected, Arrays.copyOfRange(bytes, element, element + Short.BYTES));
        assertEquals(bits, TableWriter.float16Bits(value));

        // Floats compare by their bits, -0 as other than 0, and NaN as itself
        var rounded = Float.float16ToFloat(bits);
        assertEquals(rounded, reader.getFloat16(field));
        assertArrayEquals(new float[] {rounded}, reader.getFloat16Array(array));
        assertEquals(bits, reader.getFloat16ArrayView(array).get(0));
    }
}
