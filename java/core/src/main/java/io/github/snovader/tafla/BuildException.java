package io.github.snovader.tafla;

import org.jspecify.annotations.*;

/**
 * Thrown when a builder rejects a table that it can't write, such as one too long for its offset
 * type, rather than writing bytes that readers would misread. A field that a builder rejects isn't
 * added, and leaves the builder as it was.
 *
 * <p>{@link #kind()} says what was rejected, as the conformance suite names the build errors,
 * and the accessors that its documentation names give the numbers that describe it, which every
 * implementation of tafla reports alike. The message words them for a reader.</p>
 *
 * <p>It's an {@link IllegalArgumentException}, as the arguments that make a table that can't be
 * written are.</p>
 */
public final class BuildException extends IllegalArgumentException {
    /** What a builder rejected */
    public enum Kind {
        /** A {@link #version()} that a header slot of the {@link #offsetType()} can't hold */
        VERSION_TOO_LARGE,
        /** A header of {@link #fields()} offsets, which the {@link #offsetType()} can't address */
        HEADER_TOO_LONG,
        /** A field set past the {@link #fields()} that the table holds */
        TOO_MANY_FIELDS,
        /**
         * Field {@link #index()}, from 0, which makes the table {@link #length()} bytes, longer than
         * the {@link #offsetType()} addresses, or than a Java array holds. A {@link TableSizer},
         * which checks the length once every field is added, gives the last field's index.
         */
        TOO_LONG,
        /** A table written or nested with {@link #fieldsSet()} of its {@link #fields()} set */
        INCOMPLETE,
        /** {@link #length()} bytes that aren't a whole number of structs of {@link #structSize()} bytes */
        NOT_WHOLE_STRUCTS,
    }

    private final Kind kind;
    private final @Nullable OffsetType offsetType;
    private final long version;
    private final int fields;
    private final int fieldsSet;
    private final int index;
    private final long length;
    private final int structSize;

    private BuildException(
        Kind kind,
        String message,
        @Nullable OffsetType offsetType,
        long version,
        int fields,
        int fieldsSet,
        int index,
        long length,
        int structSize
    ) {
        super(message);
        this.kind = kind;
        this.offsetType = offsetType;
        this.version = version;
        this.fields = fields;
        this.fieldsSet = fieldsSet;
        this.index = index;
        this.length = length;
        this.structSize = structSize;
    }

    static BuildException versionTooLarge(long version, OffsetType offsetType) {
        return new BuildException(
            Kind.VERSION_TOO_LARGE,
            String.format("Version %d doesn't fit in a %s slot", version, offsetType),
            offsetType,
            version,
            0,
            0,
            0,
            0,
            0
        );
    }

    static BuildException headerTooLong(int fields, OffsetType offsetType) {
        return new BuildException(
            Kind.HEADER_TOO_LONG,
            String.format("A header of %d fields doesn't fit in %s offsets", fields, offsetType),
            offsetType,
            0,
            fields,
            0,
            0,
            0,
            0
        );
    }

    static BuildException tooManyFields(int fields) {
        return new BuildException(
            Kind.TOO_MANY_FIELDS,
            String.format("Can't add field %d to a table of %d", fields + 1, fields),
            null,
            0,
            fields,
            0,
            0,
            0,
            0
        );
    }

    /**
     * {@return the error of field {@code index} making the table {@code length} bytes}, longer than
     * {@code maxLength}, which the {@code offsetType} addresses, or a Java array holds
     */
    static BuildException tooLong(int index, long length, OffsetType offsetType, long maxLength) {
        var message = maxLength == TableLayout.MAX_ARRAY_LENGTH
            ? String.format("Field %d makes the table %d bytes, longer than a Java array can be", index + 1, length)
            : String.format("Field %d makes the table %d bytes, too long for %s offsets", index + 1, length, offsetType);

        return new BuildException(Kind.TOO_LONG, message, offsetType, 0, 0, 0, index, length, 0);
    }

    /**
     * {@return the error of a sizer's table of {@code fields} fields, which they make {@code length}
     * bytes}, longer than {@code maxLength}, as {@link #tooLong} has it, with the last field's index,
     * since the sizer checks the table's length once every field is added
     */
    static BuildException tableTooLong(int fields, long length, OffsetType offsetType, long maxLength) {
        var message = maxLength == TableLayout.MAX_ARRAY_LENGTH
            ? String.format("The table's fields make it %d bytes, longer than a Java array can be", length)
            : String.format("The table's fields make it %d bytes, too long for %s offsets", length, offsetType);

        return new BuildException(Kind.TOO_LONG, message, offsetType, 0, 0, 0, Math.max(fields - 1, 0), length, 0);
    }

    /** {@return the error of a table with {@code fieldsSet} of its {@code fields} set}, worded by {@code message} */
    static BuildException incomplete(String message, int fieldsSet, int fields) {
        return new BuildException(
            Kind.INCOMPLETE,
            String.format(message, fieldsSet, fields),
            null,
            0,
            fields,
            fieldsSet,
            0,
            0,
            0
        );
    }

    /** {@return the error of {@code length} bytes of structs of {@code size} bytes}, which may be 0 */
    static BuildException notWholeStructs(long length, int size) {
        var message = size == 0
            ? "A struct's size must be positive, not 0"
            : String.format("%d bytes aren't a whole number of %d-byte structs", length, size);

        return new BuildException(Kind.NOT_WHOLE_STRUCTS, message, null, 0, 0, 0, 0, length, size);
    }

    /** {@return what was rejected} */
    public Kind kind() {
        return kind;
    }

    /**
     * {@return the table's offset type}, for {@link Kind#VERSION_TOO_LARGE},
     * {@link Kind#HEADER_TOO_LONG} and {@link Kind#TOO_LONG}, and otherwise {@code null}
     */
    public @Nullable OffsetType offsetType() {
        return offsetType;
    }

    /** {@return the version that doesn't fit}, for {@link Kind#VERSION_TOO_LARGE} */
    public long version() {
        return version;
    }

    /**
     * {@return the number of the table's fields}, for {@link Kind#HEADER_TOO_LONG},
     * {@link Kind#TOO_MANY_FIELDS} and {@link Kind#INCOMPLETE}
     */
    public int fields() {
        return fields;
    }

    /** {@return the number of fields set}, for {@link Kind#INCOMPLETE} */
    public int fieldsSet() {
        return fieldsSet;
    }

    /**
     * {@return the index, from 0, of the field that makes the table too long, or of the last field
     * of a {@link TableSizer}'s table}, for {@link Kind#TOO_LONG}
     */
    public int index() {
        return index;
    }

    /**
     * {@return the table's length with the field}, for {@link Kind#TOO_LONG}, and the length of the
     * structs' bytes, for {@link Kind#NOT_WHOLE_STRUCTS}
     */
    public long length() {
        return length;
    }

    /** {@return the size of a struct}, for {@link Kind#NOT_WHOLE_STRUCTS}, which may be 0 */
    public int structSize() {
        return structSize;
    }
}
