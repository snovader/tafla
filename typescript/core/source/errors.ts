import type { OffsetType } from './types.ts';

/**
 * Why bytes couldn't be read, by its kind and the numbers that describe it,
 * as the conformance suite names them. Positions count from the start of
 * the reader's bytes.
 *
 * - `'out-of-range'`: a read of `byteLength` bytes at `position` that
 *   leaves the `available` bytes.
 * - `'invalid-utf8'`: a string that isn't valid UTF-8, at `position`, where
 *   its length lies, or where a string of a vector of strings starts.
 * - `'item-ends-before-start'`: a vector item, or a string of a vector of
 *   strings, that starts at `position` and ends before it, at `end`.
 * - `'unsupported-version'`: a header that carries format `version`, which
 *   a reader of version `supported` can't read.
 * - `'version-outside-range'`: a header that carries format `version`,
 *   which a reader of the versions from `first` to `last` can't read.
 */
export type DecodeErrorDetail =
    | {
          kind: 'out-of-range';
          position: number;
          byteLength: number;
          available: number;
      }
    | { kind: 'invalid-utf8'; position: number }
    | { kind: 'item-ends-before-start'; position: number; end: number }
    | { kind: 'unsupported-version'; version: number; supported: number }
    | {
          kind: 'version-outside-range';
          version: number;
          first: number;
          last: number;
      };

/**
 * Thrown when bytes can't be read as the table, array, string or value that a
 * read expects. Every read checks its range against the supplied bytes before
 * it returns, so a truncated or corrupted buffer throws this rather than
 * returning values from outside them. Strings must also be valid UTF-8.
 *
 * Checks can't tell a value that was corrupted within range from a real one,
 * such as an offset that points at another field. Formats that need that
 * guarantee can add a checksum.
 *
 * Its `detail` gives its kind and numbers, which a caller narrows by
 * `detail.kind`. An error built from a message alone has none.
 *
 * It extends `RangeError`, which tafla threw before it had its own class, so
 * existing handlers keep catching it.
 */
export class DecodeError extends RangeError {
    /** The kind of the failure and its numbers, when it was built with them */
    declare readonly detail: DecodeErrorDetail | undefined;

    /** An error of `detail`, whose message describes it */
    constructor(detail: DecodeErrorDetail, options?: ErrorOptions);
    /** An error of `message` alone, without a `detail` */
    constructor(message: string, options?: ErrorOptions);
    constructor(
        detailOrMessage: DecodeErrorDetail | string,
        options?: ErrorOptions
    ) {
        const isMessage = typeof detailOrMessage === 'string';
        super(
            isMessage ? detailOrMessage : describeDecodeError(detailOrMessage),
            options
        );
        this.name = 'DecodeError';
        this.detail = isMessage ? undefined : detailOrMessage;
    }
}

function describeDecodeError(detail: DecodeErrorDetail): string {
    switch (detail.kind) {
        case 'out-of-range':
            return `Read exceeds the supplied buffer: ${detail.byteLength} bytes at ${detail.position} of ${detail.available}`;
        case 'invalid-utf8':
            return `The string at ${detail.position} isn't valid UTF-8`;
        case 'item-ends-before-start':
            return `The vector item at ${detail.position} ends before it starts, at ${detail.end}`;
        case 'unsupported-version':
            return `Unsupported format version ${detail.version}; the reader reads version ${detail.supported}`;
        case 'version-outside-range':
            return `Unsupported format version ${detail.version}; the reader reads versions ${detail.first} to ${detail.last}`;
    }
}

/** Builds the error for a read outside the supplied bytes */
export function outOfRange(
    position: number,
    byteLength: number,
    available: number,
    options?: ErrorOptions
): DecodeError {
    return new DecodeError(
        { kind: 'out-of-range', position, byteLength, available },
        options
    );
}

/**
 * Builds the error for a string at `position` that isn't valid UTF-8, which
 * the decoder rejected with `cause`
 */
export function invalidUtf8(position: number, cause: unknown): DecodeError {
    return new DecodeError({ kind: 'invalid-utf8', position }, { cause });
}

