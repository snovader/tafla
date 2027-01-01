import { SHORT_STRING } from './constants.ts';
import { stringDoesNotFit } from './errors.ts';

const encoder = /* @__PURE__ */ new TextEncoder();

/** Allocated on the first length that needs `TextEncoder.encodeInto()` */
let scratch: Uint8Array | undefined;

// The longest string whose ASCII prefix is written a byte at a time
export const ASCII_LIMIT = 48;

/** The most UTF-16 code units to count before using TextEncoder. */
export { SHORT_STRING as COUNT_LIMIT };

/** The most units after the ASCII that always go to the short loop */
export const LOOP_LIMIT = SHORT_STRING;

/**
 * Writes the whole string, including any ASCII already written. This build
 * always accepts a string above its loop limit, whatever the prefix length.
 */
export function writeBulkUtf8(
    string: string,
    bytes: Uint8Array,
    position: number,
    _ascii: number
): number | undefined {
    const { read, written } = encoder.encodeInto(
        string,
        bytes.subarray(position)
    );
    if (read !== string.length) {
        return written + encodeRest(string, read, bytes, position, written);
    }

    return written;
}

/**
 * Writes the rest of `string`, from its `read`th UTF-16 code unit, after the
 * `written` bytes at `position` in `bytes` at which `TextEncoder.encodeInto()`
 * stopped, and returns the number of bytes in the rest.
 *
 * From Node 25.4, `encodeInto()` can stop before characters that fit, as
 * https://github.com/nodejs/node/issues/65994 reports. Near the end of the
 * bytes, it counts 3 bytes for characters that take 2, U+0400 to U+07FF and,
 * in a string that V8 holds as Latin-1 on a host whose `char` is signed,
 * U+0080 to U+00FF, and 6 for a surrogate pair, which takes 4. In bytes of
 * exactly a string's UTF-8 length, it then leaves out the last unit of some
 * strings of more than 256 units with such characters, such as
 * `'aé'.repeat(133) + 'a'`. It never stops within a surrogate pair, so the
 * rest starts at a code point.
 *
 * @throws {RangeError} If the rest doesn't fit in `bytes`.
 */
function encodeRest(
    string: string,
    read: number,
    bytes: Uint8Array,
    position: number,
    written: number
): number {
    const start = position + written;
    const available = bytes.length - start;

    // Each unit takes at least a byte, so a rest of more units than there
    // are bytes left doesn't fit, and isn't encoded to find that out
    if (string.length - read <= available) {
        const rest = encoder.encode(string.slice(read));
        if (rest.length <= available) {
            bytes.set(rest, start);
            return rest.length;
        }
    }

    throw stringDoesNotFit(string.length, bytes.length - position);
}

/**
 * Counts a long string with the supplied counter up to its limit in UTF-16
 * code units. For other strings, counts the bytes that
 * `TextEncoder.encodeInto()` writes of it into `scratch`, which it leaves
 * to be overwritten. A string that doesn't fit is encoded part by part, each
 * from where `encodeInto()` stopped, which is never within a surrogate
 * pair, wherever https://github.com/nodejs/node/issues/65994 makes it stop.
 *
 * In Node 27, it counted 65 and 1,024 characters of ASCII in 39 and 54 ns,
 * where the loop took 83 and 1,205 ns, at 1.2 ns a character, and 128
 * characters of 3 bytes in 111 ns rather than 228. Past 32 characters of
 * ASCII it takes less time than the loop: with 32 as the limit rather than
 * 64, tables of 16 strings of 40 and 64 characters took 0.86–0.93 and
 * 0.69–0.77 times as long to write in Node 24, 26 and 27. In Node 24, whose
 * `encodeInto()` takes 2–2.5 ns for each character outside Latin-1, it
 * takes 1.4–1.6 times as long as the loop for strings of those, such as
 * 1.18 times as long to write 16 strings of 48 characters of 3 bytes, and
 * as little as in Node 27 for ASCII.
 *
 * Keep the two paths in one function. With a separate fallback, V8
 * inlined the small counter differently in serializeInto(), which took
 * longer in Node 24, 26 and 27 after warming serialize().
 */
export function createLongUtf8Length(
    byteLength?: (string: string) => number,
    limit = 0
): (string: string) => number {
    return function longUtf8Length(string: string): number {
        if (byteLength !== undefined && string.length <= limit) {
            return byteLength(string);
        }

        scratch ??= new Uint8Array(4096);
        let { read, written } = encoder.encodeInto(string, scratch);
        let length = written;

        let rest = string;
        while (read < rest.length) {
            rest = rest.slice(read);
            ({ read, written } = encoder.encodeInto(rest, scratch));
            length += written;
        }

        return length;
    };
}

export const longUtf8Length = /* @__PURE__ */ createLongUtf8Length();
