import {
    IS_LITTLE_ENDIAN,
    SIZEOF_8,
    SIZEOF_16,
    SIZEOF_32,
    SIZEOF_64
} from './constants.ts';
import { decodeShortAscii, decodeShortUtf8, decodeString } from './encoding.ts';
import { byteOrderSwapped } from './endianness.ts';
import { outOfRange, DecodeError } from './errors.ts';
import { DEFAULT_LAYOUT, type Layout, type TableLayout } from './layout.ts';
import { getSlot } from './scalars.ts';
import type {
    ElementSize,
    OffsetSize,
    TypedArray,
    TypedArrayConstructor
} from './types.ts';

type ScalarGetter = Extract<keyof DataView, `get${string}`>;

interface ArrayView<T extends TypedArray> extends TypedArrayConstructor {
    new (buffer: ArrayBufferLike, byteOffset?: number, length?: number): T;
}

/**
 * Reads a table within the supplied byte slice, in the table layout it was
 * created with, whose multi-byte values are little-endian. Array reads may
 * share the slice's storage when aligned; unaligned reads return a copy. On a
 * big-endian host, arrays of multi-byte elements are always copies, converted
 * to the host's byte order.
 *
 * Every read checks that it stays within the slice, even when the backing
 * allocation has more bytes, and throws a {@link DecodeError} otherwise.
 * Once the slice's buffer is detached, every read throws one, and so does
 * every read of a slice of fixed length once its resizable buffer has shrunk
 * below it. A slice made over a resizable buffer without a length tracks the
 * buffer's length: once the buffer is resized, a read returns what the bytes
 * then hold or throws a `DecodeError`, and never reads outside them.
 *
 * Tables are written with `TableBuilder`, whose `finalize()` returns a reader
 * of its table, or with `TableSizer` and `TableWriter`.
 */
export class TableReader {
    declare private readonly _bytes: Uint8Array;
    declare private readonly _view: DataView;

    declare private readonly _layout: Layout;

    // The layout's values that rootOffset() reads for every field of the root.
    // Reading the header size through the layout instead took a generated
    // record's fields() past V8's inlining budget, and reading open records
    // again took 3 to 6% longer in Node 24 and 27.

    /** The offset size, the width of offsets, lengths and header slots */
    declare private readonly _size: OffsetSize;
    /** The byte length of the header slots before the root's field offsets */
    declare private readonly _headerSize: number;

    /** @throws {DecodeError} If the buffer is already detached. */
    constructor(bytes: Uint8Array, layout?: TableLayout);
    constructor(bytes: Uint8Array, layout: Layout = DEFAULT_LAYOUT) {
        this._bytes = bytes;
        this._view = readerView(bytes);

        this._layout = layout;
        this._size = layout.offsetSize();
        this._headerSize = layout.headerSize();
    }

    bytes(): Uint8Array {
        return this._bytes;
    }

    /** The width of this reader's offsets, counts and item ends, in bytes. */
    offsetSize(): OffsetSize {
        return this._size;
    }

    /**
     * Returns the table's length: the one its header holds when the layout
     * is sized, and otherwise the length of the bytes.
     *
     * @throws {DecodeError} If the layout is sized and the bytes are too
     * short to hold the length.
     */
    size(): number {
        return this._layout.isSized() ? this.readSize(0) : this._bytes.length;
    }

    /**
     * Returns the version that the table's header carries after its length.
     * It's as wide as the header's other slots.
     *
     * @throws {TypeError} If the reader's layout isn't versioned.
     */
    version(): number {
        if (!this._layout.isVersioned()) {
            throw new TypeError('The table has no version');
        }

        return this.readSize(this._layout.isSized() ? this._size : 0);
    }

    /** Returns the position of field `index` of the root table */
    rootOffset(index: number): number {
        // Use the smaller scalar getter for the usual width. Calling
        // readSize() for every width cost 8% on a sum of 100 items in
        // Node 26. Even a lookup before the loop affects which getters
        // fit in V8's inlining budget.
        const size = this._size;
        const position = this._headerSize + index * size;
        return size === SIZEOF_32
            ? this.getUint32(position)
            : this.readSize(position);
    }

