import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import { BuildError } from './errors.ts';
import type { ElementSize, OffsetSize, OffsetType } from './types.ts';

export interface TableLayoutOptions {
    /** Whether the header starts with the table's total byte length */
    sized?: boolean;
    /**
     * The version that the header holds, after the length when `sized`,
     * which gives it a slot for one: an integer that fits in the offset
     * type. Writers write it, and readers can check the one that a table
     * holds, with `TableReader.version()`, before reading any field.
     */
    version?: number;
    /**
     * The offset type, the unsigned integer type of the header slots, field
     * offsets, counts, lengths and item ends, which limits the table's length:
     * `'uint8'` for up to 255 bytes, `'uint16'` for 65,535 and `'uint32'`, the
     * default, for 4 GiB.
     */
    offsetType?: OffsetType;
}

/** The offset size of each offset type */
const OFFSET_SIZES: Readonly<Record<OffsetType, OffsetSize>> = {
    uint8: SIZEOF_8,
    uint16: SIZEOF_16,
    uint32: SIZEOF_32
};

/**
 * The layout that readers, sizers, writers and builders use. Keeping the public
 * factories on TableLayout lets a bundle of generated readers omit option
 * validation and the BuildError for a version too large for its slot.
 *
 * The constructors that generated code calls accept a Layout. Keep the
 * public TableLayout overload last so callers that use ConstructorParameters
 * can still call withVersion() on the layout.
 */
export class Layout {
    declare private readonly _sized: boolean;
    declare private readonly _version: number | undefined;
    declare private readonly _offsetType: OffsetType;
    declare private readonly _offsetSize: OffsetSize;
    declare private readonly _headerSize: number;
    declare private readonly _maxLength: number;

    constructor(
        sized: boolean,
        version: number | undefined,
        offsetType: OffsetType
    ) {
        this._sized = sized;
        this._version = version;
        this._offsetType = offsetType;
        this._offsetSize = OFFSET_SIZES[offsetType];
        this._headerSize =
            ((sized ? 1 : 0) + (version === undefined ? 0 : 1)) *
            this._offsetSize;
        this._maxLength = maxLength(this._offsetSize);
    }

    isSized(): boolean {
        return this._sized;
    }

    /** Whether the header has a slot for a version */
    isVersioned(): boolean {
        return this._version !== undefined;
    }

    /** The version that writers write to the header, when it has a slot */
    version(): number | undefined {
        return this._version;
    }

    offsetType(): OffsetType {
        return this._offsetType;
    }

    /** The offset size, the width in bytes of the offset type: 1, 2 or 4 */
    offsetSize(): OffsetSize {
        return this._offsetSize;
    }

    /** The byte length of the header slots before the field offsets */
    headerSize(): number {
        return this._headerSize;
    }

    /**
     * The longest table that the offset type addresses, in bytes, which is
     * also the largest number that it holds: 255, 65,535 or 4,294,967,295
     */
    maxLength(): number {
        return this._maxLength;
    }
}

// A default argument must not bring TableLayout and its validation
// back into a bundle that never creates a public layout.
export const DEFAULT_LAYOUT = /* @__PURE__ */ new Layout(
    false,
    undefined,
    'uint32'
);

/**
 * A message's private layout, from options checked by tafla-gen.
 * An exported layout is a TableLayout, so it also has withVersion().
 */
export function messageLayout(options?: TableLayoutOptions): Layout {
    if (options == null) {
        return DEFAULT_LAYOUT;
    }

    const { sized = false, version, offsetType = 'uint32' } = options;
    return new Layout(sized, version, offsetType);
}

/**
 * The header and offset type of a table. A format creates its layout once
 * and passes it to both the `TableBuilder` that writes the table and the
 * `TableReader` that reads it, so that the two can't disagree. Nested tables
 * have their own offset type and usually no header.
 *
 * A layout with a version is the layout of that version of the format: its
 * writers write the version, and its readers read tables of any version,
 * so that an application can read a table's version before it chooses how
 * to read the fields. The layouts of a format's versions should differ in
 * the version only, as {@link TableLayout.withVersion} makes them.
 */
