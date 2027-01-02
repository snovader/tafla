package io.github.snovader.tafla;

import org.jspecify.annotations.*;

import java.util.*;
import java.util.function.*;

/**
 * Builds a table: a header with one offset per field, after the table's total length and version
 * when its layout has them, followed by the fields in the order they're set. Arrays, strings and
 * vectors start with their count, and a vector, of tables or of strings, then holds the end of each
 * item. Arrays of scalars and of structs are padded so that their elements are aligned from the
 * start of the table. Fields are read back by index with {@link TableReader#rootOffset}, or
 * {@link TableReader#fieldOffset} for a table nested in another.
 *
 * <p>Setting a field records it and counts its bytes. {@link #bytes()} then allocates the table at
 * its exact size and writes every field in one pass, with a {@link TableWriter} as the generated
 * code does, so array elements must not change in between. Tables nested from their builders are
 * written in the same pass, straight into this one: by recursion up to 32 tables deep, and those
 * nested deeper in a loop, so that tables nested as deep as memory allows are written on any
 * thread's stack. {@link #setTable(int, Consumer)} and
 * {@link #setVector(int, int, ObjIntConsumer)} record a nested table, or each item of a vector,
 * among this table's own fields instead, without a builder of its own.</p>
 *
 * <p>A setter throws a {@link BuildException}, and leaves the builder as it was, when the table
 * already holds all its fields, or when its field would make the table longer than the layout's
 * offset type addresses: 255 bytes, 64 KiB, or for {@code uint32} offsets, as long as a Java array
 * can be.</p>
 */
public final class TableBuilder {
    private static final FieldWrite[] NO_WRITES = {};

    /** Writes a field that a setter recorded, with its index, through the writer's setter */
    @FunctionalInterface
    private interface FieldWrite {
        /**
         * @param depth how many tables deep the field's table is nested in the one that
         *     {@link #bytes()} writes, which a {@link Nesting} writes the tables nested in it by
         *     recursion or in a loop from
         */
        void write(TableWriter writer, int index, int depth);
    }

    /**
     * How many tables deep {@link #bytes()} writes nested tables by recursion, a few calls for each,
     * before it writes those nested deeper in a loop. Recursion writes the shallow tables of most
     * formats faster, and its depth keeps them to a few kilobytes of the stack.
     */
    private static final int RECURSION_DEPTH = 32;

    /** The table's bytes, once written, after which it takes no more fields */
    private byte @Nullable [] written;

    private final TableLayout layout;
    /** The type of offsets, lengths and header slots */
    private final OffsetType offsetType;
    /**
     * The longest table that the layout's offsets and lengths address, which a Java array's length
     * limits to an {@code int}
     */
    private final int maxLength;

    // What the builder counts of the table whose fields it's recording: its own, or one that it
    // records in place, as a field or a vector's item, while that table's fill runs. Every nested
    // builder is one of these objects, which holds these and what every table needs in 64 bytes
    // with compressed references, as it did before tables were recorded in place.

    /** Where the table's fields go in {@link #writes} */
    private int tableStart = 0;
    /** The number of fields that the table holds */
    private int fields;
    private int fieldsSet;
    /** The table's length so far, which is where the next field goes */
    private int offset;
    /**
     * The largest alignment that a field needs from the table's start, which a parent pads this
     * table to when it nests it
     */
    private int alignment = Byte.BYTES;

    /**
     * What writes each field, which captures its value, a scalar without boxing it: this table's
     * own fields first, and then those of the tables recorded in place in it, each table's
     * together. The writer works out each field's padding and offset as it writes it, so they
     * aren't recorded. A switch over recorded kinds instead was faster to record, but C2 compiled
     * a string's encoding slowly within it.
     */
    private FieldWrite[] writes;
    /**
     * The number of {@link #writes} that hold or are kept for fields: this table's own, and then
     * those of the tables recorded in place in it
     */
    private int recorded;

    /** Builds a table of {@link TableLayout#DEFAULT}, such as one to nest in another */
    public TableBuilder(int fields) {
        this(fields, TableLayout.DEFAULT);
    }

    /**
     * @param fields the number of fields that the table will hold
     * @param layout the table's header and offset type, which its readers must use too, with the
     *     version to write to the header when it has one. Readers can check it with
     *     {@link TableReader#version()} before reading any field.
     * @throws BuildException if the header alone is longer than the layout addresses
     * @throws IllegalArgumentException if the number of fields is negative
     */
    public TableBuilder(int fields, TableLayout layout) {
        this.offset = layout.headerLength(fields);
        this.layout = layout;
        this.offsetType = layout.offsetType();
        this.maxLength = (int) layout.maxLength();

        this.fields = fields;
        this.writes = new FieldWrite[fields];
        this.recorded = fields;
    }

    /**
     * Writes the table, once; later calls return the same bytes.
     *
     * @throws BuildException if fewer fields were set than the table holds
     * @throws IllegalStateException if a fill is recording a table in it
     */
    public byte[] bytes() {
        var written = this.written;
        if (written != null) {
            return written;
        }

        if (tableStart != 0) {
            throw new IllegalStateException("The table can't be written while a fill records a table in it");
        }
        if (fieldsSet != fields) {
            throw BuildException.incomplete("Only %d of the table's %d fields were set", fieldsSet, fields);
        }

        return ownBytes(0);
    }

    /** {@return a writer of the table's own bytes}, which a complete builder writes its fields with */
    private TableWriter ownWriter() {
        // The constructor checked the header, as the sizer's writer() does
        return new TableWriter(new byte[offset], offset, fields, layout, List.of());
    }

    /** Keeps the table's bytes, once {@code writer} has written its fields, {@return them} */
    private byte[] finish(TableWriter writer) {
        var written = writer.bytes();

        // Release the writes, whose values may be large arrays
        this.writes = NO_WRITES;
        this.written = written;

        return written;
    }

    public void setInt8(byte value) {
        addField(Byte.BYTES, 0, (writer, index, depth) -> writer.setInt8(index, value));
    }

    public void setUint8(short value) {
        addField(Byte.BYTES, 0, (writer, index, depth) -> writer.setUint8(index, value));
    }

    public void setInt16(short value) {
        addField(Short.BYTES, 0, (writer, index, depth) -> writer.setInt16(index, value));
    }

    public void setUint16(int value) {
        addField(Short.BYTES, 0, (writer, index, depth) -> writer.setUint16(index, value));
    }