    /**
     * Returns the position of field `index` of a nested table, which has no
     * header and stores its field offsets from its own start.
     *
     * @param tablePosition - The nested table's position, which is the
     * offset of the field that holds it.
     */
    fieldOffset(tablePosition: number, index: number): number {
        // Reads the offset as readSize() does, without a call of its own,
        // which leaves more of V8's inlining budget to the getters that call
        // it: see getVectorItemOffset()
        const size = this._size;
        const view = this._view;
        const position = tablePosition + index * size;
        try {
            return (
                tablePosition +
                (size === SIZEOF_32
                    ? view.getUint32(position, true)
                    : readNarrowSize(this._view, position, size))
            );
        } catch {
            throw readError(position, size, this._bytes);
        }
    }

    // The scalar getters let the DataView check the range, which is free,
    // and rethrow its error. A check of their own made reading 27,028 floats
    // one at a time 2.7 times slower in d8 and Node. They build the error in
    // readError(), out of their bytecode, which V8 inlines while it's small:
    // see getVectorItemOffset().

    getInt8(position: number): number {
        return this.#readScalar(position, 'getInt8', SIZEOF_8);
    }

    getUint8(position: number): number {
        return this.#readScalar(position, 'getUint8', SIZEOF_8);
    }

    getInt16(position: number): number {
        return this.#readScalar(position, 'getInt16', SIZEOF_16);
    }

    getUint16(position: number): number {
        return this.#readScalar(position, 'getUint16', SIZEOF_16);
    }

    getInt32(position: number): number {
        return this.#readScalar(position, 'getInt32', SIZEOF_32);
    }

    getUint32(position: number): number {
        return this.#readScalar(position, 'getUint32', SIZEOF_32);
    }

    getInt64(position: number): bigint {
        return this.#readScalar(position, 'getBigInt64', SIZEOF_64);
    }

    getUint64(position: number): bigint {
        return this.#readScalar(position, 'getBigUint64', SIZEOF_64);
    }

    /**
     * Reads the float16 at `position`, widened exactly to a number. A NaN
     * reads as a NaN, whose payload JavaScript doesn't keep.
     */
    getFloat16(position: number): number {
        return this.#readScalar(position, 'getFloat16', SIZEOF_16);
    }

    getFloat32(position: number): number {
        return this.#readScalar(position, 'getFloat32', SIZEOF_32);
    }

    getFloat64(position: number): number {
        return this.#readScalar(position, 'getFloat64', SIZEOF_64);
    }

