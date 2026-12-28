package io.github.snovader.tafla.test;

import io.github.snovader.tafla.OffsetType;
import io.github.snovader.tafla.test.GeneratedMessage.Versions;

import java.util.*;
import java.util.stream.*;

import static io.github.snovader.tafla.test.ScalarType.*;
import static java.util.Map.entry;

/**
 * The code that tafla-gen generates from the example schemas in {@code schemas/}: every message,
 * struct and enum, and what reflection over the generated classes can't find, or mustn't be
 * trusted to. That's what each message's attributes give it, written here as its schema writes
 * them: its offset type and whether its header holds its length, which its code keeps private, and
 * its versions, which its code's constants must repeat, and the scalar type of each field whose
 * Java type more than one scalar type is, as {@link GeneratedFields} describes. A new message or
 * struct costs an entry here, and the kinds of such fields, and the properties of
 * {@link GeneratedMessagesTest} and {@link GeneratedStructsTest} check it.
 */
final class GeneratedCode {
    private static final boolean SIZED = true;
    private static final boolean UNSIZED = false;

    /**
     * The messages of layouts.tafla, whose fields are the same: those of the layouts that the other
     * schemas don't declare, with the largest version that the offset type holds
     */
    static final List<GeneratedMessage> LAYOUTS = List.of(
        message("layouts.Uint8OffsetsVersioned", OffsetType.UINT8, UNSIZED, version(255)),
        message("layouts.Uint16OffsetsSized", OffsetType.UINT16, SIZED),
        message("layouts.Uint16OffsetsVersioned", OffsetType.UINT16, UNSIZED, version(65_535)),
        message("layouts.Uint32OffsetsSized", OffsetType.UINT32, SIZED)
    );

