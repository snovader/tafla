package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;
import jakarta.json.*;

import java.util.*;
import java.util.function.Supplier;

/**
 * The tables of the conformance suite's rejections, which a builder can't write, and their
 * neighbours, which it can, as {@code cases.json} describes them: a valid case's fields, except
 * that a large value is described by a fill rather than stored, a {@code struct[]} holds its
 * structs' bytes, and a table may have a {@code count} of more fields than it sets. See
 * {@code conformance/README.md} at the root of the repository.
 */
final class Rejections {
    private Rejections() {}

    /** Where building a rejection fails: creating the builder, setting a field, or writing it */
    sealed interface BuildStep {
        record Constructor() implements BuildStep {}

        record Field(int field) implements BuildStep {}

        record Finish() implements BuildStep {}
    }

    /**
     * A table to build, with a builder of {@code count} fields, or as many as {@code fields} when
     * it's empty
     */
    record RejectionTable(LayoutDescription layout, OptionalLong version, OptionalInt count, List<RejectionField> fields) {
        public RejectionTable {
            fields = List.copyOf(fields);
        }
    }

    /** A field of a rejection's table */
    sealed interface RejectionField {
        /** A field as a valid case describes it */
        record Described(FieldDescription field) implements RejectionField {}

        /** A {@code uint8[]} of {@code length} copies of one value */
        record FilledUint8Array(byte value, int length) implements RejectionField {}

        /** A {@code struct[]} of the bytes of structs of {@code size} bytes, which may not be whole */
        @SuppressWarnings("ArrayRecordComponent")
        record RawStructs(byte[] bytes, int size, int alignment) implements RejectionField {}

        record Table(Source from, RejectionTable table, OptionalInt alignment) implements RejectionField {}

        record Vector(List<RejectionItem> items) implements RejectionField {
            public Vector {
                items = List.copyOf(items);
            }
        }

        /** A vector of {@code count} copies of one item, which is built once */
        record RepeatedVector(RejectionItem item, int count) implements RejectionField {}
    }

    record RejectionItem(Source from, RejectionTable table) {}

    static BuildStep readStep(JsonObject step) {
        return switch (step.getString("at")) {
            case "constructor" -> new BuildStep.Constructor();
            case "field" -> new BuildStep.Field(step.getInt("field"));
            case "finish" -> new BuildStep.Finish();
            default -> throw new IllegalArgumentException("Not a step: " + step);
        };
    }

    static RejectionTable readTable(JsonObject table) {
        var layout = DescriptionJson.readLayout(table.getJsonObject("layout"));
        var version = layout.versioned()
            ? OptionalLong.of(table.getJsonNumber("version").longValueExact())
            : OptionalLong.empty();
        var count = table.containsKey("count") ? OptionalInt.of(table.getInt("count")) : OptionalInt.empty();
        var fields = table.getJsonArray("fields").stream()
            .map(field -> readField(field.asJsonObject()))
            .toList();

        return new RejectionTable(layout, version, count, fields);
    }

    private static RejectionField readField(JsonObject field) {
        var type = field.getString("type");
        var value = field.get("value");

        return switch (type) {
            case "struct[]" -> new RejectionField.RawStructs(
                bytesOf(field.getJsonArray("bytes")),
                field.getInt("size"),
                field.getInt("alignment")
            );
            case "table" -> new RejectionField.Table(
                sourceOf(field),
                readTable(field.getJsonObject("table")),
                field.containsKey("alignment") ? OptionalInt.of(field.getInt("alignment")) : OptionalInt.empty()
            );
            case "vector" -> field.get("items") instanceof JsonObject fill
                ? new RejectionField.RepeatedVector(readItem(fill.getJsonObject("fill")), fill.getInt("length"))
                : new RejectionField.Vector(
                    field.getJsonArray("items").stream().map(item -> readItem(item.asJsonObject())).toList()
                );
            case "string[]" -> new RejectionField.Described(new StringVectorField(
                field.getJsonArray("value").stream().map(Rejections::stringOf).toList()
            ));
            default -> value instanceof JsonObject fill
                ? filledArray(type, fill)
                : new RejectionField.Described(DescriptionJson.readField(field));
        };
    }