    public void setInt32(int value) {
        addField(Integer.BYTES, 0, (writer, index, depth) -> writer.setInt32(index, value));
    }

    public void setUint32(long value) {
        addField(Integer.BYTES, 0, (writer, index, depth) -> writer.setUint32(index, value));
    }

    public void setInt64(long value) {
        addField(Long.BYTES, 0, (writer, index, depth) -> writer.setInt64(index, value));
    }

    /** Sets a {@code uint64} from a {@code long} with its bits */
    public void setUint64(long value) {
        addField(Long.BYTES, 0, (writer, index, depth) -> writer.setUint64(index, value));
    }

    /**
     * Sets a {@code float16}, {@code value} rounded to the nearest one as
     * {@link TableWriter#float16Bits} rounds it
     */
    public void setFloat16(float value) {
        addField(Short.BYTES, 0, (writer, index, depth) -> writer.setFloat16(index, value));
    }

    public void setFloat32(float value) {
        addField(Float.BYTES, 0, (writer, index, depth) -> writer.setFloat32(index, value));
    }

    public void setFloat64(double value) {
        addField(Double.BYTES, 0, (writer, index, depth) -> writer.setFloat64(index, value));
    }

    public void setInt8Array(byte[] values) {
        addArray(values.length, Byte.BYTES, (writer, index, depth) -> writer.setInt8Array(index, values));
    }

    public void setUint8Array(short[] values) {
        addArray(values.length, Byte.BYTES, (writer, index, depth) -> writer.setUint8Array(index, values));
    }

    public void setInt16Array(short[] values) {
        addArray(values.length, Short.BYTES, (writer, index, depth) -> writer.setInt16Array(index, values));
    }

    public void setUint16Array(int[] values) {
        addArray(values.length, Short.BYTES, (writer, index, depth) -> writer.setUint16Array(index, values));
    }

    public void setInt32Array(int[] values) {
        addArray(values.length, Integer.BYTES, (writer, index, depth) -> writer.setInt32Array(index, values));
    }

    public void setUint32Array(long[] values) {
        addArray(values.length, Integer.BYTES, (writer, index, depth) -> writer.setUint32Array(index, values));
    }

    public void setInt64Array(long[] values) {
        addArray(values.length, Long.BYTES, (writer, index, depth) -> writer.setInt64Array(index, values));
    }

    /** Sets {@code uint64}s from {@code long}s with their bits */
    public void setUint64Array(long[] values) {
        addArray(values.length, Long.BYTES, (writer, index, depth) -> writer.setUint64Array(index, values));
    }

    /**
     * Sets an array of {@code float16}s, each value rounded to the nearest one as
     * {@link TableWriter#float16Bits} rounds it
     */
    public void setFloat16Array(float[] values) {
        addArray(values.length, Short.BYTES, (writer, index, depth) -> writer.setFloat16Array(index, values));
    }

    public void setFloat32Array(float[] values) {
        addArray(values.length, Float.BYTES, (writer, index, depth) -> writer.setFloat32Array(index, values));
    }

    public void setFloat64Array(double[] values) {
        addArray(values.length, Double.BYTES, (writer, index, depth) -> writer.setFloat64Array(index, values));
    }

    /**
     * Sets an array of bools, which is written as a {@code uint8} array, 1 for each true value and 0
     * for each false one. {@link TableReader#getBoolArray} reads it back.
     */
    public void setBoolArray(boolean[] values) {
        addArray(values.length, Byte.BYTES, (writer, index, depth) -> writer.setBoolArray(index, values));
    }

    /** Writes {@code string} as UTF-8, with lone surrogates replaced by U+FFFD */
    public void setString(String string) {
        // An empty string is its count of 0 alone, which needs no counting, nor a write that
        // captures the string. As the sizer adds other strings: a short one is counted, and the
        // writer encodes it in place, and a long one is encoded once, faster than counting it,
        // and the writer copies it.
        if (string.isEmpty()) {
            addField(offsetType.size(), 0, (writer, index, depth) -> writer.setEmptyString(index));
        } else if (string.length() < Utf8.SHORT_LENGTH) {
            var byteLength = offsetType.size() + Utf8.length(string);
            addField(byteLength, 0, (writer, index, depth) -> writer.setString(index, string));
        } else {
            var utf8 = Utf8.encode(string);
            var byteLength = offsetType.size() + (long) utf8.length;
            addField(byteLength, 0, (writer, index, depth) -> writer.setEncodedString(index, utf8));
        }
    }

    /**
     * Writes a vector of strings, each as UTF-8 with lone surrogates replaced by U+FFFD, after the
     * end of each, which lets readers find any string without reading the others. It takes no
     * more bytes for each string than its end, where a vector of tables of one string takes each
     * table's offset and the string's count too. {@link TableReader#getStrings} and
     * {@link StringVector} read it back.
     *
     * <p>The list is copied, so later changes to it don't change the table.</p>
     */
    public void setStringVector(List<String> strings) {
        var items = strings.toArray(new String[0]);

        // As setString() records a string: a short one is counted, and the writer encodes it in
        // place, and a long one is encoded once here, in order, and the writer copies it
        List<byte[]> longStrings = List.of();
        var byteLength = (items.length + 1L) * offsetType.size();
        for (var string : items) {
            if (string.length() < Utf8.SHORT_LENGTH) {
                byteLength += Utf8.length(string);
                continue;
            }

            if (longStrings.isEmpty()) {
                longStrings = new ArrayList<>();
            }
            var utf8 = Utf8.encode(string);
            longStrings.add(utf8);
            byteLength += utf8.length;
        }

        var encoded = longStrings;
        addField(byteLength, 0, (writer, index, depth) -> writer.setStringVector(index, items, encoded));
    }

    /**
     * Sets the next field as absent: an offset of 0 and no value. A reader finds it by comparing
     * the field's offset, from {@link TableReader#rootOffset}, with 0, or one from
     * {@link TableReader#fieldOffset} with the nested table's position, before it reads the field,
     * so only a format whose readers make that check for the field can leave it out.
     */
    public void setAbsent() {
        addField(0, 0, (writer, index, depth) -> writer.setAbsent(index));
    }

    /**
     * Sets a struct field from its bytes: its scalars, little-endian, one after another, which are
     * written as they are, without padding. {@link TableReader#getStruct} reads them back.
     */
    public void setStruct(byte[] bytes) {
        addField(bytes.length, 0, (writer, index, depth) -> writer.setStruct(index, bytes));
    }

