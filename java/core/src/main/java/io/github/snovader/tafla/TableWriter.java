package io.github.snovader.tafla;

import java.util.*;

/**
 * Writes a table forward, without recording its fields first, into new bytes of exactly its
 * length, which a {@link TableSizer} counted, or into the start of bytes that the caller gives
 * {@link TableSizer#writer(byte[])}. Its writer comes from the sizer, and takes the fields that the
 * sizer added, in the same order, each with its index in its table. {@link TableBuilder} records
 * the fields, and then writes them with a writer of its own.
 *
 * <p>Each field's offset is written as the writer reaches the field. A nested table follows its
 * parent's {@link #setTable}, between {@link #startTable} and {@link #endTable}; the items of a
 * vector follow its {@link #setVector} the same way, each followed by {@link #setItemEnd}, which
 * writes where it ends, or are written together, by {@link #setFixedVector}, where they all have
 * the same length. {@link #setVectorAligned} and {@link #setItemEndAligned} write a vector whose
 * items are each padded to an alignment. Arrays and nested tables are padded as the sizer and {@code TableBuilder}
 * count their padding, so that each field lands where they counted it. The writer writes every
 * byte of the table, its padding's zeros too, so the bytes it's given needn't be zero.</p>
 *
 * <p>A nested table or vector item has its parent's offset type, unless it's started with
 * {@link #startTable(int, OffsetType)} and ended with {@link #endTableWithOffsetType}, which give
 * it an offset type of its own.</p>
 *
 * <p>Arrays of the elements' own Java type are copied in bulk, and values convert to their
 * field's type as the package documentation's Conversions table describes, as for
 * {@code TableBuilder}.</p>
 *
 * <p>It's the target of the code that tafla-gen generates, whose calls follow from the schema, so
 * it doesn't check them again: fields are set in index order, each once, as the sizer added them,
 * and each vector item is followed by its {@link #setItemEnd}. A field index outside its table, or
 * an item outside its vector, writes an offset or end over another slot or field, so the table's
 * bytes are undefined, though never outside the writer's bytes: a slot past them throws an
 * {@link IndexOutOfBoundsException}. An item or count given to {@link #setItemEndAligned} that
 * isn't the vector's also pads an item that it shouldn't, or doesn't pad one that it should, so
 * the fields may not fill the bytes, which {@link #bytes()} throws for. Hand-written tables use
 * {@code TableBuilder}, which checks every field.</p>
 *
 * <p>Fields that differ from those that the sizer added, such as values that changed in between,
 * never write outside the writer's bytes either. A field that would end past them throws an
 * {@link IndexOutOfBoundsException}, after which the writer is unusable, and {@link #bytes()} and
 * {@link #byteLength()} throw an {@link IllegalStateException} for fields that didn't fill the
 * table. In bytes longer than the table, such fields may write past its end before that.</p>
 */
public final class TableWriter {
    private final byte[] bytes;
    /** The table's length, from the start of the bytes */
    private final int length;
    /** The offset size, the width in bytes of offsets, lengths and header slots */
    private int offsetSize;
    private final int headerSize;
    /** Where the next field goes */
    private int position;
    /** The start of the table being written, which its offsets count from */
    private int table = 0;
    /** The position of that table's first offset, after the root's header */
    private int slots;
    /** The long strings that the sizer encoded, in order */
    private final List<TableSizer.EncodedString> encodedStrings;
    /** The index in them of the next long string */
    private int nextEncodedString = 0;

    /**
     * Writes the header of a table of {@code fields} fields and {@code length} bytes into the start
     * of {@code bytes}, which are at least that long, as {@link TableSizer}'s writers check them
     * and the header, with the long strings that the sizer encoded
     */
    TableWriter(
        byte[] bytes,
        int length,
        int fields,
        TableLayout layout,
        List<TableSizer.EncodedString> encodedStrings
    ) {
        this.bytes = bytes;
        this.length = length;
        this.encodedStrings = encodedStrings;
        this.offsetSize = layout.offsetSize();
        this.headerSize = layout.headerSize();
        this.slots = headerSize;
        this.position = headerSize + fields * offsetSize;

        var slot = 0;
        if (layout.isSized()) {
            setLength(slot, length);
            slot += offsetSize;
        }

        if (layout.isVersioned()) {
            setLength(slot, layout.headerVersion());
        }
    }