    /**
     * The scalar type of each field of a {@code short}, an {@code int}, a {@code long} or a
     * {@code float}, alone, boxed or in an array, by the name of the generated record and of the
     * field. Those of {@code byte}s and {@code double}s are int8s and float64s.
     */
    static final Map<String, Map<String, ScalarType>> KINDS = withLayouts(Map.ofEntries(
        entry("layouts.Batch.Fields", ofType(UINT8, "tag", "tail")),
        // shapes.tafla, whose enums Priority and State are an int8 and a uint16
        entry("shapes.Point.Fields", Map.of("id", INT64)),
        entry("shapes.Columns.Fields", Map.of("base", INT64, "keys", UINT32, "a", FLOAT32, "b", FLOAT32)),
        entry("shapes.Item.Fields", Map.of("value", FLOAT32)),
        entry("shapes.Pair.Fields", Map.of("first", FLOAT32, "second", FLOAT32)),
        entry("shapes.Sample", Map.of("key", UINT32, "a", FLOAT32, "b", FLOAT32)),
        entry("shapes.Task.Fields", Map.of("history", UINT16)),
        entry("shapes.Step", Map.of("state", UINT16, "seconds", UINT32)),

        // all_types.tafla, whose Scalars, Arrays and Packed name their fields after their types,
        // and whose enums are stored as the integer types that the schema gives them
        entry("all_types.Scalars.Fields", ofEveryType()),
        entry("all_types.Arrays.Fields", ofEveryType()),
        entry("all_types.Packed", ofEveryType()),
        entry("all_types.Outer.Fields", Map.of("count", UINT32)),
        entry("all_types.Tree.Fields", Map.of("value", INT32)),
        entry("all_types.Keywords.Fields", ofType(UINT8, "class_", "default_", "in", "match", "self")),
        entry("all_types.StringVectors.Fields", Map.of("id", UINT32)),
        entry("all_types.NarrowStringVectors.Fields", Map.of("count", UINT8)),
        entry("all_types.Documented", Map.of("one", UINT8, "two", UINT16, "undocumented", UINT32)),
        entry("all_types.Point", Map.of("x", FLOAT32, "y", FLOAT32)),
        entry("all_types.Enums.Fields", Map.ofEntries(
            entry("level", UINT8),
            entry("levels", UINT8),
            entry("word", UINT8),
            entry("unit", UINT16),
            entry("units", UINT16),
            entry("change", INT16),
            entry("changes", INT16),
            entry("status", UINT32),
            entry("statuses", UINT32),
            entry("sign", INT32),
            entry("signs", INT32),
            entry("mask", UINT64),
            entry("masks", UINT64),
            entry("extent", INT64),
            entry("extents", INT64)
        )),
        entry("all_types.Step.Fields", Map.of("level", UINT8)),
        entry("all_types.Mark", Map.of("level", UINT8, "change", INT16, "weight", FLOAT32, "extent", INT64)),
        entry("all_types.Turn", Map.of("mask", UINT64)),

        // fixed_fields.tafla
        entry("fixed_fields.Vec2", Map.of("x", FLOAT32, "y", FLOAT32)),
        entry("fixed_fields.Range.Fields", Map.of("start", UINT32, "end", UINT32)),
        entry("fixed_fields.Frame.Fields", Map.of("flags", UINT16)),
        entry("fixed_fields.Tiny.Fields", Map.of("id", UINT16, "kind", UINT8)),
        entry("fixed_fields.Tagged.Fields", Map.of("id", UINT32)),
        entry("fixed_fields.Header.Fields", Map.of("kind", UINT8, "length", UINT16, "values", UINT8)),
        entry("fixed_fields.Pixel.Fields", Map.of("color", UINT32)),
        entry("fixed_fields.Strip.Fields", Map.of("id", UINT32, "values", UINT16)),
        entry("fixed_fields.Track.Fields", Map.of("id", UINT32, "points", FLOAT32)),
        entry("fixed_fields.Overflow.Fields", Map.of("id", UINT8)),

        // presence.tafla, whose enum Level is a uint8
        entry("presence.Record.Fields", Map.of("id", UINT32, "total", INT64)),
        entry("presence.RecordV1.Fields", Map.of("id", UINT32, "total", INT64)),
        entry("presence.Entry.Fields", Map.of("key", UINT16, "weight", FLOAT32)),
        entry("presence.EntryV1.Fields", Map.of("key", UINT16)),
        entry("presence.Extent", Map.of("width", FLOAT32, "height", FLOAT32)),
        entry("presence.Sample.Fields", Map.of("key", UINT32, "count", UINT16)),
        entry("presence.SampleV1.Fields", Map.of("key", UINT32)),
        entry("presence.Graded.Fields", ofType(UINT8, "grade", "level", "levels", "floor")),
        entry("presence.Measured.Fields", Map.of("id", UINT32, "ratio", FLOAT16, "ratios", FLOAT16, "scale", FLOAT16)),
        entry("presence.MeasuredV1.Fields", Map.of("id", UINT32, "ratio", FLOAT16, "ratios", FLOAT16)),
        entry("presence.Detail.Fields", Map.of("count", UINT8, "ratio", FLOAT16)),
        entry("presence.DetailV1.Fields", Map.of("count", UINT8)),
        entry("presence.Wide.Fields", Map.of("id", UINT32, "count", UINT32)),
        entry("presence.WideV1.Fields", Map.of("id", UINT32)),
        entry("presence.Interval.Fields", ofType(INT32, "start", "stop")),
        entry("presence.IntervalV1.Fields", ofType(INT32, "start", "stop"))
    ));

    /** The offset type of each nested table that the schemas give one other than uint32 */
    static final Map<String, OffsetType> OFFSET_TYPES = Map.of(
        "layouts.Page.Fields", OffsetType.UINT8,
        "fixed_fields.Reading.Fields", OffsetType.UINT8
    );

    /** The alignment of the items of each vector that the schemas declare {@code (aligned)} */
    static final Map<String, Integer> ALIGNMENTS = Map.of(
        "layouts.Batch.Fields.pages", 8,
        "layouts.Page.Fields.children", 8
    );