    /**
     * Sets an array of structs of {@code size} bytes each, from their bytes one after another,
     * after their count. It's padded so that the structs start at a multiple of {@code alignment}
     * from the start of the table, which is the size of the structs' largest scalar.
     * {@link TableReader#getStructArray} reads them back.
     *
     * @param alignment what the structs' start is padded to a multiple of: 1, 2, 4 or 8
     * @throws BuildException if {@code size} is 0, or {@code bytes} aren't a whole number of structs
     * @throws IllegalArgumentException if {@code size} is negative, or the alignment isn't 1, 2, 4 or
     *     8
     */
    public void setStructArray(byte[] bytes, int size, int alignment) {
        TableWriter.structCount(bytes.length, size);

        FieldWrite write = (writer, index, depth) -> writer.setStructArray(index, bytes, size, alignment);
        addElements(bytes.length, alignment, write);
    }

    /**
     * Embeds a table from its builder, padded to the largest alignment of its arrays, arrays of
     * structs and nested tables, or not at all if it has none of them.
     *
     * @throws BuildException if the builder has fields left to set
     * @throws IllegalArgumentException if a fill is recording a table in it
     * @see #setTable(TableBuilder, int)
     */
    public void setTable(TableBuilder table) {
        setTable(table, table.alignment);
    }

    /**
     * Embeds a table from its builder, without a length prefix. Readers find its fields with
     * {@link TableReader#fieldOffset} from the field's offset, so its layout must have no header.
     * Its offset type may differ from this table's: a reader of it then comes from
     * {@link TableReader#withOffsetType}.
     *
     * <p>The builder must have all its fields set. {@link #bytes()} writes it straight into this
     * table, without bytes of its own, so its arrays must not change until then either. It can
     * still be written itself or nested elsewhere too, since a complete builder doesn't change.
     * One that was written already, or whose layout has a header, is written to its own bytes,
     * which are copied.</p>
     *
     * @param alignment what the table's start is padded to a multiple of: 1, 2, 4 or 8
     * @throws BuildException if the builder has fields left to set
     * @throws IllegalArgumentException if a fill is recording a table in it
     */
    public void setTable(TableBuilder table, int alignment) {
        addField(lengthOf(table), TableLayout.padding(offset, alignment), new NestedBuilder(table, alignment));
        alignTo(alignment);
    }

    /**
     * Embeds a table from its bytes, padded to start at a multiple of 4, which suits tables of 8-,
     * 16- and 32-bit elements.
     *
     * @see #setTable(byte[], int)
     */
    public void setTable(byte[] table) {
        setTable(table, Integer.BYTES);
    }

    /**
     * Embeds a table from its bytes, without a length prefix. Readers find its fields with
     * {@link TableReader#fieldOffset} from the field's offset, so its layout must have no header,
     * as for {@link #setTable(TableBuilder, int)}.
     *
     * <p>The nested table's arrays are aligned from its own start, so it's padded to start at a
     * multiple of {@code alignment}, which keeps them aligned in this table too. Pass 8 for a table
     * with 64-bit arrays.</p>
     *
     * @param alignment what the table's start is padded to a multiple of: 1, 2, 4 or 8
     */
    public void setTable(byte[] table, int alignment) {
        var padding = TableLayout.padding(offset, alignment);
        addField(table.length, padding, (writer, index, depth) -> {
            writer.setTable(index, alignment);
            writer.copyTable(table);
        });
        alignTo(alignment);
    }

    /**
     * Writes a vector of tables from their builders, after the end of each, which lets readers find
     * any item without reading the others. Builders must have all their fields set, and are written
     * straight into this table as {@link #setTable(TableBuilder)} writes them, except for those
     * that were written already, or whose layout has a header, which are written to their own
     * bytes and copied. Items aren't padded, unless {@link #setVector(List, int)} is given their
     * alignment. An item whose offset type differs from this table's is read by a reader from
     * {@link TableReader#forVectorItem}.
     *
     * @throws BuildException if a builder has fields left to set
     * @throws IllegalArgumentException if a fill is recording a table in it
     */
    public void setVector(List<TableBuilder> tables) {
        // A copy, so that the items can't change before the table is written
        var items = tables.toArray(new TableBuilder[0]);

        var byteLength = offsetType.size() + (long) items.length * offsetType.size();
        for (var item : items) {
            byteLength += lengthOf(item);
        }

        addField(byteLength, 0, new NestedBuilders(items));
    }

    /**
     * Writes a vector of tables from their builders as {@link #setVector(List)} does, with each
     * item padded to start at a multiple of {@code alignment} from this table's start, so that a
     * reader finds the arrays of every item aligned in the table's bytes, as they are in the
     * item's own. Pass the largest alignment of the arrays of the items and of the tables nested
     * in them: 8 for items with 64-bit arrays.
     *
     * <p>The padding before the first item precedes the vector's count, and the padding before
     * each later item follows the item before it, whose end includes it. It counts towards this
     * table's length and not the items', so an item as long as its own offset type addresses
     * still fits. No padding follows the last item, and a vector without items has none. An
     * alignment of 1 writes the bytes that {@code setVector(tables)} writes. This table is then
     * padded to {@code alignment} itself by {@link #setTable(TableBuilder)}.</p>
     *
     * @param alignment what each item's start is padded to a multiple of: 1, 2, 4 or 8
     * @throws BuildException if a builder has fields left to set
     * @throws IllegalArgumentException if a fill is recording a table in a builder, or the
     *     alignment isn't 1, 2, 4 or 8
     */
    public void setVector(List<TableBuilder> tables, int alignment) {
        // A copy, so that the items can't change before the table is written
        var items = tables.toArray(new TableBuilder[0]);

        var byteLength = alignedSlots(items.length, alignment);
        for (var item : items) {
            byteLength += TableLayout.padding(offset + byteLength, alignment) + (long) lengthOf(item);
        }

        addField(byteLength, 0, new AlignedBuilders(items, alignment));
        alignTo(alignment);
    }

    /** Writes a vector of tables from their bytes, after the end of each */
    public void setVector(byte[][] tables) {
        var items = tables.clone();

        var byteLength = offsetType.size() + (long) items.length * offsetType.size();
        for (var item : items) {
            byteLength += item.length;
        }

        addField(byteLength, 0, (writer, index, depth) -> writeVector(writer, index, items));
    }