    /**
     * Returns the bytes that the writer wrote the table into, rather than a copy: the table's own
     * from {@link TableSizer#writer()}, or those given to {@link TableSizer#writer(byte[])}, whose
     * first {@link #byteLength()} bytes hold it.
     *
     * @throws IllegalStateException if the fields didn't fill the table, as when they differ from
     *     those that the sizer counted
     */
    public byte[] bytes() {
        assertFilled();
        return bytes;
    }

    /**
     * Returns the table's length, the number of bytes from the start of the writer's bytes that
     * hold it.
     *
     * @throws IllegalStateException if the fields didn't fill the table, as when they differ from
     *     those that the sizer counted
     */
    public int byteLength() {
        assertFilled();
        return length;
    }

    private void assertFilled() {
        if (position != length) {
            throw new IllegalStateException(
                String.format("The fields wrote %d of the table's %d bytes", position, length)
            );
        }
    }

    /**
     * Starts the fields of a nested table or vector item of {@code fields} fields, after its
     * parent's {@link #setTable} or {@link #setVector}.
     *
     * @return the parent's start, which {@link #endTable} takes back, and
     *     {@link #endTableWithOffsetType} doesn't
     * @throws IllegalArgumentException if {@code fields} is negative
     * @throws IndexOutOfBoundsException if the table's offsets end past the bytes
     */
    public int startTable(int fields) {
        var parent = table;
        var start = position;
        skip((long) TableSizer.checkCount(fields) * offsetSize);

        table = start;
        slots = start;

        return parent;
    }

    /**
     * Ends the fields of the table that {@link #startTable(int)} started.
     *
     * @param parent what {@code startTable(fields)} returned for the table. What
     *     {@link #startTable(int, OffsetType)} returned is a {@code long}, which doesn't compile
     *     here, and which {@link #endTableWithOffsetType} takes.
     */
    public void endTable(int parent) {
        table = parent;
        // Only the root starts at 0, and only its offsets follow a header
        slots = parent == 0 ? headerSize : parent;
    }

    /**
     * Starts the fields of a nested table or vector item whose offset type is its own, which may
     * differ from its parent's: its field offsets, and the counts and ends within it, are written
     * in {@code offsetType} until {@link #endTableWithOffsetType} ends it. The parent writes the
     * offset of the field, or the count and ends of the vector, that holds the table in its own
     * offset type, before this call and after the table ends.
     *
     * <p>The sizer's {@link TableSizer#startTable(int, OffsetType)} counts the same table, and
     * checks that it's no longer than its offset type addresses, which the writer doesn't check
     * again.</p>
     *
     * <p>Each start has its own end: {@code startTable(fields)} returns an {@code int}, which
     * {@link #endTable} takes, and this one a {@code long}, which holds the parent's offset size
     * too, and which only {@link #endTableWithOffsetType} takes. The {@code long} doesn't compile
     * as {@code endTable()}'s argument. The {@code int} does compile as
     * {@code endTableWithOffsetType()}'s, widened, and isn't checked there, as the code that
     * tafla-gen generates pairs the calls in one method: it holds no offset size, so what the
     * writer writes after it is unspecified, within its bytes.</p>
     *
     * @param fields the number of fields that the nested table holds
     * @param offsetType the nested table's offset type
     * @return the parent's start and offset type, which {@link #endTableWithOffsetType} takes
     *     back, and {@link #endTable} doesn't
     * @throws IllegalArgumentException if {@code fields} is negative
     * @throws IndexOutOfBoundsException if the table's offsets end past the bytes
     */
    public long startTable(int fields, OffsetType offsetType) {
        // Packed rather than a record, so that no table allocates for its parent
        var parent = (long) this.offsetSize << Integer.SIZE | table;
        var start = position;
        skip((long) TableSizer.checkCount(fields) * offsetType.size());

        this.offsetSize = offsetType.size();
        table = start;
        slots = start;

        return parent;
    }

