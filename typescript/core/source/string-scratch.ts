import { encodeInto, findBufferCopy, MAX_CHARACTER_BYTES } from './encoding.ts';
import { getSlot, setSlot } from './scalars.ts';
import type { OffsetSize } from './types.ts';

// The string scratch: bytes kept between calls, into which the code that
// tafla-gen generates encodes a message's strings before it knows the
// table's length. A string's UTF-8 length is known once it's encoded, so
// encoding it into the scratch gives the length without counting it first,
// as `TableSizer.addString()` does, and the bytes are then copied into the
// table, rather than encoded again. The strings suite's tables of 16
// strings of 8 to 1,024 characters were written in 0.50-0.95 times the time
// of counting and encoding them in Node 24, 26 and 27.
//
// Strings that follow one another in a table are encoded as they lie there,
// each as its count and then its UTF-8, so that one copy moves the run.
//
// The scratch belongs to the module, and to whoever took it last: a take
// lasts until the next one. A serializer takes it, encodes its strings, and
// copies them out before it runs any code of its caller's that could
// serialize another message, such as a getter of the fields that it was
// given, or asks `holdsScratchStrings()` after such code, and writes the
// strings another way if the scratch was taken since.

/**
 * The most bytes that the scratch keeps, 64 KiB. Strings that may need more
 * aren't encoded into it: `takeStringScratch()` returns 0 for them, and
 * their serializer counts and then encodes them, as it would without a
 * scratch. Bytes of their own for one call's strings, which aren't kept,
 * took 1.09-1.27 times as long as that for ASCII, in a prototype of the
 * generated code in Node 26 and 27.
 */
export const MAX_STRING_SCRATCH_BYTES = 0x1_0000;

/** The length that the scratch starts with, and doubles from */
const INITIAL_BYTES = 4096;

/** The most bytes of UTF-8 that a UTF-16 code unit takes */
const MAX_UNIT_BYTES = 3;

/**
 * The mask of a take's number, 30 bits, the widest that every build of V8
 * holds without allocating a number. The numbers start again from 0 after
 * it, so a take would only be mistaken for a later one if exactly 2^30
 * others followed it before its serializer asked whether it still holds.
 */
const TAKE_MASK = 0x3fff_ffff;

/**
 * The longest run that `copyScratchStrings()` copies a byte at a time.
 * Timed apart in Node 26 and 27, the loop copied up to 32 bytes in 4-15 ns,
 * `Buffer.prototype.copy()` up to 256 in 16-19 ns, and `set()` of a
 * `subarray()` in 33-36 ns.
 */
const LOOP_BYTES = 32;

/**
 * Node's `Buffer.prototype.copy()`, which copies a range of a `Uint8Array`
 * without a view of it, and `undefined` elsewhere, such as in a browser
 */
const bufferCopy = findBufferCopy();

/** The scratch, which isn't zero, and is replaced by a longer one */
let scratch = new Uint8Array(INITIAL_BYTES);

/** The number of the last take, within {@link TAKE_MASK} */
let takes = 0;

/**
 * The vectors of strings that the sizer that holds the scratch encoded into
 * it, in order, which its writer copies only when it's given the same
 * array, so that a vector that a getter returns for one pass and not the
 * other can't move the others into the wrong fields. The writer clears each
 * as it gets to it, and the others are replaced by the next sizer's: the
 * arrays kept are those whose strings fit in the scratch.
 */
const vectors: Array<readonly string[] | undefined> = [];

/** The number of vectors that the sizer encoded */
let encodedVectors = 0;

/** The number of vectors that the writer got to */
let writtenVectors = 0;

