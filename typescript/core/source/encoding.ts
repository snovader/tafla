import {
    longUtf8Length,
    writeBulkUtf8,
    ASCII_LIMIT,
    LOOP_LIMIT
} from '#platform/encoding';
import { SHORT_STRING } from './constants.ts';
import { invalidUtf8, stringDoesNotFit } from './errors.ts';

// Fatal, so that invalid UTF-8 throws instead of becoming U+FFFD, and keeping
// a leading U+FEFF, which is part of the string rather than a byte order mark
const decoder = /* @__PURE__ */ new TextDecoder('utf-8', {
    fatal: true,
    ignoreBOM: true
});

/**
 * The most UTF-16 code units that `decodeUtf8()` makes a string of as the
 * arguments of one `String.fromCharCode()`, rather than from an array of
 * them, and the most bytes of ASCII that `decodeShortAscii()` leaves to it
 */
const TINY_STRING = 8;

/**
 * An array of each length up to {@link SHORT_STRING}, which
 * `decodeShortAscii()` and `decodeUtf8()` fill with a string's code units for
 * `String.fromCharCode()`, rather than an array of its own for each string
 */
const codesOfLength = /* @__PURE__ */ Array.from(
    { length: SHORT_STRING + 1 },
    (_, length) => new Array<number>(length)
);

/**
 * The UTF-16 code units of the string that `decodeUtf8()` is reading, rather
 * than an array of its own for each string. A read takes only the units that
 * it has written, so it may leave any behind.
 */
const codeUnits = /* @__PURE__ */ new Uint16Array(SHORT_STRING);

/** @throws {TypeError} If `bytes` isn't valid UTF-8. */
export function decode(bytes: Uint8Array): string {
    return decoder.decode(bytes);
}

/**
 * Decodes the bytes of a single string. Report invalid UTF-8 at its length
 * prefix for a field or at its first byte for a vector item.
 */
export function decodeString(bytes: Uint8Array, position: number): string {
    try {
        return decode(bytes);
    } catch (error) {
        throw invalidUtf8(position, error);
    }
}

/**
 * Reads the `length` bytes from `start` in `bytes`, which must lie within
 * them, as a string when they're a short string of valid UTF-8, of up to
 * {@link SHORT_STRING} bytes. Otherwise it returns `undefined`, for
 * `decode()` to read them, or to throw for them.
 *
 * Through `TableReader.getString()`, which calls it for a string that isn't
 * ASCII of 9 to {@link SHORT_STRING} bytes, tables of 16 strings of 8 to 16
 * characters with characters of 2 to 4 bytes took 0.32–0.48 times as long
 * to read as with `decode()`, in Node 24, 26 and 27.
 */
export function decodeShortUtf8(
    bytes: Uint8Array,
    start: number,
    length: number
): string | undefined {
    if (!length) {
        return '';
    }

    if (length > SHORT_STRING) {
        return undefined;
    }

    return decodeUtf8(bytes, start, length);
}

/**
 * Returns the first `length` of the UTF-16 code units, from 1 to
 * {@link TINY_STRING}, as a string, from the arguments of one
 * `String.fromCharCode()`, which takes less time than an array of them:
 * `TableReader` read tables of 16 strings of 8 characters of ASCII in
 * 0.74–0.86 times the time of `decodeShortAscii()`'s array in Node 24, 26
 * and 27.
 */
function tinyString(units: Uint16Array, length: number): string {
    // Loaded once, rather than at each call, which takes less bytecode
    const fromCharCode = String.fromCharCode;
    switch (length) {
        case 1:
            return fromCharCode(units[0]);
        case 2:
            return fromCharCode(units[0], units[1]);
        case 3:
            return fromCharCode(units[0], units[1], units[2]);
        case 4:
            return fromCharCode(units[0], units[1], units[2], units[3]);
        case 5:
            return fromCharCode(
                units[0],
                units[1],
                units[2],
                units[3],
                units[4]
            );
        case 6:
            return fromCharCode(
                units[0],
                units[1],
                units[2],
                units[3],
                units[4],
                units[5]
            );
        case 7:
            return fromCharCode(
                units[0],
                units[1],
                units[2],
                units[3],
                units[4],
                units[5],
                units[6]
            );
        default:
            return fromCharCode(
                units[0],
                units[1],
                units[2],
                units[3],
                units[4],
                units[5],
                units[6],
                units[7]
            );
    }
}

