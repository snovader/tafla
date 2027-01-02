import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import { encodeInto } from './encoding.ts';
import { BuildError } from './errors.ts';
import {
    assertAlignment,
    assertCount,
    headerLength,
    maxLength,
    offsetSizeOf,
    offsetTypeOf,
    padding,
    DEFAULT_LAYOUT,
    type Layout,
    type TableLayout
} from './layout.ts';
import {
    setSlot,
    storeFloat16,
    storeFloat32,
    storeFloat64,
    storeInt8,
    storeInt16,
    storeInt32,
    storeInt64
} from './scalars.ts';
import {
    copyScratchStrings,
    encodeScratchStringVector,
    holdsScratchStrings,
    scratchStringVectorEnd
} from './string-scratch.ts';
import {
    arrayBytes,
    stringBytes,
    stringVectorBytes,
    vectorBytes
} from './table-length.ts';
import { assertStructSize } from './table-reader.ts';
import type { ElementSize, OffsetSize, OffsetType } from './types.ts';

/**
 * The parent that `startTable()` returns for a table of its own offset type
 * is its parent's start times this, plus the parent's offset size, which is
 * 1, 2 or 4: the two in one number, so that the caller holds one value for
 * `endTableWithOffsetType()`, as it holds the start for `endTable()`. A start
 * is under 2^32, so the number is exact. Returning the two in an object made
 * some vectors of tables over 20% slower to write in Node.
 */
const PARENT_SIZES = 8;

/**
 * Counts the bytes of a table, so that a {@link TableWriter} can write it
 * into bytes of exactly that length. It's for code that knows a table's
 * fields before it writes them, such as the code that tafla-gen generates,
 * which writes tables without recording their fields as `TableBuilder` does.
 *
 * The fields are added in order, each with its type's operation, which takes
 * what decides its length: nothing for a scalar, the count of an array, the
 * string itself. A nested table is added with `addTable()`, and a vector
 * with `addVector()`, and the fields of each such table then follow between
 * `startTable()` and `endTable()`. The sizer pads arrays and nested tables
 * as the writer pads them, so a writer that takes the same fields in the same
 * order writes each where the sizer counted it.
 */
export class TableSizer {
    declare private readonly _layout: Layout;
    declare private readonly _fields: number;
    /** The offset size, the width of offsets, lengths and header slots */
    declare private _size: OffsetSize;
    /** The table's length so far, which is where the next field goes */
    declare private _position: number;
    /** The start of the table being sized, which arrays are aligned from */
    private _table = 0;
    /* oxlint-disable typescript/prefer-readonly -- the string vector functions update these through stateOf() */
    /**
     * The vectors of strings that the sizer encodes into the string scratch
     * that `withStringScratch()` gave it, or `undefined` if it counts them
     */
    declare private _scratch: ScratchVectors | undefined;
    /**
     * Where the next vector of strings that the sizer encodes goes in the
     * scratch, or -1 once it counts them, as it does once one didn't fit, or
     * the scratch was taken since.
     */
    declare private _strings: number;
    /* oxlint-enable typescript/prefer-readonly */

    /**
     * @param fields - The number of fields that the table holds.
     * @param layout - The table's header and offset type, which its readers
     * must use too, with the version that the writer writes to the header
     * when it has one.
     * @throws {RangeError} If `fields` isn't a non-negative integer.
     * @throws {BuildError} If the header alone is longer than the layout
     * addresses.
     */
    constructor(fields: number, layout?: TableLayout);
    constructor(fields: number, layout: Layout = DEFAULT_LAYOUT) {
        this._scratch = undefined;
        this._strings = -1;
        this._layout = layout;
        this._fields = fields;
        this._size = layout.offsetSize();
        this._position = headerLength(fields, layout);
    }

    /**
     * The byte length of the table, with every field added
     *
     * @throws {BuildError} If the table is too long for its offset type:
     * longer than 255 bytes, 64 KiB or 4 GiB. It names no field, since the
     * sizer checks the length once every field is added.
     */
    byteLength(): number {
        const length = this._position;
        assertAddressable(length, this._layout);

        return length;
    }

    /**
     * Returns a writer of the table, which takes its fields in the order
     * that they were added. It writes into new bytes of the table's length,
     * or into the start of `bytes`, and its `bytes()` then returns the view
     * of them that holds the table.
     *
     * Bytes that are written again, as by the next table written into them,
     * change that view and what's read from it. The caller decides when, so
     * the bytes are theirs: the writer keeps no reference to them once it's
     * done. Reusing them saves allocating and zeroing new bytes: in Node 27,
     * about 0.2 µs for a table of 1-3 KB, and 12 µs for one of 1.2 MB, whose
     * new pages fault on their first write, but nothing for a table of up to
     * 64 bytes, which V8 allocates on its heap.
     *
     * @param bytes - Bytes to write the table into, from their start, which
     * needn't be zero.
     * @throws {BuildError} If the table is too long for its offset type,
     * before anything is written.
     * @throws {RangeError} If it's longer than `bytes`, before anything is
     * written.
     */
    writer(bytes?: Uint8Array): TableWriter {
        const length = this.byteLength();

        return newTableWriter(
            bytes === undefined
                ? new Uint8Array(length)
                : tableBytes(bytes, length),
            this._fields,
            this._layout
        );
    }

    /**
     * Starts the fields of a nested table or vector item of `fields` fields,
     * after its parent's `addTable()` or `addVector()`.
     *
     * A headerless table whose offset type differs from its parent's takes
     * its own `offsetType`, which its counts, lengths and offsets then have
     * until `endTableWithOffsetType()` ends it, as
     * `TableWriter.startTable()` describes.
     *
     * @returns The parent's start, which `endTable()` takes back. With an
     * `offsetType`, the parent's start and offset size, which only
     * `endTableWithOffsetType()` takes back.
     * @throws {RangeError} If `fields` isn't a non-negative integer, or
     * `offsetType` isn't `'uint8'`, `'uint16'` or `'uint32'`.
     */
    startTable(fields: number, offsetType?: OffsetType): number {
        assertCount(fields);

        // A table of its parent's offset type, which is nearly every table,
        // pays one comparison for it
        let parent = this._table;
        if (offsetType !== undefined) {
            parent = parent * PARENT_SIZES + this._size;
            this._size = offsetSizeOf(offsetType);
        }
        this._table = this._position;
        this._position += fields * this._size;

        return parent;
    }

    /** Ends the fields of the table that `startTable(fields)` started */
    endTable(parent: number): void {
        this._table = parent;
    }

    addInt8(): void {
        this._position += SIZEOF_8;
    }

    addUint8(): void {
        this._position += SIZEOF_8;
    }

    addInt16(): void {
        this._position += SIZEOF_16;
    }

    addUint16(): void {
        this._position += SIZEOF_16;
    }

    addInt32(): void {
        this._position += SIZEOF_32;
    }

    addUint32(): void {
        this._position += SIZEOF_32;
    }