/**
 * Takes the scratch for strings of `units` UTF-16 code units in all, whose
 * counts take `countBytes` bytes there, from whoever took it before. The
 * strings are then encoded from position 0, one after another, with
 * `encodeScratchString()` or `encodeScratchUtf8()`.
 *
 * The scratch has room for 3 bytes of UTF-8 for each unit, which is the
 * most that they take, so that no string is read to find out, and for a
 * character more, with which Node's `Buffer` knows that it wrote a string
 * whole without counting it.
 *
 * It's for the code that tafla-gen generates, and may change with the
 * generator, as the other functions of the scratch may. Each is small, so
 * that V8 inlines it into a serializer within the bytecode that it inlines
 * into one function. The comparison suite's record, a string after three
 * fields of fixed size, was written in 0.94-0.98 times the time of counting
 * and encoding its string in Node 26 with these functions, of 12 to 88
 * bytes of bytecode, which write the string's count into the table. With a
 * copy of 128 bytes, and the count written into the scratch by a function
 * of 73 more, it took 1.03-1.06 times as long.
 *
 * @returns The take's number, which `holdsScratchStrings()` takes, or 0 if
 * the scratch wasn't taken, and the strings are to be counted and encoded
 * without it: if they may need more than {@link MAX_STRING_SCRATCH_BYTES},
 * if `units` isn't a number of units, and for one take in 2^30, whose
 * number is 0.
 */
export function takeStringScratch(units: number, countBytes: number): number {
    const room = countBytes + MAX_UNIT_BYTES * units + MAX_CHARACTER_BYTES;
    if (!(room <= scratch.length) && !lengthen(room)) {
        return 0;
    }

    takes = (takes + 1) & TAKE_MASK;

    return takes;
}

/**
 * Replaces the scratch by one of at least `room` bytes, twice as long until
 * it is, if that's no more than {@link MAX_STRING_SCRATCH_BYTES}. Nothing
 * holds the scratch that it replaces: its caller is about to take it.
 */
function lengthen(room: number): boolean {
    if (!(room <= MAX_STRING_SCRATCH_BYTES)) {
        return false;
    }

    let length = scratch.length;
    while (length < room) {
        length *= 2;
    }
    scratch = new Uint8Array(length);

    return true;
}

/**
 * Writes the UTF-8 of `string` at `position` in the scratch, with lone
 * surrogates replaced by U+FFFD, encoded as `TableWriter.setString()`
 * encodes it. The scratch must have been taken for it, and for the strings
 * before it.
 *
 * @returns The number of bytes written.
 */
export function encodeScratchUtf8(position: number, string: string): number {
    return encodeInto(string, scratch, position);
}

/**
 * Writes `string` at `position` in the scratch as it lies in a table of
 * offsets of `offsetSize` bytes: its count, the length of its UTF-8, and
 * then its UTF-8, as `encodeScratchUtf8()` writes it. The scratch must have
 * been taken for it, and for the strings before it.
 *
 * A count too large for its width is wrapped. The table is then too long
 * for its offset type, which its sizer throws for.
 *
 * @returns The position after the string, where the next of its run goes.
 */
export function encodeScratchString(
    position: number,
    string: string,
    offsetSize: OffsetSize
): number {
    const start = position + offsetSize;
    const length = encodeInto(string, scratch, start);
    setSlot(scratch, position, offsetSize, length);

    return start + length;
}

/**
 * Whether the scratch still holds the strings of take `take`: whether
 * nothing took it since. A serializer asks after code of its caller's ran
 * between its take and its copies, which may have serialized another
 * message.
 */
export function holdsScratchStrings(take: number): boolean {
    return takes === take;
}

/**
 * Copies the bytes from `start` to `end` of the scratch, a run of strings
 * or a string's UTF-8, to `position` in `target`, which must have room for
 * them, such as the bytes that `TableSizer.addStringRun()` added, at the
 * position that it returned. A short run is copied a byte at a time, and a
 * longer one with Node's `Buffer.prototype.copy()`, or with `set()` of a
 * `subarray()` where there's no such `Buffer`.
 */
export function copyScratchStrings(
    start: number,
    end: number,
    target: Uint8Array,
    position: number
): void {
    if (end - start > LOOP_BYTES) {
        copyLongRun(start, end, target, position);
        return;
    }

    const shift = position - start;
    for (let i = start; i < end; i++) {
        target[i + shift] = scratch[i];
    }
}

