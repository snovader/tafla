package io.github.snovader.tafla;

import org.jspecify.annotations.*;

/**
 * Thrown when bytes can't be read as the table, array, string or value that a read expects. Every
 * read checks its range against the supplied bytes before it returns, so a truncated or corrupted
 * buffer throws this rather than returning values from outside them. Strings must also be valid
 * UTF-8.
 *
 * <p>Checks can't tell a value that was corrupted within range from a real one, such as an offset
 * that points at another field. Formats that need that guarantee can add a checksum.</p>
 *
 * <p>{@link #kind()} says what failed, as the conformance suite names the decode errors, and
 * the accessors that its documentation names give the numbers that describe it, which every
 * implementation of tafla reports alike. The message words them for a reader.</p>
 *
 * <p>It's unchecked, since a table is read field by field, from accessors that would otherwise
 * all have to declare it.</p>
 */
public class DecodeException extends RuntimeException {
    /** What a read failed for */
    public enum Kind {
        /**
         * A read of {@link #byteLength()} bytes at {@link #position()} that leaves the
         * {@link #available()} bytes, such as a value past their end, or a count of more elements
         * than they hold
         */
        OUT_OF_RANGE,
        /**
         * A string that isn't valid UTF-8, at {@link #position()}: where a string's length lies, or
         * where a string of a vector of strings starts. The cause is the
         * {@link java.nio.charset.CharacterCodingException} of its bytes.
         */
        INVALID_UTF8,
        /** A vector item or string that starts at {@link #position()} and ends before it, at {@link #end()} */
        ITEM_ENDS_BEFORE_START,
        /**
         * A header that carries format {@link #version()}, which a reader of version
         * {@link #supported()} can't read. {@link TableReader} doesn't compare versions: a reader
         * throws it when {@link TableReader#getVersion()} isn't its own.
         */
        UNSUPPORTED_VERSION,
        /**
         * A header that carries format {@link #version()}, which a reader of the versions from
         * {@link #first()} to {@link #last()} can't read: a reader of a format whose later
         * versions append fields, as tafla-gen generates for a message with a {@code since}
         * attribute, which reads the tables of its earlier versions too
         */
        VERSION_OUTSIDE_RANGE,
    }

    private final @Nullable Kind kind;
    private final long position;
    private final long byteLength;
    private final int available;
    private final long end;
    private final long version;
    private final long supported;
    private final long first;
    private final long last;

    /** An error of no kind, with {@code message}, whose {@link #kind()} is {@code null} */
    public DecodeException(String message) {
        this(null, message, 0, 0, 0, 0, null);
    }

    /** An error of no kind, with {@code message} and {@code cause}, whose {@link #kind()} is {@code null} */
    public DecodeException(String message, Throwable cause) {
        this(null, message, 0, 0, 0, 0, cause);
    }

    private DecodeException(
        @Nullable Kind kind,
        String message,
        long position,
        long byteLength,
        int available,
        long end,
        @Nullable Throwable cause
    ) {
        // Without a cause, rather than with a null one, so that the reader can give it one later
        super(message);
        if (cause != null) {
            initCause(cause);
        }

        this.kind = kind;
        this.position = position;
        this.byteLength = byteLength;
        this.available = available;
        this.end = end;
        this.version = 0;
        this.supported = 0;
        this.first = 0;
        this.last = 0;
    }

    private DecodeException(Kind kind, String message, long version, long supported, long first, long last) {
        super(message);

        this.kind = kind;
        this.position = 0;
        this.byteLength = 0;
        this.available = 0;
        this.end = 0;
        this.version = version;
        this.supported = supported;
        this.first = first;
        this.last = last;
    }

    /**
     * {@return the error of a header that carries format {@code version}, which a reader of version
     * {@code supported} can't read}, for a reader to throw when {@link TableReader#getVersion()}
     * isn't its own
     */
    public static DecodeException unsupportedVersion(long version, long supported) {
        return new DecodeException(
            Kind.UNSUPPORTED_VERSION,
            String.format("Unsupported format version %d; the reader reads version %d", version, supported),
            version,
            supported,
            0,
            0
        );
    }