    addInt64(): void {
        this._position += SIZEOF_64;
    }

    addUint64(): void {
        this._position += SIZEOF_64;
    }

    addFloat16(): void {
        this._position += SIZEOF_16;
    }

    addFloat32(): void {
        this._position += SIZEOF_32;
    }

    addFloat64(): void {
        this._position += SIZEOF_64;
    }
}

/** The sizer's constructor also accepts a layout checked by tafla-gen. */
type SchemaSizer = new (fields: number, layout: Layout) => TableSizer;

/** Sizes a message with its schema's layout. */
export function newTableSizer(fields: number, layout: Layout): TableSizer {
    return new (TableSizer as SchemaSizer)(fields, layout);
}

/**
 * The vectors of strings that a sizer of `withStringScratch()`
 * encodes into the string scratch, one after another, which its writers
 * copy: the scratch's take, where they start in it, and the array of each,
 * which a writer copies only when it's given the same one. They belong to
 * the sizer and its writers, so the arrays are kept no longer than those
 * are, and each writer copies them from the start with a cursor of its own.
 */
class ScratchVectors {
    declare private readonly _take: number;
    declare private readonly _start: number;
    /** The number of vectors encoded */
    private _count = 0;
    /**
     * The first vector's array, kept in the object, so that a message whose
     * vectors that fit are one allocates nothing more: an array of them took
     * 224 more bytes for each message, in Node 26
     */
    private _first: readonly string[] | undefined = undefined;
    /** The arrays of the vectors after the first, once there are any */
    private _rest: Array<readonly string[]> | undefined = undefined;

    constructor(take: number, start: number) {
        this._take = take;
        this._start = start;
    }

    /** The take of the scratch that holds the vectors */
    take(): number {
        return this._take;
    }

    /** Where the vectors start in the scratch */
    start(): number {
        return this._start;
    }

    /** Adds the array of the vector encoded next */
    add(strings: readonly string[]): void {
        const count = this._count;
        if (count === 0) {
            this._first = strings;
        } else if (this._rest == null) {
            this._rest = [strings];
        } else {
            this._rest.push(strings);
        }
        this._count = count + 1;
    }

    /** Whether `strings` is the array of vector `index`, counted from 0 */
    isArray(index: number, strings: readonly string[]): boolean {
        // A writer may be given undefined, where a getter returns a vector
        // for the check of its presence and not for the read of its value,
        // which the first vector's field is before it's added
        if (index === 0) {
            return this._count > 0 && this._first === strings;
        }

        return index < this._count && this._rest?.[index - 1] === strings;
    }
}

// The scalar types, which are also the kinds of `TableBuilder`'s scalar fields
export const INT8 = 0;
export const UINT8 = 1;
export const INT16 = 2;
export const UINT16 = 3;
export const INT32 = 4;
export const UINT32 = 5;
export const INT64 = 6;
export const UINT64 = 7;
export const FLOAT32 = 8;
export const FLOAT64 = 9;

/**
 * Passed to `TableWriter`'s constructor by {@link newTableWriter}, whose
 * callers checked what the constructor would. Only the package can pass it,
 * so the constructor checks every other caller's arguments.
 */
const CHECKED = /* @__PURE__ */ Symbol('checked');

/** Only `newTableWriter()` can use the constructor's checked overload. */
type CheckedTableWriter = typeof TableWriter &
    (new (
        bytes: Uint8Array,
        fields: number,
        layout: Layout,
        checked: typeof CHECKED
    ) => TableWriter);

/**
 * Writes a table forward into bytes of exactly its length, which a
 * {@link TableSizer} counted. Its writer comes from `TableSizer.writer()`, and
 * takes the fields that the sizer added, in the same order, each with its
 * index in its table.
 *
 * Each field's offset is written as the writer reaches the field. A nested
 * table follows its parent's `setTable()`, between `startTable()` and
 * `endTable()`; the items of a vector follow its `setVector()` the same way,
 * each followed by `setItemEnd()`, which writes where it ends. `TableBuilder`
 * writes through a writer too, once it has recorded its fields and counted
 * their length, so the two write the same bytes for the same fields.
 *
 * It's the target of the code that tafla-gen generates, whose calls follow
 * from the schema, so it doesn't check them again: fields are set in index
 * order, each once, as the sizer added them, and each vector item is followed
 * by its `setItemEnd()`. A field index outside its table, or an item outside
 * its vector, writes an offset or end over another slot or field, so the
 * table's bytes are undefined, though never outside them: a slot past them
 * isn't written. Hand-written tables use `TableBuilder`, which checks every
 * field. Counts that aren't non-negative integers, and alignments other than
 * 1, 2, 4 or 8, throw a `RangeError` before the writer moves.
 *
 * Every write stays within the bytes, even when they're part of a larger
 * buffer. A field that doesn't fit in them, as when it's longer than the one
 * that the sizer counted, throws a `RangeError` and leaves the writer where
 * it was, without writing any of the field: its offset, its count or length,
 * or its values. Only a string, whose UTF-8 length is known once it's
 * written, has then written what fits of it after the position, which may
 * end with the first bytes of a character. An array is written as long as
 * its `length` was when the setter read it, and one that has grown by the
 * time its elements are written throws the same way.
 *
 * Typed arrays of a field's element type are copied as bytes; any other
 * array-like, such as a `number[]` or a typed array of another type, is
 * converted as the typed array's constructor would. Values that don't fit
 * their type are written as `DataView`'s setters write them, and a `number`
 * given for an `int64` throws a `TypeError`, as they do. A scalar is checked
 * before its value is converted, so one that doesn't fit throws the
 * `RangeError` whatever its value.
 */
export class TableWriter {
    // Scalars, offsets and lengths are written as bytes rather than through
    // a DataView. V8 keeps a Uint8Array of up to 64 bytes on its heap until
    // something asks for its ArrayBuffer, as a DataView does: in Node 26 that
    // took 140 ns of the 290 ns that writing a Point of 60 bytes took, and
    // writing it as bytes took 140 ns in all. A vector of 100 tables of
    // scalars took 5-15% longer, which arrays of structs write faster anyway.
    declare private readonly _bytes: Uint8Array;
    /** The offset size, the width of offsets, lengths and header slots */
    declare private _size: OffsetSize;
    declare private readonly _headerSize: number;
    /** Where the next field goes */
    declare private _position: number;
    /** The start of the table being written, which its offsets count from */
    private _table = 0;
    /** The position of that table's first offset, after the root's header */
    declare private _slots: number;
    /* oxlint-disable typescript/prefer-readonly -- the string vector functions update these through stateOf() */
    /**
     * The vectors of strings that the sizer encoded into the string scratch,
     * which the writer copies, or `undefined` once it encodes every vector
     */
    declare private _scratch: ScratchVectors | undefined;
    /** Where the next vector that the sizer encoded lies in the scratch */
    declare private _strings: number;
    /** The number of the sizer's vectors that the writer copied */
    declare private _copied: number;
    /* oxlint-enable typescript/prefer-readonly */