/**
 * Reads the `length` bytes from `start` in `bytes` as a string, a byte at a
 * time, when they're what a fatal decoder accepts. It returns `undefined`
 * for anything else, so that the decoder decides, and throws: a sequence
 * cut short by the end of the bytes, a byte that isn't the continuation
 * byte it should be, an overlong sequence, a surrogate, and a code point
 * past U+10FFFF.
 *
 * It's more bytecode than V8 inlines, so `decodeShortUtf8()` checks the
 * length for it, where a long string then costs no call. It reads ASCII of up
 * to {@link TINY_STRING} bytes too: with a function of its own for that, small
 * enough to inline, V8 inlined 854 bytes into `getString()` rather than 458,
 * and most processes of Node 27 took about 4 ns longer to read any string.
 */
function decodeUtf8(
    bytes: Uint8Array,
    start: number,
    length: number
): string | undefined {
    // The ASCII at the start has a loop of its own. The loop below has
    // branches that a process reading only ASCII never runs, with which V8 in
    // Node 24 and 26 repeats the checks of both arrays for every byte, so
    // that 8 bytes of ASCII took 1.5 times as long to read. It does so here
    // too if this loop's exit leads straight into the next loop, without the
    // statements between them.
    let size = 0;
    while (size < length) {
        const byte = bytes[start + size];
        if (byte >= 0x80) {
            break;
        }

        codeUnits[size++] = byte;
    }

    const end = start + length;
    let position = start + size;
    while (position < end) {
        const lead = bytes[position];

        if (lead < 0x80) {
            codeUnits[size++] = lead;
            position++;
        } else if (lead < 0xe0) {
            // 2 bytes hold U+0080 to U+07FF, so 0xC0 and 0xC1 are
            // overlong, and below them are the continuation bytes
            if (lead < 0xc2 || position + 1 >= end) {
                return undefined;
            }

            const second = bytes[position + 1];
            if ((second & 0xc0) !== 0x80) {
                return undefined;
            }

            codeUnits[size++] = ((lead & 0x1f) << 6) | (second & 0x3f);
            position += 2;
        } else if (lead < 0xf0) {
            if (position + 2 >= end) {
                return undefined;
            }

            const second = bytes[position + 1];
            const third = bytes[position + 2];
            if ((second & 0xc0) !== 0x80 || (third & 0xc0) !== 0x80) {
                return undefined;
            }

            // 3 bytes hold U+0800 to U+FFFF, but for the surrogates
            const unit =
                ((lead & 0x0f) << 12) | ((second & 0x3f) << 6) | (third & 0x3f);
            if (unit < 0x800 || (unit & 0xf800) === 0xd800) {
                return undefined;
            }

            codeUnits[size++] = unit;
            position += 3;
        } else {
            if (lead > 0xf4 || position + 3 >= end) {
                return undefined;
            }

            const second = bytes[position + 1];
            const third = bytes[position + 2];
            const fourth = bytes[position + 3];
            if (
                (second & 0xc0) !== 0x80 ||
                (third & 0xc0) !== 0x80 ||
                (fourth & 0xc0) !== 0x80
            ) {
                return undefined;
            }

            // 4 bytes hold U+10000 to U+10FFFF, as a surrogate pair
            const point =
                ((lead & 0x07) << 18) |
                ((second & 0x3f) << 12) |
                ((third & 0x3f) << 6) |
                (fourth & 0x3f);
            if (point < 0x10000 || point > 0x10ffff) {
                return undefined;
            }

            codeUnits[size++] = 0xd800 | ((point - 0x10000) >> 10);
            codeUnits[size++] = 0xdc00 | (point & 0x3ff);
            position += 4;
        }
    }

    if (size <= TINY_STRING) {
        return tinyString(codeUnits, size);
    }

    // apply() takes every element of an array, so the units go into the array
    // of their number. Shortening one array to it with pop() instead took
    // 1.15–1.2 times as long to read strings of varying lengths in Node 24,
    // 26 and 27, and apply() of a subarray() of the units 1.5–2 times.
    const codes = codesOfLength[size];
    for (let i = 0; i < size; i++) {
        codes[i] = codeUnits[i];
    }

    return String.fromCharCode.apply(null, codes);
}