    /* @inline */
    #readScalar<K extends ScalarGetter>(
        position: number,
        method: K,
        size: ElementSize
    ): ReturnType<DataView[K]> {
        try {
            return (
                size === 1
                    ? this._view[method](position)
                    : this._view[method](position, true)
            ) as ReturnType<DataView[K]>;
        } catch {
            throw readError(position, size, this._bytes);
        }
    }

    /**
     * Returns the number of items of the vector at `position`. Every item
     * has an end, so a count that the bytes can't hold fails before anything
     * is allocated for it.
     *
     * @throws {DecodeError} If the count or the ends after it don't lie within
     * the bytes.
     */
    getVectorLength(position: number): number {
        // Reads the count as readSize() does, and checks its ends with one
        // comparison rather than assertRange(), so that V8 inlines it with
        // the item reads: see getVectorItemOffset()
        const size = this._size;
        const view = this._view;
        let count: number;
        try {
            count =
                size === SIZEOF_32
                    ? view.getUint32(position, true)
                    : readNarrowSize(this._view, position, size);
        } catch {
            throw readError(position, size, this._bytes);
        }

        if (!(position + (count + 1) * size <= this._bytes.length)) {
            throw readError(position + size, count * size, this._bytes);
        }

        return count;
    }

    /**
     * Returns the position of item `index` of the vector at `position`. It's
     * read from the ends of that item and the one before it, without reading
     * any other item.
     *
     * @throws {DecodeError} If the count or the ends after it don't lie within
     * the bytes, which is checked before `index`, or the item doesn't.
     * @throws {RangeError} If the vector has no item `index`.
     */
    getVectorOffset(position: number, index: number): number {
        return this.getVectorItemOffset(
            position,
            this.getVectorLength(position),
            index
        );
    }

    /**
     * Returns the position of item `index` of the vector at `position`, as
     * `getVectorOffset()` does, from the vector's `count` that the caller has
     * already read with `getVectorLength()`, so that reading many items, as
     * a view of the vector does, reads and checks the count once.
     *
     * The count must be the vector's: another count reads other bytes as the
     * item's ends, which, as corrupted ends do, give a position within the
     * bytes or throw a `DecodeError`.
     *
     * @throws {RangeError} If `index` isn't an integer in [0, `count`).
     * @throws {DecodeError} If the item's ends or the item don't lie within
     * the bytes, or the item ends before it starts.
     */
    getVectorItemOffset(
        position: number,
        count: number,
        index: number
    ): number {
        // V8 inlines calls into an optimized function until the bytecode
        // inlined into it reaches a budget, 920 bytes in V8 15, and counts a
        // call as its own bytecode and what its optimized code inlined. A
        // view's get(i) and the getters of the item it returns share that
        // budget, so this body keeps every failure out of line: it reads the
        // item's ends in one try, and itemError() finds which check failed.
        // It takes 220 bytes and, in a process of uint32 offsets, inlines
        // nothing more, where reading the ends through readSize() and
        // itemOffset() took 189 and inlined 452. A loop that sums the items
        // of a vector through get(i) then inlines every read, and the
        // comparison suite's view summed 100 nested tables in 0.91 µs rather
        // than 1.85 in Node 27.
        //
        // An index that equals its unsigned 32-bit conversion is an integer
        // in [0, 2^32), which holds every count. A vector's position, as
        // rootOffset() and fieldOffset() find it, its count and the ends are
        // integers, so the item lies within the bytes when it ends there.
        if (index >>> 0 === index && index < count) {
            const size = this._size;
            const view = this._view;
            const startPosition = position + index * size;
            const endPosition = startPosition + size;
            try {
                const start =
                    index === 0
                        ? (count + 1) * size
                        : size === SIZEOF_32
                          ? view.getUint32(startPosition, true)
                          : readNarrowSize(this._view, startPosition, size);
                const end =
                    size === SIZEOF_32
                        ? view.getUint32(endPosition, true)
                        : readNarrowSize(this._view, endPosition, size);

                if (start <= end && position + end <= this._bytes.length) {
                    return position + start;
                }
            } catch {
                // itemError() reads the ends again, and throws their error
            }
        }

        throw this.itemError(position, count, index);
    }

    /**
     * The raw view over the bytes at construction. It shares their storage
     * and keeps its original length. DataView operations on it have their
     * usual errors. Use the reader's getters for checked reads.
     */
    view(): DataView {
        return this._view;
    }

    /**
     * Finds why `getVectorItemOffset()` couldn't read item `index`, by its
     * checks one at a time, and returns the error to throw. An end that can't
     * be read throws its `DecodeError` from here.
     *
     * @internal
     */
    itemError(position: number, count: number, index: number): Error {
        if (!(index >>> 0 === index && index < count)) {
            return new RangeError(
                `Item ${index} is outside the vector of ${count} at ${position}`
            );
        }

        const start =
            index === 0
                ? (count + 1) * this._size
                : this.readSize(position + index * this._size);
        const end = this.readSize(position + (index + 1) * this._size);

        return itemRangeError(position, start, end, this._bytes.length);
    }

    /**
     * Reads the offset, count, length or item end at `position`. A uint32 is
     * read inline, and narrower ones by readNarrowSize(), which a process
     * that reads only uint32 offsets never compiles into its reads.
     *
     * fieldOffset(), getVectorLength() and getVectorItemOffset() read their
     * offsets as this does, for V8's inlining budget. A switch that called
     * getUint8(), getUint16() or getUint32() took 133 bytes of bytecode at
     * every read. A function of each offset size, which a reader held,
     * took 69, but V8 inlines none of three functions called from one place:
     * a process that had read all three offset types summed the vector of
     * 100 nested tables in 2.90 µs, rather than 1.79 with the switch and 0.72
     * as this reads.
     *
     * @internal
     */
    readSize(position: number): number {
        const size = this._size;
        const view = this._view;
        try {
            return size === SIZEOF_32
                ? view.getUint32(position, true)
                : readNarrowSize(this._view, position, size);
        } catch {
            throw readError(position, size, this._bytes);
        }
    }
}