    /**
     * Writes the header of a table of `fields` fields into `bytes`, which
     * must be as long as the table, as `TableSizer.writer()` makes them. They
     * needn't be zero: the writer writes every byte of the table, padding
     * included.
     *
     * @throws {RangeError} If `fields` isn't a non-negative integer, or
     * `bytes` are longer than the layout addresses.
     * @throws {BuildError} If the header alone is longer than the layout
     * addresses.
     */
    constructor(bytes: Uint8Array, fields: number, layout?: TableLayout);
    constructor(
        bytes: Uint8Array,
        fields: number,
        layout: Layout = DEFAULT_LAYOUT,
        checked?: typeof CHECKED
    ) {
        if (checked !== CHECKED) {
            assertWritable(bytes, fields, layout);
        }

        const size = layout.offsetSize();
        const headerSize = layout.headerSize();
        this._scratch = undefined;
        this._strings = 0;
        this._copied = 0;
        this._bytes = bytes;
        this._size = size;
        this._headerSize = headerSize;
        this._slots = headerSize;
        this._position = headerSize + fields * size;

        writeHeader(bytes, layout);
    }

    /**
     * Returns the table's bytes.
     *
     * @throws {BuildError} If the fields didn't fill the bytes, as when they
     * differ from those that the sizer counted.
     */
    bytes(): Uint8Array {
        if (this._position !== this._bytes.length) {
            throw notAsSized(this._position, this._bytes.length);
        }

        return this._bytes;
    }

    /**
     * Starts the fields of a nested table or vector item of `fields` fields,
     * after its parent's `setTable()` or `setVector()`.
     *
     * A headerless table whose offset type differs from its parent's takes
     * its own `offsetType`: its offsets, counts, lengths and item ends, and
     * those of the tables that start within it without an offset type of
     * their own, are then of that type. End it with
     * `endTableWithOffsetType(writer, parent)`, of `tafla/generated`, rather
     * than `endTable()`, which checks its length against its offset type and
     * gives the parent its own back. A `TableSizer` counts it between the
     * same two calls.
     *
     * @returns The parent's start, which `endTable()` takes back. With an
     * `offsetType`, the parent's start and offset size, which only
     * `endTableWithOffsetType()` takes back.
     * @throws {RangeError} If `fields` isn't a non-negative integer, or
     * `offsetType` isn't `'uint8'`, `'uint16'` or `'uint32'`.
     */
    startTable(fields: number, offsetType?: OffsetType): number {
        assertCount(fields);

        // A table of its parent's offset type, which is nearly every table,
        // pays one comparison for it
        let parent = this._table;
        if (offsetType !== undefined) {
            parent = parent * PARENT_SIZES + this._size;
            this._size = offsetSizeOf(offsetType);
        }
        this._table = this._position;
        this._slots = this._position;
        this._position += fields * this._size;

        return parent;
    }

    /** Ends the fields of the table that `startTable(fields)` started */
    endTable(parent: number): void {
        this._table = parent;
        // Only the root starts at 0, and only its offsets follow a header
        this._slots = parent === 0 ? this._headerSize : parent;
    }

    setInt8(index: number, value: number): void {
        this.#setScalar(index, value, storeInt8, SIZEOF_8);
    }

    setUint8(index: number, value: number): void {
        this.#setScalar(index, value, storeInt8, SIZEOF_8);
    }

    setInt16(index: number, value: number): void {
        this.#setScalar(index, value, storeInt16, SIZEOF_16);
    }

    setUint16(index: number, value: number): void {
        this.#setScalar(index, value, storeInt16, SIZEOF_16);
    }

    setInt32(index: number, value: number): void {
        this.#setScalar(index, value, storeInt32, SIZEOF_32);
    }

    setUint32(index: number, value: number): void {
        this.#setScalar(index, value, storeInt32, SIZEOF_32);
    }

    setInt64(index: number, value: bigint): void {
        this.#setScalar(index, value, storeInt64, SIZEOF_64);
    }

    setUint64(index: number, value: bigint): void {
        this.#setScalar(index, value, storeInt64, SIZEOF_64);
    }

    /**
     * Writes `value` rounded to the nearest float16, ties to even, as
     * `DataView.setFloat16()` rounds it: magnitudes from 65,520 round to
     * infinity, and every NaN is written as the quiet NaN 0x7e00
     */
    setFloat16(index: number, value: number): void {
        this.#setScalar(index, value, storeFloat16, SIZEOF_16);
    }

    setFloat32(index: number, value: number): void {
        this.#setScalar(index, value, storeFloat32, SIZEOF_32);
    }

    setFloat64(index: number, value: number): void {
        this.#setScalar(index, value, storeFloat64, SIZEOF_64);
    }

    // A scalar's room is checked, and its value converted and stored, before
    // its offset is written, so that one that doesn't fit, or a number for an
    // int64, writes nothing. One that doesn't fit throws before its value is
    // converted.
    /* @inline */
    #setScalar<T extends number | bigint>(
        index: number,
        value: T,
        store: (bytes: Uint8Array, offset: number, value: T) => void,
        size: ElementSize
    ): void {
        assertFits(this._bytes, this._position + size);
        store(this._bytes, this._position, value);
        setOffset(stateOf(this), index);
        this._position += size;
    }

    /**
     * The bytes that the writer writes the table into, from its start, which
     * the positions returned by the reservation functions refer to. These
     * are new bytes or the start of those that `TableSizer.writer(bytes)` took
     */
    target(): Uint8Array {
        return this._bytes;
    }
}

/**
 * Writes a table's header at the start of `bytes`: their length when the
 * layout is sized, and then the layout's version when it has one
 */
function writeHeader(bytes: Uint8Array, layout: Layout): void {
    const size = layout.offsetSize();
    const version = layout.version();

    let slot = 0;
    if (layout.isSized()) {
        setSlot(bytes, slot, size, bytes.length);
        slot += size;
    }

    if (version !== undefined) {
        setSlot(bytes, slot, size, version);
    }
}

/**
 * Returns bytes for a table of `fields` fields and `length` bytes. Writes
 * its header, including the version if any. New bytes start at zero. When
 * given a buffer, returns a view of its first `length` bytes and leaves
 * everything after the header as it was. The caller writes the offsets,
 * fields and any padding, including zeros in a reused buffer.
 *
 * A layout without header slots, as the code that tafla-gen generates for
 * most messages has, never calls `writeHeader()`, so V8 leaves it out of
 * the bytecode that it inlines into the generated serializers.
 *
 * @throws {RangeError} If `fields` isn't a non-negative integer, or
 * `length` exceeds the supplied buffer, before writing any bytes.
 * @throws {BuildError} If the header or the table exceeds the layout's
 * address space, before writing any bytes.
 */