    /**
     * Ends the fields of the table that {@link #startTable(int, OffsetType)} started, and writes
     * in its parent's offset type again
     *
     * @param parent what {@code startTable(fields, offsetType)} returned for the table, and not
     *     the {@code int} that {@link #startTable(int)} returned, which {@link #endTable} takes
     */
    public void endTableWithOffsetType(long parent) {
        offsetSize = (int) (parent >>> Integer.SIZE);
        endTable((int) parent);
    }

    public void setInt8(int index, byte value) {
        setOffset(index);
        bytes[position] = value;
        position += Byte.BYTES;
    }

    public void setUint8(int index, short value) {
        setInt8(index, (byte) value);
    }

    public void setInt16(int index, short value) {
        setOffset(index);
        Elements.INT16.set(bytes, position, value);
        position += Short.BYTES;
    }

    public void setUint16(int index, int value) {
        setInt16(index, (short) value);
    }

    public void setInt32(int index, int value) {
        setOffset(index);
        Elements.INT32.set(bytes, position, value);
        position += Integer.BYTES;
    }

    public void setUint32(int index, long value) {
        setInt32(index, (int) value);
    }

    public void setInt64(int index, long value) {
        setOffset(index);
        Elements.INT64.set(bytes, position, value);
        position += Long.BYTES;
    }

    /** Writes a {@code uint64} from a {@code long} with its bits */
    public void setUint64(int index, long value) {
        setInt64(index, value);
    }

    /**
     * Writes {@code value} rounded to the nearest float16, as {@link #float16Bits} rounds it: ties
     * to even, magnitudes from 65,520 to infinity, and a NaN as the quiet NaN {@code 0x7e00}, with
     * its sign
     */
    public void setFloat16(int index, float value) {
        setInt16(index, Elements.float16Bits(value));
    }

    public void setFloat32(int index, float value) {
        setOffset(index);
        Elements.FLOAT32.set(bytes, position, value);
        position += Float.BYTES;
    }

    public void setFloat64(int index, double value) {
        setOffset(index);
        Elements.FLOAT64.set(bytes, position, value);
        position += Double.BYTES;
    }

    // The array setters write the count and then the elements, padded so that the elements start
    // at a multiple of their size from the start of the table

    public void setInt8Array(int index, byte[] values) {
        startArray(index, values.length, Byte.BYTES);
        Elements.setInt8(bytes, position, values);
        position += values.length * Byte.BYTES;
    }

    public void setUint8Array(int index, short[] values) {
        startArray(index, values.length, Byte.BYTES);
        Elements.setUint8(bytes, position, values);
        position += values.length * Byte.BYTES;
    }

    public void setInt16Array(int index, short[] values) {
        startArray(index, values.length, Short.BYTES);
        Elements.setInt16(bytes, position, values);
        position += values.length * Short.BYTES;
    }

    public void setUint16Array(int index, int[] values) {
        startArray(index, values.length, Short.BYTES);
        Elements.setUint16(bytes, position, values);
        position += values.length * Short.BYTES;
    }

    public void setInt32Array(int index, int[] values) {
        startArray(index, values.length, Integer.BYTES);
        Elements.setInt32(bytes, position, values);
        position += values.length * Integer.BYTES;
    }

    public void setUint32Array(int index, long[] values) {
        startArray(index, values.length, Integer.BYTES);
        Elements.setUint32(bytes, position, values);
        position += values.length * Integer.BYTES;
    }

    public void setInt64Array(int index, long[] values) {
        startArray(index, values.length, Long.BYTES);
        Elements.setInt64(bytes, position, values);
        position += values.length * Long.BYTES;
    }

