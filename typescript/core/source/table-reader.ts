import {
    IS_LITTLE_ENDIAN,
    SIZEOF_8,
    SIZEOF_16,
    SIZEOF_32,
    SIZEOF_64
} from './constants.ts';
import {
    decode,
    decodeShortAscii,
    decodeShortUtf8,
    decodeString
} from './encoding.ts';
import { byteOrderSwapped } from './endianness.ts';
import { outOfRange, DecodeError } from './errors.ts';
import { TableLayout } from './layout.ts';
import { StringVector } from './string-vector.ts';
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

    declare private readonly _layout: TableLayout;

    // The layout's values that rootOffset() reads for every field of the root.
    // Reading the header size through the layout instead took a generated
    // record's fields() past V8's inlining budget, and reading open records
    // again took 3 to 6% longer in Node 24 and 27.

    /** The offset size, the width of offsets, lengths and header slots */
    declare private readonly _size: OffsetSize;
    /** The byte length of the header slots before the root's field offsets */
    declare private readonly _headerSize: number;

    /** @throws {DecodeError} If the buffer is already detached. */
    constructor(bytes: Uint8Array, layout: TableLayout = TableLayout.DEFAULT) {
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
        return this._layout.isSized() ? this.#getSize(0) : this._bytes.length;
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

        return this.#getSize(this._layout.isSized() ? this._size : 0);
    }

    /** Returns the position of field `index` of the root table */
    rootOffset(index: number): number {
        return this.#getSize(this._headerSize + index * this._size);
    }

    /**
     * Returns the position of field `index` of a nested table, which has no
     * header and stores its field offsets from its own start.
     *
     * @param tablePosition - The nested table's position, which is the
     * offset of the field that holds it.
     */
    fieldOffset(tablePosition: number, index: number): number {
        // Reads the offset as #getSize() does, without a call of its own,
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

    // The bundle inlines #readArray into each getter so that each
    // constructor call sees one element type. Single bytes have no byte
    // order to swap and are always aligned.

    /**
     * Reads the array at `position`, as a view of the buffer.
     */
    getInt8Array(position: number): Int8Array {
        const length = this.#getSize(position);
        const byteOffset = this.#arrayOffset(position, length);

        return new Int8Array(this._view.buffer, byteOffset, length);
    }

    /**
     * Reads the array at `position`, as a view of the buffer.
     */
    getUint8Array(position: number): Uint8Array {
        const length = this.#getSize(position);
        const byteOffset = this.#arrayOffset(position, length);

        return new Uint8Array(this._view.buffer, byteOffset, length);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getInt16Array(position: number): Int16Array {
        return this.#readArray(position, Int16Array, SIZEOF_16);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getUint16Array(position: number): Uint16Array {
        return this.#readArray(position, Uint16Array, SIZEOF_16);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getInt32Array(position: number): Int32Array {
        return this.#readArray(position, Int32Array, SIZEOF_32);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getUint32Array(position: number): Uint32Array {
        return this.#readArray(position, Uint32Array, SIZEOF_32);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getInt64Array(position: number): BigInt64Array {
        return this.#readArray(position, BigInt64Array, SIZEOF_64);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getUint64Array(position: number): BigUint64Array {
        return this.#readArray(position, BigUint64Array, SIZEOF_64);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host. Its elements read as numbers, widened exactly.
     */
    getFloat16Array(position: number): Float16Array {
        return this.#readArray(position, Float16Array, SIZEOF_16);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getFloat32Array(position: number): Float32Array {
        return this.#readArray(position, Float32Array, SIZEOF_32);
    }

    /**
     * Reads the array at `position`: a view of the buffer when its elements
     * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
     * a big-endian host.
     */
    getFloat64Array(position: number): Float64Array {
        return this.#readArray(position, Float64Array, SIZEOF_64);
    }

    /* @inline */
    #readArray<T extends TypedArray>(
        position: number,
        ArrayType: ArrayView<T>,
        elementSize: ElementSize
    ): T {
        const length = this.#getSize(position);
        const byteLength = length * elementSize;
        const byteOffset = this.#arrayOffset(position, byteLength);

        if (!IS_LITTLE_ENDIAN) {
            return byteOrderSwapped(
                ArrayType,
                this._view.buffer,
                byteOffset,
                length
            ) as T;
        }

        return byteOffset % elementSize === 0
            ? new ArrayType(this._view.buffer, byteOffset, length)
            : new ArrayType(this.#copy(byteOffset, byteLength));
    }

    /**
     * Reads the number of elements in the array at `position`, checking
     * that all of them fit before a view reads any one of them.
     *
     * @throws {RangeError} If the element size isn't a positive safe integer.
     * @throws {DecodeError} If the count or the array lies outside the bytes.
     */
    getArrayLength(position: number, size: number): number {
        if (!Number.isSafeInteger(size) || size <= 0) {
            throw new RangeError(`Invalid array element size ${size}`);
        }

        const count = this.#getSize(position);
        this.#assertRange(position + this._size, count * size);
        return count;
    }

    /**
     * Reads the array of bools at `position`, a `uint8` array whose bytes
     * are true when they aren't 0, into a new array. `getUint8Array()` reads
     * the same bytes in place. A loop reads them, since `Array.from()` of
     * the bytes with a function took 21 µs to read 1,000 bools, where the
     * loop took 1.8 µs, in Node 26.
     */
    getBoolArray(position: number): boolean[] {
        const length = this.#getSize(position);
        this.#arrayOffset(position, length);

        const bytes = this._bytes;
        const start = position + this._size;
        const bools = new Array<boolean>(length);
        for (let i = 0; i < length; i++) {
            bools[i] = bytes[start + i] !== 0;
        }

        return bools;
    }

    /**
     * Checks that `byteLength` bytes of elements follow the length prefix at
     * `position`.
     *
     * @returns The byte offset of the elements in the backing buffer.
     */
    #arrayOffset(position: number, byteLength: number): number {
        this.#assertRange(position + this._size, byteLength);
        return this._view.byteOffset + position + this._size;
    }

    /** A typed array can't start at an unaligned offset, so copy its bytes */
    #copy(byteOffset: number, byteLength: number): ArrayBufferLike {
        return this._view.buffer.slice(byteOffset, byteOffset + byteLength);
    }

    /**
     * Returns a view of the `size` bytes of the struct at `position`, whose
     * scalars lie at fixed offsets from its start
     */
    getStruct(position: number, size: number): Uint8Array {
        this.#assertRange(position, size);
        // A struct of no bytes passes the range check of a buffer that has
        // lost the slice, which would then give an empty view or a TypeError
        if (size === 0 && this.#lost()) {
            throw outOfRange(position, size, 0);
        }

        return this._bytes.subarray(position, position + size);
    }

    /**
     * Returns a view of the structs of the array at `position`, each of
     * `size` bytes, one after another after the count. Their number is the
     * view's length over `size`.
     *
     * @throws {RangeError} If `size` isn't a positive integer.
     */
    getStructArray(position: number, size: number): Uint8Array {
        assertStructSize(size);

        const count = this.#getSize(position);
        const start = position + this._size;
        this.#assertRange(start, count * size);

        return this._bytes.subarray(start, start + count * size);
    }

    /** @throws {DecodeError} If the string isn't valid UTF-8. */
    getString(position: number): string {
        const length = this.#getSize(position);
        const byteOffset = this.#arrayOffset(position, length);

        // #arrayOffset() checked the range. Keep the ASCII loop and the
        // slower paths in separate functions so V8 can inline the loop
        // here. Moving all decoding into one helper cost 5–7% reading
        // records of 16 strings longer than 32 bytes on Node 26.
        const ascii = decodeShortAscii(
            this._bytes,
            position + this._size,
            length
        );
        if (ascii !== undefined) {
            return ascii;
        }

        return this.#decodeString(position, byteOffset, length);
    }

    /**
     * `getString()` of a string that isn't short ASCII: a short one is still
     * read a byte at a time, and any other by the fatal decoder, which also
     * throws for a short one that isn't valid UTF-8
     */
    #decodeString(
        position: number,
        byteOffset: number,
        length: number
    ): string {
        const short = decodeShortUtf8(
            this._bytes,
            position + this._size,
            length
        );
        if (short !== undefined) {
            return short;
        }

        const bytes = new Uint8Array(this._view.buffer, byteOffset, length);
        return decodeString(bytes, position);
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
        // Reads the count as #getSize() does, and checks its ends with one
        // comparison rather than #assertRange(), so that V8 inlines it with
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
        // nothing more, where reading the ends through #getSize() and
        // #itemOffset() took 189 and inlined 452. A loop that sums the items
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
    getVectorOffsets(position: number): number[] {
        // Checking the ends bounds the count before allocating for it
        const count = this.getVectorLength(position);
        // Filling an array of the count's length reads as fast as a
        // Uint32Array, where push() and a Float64Array measured slower
        const offsets = new Array<number>(count);

        let start = (count + 1) * this._size;
        for (let i = 0; i < count; i++) {
            const end = this.#getSize(position + (i + 1) * this._size);
            offsets[i] = this.#itemOffset(position, start, end);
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
    getVectorItemBytes(position: number): Uint8Array[] {
        const count = this.getVectorLength(position);
        const vector = new Array<Uint8Array>(count);

        let start = (count + 1) * this._size;
        for (let i = 0; i < count; i++) {
            const end = this.#getSize(position + (i + 1) * this._size);
            const offset = this.#itemOffset(position, start, end);
            vector[i] = this._bytes.subarray(offset, offset + end - start);
            start = end;
        }

        return vector;
    }

    /**
     * Views the vector of strings at `position`, as a {@link StringVector},
     * which reads each string when it's asked for. Only the count and the
     * ends of the strings are checked here: a string that doesn't read fails
     * when it's read, and the view holds the reader's bytes while it's held.
     * `getStrings()` reads every string at once instead.
     *
     * @throws {DecodeError} If the count or the ends after it don't lie
     * within the bytes.
     */
    getStringVector(position: number): StringVector {
        return new StringVector(this, position);
    }

    /**
     * Reads every string of the vector of strings at `position`, in order,
     * at once, into a new array. `getStringVector()` views the vector
     * instead, and reads each string when it's asked for.
     *
     * A vector of strings is laid out as a vector of tables is: its count,
     * the end of each string from the vector's position, and then the
     * strings' UTF-8, one after another, so the ends are read and checked
     * as `getVectorItemBytes()` reads a vector's.
     *
     * The strings lie one after another, so they're read in chunks, as
     * `#readChunk()` describes: a string of ASCII and the strings after it,
     * up to {@link MAX_STRING_RUN} bytes, are decoded as one run, which is
     * sliced at their ends. Each string reads as reading it on its own with
     * `getStringVectorItem()` would. The first string that wouldn't read
     * throws the error that reading it on its own throws, whatever the
     * strings after it hold.
     * A string of more than 12 characters sliced from a run keeps the run
     * alive while it's held, as V8 slices strings, which is why a run is
     * bounded.
     *
     * In Node 26, it read lists of 10 to 10,000 strings of ASCII in
     * 0.23–0.84 times the time that `StringVector.get()` took to read them a
     * string at a time, lists with a string outside ASCII in every tenth in
     * 0.75–0.76 times from 100 strings and 1.10 for 10, and lists outside
     * ASCII in 0.94–1.00 times: `yarn bench:lists`, which
     * `benchmarks/README.md` describes.
     *
     * @throws {DecodeError} If the count, the ends or the strings don't lie
     * within the bytes, a string ends before it starts, or one isn't valid
     * UTF-8.
     */
    getStrings(position: number): string[] {
        // Checking the ends bounds the count before allocating for it
        const count = this.getVectorLength(position);
        const strings = new Array<string>(count);

        let index = 0;
        while (index < count) {
            index = this.#readChunk(position, count, index, strings);
        }

        return strings;
    }

    /**
     * Reads a chunk of the vector of strings at `position`, from string
     * `first`, which is less than `count`, into `strings`, and returns the
     * index of the string after it.
     *
     * Strings are read on their own until two in a row are ASCII. The
     * strings after those are decoded in runs of at most
     * {@link MAX_STRING_RUN} bytes, when a run is more than
     * {@link MIN_STRING_RUN} bytes. A run of ASCII is sliced at every end,
     * and the next run follows it at once, and any other run is sliced by
     * `#sliceMixed()`, which ends the chunk. A short run or one that fails
     * to decode is read a string at a time, in order, so the first invalid
     * string throws where reading it on its own would.
     */
    #readChunk(
        position: number,
        count: number,
        first: number,
        strings: string[]
    ): number {
        const size = this._size;

        // Two strings of ASCII in a row, whose characters are a byte each,
        // make the strings after them likely ASCII too. Reading the strings
        // before them here, rather than in a chunk each, read lists outside
        // ASCII in 0.94–1.00 times the time that reading each string took,
        // rather than 1.01–1.05, in Node 26.
        let index = first;
        let end =
            first === 0
                ? (count + 1) * size
                : this.#getSize(position + first * size);
        let ascii = 0;
        while (ascii < 2) {
            const next = this.#getSize(position + (index + 1) * size);
            const string = this.#itemString(
                this.#itemOffset(position, end, next),
                next - end
            );
            strings[index] = string;
            index++;
            if (index === count) {
                return count;
            }

            // Fewer characters than bytes, when any character isn't ASCII
            ascii = string.length === next - end ? ascii + 1 : 0;
            end = next;
        }

        for (;;) {
            // The strings that the run holds, from `index` up to `last`
            const runStart = end;
            let last = index;
            while (last < count) {
                const next = this.#getSize(position + (last + 1) * size);
                if (!(end <= next && next - runStart <= MAX_STRING_RUN)) {
                    break;
                }

                end = next;
                last++;
            }

            const length = end - runStart;
            const run =
                length > MIN_STRING_RUN && position + end <= this._bytes.length
                    ? this.#decodeRun(position + runStart, length)
                    : undefined;
            if (run === undefined) {
                return this.#readIndividually(
                    position,
                    index,
                    last,
                    runStart,
                    strings
                );
            }

            // As many characters as bytes, when every character is ASCII
            if (run.length !== length) {
                return this.#sliceMixed(
                    position,
                    index,
                    last,
                    runStart,
                    run,
                    length - run.length,
                    strings
                );
            }

            this.#sliceAscii(position, index, last, runStart, run, strings);
            if (last === count) {
                return last;
            }
            index = last;
        }
    }

    /**
     * Reads strings `first` to `last - 1` of the vector of strings at
     * `position`, which start at `start`, into `strings`, each on its own
     * and in order, and returns `last`.
     *
     * It reads every string whose end `#readChunk()` scanned, even when
     * their run is short. Empty strings take no bytes of a run, so a scan
     * that started again two strings later would read a number of ends
     * quadratic in the count.
     *
     * @throws {DecodeError} If a string doesn't lie within the bytes or
     * isn't valid UTF-8, for the first such string.
     */
    #readIndividually(
        position: number,
        first: number,
        last: number,
        start: number,
        strings: string[]
    ): number {
        let from = start;
        for (let i = first; i < last; i++) {
            const end = this.#getSize(position + (i + 1) * this._size);
            // The previous end is already in bounds. An equal end
            // gives an empty string without another range or UTF-8 check.
            strings[i] =
                end === from
                    ? ''
                    : this.#itemString(
                          this.#itemOffset(position, from, end),
                          end - from
                      );
            from = end;
        }

        return last;
    }

    /**
     * Reads strings `first` to `last - 1` of the vector of strings at
     * `position`, which start at `start` and are decoded as `run`, a run of
     * ASCII, into `strings`, by slicing it at their ends
     */
    #sliceAscii(
        position: number,
        first: number,
        last: number,
        start: number,
        run: string,
        strings: string[]
    ): void {
        let from = start;
        for (let i = first; i < last; i++) {
            const end = this.#getSize(position + (i + 1) * this._size);
            strings[i] = run.slice(from - start, end - start);
            from = end;
        }
    }

    /**
     * Reads strings `first` to `last - 1` of the vector of strings at
     * `position`, which start at `start` and are decoded as `run`, a run
     * with characters outside ASCII, into `strings`, and returns `last`.
     * `totalExtraBytes` is the run's bytes less its characters.
     *
     * A string whose characters in the run are all ASCII is sliced from it,
     * since its bytes are then those characters, a byte each. Any other
     * string is read on its own, which checks it as UTF-8 and gives the
     * length of its characters in the run, so that the strings after it are
     * found there too. After two strings outside ASCII in a row, the run
     * isn't searched for the next character outside ASCII until a string
     * of ASCII is read, which spares a list outside ASCII the search.
     *
     * A character outside ASCII takes more bytes of UTF-8 than UTF-16 code
     * units, so once the strings read on their own account for all of
     * `totalExtraBytes`, the rest of the run is ASCII, and is sliced
     * without a search.
     *
     * In Node 26, without the second, 1,000 strings of 16 characters of
     * ASCII after four with two outside ASCII took 1.80 times as long.
     * Without the first, 10,000 strings of 16 characters in which 20 outside
     * ASCII follow every two of ASCII took 1.22 times as long, and a list
     * that alternates two of ASCII with two outside it 0.90–0.91 times,
     * since the string of ASCII after two outside it is read on its own
     * rather than sliced.
     */
    #sliceMixed(
        position: number,
        first: number,
        last: number,
        start: number,
        run: string,
        totalExtraBytes: number,
        strings: string[]
    ): number {
        let extraBytes = 0;
        let nonAscii = nonAsciiFrom(run, 0);
        let previousWide = false;

        let from = start;
        for (let i = first; i < last; i++) {
            const end = this.#getSize(position + (i + 1) * this._size);
            const length = end - from;
            const at = from - start - extraBytes;

            if (at + length <= nonAscii) {
                strings[i] = run.slice(at, at + length);
                previousWide = false;
            } else {
                const string = this.#itemString(position + from, length);
                strings[i] = string;
                extraBytes += length - string.length;

                const isWide = string.length !== length;
                if (extraBytes === totalExtraBytes) {
                    nonAscii = run.length;
                } else if (!previousWide || !isWide) {
                    // Not after two strings outside ASCII in a row, when
                    // the next string is read on its own in any case
                    nonAscii = nonAsciiFrom(run, at + string.length);
                }
                previousWide = isWide;
            }

            from = end;
        }

        return last;
    }

    /**
     * Decodes the `length` bytes of UTF-8 at `start`, which lie within the
     * bytes, as one string, or returns `undefined` when they aren't valid
     * UTF-8
     */
    #decodeRun(start: number, length: number): string | undefined {
        const bytes = new Uint8Array(
            this._view.buffer,
            this._view.byteOffset + start,
            length
        );
        try {
            return decode(bytes);
        } catch {
            return undefined;
        }
    }

    /**
     * Reads string `index` of the vector of strings at `position`, from its
     * end and the end of the string before it, without reading any other
     * string. It takes the vector's `count`, which the caller has read with
     * `getVectorLength()`, as `getVectorItemOffset()` does, so that reading
     * many strings, as a `StringVector` does, reads and checks it once.
     *
     * @throws {RangeError} If `index` isn't an integer in [0, `count`).
     * @throws {DecodeError} If the string's ends or the string don't lie
     * within the bytes, it ends before it starts, or it isn't valid UTF-8.
     */
    getStringVectorItem(
        position: number,
        count: number,
        index: number
    ): string {
        const start = this.getVectorItemOffset(position, count, index);
        // The end that getVectorItemOffset() read, and checked against the
        // start and the bytes
        const end =
            position + this.#getSize(position + (index + 1) * this._size);

        return this.#itemString(start, end - start);
    }

    /**
     * Reads the `length` bytes of UTF-8 at `start`, which lie within the
     * bytes, as `getString()` reads a string's after its count: short ASCII
     * a byte at a time, and any other out of line
     */
    #itemString(start: number, length: number): string {
        const ascii = decodeShortAscii(this._bytes, start, length);
        if (ascii !== undefined) {
            return ascii;
        }

        return this.#decodeItem(start, length);
    }

    /** `#itemString()` of a string that isn't short ASCII */
    #decodeItem(start: number, length: number): string {
        const short = decodeShortUtf8(this._bytes, start, length);
        if (short !== undefined) {
            return short;
        }

        const bytes = new Uint8Array(
            this._view.buffer,
            this._view.byteOffset + start,
            length
        );
        return decodeString(bytes, start);
    }

    /**
     * Checks that a vector item, from `start` to `end` from the vector's
     * position, starts no later than it ends and lies within the bytes. The
     * vector's position and the ends are integers, as in
     * getVectorItemOffset(), so the item lies within the bytes when it ends
     * there.
     *
     * @returns The item's position.
     */
    #itemOffset(position: number, start: number, end: number): number {
        if (start > end || position + end > this._bytes.length) {
            throw itemRangeError(position, start, end, this._bytes.length);
        }

        return position + start;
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
                : this.#getSize(position + index * this._size);
        const end = this.#getSize(position + (index + 1) * this._size);

        return itemRangeError(position, start, end, this._bytes.length);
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
    #assertRange(position: number, byteLength: number): void {
        const available = this._bytes.length;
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
    #lost(): boolean {
        try {
            // oxlint-disable-next-line typescript/no-meaningless-void-operator -- reads the getter only for the TypeError it throws
            void this._view.byteLength;
            return false;
        } catch {
            return true;
        }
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
     */
    #getSize(position: number): number {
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