    /** Every message of the example schemas, but {@link #OVERFLOW} */
    static final List<GeneratedMessage> MESSAGES = Stream.of(
        Stream.of(
            message("shapes.Point"),
            message("shapes.Document", OffsetType.UINT32, SIZED, version(1)),
            message("shapes.ItemList"),
            message("shapes.Task")
        ),
        LAYOUTS.stream(),
        Stream.of(
            message("layouts.Batch", OffsetType.UINT16, SIZED),
            message("layouts.SmallBatch", OffsetType.UINT8, UNSIZED),
            message("all_types.Scalars"),
            message("all_types.Arrays"),
            message("all_types.Nested"),
            message("all_types.Reserved"),
            message("all_types.StringVectors"),
            message("all_types.NarrowStringVectors", OffsetType.UINT16, UNSIZED),
            message("all_types.Structs"),
            message("all_types.Enums"),

            // Fixed fields, which the generated code lays out itself
            message("fixed_fields.Tiny", OffsetType.UINT8, SIZED),
            message("fixed_fields.Tagged", OffsetType.UINT8, SIZED, version(3)),
            message("fixed_fields.Header", OffsetType.UINT8, UNSIZED),
            message("fixed_fields.Pixel", OffsetType.UINT16, SIZED, version(2)),
            message("fixed_fields.Strip", OffsetType.UINT16, UNSIZED),
            message("fixed_fields.Box", version(1)),
            message("fixed_fields.Track"),
            message("fixed_fields.Label"),
            message("fixed_fields.Span"),
            message("fixed_fields.Series", OffsetType.UINT16, UNSIZED),

            // Fields that writers leave out, and versions that read others, whose tests of their
            // own read them as one another and check the defaults of the scalars left out
            message("presence.Record", OffsetType.UINT32, SIZED, version(2).since(1)),
            message("presence.RecordV1", OffsetType.UINT32, SIZED, version(1)),
            message("presence.Sample"),
            message("presence.SampleV1"),
            message("presence.Graded"),
            message("presence.Measured", OffsetType.UINT32, SIZED, version(2).since(1)),
            message("presence.MeasuredV1", OffsetType.UINT32, SIZED, version(1)),
            message("presence.Wide", version(4_294_967_295L).since(1)),
            message("presence.WideV1", version(2_147_483_647)),
            message("presence.Interval", version(2).since(1)),
            message("presence.IntervalV1", version(1))
        )
    ).flatMap(messages -> messages).toList();

    /**
     * The message of {@code fixed_fields.tafla} whose fixed fields alone are too long for its uint8
     * offsets, which nothing can write, so it has tests of its own
     */
    static final GeneratedMessage OVERFLOW = message("fixed_fields.Overflow", OffsetType.UINT8, UNSIZED);

    /** Every struct of the example schemas */
    static final List<GeneratedStruct> STRUCTS = Stream.of(
        "shapes.Sample",
        "shapes.Step",
        "all_types.Segment",
        "all_types.Point",
        "all_types.Packed",
        "all_types.Documented",
        "all_types.Mark",
        "all_types.Turn",
        "fixed_fields.Vec2",
        "fixed_fields.Quad",
        "fixed_fields.Block",
        "presence.Extent"
    ).map(GeneratedStruct::new).toList();

    /**
     * Every enum of the example schemas, with the Java type of its constants, which its fields read
     * as, and the values that the schema names, by their constants' names
     */
    static final List<GeneratedEnum> ENUMS = List.of(
        new GeneratedEnum("shapes.Priority", byte.class, Map.of("LOW", -1L, "NORMAL", 0L, "HIGH", 1L)),
        new GeneratedEnum("shapes.State", int.class, Map.of("WAITING", 0L, "RUNNING", 1L, "DONE", 2L, "FAILED", 1000L)),
        new GeneratedEnum("all_types.Level", short.class, Map.of("LOW", 0L, "MEDIUM", 1L, "HIGH", 2L)),
        new GeneratedEnum(
            "all_types.Direction",
            byte.class,
            Map.of("BACKWARD", -1L, "NONE", 0L, "FORWARD", 1L, "FURTHEST_BACK", -128L)
        ),
        new GeneratedEnum("all_types.Unit", int.class, Map.of("LAST", 65_535L, "FIRST", 0L, "V_2", 2L)),
        new GeneratedEnum("all_types.Change", short.class, Map.of("LEAST", -32_768L, "GREATEST", 32_767L)),
        new GeneratedEnum(
            "all_types.Status",
            long.class,
            Map.of("OK", 0L, "NOT_FOUND", 404L, "GREATEST", 4_294_967_295L)
        ),
        new GeneratedEnum(
            "all_types.Sign",
            int.class,
            Map.of("LEAST", -2_147_483_648L, "GREATEST", 2_147_483_647L)
        ),
        // A uint64 beyond a long's greatest is the long of its bits
        new GeneratedEnum(
            "all_types.Mask",
            long.class,
            Map.ofEntries(
                entry("NONE", 0L),
                entry("ONE", 1L),
                entry("BEYOND_FLOAT64", 9_007_199_254_740_993L),
                entry("ALL", Long.parseUnsignedLong("18446744073709551615"))
            )
        ),
        new GeneratedEnum(
            "all_types.Extent",
            long.class,
            Map.of("LEAST", -9_223_372_036_854_775_808L, "ZERO", 0L, "GREATEST", 9_223_372_036_854_775_807L)
        ),
        new GeneratedEnum(
            "all_types.Word",
            short.class,
            Map.ofEntries(
                entry("CLASS", 0L),
                entry("DEFAULT", 1L),
                entry("IN", 2L),
                entry("MATCH", 3L),
                entry("SELF", 4L),
                entry("TYPE", 5L),
                entry("TRUE", 6L),
                entry("NULL", 7L),
                entry("NONE", 8L),
                entry("INIT", 9L),
                entry("NEW", 10L),
                entry("NAME", 11L),
                entry("VALUE", 12L)
            )
        ),
        new GeneratedEnum("presence.Level", short.class, Map.of("LOW", 0L, "HIGH", 2L))
    );