    /** Writes {@code uint64}s from {@code long}s with their bits */
    public void setUint64Array(int index, long[] values) {
        setInt64Array(index, values);
    }

    /** Writes an array of float16s, each value rounded as {@link #setFloat16} rounds it */
    public void setFloat16Array(int index, float[] values) {
        startArray(index, values.length, Short.BYTES);
        Elements.setFloat16(bytes, position, values);
        position += values.length * Short.BYTES;
    }

    public void setFloat32Array(int index, float[] values) {
        startArray(index, values.length, Float.BYTES);
        Elements.setFloat32(bytes, position, values);
        position += values.length * Float.BYTES;
    }

    public void setFloat64Array(int index, double[] values) {
        startArray(index, values.length, Double.BYTES);
        Elements.setFloat64(bytes, position, values);
        position += values.length * Double.BYTES;
    }

    /**
     * Writes an array of bools as a {@code uint8} array, 1 for each true value and 0 for each false
     * one
     */
    public void setBoolArray(int index, boolean[] values) {
        startArray(index, values.length, Byte.BYTES);
        Elements.setBool(bytes, position, values);
        position += values.length * Byte.BYTES;
    }

    /**
     * Writes {@code string} as UTF-8, with lone surrogates replaced by U+FFFD. A long string is
     * copied from the bytes that the sizer encoded, if it's the string that the sizer added.
     */
    public void setString(int index, String string) {
        if (string.length() >= Utf8.SHORT_LENGTH) {
            setEncodedString(index, encodingOf(string));
            return;
        }

        setOffset(index);

        var start = position + offsetSize;
        var length = Utf8.encodeInto(string, bytes, start);
        setLength(position, length);
        position = start + length;
    }

    /**
     * Writes an empty string, its count of 0 alone, as {@link #setString} writes one.
     * {@link TableBuilder} records it without capturing the string.
     */
    void setEmptyString(int index) {
        setOffset(index);

        setLength(position, 0);
        position += offsetSize;
    }

    /**
     * Writes a string from its UTF-8 bytes, as {@link #setString} writes a long string from the
     * bytes that the sizer encoded. {@link TableBuilder} writes the long strings that it encoded
     * to count them with it.
     */
    void setEncodedString(int index, byte[] utf8) {
        setOffset(index);

        System.arraycopy(utf8, 0, bytes, position + offsetSize, utf8.length);
        setLength(position, utf8.length);
        position += offsetSize + utf8.length;
    }

    /**
     * Writes a vector of strings: its count, the end of each string, counted from the vector's
     * position, and then each string as UTF-8, with lone surrogates replaced by U+FFFD, one after
     * another, as {@link #setVector} writes a vector whose items are the strings' bytes. A long
     * string is copied from the bytes that the sizer encoded, as {@link #setString} copies one, if
     * it's the string that the sizer added.
     */
    public void setStringVector(int index, List<String> strings) {
        var vector = setVector(index, strings.size());

        var item = 0;
        for (var string : strings) {
            if (string.length() < Utf8.SHORT_LENGTH) {
                position += Utf8.encodeInto(string, bytes, position);
            } else {
                writeUtf8(encodingOf(string));
            }
            setItemEnd(vector, item++);
        }
    }

    /**
     * Writes a vector of strings as {@link #setStringVector(int, List)} does, with its long strings
     * from {@code longStrings}, the UTF-8 of each in order, which {@link TableBuilder} encoded to
     * count them, as it encodes a long string field
     */
    void setStringVector(int index, String[] strings, List<byte[]> longStrings) {
        var vector = setVector(index, strings.length);

        var next = 0;
        for (int i = 0; i < strings.length; i++) {
            var string = strings[i];
            if (string.length() < Utf8.SHORT_LENGTH) {
                position += Utf8.encodeInto(string, bytes, position);
            } else {
                writeUtf8(longStrings.get(next++));
            }
            setItemEnd(vector, i);
        }
    }