export class TableLayout extends Layout {
    /** No header slots, and offsets and lengths of the offset type `uint32` */
    static readonly DEFAULT = /* @__PURE__ */ new TableLayout(
        false,
        undefined,
        'uint32'
    );

    private constructor(
        sized: boolean,
        version: number | undefined,
        offsetType: OffsetType
    ) {
        super(sized, version, offsetType);
    }

    /**
     * @throws {TypeError} If `options` has another option than `sized`,
     * `version` and `offsetType`, such as a misspelled one.
     * @throws {RangeError} If `offsetType` isn't `'uint8'`, `'uint16'` or
     * `'uint32'`, or `version` isn't a non-negative integer.
     * @throws {BuildError} If `version` doesn't fit in a slot of the offset
     * type.
     */
    static create({
        sized = false,
        version,
        offsetType = 'uint32',
        ...others
    }: TableLayoutOptions = {}): TableLayout {
        // An option that isn't read would leave its default in its place,
        // and readers of the intended layout would misread the table
        const [other] = Object.keys(others);
        if (other != null) {
            throw new TypeError(
                `TableLayout.create() takes sized, version and offsetType, not ${other}`
            );
        }

        assertOffsetType(offsetType);
        if (version != null && !fitsIn(version, OFFSET_SIZES[offsetType])) {
            throw versionError(version, offsetType);
        }

        // A null version, as JavaScript may give, is a missing one too. The
        // layout holds undefined for both, which its writers compare with.
        return new TableLayout(sized, version ?? undefined, offsetType);
    }

    /**
     * The layout with `version` as its version, for another version of the
     * same format. A layout without a version gains the slot for one, so
     * its header is a slot longer.
     *
     * @throws {RangeError} If `version` isn't a non-negative integer.
     * @throws {BuildError} If it doesn't fit in a slot of the offset type.
     */
    withVersion(version: number): TableLayout {
        return TableLayout.create({
            sized: this.isSized(),
            version,
            offsetType: this.offsetType()
        });
    }
}

/**
 * The byte length of the header of a table of `fields` fields in `layout`
 *
 * It checks everything in one condition, and finds which check failed out
 * of line, to keep the bytecode that V8 inlines into `newTableBytes()`
 * small: TurboFan inlines up to 920 bytes of it into a function, and the
 * serializers that tafla-gen generates spend that on the table's checks,
 * its fields' writes and its string.
 *
 * @throws {RangeError} If `fields` isn't a non-negative integer, or the
 * header alone is longer than the layout addresses.
 */
export function headerLength(fields: number, layout: Layout): number {
    const length = layout.headerSize() + fields * layout.offsetSize();

    if (!(isCount(fields) && length <= layout.maxLength())) {
        throw headerError(fields, layout);
    }

    return length;
}

/** The error that `headerLength()` throws, for the first check that fails */
function headerError(fields: number, layout: Layout): RangeError {
    return isCount(fields)
        ? headerLengthError(fields, layout)
        : countError(fields);
}

/**
 * The byte length of the header of a table of `fields` fields nested in
 * place in a table of `layout`: only the offsets of its fields, of the
 * layout's offset type
 *
 * @throws {RangeError} If `fields` isn't a non-negative integer, or the
 * offsets alone are longer than the layout addresses.
 */
export function nestedHeaderLength(fields: number, layout: Layout): number {
    assertCount(fields);
    return fittedHeaderLength(0, fields, layout);
}

/**
 * The byte length of a header of `slots` bytes before the offsets of
 * `fields` fields
 *
 * @throws {RangeError} If it's longer than the layout addresses.
 */
function fittedHeaderLength(
    slots: number,
    fields: number,
    layout: Layout
): number {
    const length = slots + fields * layout.offsetSize();
    if (!(length <= layout.maxLength())) {
        throw headerLengthError(fields, layout);
    }

    return length;
}

function headerLengthError(fields: number, layout: Layout): BuildError {
    return new BuildError({
        kind: 'header-too-long',
        fields,
        offsetType: layout.offsetType()
    });
}

