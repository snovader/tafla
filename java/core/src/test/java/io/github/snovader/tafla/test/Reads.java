package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import jakarta.json.*;

import java.nio.ByteBuffer;
import java.util.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Performs the conformance suite's reads of bytes that aren't a table's, as {@code cases.json}
 * describes them: a getter, at a position, with a reader of a layout. See
 * {@code conformance/README.md} at the root of the repository.
 */
final class Reads {
    private Reads() {}

    /**
     * {@return the outcome of a read, as {@link ConformanceTest#outcome} describes it}: the value
     * that it returns, or the error of the {@code DecodeException} that it throws
     */
    static JsonObject outcomeOf(Supplier<JsonValue> read) {
        try {
            return ConformanceTest.outcome(read.get(), null);
        } catch (DecodeException exception) {
            return ConformanceTest.outcome(null, Rejections.describe(exception));
        }
    }

    /** Performs the read, and {@return its value, as the suite describes values} */
    static JsonValue perform(JsonObject read) {
        var json = read.getJsonArray("bytes");
        var bytes = new byte[json.size()];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) json.getInt(i);
        }

        var layout = DescriptionJson.readLayout(read.getJsonObject("layout"));
        var reader = new TableReader(bytes, layout.tableLayout());
        var position = read.getInt("position");

        return switch (read.getString("read")) {
            case "field-offset" -> Json.createValue(reader.fieldOffset(position, read.getInt("index")));
            case "struct" -> bytesOf(reader.getStruct(position, read.getInt("size")));
            case "struct[]" -> bytesOf(reader.getStructArray(position, read.getInt("size")));
            case "vector" -> {
                // The count and the ends, which a read of an item checks first
                var count = reader.getVectorLength(position);
                yield read.containsKey("index")
                    ? vectorItem(reader, position, count, read.getInt("index"))
                    : Json.createValue(count);
            }
            case "string[]" -> read.containsKey("index")
                ? stringVectorItem(reader, position, read.getInt("index"))
                : readAsField(bytes, layout, position, read);
            default -> readAsField(bytes, layout, position, read);
        };
    }

    /**
     * {@return the bytes of item {@code index} of the vector}, which finding it from its ends,
     * from the count or not, and finding each item in order up to it must all find, or throw for
     * alike, as reading every item must too when it's the last
     */
    private static JsonValue vectorItem(TableReader reader, int position, int count, int index) {
        Supplier<JsonValue> fromItsEnds = () -> {
            var start = reader.getVectorItemOffset(position, count, index);
            var end = reader.getVectorItemEnd(position, index, start);
            return bytesOf(ByteBuffer.wrap(reader.bytes(), start, end - start));
        };
        var item = outcomeOf(fromItsEnds);

        assertEquals(item, outcomeOf(() -> itemAt(reader, reader.getVectorOffset(position, index), index, position)));
        assertEquals(item, outcomeOf(() -> {
            var start = reader.getVectorItemsStart(position, count);
            for (int i = 0; i < index; i++) {
                start = reader.getVectorItemEnd(position, i, start);
            }

            return itemAt(reader, start, index, position);
        }));
        if (index == count - 1) {
            assertEquals(item, outcomeOf(() -> itemAt(reader, reader.getVectorOffsets(position)[index], index, position)));
            assertEquals(item, outcomeOf(() -> bytesOf(ByteBuffer.wrap(reader.getVectorItemBytes(position)[index]))));
        }

        return fromItsEnds.get();
    }

    /** {@return the bytes of item {@code index} of the vector, which starts at {@code start}} */
    private static JsonValue itemAt(TableReader reader, int start, int index, int position) {
        var end = reader.getVectorItemEnd(position, index, start);
        return bytesOf(ByteBuffer.wrap(reader.bytes(), start, end - start));
    }

    /**
     * {@return string {@code index} of the vector of strings}, which reading it from its ends, from
     * the reader and from a {@link StringVector}, and iterating to it must all read, or throw for
     * alike
     */
    private static JsonValue stringVectorItem(TableReader reader, int position, int index) {
        var count = reader.getVectorLength(position);
        var view = new StringVector(reader, position);
        Supplier<JsonValue> fromItsEnds = () -> Json.createValue(reader.getStringVectorItem(position, count, index));
        var string = outcomeOf(fromItsEnds);

        assertEquals(string, outcomeOf(() -> Json.createValue(view.get(index))));
        var strings = view.iterator();
        for (int i = 0; i < index; i++) {
            // Iterating goes on past a string that throws
            outcomeOf(() -> Json.createValue(strings.next()));
        }
        assertEquals(string, outcomeOf(() -> Json.createValue(strings.next())));

        return fromItsEnds.get();
    }

    /**
     * Reads a value of a field's type, as reading a field of a table reads it, and {@return it as
     * the suite describes it}
     */
    private static JsonValue readAsField(byte[] bytes, LayoutDescription layout, int position, JsonObject read) {
        var type = read.getString("read");

        // A field of the type, whose value a read that throws doesn't need
        var value = read.containsKey("value") ? read.get("value") : defaultValue(type);
        var field = DescriptionJson.readField(Json.createObjectBuilder().add("type", type).add("value", value).build());

        assertEquals(field, DescriptionReader.strict(bytes, layout).readFieldAt(position, field), read.getString("name"));
        return Objects.requireNonNull(value);
    }

    private static JsonValue defaultValue(String type) {
        if (type.endsWith("[]")) {
            return JsonValue.EMPTY_JSON_ARRAY;
        }

        return type.equals("string") ? Json.createValue("") : Json.createValue(0);
    }

    /** {@return the remaining bytes of the view, unsigned, as the suite describes a struct's bytes} */
    private static JsonArray bytesOf(ByteBuffer view) {
        var json = Json.createArrayBuilder();
        while (view.hasRemaining()) {
            json.add(Byte.toUnsignedInt(view.get()));
        }

        return json.build();
    }
}