    /** Copies a string's UTF-8 bytes to the position, without a count, as a string of a vector */
    private void writeUtf8(byte[] utf8) {
        System.arraycopy(utf8, 0, bytes, position, utf8.length);
        position += utf8.length;
    }

    /**
     * Returns the bits of the float16 nearest {@code value}, which {@link #setFloat16} writes, for
     * code that writes a float16 itself, such as a generated struct's {@code write()}:
     *
     * {@snippet :
     * INT16.set(bytes, offset, TableWriter.float16Bits(value));
     * }
     *
     * <p>It rounds to the nearest float16, ties to even, as {@link Float#floatToFloat16} does:
     * magnitudes from 65,520, halfway from the largest float16 to 2^16, to the infinity of their
     * sign, and those below the smallest normal float16, 2^-14, to its subnormals, and from 2^-25
     * down to the zero of their sign. A NaN is the quiet NaN {@code 0x7e00}, or {@code 0xfe00}
     * when its sign bit is set, without its payload, which {@code Float.floatToFloat16()} would
     * keep the top bits of. {@link Float#float16ToFloat} widens the bits back exactly.</p>
     */
    public static short float16Bits(float value) {
        return Elements.float16Bits(value);
    }

    /**
     * Writes a struct field from its bytes: its scalars, little-endian, one after another, without
     * padding
     */
    public void setStruct(int index, byte[] bytes) {
        setOffset(index);

        System.arraycopy(bytes, 0, this.bytes, position, bytes.length);
        position += bytes.length;
    }

    /**
     * Writes an array of structs of {@code size} bytes each, from their bytes one after another,
     * after their count, padded so that they start at a multiple of {@code alignment} from the
     * start of the table
     *
     * @param alignment what the structs' start is padded to a multiple of: 1, 2, 4 or 8
     * @throws BuildException if {@code size} is 0, or {@code bytes} aren't a whole number of structs
     * @throws IllegalArgumentException if {@code size} is negative, or the alignment isn't 1, 2, 4 or
     *     8
     */
    public void setStructArray(int index, byte[] bytes, int size, int alignment) {
        startArray(index, structCount(bytes.length, size), alignment);

        System.arraycopy(bytes, 0, this.bytes, position, bytes.length);
        position += bytes.length;
    }

    /**
     * {@return the number of {@code size}-byte structs in {@code byteLength} bytes}, for this
     * writer's and {@link TableBuilder}'s arrays of structs
     *
     * @throws BuildException if {@code size} is 0, or the bytes aren't a whole number of structs
     * @throws IllegalArgumentException if {@code size} is negative
     */
    static int structCount(int byteLength, int size) {
        if (size < 1 || byteLength % size != 0) {
            throw structsError(byteLength, size);
        }

        return byteLength / size;
    }

    /**
     * {@return the error of {@code byteLength} bytes of structs of {@code size} bytes}: a
     * {@link BuildException} for a size of 0, as for bytes that aren't a whole number of structs,
     * and an {@link IllegalArgumentException} for a negative one, which no struct has
     */
    private static IllegalArgumentException structsError(int byteLength, int size) {
        if (size < 0) {
            return new IllegalArgumentException(String.format("A struct's size must be positive, not %d", size));
        }

        return BuildException.notWholeStructs(byteLength, size);
    }

    /**
     * Writes an array of structs of {@code size} bytes each straight into the table, each with
     * {@code write}, after their count, padded so that they start at a multiple of
     * {@code alignment} from the start of the table. It writes the bytes that
     * {@link #setStructArray} writes from the structs' bytes one after another, without collecting
     * them first. The generated code passes each struct's own {@code write(byte[], int)}:
     *
     * {@snippet :
     * writer.setStructs(0, fields.points(), Point.SIZE, Point.ALIGNMENT, Point::write);
     * }
     *
     * @param alignment what the structs' start is padded to a multiple of: 1, 2, 4 or 8
     * @param write writes a struct's {@code size} bytes at an offset in the table's bytes
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8
     * @throws IndexOutOfBoundsException from {@code write}, if a struct ends past the bytes
     */
    public <T> void setStructs(int index, T[] structs, int size, int alignment, StructWrite<? super T> write) {
        startArray(index, structs.length, alignment);

        // The sizer counted the structs' room, and the array's bounds keep every write within it
        for (int i = 0; i < structs.length; i++) {
            write.write(structs[i], bytes, position + i * size);
        }
        position += structs.length * size;
    }