/**
 * The longest table that offsets of `size` bytes address, which is also the
 * largest number that they hold unsigned: 0xff, 0xffff or 0xffff_ffff, the 32
 * set bits shifted right by those that `size` bytes don't hold. A layout
 * works it out once, when it's created, and holds it, and the check of its
 * version uses it.
 */
export function maxLength(size: OffsetSize): number {
    return 0xffff_ffff >>> (32 - 8 * size);
}

/**
 * The offset size of an offset type, for a nested table that starts with an
 * offset type of its own rather than a layout
 *
 * @throws {RangeError} If `offsetType` isn't `'uint8'`, `'uint16'` or
 * `'uint32'`.
 */
export function offsetSizeOf(offsetType: OffsetType): OffsetSize {
    assertOffsetType(offsetType);
    return OFFSET_SIZES[offsetType];
}

/** The offset type of an offset size, as errors name it */
export function offsetTypeOf(size: OffsetSize): OffsetType {
    return size === SIZEOF_8
        ? 'uint8'
        : size === SIZEOF_16
          ? 'uint16'
          : 'uint32';
}

/**
 * Checks that `count`, of a table's fields, an array's elements or a vector's
 * items, is a non-negative integer, which a table can be written with
 *
 * @throws {RangeError} If it isn't.
 */
export function assertCount(count: number): void {
    if (!isCount(count)) {
        throw countError(count);
    }
}

/** Whether `count` is a non-negative integer, as {@link assertCount} checks */
export function isCount(count: number): boolean {
    return Number.isSafeInteger(count) && count >= 0;
}

function countError(count: number): RangeError {
    return new RangeError(
        `A count must be a non-negative integer, not ${count}`
    );
}

/**
 * Checks an alignment that a caller gave, which arrays of structs and nested
 * tables are padded to. An array's alignment is its element size, which
 * needs no check.
 *
 * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8.
 */
export function assertAlignment(alignment: ElementSize): void {
    if (!(
        alignment === SIZEOF_8 ||
        alignment === SIZEOF_16 ||
        alignment === SIZEOF_32 ||
        alignment === SIZEOF_64
    )) {
        throw alignmentError(alignment);
    }
}

// Keeping the error message out of assertAlignment()'s bytecode lets V8
// inline setItemEndAligned() into serializeAlignedSeriesList(). On Node 27
// alpha, writing 100 aligned tables took 6.24 µs instead of 6.60 µs.
function alignmentError(alignment: number): RangeError {
    return new RangeError(
        `An alignment of ${alignment} isn't 1, 2, 4 or 8 bytes`
    );
}

/**
 * The bytes that bring `offset`, from a table's start, to a multiple of
 * `alignment`, which is 1, 2, 4 or 8
 */
export function padding(offset: number, alignment: ElementSize): number {
    const remainder = offset % alignment;
    return remainder === 0 ? 0 : alignment - remainder;
}

/**
 * Checks that `value` is one of the offset types. It must be the string itself:
 * `Object.hasOwn()` would also find `['uint8']`, which converts to its key.
 *
 * @throws {RangeError} If it isn't.
 */
function assertOffsetType(value: unknown): asserts value is OffsetType {
    if (typeof value !== 'string') {
        throw new RangeError(
            `An offset type must be a string such as 'uint16', not a value of type ${typeof value}`
        );
    }

    if (!Object.hasOwn(OFFSET_SIZES, value)) {
        throw new RangeError(`${value} isn't an offset type`);
    }
}

/**
 * The error of a version that doesn't fit in the header's slots: a
 * `BuildError` for a whole number too large for them, and a `RangeError` for
 * a value that no version is
 */
function versionError(version: number, offsetType: OffsetType): RangeError {
    return Number.isInteger(version) && version >= 0
        ? new BuildError({ kind: 'version-too-large', version, offsetType })
        : new RangeError(
              `Version ${version} doesn't fit in a ${offsetType} slot`
          );
}

/** Whether `value` is a whole number that `size` bytes hold unsigned */
function fitsIn(value: number, size: OffsetSize): boolean {
    return Number.isInteger(value) && value >= 0 && value <= maxLength(size);
}
