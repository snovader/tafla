export const SIZEOF_8 = 1;
export const SIZEOF_16 = 2;
export const SIZEOF_32 = 4;
export const SIZEOF_64 = 8;

// Mark the whole test as pure. A bundler can drop an unused constructor
// but keeps the property reads of its result, here .buffer and [0].
export const IS_LITTLE_ENDIAN = /* @__PURE__ */ (() =>
    new Uint16Array(new Uint8Array([1, 0]).buffer)[0] === 1)();

/**
 * The most UTF-16 code units that `encodeInto()` writes after a string's
 * ASCII, and that `utf8Length()` counts, and the most bytes that
 * `decodeShortAscii()` and `decodeShortUtf8()` read, a unit or a byte at a
 * time
 */
export const SHORT_STRING = 32;

/** The most bytes that a UTF-16 code unit or a surrogate pair takes in UTF-8 */
export const MAX_CHARACTER_BYTES = 4;
