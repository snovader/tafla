import { invalidUtf8 } from './errors.ts';

const encoder = /* @__PURE__ */ new TextEncoder();
// Fatal, so that invalid UTF-8 throws instead of becoming U+FFFD, and keeping
// a leading U+FEFF, which is part of the string rather than a byte order mark
const decoder = /* @__PURE__ */ new TextDecoder('utf-8', {
    fatal: true,
    ignoreBOM: true
});

/**
 * The most UTF-16 code units that `encodeInto()` writes after a string's
 * ASCII, and that `utf8Length()` counts, and the most bytes that
 * `decodeShortAscii()` and `decodeShortUtf8()` read, a unit or a byte at a
 * time
 */
const SHORT_STRING = 32;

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

/** The most bytes that a UTF-16 code unit or a surrogate pair takes in UTF-8 */
export const MAX_CHARACTER_BYTES = 4;

/** `Buffer.prototype.write()`, called on a `Uint8Array` */
type BufferWrite = (
    this: Uint8Array,
    string: string,
    offset: number,
    length: number,
    encoding: 'utf8'
) => number;

type BufferByteLength = (string: string, encoding: 'utf8') => number;

interface BufferConstructor {
    prototype?: BufferPrototype;
    byteLength?: BufferByteLength;
}

/** `Buffer.prototype.copy()`, called on a `Uint8Array` */
type BufferCopy = (
    this: Uint8Array,
    target: Uint8Array,
    targetStart: number,
    sourceStart: number,
    sourceEnd: number
) => number;

interface BufferPrototype {
    write?: BufferWrite;
    utf8Write?: unknown;
    copy?: BufferCopy;
}

/**
 * Node's `Buffer.prototype.write()`, where it writes a string's UTF-8 into
 * any `Uint8Array`, and `undefined` elsewhere, such as in a browser.
 *
 * It writes a long string at a position, where `TextEncoder.encodeInto()`
 * needs a `subarray()` that starts there, and returns an object. In Node 26
 * and 27, writing 16 strings of 33 to 256 characters of ASCII one after
 * another took 25–30 ns a string with it rather than 61–72 ns, 49 ns rather
 * than 77–84 ns for 1,024 characters, and 154–160 ns rather than 167–183 ns
 * for 256 characters of 3 bytes.
 */
const bufferWrite = /* @__PURE__ */ findBufferWrite();

/**
 * Node's `Buffer.byteLength()`, where `bufferWrite` is Node's, which counts
 * a string's UTF-8 without writing it: 18–25 ns for 24 to 64 characters in
 * Node 26 and 27, where encoding them into `scratch` took 35–72 ns
 */
const bufferByteLength =
    bufferWrite === undefined
        ? undefined
        : /* @__PURE__ */ findBufferByteLength();

function findBufferByteLength(): BufferByteLength | undefined {
    const byteLength = (globalThis as { Buffer?: BufferConstructor }).Buffer
        ?.byteLength;

    try {
        // A lone surrogate counts as the 3 bytes of U+FFFD
        return typeof byteLength === 'function' &&
            byteLength('a\u00e9\ud800', 'utf8') === 6
            ? byteLength
            : undefined;
    } catch {
        return undefined;
    }
}

/**
 * Node's `Buffer.prototype`, and `undefined` where there's no `Buffer`, or
 * one written in JavaScript for browsers, which has no `utf8Write()`, and
 * would write a string more slowly than `TextEncoder` does, and copy bytes
 * no faster than `set()`
 */
function nativeBufferPrototype(): BufferPrototype | undefined {
    const prototype = (globalThis as { Buffer?: BufferConstructor }).Buffer
        ?.prototype;

    return typeof prototype?.utf8Write === 'function' ? prototype : undefined;
}

function findBufferWrite(): BufferWrite | undefined {
    const write = nativeBufferPrototype()?.write;

    if (typeof write !== 'function') {
        return undefined;
    }

    try {
        // U+00E9 after an "a", into a Uint8Array that is no Buffer
        const bytes = new Uint8Array(MAX_CHARACTER_BYTES);
        const written = write.call(bytes, 'a\u00e9', 1, 3, 'utf8');
        const wrote =
            written === 3 &&
            bytes[0] === 0 &&
            bytes[1] === 0x61 &&
            bytes[2] === 0xc3 &&
            bytes[3] === 0xa9;

        return wrote ? write : undefined;
    } catch {
        return undefined;
    }
}

/**
 * Node's `Buffer.prototype.copy()`, where it copies a range of any
 * `Uint8Array` into another, and `undefined` elsewhere, such as in a browser
 */