/** The reader's constructor also accepts a layout checked by tafla-gen. */
type SchemaReader = new (bytes: Uint8Array, layout: Layout) => TableReader;

/** Opens a message or nested table with its schema's layout. */
export function newTableReader(bytes: Uint8Array, layout: Layout): TableReader {
    return new (TableReader as SchemaReader)(bytes, layout);
}

/** DataView throws a TypeError when the caller has already transferred the buffer. */
function readerView(bytes: Uint8Array): DataView {
    try {
        return new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    } catch (cause) {
        // A detached slice reports zero offset and length. Even a view
        // of zero bytes fails, as getStruct(0, 0) does after a transfer.
        const error = outOfRange(0, 0, 0, { cause });
        error.message = 'Cannot read from a detached buffer';
        throw error;
    }
}

/**
 * Reads an offset of a layout whose offsets are narrower than uint32's.
 *
 * Each caller loads `_view` again for this call, although it holds the view in
 * a local, for Node 26. The call never runs in a process that reads only uint32
 * offsets. V8 14.6 leaves a branch that never ran out of optimized code where
 * it first loads a property, but keeps one that first calls a function, which
 * V8 13.6 and 15.6, in Node 24 and 27, leave out too. The calls that it kept
 * made reading a vector of 100 nested tables take 1.4–1.8 times as long, and
 * a generated projection of it allocate a view per item, 4 kB more.
 */
function readNarrowSize(
    view: DataView,
    position: number,
    size: OffsetSize
): number {
    return size === SIZEOF_16
        ? view.getUint16(position, true)
        : view.getUint8(position);
}

/**
 * Builds the error of a read outside `bytes`. Its own function keeps it out
 * of the getters' bytecode, which V8 inlines while it's small.
 */
function readError(
    position: number,
    byteLength: number,
    bytes: Uint8Array
): DecodeError {
    return outOfRange(position, byteLength, bytes.length);
}

/**
 * Builds the error of a vector item, from `start` to `end` from the vector's
 * position, that ends before it starts or past the bytes
 */
function itemRangeError(
    position: number,
    start: number,
    end: number,
    available: number
): DecodeError {
    return start > end
        ? new DecodeError({
              kind: 'item-ends-before-start',
              position: position + start,
              end: position + end
          })
        : outOfRange(position + start, end - start, available);
}

/**
 * Reads the header's version, including one the message reader rejects.
 * The schema fixes the slot's size and position, 0 or the size of the
 * preceding length slot, so a version query needs no layout or reader.
 *
 * @throws {DecodeError} If the header doesn't fit in `bytes`.
 */
export function readVersion(
    bytes: Uint8Array,
    position: 0 | OffsetSize,
    size: OffsetSize
): number {
    if (position + size <= bytes.length) {
        return getSlot(bytes, position, size);
    }

    // A detached slice also reports zero length. Keep TableReader's
    // distinct error and its cause when the buffer was transferred.
    if (bytes.length === 0) {
        readerView(bytes);
    }
    throw readError(position, size, bytes);
}

/**
 * Reads a nested table of its own layout, from a field's offset to
 * the end of its parent. The field has no length prefix.
 */
export function getTableReader(
    reader: TableReader,
    position: number,
    layout: Layout
): TableReader {
    const bytes = getStruct(reader, position, reader.bytes().length - position);

    return newTableReader(bytes, layout);
}

/**
 * The start of item `index` and the end its reader may read up to, from
 * the count checked by `getVectorLength()`. A headerless item of its
 * parent's offset size reads in place, up to the parent's end. Pass the
 * offset size for a headerless table and omit it for any other item.
 *
 * @throws {RangeError} If the vector has no item at the index.
 * @throws {DecodeError} If the item or its ends lie outside the bytes.
 */