    /**
     * Writes a vector of tables from their bytes, with each item padded to start at a multiple of
     * {@code alignment} from this table's start, as {@link #setVector(List, int)} pads them. The
     * bytes are each item's own, without padding.
     *
     * @param alignment what each item's start is padded to a multiple of: 1, 2, 4 or 8
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8
     */
    public void setVector(byte[][] tables, int alignment) {
        var items = tables.clone();

        var byteLength = alignedSlots(items.length, alignment);
        for (var item : items) {
            byteLength += TableLayout.padding(offset + byteLength, alignment) + (long) item.length;
        }

        addField(byteLength, 0, (writer, index, depth) -> writeVectorAligned(writer, index, items, alignment));
        alignTo(alignment);
    }

    /**
     * {@return the byte length of the count and ends of a vector of {@code count} items that are
     * padded to {@code alignment}}, which the padding before each item is then added to: the
     * first item's lies before the count when written, and is as long after the ends
     *
     * @throws IllegalArgumentException if the vector is empty and the alignment isn't 1, 2, 4 or 8
     */
    private long alignedSlots(int count, int alignment) {
        // The first item's padding checks the alignment unless the vector is empty.
        if (count == 0) {
            TableLayout.checkAlignment(alignment);
        }

        return (count + 1L) * offsetType.size();
    }

    /**
     * Records a table of {@code fields} fields nested in this one, as a nested builder would be, but
     * without a builder of its own: {@code fill} sets its fields, in order, on the {@link Item} that
     * it's given, which records each straight among this table's fields. The nested table has this
     * table's offset type and no header, and is padded to start at a multiple of its largest
     * alignment, as {@link #setTable(TableBuilder)} pads a builder, so it's written as a nested
     * builder of that layout is.
     *
     * <p>While {@code fill} runs, this builder records the nested table's fields rather than its
     * own, so it's used only through the item. What {@code fill} throws is passed on, and whatever
     * is thrown, the builder is left as it was.</p>
     *
     * @throws IllegalArgumentException if the number of fields is negative or their offsets don't fit
     *     in the offset type, if {@code fill} leaves fields unset, or as the setters do
     * @throws IllegalStateException as the setters do
     */
    public void setTable(int fields, Consumer<Item> fill) {
        nextField();
        var header = headerOf(fields);

        var parent = counters();
        var start = keep(fields);
        try {
            startInPlace(start, fields, header);
            fill.accept(new Item());
            checkComplete();

            // Padded from this table's length, as a nested builder is
            var length = offset;
            var tableAlignment = alignment;
            restore(parent);
            var padding = TableLayout.padding(offset, tableAlignment);
            addField(length, padding, new TableInPlace(start, fields, tableAlignment));
            alignTo(tableAlignment);
        } catch (Throwable failure) {
            restore(parent);
            release(start);
            throw failure;
        }
    }

    /**
     * Records a vector of {@code count} tables of {@code fields} fields each, as
     * {@link #setTable(int, Consumer)} records one: {@code fill} sets the fields of each item, in
     * order, on the {@link Item} that it's given with the item's index. Items aren't padded, as
     * {@link #setVector(List)} doesn't pad them.
     *
     * {@snippet :
     * // Items of a float32 and a nested table of two float32s
     * builder.setVector(points.size(), 2, (item, index) -> {
     *     var point = points.get(index);
     *     item.setFloat32(point.value());
     *     item.setTable(2, position -> {
     *         position.setFloat32(point.x());
     *         position.setFloat32(point.y());
     *     });
     * });
     * }
     *
     * <p>The vector's count, its items' ends and their offsets, which every item takes whatever its
     * fields, are checked before any item is recorded. A vector that they alone make too long fails
     * without calling {@code fill}, as a vector of as many tables of their offsets' bytes would.
     * What {@code fill} throws is passed on, and whatever is thrown, the builder is left as it
     * was.</p>
     *
     * @throws IllegalArgumentException if the count or the number of fields is negative, if an
     *     item's offsets don't fit in the offset type, if the vector would make the table too long
     *     for it, if {@code fill} leaves an item's fields unset, or as the setters do
     * @throws IllegalStateException as the setters do
     */
    public void setVector(int count, int fields, ObjIntConsumer<Item> fill) {
        var field = nextField();
        var header = headerOf(fields);

        // Checked first, which also bounds the writes that the items' fields are kept in
        var slots = (TableSizer.checkCount(count) + 1L) * offsetType.size();
        var fewest = offset + slots + (long) count * header;
        if (fewest > maxLength) {
            throw tooLong(field, fewest);
        }

        // The items' writes, one item's after another's, before those of the tables recorded in
        // place in them
        var parent = counters();
        var start = keep(count * fields);
        try {
            var item = new Item();
            long itemBytes = 0;
            for (int i = 0; i < count; i++) {
                startInPlace(start + i * fields, fields, header);
                fill.accept(item, i);
                checkComplete();

                itemBytes += offset;
                restore(parent);
            }

            addField(slots + itemBytes, 0, new ItemsInPlace(start, count, fields));
        } catch (Throwable failure) {
            restore(parent);
            release(start);
            throw failure;
        }
    }

    /** Pads the array so that its elements, after the count, are aligned to their size */
    private void addArray(int length, int elementSize, FieldWrite write) {
        addElements((long) length * elementSize, elementSize, write);
    }

    /**
     * Records a count and then {@code byteLength} bytes of elements, padded so that the elements
     * start at a multiple of {@code alignment}
     *
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8
     */
    private void addElements(long byteLength, int alignment, FieldWrite write) {
        var padding = TableLayout.padding(offset + offsetType.size(), alignment);
        addField(offsetType.size() + byteLength, padding, write);
        alignTo(alignment);
    }

    private void alignTo(int alignment) {
        this.alignment = Math.max(this.alignment, alignment);
    }

    /**
     * The byte length of a table to nest, which a builder knows once all its fields are set
     *
     * @throws BuildException if the builder has fields left to set
     * @throws IllegalArgumentException if a fill is recording a table in it, whose fields it counts rather than its own
     */
    private static int lengthOf(TableBuilder table) {
        // One check, and the error from a call, keep it within the 35 bytes of bytecode that C2
        // inlines into a setter called as rarely as once for each nested table
        if (table.tableStart != 0 || table.fieldsSet != table.fields) {
            throw notNestable(table);
        }

        return table.offset;
    }