    /**
     * Writes a struct of {@link #setStructs}, such as a generated struct's
     * {@code write(byte[], int)}
     */
    @FunctionalInterface
    public interface StructWrite<T> {
        /** Writes {@code struct}'s scalars at {@code offset} in {@code bytes}, little-endian */
        void write(T struct, byte[] bytes, int offset);
    }

    /**
     * Writes an array of {@code count} structs of {@code size} bytes each straight into the table,
     * each with {@code fill}, after their count, padded so that they start at a multiple of
     * {@code alignment} from the start of the table. It writes the bytes that
     * {@link #setStructs(int, Object[], int, int, StructWrite)} writes from an array of the
     * structs, without one. The generated code's {@code serialize(count, fill)} passes the caller's
     * fill, which writes each struct's values with the struct's static {@code write}:
     *
     * {@snippet :
     * writer.setStructs(0, points.size(), Point.SIZE, Point.ALIGNMENT, (index, bytes, offset) -> {
     *     var point = points.get(index);
     *     Point.write(bytes, offset, point.x(), point.y());
     * });
     * }
     *
     * <p>The sizer checked {@code count}, which this writes as the sizer added it.</p>
     *
     * @param alignment what the structs' start is padded to a multiple of: 1, 2, 4 or 8
     * @param fill writes every one of struct {@code index}'s {@code size} bytes, at an offset in the
     *     table's bytes, which may not be zero
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8
     * @throws IndexOutOfBoundsException from {@code fill}, if a struct ends past the bytes
     */
    public void setStructs(int index, int count, int size, int alignment, StructFill fill) {
        startArray(index, count, alignment);

        for (int i = 0; i < count; i++) {
            fill.write(i, bytes, position + i * size);
        }
        position += count * size;
    }

    /**
     * Writes struct {@code index} of {@link #setStructs(int, int, int, int, StructFill)}, such as
     * with a generated struct's static {@code write(byte[], int, ...)}
     */
    @FunctionalInterface
    public interface StructFill {
        /** Writes struct {@code index}'s scalars at {@code offset} in {@code bytes}, little-endian */
        void write(int index, byte[] bytes, int offset);
    }

    /**
     * Writes field {@code index} as absent: an offset of 0 and no value, which a reader finds by
     * comparing the field's offset, from {@link TableReader#rootOffset}, with 0, or one from
     * {@link TableReader#fieldOffset} with the nested table's position, before it reads the field.
     * The sizer adds nothing for it. Only a format whose readers make that check for the field,
     * such as code generated from a schema that declares it optional, can leave it out.
     */
    public void setAbsent(int index) {
        setLength(slots + index * offsetSize, 0);
    }

    /**
     * Writes the offset of a nested table, padded to start at a multiple of {@code alignment},
     * whose fields then follow between {@link #startTable} and {@link #endTable}
     *
     * @param alignment what the table's start is padded to a multiple of: 1, 2, 4 or 8
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8
     */
    public void setTable(int index, int alignment) {
        pad(TableLayout.padding(position - table, alignment));
        setOffset(index);
    }

    /**
     * Writes the offset and count of a vector of {@code count} tables, whose items then follow,
     * each between {@link #startTable} and {@link #endTable} and then {@link #setItemEnd}.
     *
     * @return the vector's position, which {@link #setItemEnd} takes
     * @throws IllegalArgumentException if {@code count} is negative
     * @throws IndexOutOfBoundsException if the vector's count and ends end past the bytes
     */
    public int setVector(int index, int count) {
        return startVector(index, count, vectorSlotBytes(count));
    }