export function getVectorItemBounds(
    reader: TableReader,
    position: number,
    count: number,
    index: number,
    offsetSize?: OffsetSize
): { start: number; end: number } {
    return boundedItem(
        reader,
        position,
        count,
        index,
        offsetSize,
        undefined,
        readItemEnd
    );
}

/**
 * Like {@link getVectorItemBounds} for a vector whose reader has 8-bit
 * offsets. Always limits the item to its own end. The offset type of the
 * table inside that item is independent of the vector's.
 */
export function getVectorItemBounds8(
    reader: TableReader,
    position: number,
    count: number,
    index: number
): { start: number; end: number } {
    return boundedItem(
        reader,
        position,
        count,
        index,
        undefined,
        SIZEOF_8,
        readItemEnd8
    );
}

/** Like {@link getVectorItemBounds8} for a vector with 16-bit offsets. */
export function getVectorItemBounds16(
    reader: TableReader,
    position: number,
    count: number,
    index: number
): { start: number; end: number } {
    return boundedItem(
        reader,
        position,
        count,
        index,
        undefined,
        SIZEOF_16,
        readItemEnd16
    );
}

/** Like {@link getVectorItemBounds8} for a vector with 32-bit offsets. */
export function getVectorItemBounds32(
    reader: TableReader,
    position: number,
    count: number,
    index: number
): { start: number; end: number } {
    return boundedItem(
        reader,
        position,
        count,
        index,
        undefined,
        SIZEOF_32,
        readItemEnd32
    );
}

// When every vector of this table has the same offset type, the
// generator knows the width of both ends. Inline one function per
// width so the consumer imports only the ones it uses. The general
// getter compares the reader's offset size with the item's to allow
// in-place reads. A specialized getter always stops at the item's end.
/* @inline */
function boundedItem(
    reader: TableReader,
    position: number,
    count: number,
    index: number,
    offsetSize: OffsetSize | undefined,
    vectorOffsetSize: OffsetSize | undefined,
    read: (view: DataView, slot: number, size: OffsetSize) => number
): { start: number; end: number } {
    if (index >>> 0 === index && index < count) {
        const size = vectorOffsetSize ?? reader.offsetSize();
        const slot = position + index * size;
        const view = reader.view();

        // The first item starts after the count and all the ends.
        // Every other item starts at its predecessor's end.
        const start =
            position + (index ? read(view, slot, size) : (count + 1) * size);
        const end = position + read(view, slot + size, size);
        const available = reader.bytes().length;

        if (start <= end && end <= available) {
            return { start, end: size === offsetSize ? available : end };
        }
    }

    throw reader.itemError(position, count, index);
}

// A caller can detach or shrink the buffer after getVectorLength().
// NaN fails the bounds checks and itemError() diagnoses the bad slot.
// Keeping the try block here, out of the function returning the pair,
// cut median lookup time by 26% across 50 layouts on JavaScriptCore.
function readItemEnd(view: DataView, slot: number, size: OffsetSize): number {
    return readUnsignedEnd(view, slot, size);
}

function readItemEnd8(view: DataView, slot: number): number {
    return readUnsignedEnd(view, slot, SIZEOF_8);
}

function readItemEnd16(view: DataView, slot: number): number {
    return readUnsignedEnd(view, slot, SIZEOF_16);
}

function readItemEnd32(view: DataView, slot: number): number {
    return readUnsignedEnd(view, slot, SIZEOF_32);
}

/* @inline */
function readUnsignedEnd(
    view: DataView,
    slot: number,
    size: OffsetSize
): number {
    try {
        if (size === 4) {
            return view.getUint32(slot, true);
        }
        if (size === 2) {
            return view.getUint16(slot, true);
        }

        return view.getUint8(slot);
    } catch {
        return Number.NaN;
    }
}

/**
 * Reads an item as a table of its own layout, within the bounds that
 * `getVectorItemBounds()` finds.
 */
export function getVectorItemReader(
    reader: TableReader,
    position: number,
    count: number,
    index: number,
    layout: Layout
): TableReader {
    const { start, end } = getVectorItemBounds(
        reader,
        position,
        count,
        index,
        layout.headerSize() === 0 ? layout.offsetSize() : undefined
    );

    return newTableReader(reader.bytes().subarray(start, end), layout);
}