    /** {@return the error of nesting a table that {@link #lengthOf} rejects} */
    private static IllegalArgumentException notNestable(TableBuilder table) {
        if (table.tableStart != 0) {
            return new IllegalArgumentException("The table can't be nested while a fill records a table in it");
        }

        return incomplete(table.fieldsSet, table.fields);
    }

    private static BuildException incomplete(int fieldsSet, int fields) {
        return BuildException.incomplete("Only %d of the nested table's %d fields were set", fieldsSet, fields);
    }

    /** What the builder counts of the table whose fields it's recording */
    private record Counters(int tableStart, int fields, int fieldsSet, int offset, int alignment) {}

    private Counters counters() {
        return new Counters(tableStart, fields, fieldsSet, offset, alignment);
    }

    private void restore(Counters counters) {
        tableStart = counters.tableStart();
        fields = counters.fields();
        fieldsSet = counters.fieldsSet();
        offset = counters.offset();
        alignment = counters.alignment();
    }

    /**
     * Starts counting the fields of a table recorded in place rather than those of the table that
     * holds it: {@code fields} fields, whose writes go from {@code start}, after offsets of
     * {@code header} bytes
     */
    private void startInPlace(int start, int fields, int header) {
        tableStart = start;
        this.fields = fields;
        fieldsSet = 0;
        offset = header;
        alignment = Byte.BYTES;
    }

    /**
     * {@return the byte length of the offsets of a table of {@code fields} fields recorded in
     * place}, which has this table's offset type and no header, as a nested builder's layout
     * checks them
     *
     * @throws IllegalArgumentException if the number of fields is negative, or their offsets don't
     *     fit in the offset type
     */
    private int headerOf(int fields) {
        return TableLayout.headerless(offsetType).headerLength(fields);
    }

    /** @throws BuildException if the table recorded in place has fields left to set */
    private void checkComplete() {
        if (fieldsSet != fields) {
            throw incomplete(fieldsSet, fields);
        }
    }

    /**
     * Keeps {@code slots} writes for the fields of tables recorded in place, {@return where they
     * start}. The writes grow to twice the room they need, so that tables recorded one after
     * another take amortized constant time, and the tables nested in a vector's items usually fit
     * in the room that the vector's items made.
     */
    private int keep(int slots) {
        var start = recorded;
        var end = start + (long) slots;
        if (end > writes.length) {
            if (end > TableLayout.MAX_ARRAY_LENGTH) {
                throw new OutOfMemoryError("Too many fields to record: " + end);
            }

            writes = Arrays.copyOf(writes, (int) Math.min(2 * end, TableLayout.MAX_ARRAY_LENGTH));
        }

        recorded = (int) end;
        return start;
    }

    /**
     * Releases the writes kept from {@code start}, by a fill that failed, so that the values they
     * capture can be collected
     */
    private void release(int start) {
        Arrays.fill(writes, start, recorded, null);
        recorded = start;
    }

    /**
     * Records a field of {@code byteLength} bytes after {@code padding} bytes. Checking the
     * table's length here, rather than in {@link #bytes()}, reports a field too long for the layout
     * from its own setter and leaves the builder as it was. Every offset and length is shorter
     * than the table, so the table's length is the one value to check.
     *
     * @throws IllegalStateException if the table is already written
     * @throws BuildException if the table holds all its fields, or the field would make it longer
     *     than the layout addresses
     */
    private void addField(long byteLength, int padding, FieldWrite write) {
        var index = nextField();

        var length = offset + padding + byteLength;
        if (length > maxLength) {
            throw tooLong(index, length);
        }

        writes[tableStart + index] = write;
        fieldsSet = index + 1;

        offset = (int) length;
    }

    /**
     * {@return the index of the next field of the table being recorded}
     *
     * @throws IllegalStateException if the table is already written
     * @throws BuildException if the table holds all its fields
     */
    private int nextField() {
        if (written != null) {
            throw new IllegalStateException("The table was already written");
        }

        var index = fieldsSet;
        if (index == fields) {
            throw BuildException.tooManyFields(fields);
        }

        return index;
    }

    private BuildException tooLong(int index, long length) {
        return BuildException.tooLong(index, length, offsetType, maxLength);
    }

    /**
     * Writes the {@code fields} fields of a table, whose writes start at {@code start}, with
     * {@code writer}, which has just written the table's offsets' room. The table is nested
     * {@code depth} tables deep in the one that {@link #bytes()} writes.
     */
    private void writeFields(TableWriter writer, int start, int fields, int depth) {
        var writes = this.writes;
        for (int i = 0; i < fields; i++) {
            writes[start + i].write(writer, i, depth);
        }
    }

    /**
     * Writes a nested builder, {@code depth} tables deep, as {@link Level#enterBuilder} does in
     * the loop: straight into the writer, in its own offset type, unless it was written already,
     * which is copied, or its layout has a header, which is written to its own bytes and copied
     */
    private void writeTable(TableWriter writer, TableBuilder table, int depth) {
        if (table.written == null && table.offsetType == offsetType && table.layout.headerSize() == 0) {
            var parent = writer.startTable(table.fields);
            table.writeFields(writer, 0, table.fields, depth);
            writer.endTable(parent);
        } else if (table.written == null && table.layout.headerSize() == 0) {
            var parent = writer.startTable(table.fields, table.offsetType);
            table.writeFields(writer, 0, table.fields, depth);
            writer.endTableWithOffsetType(parent);
        } else {
            writer.copyTable(table.ownBytes(depth));
        }
    }

    /**
     * {@return the table's own bytes}, written as {@link #bytes()} writes them, but from tables
     * nested {@code depth} deep, unless they were written already
     */
    private byte[] ownBytes(int depth) {
        var written = this.written;
        if (written != null) {
            return written;
        }

        var writer = ownWriter();
        writeFields(writer, 0, fields, depth);
        return finish(writer);
    }

    /** Writes a table recorded in place, {@code depth} tables deep, as a nested builder is written */
    private void writeInPlace(TableWriter writer, int start, int fields, int depth) {
        var parent = writer.startTable(fields);
        writeFields(writer, start, fields, depth);
        writer.endTable(parent);
    }

    private static void writeVector(TableWriter writer, int index, byte[][] items) {
        var vector = writer.setVector(index, items.length);
        for (int i = 0; i < items.length; i++) {
            writer.copyTable(items[i]);
            writer.setItemEnd(vector, i);
        }
    }

