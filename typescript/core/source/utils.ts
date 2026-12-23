import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import {
    decodeShortAscii,
    decodeShortUtf8,
    decodeString,
    encodeInto,
    utf8Length
} from './encoding.ts';
import { outOfRange, writeOutOfRange, type DecodeError } from './errors.ts';
import {
    storeFloat16,
    storeFloat32,
    storeFloat64,
    storeInt8,
    storeInt16,
    storeInt32,
    storeInt64
} from './scalars.ts';
import type { ElementSize } from './types.ts';

// Little-endian reads straight from a Uint8Array, for small records at fixed
// offsets, such as structs and stream frames, that aren't worth a TableReader.
// Each throws a DecodeError if the value doesn't lie within `bytes`.

const int32s = new Int32Array(1);
const float32s = new Float32Array(int32s.buffer);
// A 64-bit value's words are set little-endian, whatever the host's byte
// order, and the value read from them. Adding an int64's words as bigints
// allocates each of them, and took 26 ns a read rather than 5 to 10 in
// Node 26. The previous inline helper also checked each word separately.
// Sharing that work in a runtime call made readFloat64() take 6% longer.
const words64 = new DataView(new ArrayBuffer(SIZEOF_64));

export function readInt8(bytes: Uint8Array, offset: number): number {
    return (readUint8(bytes, offset) << 24) >> 24;
}

// Keep the check here. Calling isOffset() for each byte made
// a sum of 200 bytes about 50% slower in Firefox.
export function readUint8(bytes: Uint8Array, offset: number): number {
    if (
        Number.isSafeInteger(offset) &&
        offset >= 0 &&
        offset <= bytes.length - SIZEOF_8
    ) {
        return bytes[offset];
    }

    throw outOfRange(offset, SIZEOF_8, bytes.byteLength);
}

const SIGNED = true;
const UNSIGNED = false;

export function readInt16(bytes: Uint8Array, offset: number): number {
    return read16(bytes, offset, SIGNED);
}

export function readUint16(bytes: Uint8Array, offset: number): number {
    return read16(bytes, offset, UNSIGNED);
}

const CHECK_RANGE = true;
const SKIP_RANGE_CHECK = false;

export function readInt32(bytes: Uint8Array, offset: number): number {
    return readWord(bytes, offset, CHECK_RANGE);
}

// Generated readers use this for root offsets. Separating this check
// from the signed read speeds up both offsets and repeated uint32 reads.
// A Uint8Array has one byte per element. Using length in the error too
// took a sum of 100 high uint32s from 192 to 278 ns on Node 26 with Rolldown.
export function readUint32(bytes: Uint8Array, offset: number): number {
    if (!isOffset(offset) || offset > bytes.length - SIZEOF_32) {
        throw outOfRange(offset, SIZEOF_32, bytes.byteLength);
    }

    return loadInt32(bytes, offset) >>> 0;
}

/** Loads a word whose four bytes the caller has already checked */
function loadInt32(bytes: Uint8Array, offset: number): number {
    return readWord(bytes, offset, SKIP_RANGE_CHECK);
}

// The build folds the check into readInt32() and leaves it out of
// loadInt32(). Its callers have checked the four or eight bytes already.
/* @inline */
function readWord(
    bytes: Uint8Array,
    offset: number,
    checkRange: boolean
): number {
    if (checkRange) {
        assertReadable(bytes, offset, SIZEOF_32);
    }

    return (
        bytes[offset] |
        (bytes[offset + 1] << 8) |
        (bytes[offset + 2] << 16) |
        (bytes[offset + 3] << 24)
    );
}

export function readInt64(bytes: Uint8Array, offset: number): bigint {
    load64(bytes, offset);
    return words64.getBigInt64(0, true);
}

export function readUint64(bytes: Uint8Array, offset: number): bigint {
    load64(bytes, offset);
    return words64.getBigUint64(0, true);
}

/** Reads a float16, widened exactly to a number */
export function readFloat16(bytes: Uint8Array, offset: number): number {
    // Keep the float16 range check separate from the integers. Calling
    // readUint16() more than doubled the time to read eight float16s in
    // minified JS on Node 27 alpha when that message was read first.
    assertReadable(bytes, offset, SIZEOF_16);
    words64.setUint16(0, loadUint16(bytes, offset), true);
    return words64.getFloat16(0, true);
}

export function readFloat32(bytes: Uint8Array, offset: number): number {
    int32s[0] = readInt32(bytes, offset);
    return float32s[0];
}