export function newTableBytes(
    fields: number,
    layout: Layout,
    length: number,
    bytes?: Uint8Array
): Uint8Array {
    headerLength(fields, layout);
    assertAddressable(length, layout);

    const table =
        bytes === undefined
            ? new Uint8Array(length)
            : tableBytes(bytes, length);
    if (layout.headerSize() !== 0) {
        writeHeader(table, layout);
    }

    return table;
}

/**
 * Checks that a table of `length` bytes is no longer than offsets of the
 * layout's type address
 *
 * @throws {BuildError} If it's longer: past 255 bytes, 64 KiB or 4 GiB.
 */
function assertAddressable(length: number, layout: Layout): void {
    if (!(length <= layout.maxLength())) {
        throw tableLengthError(length, layout);
    }
}

/**
 * The error of a table too long for its offsets, which is checked once
 * every field is counted, so that it names no field
 */
function tableLengthError(length: number, layout: Layout): BuildError {
    return tooLongError(length, layout.offsetType());
}

/** The error of a table of `length` bytes, too long for its offset type */
function tooLongError(length: number, offsetType: OffsetType): BuildError {
    return new BuildError({ kind: 'too-long', length, offsetType });
}

/**
 * A writer of a table of `fields` fields into `bytes`, for `TableSizer` and
 * `TableBuilder`. Their constructors checked the fields against the layout,
 * and they checked the table's length as they counted it, so the writer's
 * constructor doesn't check them again. That saves about 15 ns a table: in
 * Node 27, `writer()` took 34 ns rather than 49 ns, and a generated record's
 * write 0.140 µs rather than 0.156 µs.
 */
export function newTableWriter(
    bytes: Uint8Array,
    fields: number,
    layout: Layout
): TableWriter {
    return new (TableWriter as CheckedTableWriter)(
        bytes,
        fields,
        layout,
        CHECKED
    );
}

/**
 * The view of the start of `bytes` that a table of `length` bytes is written
 * into
 *
 * @throws {RangeError} If the table is longer than `bytes`.
 */
function tableBytes(bytes: Uint8Array, length: number): Uint8Array {
    if (length > bytes.length) {
        throw new RangeError(
            `The table is ${length} bytes, longer than the ${bytes.length} bytes given`
        );
    }

    return bytes.subarray(0, length);
}

/**
 * Checks what `TableWriter`'s constructor takes from a caller outside the
 * package: the header, as `headerLength()` does, and the bytes' length
 * against the offset type
 */
function assertWritable(
    bytes: Uint8Array,
    fields: number,
    layout: Layout
): void {
    headerLength(fields, layout);

    if (!(bytes.length <= layout.maxLength())) {
        throw new RangeError(
            `A table of ${bytes.length} bytes is too long for ${layout.offsetType()} offsets`
        );
    }
}

/**
 * Checks that the table's bytes reach `end`, before a field writes up to it.
 * An array's elements are written through a view of the bytes' buffer, which
 * would write past bytes that are only part of it.
 *
 * @throws {RangeError} If they don't.
 */
function assertFits(bytes: Uint8Array, end: number): void {
    if (!(end <= bytes.length)) {
        throw tooLong(bytes, end);
    }
}

function tooLong(bytes: Uint8Array, end: number): RangeError {
    return new RangeError(
        `The fields need ${end} bytes, more than the table's ${bytes.length}`
    );
}

/**
 * The number of structs of `size` bytes in `byteLength` bytes
 *
 * @throws {RangeError} If `size` isn't a positive integer, or the bytes
 * aren't a whole number of structs.
 */
export function structCount(byteLength: number, size: number): number {
    if (!(Number.isInteger(size) && size > 0 && byteLength % size === 0)) {
        throw structsError(byteLength, size);
    }

    return byteLength / size;
}

/**
 * The error that `structCount()` throws: a `RangeError` for a size that no
 * struct has, and a `BuildError` for bytes that aren't a whole number of
 * structs, which a size of 0 never divides
 */
function structsError(byteLength: number, size: number): RangeError {
    if (size !== 0) {
        assertStructSize(size);
    }

    return new BuildError({
        kind: 'not-whole-structs',
        length: byteLength,
        size
    });
}

/**
 * Checks the size of each struct of an array, which no bytes are a whole
 * number of when it's 0. Any count of such structs is 0 bytes, which is the
 * error's length.
 *
 * @throws {BuildError} If it's 0.
 * @throws {RangeError} If it isn't a non-negative integer.
 */
function assertStructArraySize(size: number): void {
    if (!(Number.isInteger(size) && size > 0)) {
        throw structsError(0, size);
    }
}

function notAsSized(written: number, length: number): BuildError {
    return new BuildError({ kind: 'not-as-sized', written, length });
}

// Keep the fields private in the declarations so a subclass can't
// redeclare them. Only this module's bulk operations share access.
// Use dot accesses throughout so a bundler can rename the fields.
interface SizerState {
    _position: TableSizer['_position'];
    _size: TableSizer['_size'];
    _table: TableSizer['_table'];
    _scratch: TableSizer['_scratch'];
    _strings: TableSizer['_strings'];
}

interface WriterState extends SizerState {
    _bytes: TableWriter['_bytes'];
    _headerSize: TableWriter['_headerSize'];
    _slots: TableWriter['_slots'];
    _copied: TableWriter['_copied'];
}

function stateOf(writer: TableWriter): WriterState;
function stateOf(writer: TableSizer | TableWriter): SizerState;
function stateOf(writer: TableSizer | TableWriter): SizerState {
    return writer as unknown as SizerState;
}

/* oxlint-disable eslint/no-underscore-dangle -- access to the state of this module's two classes */

/** Writes the field's offset from the start of its table. */
function setOffset(state: WriterState, index: number): void {
    const size = state._size;
    setSlot(
        state._bytes,
        state._slots + index * size,
        size,
        state._position - state._table
    );
}

/** Writes an offset, length or count in the current table's offset type. */
function setLength(state: WriterState, position: number, value: number): void {
    setSlot(state._bytes, position, state._size, value);
}

/**
 * Writes `length` bytes of zero padding at the position, and moves past
 * them. The bytes needn't be new, so their padding is written rather
 * than left as it was.
 *
 * Calling `fill()` even for zero bytes took a fifth of the time to write
 * a vector of 100 scalar tables in Node 27 and d8. Keep the loop separate
 * so V8 can inline the zero-length check. For gaps of one to seven bytes
 * the loop is faster. On Node 26, restoring `fill()` made a 100-item
 * SeriesList take 16% longer to write. Copying cached zeros between
 * items made an AlignedSeriesList of the same size take 10% longer.
 */
function pad(state: WriterState, length: number): void {
    if (length !== 0) {
        writePadding(state, length);
    }
}

function writePadding(state: WriterState, length: number): void {
    const start = state._position;
    const end = start + length;
    for (let i = start; i < end; i++) {
        state._bytes[i] = 0;
    }
    state._position = end;
}