    /**
     * Writes the offset and count of a vector of {@code count} tables as {@link #setVector} does,
     * after the padding that starts its first item, which follows the count and the ends, at a
     * multiple of {@code alignment} from the start of the table that holds the vector. The items
     * then follow, each between {@link #startTable} and {@link #endTable} and then
     * {@link #setItemEndAligned}, which pads to the next item. A vector without items isn't
     * padded, and an alignment of 1 writes the bytes that {@code setVector()} writes.
     *
     * <p>The sizer has no call of its own for it: {@link TableSizer#addVector} adds the count and
     * the ends, and {@link TableSizer#addTable(int) addTable(alignment)} before each item's
     * {@link TableSizer#startTable}, the first too, adds the item's padding. The sizer so pads
     * after the ends what the writer pads before the count, which is as many bytes, and neither
     * pads after the last item.</p>
     *
     * {@snippet :
     * sizer.addVector(pages.size());
     * for (var page : pages) {
     *     sizer.addTable(8);
     *     // startTable(), the page's fields, endTable()
     * }
     *
     * var vector = writer.setVectorAligned(0, pages.size(), 8);
     * for (int i = 0; i < pages.size(); i++) {
     *     // startTable(), the page's fields, endTable()
     *     writer.setItemEndAligned(vector, i, pages.size(), 8);
     * }
     * }
     *
     * @param alignment what each item's start is padded to a multiple of: 1, 2, 4 or 8, the
     *     largest alignment of the arrays of the items and of the tables nested in them
     * @return the vector's position, which {@link #setItemEndAligned} takes
     * @throws IllegalArgumentException if {@code count} is negative, or the alignment isn't 1, 2, 4
     *     or 8
     * @throws IndexOutOfBoundsException if the vector's padding, count and ends end past the bytes
     */
    public int setVectorAligned(int index, int count, int alignment) {
        long slotBytes;
        if (count != 0) {
            slotBytes = vectorSlotBytes(count);
            pad(TableLayout.padding(position - table + slotBytes, alignment));
        } else {
            TableLayout.checkAlignment(alignment);
            slotBytes = offsetSize;
        }

        return startVector(index, count, slotBytes);
    }

    /**
     * Writes a vector of tables that all have the same length, which {@code write} writes together:
     * its offset and count, and then, with {@code write}, the end of each item and the items, one
     * after another. It writes the bytes that {@link #setVector} and its items' fields write, where
     * a format fixes the size of every field of the items, so that each lies at a known position
     * from the vector's. The generated code passes the item type's {@code writeItems}:
     *
     * {@snippet :
     * writer.setFixedVector(0, fields.items(), Item::writeItems);
     * }
     *
     * <p>{@code write} is called once, rather than for each item, so that the loop over the items is
     * compiled for their type alone, and not shared by every vector that a program writes.</p>
     *
     * <p>It's for the code that tafla-gen generates, and may change with it.</p>
     *
     * @throws IndexOutOfBoundsException if the vector's count and ends end past the bytes, or from
     *     {@code write}, if an item does
     */
    public <T> void setFixedVector(int index, List<T> items, VectorWrite<T> write) {
        var vector = setVector(index, items.size());
        position = write.write(items, bytes, vector);
    }

    /** Writes the items of {@link #setFixedVector} and their ends */
    @FunctionalInterface
    public interface VectorWrite<T> {
        /**
         * Writes the end of each of {@code items}, counted from {@code vector}, in the offset type
         * of the table that holds the vector, after the vector's count at {@code vector} in
         * {@code bytes}, and then the items, one after another.
         *
         * <p>{@code bytes} are the writer's own, which hold the table as far as it's written, so a
         * write has what {@link TableWriter#bytes()} returns before the table is whole. It writes
         * only the vector's ends and items, and keeps the bytes no longer than the call.</p>
         *
         * @return where the last item ends in {@code bytes}, or where the ends do without items
         */
        int write(List<T> items, byte[] bytes, int vector);
    }

