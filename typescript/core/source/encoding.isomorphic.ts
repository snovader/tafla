import { createLongUtf8Length } from './text-encoder.ts';

/** The longest string whose ASCII prefix is written a byte at a time */
export const ASCII_LIMIT = 48;

/**
 * The short loop's limit in UTF-16 code units, for the whole string
 * when counting and the part after the ASCII when writing
 */
export {
    SHORT_STRING as COUNT_LIMIT,
    SHORT_STRING as LOOP_LIMIT
} from './constants.ts';

export const longUtf8Length = /* @__PURE__ */ createLongUtf8Length();

export { writeWithEncoder as writeBulkUtf8 } from './text-encoder.ts';
