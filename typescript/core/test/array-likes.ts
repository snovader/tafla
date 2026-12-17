import type { ScalarType } from './conformance/description.ts';

/**
 * An array-like of `values` whose length reads as `counted` the first time,
 * as a setter counts it, and as the length of `values` after, as if it grew
 * in between
 */
export function growing<T>(values: T[], counted: number): ArrayLike<T> {
    let reads = 0;
    const arrayLike: { [index: number]: T; length: number } = {
        get length(): number {
            reads++;
            return reads === 1 ? counted : values.length;
        }
    };
    for (let i = 0; i < values.length; i++) {
        arrayLike[i] = values[i];
    }

    return arrayLike;
}

type Element = number | bigint;

const TYPED_ARRAYS: Record<
    ScalarType,
    { from(values: Iterable<Element>): ArrayLike<Element> }
> = {
    int8: Int8Array,
    uint8: Uint8Array,
    int16: Int16Array,
    uint16: Uint16Array,
    int32: Int32Array,
    uint32: Uint32Array,
    int64: BigInt64Array,
    uint64: BigUint64Array,
    float16: Float16Array,
    float32: Float32Array,
    float64: Float64Array
};

/** A typed array of `type`'s elements that holds `values` */
export function typedArrayOf(
    type: ScalarType,
    values: Element[]
): ArrayLike<Element> {
    return TYPED_ARRAYS[type].from(values);
}

/**
 * `values`, a typed array, with properties of its own that say it holds
 * half its bytes, from another offset of another buffer, while its length
 * stays its own
 */
export function misdescribed(values: ArrayLike<Element>): ArrayLike<Element> {
    const typed = values as Uint8Array;
    return Object.defineProperties(typed, {
        buffer: { value: new ArrayBuffer(64) },
        byteOffset: { value: 8 },
        byteLength: { value: typed.byteLength >> 1 }
    });
}

/** `values` behind a `Proxy` that reads each of their properties on them */
export function proxied(values: ArrayLike<Element>): ArrayLike<Element> {
    return new Proxy(values, {
        get: (target, key): unknown => Reflect.get(target, key) as unknown
    });
}

/** A `DataView` of other bytes that holds `values` as an array-like does */
export function dataViewOf(values: ArrayLike<Element>): ArrayLike<Element> {
    return Object.assign(new DataView(new ArrayBuffer(8)), Array.from(values), {
        length: values.length
    });
}