    /** Writes the end of item {@code item} of the vector, which was just written */
    public void setItemEnd(int vector, int item) {
        setLength(vector + (item + 1) * offsetSize, position - vector);
    }

    /**
     * Writes the end of item {@code item} of a vector that {@link #setVectorAligned} started, which
     * was just written, after the padding that starts the next item at a multiple of
     * {@code alignment} from the start of the table that holds the vector. The end includes the
     * padding. The last item gets none, so the vector ends where its last item does.
     *
     * @param count the count that {@code setVectorAligned()} took
     * @param alignment the alignment that {@code setVectorAligned()} took
     * @throws IllegalArgumentException if the alignment isn't 1, 2, 4 or 8
     * @throws IndexOutOfBoundsException if the padding ends past the bytes
     */
    public void setItemEndAligned(int vector, int item, int count, int alignment) {
        var padding = TableLayout.padding(position - table, alignment);
        if (item + 1 < count) {
            pad(padding);
        }

        setItemEnd(vector, item);
    }

    /**
     * Writes a finished table's bytes as they are, in place of {@link #startTable} and its fields:
     * after its parent's {@link #setTable}, or as a vector item before its {@link #setItemEnd}.
     * {@link TableBuilder} copies the tables that it can't write in place with it, such as tables
     * nested as bytes.
     *
     * @throws IndexOutOfBoundsException if they'd end past the bytes, having written none of them
     */
    void copyTable(byte[] table) {
        System.arraycopy(table, 0, bytes, position, table.length);
        position += table.length;
    }

    /**
     * {@return the UTF-8 bytes of the next long string}, which the sizer encoded if it added the
     * same string
     */
    private byte[] encodingOf(String string) {
        var index = nextEncodedString++;
        if (index < encodedStrings.size()) {
            var encoded = encodedStrings.get(index);
            if (encoded.string().equals(string)) {
                return encoded.utf8();
            }
        }

        return Utf8.encode(string);
    }

    /** Checks the count and returns the byte length of the count and item ends */
    private long vectorSlotBytes(int count) {
        var size = offsetSize;
        return size + (long) TableSizer.checkCount(count) * size;
    }

    private int startVector(int index, int count, long slotBytes) {
        setOffset(index);

        var vector = position;
        setLength(vector, count);
        skip(slotBytes);

        return vector;
    }

    /** Pads the array so that its elements, after the count, are aligned, and writes the count */
    private void startArray(int index, int count, int alignment) {
        pad(TableLayout.padding(position + offsetSize - table, alignment));
        setOffset(index);
        setLength(position, count);
        position += offsetSize;
    }

    /**
     * Writes {@code padding} zeros, which new bytes hold already, but bytes given to
     * {@link TableSizer#writer(byte[])} may not
     */
    private void pad(int padding) {
        for (var end = position + padding; position < end; position++) {
            bytes[position] = 0;
        }
    }

    /**
     * Moves past {@code byteLength} bytes that later writes fill in, such as a table's offsets
     *
     * @throws IndexOutOfBoundsException if they end past the bytes
     */
    private void skip(long byteLength) {
        var end = position + byteLength;
        if (end > bytes.length) {
            throw new IndexOutOfBoundsException(
                String.format("Write exceeds the table: %d bytes at %d of %d", byteLength, position, bytes.length)
            );
        }

        position = (int) end;
    }

    private void setOffset(int index) {
        setLength(slots + index * offsetSize, position - table);
    }

    /** Writes an offset, length, count or header slot at {@code position} */
    private void setLength(int position, long value) {
        switch (offsetSize) {
            case Byte.BYTES -> bytes[position] = (byte) value;

            case Short.BYTES -> Elements.INT16.set(bytes, position, (short) value);

            default -> Elements.INT32.set(bytes, position, (int) value);
        }
    }
}