/**
 * Why a table couldn't be written, whatever its values' bytes, by its kind
 * and the numbers that describe it, as the conformance suite names them
 *
 * - `'version-too-large'`: a `version` that the header's slots of
 *   `offsetType` can't hold.
 * - `'header-too-long'`: a header of `fields` offsets that alone is longer
 *   than offsets of `offsetType` address.
 * - `'too-many-fields'`: a field set on a table that already holds its
 *   `fields` fields.
 * - `'too-long'`: field `index`, which would make the table `length` bytes,
 *   longer than offsets of `offsetType` address. `TableSizer` and
 *   `TableWriter.tableBytes()`, which check the length once every field is
 *   counted, name no field.
 * - `'incomplete'`: a table written, or nested, with `set` of its `fields`
 *   fields set.
 * - `'not-whole-structs'`: an array of structs whose `length` bytes aren't a
 *   whole number of structs of `size` bytes, or whose `size` is 0.
 * - `'not-as-sized'`: a `TableWriter` whose fields differ from those that
 *   its `TableSizer` added: they wrote `written` of the table's `length`
 *   bytes. A writer from `TableWriter.forward()`, whose fields changed
 *   after their room was added up, wrote `written` bytes, more than the
 *   `length` bytes that it was given.
 */
export type BuildErrorDetail =
    | { kind: 'version-too-large'; version: number; offsetType: OffsetType }
    | { kind: 'header-too-long'; fields: number; offsetType: OffsetType }
    | { kind: 'too-many-fields'; fields: number }
    | {
          kind: 'too-long';
          index?: number;
          length: number;
          offsetType: OffsetType;
      }
    | { kind: 'incomplete'; set: number; fields: number }
    | { kind: 'not-whole-structs'; length: number; size: number }
    | { kind: 'not-as-sized'; written: number; length: number };

/**
 * Thrown when a table can't be written in its layout, whatever its values'
 * bytes: by `TableBuilder`, `TableSizer`, `TableWriter` and
 * `TableLayout.create()`. A builder's setter that throws it leaves the
 * builder as it was.
 *
 * Its `detail` gives its kind and numbers, which a caller narrows by
 * `detail.kind`. Arguments that no table could have, such as a negative
 * count, throw a plain `RangeError`, and calls out of order a `TypeError`.
 *
 * It extends `RangeError`, which tafla threw before it had its own class, so
 * existing handlers keep catching it.
 */
export class BuildError extends RangeError {
    /** The kind of the failure and its numbers */
    declare readonly detail: BuildErrorDetail;

    constructor(detail: BuildErrorDetail, options?: ErrorOptions) {
        super(describeBuildError(detail), options);
        this.name = 'BuildError';
        this.detail = detail;
    }
}

function describeBuildError(detail: BuildErrorDetail): string {
    switch (detail.kind) {
        case 'version-too-large':
            return `Version ${detail.version} doesn't fit in a ${detail.offsetType} slot`;
        case 'header-too-long':
            return `A header of ${detail.fields} fields doesn't fit in ${detail.offsetType} offsets`;
        case 'too-many-fields':
            return `Can't add field ${detail.fields + 1} to a table of ${detail.fields}`;
        case 'too-long':
            return detail.index == null
                ? `The table's fields make it ${detail.length} bytes, too long for ${detail.offsetType} offsets`
                : `Field ${detail.index + 1} makes the table ${detail.length} bytes, too long for ${detail.offsetType} offsets`;
        case 'incomplete':
            return `Only ${detail.set} of the table's ${detail.fields} fields were set`;
        case 'not-whole-structs':
            return detail.size === 0
                ? `A struct's size must be a positive integer, not 0`
                : `${detail.length} bytes aren't a whole number of ${detail.size}-byte structs`;
        case 'not-as-sized':
            return detail.written > detail.length
                ? `The fields wrote ${detail.written} bytes, more than the ${detail.length} bytes given`
                : `The fields wrote ${detail.written} of the table's ${detail.length} bytes`;
    }
}

/** Builds the error for a write outside the supplied bytes */
export function writeOutOfRange(
    position: number,
    byteLength: number,
    available: number
): RangeError {
    return new RangeError(
        `Write exceeds the supplied buffer: ${byteLength} bytes at ${position} of ${available}`
    );
}

/** Builds the error for a string that exceeds its destination */
export function stringDoesNotFit(units: number, available: number): RangeError {
    return new RangeError(
        `A string of ${units} UTF-16 code units doesn't fit in ${available} bytes`
    );
}