/**
 * Ends the fields of a nested table that `startTable(fields, offsetType)`
 * started with its own offset type, on a `TableSizer` or a `TableWriter`,
 * and gives the parent its offset type back. Call it where `endTable()`
 * would end the table: after its last field, and before a vector's
 * `setItemEnd()`.
 *
 * It's a function rather than an argument of `endTable()`, where even an
 * optional one made V8 inline fewer setters into the writes of vectors whose
 * items have their parent's offset type.
 *
 * @param parent - What that `startTable()` returned.
 * @throws {BuildError} Of kind `'too-long'` if the table is longer than its
 * offset type addresses: past 255 bytes, 64 KiB or 4 GiB.
 */
export function endTableWithOffsetType(
    writer: TableSizer | TableWriter,
    parent: number
): void {
    const state = stateOf(writer);
    const size = state._size;
    const length = state._position - state._table;
    if (!(length <= maxLength(size))) {
        throw tooLongError(length, offsetTypeOf(size));
    }

    // The low three bits, of a token that may be past 2^32
    const parentSize = (parent & (PARENT_SIZES - 1)) as OffsetSize;
    writer.endTable((parent - parentSize) / PARENT_SIZES);
    state._size = parentSize;
}

/**
 * Writes the offset and count of vector field `index`, of `count` tables, as
 * `setVector()` does, for a vector whose items each start at a
 * multiple of `alignment` from the table's start, so that a reader borrows
 * their typed arrays in place. `alignment` is the items' own: the largest
 * element size of the arrays that they and the tables nested in them hold.
 *
 * The padding of the first item lies before the vector's count, so that the
 * item still follows the ends, where readers look for it. Each item then
 * ends with {@link setItemEndAligned}, which pads before the next one. An
 * empty vector takes no padding.
 *
 * The sizer takes no call of its own for it: add the vector with
 * `addVector(sizer, count)` and call `addTable(sizer, alignment)` before
 * each item's `startTable()`, the first included. The sizer pads the
 * first item after the count and the ends. The writer puts the same
 * number of bytes before them.
 *
 * @returns The vector's position, which `setItemEndAligned()` takes.
 * @throws {RangeError} If `count` isn't a non-negative integer, `alignment`
 * isn't 1, 2, 4 or 8, or the padding, the count and the ends don't fit, in
 * which case none of them is written.
 */
export function setVectorAligned(
    writer: TableWriter,
    index: number,
    count: number,
    alignment: ElementSize
): number {
    return startVector(writer, index, count, alignment);
}

/**
 * Writes the end of item `item` of a vector that {@link setVectorAligned}
 * started, as `setItemEnd()` does, after the padding that the
 * next item needs, which the end includes. The last item takes none, so the
 * vector ends where its last item does.
 *
 * @param count - The count that `setVectorAligned()` took.
 * @param alignment - The alignment that `setVectorAligned()` took.
 * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8, or the padding
 * doesn't fit, before any of it is written.
 */
export function setItemEndAligned(
    writer: TableWriter,
    vector: number,
    item: number,
    count: number,
    alignment: ElementSize
): void {
    const state = stateOf(writer);
    assertAlignment(alignment);
    if (item + 1 < count) {
        const length = padding(state._position - state._table, alignment);
        assertFits(state._bytes, state._position + length);
        pad(state, length);
    }

    setItemEnd(writer, vector, item);
}

/**
 * Returns a writer of the table into new bytes, as `writer()` does, that
 * copies the vectors of strings that a sizer of `withStringScratch()`
 * encoded into the string scratch, while the scratch holds them, rather
 * than encoding them again. `writer()` leaves this out, so that the code
 * that tafla-gen generates for a message without vectors of strings
 * inlines less bytecode.
 *
 * It's for the code that tafla-gen generates, and may change with it.
 *
 * @throws {BuildError} As `writer()` does: if the table is too long for
 * its offset type.
 */
export function stringScratchWriter(sizer: TableSizer): TableWriter {
    const writer = sizer.writer();
    const scratch = stateOf(sizer)._scratch;
    if (scratch != null) {
        const state = stateOf(writer);
        state._scratch = scratch;
        state._strings = scratch.start();
    }

    return writer;
}

/**
 * Returns a sizer of a table of `fields` fields in `layout`, as the
 * constructor does, that encodes each vector of strings added to it,
 * the table's own and those of the tables nested in it, into the string
 * scratch of take `take`, one after another from `position`, as they lie
 * in the table, until one may need more room than the scratch keeps: it
 * and the vectors after it are counted. Strings are counted, as they are
 * without the scratch.
 *
 * The writers that `stringScratchWriter()` returns copy the vectors
 * that it encoded, rather than encoding them again, unless the scratch
 * was taken since, and those of `writer()` encode them. Each
 * `setStringVector()` copies the next vector that the sizer encoded when
 * it's given the same array, which the sizer added, and otherwise
 * encodes it and every vector after it, so the table holds the vectors
 * that the writer is given. An array changed between the passes is
 * written as the sizer encoded it.
 *
 * `take` must be the caller's, from `takeStringScratch()`, and given to
 * no other sizer. A take of 0, or a `position` that isn't a non-negative
 * integer, leaves the sizer counting every vector, as the constructor's
 * does, and so does a take that's no longer the scratch's, from the
 * vector at which it was taken since. The sizer asks whether it holds
 * the scratch before each vector, so a getter of the fields, run between
 * two vectors, may take it. It doesn't ask between the strings of a
 * vector: an array whose elements are getters that take the scratch, as
 * generated code never gives it, may have the sizer encode its strings
 * over those of the sizer that took it.
 *
 * It's for the code that tafla-gen generates, which encodes a message's
 * strings once, and may change with it.
 *
 * @throws {RangeError} As the constructor does: if `fields` isn't a
 * non-negative integer.
 * @throws {BuildError} As the constructor does: if the header alone is
 * longer than the layout addresses.
 */
export function withStringScratch(
    fields: number,
    layout: Layout,
    take: number,
    position: number
): TableSizer {
    const sizer = newTableSizer(fields, layout);
    const state = stateOf(sizer);
    // `>>> 0` keeps a non-negative integer of up to 32 bits as it is
    if (take !== 0 && position >>> 0 === position) {
        state._scratch = new ScratchVectors(take, position);
        state._strings = position;
    }

    return sizer;
}

/** Adds a string, as UTF-8 with lone surrogates replaced by U+FFFD */
export function addString(sizer: TableSizer, string: string): void {
    const state = stateOf(sizer);
    state._position += stringBytes(string, state._size);
}

/**
 * Adds a struct of `size` bytes, which may be 0
 *
 * @throws {RangeError} If `size` isn't a non-negative integer.
 */
export function addStruct(sizer: TableSizer, size: number): void {
    const state = stateOf(sizer);
    if (!(Number.isSafeInteger(size) && size >= 0)) {
        throw new RangeError(
            `A struct's size must be a non-negative integer, not ${size}`
        );
    }

    state._position += size;
}

