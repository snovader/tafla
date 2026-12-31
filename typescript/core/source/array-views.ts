import { SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import { getArrayLength, type TableReader } from './table-reader.ts';
import type { ElementSize } from './types.ts';

/**
 * A view checks the whole array when it reads the count. The scalar getters
 * check the bytes on each access too, in case the buffer shrank or was detached.
 * The view keeps its reader alive. Take a new view after rewriting the table.
 */
abstract class ScalarArrayView {
    declare protected readonly _reader: TableReader;
    declare private readonly _start: number;
    declare private readonly _length: number;

    protected constructor(
        reader: TableReader,
        position: number,
        size: ElementSize
    ) {
        this._reader = reader;
        this._length = getArrayLength(reader, position, size);
        this._start = position + reader.offsetSize();
    }

    /** The number of elements when the view was created */
    length(): number {
        return this._length;
    }

    protected elementOffset(index: number, size: ElementSize): number {
        if (!Number.isInteger(index) || index < 0 || index >= this._length) {
            throw elementRangeError(index, this._length);
        }

        return this._start + size * index;
    }
}

/** Reads an `int16` array in place, even when its bytes are unaligned. */
export class Int16View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_16);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getInt16(this.elementOffset(index, SIZEOF_16));
    }
}

/** Reads an `int32` array in place, even when its bytes are unaligned. */
export class Int32View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_32);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getInt32(this.elementOffset(index, SIZEOF_32));
    }
}

/** Reads an `int64` array in place, even when its bytes are unaligned. */
export class Int64View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_64);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): bigint {
        return this._reader.getInt64(this.elementOffset(index, SIZEOF_64));
    }
}

/** Reads a `uint16` array in place, even when its bytes are unaligned. */
export class Uint16View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_16);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getUint16(this.elementOffset(index, SIZEOF_16));
    }
}

/** Reads a `uint32` array in place, even when its bytes are unaligned. */
export class Uint32View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_32);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getUint32(this.elementOffset(index, SIZEOF_32));
    }
}

/** Reads a `uint64` array in place, even when its bytes are unaligned. */
export class Uint64View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_64);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): bigint {
        return this._reader.getUint64(this.elementOffset(index, SIZEOF_64));
    }
}

/** Reads a `float16` array in place, even when its bytes are unaligned. */
export class Float16View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_16);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getFloat16(this.elementOffset(index, SIZEOF_16));
    }
}

/** Reads a `float32` array in place, even when its bytes are unaligned. */
export class Float32View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_32);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getFloat32(this.elementOffset(index, SIZEOF_32));
    }
}

/** Reads a `float64` array in place, even when its bytes are unaligned. */
export class Float64View extends ScalarArrayView {
    /** @throws {DecodeError} If the count or the array lies outside the bytes. */
    constructor(reader: TableReader, position: number) {
        super(reader, position, SIZEOF_64);
    }

    /**
     * Reads element `index` without copying the array.
     *
     * @throws {RangeError} If `index` isn't an integer in the array.
     * @throws {DecodeError} If the element no longer lies within the bytes.
     */
    get(index: number): number {
        return this._reader.getFloat64(this.elementOffset(index, SIZEOF_64));
    }
}

/** Keep the error message out of the bytecode that V8 inlines into get(). */
function elementRangeError(index: number, length: number): RangeError {
    return new RangeError(`Element ${index} is outside the array of ${length}`);
}