    /**
     * {@return an array of {@code length} copies of {@code fill}}, of which the suite has
     * {@code uint8[]}s, as long as 64 MiB, which are set as the {@code int8[]} of their bytes,
     * which writes the same bytes from a byte rather than a {@code short} for each
     */
    private static RejectionField filledArray(String type, JsonObject fill) {
        if (!type.equals("uint8[]")) {
            throw new IllegalArgumentException("A fill of a " + type + " isn't described");
        }

        var value = DescriptionJson.readValue(ScalarType.UINT8, Objects.requireNonNull(fill.get("fill")));
        return new RejectionField.FilledUint8Array((byte) value, fill.getInt("length"));
    }

    /** {@return a string, or one of {@code length} copies of the one-character string {@code fill}} */
    private static String stringOf(JsonValue value) {
        if (value instanceof JsonObject fill) {
            return fill.getString("fill").repeat(fill.getInt("length"));
        }

        return ((JsonString) value).getString();
    }

    private static RejectionItem readItem(JsonObject item) {
        return new RejectionItem(sourceOf(item), readTable(item.getJsonObject("table")));
    }

    private static Source sourceOf(JsonObject nested) {
        return Source.valueOf(nested.getString("from").toUpperCase(Locale.ROOT));
    }

    private static byte[] bytesOf(JsonArray json) {
        var bytes = new byte[json.size()];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) json.getInt(i);
        }

        return bytes;
    }

    /**
     * Builds the table up to {@code step}: creates its builder, and sets its fields up to and
     * including {@code step}'s, or all of them when it has fewer. When {@code finish} is set, it
     * then sets the fields after the step, and writes the table, as it does when the step is to
     * finish.
     *
     * @return the table's bytes, when they're written
     * @throws BuildException as the builder rejects the table at {@code step}, or after it
     * @throws AssertionError if the builder rejects the table before {@code step}, so that an
     *     earlier step's error can't pass for the step's
     */
    static Optional<byte[]> buildTo(RejectionTable table, BuildStep step, boolean finish) {
        var fields = table.fields();
        var at = switch (step) {
            case BuildStep.Constructor() -> 0;
            case BuildStep.Field(var field) -> Math.min(field, fields.size());
            case BuildStep.Finish() -> fields.size();
        };

        var builder = step instanceof BuildStep.Constructor
            ? createBuilder(table)
            : beforeStep(step, () -> createBuilder(table));
        for (var field : fields.subList(0, at)) {
            beforeStep(step, () -> {
                setField(builder, field);
                return builder;
            });
        }

        if (step instanceof BuildStep.Field && at < fields.size()) {
            setField(builder, fields.get(at));
        }
        if (!finish && !(step instanceof BuildStep.Finish)) {
            return Optional.empty();
        }

        // What follows the step: the fields after a field's, or every field after the constructor
        var next = step instanceof BuildStep.Field ? Math.min(at + 1, fields.size()) : at;
        for (var field : fields.subList(next, fields.size())) {
            setField(builder, field);
        }

        return Optional.of(builder.bytes());
    }

    /** {@return what a part of building that comes before {@code step} returns}, which mustn't fail */
    private static <T> T beforeStep(BuildStep step, Supplier<T> build) {
        try {
            return build.get();
        } catch (BuildException exception) {
            throw new AssertionError("The builder rejected the table before " + step, exception);
        }
    }

    private static TableBuilder createBuilder(RejectionTable table) {
        var layout = table.layout().tableLayout(table.version().orElse(0));
        return new TableBuilder(table.count().orElse(table.fields().size()), layout);
    }

    /** {@return a builder of the table with every field that it describes set}, which may be fewer than its count */
    private static TableBuilder build(RejectionTable table) {
        var builder = createBuilder(table);
        for (var field : table.fields()) {
            setField(builder, field);
        }

        return builder;
    }

    private static void setField(TableBuilder builder, RejectionField field) {
        switch (field) {
            case RejectionField.Described described -> Tables.setField(builder, described.field());
            case RejectionField.FilledUint8Array array -> {
                var bytes = new byte[array.length()];
                Arrays.fill(bytes, array.value());
                builder.setInt8Array(bytes);
            }
            case RejectionField.RawStructs structs -> builder.setStructArray(
                structs.bytes(),
                structs.size(),
                structs.alignment()
            );
            case RejectionField.Table table -> setTable(builder, table);
            case RejectionField.Vector vector -> setVector(builder, vector.items());
            case RejectionField.RepeatedVector vector -> setRepeatedVector(builder, vector);
        }
    }

    private static void setTable(TableBuilder builder, RejectionField.Table field) {
        var nested = build(field.table());
        var alignment = field.alignment();

        switch (field.from()) {
            case BUILDER -> {
                if (alignment.isPresent()) {
                    builder.setTable(nested, alignment.getAsInt());
                } else {
                    builder.setTable(nested);
                }
            }
            case BYTES -> {
                if (alignment.isPresent()) {
                    builder.setTable(nested.bytes(), alignment.getAsInt());
                } else {
                    builder.setTable(nested.bytes());
                }
            }
        }
    }

    /**
     * Sets a vector from its items' builders when they're all builders, and otherwise from every
     * item's bytes, as {@link Tables} does, since {@link TableBuilder} takes one or the other
     */
    private static void setVector(TableBuilder builder, List<RejectionItem> items) {
        var builders = items.stream().map(item -> build(item.table())).toList();

        if (items.stream().allMatch(item -> item.from() == Source.BUILDER)) {
            builder.setVector(builders);
        } else {
            builder.setVector(builders.stream().map(TableBuilder::bytes).toArray(byte[][]::new));
        }
    }

    private static void setRepeatedVector(TableBuilder builder, RejectionField.RepeatedVector vector) {
        var item = build(vector.item().table());

        switch (vector.item().from()) {
            case BUILDER -> builder.setVector(Collections.nCopies(vector.count(), item));
            case BYTES -> {
                var items = new byte[vector.count()][];
                Arrays.fill(items, item.bytes());
                builder.setVector(items);
            }
        }
    }

    /** {@return the error as {@code cases.json} describes a build error}, by its kind and numbers */
    static JsonObject describe(BuildException exception) {
        var json = Json.createObjectBuilder();
        switch (exception.kind()) {
            case VERSION_TOO_LARGE -> json.add("kind", "version-too-large")
                .add("version", exception.version())
                .add("offsetType", String.valueOf(exception.offsetType()));
            case HEADER_TOO_LONG -> json.add("kind", "header-too-long")
                .add("fields", exception.fields())
                .add("offsetType", String.valueOf(exception.offsetType()));
            case TOO_MANY_FIELDS -> json.add("kind", "too-many-fields").add("fields", exception.fields());
            case TOO_LONG -> json.add("kind", "too-long")
                .add("index", exception.index())
                .add("length", exception.length())
                .add("offsetType", String.valueOf(exception.offsetType()));
            case INCOMPLETE -> json.add("kind", "incomplete")
                .add("set", exception.fieldsSet())
                .add("fields", exception.fields());
            case NOT_WHOLE_STRUCTS -> json.add("kind", "not-whole-structs")
                .add("length", exception.length())
                .add("size", exception.structSize());
        }

        return json.build();
    }

    /** {@return the error as {@code cases.json} describes a decode error}, by its kind and numbers */
    static JsonObject describe(DecodeException exception) {
        var kind = exception.kind();
        if (kind == null) {
            throw new AssertionError("A decode error of no kind", exception);
        }

        var json = Json.createObjectBuilder();
        switch (kind) {
            case OUT_OF_RANGE -> json.add("kind", "out-of-range")
                .add("position", exception.position())
                .add("byteLength", exception.byteLength())
                .add("available", exception.available());
            case INVALID_UTF8 -> json.add("kind", "invalid-utf8").add("position", exception.position());
            case ITEM_ENDS_BEFORE_START -> json.add("kind", "item-ends-before-start")
                .add("position", exception.position())
                .add("end", exception.end());
            case UNSUPPORTED_VERSION -> json.add("kind", "unsupported-version")
                .add("version", exception.version())
                .add("supported", exception.supported());
            case VERSION_OUTSIDE_RANGE -> json.add("kind", "version-outside-range")
                .add("version", exception.version())
                .add("first", exception.first())
                .add("last", exception.last());
        }

        return json.build();
    }
}
