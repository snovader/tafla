package io.github.snovader.tafla.test;

import io.github.snovader.tafla.BuildException;
import io.github.snovader.tafla.DecodeException;
import io.github.snovader.tafla.OffsetType;
import io.github.snovader.tafla.test.GeneratedFields.ViewOrder;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.lang.reflect.Modifier;
import java.net.URISyntaxException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import java.util.function.Predicate;

import static io.github.snovader.tafla.test.DecodeAssertions.*;
import static io.github.snovader.tafla.test.GeneratedCode.*;
import static io.github.snovader.tafla.test.GivenBytesAssertions.*;
import static org.junit.jupiter.api.Assertions.*;

/**
 * Every message of the code that tafla-gen generates from the example schemas, which
 * {@link GeneratedCode#MESSAGES} lists: it's written as {@code TableBuilder} writes the same fields,
 * into new bytes and into longer bytes that the caller gives, reads them back through its getters
 * and the views of its vectors, by index from the last item and in order, reads corrupted and
 * arbitrary bytes as values or {@link DecodeException}, and reads its version and rejects every
 * other. Values read back compare with those written by their descriptions, which compare floats
 * by their bits and arrays by their elements.
 */
public class GeneratedMessagesTest {
    private static final String GENERATED = "io/github/snovader/tafla/test/generated";

    // The tables

    @Example
    void the_tables_list_every_message_struct_and_enum_of_the_example_schemas() {
        var generated = generatedClasses();

        assertEquals(
            names(generated, GeneratedMessagesTest::isMessage),
            sorted(MESSAGES.stream().map(GeneratedMessage::type).toList(), OVERFLOW.type()),
            "The messages"
        );
        assertEquals(
            names(generated, GeneratedFields::isStruct),
            sorted(STRUCTS.stream().map(GeneratedStruct::type).toList()),
            "The structs"
        );
        assertEquals(
            names(generated, GeneratedMessagesTest::isEnum),
            sorted(ENUMS.stream().map(GeneratedCode.GeneratedEnum::enumClass).toList()),
            "The enums"
        );
    }

    /** {@return whether a generated class is a message: a class that reads a table's bytes} */
    private static boolean isMessage(Class<?> type) {
        return Arrays.stream(type.getConstructors())
            .anyMatch(constructor -> Arrays.equals(constructor.getParameterTypes(), new Class<?>[] {byte[].class}));
    }

    /** {@return whether a generated class is an enum: a class of static constants alone} */
    private static boolean isEnum(Class<?> type) {
        return !type.isRecord()
            && type.getDeclaredMethods().length == 0
            && Arrays.stream(type.getDeclaredFields()).allMatch(field -> Modifier.isStatic(field.getModifiers()));
    }

    /** {@return the top-level classes of every schema's generated package} */
    private static List<Class<?>> generatedClasses() {
        try (var files = Files.walk(Path.of(ClassLoader.getSystemResource(GENERATED).toURI()))) {
            return files.map(Path::toString)
                .filter(file -> file.endsWith(".class") && !file.contains("$"))
                .map(GeneratedMessagesTest::classOf)
                .toList();
        } catch (IOException ex) {
            throw new UncheckedIOException(ex);
        } catch (URISyntaxException ex) {
            throw new IllegalStateException(ex);
        }
    }

    private static Class<?> classOf(String file) {
        var separator = java.io.File.separatorChar;
        var name = file.substring(file.indexOf(GENERATED.replace('/', separator)), file.length() - ".class".length());
        try {
            return Class.forName(name.replace(separator, '.'));
        } catch (ClassNotFoundException ex) {
            throw new IllegalStateException(ex);
        }
    }

    private static List<String> names(List<Class<?>> classes, Predicate<Class<?>> filter) {
        return sorted(classes.stream().filter(filter).toList());
    }

    private static List<String> sorted(List<Class<?>> classes, Class<?>... more) {
        var names = new ArrayList<String>();
        for (var type : classes) {
            names.add(GeneratedFields.nameOf(type));
        }
        for (var type : more) {
            names.add(GeneratedFields.nameOf(type));
        }
        names.sort(null);

        return names;
    }

    // Writing

