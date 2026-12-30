package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;

import jakarta.json.*;

import java.util.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Reads the bytes of a table as descriptions of its fields set them out, and returns those
 * descriptions with the values that were read in place of theirs, so that they equal the
 * descriptions when the bytes hold their values. Every read goes through {@link TableReader}, and
 * throws its {@link DecodeException}.
 *
 * <p>A nested table, from {@link TableBuilder#setTable} or in a vector, is read in place when it
 * has no header and its parent's offset type. One without a header and of another offset type is
 * read in the same bytes, as generated code reads it: a vector item by the reader that
 * {@link TableReader#forVectorItem} bounds by the item's end, and a field by the reader from
 * {@link TableReader#withOffsetType}, which reads to the end of its parent, since its length isn't
 * written. A table with a header is a table of its own, read from a copy of its bytes: a vector
 * item's, or a field's from its position to the end of its parent.</p>
 *
 * <p>The suite's errors count positions from the start of the table that reads them, as a reader
 * of a copy of its bytes does. A reader that shares the bytes counts them from the start of the
 * root's, so {@link #describe} takes the start of the nested table that threw from a decode
 * error's positions.</p>
 *
 * <p>Descriptions don't hold a vector's item count or a table's size, so a strict reader checks
 * them: every vector must hold as many items as its description, and every sized table read from
 * its own bytes, the root or a vector item, must hold their length in its size slot. A lenient
 * reader, for corrupted bytes, reads them without checking, and reads as many of a vector's items
 * as both the bytes and the description hold.</p>
 *
 * <p>The cases of presence describe absent fields, whose offsets a strict reader checks are 0, and
 * tables read by a reader of a later revision, which counts the fields that it finds missing, as
 * {@code conformance/README.md} describes.</p>
 */
final class DescriptionReader {
    private final TableReader reader;
    private final LayoutDescription layout;
    private final boolean strict;
    /**
     * Where the table that this reader reads in its parent's bytes starts, which the suite's errors
     * count positions from, or 0 for a reader of bytes of its own
     */
    private final int start;
    /** The reader of the bytes that this reader shares, which keeps where a failed read's table starts */
    private final DescriptionReader shared;
    /** The start of the innermost table, read in shared bytes, whose read threw a decode error */
    private OptionalInt failedStart = OptionalInt.empty();

    private DescriptionReader(byte[] bytes, LayoutDescription layout, boolean strict) {
        this.reader = new TableReader(bytes, layout.tableLayout());
        this.layout = layout;
        this.strict = strict;
        this.start = 0;
        this.shared = this;
    }

    /** A reader of a table without a header at {@code start} of the parent's bytes, with {@code reader} */
    private DescriptionReader(DescriptionReader parent, TableReader reader, LayoutDescription layout, int start) {
        this.reader = reader;
        this.layout = layout;
        this.strict = parent.strict;
        this.start = start;
        this.shared = parent.shared;
    }

    static DescriptionReader strict(byte[] bytes, LayoutDescription layout) {
        return new DescriptionReader(bytes, layout, true);
    }

    static DescriptionReader lenient(byte[] bytes, LayoutDescription layout) {
        return new DescriptionReader(bytes, layout, false);
    }

    /**
     * Reads the header and every field of the table, which must have the reader's layout, and
     * counts the fields that it's missing when it describes some
     */
    TableDescription readTable(TableDescription table) {
        return readTable(table, 1);
    }

    /**
     * Reads the table as {@link #readTable(TableDescription)} does, from bytes that end with the
     * padding that a vector of {@code alignment} adds after an item
     */
    private TableDescription readTable(TableDescription table, int alignment) {
        var version = readHeader(alignment);
        return new TableDescription(layout, version, readRootFields(table.fields()), countMissing(0, table));
    }

    /** Reads the header's slots, checking a strict reader's size, and returns the version */
    OptionalLong readHeader() {
        return readHeader(1);
    }

    /**
     * Reads the header of a table whose bytes end with the padding to {@code alignment} that
     * follows it in a vector. An item starts at a multiple of the alignment, so its length gives
     * the padding, which its size slot doesn't count.
     */
    private OptionalLong readHeader(int alignment) {
        if (layout.sized()) {
            var size = reader.size();
            if (strict) {
                var padding = Math.floorMod(-size, alignment);
                assertEquals(reader.bytes().length, size + padding, "The size slot doesn't hold the table's length");
            }
        }

        return readVersion();
    }

    FieldDescription readRootField(int index, FieldDescription field) {
        failedStart = OptionalInt.empty();
        return readField(0, reader.rootOffset(index), field);
    }

    /**
     * {@return the error that the last {@link #readRootField} threw as {@code cases.json} describes
     * a decode error}: by its kind and numbers, with positions counted from the start of the table
     * whose read threw, and the bytes available from there
     */
    JsonObject describe(DecodeException exception) {
        var json = Rejections.describe(exception);
        if (failedStart.isEmpty()) {
            return json;
        }

        var from = failedStart.getAsInt();
        var relative = Json.createObjectBuilder(json);
        for (var position : List.of("position", "end")) {
            if (json.containsKey(position)) {
                relative.add(position, json.getJsonNumber(position).longValueExact() - from);
            }
        }
        if (json.containsKey("available")) {
            // A table that starts past the end has no bytes
            relative.add("available", Math.max(json.getInt("available") - from, 0));
        }

        return relative.build();
    }

    /**
     * {@return what {@code read} reads with {@code nested}}, a reader of a table in this reader's
     * bytes, keeping where its table starts when it throws a decode error, unless a table nested
     * in it kept its own start already
     */
    private <T> T within(DescriptionReader nested, Supplier<T> read) {
        try {
            return read.get();
        } catch (DecodeException exception) {
            if (shared.failedStart.isEmpty()) {
                shared.failedStart = OptionalInt.of(nested.start);
            }
            throw exception;
        }
    }

    /**
     * {@return the field at {@code position} of bytes that aren't a table's}, read as a field of
     * its type is, as {@code field} describes it
     */
    FieldDescription readFieldAt(int position, FieldDescription field) {
        return readField(0, position, field);
    }

    private OptionalLong readVersion() {
        return layout.versioned() ? OptionalLong.of(reader.version()) : OptionalLong.empty();
    }

    private List<FieldDescription> readRootFields(List<FieldDescription> fields) {
        var read = new ArrayList<FieldDescription>(fields.size());
        for (int index = 0; index < fields.size(); index++) {
            read.add(readRootField(index, fields.get(index)));
        }

        return read;
    }

    /**
     * Reads the field at {@code position} of the table at {@code tablePosition}, whose offsets count
     * from there, which is 0 for the root
     */
    private FieldDescription readField(int tablePosition, int position, FieldDescription field) {
        return switch (field) {
            case AbsentField absent -> readAbsent(position - tablePosition, absent);
            case ScalarField scalar -> new ScalarField(scalar.type(), scalar.type().read(reader, position));
            case BoolField ignored -> new BoolField(reader.getUint8(position) != 0);
            case ArrayField array -> new ArrayField(array.type(), array.type().readArray(reader, position));
            case BoolArrayField ignored -> new BoolArrayField(reader.getBoolArray(position));
            case StringField ignored -> new StringField(reader.getString(position));
            case StructField struct -> StructBytes.read(reader, position, struct.types());
            case StructArrayField array -> StructBytes.readArray(reader, position, array.fields());
            case TableField table -> new TableField(table.from(), readNested(position, table.table()), table.alignment());
            case VectorField vector -> new VectorField(readVector(position, vector), vector.alignment());
            case StringVectorField ignored -> new StringVectorField(readStringVector(position));
        };
    }

    /**
     * Reads a field described as absent, whose offset from its table's start a strict reader
     * checks is 0, as the format writes it. A lenient reader reads the offset alone.
     */
    private AbsentField readAbsent(int offset, AbsentField field) {
        if (strict) {
            assertEquals(0, offset, "The offset of a field described as absent");
        }

        return field;
    }

    /**
     * Counts the fields after the table's own that it doesn't hold, of those that a reader of a
     * later revision knows there, when the description has them: a field whose offset would end
     * after the table's first value starts, which the first field's offset gives, or whose offset
     * is 0, as the padding before an aligned first value reads. A table that holds one of them
     * counts fewer than the description's.
     *
     * @param position the table's position, 0 for the root, whose offsets follow its header, and
     *     otherwise that of a table read in place, whose offsets count from its start
     */
    private OptionalInt countMissing(int position, TableDescription table) {
        if (table.missing().isEmpty()) {
            return OptionalInt.empty();
        }

        var root = position == 0;
        var headerSize = root ? layout.headerSize() : 0;
        var firstValue = root ? reader.rootOffset(0) : reader.fieldOffset(position, 0) - position;

        var fields = table.fields().size();
        var count = 0;
        for (int index = fields; index < fields + table.missing().getAsInt(); index++) {
            // An offset that would end after the first value starts is never read
            var holdsOffset = headerSize + (index + 1L) * layout.width() <= firstValue;
            if (!holdsOffset || relativeOffset(position, index) == 0) {
                count++;
            }
        }

        return OptionalInt.of(count);
    }

    /** {@return the offset of field {@code index} of the table at {@code position}, from its start} */
    private int relativeOffset(int position, int index) {
        return position == 0 ? reader.rootOffset(index) : reader.fieldOffset(position, index) - position;
    }

    /** Reads a table nested with {@link TableBuilder#setTable} */
    private TableDescription readNested(int position, TableDescription table) {
        if (readsInPlace(table.layout())) {
            return readInPlace(position, table);
        }
        if (table.layout().headerSize() == 0) {
            var nestedReader = new DescriptionReader(
                this,
                reader.withOffsetType(table.layout().offsetType()),
                table.layout(),
                position
            );
            return within(nestedReader, () -> nestedReader.readInPlace(position, table));
        }

        // Its length isn't written, so it's read up to the end of its parent, and its size slot, if
        // any, isn't that length. A position past the end leaves no bytes, which the first read
        // throws for.
        var bytes = reader.bytes();
        var rest = Arrays.copyOfRange(bytes, Math.min(position, bytes.length), bytes.length);
        var nestedReader = new DescriptionReader(rest, table.layout(), strict);

        var version = nestedReader.readVersion();
        var fields = nestedReader.readRootFields(table.fields());

        return new TableDescription(table.layout(), version, fields, nestedReader.countMissing(0, table));
    }

    private List<NestedTable> readVector(int position, VectorField field) {
        var items = field.items();
        var offsets = reader.getVectorOffsets(position);
        var vector = reader.getVectorItemBytes(position);
        if (strict) {
            assertEquals(items.size(), offsets.length, "The vector doesn't hold its items");
        }

        // Finding each item from its ends alone finds the same item as reading every item, whether
        // the count is read again or given
        assertEquals(offsets.length, reader.getVectorLength(position), "The vector's length");
        for (int index = 0; index < offsets.length; index++) {
            assertEquals(offsets[index], reader.getVectorOffset(position, index), "Item " + index + " from its ends");
            assertEquals(
                offsets[index],
                reader.getVectorItemOffset(position, offsets.length, index),
                "Item " + index + " from its ends and the count"
            );
        }

        var read = new ArrayList<NestedTable>(items.size());
        for (int index = 0; index < Math.min(items.size(), offsets.length); index++) {
            var item = items.get(index);
            // An item's end includes the padding before the next item, which the last item has none of
            var alignment = index + 1 < offsets.length ? field.alignment().orElse(1) : 1;
            var table = readItem(position, offsets, index, vector[index], item.table(), alignment);
            read.add(new NestedTable(item.from(), table));
        }

        return read;
    }

    /**
     * Reads item {@code index} of the vector at {@code position}, whose items are at
     * {@code offsets}: in place, within its end when it has no header and another offset type, or
     * else from {@code bytes}, a copy of its own, which end with the padding to {@code alignment}
     * that follows the item
     */
    private TableDescription readItem(
        int position,
        int[] offsets,
        int index,
        byte[] bytes,
        TableDescription table,
        int alignment
    ) {
        var offset = offsets[index];
        if (readsInPlace(table.layout())) {
            return readInPlace(offset, table);
        }
        if (table.layout().headerSize() != 0) {
            return new DescriptionReader(bytes, table.layout(), strict).readTable(table, alignment);
        }

        // The item's start and end are the same whether its ends are read together or one by one
        var end = reader.getVectorItemEnd(position, index, offset);
        var range = reader.getVectorItemRange(position, offsets.length, index);
        assertEquals(offset, (int) range, "Item " + index + "'s start");
        assertEquals(end, (int) (range >>> Integer.SIZE), "Item " + index + "'s end");
        assertEquals(bytes.length, end - offset, "Item " + index + "'s length");

        return readWithin(offset, end, table);
    }

    /**
     * Reads the vector item without a header from {@code offset} to {@code end}, with the reader
     * that {@link TableReader#forVectorItem} returns for its offset type: this one's for its own,
     * and for another, one that reads within the item
     */
    private TableDescription readWithin(int offset, int end, TableDescription table) {
        var itemReader = new DescriptionReader(
            this,
            reader.forVectorItem(table.layout().offsetType(), end),
            table.layout(),
            offset
        );
        return within(itemReader, () -> itemReader.readInPlace(offset, table));
    }

    /**
     * {@return item {@code index}, without a header, of the vector that root field {@code field}
     * holds}, read alone from its two ends, as {@code table} describes it
     */
    TableDescription readRootVectorItem(int field, int index, TableDescription table) {
        failedStart = OptionalInt.empty();
        var position = reader.rootOffset(field);
        var range = reader.getVectorItemRange(position, reader.getVectorLength(position), index);

        return readWithin((int) range, (int) (range >>> Integer.SIZE), table);
    }

    /**
     * Reads every string of a vector of strings, and finds each from its ends alone, with the
     * reader and through a {@link StringVector}, by index and in order, which read the same
     * strings
     */
    private List<String> readStringVector(int position) {
        var strings = reader.getStrings(position);
        var count = reader.getVectorLength(position);
        var view = new StringVector(reader, position);
        assertEquals(strings.length, count, "The vector's length");
        assertEquals(strings.length, view.size(), "The view's size");

        for (int index = 0; index < count; index++) {
            assertEquals(strings[index], reader.getStringVectorItem(position, count, index), "String " + index);
            assertEquals(strings[index], view.get(index), "String " + index + " of the view");
        }
        assertEquals(List.of(strings), List.copyOf(view), "The view's strings in order");

        return List.of(strings);
    }

    private boolean readsInPlace(LayoutDescription nested) {
        return !nested.sized() && !nested.versioned() && nested.offsetType() == layout.offsetType();
    }

    private TableDescription readInPlace(int position, TableDescription table) {
        var fields = table.fields();

        var read = new ArrayList<FieldDescription>(fields.size());
        for (int index = 0; index < fields.size(); index++) {
            read.add(readField(position, reader.fieldOffset(position, index), fields.get(index)));
        }

        return new TableDescription(table.layout(), OptionalLong.empty(), read, countMissing(position, table));
    }
}