/**
 * Adds `count` structs of `size` bytes, padded so that they start at a
 * multiple of `alignment` from the start of the table
 *
 * @throws {RangeError} If `count` isn't a non-negative integer, `size` a
 * positive one, or `alignment` 1, 2, 4 or 8.
 * @throws {BuildError} If `size` is 0, which no bytes of structs are a
 * whole number of.
 */
export function addStructArray(
    sizer: TableSizer,
    count: number,
    size: number,
    alignment: ElementSize
): void {
    const state = stateOf(sizer);
    assertStructArraySize(size);
    assertAlignment(alignment);
    assertCount(count);

    state._position += arrayBytes(
        state._position - state._table,
        state._size,
        count * size,
        alignment
    );
}

/**
 * Adds a nested table, padded to start at a multiple of `alignment`,
 * whose fields then follow between `startTable()` and `endTable()`
 *
 * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8.
 */
export function addTable(sizer: TableSizer, alignment: ElementSize): void {
    const state = stateOf(sizer);
    assertAlignment(alignment);
    state._position += padding(state._position - state._table, alignment);
}

/**
 * Adds a vector of `count` tables, whose fields then follow, each
 * between `startTable()` and `endTable()`
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addVector(sizer: TableSizer, count: number): void {
    const state = stateOf(sizer);
    assertCount(count);
    state._position += vectorBytes(count, state._size);
}

/**
 * Adds a vector of strings: its count, the end of each string, and each
 * string as UTF-8, with lone surrogates replaced by U+FFFD
 */
export function addStringVector(
    sizer: TableSizer,
    strings: readonly string[]
): void {
    const state = stateOf(sizer);
    state._position +=
        state._strings < 0
            ? stringVectorBytes(strings, state._size)
            : encodeStringVector(state, strings);
}

/**
 * Adds a run of strings, fields that follow one another, which were
 * encoded already, as `encodeScratchString()` encodes them: `byteLength`
 * bytes of each string's count and UTF-8. The writer's
 * `reserveStringRun()` then moves past them, and the writer's caller
 * writes them, and each string's offset. It takes the place of each
 * string's `addString()`, which would count its UTF-8.
 *
 * It's for the code that tafla-gen generates, which encodes a message's
 * strings once, and may change with it.
 *
 * @returns The run's position in the writer's `target()`.
 */
export function addStringRun(sizer: TableSizer, byteLength: number): number {
    const state = stateOf(sizer);
    const start = state._position;
    state._position = start + byteLength;

    return start;
}

/**
 * Adds `count` nested tables of `byteLength` bytes each, whose fields'
 * sizes the schema fixes, which the writer's caller writes whole: a
 * field's table, after `addTable()`, or a vector's items, after
 * `addVector()`. It takes the place of each table's `startTable()`,
 * adders and `endTable()`.
 *
 * It's for the code that tafla-gen generates, which knows each such
 * table's length, and may change with it.
 */
export function addTableBytes(
    sizer: TableSizer,
    count: number,
    byteLength: number
): void {
    const state = stateOf(sizer);
    state._position += count * byteLength;
}

/**
 * Encodes `strings` into the string scratch, as `addStringVector()` does
 * after `withStringScratch()`, and returns their bytes. Once the scratch
 * was taken since, as by a getter that serialized another message, the
 * sizer counts them, and the vectors after them, rather than write over
 * the strings of whoever took it.
 */
function encodeStringVector(
    state: SizerState,
    strings: readonly string[]
): number {
    const start = state._strings;
    const scratch = state._scratch;
    if (scratch != null && holdsScratchStrings(scratch.take())) {
        const end = encodeScratchStringVector(start, strings, state._size);
        if (end >= 0) {
            scratch.add(strings);
            state._strings = end;
            return end - start;
        }
    }

    // The vectors added from now on are counted
    state._strings = -1;
    return stringVectorBytes(strings, state._size);
}

// Specialize the element width and alignment together in write-arrays.ts.
/** @internal */
/* @inline */
export function addTypedArray(
    sizer: TableSizer,
    count: number,
    size: ElementSize
): void {
    const state = stateOf(sizer);
    assertCount(count);

    state._position += arrayBytes(
        state._position - state._table,
        state._size,
        count * size,
        size
    );
}

/**
 * Returns a writer of a table of `fields` fields in `layout` that writes
 * forward into the start of `bytes`, without a sizer: each string is
 * encoded once, straight into the table. `finishTable()` then writes the
 * header, once the table's length is known, and returns the table.
 *
 * The caller makes sure that the table fits, before it writes any byte:
 * `bytes` must have room for the most bytes that its fields can take,
 * and that room must be no longer than the layout addresses, so that
 * the writer never runs out of bytes, and the table's offsets never out
 * of range. The bytes past the table are left as they were.
 *
 * The generated serializer computes that room from the fields' lengths.
 * This function can change with the generator.
 *
 * @throws {RangeError} As `TableSizer`'s constructor throws: if `fields`
 * isn't a non-negative integer.
 * @throws {BuildError} As it throws too: if the header alone is longer
 * than the layout addresses.
 */
export function forwardWriter(
    bytes: Uint8Array,
    fields: number,
    layout: Layout
): TableWriter {
    headerLength(fields, layout);

    // The header that the constructor writes, of the bytes' length, is
    // written again by finishTable()
    return newTableWriter(bytes, fields, layout);
}

/**
 * Ends a table that a writer from `forwardWriter()` wrote: writes the header of
 * `layout`, the layout that the writer was created with, for the
 * table's length, which is where its last field ended, and returns the
 * view of the bytes that holds the table.
 *
 * @throws {BuildError} Of kind `'not-as-sized'` if the fields ended past
 * the bytes, as when they changed after their room was added up: a
 * nested table's offsets and padding are written without a check, so
 * that their writes past the end are dropped, and the table's view
 * would be cut short at the end of the bytes. And as
 * `TableSizer.writer()` throws: if the table is too long for the
 * layout's offset type.
 */
export function finishTable(writer: TableWriter, layout: Layout): Uint8Array {
    const state = stateOf(writer);
    const length = state._position;
    if (!(length <= state._bytes.length)) {
        throw notAsSized(length, state._bytes.length);
    }
    assertAddressable(length, layout);

    const table = state._bytes.subarray(0, length);
    if (state._headerSize !== 0) {
        writeHeader(table, layout);
    }

    return table;
}

// Specialize the array setters in write-arrays.ts so the length loads and
// calls to the element writers each see just one element type.
/** @internal */
/* @inline */
export function setArray<T extends number | bigint>(
    writer: TableWriter,
    index: number,
    values: ArrayLike<T>,
    write: (
        bytes: Uint8Array,
        position: number,
        values: ArrayLike<T>,
        count: number
    ) => void,
    elementSize: ElementSize
): void {
    const state = stateOf(writer);
    const count = values.length;
    const elements = arrayElements(state, count, elementSize, elementSize);

    write(state._bytes, elements, values, count);
    endArray(state, index, count, elements, count * elementSize);
}

