/**
 * Binary tables of scalars, structs, strings and arrays.
 * {@link io.github.snovader.tafla.TableBuilder} writes a table at its exact size, copying arrays in
 * bulk, and {@link io.github.snovader.tafla.TableReader} reads fields back by offset, into Java
 * arrays. Every read checks that it stays within the bytes it was given. The TypeScript and Python
 * implementations write and read the same bytes.
 *
 * <p>Code that knows a table's fields before it writes them, such as the code that tafla-gen
 * generates, can count the table with a {@link io.github.snovader.tafla.TableSizer} and write it
 * forward with its {@link io.github.snovader.tafla.TableWriter}, which writes the same bytes as
 * {@code TableBuilder} without recording the fields or a builder per nested table first. The
 * sizer's {@code writer(byte[])} writes the table into the start of bytes that the caller owns and
 * reuses, rather than into new bytes.</p>
 *
 * {@snippet :
 * // A format's header, shared by its writer and its readers
 * int formatVersion = 1;
 * TableLayout layout = TableLayout.builder().sized(true).version(formatVersion).build();
 *
 * var series = new TableBuilder(2);
 * series.setUint32Array(new long[] {0, 86400});
 * series.setFloat32Array(new float[] {21.75f, 18.5f});
 *
 * var builder = new TableBuilder(3, layout);
 * builder.setFloat64(59.3293);
 * builder.setString("Europe/Stockholm");
 * builder.setTable(series); // written straight into the table
 * byte[] bytes = builder.bytes();
 *
 * var reader = new TableReader(bytes, layout);
 * if (reader.version() != formatVersion) {
 *     throw new IllegalStateException("Unsupported format version");
 * }
 *
 * double latitude = reader.getFloat64(reader.rootOffset(0));
 * String timeZone = reader.getString(reader.rootOffset(1));
 * int table = reader.rootOffset(2);
 * float[] values = reader.getFloat32Array(reader.fieldOffset(table, 1));
 * }
 *
 * <p>Records at fixed offsets without a header or offsets, such as stream frames, are better
 * written and read with {@link java.lang.invoke.MethodHandles#byteArrayViewVarHandle}.</p>
 *
 * <h2>Format</h2>
 *
 * <p>All values are little-endian. A table is its header, one offset per field and then the fields
 * in the order they were set:</p>
 *
 * <ul>
 *   <li>The header holds the table's byte length when the layout is sized, and then its version
 *     when it's versioned.</li>
 *   <li>Header slots, offsets, counts and vector item ends are all of the layout's offset type,
 *     {@code uint8}, {@code uint16} or {@code uint32}, whose offset size of 1, 2 or 4 bytes limits
 *     the table to 255 bytes, 64 KiB or 4 GiB. A Java array holds about 2 GiB, so that's as long
 *     as a table that Java writes or reads can be.</li>
 *   <li>Offsets count from the table's start. A table nested with {@code setTable()} has no
 *     header, and its offsets count from its own start. It can have an offset type of its own,
 *     from its builder's layout: its parent writes the offset of the field that holds it, or the
 *     count and ends of the vector that holds it, in the parent's offset type.</li>
 *   <li>Arrays and strings start with their element count. Arrays are padded so that their
 *     elements are aligned to their size from the table's start. {@code setTable()} aligns a nested
 *     table to the largest alignment of its arrays, arrays of structs and nested tables when given
 *     its builder, and to 4 bytes by default when given bytes.</li>
 *   <li>A {@code float16} is an IEEE 754 binary16, which {@code setFloat16()} and
 *     {@code setFloat16Array()} round {@code float}s to, and {@code getFloat16()} and
 *     {@code getFloat16Array()} widen exactly to {@code float}s. {@code getFloat16ArrayView()} views
 *     their bits as shorts, which {@link java.lang.Float#float16ToFloat} widens, and
 *     {@link io.github.snovader.tafla.TableWriter#float16Bits} rounds a {@code float} to them, for
 *     code that writes structs itself.</li>
 *   <li>An array of bools is a {@code uint8} array of 1 and 0, which {@code setBoolArray()} writes
 *     from a {@code boolean[]} and {@code getBoolArray()} reads into one, true where a byte isn't
 *     0. {@code getUint8Array()} and {@code getUint8ArrayView()} read its bytes.</li>
 *   <li>A struct is its scalars one after another, without padding, so that they lie at fixed
 *     offsets from its start. An array of structs starts with its count, and is padded so that its
 *     structs are aligned to the size of their largest scalar. {@code getStruct()} and
 *     {@code getStructArray()} return read-only views of their bytes.</li>
 *   <li>A vector starts with its item count, then the end of each item, counted from the vector's
 *     position, and then the items, one after another. {@code getVectorOffset()} finds any item
 *     from two ends, without reading the items before it. An item without a header whose offset
 *     type is the vector's table's is read in place, by the same reader. One of another offset
 *     type is read by the reader that {@code forVectorItem(offsetType, end)} returns, which reads
 *     nothing past the item's end, and a table field of another offset type by the reader that
 *     {@code withOffsetType(offsetType)} returns, which reads as far as its parent does. Items
 *     follow one another without padding, unless the vector is given their alignment, as
 *     {@code setVector(tables, 8)}: each item then starts at a multiple of it from the start of
 *     the table that holds the vector, so that the arrays of every item are aligned in the
 *     table's bytes.</li>
 *   <li>A vector of strings is a vector whose items are strings' UTF-8, without counts of their
 *     own. {@code getStringVector()} returns a {@link io.github.snovader.tafla.StringVector}, which
 *     reads each string from its two ends when it's asked for, so a string throws only when it's
 *     read, and {@code getStrings()} reads every string at once. Each string must be valid UTF-8
 *     on its own.</li>
 *   <li>A field that the format lets be absent may have the offset 0 and no bytes, which
 *     {@code setAbsent()} writes. Its reader compares the offset from {@code rootOffset()} with 0,
 *     or the one from {@code fieldOffset()} with the nested table's position, before reading the
 *     field, which no other field's reader does.</li>
 * </ul>
 *
 * <p>Java has no unsigned types, so unsigned values are read into the next wider type, such as a
 * {@code uint32} into a {@code long}, and a {@code uint64} into a {@code long} with its bits.</p>
 *
 * <h2>Performance</h2>
 *
 * <p>Measured with JMH in Oracle's JDK 25.0.1 on an Apple M2 Pro, as the fastest iteration:</p>
 *
 * <ul>
 *   <li><b>Arrays of the field's Java type are copied in bulk</b>, both ways, such as a
 *     {@code float[]} for {@code float32}s. Unsigned arrays are widened or narrowed element by
 *     element.</li>
 *   <li><b>Array reads return copies</b>, since a Java array can't share the bytes' storage.
 *     The array view getters, such as {@code getFloat32ArrayView()}, return a read-only
 *     {@code FloatBuffer} or other view of the bytes instead: viewing three columns of 100,000
 *     elements took 0.03 µs and 336 bytes, against 48 µs and 1.6 MB to copy them. Alignment
 *     doesn't matter to Java, which reads at any offset, but the TypeScript implementation reads
 *     aligned arrays as views of the bytes, so Java aligns the arrays it writes.</li>
 *   <li><b>Reading elements one at a time costs no more than copying the array.</b> Summing a
 *     27,028-element {@code float32} array with {@code getFloat32()} took 23 µs, against 27 µs
 *     with {@code getFloat32Array()}, which copies it first. In Python, the scalar getters are the
 *     slower way.</li>
 *   <li><b>Nest builders rather than bytes.</b> {@code setTable()} and {@code setVector()} write a
 *     {@code TableBuilder} straight into its parent when the parent is written, so the outermost
 *     table allocates and writes all the bytes once. A table nested as bytes was built into an
 *     array of its own and is copied, as is a builder written already, or one whose layout has
 *     a header. A vector of 100 tables that each nest
 *     another took 4.3 µs to build from builders and 5.3 µs from bytes, and a table nesting
 *     100,000 rows of three columns took 40 µs and 90 µs.</li>
 *   <li><b>Record nested tables in place.</b> {@code setTable(int, Consumer)} and
 *     {@code setVector(int, int, ObjIntConsumer)} record a nested table, or each item of a vector,
 *     among its parent's fields, without a builder of its own. Recorded so, the vector of 100
 *     tables that each nest another took 3.9 µs, 11% less than from a builder per item, and
 *     allocated 13.0 KB rather than 27.4 KB.</li>
 *   <li><b>Small tables are cheap.</b> A table of two {@code float64}s, an {@code int64} and a
 *     16-byte string took 0.04 µs to write and 0.015 µs to read.</li>
 * </ul>
 *
 * <h2>Conversions</h2>
 *
 * <p>Each setter takes a Java type that holds its field's values: a signed field's own type, such
 * as {@code int} for an {@code int32}, the next wider type for an unsigned field, such as
 * {@code short} for a {@code uint8}, and {@code float} for a {@code float32} and a
 * {@code float16}. A cast converts a wider value to it, and the setters convert the rest:</p>
 *
 * <table>
 *   <caption>How values convert to their field's type</caption>
 *   <tr><th scope="col">Value</th><th scope="col">Written as</th></tr>
 *   <tr><td>An integer outside its field's range</td>
 *     <td>An unsigned setter writes its low bits, as a cast would: 300 as a {@code uint8} is 44,
 *     and -1 is 255. A signed setter's value is the caller's cast.</td></tr>
 *   <tr><td>A fraction or NaN for an integer field</td>
 *     <td>Not expressible: integer setters take integer types.</td></tr>
 *   <tr><td>A {@code double} too large for a {@code float32}</td>
 *     <td>The caller's cast to {@code float}, which makes it infinity of its sign and rounds
 *     other values to the nearest {@code float}.</td></tr>
 *   <tr><td>A {@code float} for a {@code float16}</td>
 *     <td>The nearest {@code float16}, a value halfway between two the one whose last bit is 0,
 *     as {@link java.lang.Float#floatToFloat16} rounds it: a magnitude of 65,520 or more is
 *     infinity of its sign, and one below 2^-14 a subnormal, or from 2^-25 down the zero of its
 *     sign. A NaN is the quiet NaN {@code 0x7e00}, or {@code 0xfe00} with its sign bit set,
 *     without its payload. A {@code double} is rounded twice so, by the caller's cast to
 *     {@code float} first.</td></tr>
 *   <tr><td>A {@code boolean} of an array of bools</td><td>The byte 1 for true, and 0 for
 *     false.</td></tr>
 *   <tr><td>A lone surrogate in a string</td><td>U+FFFD.</td></tr>
 * </table>
 *
 * <h2>Validation and errors</h2>
 *
 * <p>Validation is always on:</p>
 *
 * <ul>
 *   <li>Every read checks its range against the bytes the {@code TableReader} was given, and throws
 *     a {@link io.github.snovader.tafla.DecodeException} if it would leave them. Strings must be valid
 *     UTF-8, and a vector item must start no later than it ends. A truncated or corrupted buffer
 *     therefore throws rather than returning values from outside it.</li>
 *   <li>{@code DecodeException} is unchecked. Its {@code kind()} says what failed, as
 *     {@code SPEC.md} names the decode errors: a read outside the bytes, a string that isn't valid
 *     UTF-8, or a vector item that ends before it starts. Its accessors give the numbers that
 *     describe it, such as the read's position and length and the bytes available, as every
 *     implementation of tafla reports them, and its message words them. An invalid string's
 *     exception has the {@link java.nio.charset.CharacterCodingException} as its cause.</li>
 *   <li>Checks can't tell a value that was corrupted within range from a real one, such as an
 *     offset that points at another field. A format that needs that guarantee can add a
 *     checksum.</li>
 * </ul>
 *
 * <p>Builders reject what they can't write with a {@link io.github.snovader.tafla.BuildException},
 * an {@link IllegalArgumentException} whose {@code kind()} and accessors, as
 * {@code DecodeException}'s, say what was rejected, as {@code SPEC.md} names the build errors: a
 * version too large for its slot, a header too long for the offset type, a field past the table's
 * count, a field that makes the table too long, a table written or nested with fields left to set,
 * and bytes that aren't a whole number of structs, or structs of 0 bytes.</p>
 *
 * <p>Using the API wrongly throws other exceptions, whatever the bytes:</p>
 *
 * <ul>
 *   <li>{@code TableReader} throws an {@link IllegalArgumentException} for a struct size below 1,
 *     or below 0 for {@code getStruct()}, and {@code getVectorOffset()},
 *     {@code getVectorItemOffset()} and {@code getStringVectorItem()} an
 *     {@link IndexOutOfBoundsException} for an item outside the vector, or the count it's given,
 *     as does a {@code StringVector}'s {@code get()}.</li>
 *   <li>{@code TableLayout} throws an {@link IllegalArgumentException} from its builder's
 *     {@code build()} and from {@code withVersion()} for a negative version, and a
 *     {@code BuildException} for one too large for the offset type.</li>
 *   <li>{@code TableBuilder} throws an {@link IllegalStateException} for writing while a fill
 *     records a table in it, and for a field set after writing. It throws an
 *     {@link IllegalArgumentException} for a negative number of fields or count, a negative struct
 *     size, an alignment other than 1, 2, 4 or 8, and a builder nested while a fill records a
 *     table in it. A field that a {@code BuildException} rejects isn't added. A table recorded in
 *     place passes on what its fill throws, and leaves the builder as it was whatever is
 *     thrown.</li>
 *   <li>{@code TableSizer} throws the {@code IllegalArgumentException}s of {@code TableBuilder}'s
 *     constructor, and one for a negative count, a negative struct size, a struct size below 1 in
 *     an array of structs, and an alignment other than 1, 2, 4 or 8. Its {@code byteLength()} and
 *     writers throw a {@code BuildException} for a table too long for its offset type, before
 *     allocating it, and {@code writer(byte[])} an {@code IllegalArgumentException} for bytes
 *     shorter than the table, before writing any of them.
 *     {@code TableWriter} never writes outside its bytes: a field that would end past them throws
 *     an {@link IndexOutOfBoundsException}, and {@code bytes()} and {@code byteLength()} an
 *     {@code IllegalStateException} for fields that didn't fill the table. It's the target of
 *     generated code, and trusts each field's index and each item end to be its own; hand-written
 *     tables use {@code TableBuilder}.</li>
 *   <li>{@code version()} throws an {@code IllegalStateException} when the layout isn't
 *     versioned.</li>
 * </ul>
 *
 * <h2>TableWriter's contract</h2>
 *
 * <p>{@code TableWriter} is the target of the generated code, whose calls follow from the schema,
 * so it doesn't check them again. Its contract:</p>
 *
 * <ul>
 *   <li>Fields are set in index order, each once, as the sizer added them, and each vector item is
 *     followed by its {@code setItemEnd()}.</li>
 *   <li>A field index outside its table, or an item outside its vector, writes an offset or item
 *     end over another slot or field, so the table's bytes are undefined. Every write still stays
 *     within the writer's bytes: one whose slot lies past them throws an
 *     {@link IndexOutOfBoundsException}.</li>
 *   <li>Fields that differ from those the sizer counted, in their lengths or number, throw an
 *     {@code IndexOutOfBoundsException} rather than end past the writer's bytes, and
 *     {@code bytes()} and {@code byteLength()} an {@code IllegalStateException} when they didn't
 *     fill the table. In bytes longer than the table, given to {@code writer(byte[])}, they may
 *     write past its end before that.</li>
 * </ul>
 *
 * <p>Rust's writer also reports an index past its table's fields, since the parent that the
 * generated code hands back already carries the count. The others don't keep that count for each
 * nested table, so the contract doesn't promise it. Hand-written tables use {@code TableBuilder},
 * which checks every field.</p>
 */
package io.github.snovader.tafla;