    private static void writeVectorAligned(TableWriter writer, int index, byte[][] items, int alignment) {
        var vector = writer.setVectorAligned(index, items.length, alignment);
        for (int i = 0; i < items.length; i++) {
            writer.copyTable(items[i]);
            writer.setItemEndAligned(vector, i, items.length, alignment);
        }
    }

    /**
     * Writes a nested builder as field {@code index}, for {@link NestedBuilder#write}, which only
     * calls this, as a lambda's method only calls its body. C2 then keeps this out of the loop
     * that writes the fields of the table that the builder is nested in, where it's one field of
     * many: with this as the body of the class's own method, which C2 inlined there, a table of
     * 2,000 strings nested from a builder took 5 to 7% longer to write.
     */
    private void writeNestedBuilder(NestedBuilder nested, TableWriter writer, int index, int depth) {
        if (depth >= RECURSION_DEPTH) {
            nested.writeInLoop(this, writer, index);
            return;
        }

        writer.setTable(index, nested.alignment);
        writeTable(writer, nested.table, depth + 1);
    }

    /**
     * A field that nests tables, from builders or recorded in place: a builder, a vector of
     * builders, or a table or a vector of tables recorded in place. Up to {@link #RECURSION_DEPTH}
     * tables deep, writing it writes the tables nested in it by recursion. Deeper, it writes every
     * table nested in it in a loop, with a {@link Level} for each table or vector that it's within,
     * as C++'s builder does, so that a chain of tables nested as deep as memory allows is written
     * with a few frames of the stack.
     */
    private abstract static class Nesting implements FieldWrite {
        /**
         * Writes the field, and the tables nested in it, in a loop, once its table is nested
         * {@link #RECURSION_DEPTH} deep. Each nesting otherwise writes them by recursion itself,
         * in as few calls as it can, which keeps the writes of shallow tables as fast as they can be.
         * Each nesting holds the builder that records it, which it passes as {@code builder}, as a
         * lambda would: this class doesn't hold it too, which would take 8 more bytes for each.
         */
        final void writeInLoop(TableBuilder builder, TableWriter writer, int index) {
            var level = enter(new Level(builder, writer), index);
            if (level != null) {
                writeNested(level);
            }
        }

        /**
         * Writes the field's start as field {@code index} of the table of {@code level}, {@return
         * the level of the tables or vector that it nests}, or null if it nests nothing to write
         * field by field
         */
        abstract @Nullable Level enter(Level level, int index);
    }

    /** A builder nested as a field, which {@link #setTable(TableBuilder, int)} recorded */
    private final class NestedBuilder extends Nesting {
        private final TableBuilder table;
        private final int alignment;

        NestedBuilder(TableBuilder table, int alignment) {
            this.table = table;
            this.alignment = alignment;
        }

        @Override
        public void write(TableWriter writer, int index, int depth) {
            writeNestedBuilder(this, writer, index, depth);
        }

        @Override
        @Nullable Level enter(Level level, int index) {
            level.writer.setTable(index, alignment);
            return level.enterBuilder(table);
        }
    }

    /** A vector of builders, which {@link #setVector(List)} recorded */
    private final class NestedBuilders extends Nesting {
        private final TableBuilder[] items;

        NestedBuilders(TableBuilder[] items) {
            this.items = items;
        }

        @Override
        public void write(TableWriter writer, int index, int depth) {
            if (depth >= RECURSION_DEPTH) {
                writeInLoop(TableBuilder.this, writer, index);
                return;
            }

            var vector = writer.setVector(index, items.length);
            for (int i = 0; i < items.length; i++) {
                writeTable(writer, items[i], depth + 1);
                writer.setItemEnd(vector, i);
            }
        }

        @Override
        Level enter(Level level, int index) {
            var vector = level.writer.setVector(index, items.length);
            return level.enterBuilders(items, vector);
        }
    }

    /**
     * A vector of builders whose items are padded to an alignment, which
     * {@link #setVector(List, int)} recorded
     */
    private final class AlignedBuilders extends Nesting {
        private final TableBuilder[] items;
        private final int alignment;

        AlignedBuilders(TableBuilder[] items, int alignment) {
            this.items = items;
            this.alignment = alignment;
        }

        @Override
        public void write(TableWriter writer, int index, int depth) {
            if (depth >= RECURSION_DEPTH) {
                writeInLoop(TableBuilder.this, writer, index);
                return;
            }

            var vector = writer.setVectorAligned(index, items.length, alignment);
            for (int i = 0; i < items.length; i++) {
                writeTable(writer, items[i], depth + 1);
                writer.setItemEndAligned(vector, i, items.length, alignment);
            }
        }

        @Override
        Level enter(Level level, int index) {
            var vector = level.writer.setVectorAligned(index, items.length, alignment);
            return level.enterAlignedBuilders(items, vector, alignment);
        }
    }

    /** A table recorded in place, which {@link #setTable(int, Consumer)} recorded */
    private final class TableInPlace extends Nesting {
        /** Where the table's writes start, among those of the builder that records it */
        private final int start;
        private final int fields;
        private final int alignment;

        TableInPlace(int start, int fields, int alignment) {
            this.start = start;
            this.fields = fields;
            this.alignment = alignment;
        }

        @Override
        public void write(TableWriter writer, int index, int depth) {
            if (depth >= RECURSION_DEPTH) {
                writeInLoop(TableBuilder.this, writer, index);
                return;
            }

            writer.setTable(index, alignment);
            writeInPlace(writer, start, fields, depth + 1);
        }

        @Override
        Level enter(Level level, int index) {
            var writer = level.writer;
            writer.setTable(index, alignment);
            return level.enterTable(level.builder, start, fields);
        }
    }

    /**
     * A vector of tables recorded in place, whose items' writes follow one another, which
     * {@link #setVector(int, int, ObjIntConsumer)} recorded
     */
    private final class ItemsInPlace extends Nesting {
        /** Where the first item's writes start, among those of the builder that records them */
        private final int start;
        private final int count;
        private final int fields;

        ItemsInPlace(int start, int count, int fields) {
            this.start = start;
            this.count = count;
            this.fields = fields;
        }

        @Override
        public void write(TableWriter writer, int index, int depth) {
            if (depth >= RECURSION_DEPTH) {
                writeInLoop(TableBuilder.this, writer, index);
                return;
            }

            var vector = writer.setVector(index, count);
            for (int i = 0; i < count; i++) {
                writeInPlace(writer, start + i * fields, fields, depth + 1);
                writer.setItemEnd(vector, i);
            }
        }