    /**
     * {@return the error of a header that carries format {@code version}, which a reader of the
     * versions from {@code first} to {@code last} can't read}, for a reader to throw when
     * {@link TableReader#getVersion()} isn't one of them
     */
    public static DecodeException versionOutsideRange(long version, long first, long last) {
        return new DecodeException(
            Kind.VERSION_OUTSIDE_RANGE,
            String.format("Unsupported format version %d; the reader reads versions %d to %d", version, first, last),
            version,
            0,
            first,
            last
        );
    }

    /**
     * {@return the error of a read of {@code byteLength} bytes at {@code position} that leaves the
     * {@code available} bytes}, as every read of tafla and of the code that tafla-gen generates
     * throws it
     */
    public static DecodeException outOfRange(long position, long byteLength, int available) {
        return new DecodeException(
            Kind.OUT_OF_RANGE,
            String.format("Read exceeds the supplied buffer: %d bytes at %d of %d", byteLength, position, available),
            position,
            byteLength,
            available,
            0,
            null
        );
    }

    /**
     * {@return the error of an offset whose position, from the table at {@code table}, lies past
     * the largest {@code int}}, which is past any bytes, as a read of {@code offset} bytes from
     * the table
     */
    static DecodeException offsetPastInt(int table, long offset, int available) {
        return new DecodeException(
            Kind.OUT_OF_RANGE,
            String.format("Offset %d points outside the supplied buffer of %d bytes", table + offset, available),
            table,
            offset,
            available,
            0,
            null
        );
    }

    /** {@return the error of the string at {@code position}, whose bytes {@code cause} rejected} */
    static DecodeException invalidUtf8(long position, Throwable cause) {
        return new DecodeException(
            Kind.INVALID_UTF8,
            String.format("The string at %d isn't valid UTF-8", position),
            position,
            0,
            0,
            0,
            cause
        );
    }

    /** {@return the error of a vector item or string that starts at {@code position} and ends at {@code end}} */
    static DecodeException itemEndsBeforeStart(long position, long end) {
        return new DecodeException(
            Kind.ITEM_ENDS_BEFORE_START,
            String.format("The vector item at %d ends before it starts, at %d", position, end),
            position,
            0,
            0,
            end,
            null
        );
    }

    /** {@return what failed}, or {@code null} for an error built from a message alone */
    public @Nullable Kind kind() {
        return kind;
    }

    /**
     * {@return where the read starts}, for {@link Kind#OUT_OF_RANGE}, where the string's length
     * lies, or where a string of a vector of strings starts, for {@link Kind#INVALID_UTF8}, and
     * where the item starts, for {@link Kind#ITEM_ENDS_BEFORE_START}. It may lie past the largest
     * {@code int}, as a count's elements may.
     */
    public long position() {
        return position;
    }

    /** {@return the number of bytes read}, for {@link Kind#OUT_OF_RANGE} */
    public long byteLength() {
        return byteLength;
    }

    /** {@return the number of bytes that the reader was given}, for {@link Kind#OUT_OF_RANGE} */
    public int available() {
        return available;
    }

    /** {@return where the item's end says that it ends}, for {@link Kind#ITEM_ENDS_BEFORE_START} */
    public long end() {
        return end;
    }

    /**
     * {@return the format version that the header carries}, for {@link Kind#UNSUPPORTED_VERSION}
     * and {@link Kind#VERSION_OUTSIDE_RANGE}
     */
    public long version() {
        return version;
    }

    /** {@return the format version that the reader reads}, for {@link Kind#UNSUPPORTED_VERSION} */
    public long supported() {
        return supported;
    }

    /** {@return the first format version that the reader reads}, for {@link Kind#VERSION_OUTSIDE_RANGE} */
    public long first() {
        return first;
    }

    /** {@return the last format version that the reader reads}, for {@link Kind#VERSION_OUTSIDE_RANGE} */
    public long last() {
        return last;
    }
}