/**
 * Writes an array of bools as a `uint8` array, 1 for each true value and
 * 0 for each false one. A loop writes them, since a `Uint8Array`'s
 * `set()` took 14 µs to convert 1,000 bools, where the loop took 1.2 µs,
 * in Node 26.
 */
export function setBoolArray(
    writer: TableWriter,
    index: number,
    values: ArrayLike<boolean>
): void {
    const state = stateOf(writer);
    const count = values.length;
    const elements = arrayElements(state, count, SIZEOF_8, SIZEOF_8);

    const bytes = state._bytes;
    for (let i = 0; i < count; i++) {
        bytes[elements + i] = values[i] ? 1 : 0;
    }
    endArray(state, index, count, elements, count);
}

/** Writes `string` as UTF-8, with lone surrogates replaced by U+FFFD */
export function setString(
    writer: TableWriter,
    index: number,
    string: string
): void {
    const state = stateOf(writer);
    // Its UTF-8 length is known once it's written, so a string that
    // doesn't fit throws before its offset and length are written
    const start = state._position + state._size;
    assertFits(state._bytes, start);
    const length = encodeInto(string, state._bytes, start);
    setOffset(state, index);
    setLength(state, state._position, length);
    state._position = start + length;
}

/**
 * Writes a struct field from its bytes: its scalars, little-endian, one
 * after another, without padding
 */
export function setStruct(
    writer: TableWriter,
    index: number,
    bytes: Uint8Array
): void {
    const state = stateOf(writer);
    assertFits(state._bytes, state._position + bytes.length);
    setOffset(state, index);

    state._bytes.set(bytes, state._position);
    state._position += bytes.length;
}

/**
 * Writes an array of structs of `size` bytes each, from their bytes one
 * after another, padded so that they start at a multiple of `alignment`
 * from the start of the table
 *
 * @throws {RangeError} If `size` isn't a positive integer, `bytes` aren't
 * a whole number of structs, or `alignment` isn't 1, 2, 4 or 8.
 */
export function setStructArray(
    writer: TableWriter,
    index: number,
    bytes: Uint8Array,
    size: number,
    alignment: ElementSize
): void {
    const state = stateOf(writer);
    const count = structCount(bytes.length, size);
    assertAlignment(alignment);
    const elements = arrayElements(state, count, size, alignment);

    state._bytes.set(bytes, elements);
    endArray(state, index, count, elements, bytes.length);
}

/**
 * Writes field `index` as absent: an offset of 0 and no value, which a
 * reader finds by comparing the field's offset, from
 * `TableReader.rootOffset()`, with 0, or one from `fieldOffset()` with
 * the nested table's position, before it reads the field. The sizer adds
 * nothing for it. Only a format whose readers make that check for the
 * field, such as code generated from a schema that declares it optional,
 * can leave it out.
 */
export function setAbsent(writer: TableWriter, index: number): void {
    const state = stateOf(writer);
    setLength(state, state._slots + index * state._size, 0);
}

/**
 * Writes the offset of a nested table, padded to start at a multiple of
 * `alignment`, whose fields then follow between `startTable()` and
 * `endTable()`
 *
 * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8.
 */
export function setTable(
    writer: TableWriter,
    index: number,
    alignment: ElementSize
): void {
    const state = stateOf(writer);
    assertAlignment(alignment);
    pad(state, padding(state._position - state._table, alignment));
    setOffset(state, index);
}

/**
 * Writes the offset and count of a vector of `count` tables, whose items
 * then follow, each between `startTable()` and `endTable()` and then
 * `setItemEnd()`.
 *
 * @returns The vector's position, which `setItemEnd()` takes.
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function setVector(
    writer: TableWriter,
    index: number,
    count: number
): number {
    return startVector(writer, index, count, SIZEOF_8);
}

// Keep `vector += length` inside the `alignment !== 1` branch. Inlining
// then removes all padding work from setVector(), which passes 1.
/* @inline */
function startVector(
    writer: TableWriter,
    index: number,
    count: number,
    alignment: ElementSize
): number {
    const state = stateOf(writer);
    assertCount(count);

    let vector = state._position;
    const slots = vectorBytes(count, state._size);
    let length = 0;
    if (alignment !== 1) {
        length = vectorPadding(state, count, slots, alignment);
        vector += length;
    }

    // Check the whole reservation before writing even the padding.
    const end = vector + slots;
    assertFits(state._bytes, end);
    if (length !== 0) {
        writePadding(state, length);
    }

    setOffset(state, index);
    setLength(state, vector, count);
    state._position = end;

    return vector;
}

function vectorPadding(
    state: WriterState,
    count: number,
    slots: number,
    alignment: ElementSize
): number {
    assertAlignment(alignment);
    return count === 0
        ? 0
        : padding(state._position - state._table + slots, alignment);
}

/** Writes the end of item `item` of the vector, which was just written */
export function setItemEnd(
    writer: TableWriter,
    vector: number,
    item: number
): void {
    const state = stateOf(writer);
    setLength(
        state,
        vector + (item + 1) * state._size,
        state._position - vector
    );
}

/**
 * Writes a vector of strings: its count, the end of each string from the
 * vector's position, and then each string as UTF-8, one after another,
 * with lone surrogates replaced by U+FFFD.
 *
 * A string's UTF-8 length is known once it's written, so a vector that
 * doesn't fit throws before its offset and count are written, and has
 * then written the strings that fit, and their ends, after the position.
 *
 * The writer that `stringScratchWriter()` returns, of a sizer that
 * `withStringScratch()` made, copies the next vector that the
 * sizer encoded into the string scratch, while the scratch holds it, if
 * `strings` is the array that the sizer was given.
 */
export function setStringVector(
    writer: TableWriter,
    index: number,
    strings: readonly string[]
): void {
    const state = stateOf(writer);
    const size = state._size;
    const scratch = state._scratch;
    if (scratch != null && copyStringVector(state, scratch, index, strings)) {
        return;
    }

    const count = strings.length;

    const bytes = state._bytes;
    const vector = state._position;
    let position = vector + vectorBytes(count, size);
    assertFits(bytes, position);

    for (let i = 0; i < count; i++) {
        position += encodeInto(strings[i], bytes, position);
        setSlot(bytes, vector + (i + 1) * size, size, position - vector);
    }

    setOffset(state, index);
    setLength(state, vector, count);
    state._position = position;
}

// The writer's caller writes the fields that the next four reserve
// into target() at the position that each returns, as the code that
// tafla-gen generates writes them: strings that it encoded already,
// and fields whose sizes the schema fixes, at positions that it works
// out. They may change with the generator.

/**
 * Reserves a run of strings of `byteLength` bytes, the fields that the
 * sizer's `addStringRun()` added, and returns its position in
 * `target()`. The caller writes the run there, each string's count and
 * UTF-8, as it lies in the string scratch, and each string's offset
 * from the table's start in the field's slot, at any time before
 * `bytes()`. It takes the place of each string's `setString()`, which
 * would encode it.
 *
 * @throws {RangeError} If the run doesn't fit, without moving.
 */