/**
 * Reads the end of one item in a forward scan of a vector. Each end is
 * the next item's start.
 *
 * Pass each index from zero up to the count checked by `getVectorLength()`.
 * The first item starts after the count and the ends. For random access
 * use {@link getVectorItemBounds}, which reads both ends.
 *
 * @throws {DecodeError} If an end precedes `start` or lies outside the bytes.
 */
export function getVectorItemEnd(
    reader: TableReader,
    position: number,
    index: number,
    start: number
): number {
    // Ends, like field offsets, are relative to the start of their
    // container. The count takes slot zero.
    const end = reader.fieldOffset(position, index + 1);
    const available = reader.bytes().length;
    if (start > end || end > available) {
        throw itemRangeError(
            position,
            start - position,
            end - position,
            available
        );
    }

    return end;
}

/**
 * The position of a field in a nested table with 8-bit offsets. Checks
 * both its slot and the `size` bytes of a scalar or struct against the
 * item end returned by `getVectorItemBounds()`. Omit `size` for a table
 * whose fields will be checked when they're read.
 *
 * @throws {DecodeError} If the slot or value leaves the item.
 */
export function fieldOffset8(
    reader: TableReader,
    table: number,
    index: number,
    end: number,
    size?: number
): number {
    return fieldOffsetWithin(
        reader,
        table,
        index,
        end,
        size,
        'getUint8',
        SIZEOF_8
    );
}

/** Like {@link fieldOffset8} for a table with 16-bit offsets. */
export function fieldOffset16(
    reader: TableReader,
    table: number,
    index: number,
    end: number,
    size?: number
): number {
    return fieldOffsetWithin(
        reader,
        table,
        index,
        end,
        size,
        'getUint16',
        SIZEOF_16
    );
}

/** Like {@link fieldOffset8} for a table with 32-bit offsets. */
export function fieldOffset32(
    reader: TableReader,
    table: number,
    index: number,
    end: number,
    size?: number
): number {
    return fieldOffsetWithin(
        reader,
        table,
        index,
        end,
        size,
        'getUint32',
        SIZEOF_32
    );
}

// Fixed fields can share the parent's view. Inline a getter of the
// schema's offset width into each export so the bundler can omit the
// others and a call site always reads the same type of slot.
/* @inline */
function fieldOffsetWithin(
    reader: TableReader,
    table: number,
    index: number,
    end: number,
    size: number | undefined,
    method: 'getUint8' | 'getUint16' | 'getUint32',
    width: OffsetSize
): number {
    // Compare each start with the last one that fits. For nested uint8
    // tables in a uint16 vector this saved about 8% on JavaScriptCore.
    const slot = table + index * width;
    if (slot <= end - width) {
        const position = table + reader[method](slot);
        if (size == null || position <= end - size) {
            return position;
        }
    }

    throw fieldError.at(reader, table, slot, width, end, size);
}

// Keep the diagnosis out of a getter's inlining budget. Even the call on
// failure matters here. In Node 26 a method call kept indexed reads of a
// nested scalar about 15% faster than a call to a free function.
const fieldError = {
    at(
        reader: TableReader,
        table: number,
        slot: number,
        width: OffsetSize,
        end: number,
        size: number | undefined
    ): DecodeError {
        if (slot + width > end || size == null) {
            return outOfRange(
                slot,
                width,
                Math.min(end, reader.bytes().length)
            );
        }

        const offset =
            width === SIZEOF_8
                ? reader.getUint8(slot)
                : width === SIZEOF_16
                  ? reader.getUint16(slot)
                  : reader.getUint32(slot);

        return outOfRange(table + offset, size, end);
    }
};

/** @internal */
export function assertStructSize(size: number): void {
    if (!(Number.isInteger(size) && size > 0)) {
        throw new RangeError(
            `A struct's size must be a positive integer, not ${size}`
        );
    }
}