    @ForEveryMessage
    void is_written_as_TableBuilder_writes_its_fields_or_fails_as_it_fails(
        GeneratedMessage message,
        @ForAll("fields") Object fields
    ) {
        var table = message.describe(fields);

        byte[] byHand;
        try {
            byHand = Tables.build(table).bytes();
        } catch (BuildException rejected) {
            assertRejectedAs(rejected, assertThrows(BuildException.class, () -> message.serialize(fields)));
            return;
        }

        assertArrayEquals(byHand, message.serialize(fields), table::toString);
    }

    @ForEveryMessage
    void writes_into_longer_bytes_what_serialize_writes_and_rejects_shorter_bytes_untouched(
        GeneratedMessage message,
        @ForAll("writable") Object fields,
        @ForAll @IntRange(max = 16) int extra,
        @ForAll @IntRange(min = 0) int cut,
        @ForAll byte fill
    ) {
        var bytes = message.serialize(fields);

        assertWrittenInto(bytes, longer -> message.serializeInto(fields, longer), extra, fill);
        assertTooShort(bytes.length, shorter -> message.serializeInto(fields, shorter), 1 + cut % bytes.length, fill);
    }

    // Reading

    @ForEveryMessage
    void reads_back_its_fields_from_its_bytes_and_from_longer_bytes_written_into(
        GeneratedMessage message,
        @ForAll("writable") Object fields,
        @ForAll @IntRange(max = 16) int extra,
        @ForAll byte fill
    ) {
        var longer = new byte[message.serialize(fields).length + extra];
        Arrays.fill(longer, fill);
        message.serializeInto(fields, longer);

        for (var bytes : List.of(message.serialize(fields), longer)) {
            for (var order : ViewOrder.values()) {
                assertReadBack(message, fields, message.read(bytes, order), order);
            }
        }
    }

    @ForEveryMessage
    void reads_corrupted_bytes_as_values_or_throws_DecodeException(
        GeneratedMessage message,
        @ForAll("writable") Object fields,
        @ForAll @Size(min = 1, max = 3) List<@From("corruptions") Corruption> corruptions
    ) {
        var bytes = message.serialize(fields);
        for (var corruption : corruptions) {
            bytes = corruption.applyTo(bytes);
        }

        assertReadsValuesOrDecodeException(message, bytes);
    }

    @ForEveryMessage
    void reads_any_bytes_as_values_or_throws_DecodeException(
        GeneratedMessage message,
        @ForAll @Size(max = 64) byte[] bytes
    ) {
        assertReadsValuesOrDecodeException(message, bytes);
    }

    private static void assertReadsValuesOrDecodeException(GeneratedMessage message, byte[] bytes) {
        for (var order : ViewOrder.values()) {
            assertValuesOrDecodeException(() -> message.read(bytes, order));
        }
    }

    // Versions

    @Example
    void the_constants_of_each_message_repeat_the_versions_that_its_schema_gives_it() {
        var messages = new ArrayList<>(MESSAGES);
        messages.add(OVERFLOW);

        for (var message : messages) {
            assertEquals(message.version(), message.constant("FORMAT_VERSION"), message.name() + ".FORMAT_VERSION");
            assertEquals(message.since(), message.constant("FIRST_VERSION"), message.name() + ".FIRST_VERSION");
        }
    }

    @ForEveryMessage(versioned = true)
    void reads_its_version_and_rejects_every_other_with_DecodeException(
        GeneratedMessage message,
        @ForAll("fields") Object fields,
        @ForAll("versions") long version
    ) {
        var bytes = Tables.build(message.describe(fields).withVersion(version)).bytes();
        var own = message.version().orElseThrow();

        assertEquals(version, message.versionOf(bytes));
        if (version == own) {
            assertReadBack(message, fields, message.read(bytes, ViewOrder.ITERATED), ViewOrder.ITERATED);
        } else if (version >= message.firstVersion() && version < own) {
            assertDoesNotThrow(() -> message.reader(bytes));
        } else {
            var error = assertThrows(DecodeException.class, () -> message.reader(bytes));
            assertEquals(version, error.version());
            if (message.readsVersionRange()) {
                assertEquals(DecodeException.Kind.VERSION_OUTSIDE_RANGE, error.kind());
                assertEquals(List.of(message.firstVersion(), own), List.of(error.first(), error.last()));
            } else {
                assertEquals(DecodeException.Kind.UNSUPPORTED_VERSION, error.kind());
                assertEquals(own, error.supported());
            }
        }
    }

