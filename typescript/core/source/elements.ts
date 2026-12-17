import {
    IS_LITTLE_ENDIAN,
    SIZEOF_16,
    SIZEOF_32,
    SIZEOF_64
} from './constants.ts';
import { byteOrderSwap } from './endianness.ts';
import type { ElementSize, TypedArray } from './types.ts';

// Writes `count` elements of an array, little-endian, at `position` in
// `bytes`: TableWriter writes every array with these, once it has checked that
// `count` elements fit, and then writes its count. They're written in place by
// a typed array's `set()` where a view of the elements can start at
// `position`. Elsewhere, on a big-endian host or at a position that isn't a
// multiple of their size, a typed array of the element type is copied as its
// bytes, and any other array is written by `set()` into new elements, whose
// bytes are copied, so that each is written as it's written in place.
//
// The count is the length that the caller checked, rather than read again: the
// view that an aligned array is written through starts at `position` in the
// bytes' buffer, so a length that grew in between would reach past bytes that
// are part of a larger buffer.
//
// A typed array is told from other array-likes by `%TypedArray%.prototype`'s
// getters, which give its name, length, buffer and offset whatever properties
// it has of its own, and give no typed array's name for a `Proxy` of one or a
// `DataView`, which are written as other array-likes. `set()` copies a typed
// array to its own length, and reads any other array-like's length again. One
// that reads longer than `count` throws a RangeError before any element is
// written. One that reads shorter, as a `Proxy` whose length changes between
// the reads or a typed array whose `length` property says it holds more than
// it does, leaves the elements after it as the bytes were where they're
// written in place, zero in new bytes or the caller's own in theirs, and zero
// elsewhere. A value missing from an array of 64-bit integers throws a
// TypeError, as `set()` throws converting undefined to a BigInt.  Telling a
// typed array by those getters, rather than by `ArrayBuffer.isView()` and its
// properties, took 1.03–1.05 times the time to lend the document of 100 rows,
// and 1.09–1.16 times the time to write it into bytes that start at an odd
// offset, where its arrays are copied, and no more elsewhere.
//
// A writer into a scratch's bytes, which may hold another caller's message,
// passes `once`. A typed array must then hold `count` elements by its own
// length, or the functions throw a RangeError before any is written, and any
// other array-like is read once, value by value, to `count`, with a value that
// it doesn't hold written as `set()` writes a missing one, as NaN or 0, or for
// 64-bit integers a TypeError. The check took 1.06–1.09 times the time to lend
// the document of 100 rows, and the loop 1.01–1.04 times with `number[]`
// columns. Reading every array-like that way took 1.43–1.53 times the time of
// a document of 100,000 rows of `number[]` columns, and checking every typed
// array 1.02–1.06 times the time to write the document of 100 rows; a table in
// a scratch is 64 KiB at most, and its loop sees no typed arrays, so it shares
// no type feedback with them, as below. Neither copy writes the bytes before
// it, which may be of the same buffer as the values.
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
    } else if (isTypedArray(values)) {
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
    } else if (isTypedArray(values)) {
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
    const aligned = IS_LITTLE_ENDIAN && byteOffset % SIZEOF_16 === 0;
    const float16s = typedArrayName.call(values) === 'Float16Array';

    if (!aligned && float16s) {
        if (once) {
            assertHolds(values, count);
        }
        copyElements(bytes, position, count, SIZEOF_16, values);
    } else {
        const target = aligned
            ? new Float16Array(bytes.buffer, byteOffset, count)
            : new Float16Array(count);
        if (!once) {
            target.set(values);
        } else if (isTypedArray(values)) {
            assertHolds(values, count);
            target.set(values);
        } else {
            for (let i = 0; i < count; i++) {
                target[i] = values[i];
            }
        }

        if (!float16s) {
            quietNaNs(target.buffer, target.byteOffset, count);
        }
        if (!aligned) {
            copyElements(bytes, position, count, SIZEOF_16, target);
        }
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
    new (length: number): TypedArray & { set(values: ArrayLike<T>): void };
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
    const aligned = IS_LITTLE_ENDIAN && byteOffset % elementSize === 0;

    if (!aligned && typedArrayName.call(values) === ArrayType.name) {
        if (once) {
            assertHolds(values, count);
        }
        copyElements(bytes, position, count, elementSize, values);
    } else {
        // Written in place where a view can start at the elements, and
        // otherwise into new ones, whose bytes are copied after
        const target = aligned
            ? new ArrayType(bytes.buffer, byteOffset, count)
            : new ArrayType(count);
        if (!once) {
            target.set(values);
        } else if (isTypedArray(values)) {
            assertHolds(values, count);
            target.set(values);
        } else {
            for (let i = 0; i < count; i++) {
                target[i] = values[i];
            }
        }

        if (!aligned) {
            copyElements(bytes, position, count, elementSize, target);
        }
    }
}

const TYPED_ARRAY_PROTOTYPE = Object.getPrototypeOf(
    Int8Array.prototype
) as object;

/**
 * A getter of `%TypedArray%.prototype`, called on a value with `call()`:
 * properties of a typed array's own, or of a `Proxy` of one, don't change
 * what it gives
 */
function typedArrayGetter(key: PropertyKey): (this: unknown) => unknown {
    const descriptor = Object.getOwnPropertyDescriptor(
        TYPED_ARRAY_PROTOTYPE,
        key
    );
    // oxlint-disable-next-line typescript/unbound-method -- it's called on a value with call()
    return descriptor!.get!;
}

/**
 * The name of a typed array's type, such as `Float64Array`, and undefined
 * for any other value, a `Proxy` of a typed array and a `DataView` included
 */
const typedArrayName = typedArrayGetter(Symbol.toStringTag) as (
    this: unknown
) => string | undefined;
/** The length that a typed array's `set()` copies */
const typedArrayLength = typedArrayGetter('length') as (
    this: unknown
) => number;
const typedArrayBuffer = typedArrayGetter('buffer') as (
    this: unknown
) => ArrayBufferLike;
const typedArrayByteOffset = typedArrayGetter('byteOffset') as (
    this: unknown
) => number;

function isTypedArray(values: unknown): boolean {
    return typedArrayName.call(values) !== undefined;
}

/**
 * Throws unless `elements`, a typed array, hold `count`, by their own
 * length
 *
 * @throws {RangeError} If they hold other than `count`.
 */
function assertHolds(elements: unknown, count: number): void {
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
 * Copies the bytes of `elements`, a typed array of the element type, in
 * little-endian order, for a destination that a view can't start at or a
 * big-endian host. Their buffer, offset and length are those that a typed
 * array's own getters give, so the copy ends where theirs does, and leaves
 * any elements that they don't hold, up to `count`, as the bytes were, as
 * `set()` leaves them.
 *
 * @throws {RangeError} If they hold more than `count`, writing nothing.
 */
function copyElements(
    bytes: Uint8Array,
    position: number,
    count: number,
    elementSize: ElementSize,
    elements: unknown
): void {
    const length = typedArrayLength.call(elements);
    if (length > count) {
        throw heldError(count, length);
    }

    const source = new Uint8Array(
        typedArrayBuffer.call(elements),
        typedArrayByteOffset.call(elements),
        length * elementSize
    );
    const destination = bytes.subarray(position, position + source.length);

    if (IS_LITTLE_ENDIAN) {
        destination.set(source);
    } else {
        byteOrderSwap(source, destination, elementSize);
    }
}