export function reserveStringRun(
    writer: TableWriter,
    byteLength: number
): number {
    return reserveBytes(writer, byteLength);
}

/* @inline */
function reserveBytes(writer: TableWriter, byteLength: number): number {
    const state = stateOf(writer);
    const start = state._position;
    assertFits(state._bytes, start + byteLength);
    state._position = start + byteLength;

    return start;
}

/**
 * Reserves a nested table of `byteLength` bytes, which the sizer's
 * `addTableBytes()` added, after its parent's `setTable()`, and returns
 * its position in `target()`. The caller writes it whole there: its
 * offsets, and its fields at them. It takes the place of the table's
 * `startTable()`, setters and `endTable()`.
 *
 * @throws {RangeError} If the table doesn't fit, without moving.
 */
export function reserveTableBytes(
    writer: TableWriter,
    byteLength: number
): number {
    return reserveBytes(writer, byteLength);
}

/**
 * Writes the offset and count of field `index`, a vector of `count`
 * tables of `byteLength` bytes each, which the sizer's `addVector()` and
 * `addTableBytes()` added, and the end of each, and returns the position
 * of the first in `target()`. The caller writes each whole, one after
 * another from there. It takes the place of each item's `startTable()`,
 * setters, `endTable()` and `setItemEnd()`.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer, or the
 * vector doesn't fit, without writing any of it.
 */
export function reserveTableVector(
    writer: TableWriter,
    index: number,
    count: number,
    byteLength: number
): number {
    const state = stateOf(writer);
    assertCount(count);
    const size = state._size;
    const vector = state._position;
    const items = vector + vectorBytes(count, size);
    assertFits(state._bytes, items + count * byteLength);
    setOffset(state, index);

    setLength(state, vector, count);
    let end = vectorBytes(count, size);
    for (let item = 1; item <= count; item++) {
        end += byteLength;
        setLength(state, vector + item * size, end);
    }
    state._position = items + count * byteLength;

    return items;
}

/**
 * Writes the offset and count of field `index`, an array of `count`
 * structs of `size` bytes each, padded so that they start at a multiple
 * of `alignment` from the start of the table, and returns their position
 * in `target()`. The caller writes each struct's scalars there,
 * little-endian, one struct after another, rather than collecting their
 * bytes for `setStructArray()`.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer, `size` a
 * positive one, `alignment` 1, 2, 4 or 8, or the array doesn't fit,
 * without writing any of it.
 * @throws {BuildError} If `size` is 0, which no bytes of structs are a
 * whole number of.
 */
export function reserveStructArray(
    writer: TableWriter,
    index: number,
    count: number,
    size: number,
    alignment: ElementSize
): number {
    assertCount(count);
    assertStructArraySize(size);
    assertAlignment(alignment);
    const state = stateOf(writer);
    const elements = arrayElements(state, count, size, alignment);

    endArray(state, index, count, elements, count * size);

    return elements;
}

/**
 * Writes a table that was written already, from its bytes as they are,
 * in place of the fields that `startTable()` and `endTable()` would
 * enclose: after its parent's `setTable()`, or as a vector item before
 * its `setItemEnd()`. `TableBuilder` copies the tables that it can't
 * write in place with it: tables nested as bytes, builders that were
 * written already, and builders whose layout has a header or another
 * offset type. Generated code writes every nested table in place, so
 * it's internal to the package.
 *
 * @throws {RangeError} If the bytes don't fit, without writing any of
 * them.
 * @internal
 */
export function copyTable(writer: TableWriter, table: Uint8Array): void {
    const state = stateOf(writer);
    assertFits(state._bytes, state._position + table.length);

    state._bytes.set(table, state._position);
    state._position += table.length;
}

/**
 * Reserves field `index`, a scalar of `size` bytes, as a setter does
 * before it stores its value: it throws a `RangeError` if the scalar
 * doesn't fit, and otherwise writes its offset, moves past it, and
 * returns its position in `target()`, where `TableBuilder` then stores it
 * with the setter's store. Each is a function that inlines little, so
 * that TurboFan inlines the builder's scalars whole. Internal to the
 * package, as {@link copyTable} is.
 *
 * @internal
 */
export function reserveScalar(
    writer: TableWriter,
    index: number,
    size: ElementSize
): number {
    const state = stateOf(writer);
    const bytes = state._bytes;
    const position = state._position;
    assertFits(bytes, position + size);

    const offsetSize = state._size;
    setSlot(
        bytes,
        state._slots + index * offsetSize,
        offsetSize,
        position - state._table
    );
    state._position = position + size;

    return position;
}

/**
 * Where an array's elements go, after the padding that aligns them and
 * its count, once its count and its elements fit. It writes nothing, so
 * that elements that throw leave the writer where it was.
 */
function arrayElements(
    state: WriterState,
    count: number,
    elementSize: number,
    alignment: ElementSize
): number {
    const start = state._position + state._size;
    const elements = start + padding(start - state._table, alignment);
    assertFits(state._bytes, elements + count * elementSize);

    return elements;
}

/**
 * Writes the offset and count of an array whose elements were written
 * at `elements`, and moves past them
 */
function endArray(
    state: WriterState,
    index: number,
    count: number,
    elements: number,
    byteLength: number
): void {
    // The count lies immediately before the elements. Write it at that
    // known position without reloading the writer's position after padding.
    const position = elements - state._size;
    // Keep the usual, already aligned case free of a call to pad().
    // V8 doesn't always inline it in a document with several arrays.
    if (state._position !== position) {
        writePadding(state, position - state._position);
    }

    setOffset(state, index);
    setSlot(state._bytes, position, state._size, count);
    state._position = elements + byteLength;
}

/**
 * Writes field `index`, the vector of strings that the sizer encoded
 * next into the string scratch, by copying it, if the scratch still
 * holds the vectors that the sizer encoded, and `strings` is the array
 * that the sizer encoded. Once either isn't so, the writer encodes every
 * vector, since the vectors after it may no longer be those that the
 * sizer encoded next, as when a getter returned a vector that may be
 * left out for one pass and not the other.
 *
 * @returns Whether it copied the vector.
 * @throws {RangeError} If it doesn't fit, before it's written.
 */
function copyStringVector(
    state: WriterState,
    scratch: ScratchVectors,
    index: number,
    strings: readonly string[]
): boolean {
    const copied = state._copied;
    if (
        !holdsScratchStrings(scratch.take()) ||
        !scratch.isArray(copied, strings)
    ) {
        state._scratch = undefined;
        return false;
    }

    const start = state._strings;
    const end = scratchStringVectorEnd(start, state._size);
    const position = state._position;
    assertFits(state._bytes, position + end - start);
    setOffset(state, index);

    copyScratchStrings(start, end, state._bytes, position);
    state._strings = end;
    state._copied = copied + 1;
    state._position = position + end - start;
    return true;
}
/* oxlint-enable eslint/no-underscore-dangle */
