import { Buffer } from 'node:buffer';
import { MAX_CHARACTER_BYTES, SHORT_STRING } from './constants.ts';
import {
    createLongUtf8Length,
    writeBulkUtf8 as writeWithEncoder,
    ASCII_LIMIT as PORTABLE_ASCII_LIMIT
} from './encoding.isomorphic.ts';

// Cache the method for both counting and checking a near-full write.
// The pure call lets a reader's bundle drop the property read that
// would otherwise keep node:buffer.
const bufferByteLength = /* @__PURE__ */ getBufferByteLength();

function getBufferByteLength(): typeof Buffer.byteLength {
    return (Buffer as Pick<typeof Buffer, 'byteLength'>).byteLength;
}

// Function.call takes the last overload of Buffer.write, which requires
// a length. Check the offset-only call against the Node method below.
type WriteUtf8 = (this: Uint8Array, value: string, offset: number) => number;

// Before Node 24.13.1 and 25.5, write() calls a method on its receiver
// that plain Uint8Arrays lack. Check once, on an ordinary Uint8Array.
const bufferWrite = /* @__PURE__ */ findBufferWrite();

function findBufferWrite(): WriteUtf8 | undefined {
    // @types/node types the instance methods but leaves the prototype as any.
    const write: WriteUtf8 = (Buffer.prototype as Pick<Buffer, 'write'>).write;

    try {
        const bytes = new Uint8Array(MAX_CHARACTER_BYTES);
        const written = write.call(bytes, 'a\u00e9', 1);
        const valid =
            written === 3 &&
            bytes[0] === 0 &&
            bytes[1] === 0x61 &&
            bytes[2] === 0xc3 &&
            bytes[3] === 0xa9 &&
            bufferByteLength('a\u00e9\ud800', 'utf8') === 6;

        return valid ? write : undefined;
    } catch {
        return undefined;
    }
}

/**
 * The longest string whose ASCII `encodeInto()` writes a byte at a time, in
 * UTF-16 code units: 48 where `TextEncoder` writes the longer ones, and 32
 * where `Buffer` does, which writes 33 characters and more in less time than
 * the loop.
 *
 * It's no lower than {@link SHORT_STRING}, so that `encodeIntoOutOfLine()`
 * knows where the ASCII ends in every string that it may write a unit at a
 * time. With a limit of 24, a string of 25 to 32 units went to `Buffer`
 * whenever its first unit was below U+0100, whatever came after it: tables
 * of 16 strings of 27 to 30 characters with one of 3 bytes took 1.27–1.55
 * times as long to write in Node 24 and 26, and of 28 characters of ASCII
 * 0.99–1.11 times.
 */
export const ASCII_LIMIT =
    bufferWrite === undefined ? PORTABLE_ASCII_LIMIT : SHORT_STRING;

/**
 * The longest rest of a string after its ASCII that `encodeInto()` writes a
 * unit at a time when `Buffer` could write the string, and the rest's first
 * unit is below U+0100, in UTF-16 code units. V8 holds a string of such
 * units in a byte each, and `Buffer` wrote one of 16, 24 and 32 units in
 * 25–38 ns in Node 26 and 27, where the loop took 27–32, 38–45 and 52–65 ns.
 * A string with a unit from U+0100, which V8 holds in two bytes a unit, took
 * `Buffer` 61–78 ns at 24 and 33 units, and the loop 38–58 ns, so one whose
 * first unit outside ASCII is such a unit is left to the loop as before. A
 * string with a unit below U+0100 before one from U+0100 is taken for the
 * first kind, and written by `Buffer` in that longer time.
 *
 * It's the rest that counts, since `Buffer` writes the string from its
 * start, over the ASCII that `encodeInto()` wrote: by the string's length,
 * tables of 16 strings of 20 characters, the last of 2 bytes, took 1.37–1.45
 * times as long to write in Node 24 and 26.
 *
 * With `Buffer`, tables of 16 strings of 32 characters of 2 bytes are
 * written in 0.78–0.81 times the time in Node 26 and 27, and of 28 with
 * every other of 2 bytes in 0.89–0.93. Of 18 characters of 2 bytes they
 * take as long as with the loop there, and 1.12–1.17 times as long in Node
 * 24, whose loss the limit accepts for the gain of the later versions from
 * 20 units.
 */
export const LOOP_LIMIT = 16;

/** The first UTF-16 code unit that V8 can't hold in a byte */
const TWO_BYTE_UNIT = 0x100;

/**
 * The longest string that `longUtf8Length()` counts with
 * `Buffer.byteLength()`, in UTF-16 code units. It counted 24 to 64 characters
 * in 18–25 ns in Node 26 and 27, against 35–72 ns by encoding into scratch.
 * For 1,024 characters of ASCII, Node 24 took 166 ns with it and 47 ns
 * by encoding them.
 */
const BYTE_LENGTH_STRING = 256;

export const longUtf8Length = /* @__PURE__ */ createLongUtf8Length(
    bufferWrite === undefined ? undefined : bufferByteLength,
    BYTE_LENGTH_STRING
);

/**
 * Writes at a position without making a subarray. Writing 16 strings of
 * 33 to 256 ASCII characters took 25–30 ns a string in Node 26 and 27,
 * against 61–72 ns with TextEncoder. Returns undefined to continue the
 * short loop after the ASCII prefix.
 */
export function writeBulkUtf8(
    string: string,
    bytes: Uint8Array,
    position: number,
    ascii: number
): number | undefined {
    const long = string.length - ascii > SHORT_STRING;

    if (
        bufferWrite !== undefined &&
        (long || string.charCodeAt(ascii) < TWO_BYTE_UNIT)
    ) {
        const room = bytes.length - position;
        if (room >= string.length) {
            // The defaults are UTF-8 and the remaining room. Passing the
            // length makes Node validate it too, leaving V8 less room to
            // inline the write when string tables warm up first.
            const written = bufferWrite.call(bytes, string, position);

            // write() stops before a character that doesn't fit. Room for
            // any character proves the write was complete. Near the end,
            // check the exact length and leave a short write to the
            // encoder or loop below, which reports the error.
            if (
                room - written >= MAX_CHARACTER_BYTES ||
                bufferByteLength(string, 'utf8') === written
            ) {
                return written;
            }
        }
    }

    return long ? writeWithEncoder(string, bytes, position, ascii) : undefined;
}
