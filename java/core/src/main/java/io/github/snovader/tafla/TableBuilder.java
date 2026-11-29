package io.github.snovader.tafla;

import org.jspecify.annotations.*;

import java.io.*;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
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
 * <p>The builder writes the table into one buffer that grows as it needs to. Setting a field copies
 * its value into the buffer and writes its offset, so an array can change as soon as its setter
 * returns. A nested builder's table is copied too if it's short, and otherwise kept as it is, and
 * written into this table once, when this table is finished, however deeply it's nested. Either
 * way the nested builder can be reset and reused at once: a builder whose table is kept starts its
 * next table in a new buffer. {@link #setTable(int, Consumer)} and
 * {@link #setVector(int, int, ObjIntConsumer)} write a nested table, or each item of a vector, in
 * place in the same buffer, without a builder of its own.</p>
 *
 * <p>Once every field is set, the table comes out of the buffer in one of three ways:</p>
 * <ul>
 *   <li>{@link #finish()} returns a read-only view of the buffer, without copying it, which holds
 *     the table until {@link #reset} starts another one.</li>
 *   <li>{@link #writeTo(OutputStream)} writes the table to a stream, without copying it.</li>
 *   <li>{@link #bytes()} copies the table into an array of its exact length.</li>
 * </ul>
 *
 * <p>{@link #reset} starts the next table in the same buffer, so a loop that writes many tables
 * with one builder allocates the buffer once. The buffer starts with room for 128 bytes, or with
 * {@link #withCapacity}'s room for a table known to be large. When a field outgrows it, it makes
 * room for the table's other fields too, as long as that one.</p>
 *
 * <p>A setter throws, and leaves the builder as it was, when the table already holds all its
 * fields, or when its field would make the table longer than the layout's offset type addresses:
 * 255 bytes, 64 KiB, or for {@code uint32} offsets, as long as a Java array can be.</p>
 */
public final class TableBuilder {
    /**
     * The room that a builder's buffer starts with, which holds a small table whole: the
     * benchmarks' record of 60 bytes, with room to encode its string without counting it first.
     * Java zeroes every array it allocates, so room that a table doesn't use costs time: starting
     * with 256 bytes and 64 more for each field, as Rust's builder does, a table of 16 empty
     * strings took 1.37 times as long to write as the recording builder took, and 0.34 times
     * starting with 128.
     */
    private static final int FIRST_CAPACITY = 128;

    /**
     * The most room that the buffer makes, when it grows, for the fields left in the table beyond
     * twice what it needs, so that a long field followed by many short ones doesn't make room for
     * many more like it
     */
    private static final int MOST_ROOM_FOR_FIELDS = 64 * 1024;

    /**
     * The most room that a vector in place makes for its other items once its first is written,
     * each as long as the first, so that a long first item doesn't make room for many more of it
     * than the table holds
     */
    private static final int MAX_ITEM_ROOM = 64 * 1024;

    /**
     * The shortest table of a nested builder that's kept rather than copied. Copying a table into
     * each builder around it makes a chain of nested builders take time and memory that grow with
     * the square of its depth, but keeping one costs an object of its own, and a pass that writes
     * it in once its parent is finished, which a table shorter than this takes less time to copy:
     * in a vector of 1,000 builders, keeping tables of 128 bytes took 1.4 times as long as copying
     * them, of 256 bytes 1.2 times, and of 512 bytes as long.
     */
    private static final int SHORTEST_KEPT = 512;

    private static final String WRITING_IN_PLACE = "The table can't be written while a fill writes a table in it";

    /** The table's bytes, once {@link #bytes()} copied them, which later calls return */
    private byte @Nullable [] written;

    private TableLayout layout;
    /** The width in bytes of offsets, lengths and header slots */
    private int offsetSize;
    /**
     * The longest table that the layout's offsets and lengths address, which a Java array's length
     * limits to an {@code int}
     */
    private int maxLength;

    /**
     * The table so far, from its start, but for the tables of nested builders that it keeps, with
     * a sized table's length written when it's finished
     */
    private byte[] buffer;
    /** The number of {@link #buffer}'s bytes that hold the table, which is where the next field goes */
    private int length;

    /**
     * The tables of nested builders that the table keeps rather than copies, in the order that
     * they go among the buffer's bytes, which are written in once the table is finished
     */
    private @Nullable Kept @Nullable [] kept;
    private int keptCount;
    /**
     * Whether a parent keeps the table, which then holds the buffer and the kept tables, so that
     * {@link #reset} starts the next table in new ones rather than overwriting them
     */
    private boolean shared;

    // The table whose fields are being set: the builder's own, or one that a fill writes in place

    /**
     * Where the table starts in the buffer, less the bytes of the tables that it keeps, which its
     * offsets count but the buffer doesn't hold, so that a field's offset is {@code length -
     * tableStart}. A table of the builder's own, with nothing kept, starts at 0.
     */
    private int tableStart;
    /** The index in the buffer of the table's first offset */
    private int slots;
    /** The number of fields that the table holds */
    private int fields;
    private int fieldsSet;
    /**
     * The largest alignment that a field needs from the table's start, which a parent pads this
     * table to when it nests it
     */
    private int alignment;

    /** Builds a table of {@link TableLayout#DEFAULT}, such as one to nest in another */
    public TableBuilder(int fields) {
        this(fields, TableLayout.DEFAULT);
    }

    /**
     * @param fields the number of fields that the table will hold
     * @param layout the table's header and offset type, which its readers must use too, with the
     *     version to write to the header when it has one. Readers can check it with
     *     {@link TableReader#getVersion()} before reading any field.
     * @throws IllegalArgumentException if the number of fields is negative, or the header alone is
     *     longer than the layout addresses
     */
    public TableBuilder(int fields, TableLayout layout) {
        var header = layout.headerLength(fields);

        this.layout = layout;
        this.buffer = new byte[Math.max(FIRST_CAPACITY, header)];
        start(fields, header);
    }

    private TableBuilder(int fields, TableLayout layout, int capacity) {
        var header = layout.headerLength(fields);

        this.layout = layout;
        this.buffer = new byte[Math.max(capacity, header)];
        start(fields, header);
    }

    /**
     * {@return a builder whose buffer starts with room for {@code capacity} bytes}, or for the
     * table's header if that's longer, for a table known to be large, which the buffer then holds
     * without growing. It grows past that as it needs to, as any builder's buffer does.
     *
     * @param fields the number of fields that the table will hold
     * @param layout the table's header and offset type, as {@link #TableBuilder(int, TableLayout)}
     *     takes them
     * @throws IllegalArgumentException if the capacity or the number of fields is negative, or the
     *     header alone is longer than the layout addresses
     */
    public static TableBuilder withCapacity(int fields, TableLayout layout, int capacity) {
        if (capacity < 0) {
            throw new IllegalArgumentException("A capacity must not be negative, not " + capacity);
        }

        return new TableBuilder(fields, layout, capacity);
    }

    /**
     * Starts another table of {@link TableLayout#DEFAULT} in the same buffer
     *
     * @see #reset(int, TableLayout)
     */
    public void reset(int fields) {
        reset(fields, TableLayout.DEFAULT);
    }

    /**
     * Starts another table in the same buffer, as a new builder of {@code fields} fields and
     * {@code layout} would, whatever state this one is in: written or not, complete or not. The
     * buffer keeps its length, so a loop that writes many tables allocates it once. The next
     * table's fields overwrite what a view that {@link #finish()} returned holds, but not the
     * arrays that {@link #bytes()} returned, which are the caller's.
     *
     * <p>If a parent keeps this builder's table, the next table starts in a new buffer of the same
     * length instead, which leaves the parent's table as it was set. A builder that's nested and
     * reset in a loop then allocates a buffer for each table, which a table nested in place, with
     * {@link #setTable(int, Consumer)}, doesn't need at all.</p>
     *
     * @throws IllegalArgumentException if the number of fields is negative, or the header alone is
     *     longer than the layout addresses, which leaves the builder as it was
     * @throws IllegalStateException if a fill is writing a table in place in it
     */
    public void reset(int fields, TableLayout layout) {
        if (writingInPlace()) {
            throw new IllegalStateException("The builder can't be reset while a fill writes a table in it");
        }
        var header = layout.headerLength(fields);

        if (shared || header > buffer.length) {
            moveTo(new byte[Math.max(buffer.length, header)]);
        } else {
            dropKept(0);
        }
        this.layout = layout;
        this.written = null;
        start(fields, header);
    }

    /** Starts the table of the layout, with {@code fields} fields after a header of {@code header} bytes */
    private void start(int fields, int header) {
        offsetSize = layout.offsetSize();
        maxLength = (int) layout.maxLength();

        length = header;
        if (layout.versioned()) {
            store(buffer, layout.sized() ? offsetSize : 0, offsetSize, layout.headerVersion());
        }

        tableStart = 0;
        slots = layout.headerSize();
        this.fields = fields;
        fieldsSet = 0;
        alignment = Byte.BYTES;
    }

    /**
     * {@return a read-only view of the table in the builder's buffer}, little-endian, from its
     * first byte to its last, without copying it. It holds the table until {@link #reset} starts
     * another one, whose fields overwrite it. A builder that's never reset keeps the table for as
     * long as the view is held, as an array of its own would. Later calls return views of the same
     * bytes.
     *
     * <p>A table that keeps the tables of nested builders is first written whole into a buffer of
     * its own, once, which the builder then holds instead.</p>
     *
     * {@snippet :
     * channel.write(builder.finish());
     * }
     *
     * @throws IllegalStateException if fewer fields were set than the table holds, or a fill is
     *     writing a table in place in it
     */
    public ByteBuffer finish() {
        finishWhole();

        return ByteBuffer.wrap(buffer, 0, length).slice().asReadOnlyBuffer().order(ByteOrder.LITTLE_ENDIAN);
    }

    /**
     * Writes the table to {@code out} from the builder's buffer, without copying it, as
     * {@link ByteArrayOutputStream#writeTo} writes its bytes. A table that keeps the tables of
     * nested builders is first written whole into a buffer of its own, as {@link #finish()} writes
     * it.
     *
     * @throws IllegalStateException if fewer fields were set than the table holds, or a fill is
     *     writing a table in place in it
     * @throws IOException if {@code out} throws one
     */
    public void writeTo(OutputStream out) throws IOException {
        finishWhole();

        out.write(buffer, 0, length);
    }

    /**
     * {@return the table, copied into an array of its exact length}, with the tables of nested
     * builders that it keeps written into it. Later calls return the same array, until
     * {@link #reset} starts another table. The array is the caller's: the builder never changes
     * it.
     *
     * @throws IllegalStateException if fewer fields were set than the table holds, or a fill is
     *     writing a table in place in it
     */
    public byte[] bytes() {
        var written = this.written;
        if (written != null) {
            return written;
        }

        written = copyFinished();
        this.written = written;

        return written;
    }

    /**
     * {@return the table, checked, copied into an array of its exact length}, with the tables
     * that it keeps
     *
     * @throws IllegalStateException as {@link #checkFinished()} throws
     */
    private byte[] copyFinished() {
        checkFinished();

        return keptCount == 0 ? Arrays.copyOf(buffer, length) : copyWithKept();
    }

    /** {@return the table, copied into an array of its exact length, with the tables that it keeps} */
    private byte[] copyWithKept() {
        var table = new byte[length - tableStart];
        writeTable(asKept(0), table, 0);

        return table;
    }

    /**
     * Checks that the table can be written, and writes a sized table's length
     *
     * @throws IllegalStateException if fewer fields were set than the table holds, or a fill is
     *     writing a table in place in it
     */
    private void checkFinished() {
        if (writingInPlace()) {
            throw new IllegalStateException(WRITING_IN_PLACE);
        }
        if (fieldsSet != fields) {
            throw new IllegalStateException(
                String.format("Only %d of the table's %d fields were set", fieldsSet, fields)
            );
        }

        if (layout.sized()) {
            store(buffer, 0, offsetSize, length - tableStart);
        }
    }

    /**
     * Checks that the table can be written, writes a sized table's length, and writes the tables
     * that it keeps into it, so that the buffer holds it whole. Out of {@link #finish()} and
     * {@link #writeTo}, it keeps them short enough for C2 to inline wherever they're called.
     *
     * @throws IllegalStateException as {@link #checkFinished()} throws
     */
    private void finishWhole() {
        checkFinished();
        if (keptCount != 0) {
            writeKept();
        }
    }

    /**
     * Writes the tables that the table keeps into it, which then keeps none: into its own buffer
     * if that has room and no parent keeps it, and otherwise into a buffer of the table's exact
     * length, which the builder then holds instead
     */
    private void writeKept() {
        var tableLength = length - tableStart;
        if (shared || tableLength > buffer.length) {
            var table = new byte[tableLength];
            writeTable(asKept(0), table, 0);
            moveTo(table);
        } else {
            writeKeptInPlace();
            dropKept(0);
        }

        length = tableLength;
        tableStart = 0;
    }

    /**
     * Writes the tables that the table keeps into its buffer, which has room for them, each where
     * it goes, once the bytes after it are moved past it. It goes from the last, so that the bytes
     * before each are still where they were.
     */
    private void writeKeptInPlace() {
        var end = length;
        // The bytes of the tables kept before the one being written
        var before = -tableStart;
        for (int i = keptCount - 1; i >= 0; i--) {
            var table = keptTable(i);
            before -= table.byteLength;

            var at = table.at;
            System.arraycopy(buffer, at, buffer, at + before + table.byteLength, end - at);
            writeTable(table, buffer, at + before);
            end = at;
        }
    }

    /**
     * Goes on in {@code buffer}, with no tables kept, leaving the buffer and the kept tables to a
     * parent that keeps this table, if one does
     */
    private void moveTo(byte[] buffer) {
        if (shared) {
            kept = null;
            keptCount = 0;
            shared = false;
        } else {
            dropKept(0);
        }
        this.buffer = buffer;
    }

    /** Lets go of the kept tables from the {@code count}th */
    private void dropKept(int count) {
        if (keptCount > count) {
            Arrays.fill(Objects.requireNonNull(kept), count, keptCount, null);
            keptCount = count;
        }
    }

    /**
     * Lets go of the kept tables that go after the byte at {@code at} in the buffer, which a table
     * or an item in place from there kept, since they go after its offsets
     */
    private void dropKeptAfter(int at) {
        var count = keptCount;
        while (count > 0 && keptTable(count - 1).at > at) {
            count--;
        }
        dropKept(count);
    }

    /** {@return the {@code i}th of the tables that the table keeps} */
    private Kept keptTable(int i) {
        return Objects.requireNonNull(Objects.requireNonNull(kept)[i]);
    }

    /**
     * Whether a fill is writing a table in place, whose offsets are then past the builder's own
     * table's header
     */
    private boolean writingInPlace() {
        return slots != layout.headerSize();
    }

    public void setInt8(byte value) {
        var at = startField(0, Byte.BYTES);
        buffer[at] = value;
    }

    public void setUint8(short value) {
        setInt8((byte) value);
    }

    public void setInt16(short value) {
        var at = startField(0, Short.BYTES);
        Elements.INT16.set(buffer, at, value);
    }

    public void setUint16(int value) {
        setInt16((short) value);
    }

    public void setInt32(int value) {
        var at = startField(0, Integer.BYTES);
        Elements.INT32.set(buffer, at, value);
    }

    public void setUint32(long value) {
        setInt32((int) value);
    }

    public void setInt64(long value) {
        var at = startField(0, Long.BYTES);
        Elements.INT64.set(buffer, at, value);
    }

    /** Sets a {@code uint64} from a {@code long} with its bits */
    public void setUint64(long value) {
        setInt64(value);
    }

    public void setFloat32(float value) {
        var at = startField(0, Float.BYTES);
        Elements.FLOAT32.set(buffer, at, value);
    }

    public void setFloat64(double value) {
        var at = startField(0, Double.BYTES);
        Elements.FLOAT64.set(buffer, at, value);
    }

    public void setInt8Array(byte[] values) {
        var at = startArray(values.length, values.length, Byte.BYTES);
        Elements.setInt8(buffer, at, values);
    }

    public void setUint8Array(short[] values) {
        var at = startArray(values.length, values.length, Byte.BYTES);
        Elements.setUint8(buffer, at, values);
    }

    public void setInt16Array(short[] values) {
        var at = startArray(values.length, (long) values.length * Short.BYTES, Short.BYTES);
        Elements.setInt16(buffer, at, values);
    }

    public void setUint16Array(int[] values) {
        var at = startArray(values.length, (long) values.length * Short.BYTES, Short.BYTES);
        Elements.setUint16(buffer, at, values);
    }

    public void setInt32Array(int[] values) {
        var at = startArray(values.length, (long) values.length * Integer.BYTES, Integer.BYTES);
        Elements.setInt32(buffer, at, values);
    }

    public void setUint32Array(long[] values) {
        var at = startArray(values.length, (long) values.length * Integer.BYTES, Integer.BYTES);
        Elements.setUint32(buffer, at, values);
    }

    public void setInt64Array(long[] values) {
        var at = startArray(values.length, (long) values.length * Long.BYTES, Long.BYTES);
        Elements.setInt64(buffer, at, values);
    }

    /** Sets {@code uint64}s from {@code long}s with their bits */
    public void setUint64Array(long[] values) {
        setInt64Array(values);
    }

    public void setFloat32Array(float[] values) {
        var at = startArray(values.length, (long) values.length * Float.BYTES, Float.BYTES);
        Elements.setFloat32(buffer, at, values);
    }

    public void setFloat64Array(double[] values) {
        var at = startArray(values.length, (long) values.length * Double.BYTES, Double.BYTES);
        Elements.setFloat64(buffer, at, values);
    }

    /**
     * Sets an array of bools, which is written as a {@code uint8} array, 1 for each true value and 0
     * for each false one. {@link TableReader#getBoolArray} reads it back.
     */
    public void setBoolArray(boolean[] values) {
        var at = startArray(values.length, values.length, Byte.BYTES);
        Elements.setBool(buffer, at, values);
    }

    /** Writes {@code string} as UTF-8, with lone surrogates replaced by U+FFFD */
    public void setString(String string) {
        // As the sizer adds strings: a short one is encoded straight into the buffer, and a long
        // one is encoded once, faster than counting it, and then copied
        if (string.length() < Utf8.SHORT_LENGTH) {
            setShortString(string);
        } else {
            setBytes(Utf8.encode(string), true);
        }
    }

    /**
     * Writes a vector of strings, each as UTF-8 with lone surrogates replaced by U+FFFD, after the
     * end of each, which lets readers find any string without reading the others. It takes no
     * more bytes for each string than its end, where a vector of tables of one string takes each
     * table's offset and the string's count too. {@link TableReader#getStringVector} and
     * {@link StringVector} read it back.
     */
    public void setStringVector(List<String> strings) {
        var items = strings.toArray(new String[0]);

        // As setString() writes a string: a short one is counted here, and encoded straight into
        // the buffer, and a long one is encoded once here, in order, and then copied
        List<byte[]> longStrings = List.of();
        var slotBytes = (items.length + 1L) * offsetSize;
        var byteLength = slotBytes;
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

        var vector = startField(0, byteLength);
        store(buffer, vector, offsetSize, items.length);
        writeStrings(items, longStrings, vector, (int) slotBytes);
    }

    /**
     * Writes the strings of a vector whose count is at {@code vector} in the buffer, after room for
     * their ends, with its long strings from {@code longStrings}, the UTF-8 of each in order
     */
    private void writeStrings(String[] items, List<byte[]> longStrings, int vector, int slotBytes) {
        var at = vector + slotBytes;
        var next = 0;
        for (int i = 0; i < items.length; i++) {
            var string = items[i];
            if (string.length() < Utf8.SHORT_LENGTH) {
                at += Utf8.encodeInto(string, buffer, at);
            } else {
                var utf8 = longStrings.get(next++);
                System.arraycopy(utf8, 0, buffer, at, utf8.length);
                at += utf8.length;
            }
            store(buffer, vector + (i + 1) * offsetSize, offsetSize, at - vector);
        }
    }

    /**
     * Sets a struct field from its bytes: its scalars, little-endian, one after another, which are
     * written as they are, without padding. {@link TableReader#getStruct} reads them back.
     */
    public void setStruct(byte[] bytes) {
        setBytes(bytes, false);
    }

    /**
     * Sets an array of structs of {@code size} bytes each, from their bytes one after another,
     * after their count. It's padded so that the structs start at a multiple of {@code alignment}
     * from the start of the table, which is the size of the structs' largest scalar.
     * {@link TableReader#getStructArray} reads them back.
     *
     * @param alignment what the structs' start is padded to a multiple of: 1, 2, 4 or 8
     * @throws IllegalArgumentException if {@code size} is less than 1, {@code bytes} aren't a whole
     *     number of structs, or the alignment isn't 1, 2, 4 or 8
     */
    public void setStructArray(byte[] bytes, int size, int alignment) {
        var count = TableWriter.structCount(bytes.length, size);

        var at = startArray(count, bytes.length, alignment);
        System.arraycopy(bytes, 0, buffer, at, bytes.length);
    }

    /**
     * Embeds a table from its builder, padded to the largest alignment of its arrays, arrays of
     * structs and nested tables, or not at all if it has none of them.
     *
     * @throws IllegalArgumentException if the builder has fields left to set, or a fill is writing
     *     a table in it
     * @see #setTable(TableBuilder, int)
     */
    public void setTable(TableBuilder table) {
        setTable(table, table.alignment);
    }

    /**
     * Embeds a table from its builder, without a length prefix. Readers find its fields with
     * {@link TableReader#fieldOffset} from the field's offset, so its layout must be
     * {@link TableLayout#DEFAULT}.
     *
     * <p>The builder must have all its fields set. A table of fewer than 512 bytes is copied into
     * this one. A longer one is kept as it is, with the tables that it keeps, and written into
     * this table when this table is finished, so it's written once however deeply it's nested,
     * and the builder starts its next table, after {@link #reset}, in a new buffer. Either way it
     * can be reset and reused at once.</p>
     *
     * @param alignment what the table's start is padded to a multiple of: 1, 2, 4 or 8
     * @throws IllegalArgumentException if the builder has fields left to set, or a fill is writing
     *     a table in it
     */
    public void setTable(TableBuilder table, int alignment) {
        var padding = TableLayout.padding(length - tableStart, alignment);
        var tableLength = lengthOf(table);

        if (tableLength < SHORTEST_KEPT) {
            var at = startField(padding, tableLength, tableLength);
            copyTable(table, at);
        } else {
            var at = startField(padding, tableLength, 0);
            keep(table, at, tableLength);
        }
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
     * {@link TableReader#fieldOffset} from the field's offset, so its layout must be
     * {@link TableLayout#DEFAULT}.
     *
     * <p>The nested table's arrays are aligned from its own start, so it's padded to start at a
     * multiple of {@code alignment}, which keeps them aligned in this table too. Pass 8 for a table
     * with 64-bit arrays.</p>
     *
     * @param alignment what the table's start is padded to a multiple of: 1, 2, 4 or 8
     */
    public void setTable(byte[] table, int alignment) {
        var padding = TableLayout.padding(length - tableStart, alignment);

        var at = startField(padding, table.length);
        System.arraycopy(table, 0, buffer, at, table.length);
        alignTo(alignment);
    }

    /**
     * Writes a vector of tables from their builders, after the end of each, which lets readers find
     * any item without reading the others. Builders must have all their fields set, and are copied
     * into this table or kept, as {@link #setTable(TableBuilder)} copies or keeps them. Items
     * aren't padded.
     *
     * @throws IllegalArgumentException if a builder has fields left to set, or a fill is writing a
     *     table in it
     */
    public void setVector(List<TableBuilder> tables) {
        var items = tables.toArray(new TableBuilder[0]);

        // The vector's length, and the bytes of it that the buffer holds, without the kept items
        var slotBytes = (items.length + 1L) * offsetSize;
        var byteLength = slotBytes;
        var copied = slotBytes;
        for (var item : items) {
            var itemLength = lengthOf(item);
            byteLength += itemLength;
            if (itemLength < SHORTEST_KEPT) {
                copied += itemLength;
            }
        }

        // The vector fits in the table, which fits in an int, kept items included
        var vector = startField(0, byteLength, (int) copied);
        store(buffer, vector, offsetSize, items.length);

        var at = vector + (int) slotBytes;
        var end = (int) slotBytes;
        for (int i = 0; i < items.length; i++) {
            var item = items[i];
            var itemLength = item.length - item.tableStart;
            if (itemLength < SHORTEST_KEPT) {
                copyTable(item, at);
                at += itemLength;
            } else {
                keep(item, at, itemLength);
            }

            end += itemLength;
            store(buffer, vector + (i + 1) * offsetSize, offsetSize, end);
        }
    }

    /** Writes a vector of tables from their bytes, after the end of each */
    public void setVector(byte[][] tables) {
        var slotBytes = (tables.length + 1L) * offsetSize;
        var byteLength = slotBytes;
        for (var item : tables) {
            byteLength += item.length;
        }

        var vector = startField(0, byteLength);
        store(buffer, vector, offsetSize, tables.length);

        var at = vector + (int) slotBytes;
        for (int i = 0; i < tables.length; i++) {
            var item = tables[i];
            System.arraycopy(item, 0, buffer, at, item.length);

            at += item.length;
            store(buffer, vector + (i + 1) * offsetSize, offsetSize, at - vector);
        }
    }

    /**
     * Writes a table of {@code fields} fields nested in this one, as a nested builder would be, but
     * without a builder of its own: {@code fill} sets its fields, in order, on the {@link Item} that
     * it's given, which writes each straight among this table's fields. The nested table has this
     * table's offset type and no header, and is padded to start at a multiple of its largest
     * alignment, as {@link #setTable(TableBuilder)} pads a builder, so it's written as a nested
     * builder of that layout is.
     *
     * <p>While {@code fill} runs, this builder writes the nested table's fields rather than its
     * own, so it's used only through the item. What {@code fill} throws is passed on, and whatever
     * is thrown, the builder is left as it was.</p>
     *
     * <p>The table's alignment is known once {@code fill} returns, so it's written unpadded, and
     * then moved by its padding, if it needs any, with the tables written in it. So in a chain of
     * tables in place that are each padded, each table is moved once for every table around it,
     * and the time grows with the square of the chain's depth. {@link #setTable(int, int, Consumer)}
     * pads the table before {@code fill} runs, for an alignment that the caller knows, which
     * avoids the move.</p>
     *
     * @throws IllegalArgumentException if the number of fields is negative or their offsets don't fit
     *     in the offset type, if {@code fill} leaves fields unset, or as the setters do
     * @throws IllegalStateException as the setters do
     */
    public void setTable(int fields, Consumer<Item> fill) {
        setTable(fields, Byte.BYTES, fill);
    }

    /**
     * Writes a table nested in place as {@link #setTable(int, Consumer)} does, padded before
     * {@code fill} runs to start at a multiple of {@code alignment}, as
     * {@link #setTable(TableBuilder, int)} pads a builder. Pass the largest alignment of the
     * table's arrays, arrays of structs and nested tables, which its type fixes, and the table is
     * written where it stays. If its fields need more, it's moved forward by the rest of its
     * padding once they're set, as {@code setTable(int, Consumer)} moves a table.
     *
     * {@snippet :
     * // A table of a float64 array, aligned to 8 from the start
     * builder.setTable(1, Double.BYTES, values -> values.setFloat64Array(samples));
     * }
     *
     * @param alignment what the table's start is padded to a multiple of, at least: 1, 2, 4 or 8
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8, or as
     *     {@link #setTable(int, Consumer)} throws
     * @throws IllegalStateException as {@link #setTable(int, Consumer)} throws
     */
    public void setTable(int fields, int alignment, Consumer<Item> fill) {
        var declared = TableLayout.padding(length - tableStart, alignment);
        var index = nextField();
        var header = headerOf(fields);

        // What the table and its parent restore if the fill throws
        var parentStart = tableStart;
        var parentSlots = slots;
        var parentFields = this.fields;
        var parentAlignment = this.alignment;
        var start = length;
        try {
            startInPlace(fields, header, declared, alignment);
            fill.accept(new Item());
            checkComplete();

            // The bytes of the tables that it keeps, which its parent keeps too
            var kept = start + declared - tableStart;
            var tableAlignment = this.alignment;
            endInPlace(parentStart - kept, parentSlots, parentFields, index, parentAlignment);
            nestInPlace(index, start, start - parentStart, declared, tableAlignment, kept);
        } catch (Throwable failure) {
            endInPlace(parentStart, parentSlots, parentFields, index, parentAlignment);
            dropKeptAfter(start);
            length = start;
            throw failure;
        }
    }

    /**
     * Writes a vector of {@code count} tables of {@code fields} fields each, as
     * {@link #setTable(int, Consumer)} writes one: {@code fill} sets the fields of each item, in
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
     * fields, are checked before any item is written. A vector that they alone make too long fails
     * without calling {@code fill}, as a vector of as many tables of their offsets' bytes would.
     * Once the items make the vector longer than the table can address, the rest are still filled
     * and counted, so that the exception gives the vector's whole length, but not kept, so the
     * buffer holds no more than one item past what the table addresses. What {@code fill} throws
     * is passed on, and whatever is thrown, the builder is left as it was.</p>
     *
     * <p>In a table of {@code uint32} offsets, the items before then can take up to the 2 GiB that a
     * Java array holds, and throw {@link OutOfMemoryError} before the vector is found too long.</p>
     *
     * @throws IllegalArgumentException if the count or the number of fields is negative, if an
     *     item's offsets don't fit in the offset type, if the vector would make the table too long
     *     for it, if {@code fill} leaves an item's fields unset, or as the setters do
     * @throws IllegalStateException as the setters do
     */
    public void setVector(int count, int fields, ObjIntConsumer<Item> fill) {
        var index = nextField();
        var header = headerOf(fields);

        var slotBytes = (TableSizer.checkCount(count) + 1L) * offsetSize;
        var offset = length - tableStart;
        var fewest = offset + slotBytes + (long) count * header;
        if (fewest > maxLength) {
            throw tooLong(index, fewest);
        }

        var parentStart = tableStart;
        var parentSlots = slots;
        var parentFields = this.fields;
        var parentAlignment = alignment;
        var vector = length;
        try {
            startVector(count, (int) slotBytes);
            var vectorLength = writeItems(count, fields, fill, header, vector, maxLength - offset);
            var end = offset + vectorLength;
            if (end > maxLength) {
                throw tooLong(index, end);
            }

            // The bytes of the tables that its items keep, which fit in the table
            var kept = (int) (vectorLength - (length - vector));
            endInPlace(parentStart - kept, parentSlots, parentFields, index, parentAlignment);
            setOffset(index, offset);
            fieldsSet = index + 1;
        } catch (Throwable failure) {
            endInPlace(parentStart, parentSlots, parentFields, index, parentAlignment);
            dropKeptAfter(vector);
            length = vector;
            throw failure;
        }
    }

    /** Writes a vector's count, and makes room for its items' ends */
    private void startVector(int count, int slotBytes) {
        ensure(slotBytes);
        store(buffer, length, offsetSize, count);
        length += slotBytes;
    }

    /**
     * Writes the {@code count} items of a vector of tables in place, whose count is at
     * {@code vector} in the buffer, {@return the vector's length}, with the items that it counted
     * but didn't keep. The first item is written before the others, so that room for them is made
     * outside their loop, which C2 compiles faster without the call. Once the items pass
     * {@code reach}, the most bytes that the vector can take in its table, the vector will be
     * rejected, so the rest are counted rather than kept, which bounds the buffer to what the
     * table addresses.
     */
    private long writeItems(int count, int fields, ObjIntConsumer<Item> fill, int header, int vector, long reach) {
        var item = new Item();
        // The vector's count and its items' ends, which the items follow
        var end = (long) (length - vector);
        if (count > 0) {
            var itemStart = length;
            end = writeItem(item, 0, fill, fields, header, vector, end);
            reserveItems(count - 1, length - itemStart, reach - end);
        }
        for (int i = 1; i < count; i++) {
            if (end > reach) {
                return countItems(item, i, count, fill, fields, header, vector, end);
            }
            end = writeItem(item, i, fill, fields, header, vector, end);
        }

        return end;
    }

    /**
     * Writes items {@code from} to {@code count} of a vector of tables in place, each over the one
     * before, as they're counted rather than kept, after the vector's first {@code end} bytes,
     * {@return the vector's length}
     */
    private long countItems(
        Item item,
        int from,
        int count,
        ObjIntConsumer<Item> fill,
        int fields,
        int header,
        int vector,
        long end
    ) {
        for (int i = from; i < count; i++) {
            var itemStart = length;
            end = writeItem(item, i, fill, fields, header, vector, end);

            length = itemStart;
            dropKeptAfter(itemStart);
        }

        return end;
    }

    /**
     * Writes item {@code i} of a vector of tables in place, whose count is at {@code vector} in the
     * buffer, after the vector's first {@code end} bytes, and then its end, which it
     * {@return returns}
     */
    private long writeItem(Item item, int i, ObjIntConsumer<Item> fill, int fields, int header, int vector, long end) {
        startInPlace(fields, header, 0, Byte.BYTES);
        fill.accept(item, i);
        checkComplete();

        // The item's length, with the tables that it keeps
        var itemEnd = end + (length - tableStart);
        store(buffer, vector + (i + 1) * offsetSize, offsetSize, itemEnd);

        return itemEnd;
    }

    /**
     * Checks a field of {@code byteLength} bytes after {@code padding} bytes, then writes the
     * padding and the field's offset, makes room for its bytes, and moves past them, so the setter
     * writes the field's bytes {@return from where the padding ends}.
     *
     * <p>Checking the table's length here, rather than when it's written, reports a field too long
     * for the layout from its own setter, before it changes the builder. Every offset and length is
     * shorter than the table, so the table's length is the one value to check.</p>
     *
     * @throws IllegalStateException if the table holds all its fields
     * @throws IllegalArgumentException if the field would make the table longer than the layout
     *     addresses
     */
    private int startField(int padding, long byteLength) {
        var index = nextField();

        var offset = length - tableStart + padding;
        var end = offset + byteLength;
        if (end > maxLength) {
            throw tooLong(index, end);
        }

        // The field fits in the table, which fits in an array
        var room = padding + (int) byteLength;
        ensure(room);

        var at = length;
        if (padding != 0) {
            Arrays.fill(buffer, at, at + padding, (byte) 0);
        }
        setOffset(index, offset);
        fieldsSet = index + 1;
        length = at + room;

        return at + padding;
    }

    /**
     * Starts an array of {@code byteLength} bytes of {@code count} elements, padded so that they
     * start at a multiple of {@code alignment}, after their count, {@return where they go}
     *
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8, or as
     *     {@link #startField} throws
     * @throws IllegalStateException as {@link #startField} throws
     */
    private int startArray(int count, long byteLength, int alignment) {
        var padding = TableLayout.padding(length - tableStart + offsetSize, alignment);

        var at = startField(padding, offsetSize + byteLength);
        store(buffer, at, offsetSize, count);
        alignTo(alignment);

        return at + offsetSize;
    }

    /**
     * Writes a string of fewer than {@link Utf8#SHORT_LENGTH} {@code char}s, encoding it into the
     * room after the table, and keeping it only if the table holds it
     */
    private void setShortString(String string) {
        var index = nextField();
        var offset = length - tableStart;

        // Each char takes at most 3 bytes; if that doesn't fit, the string is counted, so that
        // the buffer grows only as far as it needs to
        if (offsetSize + 3 * string.length() > buffer.length - length) {
            ensure(offsetSize + (int) Utf8.length(string));
        }
        var at = length;
        var utf8Length = Utf8.encodeInto(string, buffer, at + offsetSize);

        var byteLength = offsetSize + utf8Length;
        var end = (long) offset + byteLength;
        if (end > maxLength) {
            throw tooLong(index, end);
        }

        setOffset(index, offset);
        store(buffer, at, offsetSize, utf8Length);
        fieldsSet = index + 1;
        length = at + byteLength;
    }

    /** Writes {@code bytes}, after their length if {@code counted} */
    private void setBytes(byte[] bytes, boolean counted) {
        var head = counted ? offsetSize : 0;

        var at = startField(0, head + (long) bytes.length);
        if (counted) {
            store(buffer, at, offsetSize, bytes.length);
        }
        System.arraycopy(bytes, 0, buffer, at + head, bytes.length);
    }

    /**
     * Checks a field of {@code byteLength} bytes after {@code padding} bytes, of which the buffer
     * holds the first {@code bufferBytes}, and the rest are kept tables, then writes the padding
     * and the field's offset, makes room for those bytes, and moves past them, so the setter
     * writes the field's bytes {@return from where the padding ends}, as {@link #startField(int, long)}
     * does for a field of its own bytes alone
     *
     * @throws IllegalStateException if the table holds all its fields
     * @throws IllegalArgumentException if the field would make the table longer than the layout
     *     addresses
     */
    private int startField(int padding, long byteLength, int bufferBytes) {
        var index = nextField();

        var offset = length - tableStart + padding;
        var end = offset + byteLength;
        if (end > maxLength) {
            throw tooLong(index, end);
        }

        var room = padding + bufferBytes;
        ensure(room);

        var at = length;
        if (padding != 0) {
            Arrays.fill(buffer, at, at + padding, (byte) 0);
        }
        setOffset(index, offset);
        fieldsSet = index + 1;
        length = at + room;

        return at + padding;
    }

    /**
     * Copies a nested builder's table to {@code at}, which has room for it, with a sized table's
     * length. A builder of any layout is copied so, as its own {@link #bytes()} would write it.
     */
    private void copyTable(TableBuilder table, int at) {
        // A table shorter than the shortest kept holds no kept tables, which are longer
        System.arraycopy(table.buffer, 0, buffer, at, table.length);
        if (table.layout.sized()) {
            store(buffer, at, table.offsetSize, table.length);
        }
    }

    /**
     * Keeps a nested builder's table of {@code byteLength} bytes, rather than copying it, to go
     * before the byte at {@code at} in the buffer, which the builder leaves to this one
     */
    private void keep(TableBuilder table, int at, int byteLength) {
        var kept = this.kept;
        if (kept == null || keptCount == kept.length) {
            kept = kept == null ? new Kept[4] : Arrays.copyOf(kept, 2 * keptCount);
            this.kept = kept;
        }

        table.shared = true;
        kept[keptCount++] = table.asKept(at);
        tableStart -= byteLength;
    }

    /**
     * {@return the table, complete, as a parent keeps it}, to go before the byte at {@code at} in
     * the parent's buffer
     */
    private Kept asKept(int at) {
        var lengthSize = layout.sized() ? offsetSize : 0;

        return new Kept(at, buffer, length, kept, keptCount, length - tableStart, lengthSize);
    }

    /**
     * Writes a kept table, with the tables that it keeps and that they keep, into {@code target}
     * from {@code at}, in order, without recursion, so that a chain of nested builders of any depth
     * fits in the stack
     */
    private static void writeTable(Kept table, byte[] target, int at) {
        // The tables being written, from the outermost, and the next kept table of each
        var tables = new Kept[8];
        var next = new int[8];
        var depth = 0;
        tables[0] = table;

        while (depth >= 0) {
            var writing = tables[depth];
            var i = next[depth];

            // Its bytes up to its next kept table, or its end
            var from = i == 0 ? 0 : writing.kept(i - 1).at;
            var to = i < writing.keptCount ? writing.kept(i).at : writing.length;
            System.arraycopy(writing.buffer, from, target, at, to - from);
            if (i == 0 && writing.lengthSize != 0) {
                store(target, at, writing.lengthSize, writing.byteLength);
            }
            at += to - from;

            if (i == writing.keptCount) {
                depth--;
                continue;
            }
            next[depth] = i + 1;
            depth++;
            if (depth == tables.length) {
                tables = Arrays.copyOf(tables, 2 * depth);
                next = Arrays.copyOf(next, 2 * depth);
            }
            tables[depth] = writing.kept(i);
            next[depth] = 0;
        }
    }

    /**
     * Starts the fields of a table written in place, at the end of the buffer after
     * {@code padding} bytes: {@code fields} fields after offsets of {@code header} bytes, which
     * need {@code alignment} from the table's start so far
     */
    private void startInPlace(int fields, int header, int padding, int alignment) {
        ensure(padding + header);
        if (padding != 0) {
            Arrays.fill(buffer, length, length + padding, (byte) 0);
        }

        tableStart = length + padding;
        slots = tableStart;
        this.fields = fields;
        fieldsSet = 0;
        this.alignment = alignment;

        length = tableStart + header;
    }

    /** Goes back to setting field {@code index} of the parent of a table written in place */
    private void endInPlace(int parentStart, int parentSlots, int parentFields, int index, int parentAlignment) {
        tableStart = parentStart;
        slots = parentSlots;
        fields = parentFields;
        fieldsSet = index;
        alignment = parentAlignment;
    }

    /**
     * Nests the table written in place after {@code declared} bytes of padding from {@code start}
     * in the buffer, and {@code offset} in its parent, as field {@code index}, padded as a nested
     * builder is: moved forward by the rest of its padding, if its alignment needs more. Its
     * offsets count from its own start, so none of them changes. It keeps {@code kept} bytes of
     * nested builders' tables, which its parent's buffer doesn't hold.
     *
     * @throws IllegalArgumentException if it makes its parent too long
     */
    private void nestInPlace(int index, int start, int offset, int declared, int tableAlignment, int kept) {
        var table = start + declared;
        var padding = TableLayout.padding(offset, tableAlignment);
        var tableOffset = offset + padding;
        var end = tableOffset + (long) (length - table) + kept;
        if (end > maxLength) {
            throw tooLong(index, end);
        }

        if (padding != declared) {
            moveBy(padding - declared, table);
        }

        setOffset(index, tableOffset);
        fieldsSet = index + 1;
        alignTo(tableAlignment);
    }

    /**
     * Moves the bytes from {@code from} forward by {@code distance} bytes, which are then 0, and
     * the kept tables that go after them
     */
    private void moveBy(int distance, int from) {
        ensure(distance);

        System.arraycopy(buffer, from, buffer, from + distance, length - from);
        Arrays.fill(buffer, from, from + distance, (byte) 0);
        length += distance;

        // A table kept at from goes before the moved bytes, and the padding
        for (int i = keptCount - 1; i >= 0; i--) {
            var table = keptTable(i);
            if (table.at <= from) {
                break;
            }
            table.at += distance;
        }
    }

    /**
     * Makes room for {@code count} more items of a vector of tables in place, each of
     * {@code itemLength} bytes, as long as its first, up to {@link #MAX_ITEM_ROOM} and the
     * {@code reach} bytes that the vector can still take in its table
     */
    private void reserveItems(int count, int itemLength, long reach) {
        var room = Math.min(Math.min((long) count * itemLength, reach), MAX_ITEM_ROOM);
        ensure((int) Math.max(0, room));
    }

    /** Makes room for {@code byteLength} more bytes */
    private void ensure(int byteLength) {
        if (byteLength > buffer.length - length) {
            grow(byteLength);
        }
    }

    /**
     * Copies the buffer into one with room for {@code byteLength} more bytes, and for the fields
     * left in the table being written, each as long and padded, up to twice what it needs or 64 KiB, and at
     * least half again as long, so that a table whose fields each outgrow it copies it a bounded
     * number of times.
     *
     * <p>A table's fields are often alike, and Java zeroes every array it allocates, so a buffer
     * that grows once to about the table's length takes the least time. Growing fourfold below
     * 64 KiB and twofold after, as Rust's builder does, the benchmarks' document of 100 rows,
     * whose three columns each outgrow the buffer, took 2.6 times as long to write as the
     * recording builder took, and allocated 7,312 bytes rather than 1,696. Growing so, it took
     * 1.15 times as long, and allocated 2,856 bytes, the table twice.</p>
     *
     * @throws OutOfMemoryError if it'd be longer than an array can be, which only fields of a
     *     table written in place can ask for, before its parent is found too long
     */
    private void grow(int byteLength) {
        var needed = (long) length + byteLength;
        if (needed > TableLayout.MAX_ARRAY_LENGTH) {
            throw new OutOfMemoryError("The table's bytes would be longer than an array can be: " + needed);
        }

        // The table's counters are those of the field being set, which is counted once it's
        // written. Each field left may need up to 7 bytes of padding to align it, which this one
        // may not have needed.
        var left = Math.max(0, fields - fieldsSet - 1);
        var room = Math.min(left * ((long) byteLength + Long.BYTES - 1), Math.max(2 * needed, MOST_ROOM_FOR_FIELDS));
        var capacity = buffer.length;
        var grown = Math.max(needed + room, capacity + (capacity >> 1));
        buffer = Arrays.copyOf(buffer, (int) Math.min(grown, TableLayout.MAX_ARRAY_LENGTH));
    }

    private void setOffset(int index, int offset) {
        store(buffer, slots + index * offsetSize, offsetSize, offset);
    }

    /** Writes an offset, length, count or header slot of {@code offsetSize} bytes */
    private static void store(byte[] bytes, int at, int offsetSize, long value) {
        switch (offsetSize) {
            case Byte.BYTES -> bytes[at] = (byte) value;
            case Short.BYTES -> Elements.INT16.set(bytes, at, (short) value);
            default -> Elements.INT32.set(bytes, at, (int) value);
        }
    }

    private void alignTo(int alignment) {
        this.alignment = Math.max(this.alignment, alignment);
    }

    /**
     * The byte length of a table to nest, which a builder knows once all its fields are set
     *
     * @throws IllegalArgumentException if the builder has fields left to set, or a fill is writing
     *     a table in it
     */
    private static int lengthOf(TableBuilder table) {
        // Its counters are then those of the table that the fill writes
        if (table.writingInPlace()) {
            throw new IllegalArgumentException(WRITING_IN_PLACE);
        }
        if (table.fieldsSet != table.fields) {
            throw new IllegalArgumentException(incomplete(table.fieldsSet, table.fields));
        }

        return table.length - table.tableStart;
    }

    private static String incomplete(int fieldsSet, int fields) {
        return String.format("Only %d of the nested table's %d fields were set", fieldsSet, fields);
    }

    /**
     * {@return the byte length of the offsets of a table of {@code fields} fields written in
     * place}, which has this table's offset type and no header, as a nested builder's layout
     * checks them
     *
     * @throws IllegalArgumentException if the number of fields is negative, or their offsets don't
     *     fit in the offset type
     */
    private int headerOf(int fields) {
        return TableLayout.headerless(layout.offsetType()).headerLength(fields);
    }

    /** @throws IllegalArgumentException if the table written in place has fields left to set */
    private void checkComplete() {
        if (fieldsSet != fields) {
            throw new IllegalArgumentException(incomplete(fieldsSet, fields));
        }
    }

    /**
     * {@return the index of the next field of the table being written}. Its exceptions are built
     * out of line, which keeps it, and the setters that C2 inlines it into, small. A table that
     * {@link #bytes()} wrote holds all its fields, so it's checked only for the message.
     *
     * @throws IllegalStateException if the table holds all its fields
     */
    private int nextField() {
        var index = fieldsSet;
        if (index == fields) {
            throw full();
        }

        return index;
    }

    /** {@return why the table takes no more fields}: it's written, or holds all its fields */
    private IllegalStateException full() {
        if (written != null) {
            return new IllegalStateException("The table was already written");
        }

        return new IllegalStateException(String.format("Can't add field %d to a table of %d", fields + 1, fields));
    }

    private IllegalArgumentException tooLong(int index, long length) {
        if (maxLength == TableLayout.MAX_ARRAY_LENGTH) {
            return new IllegalArgumentException(String.format(
                "Field %d makes the table %d bytes, longer than a Java array can be",
                index + 1,
                length
            ));
        }

        return new IllegalArgumentException(String.format(
            "Field %d makes the table %d bytes, too long for %s offsets",
            index + 1,
            length,
            layout.offsetType()
        ));
    }

    /**
     * The table of a nested builder that a parent keeps rather than copies: its buffer, and the
     * tables that it keeps in turn, which no longer change, as the builder starts its next table
     * in new ones
     */
    private static final class Kept {
        /** Where the table goes in its parent's buffer: before the byte at this index */
        int at;
        final byte[] buffer;
        /** The number of the buffer's bytes that hold the table, without the tables that it keeps */
        final int length;
        private final @Nullable Kept @Nullable [] kept;
        final int keptCount;
        /** The table's length, with the tables that it keeps */
        final int byteLength;
        /** The size of a sized table's length, which its parent writes in its header, or 0 */
        final int lengthSize;

        Kept(
            int at,
            byte[] buffer,
            int length,
            @Nullable Kept @Nullable [] kept,
            int keptCount,
            int byteLength,
            int lengthSize
        ) {
            this.at = at;
            this.buffer = buffer;
            this.length = length;
            this.kept = kept;
            this.keptCount = keptCount;
            this.byteLength = byteLength;
            this.lengthSize = lengthSize;
        }

        /** {@return the {@code i}th of the tables that it keeps} */
        Kept kept(int i) {
            return Objects.requireNonNull(Objects.requireNonNull(kept)[i]);
        }
    }

    /**
     * The fields of a table that a {@code TableBuilder} writes in place, as one of its own fields
     * or an item of a vector, which {@link #setTable(int, Consumer)} and
     * {@link #setVector(int, int, ObjIntConsumer)} give to the fill that sets them. Its setters are
     * the builder's, taking the same values and throwing the same exceptions, and write each field
     * among the builder's own, so the table needs no builder of its own. It's valid only within
     * that fill.
     */
    public final class Item {
        /**
         * Each fill is given an item of its own rather than one that the builder keeps, which the
         * JIT removes when it inlines the fill, knowing that the item's builder is the one that
         * writes the table. An item kept in a field of every builder, which refers back to it,
         * kept escape analysis from removing builders: the benchmarks' record took 26.6 ns rather
         * than 19.7, and allocated 376 bytes rather than 224, and their vector of nested tables
         * took 2.41 µs rather than 1.87.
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

        public void setTable(int fields, int alignment, Consumer<Item> fill) {
            TableBuilder.this.setTable(fields, alignment, fill);
        }

        public void setVector(List<TableBuilder> tables) {
            TableBuilder.this.setVector(tables);
        }

        public void setVector(byte[][] tables) {
            TableBuilder.this.setVector(tables);
        }

        public void setVector(int count, int fields, ObjIntConsumer<Item> fill) {
            TableBuilder.this.setVector(count, fields, fill);
        }
    }
}
