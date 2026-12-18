import { isCount } from './layout.ts';
import type { OffsetSize } from './types.ts';

// The most bytes that a field can take, from what's known before it's
// written: its count, or its strings' UTF-16 code units, 3 bytes of UTF-8
// for each. The code that tafla-gen generates adds them up to the room of
// a message, and when the caller's bytes have that room, writes it forward
// into them with `TableWriter.forward()`, each string encoded once, straight
// into the table, without counting its UTF-8 first.

/** The most bytes of UTF-8 that a UTF-16 code unit takes */
const MAX_UNIT_BYTES = 3;

/**
 * The bytes of the elements of an array of `count` elements of `size`
 * bytes, or NaN when `count` isn't a non-negative integer, so that a room
 * that adds it fits no bytes, and the message is written with a sizer,
 * which throws for the count before it writes any byte.
 *
 * It's for the code that tafla-gen generates, and may change with it.
 */
export function arrayRoom(count: number, size: number): number {
    return isCount(count) ? count * size : Number.NaN;
}

/**
 * The most bytes that a vector of `strings` takes in a table of offsets of
 * `offsetSize` bytes: its count, the end of each string, and 3 bytes for
 * each UTF-16 code unit of them.
 *
 * It's for the code that tafla-gen generates, and may change with it.
 */
export function stringVectorRoom(
    strings: readonly string[],
    offsetSize: OffsetSize
): number {
    const count = strings.length;

    let units = 0;
    for (let i = 0; i < count; i++) {
        units += strings[i].length;
    }

    return (count + 1) * offsetSize + MAX_UNIT_BYTES * units;
}