/**
 * The fewest bytes of strings after a chunk's first that `getStrings()`
 * decodes as one run: decoding takes about 85 ns a call, where a short string
 * of ASCII takes 20–45 ns to read on its own
 */
const MIN_STRING_RUN = 32;

/**
 * The most bytes of a run of strings that `getStrings()` decodes at
 * once, which bounds what a string sliced from it keeps alive. In Node 26, a
 * string kept from 10,000 strings of 256 characters of ASCII kept 23 KiB
 * alive so, against 2.5 MB unbounded, and took 1.13 times as long to read
 * as with runs of 64 KiB, which kept 67 KiB; strings of 8 and 16 characters
 * took as long with either.
 */
const MAX_STRING_RUN = 16_384;

/** A UTF-16 code unit outside ASCII */
const NON_ASCII = /[\u0080-\uffff]/g;

/**
 * The index of the first code unit outside ASCII in `string` from `from`,
 * or its length when there's none
 */
function nonAsciiFrom(string: string, from: number): number {
    NON_ASCII.lastIndex = from;
    const match = NON_ASCII.exec(string);

    return match === null ? string.length : match.index;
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
 * Reads a nested table of its own layout, from a field's offset to
 * the end of its parent. The field has no length prefix.
 */
export function getTableReader(
    reader: TableReader,
    position: number,
    layout: TableLayout
): TableReader {
    const bytes = reader.getStruct(position, reader.bytes().length - position);

    return new TableReader(bytes, layout);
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
    layout: TableLayout
): TableReader {
    const { start, end } = getVectorItemBounds(
        reader,
        position,
        count,
        index,
        layout.headerSize() === 0 ? layout.offsetSize() : undefined
    );

    return new TableReader(reader.bytes().subarray(start, end), layout);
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

export function assertStructSize(size: number): void {
    if (!(Number.isInteger(size) && size > 0)) {
        throw new RangeError(
            `A struct's size must be a positive integer, not ${size}`
        );
    }
}
