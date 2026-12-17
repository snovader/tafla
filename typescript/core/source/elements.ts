import {
    IS_LITTLE_ENDIAN,
    SIZEOF_16,
    SIZEOF_32,
    SIZEOF_64
} from './constants.ts';
import { toUint8Array } from './converters.ts';
import { byteOrderSwap } from './endianness.ts';
import type { ElementSize, TypedArray } from './types.ts';

// Writes `count` elements of an array, little-endian, at `position` in
// `bytes`: TableWriter writes every array with these, once it has checked
// that `count` elements fit, and then writes its count. A typed array of the
// element type is copied as bytes, and any other array-like converted as the
// typed array's constructor would.
//
// The count is the length that the caller checked, rather than read again: the
// view that an aligned array is written through starts at `position` in the
// bytes' buffer, so a length that grew in between would reach past bytes that
// are part of a larger buffer.
//
// The values are copied by `set()`, which copies a typed array's own elements,
// and reads any other array-like's length again. A longer array-like throws a
// RangeError before any element is written, as `set()` throws for a longer
// source. A shorter one, such as a `Proxy` whose length changes between the
// reads, or a typed array whose `length` property says it holds more than it
// does, leaves the elements after it as the bytes were: zero in new bytes, or
// the caller's own in theirs.
//
// A writer into a scratch's bytes, which may hold another caller's message,
// passes `once`. A typed array must then hold `count` elements by its own
// length, which `%TypedArray%`'s getter reads, or the functions throw a
// RangeError before any is written, and any other array-like is read once,
// value by value, to `count`, with a value that it doesn't hold written as
// `set()` writes a missing one, as NaN or 0. The check took 1.06–1.09 times
// the time to lend the document of 100 rows, and the loop 1.01–1.04 times with
// `number[]` columns. Reading every array-like that way took 1.43–1.53 times
// the time of a document of 100,000 rows of `number[]` columns, and checking
// every typed array 1.02–1.06 times the time to write the document of 100
// rows; a table in a scratch is 64 KiB at most, and its loop sees no typed
// arrays, so it shares no type feedback with them, as below. Neither copy
// writes the bytes before it, which may be of the same buffer as the values.
//
// The bundle inlines setElements into each of its callers so that each
// conversion and typed array construction sees one type, whatever other
// types the program writes. The view's `set()` converts any array-like in
// a built-in. A JS loop would share type feedback between callers: once it had
// seen typed arrays and JS arrays, writing 27,028 floats from a `number[]`
// took 130–180 µs, against 14–20 µs for the built-in.

export function setInt8Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Int8Array,
    count: number,
    once: boolean
): void {
    const byteOffset = bytes.byteOffset + position;
    const target = new Int8Array(bytes.buffer, byteOffset, count);
    if (!once) {
        target.set(values);
    } else if (ArrayBuffer.isView(values)) {
        assertHolds(values, count);
        target.set(values);
    } else {
        for (let i = 0; i < count; i++) {
            target[i] = values[i];
        }
    }
}

export function setUint8Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Uint8Array,
    count: number,
    once: boolean
): void {
    const byteOffset = bytes.byteOffset + position;
    const target = new Uint8Array(bytes.buffer, byteOffset, count);
    if (!once) {
        target.set(values);
    } else if (ArrayBuffer.isView(values)) {
        assertHolds(values, count);
        target.set(values);
    } else {
        for (let i = 0; i < count; i++) {
            target[i] = values[i];
        }
    }
}

export function setInt16Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Int16Array,
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, Int16Array, SIZEOF_16);
}

export function setUint16Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Uint16Array,
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, Uint16Array, SIZEOF_16);
}

export function setInt32Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Int32Array,
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, Int32Array, SIZEOF_32);
}

export function setUint32Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Uint32Array,
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, Uint32Array, SIZEOF_32);
}

export function setInt64Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<bigint> | BigInt64Array,
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, BigInt64Array, SIZEOF_64);
}

export function setUint64Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<bigint> | BigUint64Array,
    count: number,
    once: boolean
): void {
    setElements(
        bytes,
        position,
        values,
        count,
        once,
        BigUint64Array,
        SIZEOF_64
    );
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
    count: number,
    once: boolean
): void {
    const byteOffset = bytes.byteOffset + position;
    const converted = !(values instanceof Float16Array);

    if (IS_LITTLE_ENDIAN && byteOffset % SIZEOF_16 === 0) {
        const target = new Float16Array(bytes.buffer, byteOffset, count);
        if (!once) {
            target.set(values);
        } else if (ArrayBuffer.isView(values)) {
            assertHolds(values, count);
            target.set(values);
        } else {
            for (let i = 0; i < count; i++) {
                target[i] = values[i];
            }
        }

        if (converted) {
            quietNaNs(bytes.buffer, byteOffset, count);
        }
    } else {
        const elements = converted ? new Float16Array(values) : values;
        assertHolds(elements, count);

        if (converted) {
            quietNaNs(elements.buffer, 0, count);
        }

        copyElements(bytes, position, elements);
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
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, Float32Array, SIZEOF_32);
}

export function setFloat64Elements(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<number> | Float64Array,
    count: number,
    once: boolean
): void {
    setElements(bytes, position, values, count, once, Float64Array, SIZEOF_64);
}

interface ElementArrayConstructor<T extends number | bigint> {
    new (values: ArrayLike<T>): TypedArray;
    new (
        buffer: ArrayBufferLike,
        byteOffset: number,
        length: number
    ): TypedArray & {
        set(values: ArrayLike<T>): void;
    };
}

/* @inline */
function setElements<T extends number | bigint>(
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<T>,
    count: number,
    once: boolean,
    ArrayType: ElementArrayConstructor<T>,
    elementSize: ElementSize
): void {
    const byteOffset = bytes.byteOffset + position;

    if (IS_LITTLE_ENDIAN && byteOffset % elementSize === 0) {
        const target = new ArrayType(bytes.buffer, byteOffset, count);
        if (!once) {
            target.set(values);
        } else if (ArrayBuffer.isView(values)) {
            assertHolds(values, count);
            target.set(values);
        } else {
            for (let i = 0; i < count; i++) {
                target[i] = values[i];
            }
        }
    } else {
        const elements =
            values instanceof ArrayType ? values : new ArrayType(values);
        assertHolds(elements, count);
        copyElements(bytes, position, elements);
    }
}

/** `%TypedArray%.prototype`'s `length`, whose getter gives the length that `set()` copies */
const TYPED_ARRAY_LENGTH = Object.getOwnPropertyDescriptor(
    Object.getPrototypeOf(Int8Array.prototype) as object,
    'length'
);

// oxlint-disable-next-line typescript/unbound-method -- it's called on a typed array with call()
const typedArrayLength = TYPED_ARRAY_LENGTH!.get as (this: object) => number;

/**
 * Throws unless `elements` hold `count`, by their own length, which a
 * `length` property of theirs doesn't hide
 *
 * @throws {RangeError} If they hold other than `count`.
 */
function assertHolds(elements: object, count: number): void {
    const length = typedArrayLength.call(elements);
    if (length !== count) {
        throw heldError(count, length);
    }
}

function heldError(count: number, length: number): RangeError {
    return new RangeError(
        `An array of ${count} elements held ${length} when it was written`
    );
}

/**
 * Copies the elements' bytes in little-endian order, for a destination that a
 * view can't start at or a big-endian host
 */
function copyElements(
    bytes: Uint8Array,
    position: number,
    values: TypedArray
): void {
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