        @Override
        Level enter(Level level, int index) {
            var vector = level.writer.setVector(index, count);
            return level.enterItems(start, count, fields, vector);
        }
    }

    /**
     * Writes the tables and vectors from {@code first}, and those nested in them, until the level
     * that holds {@code first} is reached again
     */
    private static void writeNested(Level first) {
        var level = first;
        for (;;) {
            var inner = level.kind == Level.TABLE ? level.writeFields() : level.writeItem();
            if (inner != null) {
                level = inner;
                continue;
            }

            // The level is written, and the walk goes on in the level that holds it, after the end
            // of the item that it may be
            var outer = level.end();
            if (level == first) {
                return;
            }
            if (outer.kind != Level.TABLE) {
                outer.endItem(outer.next - 1);
            }
            level = outer;
        }
    }

    /**
     * A table, or a vector of tables, whose fields or items {@link #writeNested} is writing, or the
     * table that holds the field it starts from. Each level keeps the one within it once it's made,
     * so that a walk makes a level for each depth rather than for each table.
     */
    private static final class Level {
        private static final TableBuilder[] NO_ITEMS = {};

        /** A table, whose fields are written */
        static final int TABLE = 0;
        /** A vector of builders, whose items are written */
        static final int BUILDERS = 1;
        /** A vector of tables recorded in place, whose items are written */
        static final int ITEMS = 2;
        /** A vector of builders, whose items are written, each padded to {@link #itemAlignment} */
        static final int ALIGNED_BUILDERS = 3;

        /** No parent of another offset type, which a writer's {@code startTable()} never returns */
        private static final long SAME_OFFSET_TYPE = -1;

        private final @Nullable Level outer;
        private @Nullable Level inner;

        private int kind = TABLE;
        /**
         * The builder whose writes hold the table's fields or the items' fields, or that holds the
         * vector of builders, and whose offset type the writer writes
         */
        private TableBuilder builder;
        private TableWriter writer;
        /**
         * The builder whose table is written to its own bytes, by its own writer, and copied
         * into the outer level's writer when it ends, or null
         */
        private @Nullable TableBuilder ownBytes;
        /**
         * What {@link TableWriter#startTable(int, OffsetType)} returned for the table, when its
         * offset type differs from that of the level that holds it, or {@link #SAME_OFFSET_TYPE}
         */
        private long parent = SAME_OFFSET_TYPE;
        private TableBuilder[] items = NO_ITEMS;

        /** Where the table's writes start, or the first item's */
        private int start;
        /** The number of fields of an item recorded in place */
        private int itemFields;
        /** What the items of a vector of {@link #ALIGNED_BUILDERS} are padded to a multiple of */
        private int itemAlignment;
        /** The number of the table's fields, or of the vector's items */
        private int count;
        /** The field or item to write next */
        private int next;
        /** The table's parent, from {@link TableWriter#startTable}, or the vector's position */
        private int position;

        /** The level of the table of {@code builder} that holds a field that {@link Nesting#writeInLoop} writes */
        Level(TableBuilder builder, TableWriter writer) {
            this.outer = null;
            this.builder = builder;
            this.writer = writer;
        }

        private Level(Level outer) {
            this.outer = outer;
            this.builder = outer.builder;
            this.writer = outer.writer;
        }

        /** {@return the level within this one}, made the first time, of the kind given */
        private Level inner(int kind, TableBuilder builder, TableWriter writer, int start, int count, int position) {
            var inner = this.inner;
            if (inner == null) {
                inner = new Level(this);
                this.inner = inner;
            }

            inner.kind = kind;
            inner.builder = builder;
            inner.writer = writer;
            inner.ownBytes = null;
            inner.parent = SAME_OFFSET_TYPE;
            inner.start = start;
            inner.count = count;
            inner.next = 0;
            inner.position = position;
            return inner;
        }

        /** Starts a table recorded in place, {@return its level} */
        Level enterTable(TableBuilder builder, int start, int fields) {
            return inner(TABLE, builder, writer, start, fields, writer.startTable(fields));
        }

        /**
         * Starts a nested builder, {@return its level}, written straight into this level's writer,
         * in its own offset type, unless it was written already, or its layout has a header, which
         * {@link TableWriter#startTable} doesn't write. A written builder is copied, {@return
         * null}, and one with a header is written to its own bytes, and copied once the level
         * ends.
         */
        @Nullable Level enterBuilder(TableBuilder table) {
            var written = table.written;
            if (written != null) {
                writer.copyTable(written);
                return null;
            }

            if (table.offsetType == builder.offsetType && table.layout.headerSize() == 0) {
                return enterTable(table, 0, table.fields);
            }

            if (table.layout.headerSize() == 0) {
                var parent = writer.startTable(table.fields, table.offsetType);
                var level = inner(TABLE, table, writer, 0, table.fields, 0);
                level.parent = parent;
                return level;
            }

            var own = inner(TABLE, table, table.ownWriter(), 0, table.fields, 0);
            own.ownBytes = table;
            return own;
        }

        /** {@return the level of a vector of builders at {@code vector}} */
        Level enterBuilders(TableBuilder[] items, int vector) {
            var level = inner(BUILDERS, builder, writer, 0, items.length, vector);
            level.items = items;
            return level;
        }

        /** {@return the level of a vector of builders at {@code vector}, padded to {@code alignment}} */
        Level enterAlignedBuilders(TableBuilder[] items, int vector, int alignment) {
            var level = inner(ALIGNED_BUILDERS, builder, writer, 0, items.length, vector);
            level.items = items;
            level.itemAlignment = alignment;
            return level;
        }

        /** {@return the level of a vector of {@code count} tables recorded in place at {@code vector}} */
        Level enterItems(int start, int count, int fields, int vector) {
            var level = inner(ITEMS, builder, writer, start, count, vector);
            level.itemFields = fields;
            return level;
        }

        /**
         * Writes the table's fields up to a {@link Nesting}, {@return the level that it starts},
         * or null once every field is written
         */
        @Nullable Level writeFields() {
            var writes = builder.writes;
            var writer = this.writer;
            var start = this.start;
            var count = this.count;

            for (int i = next; i < count; i++) {
                var write = writes[start + i];
                if (!(write instanceof Nesting nesting)) {
                    // Only a Nesting reads the depth, which the loop writes deeper than recursion
                    write.write(writer, i, RECURSION_DEPTH);
                    continue;
                }

                var inner = nesting.enter(this, i);
                if (inner != null) {
                    next = i + 1;
                    return inner;
                }
            }

            next = count;
            return null;
        }

