import { utf8Length } from './encoding.ts';
import { padding } from './layout.ts';
import type { ElementSize, OffsetSize } from './types.ts';

// How `TableBuilder` and `TableSizer` count a field's bytes, and
// `TableWriter` a vector's. The builder counts offsets from the start of
// the table that it's recording, and the sizer counts positions, less the
// start of the table that it's sizing.
// TurboFan inlines a function of up to 30 bytes of bytecode without
// charging it to the 920 bytes that it inlines into a caller, such as a
// size that tafla-gen generates, so each stays within those 30 bytes, but
// for `stringVectorBytes()`, whose loop its callers held before.

/**
 * The bytes of an array field of `byteLength` bytes of elements, at
 * `offset` from the start of its table: its count, of `offsetSize` bytes,
 * the padding that aligns its elements to `alignment` from the table's
 * start, and its elements
 */
export function arrayBytes(
    offset: number,
    offsetSize: OffsetSize,
    byteLength: number,
    alignment: ElementSize
): number {
    return offsetSize + padding(offset + offsetSize, alignment) + byteLength;
}

/**
 * The bytes of a string field: its length, of `offsetSize` bytes, and its
 * UTF-8, with lone surrogates replaced by U+FFFD
 */
export function stringBytes(string: string, offsetSize: OffsetSize): number {
    return offsetSize + utf8Length(string);
}

/**
 * The bytes of a vector of `count` tables before its items: its count and
 * the end of each item, of `offsetSize` bytes each. It's exact for any count
 * that's a safe integer, since the sum is at most 2^53, and `offsetSize` a
 * power of two.
 */
export function vectorBytes(count: number, offsetSize: OffsetSize): number {
    return (count + 1) * offsetSize;
}

/**
 * The bytes of a vector of `strings`: its count and the end of each string,
 * of `offsetSize` bytes each, and each string's UTF-8, with lone surrogates
 * replaced by U+FFFD
 */
export function stringVectorBytes(
    strings: readonly string[],
    offsetSize: OffsetSize
): number {
    const count = strings.length;

    let length = vectorBytes(count, offsetSize);
    for (let i = 0; i < count; i++) {
        length += utf8Length(strings[i]);
    }

    return length;
}