export function readFloat64(bytes: Uint8Array, offset: number): number {
    load64(bytes, offset);
    return words64.getFloat64(0, true);
}

// Sharing this step leaves more of V8's inlining budget for generated
// record reads. Spelling out all eight byte loads here more than
// doubled the time to read 100 float64s in Firefox 162.
function load64(bytes: Uint8Array, offset: number): void {
    assertReadable(bytes, offset, SIZEOF_64);

    // setUint32 preserved the same bits and ran faster than setInt32 in Node 24.
    words64.setUint32(0, loadInt32(bytes, offset), true);
    words64.setUint32(SIZEOF_32, loadInt32(bytes, offset + SIZEOF_32), true);
}

/**
 * Reads the UTF-8 string at `offset`, whose byte length is a little-endian
 * uint32 followed by that many bytes.
 * @throws {DecodeError} If the length or the string lies outside `bytes`,
 * or the string isn't valid UTF-8.
 */
export function readString(bytes: Uint8Array, offset: number): string {
    // Keep a second use of readInt32(). With readUint32() here, webpack
    // folded readInt32() into readFloat32() in a float-only bundle. Summing
    // 100 floats took over 60% longer on Node 24 including warm-up.
    const length = readInt32(bytes, offset) >>> 0;
    const start = offset + SIZEOF_32;

    // Reading the length already placed start within the slice or at its end.
    if (length > bytes.length - start) {
        throw outOfRange(start, length, bytes.byteLength);
    }

    return (
        decodeShortAscii(bytes, start, length) ??
        decodeShortUtf8(bytes, start, length) ??
        decodeString(
            new Uint8Array(bytes.buffer, bytes.byteOffset + start, length),
            offset
        )
    );
}

// Fold the sign conversion into each reader. Having readInt16() call
// readUint16() made reading an eight-int16 message imported on its
// own allocate 473 bytes per read on Node 26, up from 88.
/* @inline */
function read16(bytes: Uint8Array, offset: number, signed: boolean): number {
    if (!isOffset(offset) || offset > bytes.length - SIZEOF_16) {
        // The build folds this choice away. Calling outOfRange directly
        // for unsigned reads took a sum of 100 uint16s on rotating
        // inputs from 188 to 163 ns on Node 26.
        throw signed
            ? read16OutOfRange(bytes, offset)
            : outOfRange(offset, SIZEOF_16, bytes.byteLength);
    }

    const value = loadUint16(bytes, offset);
    return signed ? (value << 16) >> 16 : value;
}

// Building the error from two arguments keeps the range check small.
// With all three, Node 27 alpha took 25% longer to read eight int16s
// in minified JS after warming up on four.
function read16OutOfRange(bytes: Uint8Array, offset: number): DecodeError {
    return outOfRange(offset, SIZEOF_16, bytes.byteLength);
}

/** Loads a little-endian word once both bytes are known to be present */
function loadUint16(bytes: Uint8Array, offset: number): number {
    return bytes[offset] | (bytes[offset + 1] << 8);
}

function assertReadable(
    bytes: Uint8Array,
    offset: number,
    byteLength: number
): void {
    if (!within(bytes, offset, byteLength)) {
        throw outOfRange(offset, byteLength, bytes.length);
    }
}

// Little-endian writes straight into a Uint8Array, the reads' counterparts,
// as the code that tafla-gen generates writes structs. Each throws a
// RangeError if the value wouldn't lie within `bytes`, and then converts the
// value as DataView's setter does, so a number for an int64 throws a
// TypeError; either way, it writes nothing. Unlike DataView, which converts
// the value before it checks the range, a write checks first: an offset
// outside the bytes throws the RangeError whatever the value, without
// converting it. The stores in `scalars.ts` convert and write the values, as
// they do for TableWriter's setters.
//
// The build inlines writeScalar() and folds its size check, leaving each
// write with the bounds check for its width and a direct call to its store.
// TurboFan inlines up to 920 bytes of bytecode into a function, and the
// serializers that tafla-gen generates spend them on these writes, their
// table's checks and their string. So each write checks its offset itself,
// rather than through within(), which V8 would inline into each write as
// well. A 64-bit write checks through assertWritable64(), which builds its
// error out of line from two arguments, since they take less bytecode than
// three. The write is then 27 bytes, which TurboFan inlines without
// counting them, as it does any function of up to 30, so that a serializer
// pays for the check and the store but not for the write around them.

export function writeInt8(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeInt8, SIZEOF_8);
}

export function writeUint8(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeInt8, SIZEOF_8);
}

