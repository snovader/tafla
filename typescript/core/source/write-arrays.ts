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

/**
 * Adds an array of `count` int8s, which needs no padding.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addInt8Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_8);
}

/**
 * Adds an array of `count` uint8s, which needs no padding.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addUint8Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_8);
}

/**
 * Adds an array of `count` bools, a byte each, which needs no padding.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addBoolArray(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_8);
}

/**
 * Adds an array of `count` int16s, aligned to 2 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addInt16Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_16);
}

/**
 * Adds an array of `count` uint16s, aligned to 2 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addUint16Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_16);
}

/**
 * Adds an array of `count` float16s, aligned to 2 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addFloat16Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_16);
}

/**
 * Adds an array of `count` int32s, aligned to 4 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addInt32Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_32);
}

/**
 * Adds an array of `count` uint32s, aligned to 4 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addUint32Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_32);
}

/**
 * Adds an array of `count` float32s, aligned to 4 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addFloat32Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_32);
}

/**
 * Adds an array of `count` int64s, aligned to 8 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addInt64Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_64);
}

/**
 * Adds an array of `count` uint64s, aligned to 8 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addUint64Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_64);
}

/**
 * Adds an array of `count` float64s, aligned to 8 bytes.
 *
 * @throws {RangeError} If `count` isn't a non-negative integer.
 */
export function addFloat64Array(sizer: TableSizer, count: number): void {
    addTypedArray(sizer, count, SIZEOF_64);
}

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