/** `copyScratchStrings()` of more than {@link LOOP_BYTES} bytes */
function copyLongRun(
    start: number,
    end: number,
    target: Uint8Array,
    position: number
): void {
    if (bufferCopy === undefined) {
        target.set(scratch.subarray(start, end), position);
    } else {
        bufferCopy.call(scratch, target, position, start, end);
    }
}

// The vectors of strings of a message, its own and those of its nested
// tables and vectors' items, which a `TableSizer` encodes into the scratch
// after the message's own strings, once `withStringScratch()` gives it the
// take, and its `TableWriter` copies, each vector at once. The number of
// such vectors is known only as the sizer adds them, so each makes room for
// itself, by lengthening the scratch up to MAX_STRING_SCRATCH_BYTES, and the
// first that may not fit stops the sizer from encoding more: it and every
// vector after it are counted. A nested table's strings are counted: in the
// lists suite, encoding each into the scratch and copying it took 1.02-1.33
// times as long as counting it and encoding it into the table.

/**
 * Replaces the scratch by one of at least `length` bytes, at most
 * {@link MAX_STRING_SCRATCH_BYTES}, twice as long until it is, with the
 * bytes before `kept` copied into it: the strings that the sizer encoded
 * before.
 */
function lengthenKeeping(kept: number, length: number): void {
    let lengthened = scratch.length;
    while (lengthened < length) {
        lengthened *= 2;
    }
    const bytes = new Uint8Array(lengthened);
    copyScratchStrings(0, kept, bytes, 0);
    scratch = bytes;
}

/**
 * Encodes a vector of `strings` at `position` in the scratch, as it lies in
 * a table of offsets of `offsetSize` bytes: its count, the end of each
 * string from the vector's position, and each string's UTF-8, for a sizer,
 * which `isScratchStringVector()` then knows by `strings`.
 * It's encoded only if the most that it can take, 3 bytes for each code
 * unit, fits in the scratch, so that no vector is encoded and then dropped,
 * and its strings' lengths are read only until they're known not to fit.
 *
 * @returns The position after it, or -1 if it may need more room than the
 * scratch keeps.
 */
export function encodeScratchStringVector(
    position: number,
    strings: readonly string[],
    offsetSize: OffsetSize
): number {
    const count = strings.length;
    let end = position + (count + 1) * offsetSize;
    let room = end + MAX_CHARACTER_BYTES;
    for (let i = 0; i < count && room <= MAX_STRING_SCRATCH_BYTES; i++) {
        room += MAX_UNIT_BYTES * strings[i].length;
    }
    if (!(room <= MAX_STRING_SCRATCH_BYTES)) {
        return -1;
    }
    if (room > scratch.length) {
        lengthenKeeping(position, room);
    }

    for (let i = 0; i < count; i++) {
        end += encodeInto(strings[i], scratch, end);
        setSlot(
            scratch,
            position + (i + 1) * offsetSize,
            offsetSize,
            end - position
        );
    }
    setSlot(scratch, position, offsetSize, count);
    vectors[encodedVectors++] = strings;

    return end;
}

/**
 * Starts the vectors that a sizer encodes with `encodeScratchStringVector()`
 * and its writer copies, once the sizer holds the scratch
 */
export function startScratchStringVectors(): void {
    encodedVectors = 0;
    writtenVectors = 0;
}

/**
 * Whether `strings` is the vector that the sizer encoded next, which the
 * writer then copies, for a writer that holds the scratch
 */
export function isScratchStringVector(strings: readonly string[]): boolean {
    const index = writtenVectors++;
    const encoded = vectors[index];
    vectors[index] = undefined;

    return encoded === strings;
}

/**
 * The position after the vector of strings that a sizer encoded at
 * `position` in the scratch, whose count and ends are of `offsetSize` bytes.
 * The count is read from the scratch, so that a writer copies the vector as
 * it was encoded, even if the array that it was given changed since.
 */
export function scratchStringVectorEnd(
    position: number,
    offsetSize: OffsetSize
): number {
    const count = getSlot(scratch, position, offsetSize);

    return count === 0
        ? position + offsetSize
        : position +
              getSlot(scratch, position + count * offsetSize, offsetSize);
}