export function writeInt16(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeInt16, SIZEOF_16);
}

export function writeUint16(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeInt16, SIZEOF_16);
}

export function writeInt32(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeInt32, SIZEOF_32);
}

export function writeUint32(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeInt32, SIZEOF_32);
}

export function writeInt64(
    bytes: Uint8Array,
    offset: number,
    value: bigint
): void {
    writeScalar(bytes, offset, value, storeInt64, SIZEOF_64);
}

export function writeUint64(
    bytes: Uint8Array,
    offset: number,
    value: bigint
): void {
    writeScalar(bytes, offset, value, storeInt64, SIZEOF_64);
}

/**
 * Writes `value` rounded to the nearest float16, ties to even, as
 * `TableWriter.setFloat16()` writes it
 */
export function writeFloat16(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeFloat16, SIZEOF_16);
}

export function writeFloat32(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeFloat32, SIZEOF_32);
}

export function writeFloat64(
    bytes: Uint8Array,
    offset: number,
    value: number
): void {
    writeScalar(bytes, offset, value, storeFloat64, SIZEOF_64);
}

/* @inline */
function writeScalar<T extends number | bigint>(
    bytes: Uint8Array,
    offset: number,
    value: T,
    store: (bytes: Uint8Array, offset: number, value: T) => void,
    size: ElementSize
): void {
    if (size === 8) {
        assertWritable64(bytes, offset);
    } else if (!(isOffset(offset) && offset <= bytes.length - size)) {
        throw writeOutOfRange(offset, size, bytes.length);
    }

    store(bytes, offset, value);
}

/** Checks that a 64-bit write at `offset` lies within `bytes` */
function assertWritable64(bytes: Uint8Array, offset: number): void {
    if (!(isOffset(offset) && offset <= bytes.length - SIZEOF_64)) {
        throw write64OutOfRange(bytes, offset);
    }
}

/** The `RangeError` of a 64-bit write, built from two arguments */
function write64OutOfRange(bytes: Uint8Array, offset: number): RangeError {
    return writeOutOfRange(offset, SIZEOF_64, bytes.length);
}

/**
 * Writes `string` as UTF-8 at `offset` in `bytes`, with lone surrogates
 * replaced by U+FFFD, as a table's string holds it after its length, and
 * returns the number of bytes written, which `utf8Length()` counts first.
 * It's for the code that tafla-gen generates, which writes the string after
 * a message's fields of fixed size itself.
 *
 * @throws {RangeError} If the string doesn't lie within `bytes`, having
 * written what fits of it, which may end with the first bytes of a
 * character.
 */
export function writeUtf8(
    bytes: Uint8Array,
    offset: number,
    string: string
): number {
    if (!(isOffset(offset) && offset <= bytes.length)) {
        throw stringOutOfRange(bytes, offset, string);
    }

    return encodeInto(string, bytes, offset);
}

function stringOutOfRange(
    bytes: Uint8Array,
    offset: number,
    string: string
): RangeError {
    return writeOutOfRange(offset, utf8Length(string), bytes.length);
}

/**
 * A `DataView` of `byteLength` bytes at `offset` in `bytes`, through which
 * the code that tafla-gen generates writes a long run of structs, or of
 * nested tables of fixed size. A `DataView` writes each scalar faster than
 * the write functions do, but takes longer to create, the longest over bytes
 * of up to 64 that V8 keeps on its heap until something asks for their
 * `ArrayBuffer`, so the generated code writes short runs with the write
 * functions.
 *
 * @throws {RangeError} If the bytes don't lie within `bytes`.
 */
export function viewOf(
    bytes: Uint8Array,
    offset: number,
    byteLength: number
): DataView {
    if (!(
        Number.isSafeInteger(byteLength) &&
        byteLength >= 0 &&
        within(bytes, offset, byteLength)
    )) {
        throw writeOutOfRange(offset, byteLength, bytes.length);
    }

    return new DataView(bytes.buffer, bytes.byteOffset + offset, byteLength);
}

/** Whether `byteLength` bytes at `offset` lie within `bytes` */
function within(
    bytes: Uint8Array,
    offset: number,
    byteLength: number
): boolean {
    return (
        Number.isSafeInteger(offset) &&
        offset >= 0 &&
        offset <= bytes.length - byteLength
    );
}

/** Whether `offset` is a non-negative integer, as an offset into bytes is */
function isOffset(offset: number): boolean {
    return Number.isSafeInteger(offset) && offset >= 0;
}