    /** An enum's name, the Java type of its constants, and their values by their names, as longs */
    record GeneratedEnum(String name, Class<?> type, Map<String, Long> values) {
        /** {@return the class of the enum's constants} */
        Class<?> enumClass() {
            try {
                return Class.forName("io.github.snovader.tafla.test.generated." + name);
            } catch (ClassNotFoundException ex) {
                throw new IllegalArgumentException(name + " isn't generated", ex);
            }
        }

        @Override
        public String toString() {
            return name;
        }
    }

    private GeneratedCode() {}

    /** {@return a message of uint32 offsets and no length or version in its header} */
    private static GeneratedMessage message(String name) {
        return new GeneratedMessage(name, OffsetType.UINT32, UNSIZED, null);
    }

    /** {@return a message of uint32 offsets and a version, but no length, in its header} */
    private static GeneratedMessage message(String name, Versions versions) {
        return new GeneratedMessage(name, OffsetType.UINT32, UNSIZED, versions);
    }

    /** {@return a message without a version in its header} */
    private static GeneratedMessage message(String name, OffsetType offsetType, boolean sized) {
        return new GeneratedMessage(name, offsetType, sized, null);
    }

    private static GeneratedMessage message(String name, OffsetType offsetType, boolean sized, Versions versions) {
        return new GeneratedMessage(name, offsetType, sized, versions);
    }

    /** {@return the versions of a message that writes {@code version} and reads it alone} */
    private static Versions version(long version) {
        return new Versions(version, OptionalLong.empty());
    }

    /** {@return the message of the table of the name}, such as {@code shapes.Point} */
    static GeneratedMessage messageNamed(String name) {
        return MESSAGES.stream()
            .filter(message -> message.name().equals(name))
            .findFirst()
            .orElseThrow(() -> new IllegalArgumentException(name + " isn't in the table"));
    }

    /** {@return the struct of the table of the name}, such as {@code shapes.Sample} */
    static GeneratedStruct structNamed(String name) {
        return STRUCTS.stream()
            .filter(struct -> struct.name().equals(name))
            .findFirst()
            .orElseThrow(() -> new IllegalArgumentException(name + " isn't in the table"));
    }

    /** {@return the kinds of fields named after their scalar types, as those of Scalars are} */
    private static Map<String, ScalarType> ofEveryType() {
        return Arrays.stream(ScalarType.values()).collect(Collectors.toMap(ScalarType::jsonName, type -> type));
    }

    private static Map<String, ScalarType> ofType(ScalarType type, String... fields) {
        return Arrays.stream(fields).collect(Collectors.toMap(field -> field, field -> type));
    }

    /** {@return the kinds, and those of the fields of layouts.tafla, which every message of it has} */
    private static Map<String, Map<String, ScalarType>> withLayouts(Map<String, Map<String, ScalarType>> kinds) {
        var withLayouts = new HashMap<>(kinds);
        for (var message : LAYOUTS) {
            withLayouts.put(message.name() + ".Fields", Map.of("id", UINT32, "values", UINT16));
        }

        return Map.copyOf(withLayouts);
    }
}