/**
 * Reads the `length` bytes from `start` in `bytes`, which must lie within
 * them, as a string when they're a short ASCII string, of more than
 * {@link TINY_STRING} and up to {@link SHORT_STRING} bytes below 0x80, which
 * UTF-8 decodes to the same code points. Otherwise it returns `undefined`,
 * for `decodeShortUtf8()` or `decode()` to read them.
 *
 * Through `TableReader.getString()`, the loop read 8, 16 and 32 bytes of
 * ASCII in 30, 45 and 78 ns in Node 26, and in 28, 43 and 72 ns in Node 27,
 * where `decode()` took 84–89 ns for any of them, with a new array for each
 * string. Filling the one of its length in `codesOfLength` instead, tables of
 * 16 strings of 16 and 32 bytes of ASCII took 0.84–0.96 times as long to
 * read in Node 24, 26 and 27, and of 8 to 16 characters with characters
 * outside ASCII 0.86–0.94, since the loop no longer allocates an array for a
 * string that it then leaves to `decodeShortUtf8()`.
 *
 * A string with a byte of 0x80 or more pays for the loop until that byte,
 * and then for `decode()`: 8 ns more when it's the first of 32 bytes, and 37
 * ns when it's the last. That's why the loop stops at 32 bytes, although it
 * reads ASCII faster than `decode()` up to 44 to 48: with 40 as its limit,
 * 16 strings of 33 and 40 bytes of ASCII took 0.73–0.79 and 0.86–0.96 times
 * as long, but of 33 characters, the last of 2 bytes, 1.14–1.20, and with 48,
 * 48 bytes of ASCII took 0.99–1.08. Adding each character to a string took
 * longer than `decode()` from 16 bytes, adding 4 at a time longer than this
 * loop from 16, and `fromCharCode()` of a `subarray()` longer than this loop
 * at every length. In a loop of its own, adding the strings of 16
 * arguments of `fromCharCode()` read 33 to 48 bytes in 0.6–0.8 times the
 * time of `decode()`, but as a concatenation, which then took 0.86–1.15
 * times as long to look up in a `Map` for 33 bytes, and 1.02–1.25 for 48.
 */
export function decodeShortAscii(
    bytes: Uint8Array,
    start: number,
    length: number
): string | undefined {
    // Above TINY_STRING and up to SHORT_STRING, in one unsigned comparison:
    // with two, Node 26 read the comparison suite's record, whose string has
    // 16 bytes, in 113–118 ns rather than 100–104 in 6 of 20 processes
    if ((length - (TINY_STRING + 1)) >>> 0 > SHORT_STRING - (TINY_STRING + 1)) {
        return undefined;
    }

    // Every one of its codes is written before fromCharCode() reads them, so
    // that none is left from another string of the same length
    const codes = codesOfLength[length];
    for (let i = 0; i < length; i++) {
        const byte = bytes[start + i];
        if (byte >= 0x80) {
            return undefined;
        }

        codes[i] = byte;
    }

    return String.fromCharCode.apply(null, codes);
}

/**
 * Writes `string` as UTF-8 at `position` in `bytes`, which must have room for
 * it, with lone surrogates replaced by U+FFFD, as `TextEncoder` writes them.
 *
 * The ASCII of a string of up to {@link ASCII_LIMIT} UTF-16 code units is
 * written a byte at a time, which took 6–60 ns for up to 32 characters in
 * Node 26, against 53–67 ns for `encodeInto()`, whose `subarray()` also
 * gives a small `Uint8Array` the `ArrayBuffer` that V8 otherwise leaves out.
 * The loop took about 51 ns for 40 characters and 80 ns for 64, where
 * `encodeInto()` took 58–71 ns for either in Node 24, 26 and 27: with a limit
 * of 48 rather than 32, tables of 16 strings of 40 characters of ASCII were
 * written in 0.91–0.96 times the time, and with 64, tables of 16 strings of
 * 64 characters in 1.16–1.33.
 *
 * @returns The number of bytes written.
 * @throws {RangeError} If `bytes` are too short for the string.
 */
export function encodeInto(
    string: string,
    bytes: Uint8Array,
    position: number
): number {
    const length = string.length;

    let i = 0;
    if (length <= ASCII_LIMIT && position + length <= bytes.length) {
        while (i < length) {
            const unit = string.charCodeAt(i);
            if (unit >= 0x80) {
                break;
            }

            bytes[position + i] = unit;
            i++;
        }

        if (i === length) {
            return length;
        }
    }

    return encodeIntoOutOfLine(string, bytes, position, i);
}

