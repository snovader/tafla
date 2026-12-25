import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import {
    decodeShortAscii,
    decodeShortUtf8,
    decodeString,
    encodeInto,
    utf8Length
} from './encoding.ts';
import { outOfRange, writeOutOfRange } from './errors.ts';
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
//
// The build inlines readScalar() and folds its size, as it does writeScalar()
// below, leaving each width with one check of its range and a direct call to
// its load. The code that tafla-gen generates reads a small message's fields
// and their offsets through these, so they share the 920 bytes of bytecode
// that TurboFan inlines into a function.

// The bytes through which the floating-point and 64-bit reads below convert a
// value, each of which sets the bits that it then reads. The writes in
// `scalars.ts` have bytes of their own.
const bits = new ArrayBuffer(SIZEOF_64);
// A float32's bits are set and read in the host's byte order
const int32s = /* @__PURE__ */ new Int32Array(bits);
const float32s = /* @__PURE__ */ new Float32Array(bits);
// A 64-bit value's words are set little-endian, whatever the host's byte
// order, and the value read from them. Adding an int64's words as bigints
// allocates each of them, and took 26 ns a read rather than 5 to 10 in
// Node 26. readWords() returns this view rather than the value, which V8
// would allocate wherever it calls the function rather than inlining it.
const words64 = /* @__PURE__ */ new DataView(bits);

export function readInt8(bytes: Uint8Array, offset: number): number {
    return (readUint8(bytes, offset) << 24) >> 24;
}

// This one holds its check and load itself. Through readScalar(),
// JavaScriptCore took 1.7 times as long to read a message of 16 uint8s, and
// V8 up to 1.6 times as long to read uint8s in a loop.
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

export function readInt16(bytes: Uint8Array, offset: number): number {
    return (readUint16(bytes, offset) << 16) >> 16;
}

export function readUint16(bytes: Uint8Array, offset: number): number {
    return readScalar(bytes, offset, loadUint16, SIZEOF_16);
}

export function readInt32(bytes: Uint8Array, offset: number): number {
    return readScalar(bytes, offset, loadInt32, SIZEOF_32);
}

export function readUint32(bytes: Uint8Array, offset: number): number {
    return readInt32(bytes, offset) >>> 0;
}

export function readInt64(bytes: Uint8Array, offset: number): bigint {
    return readWords(bytes, offset).getBigInt64(0, true);
}

export function readUint64(bytes: Uint8Array, offset: number): bigint {
    return readWords(bytes, offset).getBigUint64(0, true);
}

/** Reads a float16, widened exactly to a number */
export function readFloat16(bytes: Uint8Array, offset: number): number {
    words64.setUint16(0, readUint16(bytes, offset), true);
    return words64.getFloat16(0, true);
}

export function readFloat32(bytes: Uint8Array, offset: number): number {
    int32s[0] = readInt32(bytes, offset);
    return float32s[0];
}

export function readFloat64(bytes: Uint8Array, offset: number): number {
    return readWords(bytes, offset).getFloat64(0, true);
}

/** Reads the 8 bytes at `offset` into `words64` */
function readWords(bytes: Uint8Array, offset: number): DataView {
    return readScalar(bytes, offset, loadWords, SIZEOF_64);
}

/* @inline */
function readScalar<T extends number | DataView>(
    bytes: Uint8Array,
    offset: number,
    load: (bytes: Uint8Array, offset: number) => T,
    size: ElementSize
): T {
    if (!(isOffset(offset) && offset <= bytes.length - size)) {
        // V8 gives a second read of `length` the feedback of the check's, and
        // then keeps this path in the code that it optimizes. `byteLength`
        // has feedback of its own, which stays empty until a read fails.
        throw outOfRange(offset, size, bytes.byteLength);
    }

    return load(bytes, offset);
}

// The loads don't check `offset`: readScalar() has

function loadUint16(bytes: Uint8Array, offset: number): number {
    return bytes[offset] | (bytes[offset + 1] << 8);
}

function loadInt32(bytes: Uint8Array, offset: number): number {
    return (
        bytes[offset] |
        (bytes[offset + 1] << 8) |
        (bytes[offset + 2] << 16) |
        (bytes[offset + 3] << 24)
    );
}

function loadWords(bytes: Uint8Array, offset: number): DataView {
    // Node 24 inlines setInt32() in Maglev, deoptimizes there, and from then
    // on calls it, which took twice as long. It doesn't with setUint32().
    words64.setUint32(0, loadInt32(bytes, offset), true);
    words64.setUint32(SIZEOF_32, loadInt32(bytes, offset + SIZEOF_32), true);
    return words64;
}

/**
 * Reads the UTF-8 string at `offset`, whose byte length is a little-endian
 * uint32 followed by that many bytes.
 * @throws {DecodeError} If the length or the string lies outside `bytes`,
 * or the string isn't valid UTF-8.
 */
export function readString(bytes: Uint8Array, offset: number): string {
    const length = readUint32(bytes, offset);
    const start = offset + SIZEOF_32;
    assertReadable(bytes, start, length);
    return (
        decodeShortAscii(bytes, start, length) ??
        decodeShortUtf8(bytes, start, length) ??
        decodeString(
            new Uint8Array(bytes.buffer, bytes.byteOffset + start, length),
            offset
        )
    );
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