// Inline this template across modules so that each typed-array getter
// calls a single constructor with a constant element size.
/** @internal */
/* @inline */
export function readArray<T extends TypedArray>(
    reader: TableReader,
    position: number,
    ArrayType: ArrayView<T>,
    elementSize: ElementSize
): T {
    const length = reader.readSize(position);
    const byteLength = length * elementSize;
    const byteOffset = arrayOffset(reader, position, byteLength);

    // Take the offset from the bytes that arrayOffset() checks, but the
    // buffer from the DataView. Loading the buffer from the typed array
    // instead slowed reads of 100 aligned arrays by 15–26% on Node 24–27.
    if (!IS_LITTLE_ENDIAN) {
        return byteOrderSwapped(
            ArrayType,
            reader.view().buffer,
            byteOffset,
            length
        ) as T;
    }

    return byteOffset % elementSize === 0
        ? new ArrayType(reader.view().buffer, byteOffset, length)
        : new ArrayType(copyBytes(reader, byteOffset, byteLength));
}

/**
 * Reads the number of elements in the array at `position`, checking
 * that all of them fit before a view reads any one of them.
 *
 * @throws {RangeError} If the element size isn't a positive safe integer.
 * @throws {DecodeError} If the count or the array lies outside the bytes.
 */
export function getArrayLength(
    reader: TableReader,
    position: number,
    size: number
): number {
    if (!Number.isSafeInteger(size) || size <= 0) {
        throw new RangeError(`Invalid array element size ${size}`);
    }

    const count = reader.readSize(position);
    assertRange(reader.bytes(), position + reader.offsetSize(), count * size);
    return count;
}

/**
 * Checks that `byteLength` bytes of elements follow the length prefix at
 * `position`.
 *
 * @returns The byte offset of the elements in the backing buffer.
 * @internal
 */
export function arrayOffset(
    reader: TableReader,
    position: number,
    byteLength: number
): number {
    const start = position + reader.offsetSize();
    const bytes = reader.bytes();
    assertRange(bytes, start, byteLength);
    return bytes.byteOffset + start;
}

/** A typed array can't start at an unaligned offset, so copy its bytes */
function copyBytes(
    reader: TableReader,
    byteOffset: number,
    byteLength: number
): ArrayBufferLike {
    return reader.view().buffer.slice(byteOffset, byteOffset + byteLength);
}

/**
 * Returns a view of the `size` bytes of the struct at `position`, whose
 * scalars lie at fixed offsets from its start
 */
export function getStruct(
    reader: TableReader,
    position: number,
    size: number
): Uint8Array {
    assertRange(reader.bytes(), position, size);
    // A struct of no bytes passes the range check of a buffer that has
    // lost the slice, which would then give an empty view or a TypeError
    if (size === 0 && isLost(reader)) {
        throw outOfRange(position, size, 0);
    }

    return reader.bytes().subarray(position, position + size);
}

/**
 * Returns a view of the structs of the array at `position`, each of
 * `size` bytes, one after another after the count. Their number is the
 * view's length over `size`.
 *
 * @throws {RangeError} If `size` isn't a positive integer.
 */
export function getStructArray(
    reader: TableReader,
    position: number,
    size: number
): Uint8Array {
    assertStructSize(size);

    const count = reader.readSize(position);
    const start = position + reader.offsetSize();
    assertRange(reader.bytes(), start, count * size);

    return reader.bytes().subarray(start, start + count * size);
}

/**
 * Decodes the length-prefixed UTF-8 string at `position`.
 *
 * @throws {DecodeError} If its length or bytes are out of range, or its
 * bytes aren't valid UTF-8.
 */
export function getString(reader: TableReader, position: number): string {
    const length = reader.readSize(position);
    const start = position + reader.offsetSize();
    const bytes = reader.bytes();
    assertRange(bytes, start, length);

    // Keep the ASCII loop separate so V8 can inline it here. Only the
    // decoder for longer strings needs a view of the bytes.
    const ascii = decodeShortAscii(bytes, start, length);
    if (ascii !== undefined) {
        return ascii;
    }

    return decodeField(bytes, position, start, length);
}

/** Short UTF-8 is decoded in place, longer strings with the fatal decoder. */
function decodeField(
    bytes: Uint8Array,
    position: number,
    start: number,
    length: number
): string {
    const short = decodeShortUtf8(bytes, start, length);
    if (short !== undefined) {
        return short;
    }

    const data = new Uint8Array(bytes.buffer, bytes.byteOffset + start, length);
    return decodeString(data, position);
}

