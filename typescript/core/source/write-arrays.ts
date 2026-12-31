import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import {
    setFloat16Elements,
    setFloat32Elements,
    setFloat64Elements,
    setInt8Elements,
    setInt16Elements,
    setInt32Elements,
    setInt64Elements,
    setUint8Elements,
    setUint16Elements,
    setUint32Elements,
    setUint64Elements
} from './elements.ts';
import {
    addTypedArray,
    setArray,
    type TableSizer,
    type TableWriter
} from './table-writer.ts';

// The sizer only needs the element width. Signed, unsigned and
// floating-point arrays of the same width share a single operation.

/**
 * Adds an array of `count` 8-bit elements.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
function add8BitArray(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_8);
}

/**
 * Adds an array of `count` 16-bit elements.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
function add16BitArray(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_16);
}

/**
 * Adds an array of `count` 32-bit elements.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
function add32BitArray(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_32);
}

/**
 * Adds an array of `count` 64-bit elements.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
function add64BitArray(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_64);
}

export {
    add8BitArray as addInt8Array,
    add8BitArray as addUint8Array,
    add8BitArray as addBoolArray,
    add16BitArray as addInt16Array,
    add16BitArray as addUint16Array,
    add16BitArray as addFloat16Array,
    add32BitArray as addInt32Array,
    add32BitArray as addUint32Array,
    add32BitArray as addFloat32Array,
    add64BitArray as addInt64Array,
    add64BitArray as addUint64Array,
    add64BitArray as addFloat64Array
};

export function setInt8Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Int8Array
): void {
    setArray(writer, index, values, setInt8Elements, SIZEOF_8);
}

export function setUint8Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Uint8Array
): void {
    setArray(writer, index, values, setUint8Elements, SIZEOF_8);
}

export function setInt16Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Int16Array
): void {
    setArray(writer, index, values, setInt16Elements, SIZEOF_16);
}

export function setUint16Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Uint16Array
): void {
    setArray(writer, index, values, setUint16Elements, SIZEOF_16);
}

export function setInt32Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Int32Array
): void {
    setArray(writer, index, values, setInt32Elements, SIZEOF_32);
}

export function setUint32Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Uint32Array
): void {
    setArray(writer, index, values, setUint32Elements, SIZEOF_32);
}

export function setInt64Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<bigint> | BigInt64Array
): void {
    setArray(writer, index, values, setInt64Elements, SIZEOF_64);
}

export function setUint64Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<bigint> | BigUint64Array
): void {
    setArray(writer, index, values, setUint64Elements, SIZEOF_64);
}

/**
 * Writes an array of float16s. A `Float16Array` is copied as its bytes;
 * any other array-like is rounded as `setFloat16()` rounds a value.
 */
export function setFloat16Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Float16Array
): void {
    setArray(writer, index, values, setFloat16Elements, SIZEOF_16);
}

export function setFloat32Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Float32Array
): void {
    setArray(writer, index, values, setFloat32Elements, SIZEOF_32);
}

export function setFloat64Array(
    writer: TableWriter,
    index: number,
    values: ArrayLike<number> | Float64Array
): void {
    setArray(writer, index, values, setFloat64Elements, SIZEOF_64);
}
