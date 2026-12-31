import { SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import { arrayOffset, readArray, type TableReader } from './table-reader.ts';

// Single bytes have no byte order to swap and are always aligned.

/**
 * Reads the array at `position`, as a view of the buffer.
 */
export function getInt8Array(reader: TableReader, position: number): Int8Array {
    const length = reader.readSize(position);
    const byteOffset = arrayOffset(reader, position, length);

    return new Int8Array(reader.view().buffer, byteOffset, length);
}

/**
 * Reads the array at `position`, as a view of the buffer.
 */
export function getUint8Array(
    reader: TableReader,
    position: number
): Uint8Array {
    const length = reader.readSize(position);
    const byteOffset = arrayOffset(reader, position, length);

    return new Uint8Array(reader.view().buffer, byteOffset, length);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getInt16Array(
    reader: TableReader,
    position: number
): Int16Array {
    return readArray(reader, position, Int16Array, SIZEOF_16);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getUint16Array(
    reader: TableReader,
    position: number
): Uint16Array {
    return readArray(reader, position, Uint16Array, SIZEOF_16);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getInt32Array(
    reader: TableReader,
    position: number
): Int32Array {
    return readArray(reader, position, Int32Array, SIZEOF_32);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getUint32Array(
    reader: TableReader,
    position: number
): Uint32Array {
    return readArray(reader, position, Uint32Array, SIZEOF_32);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getInt64Array(
    reader: TableReader,
    position: number
): BigInt64Array {
    return readArray(reader, position, BigInt64Array, SIZEOF_64);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getUint64Array(
    reader: TableReader,
    position: number
): BigUint64Array {
    return readArray(reader, position, BigUint64Array, SIZEOF_64);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host. Its elements read as numbers, widened exactly.
 */
export function getFloat16Array(
    reader: TableReader,
    position: number
): Float16Array {
    return readArray(reader, position, Float16Array, SIZEOF_16);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getFloat32Array(
    reader: TableReader,
    position: number
): Float32Array {
    return readArray(reader, position, Float32Array, SIZEOF_32);
}

/**
 * Reads the array at `position`: a view of the buffer when its elements
 * are aligned, as TableBuilder aligns them, and otherwise a copy, as on
 * a big-endian host.
 */
export function getFloat64Array(
    reader: TableReader,
    position: number
): Float64Array {
    return readArray(reader, position, Float64Array, SIZEOF_64);
}

/**
 * Reads the array of bools at `position`, a `uint8` array whose bytes
 * are true when they aren't 0, into a new array. `getUint8Array()` reads
 * the same bytes in place. A loop reads them, since `Array.from()` of
 * the bytes with a function took 21 µs to read 1,000 bools, where the
 * loop took 1.8 µs, in Node 26.
 */
export function getBoolArray(reader: TableReader, position: number): boolean[] {
    const length = reader.readSize(position);
    arrayOffset(reader, position, length);

    const bytes = reader.bytes();
    const start = position + reader.offsetSize();
    const bools = new Array<boolean>(length);
    for (let i = 0; i < length; i++) {
        bools[i] = bytes[start + i] !== 0;
    }

    return bools;
}