/**
 * Returns the position of every item of the vector at `position`, as
 * `getVectorOffset()` finds each.
 *
 * The positions are numbers, as `getVectorOffset()` returns, rather than
 * a `Uint32Array`: a vector in a larger buffer, such as one of many
 * tables stored one after another, can lie past 4 GiB, although its
 * items' offsets from it fit in 32 bits.
 *
 * @throws {DecodeError} If the count, the ends or the items don't lie
 * within the bytes, or an item ends before it starts.
 */
export function getVectorOffsets(
    reader: TableReader,
    position: number
): number[] {
    // Checking the ends bounds the count before allocating for it
    const count = reader.getVectorLength(position);
    // Filling an array of the count's length reads as fast as a
    // Uint32Array, where push() and a Float64Array measured slower
    const offsets = new Array<number>(count);

    const size = reader.offsetSize();
    let start = (count + 1) * size;
    for (let i = 0; i < count; i++) {
        const end = reader.readSize(position + (i + 1) * size);
        offsets[i] = itemOffset(reader, position, start, end);
        start = end;
    }

    return offsets;
}

/**
 * Returns the bytes of every item of the vector at `position`, from each
 * item's start to its end, as views of the reader's bytes rather than
 * copies, at once. Each item is a table of its own, which a reader of its
 * own layout reads at position 0. `getVectorOffsets()` returns the items'
 * positions instead, to read them with this reader.
 *
 * @throws {DecodeError} If the count, the ends or the items don't lie
 * within the bytes, or an item ends before it starts.
 */
export function getVectorItemBytes(
    reader: TableReader,
    position: number
): Uint8Array[] {
    const count = reader.getVectorLength(position);
    const vector = new Array<Uint8Array>(count);

    const size = reader.offsetSize();
    let start = (count + 1) * size;
    for (let i = 0; i < count; i++) {
        const end = reader.readSize(position + (i + 1) * size);
        const offset = itemOffset(reader, position, start, end);
        vector[i] = reader.bytes().subarray(offset, offset + end - start);
        start = end;
    }

    return vector;
}

/**
 * Checks that a vector item, from `start` to `end` from the vector's
 * position, starts no later than it ends and lies within the bytes. The
 * vector's position and the ends are integers, as in
 * `getVectorItemOffset()`, so the item lies within the bytes when it ends
 * there.
 *
 * @returns The item's position.
 * @internal
 */
export function itemOffset(
    reader: TableReader,
    position: number,
    start: number,
    end: number
): number {
    const available = reader.bytes().length;
    if (start > end || position + end > available) {
        throw itemRangeError(position, start, end, available);
    }

    return position + start;
}

/**
 * Checks the range against the slice's current length. A length-tracking
 * Uint8Array follows the buffer as it resizes. The reader's DataView
 * keeps the original length. On detachment or when the view falls out
 * of bounds, the array reports 0 and the DataView's `byteLength` throws.
 *
 * Reading the length took 3–4 ns with the DataView and 1 ns with the
 * Uint8Array. When vectors still used this check, the array's length cut
 * the time to read 100 nested tables in the comparison suite from 1.64
 * to 1.33 µs on Node 27 and from 1.63 to 1.32 µs on Node 26. In d8 15.7
 * the DataView took 1.31–1.33 µs and the Uint8Array took 2–4% longer.
 */
function assertRange(
    bytes: Uint8Array,
    position: number,
    byteLength: number
): void {
    const available = bytes.length;
    if (
        !Number.isSafeInteger(position) ||
        position < 0 ||
        !Number.isSafeInteger(byteLength) ||
        byteLength < 0 ||
        position > available - byteLength
    ) {
        throw outOfRange(position, byteLength, available);
    }
}

/**
 * Whether the buffer is detached or has shrunk below the slice, when
 * DataView throws a `TypeError` for its length
 */
function isLost(reader: TableReader): boolean {
    try {
        // oxlint-disable-next-line typescript/no-meaningless-void-operator -- reads the getter only for the TypeError it throws
        void reader.view().byteLength;
        return false;
    } catch {
        return true;
    }
}