    @ForEveryMessage(versioned = true)
    void the_version_of_bytes_that_end_before_it_throws_an_out_of_range_DecodeException(
        GeneratedMessage message,
        @ForAll("fields") Object fields,
        @ForAll @IntRange(min = 0) int cut
    ) {
        // The version follows the length, when the header holds it
        var bytes = Arrays.copyOf(message.serialize(fields), cut % message.layout().headerSize());

        var error = assertThrows(DecodeException.class, () -> message.versionOf(bytes));
        assertEquals(DecodeException.Kind.OUT_OF_RANGE, error.kind());
    }

    // A message that nothing writes

    /**
     * {@code Overflow}'s fixed fields alone, a uint8 and a 256-byte struct, are too long for its
     * uint8 offsets, so it can't take the properties of a message that's written. Its writers lay
     * out its fields one by one rather than whole, and fail as {@code TableBuilder} fails.
     */
    @Property
    void overflow_whose_fixed_fields_are_too_long_for_its_offsets_fails_as_TableBuilder_fails(
        @ForAll("overflows") Object fields
    ) {
        var rejected = assertThrows(BuildException.class, () -> Tables.build(OVERFLOW.describe(fields)).bytes());

        var bytes = new byte[512];

        assertRejectedAs(rejected, assertThrows(BuildException.class, () -> OVERFLOW.serialize(fields)));
        assertRejectedAs(rejected, assertThrows(BuildException.class, () -> OVERFLOW.serializeInto(fields, bytes)));
        assertEquals(BuildException.Kind.TOO_LONG, rejected.kind());
        assertEquals(OffsetType.UINT8, rejected.offsetType());
    }

    /** Bytes of uint8 offsets can hold an {@code Overflow}, which its reader reads as any message */
    @Property
    void overflow_reads_any_bytes_as_values_or_throws_DecodeException(@ForAll @Size(max = 300) byte[] bytes) {
        assertReadsValuesOrDecodeException(OVERFLOW, bytes);
    }

    // Assertions

    /** Asserts that the fields read back are those written, naming the field that isn't */
    private static void assertReadBack(
        GeneratedMessage message,
        Object fields,
        List<FieldDescription> read,
        ViewOrder order
    ) {
        var names = message.fieldNames();
        var written = message.describe(fields).fields();

        assertEquals(written.size(), read.size(), () -> message + "'s fields");
        for (int i = 0; i < names.size(); i++) {
            var index = i;
            assertEquals(written.get(i), read.get(i), () -> message + "." + names.get(index) + ", read " + order);
        }
    }

    /**
     * Asserts that the generated code rejected fields as {@code TableBuilder} did: as too long for
     * the same offset type, say. A {@code TableSizer}, which generated code writes with, finds a
     * table too long once it has every field, where {@code TableBuilder} finds it at the field that
     * makes it so, so the field and the length may differ.
     */
    private static void assertRejectedAs(BuildException expected, BuildException rejected) {
        assertEquals(expected.kind(), rejected.kind(), rejected::getMessage);
        assertEquals(expected.offsetType(), rejected.offsetType(), rejected::getMessage);
    }

    // Arbitraries of the message whose tries are running

    @Provide
    Arbitrary<Object> fields() {
        return ForEveryGenerated.message().fields();
    }

    /** A recursive page or the batch holding it can exceed its own offset type. The write
     * property checks those rejections. Round trips and corruptions need bytes to read. */
    @Provide
    Arbitrary<Object> writable() {
        var message = ForEveryGenerated.message();
        return message.fields().filter(fields -> {
            try {
                Tables.build(message.describe(fields));
                return true;
            } catch (BuildException tooLong) {
                return false;
            }
        });
    }

    /** {@return the message's own version, the first that it reads, and any that its slot holds} */
    @Provide
    Arbitrary<Long> versions() {
        var message = ForEveryGenerated.message();
        var max = message.layout().offsetType().maxValue();
        var limits = Arbitraries.of(message.version().orElseThrow(), message.firstVersion(), 0L, max);

        return Arbitraries.frequencyOf(Tuple.of(1, limits), Tuple.of(2, Arbitraries.longs().between(0, max)));
    }

    @Provide
    Arbitrary<Object> overflows() {
        return OVERFLOW.fields();
    }

    @Provide
    Arbitrary<Corruption> corruptions() {
        return Corruption.corruptions();
    }
}
