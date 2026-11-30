import {
    IS_LITTLE_ENDIAN,
    SIZEOF_16,
    SIZEOF_32,
    SIZEOF_64
} from './constants.ts';
import { toUint8Array } from './converters.ts';
import { byteOrderSwap } from './endianness.ts';
import type { TypedArray } from './types.ts';

// Writes `count` elements of an array, little-endian, at `position` in
// `bytes`: TableWriter writes every array with these, once it has checked
// that `count` elements fit, and then writes its count. A typed array of the
// element type is copied as bytes, and any other array-like converted as the
// typed array's constructor would.
//
// The count is the length that the caller checked, rather than read again:
// the view that an aligned array is written through starts at `position` in
// the bytes' buffer, so a length that grew in between would reach past bytes
// that are part of a larger buffer. A longer array-like throws a RangeError
// before any element is written, as a typed array's set() throws for a longer
// source.
//
// Each is written out for one element type, so that each conversion and
// typed array construction sees one type and stays monomorphic, whatever
// other types the program writes. Each writes through a typed array view
// with `set()`, which converts any array-like in a built-in. A JS loop
// instead would share its type feedback between callers: once a loop had
// seen typed arrays and JS arrays, writing 27,028 floats from a `number[]`
// took 130–180 µs, against 14–20 µs for the built-in.

export function setInt8Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Int8Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;
    new Int8Array(bytes.buffer, byteOffset, count).set(values);
}

export function setUint8Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Uint8Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;
    new Uint8Array(bytes.buffer, byteOffset, count).set(values);
}

export function setInt16Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Int16Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_16 === 0) {
        new Int16Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof Int16Array ? values : new Int16Array(values)
        );
    }
}

export function setUint16Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Uint16Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_16 === 0) {
        new Uint16Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof Uint16Array ? values : new Uint16Array(values)
        );
    }
}

export function setInt32Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Int32Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_32 === 0) {
        new Int32Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof Int32Array ? values : new Int32Array(values)
        );
    }
}

export function setUint32Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Uint32Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_32 === 0) {
        new Uint32Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof Uint32Array ? values : new Uint32Array(values)
        );
    }
}

export function setInt64Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<bigint> | BigInt64Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_64 === 0) {
        new BigInt64Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof BigInt64Array ? values : new BigInt64Array(values)
        );
    }
}

export function setUint64Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<bigint> | BigUint64Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_64 === 0) {
        new BigUint64Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof BigUint64Array
                ? values
                : new BigUint64Array(values)
        );
    }
}

// A `number[]` is rounded to float16s as `TableWriter.setFloat16()` rounds
// each value, and so is any typed array but a Float16Array, which is copied
// as its bytes, NaNs' payloads too. A typed array's `set()` and constructor
// round as `DataView.setFloat16()` does, but ECMAScript leaves the bits of a
// NaN to the engine: JavaScriptCore keeps the top bits of the payload of a
// Float64Array's NaN, and its sign, so the NaNs are made the quiet NaN after.
export function setFloat16Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Float16Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;
    const converted = !(values instanceof Float16Array);

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_16 === 0) {
        new Float16Array(bytes.buffer, byteOffset, count).set(values);

        if (converted) {
            quietNaNs(bytes.buffer, byteOffset, count);
        }
    } else {
        const elements = converted ? new Float16Array(values) : values;

        if (converted) {
            quietNaNs(elements.buffer, 0, count);
        }

        copyElements(bytes, position, count, elements);
    }
}

/**
 * Replaces the bits of each NaN among the `count` float16s at `byteOffset`
 * in `buffer`, which is a multiple of 2, in the host's byte order, with the
 * quiet NaN's, 0x7e00, as `float16Bits()` writes a NaN.
 *
 * Few arrays hold a NaN, so the float16s are first searched two at a time,
 * as 32-bit words, for an exponent of all ones, which a NaN and an infinity
 * have. `TableWriter` then wrote 1,000 float16s from a `number[]` in 1.9 µs
 * rather than the 1.55 µs that it took without the search, in Node 26 on an
 * Apple M2 Pro, where a search of each float16 took 2.2 µs.
 */
function quietNaNs(
    buffer: ArrayBufferLike,
    byteOffset: number,
    count: number
): void {
    if (count === 0) {
        return;
    }

    const bits = new Uint16Array(buffer, byteOffset, count);

    // The words start at a multiple of 4, after the first float16 if need
    // be, and leave the last float16 when it has no pair
    const first = byteOffset % SIZEOF_32 === 0 ? 0 : 1;
    const paired = count - first;
    const words = new Uint32Array(
        buffer,
        byteOffset + first * SIZEOF_16,
        paired >> 1
    );

    // Adding 0x0400 to an exponent's 5 bits carries into the sign's bit
    // only when they're all ones, and never into the other float16
    let found = 0;
    for (let index = 0; index < words.length; index++) {
        found |= ((words[index] & 0x7c00_7c00) + 0x0400_0400) & 0x8000_8000;
    }
    if (first !== 0) {
        found |= (bits[0] & 0x7c00) + 0x0400;
    }
    if (paired % 2 !== 0) {
        found |= (bits[count - 1] & 0x7c00) + 0x0400;
    }
    if ((found & 0x8000_8000) === 0) {
        return;
    }

    for (let index = 0; index < count; index++) {
        // An exponent of all ones with a fraction, which only a NaN has
        if ((bits[index] & 0x7fff) > 0x7c00) {
            bits[index] = 0x7e00;
        }
    }
}

export function setFloat32Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Float32Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_32 === 0) {
        new Float32Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof Float32Array ? values : new Float32Array(values)
        );
    }
}

export function setFloat64Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Float64Array,
    count: number
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_64 === 0) {
        new Float64Array(bytes.buffer, byteOffset, count).set(values);
    } else {
        copyElements(
            bytes,
            position,
            count,
            values instanceof Float64Array ? values : new Float64Array(values)
        );
    }
}

/**
 * Copies the elements' bytes in little-endian order, for a destination that a
 * view can't start at or a big-endian host
 */
function copyElements(
    bytes: Uint8Array,
    position: number,
    count: number,
    values: TypedArray
): void {
    if (values.length > count) {
        throw new RangeError(
            `An array of ${count} elements held ${values.length} when it was written`
        );
    }

    const destination = bytes.subarray(position, position + values.byteLength);

    if (IS_LITTLE_ENDIAN) {
        destination.set(toUint8Array(values));
    } else {
        byteOrderSwap(
            toUint8Array(values),
            destination,
            values.BYTES_PER_ELEMENT
        );
    }
}