export function findBufferCopy(): BufferCopy | undefined {
    const copy = nativeBufferPrototype()?.copy;

    if (typeof copy !== 'function') {
        return undefined;
    }

    try {
        // The middle two of four bytes, between Uint8Arrays that are no
        // Buffers
        const target = new Uint8Array(4);
        const copied = copy.call(Uint8Array.of(1, 2, 3, 4), target, 1, 1, 3);
        const valid =
            copied === 2 &&
            target[0] === 0 &&
            target[1] === 2 &&
            target[2] === 3 &&
            target[3] === 0;

        return valid ? copy : undefined;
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
const ASCII_STRING = bufferWrite === undefined ? 48 : 32;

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
const LATIN1_STRING = 16;

/** The first UTF-16 code unit that V8 can't hold in a byte */
const TWO_BYTE_UNIT = 0x100;

/**
 * The longest string that `utf8LengthByEncoding()` counts with
 * `Buffer.byteLength()`, in UTF-16 code units. Node 24 counts 1,024
 * characters of ASCII with it in 166 ns, rather than 47 ns by encoding them.
 */
const BYTE_LENGTH_STRING = 256;

/** Allocated on the first length that needs `TextEncoder.encodeInto()` */
let scratch: Uint8Array | undefined;

export function encode(string: string): Uint8Array {
    return encoder.encode(string);
}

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
 * it, with lone surrogates replaced by U+FFFD, as `encode()` writes them.
 *
 * The ASCII of a string of up to {@link ASCII_STRING} UTF-16 code units is
 * written a byte at a time, which took 6–60 ns for up to 32 characters in
 * Node 26, against 53–67 ns for `encodeInto()`, whose `subarray()` also
 * gives a small `Uint8Array` the `ArrayBuffer` that V8 otherwise leaves out.
 * The loop took about 51 ns for 40 characters and 80 ns for 64, where
 * `encodeInto()` took 58–71 ns for either in Node 24, 26 and 27: with a limit
 * of 48 rather than 32, tables of 16 strings of 40 characters of ASCII were
 * written in 0.91–0.96 times the time, and with 64, tables of 16 strings of
 * 64 characters in 1.16–1.33. Where Node's `Buffer` writes the longer
 * strings, the limit is 32, as {@link ASCII_STRING} describes.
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
    if (length <= ASCII_STRING && position + length <= bytes.length) {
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
 * The rest of a string after them, of up to {@link SHORT_STRING} UTF-16 code
 * units, is written a unit or a surrogate pair at a time, as
 * `TextEncoder.encodeInto()` encodes them, and any other string from its
 * start, with Node's `Buffer` where {@link bufferWrite} has it, and with
 * `TextEncoder.encodeInto()` elsewhere, or when the string may not fit. The loop doesn't check that
 * each byte lies within `bytes`, since a typed array ignores a write past its
 * end, and throws afterwards for a string that ended past them. The bytes
 * then hold the start of the string, which may end with the first bytes of a
 * character.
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
    const long = rest > SHORT_STRING;

    // write() stops before the first character that doesn't fit, and
    // returns the bytes of those before it, as it does of a string that
    // fits. So a string has been written whole when more room is left than
    // any character takes. Any other, such as a table's last string, which
    // ends where its bytes end, is counted, and is whole when that many
    // bytes were written. One that doesn't fit is encoded again below,
    // which throws for it.
    if (
        bufferWrite !== undefined &&
        (long ||
            (rest > LATIN1_STRING && string.charCodeAt(ascii) < TWO_BYTE_UNIT))
    ) {
        const room = bytes.length - position;
        if (room >= length) {
            const written = bufferWrite.call(
                bytes,
                string,
                position,
                room,
                'utf8'
            );
            if (
                room - written >= MAX_CHARACTER_BYTES ||
                (bufferByteLength !== undefined &&
                    bufferByteLength(string, 'utf8') === written)
            ) {
                return written;
            }
        }
    }

    if (long) {
        const { read, written } = encoder.encodeInto(
            string,
            bytes.subarray(position)
        );
        if (read !== length) {
            return written + encodeRest(string, read, bytes, position, written);
        }

        return written;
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
        throw doesNotFit(string, bytes, position);
    }

    return end - position;
}

function doesNotFit(
    string: string,
    bytes: Uint8Array,
    position: number
): RangeError {
    return new RangeError(
        `A string of ${string.length} UTF-16 code units doesn't fit in ${bytes.length - position} bytes`
    );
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

    throw doesNotFit(string, bytes, position);
}

/**
 * The byte length of `string` in UTF-8, as `encode()` writes it: a lone
 * surrogate takes the 3 bytes of U+FFFD, and a surrogate pair 4 bytes
 *
 * It counts from the first unit of 0x80 or more out of line, so that the
 * bytecode that V8 inlines into its callers is only the loop over ASCII, and
 * a string of more than {@link SHORT_STRING} units out of line too, by
 * encoding it.
 */
export function utf8Length(string: string): number {
    const length = string.length;

    if (length > SHORT_STRING) {
        return utf8LengthByEncoding(string);
    }

    for (let i = 0; i < length; i++) {
        if (string.charCodeAt(i) >= 0x80) {
            return utf8LengthFrom(string, i);
        }
    }

    return length;
}

/**
 * `utf8Length()` of a long string, as the bytes that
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
 */
function utf8LengthByEncoding(string: string): number {
    if (bufferByteLength !== undefined && string.length <= BYTE_LENGTH_STRING) {
        return bufferByteLength(string, 'utf8');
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