/**
 * `encodeInto()` of a string that isn't short ASCII with room for it, after
 * the `ascii` units of ASCII at its start that `encodeInto()` wrote.
 *
 * Up to {@link LOOP_LIMIT} remaining UTF-16 units always go to the loop.
 * Above that limit, `writeBulkUtf8()` either writes the whole string from
 * its start or returns undefined to let the loop continue after the ASCII.
 * A typed array ignores writes past its end, so the loop checks
 * the position only after writing. On failure the bytes hold the start of
 * the string, which may end partway through a character.
 *
 * Continuing after the ASCII, rather than writing the string again from its
 * start, made tables of 16 strings of 24 characters, the last of 2 bytes,
 * take 0.70–0.73 times as long to write in Node 24, 26 and 27, and of 8 with
 * one of 2 bytes 0.91–0.94. The rest of a string of 33 to 48 units is written
 * here only when it's no longer than {@link SHORT_STRING}: writing all of it
 * made 16 strings of 48 characters of 3 bytes take 1.15–1.25 times as long in
 * Node 26 and 27, whose `TextEncoder` writes them faster than the loop.
 *
 * It's one function, of more bytecode than V8 inlines, so that the bytecode
 * that V8 inlines with `encodeInto()` is its loop over ASCII alone. With
 * the loop in a function of 415 bytes, which V8 can inline, beside the
 * encoder's, `writeUtf8()` took 1.21 times as long to write 8 characters of
 * ASCII in Node 27.
 *
 * Through `writeUtf8()` in Node 27, strings of 8 characters took 28 ns
 * rather than 66 with a character of 2 bytes among them, and 26 ns rather
 * than 75 with 3 bytes each; `TableBuilder` wrote strings of up to 32 such
 * characters in 0.48–0.82 times the time in Node 24, 26 and 27. A string of
 * 33 to 64 characters of ASCII takes 3–6 ns longer than the 60–70 ns that
 * it took with `encodeInto()` in a function small enough to inline.
 */
function encodeIntoOutOfLine(
    string: string,
    bytes: Uint8Array,
    position: number,
    ascii: number
): number {
    const length = string.length;
    const rest = length - ascii;

    if (rest > LOOP_LIMIT) {
        const written = writeBulkUtf8(string, bytes, position, ascii);
        if (written !== undefined) {
            return written;
        }
    }

    let end = position + ascii;
    for (let i = ascii; i < length; i++) {
        let unit = string.charCodeAt(i);

        if (unit < 0x80) {
            bytes[end++] = unit;
            continue;
        }

        if (unit < 0x800) {
            bytes[end] = 0xc0 | (unit >> 6);
            bytes[end + 1] = 0x80 | (unit & 0x3f);
            end += 2;
            continue;
        }

        if ((unit & 0xf800) === 0xd800) {
            // NaN past the string's end, which is no low surrogate
            const low = string.charCodeAt(i + 1);

            if (unit < 0xdc00 && (low & 0xfc00) === 0xdc00) {
                const point = 0x10000 + ((unit & 0x3ff) << 10) + (low & 0x3ff);
                bytes[end] = 0xf0 | (point >> 18);
                bytes[end + 1] = 0x80 | ((point >> 12) & 0x3f);
                bytes[end + 2] = 0x80 | ((point >> 6) & 0x3f);
                bytes[end + 3] = 0x80 | (point & 0x3f);
                end += 4;
                i++;
                continue;
            }

            unit = 0xfffd;
        }

        bytes[end] = 0xe0 | (unit >> 12);
        bytes[end + 1] = 0x80 | ((unit >> 6) & 0x3f);
        bytes[end + 2] = 0x80 | (unit & 0x3f);
        end += 3;
    }

    if (end > bytes.length) {
        throw stringDoesNotFit(length, bytes.length - position);
    }

    return end - position;
}

/**
 * The byte length of `string` in UTF-8, as `TextEncoder` writes it: a lone
 * surrogate takes the 3 bytes of U+FFFD, and a surrogate pair 4 bytes
 *
 * It counts from the first unit of 0x80 or more out of line, so that the
 * bytecode that V8 inlines into its callers is only the loop over ASCII, and
 * a string of more than {@link SHORT_STRING} units out of line too.
 */
export function utf8Length(string: string): number {
    const length = string.length;

    if (length > SHORT_STRING) {
        return longUtf8Length(string);
    }

    for (let i = 0; i < length; i++) {
        if (string.charCodeAt(i) >= 0x80) {
            return utf8LengthFrom(string, i);
        }
    }

    return length;
}

/**
 * `utf8Length()` of a string whose units before `start` are ASCII, and
 * take a byte each
 */
function utf8LengthFrom(string: string, start: number): number {
    let length = string.length;

    for (let i = start; i < string.length; i++) {
        const unit = string.charCodeAt(i);
        if (unit < 0x80) {
            continue;
        }

        if (unit < 0x800) {
            length += 1;
        } else if (
            unit < 0xdc00 &&
            unit >= 0xd800 &&
            (string.charCodeAt(i + 1) & 0xfc00) === 0xdc00
        ) {
            // The pair's two units take 4 bytes
            length += 2;
            i++;
        } else {
            length += 2;
        }
    }

    return length;
}