        /**
         * Starts the vector's next item, {@return its level}, or null if the item was copied or
         * every item is written
         */
        @Nullable Level writeItem() {
            while (next < count) {
                var item = next++;
                if (kind == ITEMS) {
                    return enterTable(builder, start + item * itemFields, itemFields);
                }

                var inner = enterBuilder(items[item]);
                if (inner != null) {
                    return inner;
                }
                endItem(item);
            }

            return null;
        }

        /**
         * Writes the end of the vector's item {@code item}, which was just written, after the
         * padding that the next item of a vector of {@link #ALIGNED_BUILDERS} needs
         */
        void endItem(int item) {
            if (kind == ALIGNED_BUILDERS) {
                writer.setItemEndAligned(position, item, count, itemAlignment);
            } else {
                writer.setItemEnd(position, item);
            }
        }

        /** Ends the level's table, {@return the level that holds it} */
        Level end() {
            var outer = Objects.requireNonNull(this.outer);
            if (kind != TABLE) {
                return outer;
            }

            var ownBytes = this.ownBytes;
            if (ownBytes != null) {
                outer.writer.copyTable(ownBytes.finish(writer));
            } else if (parent != SAME_OFFSET_TYPE) {
                writer.endTableWithOffsetType(parent);
            } else {
                writer.endTable(position);
            }
            return outer;
        }
    }

    /**
     * The fields of a table that a {@code TableBuilder} records in place, as one of its own fields
     * or an item of a vector, which {@link #setTable(int, Consumer)} and
     * {@link #setVector(int, int, ObjIntConsumer)} give to the fill that sets them. Its setters are
     * the builder's, taking the same values and throwing the same exceptions, and record each field
     * among the builder's own, so the table needs no builder of its own. It's valid only within
     * that fill.
     */
    public final class Item {
        /**
         * Each fill is given an item of its own rather than one that the builder keeps, which the
         * JIT removes when it inlines the fill, knowing that the item's builder is the one that
         * records the table. Recording the benchmarks' vector of nested tables took 4.4 µs with
         * an item kept in a field of the builder, and 3.8 µs so.
         */
        private Item() {}

        public void setInt8(byte value) {
            TableBuilder.this.setInt8(value);
        }

        public void setUint8(short value) {
            TableBuilder.this.setUint8(value);
        }

        public void setInt16(short value) {
            TableBuilder.this.setInt16(value);
        }

        public void setUint16(int value) {
            TableBuilder.this.setUint16(value);
        }

        public void setInt32(int value) {
            TableBuilder.this.setInt32(value);
        }

        public void setUint32(long value) {
            TableBuilder.this.setUint32(value);
        }

        public void setInt64(long value) {
            TableBuilder.this.setInt64(value);
        }

        /** Sets a {@code uint64} from a {@code long} with its bits */
        public void setUint64(long value) {
            TableBuilder.this.setUint64(value);
        }

        public void setFloat16(float value) {
            TableBuilder.this.setFloat16(value);
        }

        public void setFloat32(float value) {
            TableBuilder.this.setFloat32(value);
        }

        public void setFloat64(double value) {
            TableBuilder.this.setFloat64(value);
        }

        public void setInt8Array(byte[] values) {
            TableBuilder.this.setInt8Array(values);
        }

        public void setUint8Array(short[] values) {
            TableBuilder.this.setUint8Array(values);
        }

        public void setInt16Array(short[] values) {
            TableBuilder.this.setInt16Array(values);
        }

        public void setUint16Array(int[] values) {
            TableBuilder.this.setUint16Array(values);
        }

        public void setInt32Array(int[] values) {
            TableBuilder.this.setInt32Array(values);
        }

        public void setUint32Array(long[] values) {
            TableBuilder.this.setUint32Array(values);
        }

        public void setInt64Array(long[] values) {
            TableBuilder.this.setInt64Array(values);
        }

        /** Sets {@code uint64}s from {@code long}s with their bits */
        public void setUint64Array(long[] values) {
            TableBuilder.this.setUint64Array(values);
        }

        public void setFloat16Array(float[] values) {
            TableBuilder.this.setFloat16Array(values);
        }

        public void setFloat32Array(float[] values) {
            TableBuilder.this.setFloat32Array(values);
        }

        public void setFloat64Array(double[] values) {
            TableBuilder.this.setFloat64Array(values);
        }

        public void setBoolArray(boolean[] values) {
            TableBuilder.this.setBoolArray(values);
        }

        public void setString(String string) {
            TableBuilder.this.setString(string);
        }

        public void setStringVector(List<String> strings) {
            TableBuilder.this.setStringVector(strings);
        }

        public void setAbsent() {
            TableBuilder.this.setAbsent();
        }

        public void setStruct(byte[] bytes) {
            TableBuilder.this.setStruct(bytes);
        }

        public void setStructArray(byte[] bytes, int size, int alignment) {
            TableBuilder.this.setStructArray(bytes, size, alignment);
        }

        public void setTable(TableBuilder table) {
            TableBuilder.this.setTable(table);
        }

        public void setTable(TableBuilder table, int alignment) {
            TableBuilder.this.setTable(table, alignment);
        }

        public void setTable(byte[] table) {
            TableBuilder.this.setTable(table);
        }

        public void setTable(byte[] table, int alignment) {
            TableBuilder.this.setTable(table, alignment);
        }

        public void setTable(int fields, Consumer<Item> fill) {
            TableBuilder.this.setTable(fields, fill);
        }

        public void setVector(List<TableBuilder> tables) {
            TableBuilder.this.setVector(tables);
        }

        public void setVector(List<TableBuilder> tables, int alignment) {
            TableBuilder.this.setVector(tables, alignment);
        }

        public void setVector(byte[][] tables) {
            TableBuilder.this.setVector(tables);
        }

        public void setVector(byte[][] tables, int alignment) {
            TableBuilder.this.setVector(tables, alignment);
        }

        public void setVector(int count, int fields, ObjIntConsumer<Item> fill) {
            TableBuilder.this.setVector(count, fields, fill);
        }
    }
}
