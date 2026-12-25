// The description of the conformance suite in `cases.json`, which every
// implementation loads to read and rebuild the tables. README.md explains
// the format.

export type ScalarType =
    | 'int8'
    | 'uint8'
    | 'int16'
    | 'uint16'
    | 'int32'
    | 'uint32'
    | 'int64'
    | 'uint64'
    | 'float16'
    | 'float32'
    | 'float64';

export type ArrayType = `${ScalarType}[]`;

/**
 * A value as JSON holds it: a number, a 64-bit integer as a decimal string,
 * since JSON numbers lose precision past 2^53 in JavaScript, or one of the
 * floats that JSON has no number for: "NaN", "Infinity", "-Infinity" or "-0".
 */
export type JsonNumber = number | string;

export type OffsetType = 'uint8' | 'uint16' | 'uint32';

/** The offset size, the width in bytes of an offset type */
export type OffsetSize = 1 | 2 | 4;

export type Alignment = 1 | 2 | 4 | 8;

export interface LayoutDescription {
    sized: boolean;
    versioned: boolean;
    offsetType: OffsetType;
}

export interface TableDescription {
    layout: LayoutDescription;
    /** The version in the header, present when the layout is versioned */
    version?: number;
    fields: FieldDescription[];
    /**
     * How many fields a reader of a later revision of the table knows after
     * `fields`, each of which it must find missing from the table. Only the
     * cases of presence have it.
     */
    missing?: number;
}

/**
 * A field left out of its table, whose offset is 0. Only the cases of
 * presence have it.
 */
export interface AbsentField {
    type: 'absent';
}

/** A table nested from its builder or from the bytes that its builder writes */
export interface NestedTable {
    from: 'builder' | 'bytes';
    table: TableDescription;
}

export interface TableField extends NestedTable {
    type: 'table';
    /** The alignment passed to `setTable()`, absent for its default */
    alignment?: Alignment;
}

/** A scalar of a struct, with its value */
export interface StructScalar {
    type: ScalarType;
    value: JsonNumber;
}

/**
 * An array of structs: the types of the scalars of each, and the values of
 * every struct's scalars in that order
 */
export interface StructArrayField {
    type: 'struct[]';
    fields: ScalarType[];
    items: JsonNumber[][];
}

export type FieldDescription =
    | { type: ScalarType; value: JsonNumber }
    | BoolField
    | { type: ArrayType; value: JsonNumber[] }
    | BoolArrayField
    | { type: 'string'; value: string }
    | StringVectorField
    | { type: 'struct'; fields: StructScalar[] }
    | StructArrayField
    | TableField
    | { type: 'vector'; items: NestedTable[]; alignment?: Alignment }
    | AbsentField;

/**
 * A bool, which the runtimes write as the uint8 1 or 0 and read as true when
 * its byte isn't 0
 */
export interface BoolField {
    type: 'bool';
    value: boolean;
}

/**
 * An array of bools, which the runtimes write as a uint8[] of 1 and 0 and
 * read as true where a byte isn't 0
 */
export interface BoolArrayField {
    type: 'bool[]';
    value: boolean[];
}

/**
 * A vector of strings: a count, the end of each string, and the strings'
 * UTF-8, one after another
 */
export interface StringVectorField {
    type: 'string[]';
    value: string[];
}

export type ArrayField = Extract<FieldDescription, { type: ArrayType }>;

/**
 * Whether a field is an array of integers or floats, rather than of structs
 * or bools, or a vector of strings
 */
export function isArrayField(field: FieldDescription): field is ArrayField {
    return (
        field.type !== 'struct[]' &&
        field.type !== 'bool[]' &&
        field.type !== 'string[]' &&
        field.type.endsWith('[]')
    );
}

/** The element type of an array type */
export function elementTypeOf(type: ArrayType): ScalarType {
    return type.slice(0, -2) as ScalarType;
}

export interface ValidCase {
    name: string;
    description: string;
    /** The table's bytes, relative to `cases.json` */
    file: string;
    table: TableDescription;
}

/** How an invalid case's bytes differ from its valid case's */
export type Corruption =
    | { kind: 'truncate'; length: number }
    | { kind: 'overwrite'; at: number; bytes: number[] };

/**
 * Bytes that read the fields of a valid case before `field` as it describes
 * them, and then throw a decode error reading `field`
 */
export interface InvalidCase {
    name: string;
    description: string;
    file: string;
    /** The name of the valid case whose table description reads the bytes */
    case: string;
    corruption: Corruption;
    field: number;
    /**
     * The decode error that reading `field` fails with, absent where it
     * depends on the host, as README.md describes
     */
    error?: DecodeErrorDescription;
}

/**
 * A decode error, of a kind that every implementation reports with these
 * numbers, in its own words
 */
export type DecodeErrorDescription =
    | {
          kind: 'out-of-range';
          /** Where the read starts */
          position: number;
          /** How many bytes it reads, which can exceed 2^32 */
          byteLength: number;
          /** The length of the bytes */
          available: number;
      }
    | {
          kind: 'invalid-utf8';
          /**
           * Where the string's length lies, or where a string of a vector
           * of strings starts
           */
          position: number;
      }
    | {
          kind: 'item-ends-before-start';
          /** Where the vector item or string starts */
          position: number;
          end: number;
      };

/** Returns a copy of `bytes` with the corruption applied */
export function corrupt(bytes: Uint8Array, corruption: Corruption): Uint8Array {
    if (corruption.kind === 'truncate') {
        return bytes.slice(0, corruption.length);
    }

    const corrupted = bytes.slice();
    corrupted.set(corruption.bytes, corruption.at);

    return corrupted;
}

/**
 * Bytes that differ from a valid case's but read the values that it
 * describes, since readers accept more than writers write, such as any byte
 * other than 0 as a true bool. They aren't rebuilt.
 */
export interface EquivalentCase {
    name: string;
    description: string;
    file: string;
    /** The name of the valid case whose table description reads the bytes */
    case: string;
    corruption: Corruption;
}

/**
 * A value that a writer converts to a float16, and the two bytes, little-endian,
 * that it writes: rounded to the nearest float16, ties to even, to infinity
 * past the largest finite value, to subnormals and to zeros of its sign, and a
 * NaN to the quiet NaN 0x7e00. Each value is exact as a float32 and as a
 * float64, so that it converts alike from either.
 */
export interface Conversion {
    name: string;
    description: string;
    type: 'float16';
    value: JsonNumber;
    bytes: number[];
}

/** What a read reads: a value of a field's type, or a nested field's offset */
export type ReadType =
    | ScalarType
    | ArrayType
    | 'bool[]'
    | 'string'
    | 'string[]'
    | 'struct'
    | 'struct[]'
    | 'vector'
    | 'field-offset';

/**
 * A read of bytes that aren't a table's, at a position that the case gives,
 * which returns `value` or fails with `error`
 */
export interface Read {
    name: string;
    description: string;
    bytes: number[];
    layout: LayoutDescription;
    read: ReadType;
    position: number;
    /**
     * The item of a vector, the string of a vector of strings, or the field
     * of a `field-offset`
     */
    index?: number;
    /** The size of a struct, or of each struct of an array */
    size?: number;
    /**
     * A scalar or an array as a field holds it, a string, the strings of a
     * vector of strings, the bytes of a struct or of an array of structs, or
     * a position. A vector has none: its reads fail.
     */
    value?: JsonNumber | JsonNumber[] | boolean[] | string | string[];
    error?: DecodeErrorDescription;
}

/** `length` copies of `fill`, described rather than written out */
export interface Fill<T> {
    fill: T;
    length: number;
}

/**
 * A table that a rejection builds: a table description with the number of
 * fields that its builder is made for, when that isn't how many it sets, and
 * with fields that may hold fills
 */
export interface RejectionTable {
    layout: LayoutDescription;
    version?: number;
    /** The number of fields of the builder, when it isn't `fields.length` */
    count?: number;
    fields: RejectionField[];
}

export interface RejectionItem {
    from: 'builder' | 'bytes';
    table: RejectionTable;
}

/**
 * A field of a rejection: any field of a description, an array of `length`
 * copies of a value, a vector of strings of which some are a character
 * `length` times, an array of structs as its bytes, a nested table of a
 * rejection, or a vector of `length` copies of an item, nested from one
 * builder or bytes
 */
export type RejectionField =
    | FieldDescription
    | { type: ArrayType; value: Fill<JsonNumber> }
    | { type: 'string[]'; value: Array<string | Fill<string>> }
    | { type: 'struct[]'; size: number; alignment: Alignment; bytes: number[] }
    | {
          type: 'table';
          from: 'builder' | 'bytes';
          alignment?: Alignment;
          table: RejectionTable;
      }
    | { type: 'vector'; items: RejectionItem[] | Fill<RejectionItem> };

/** Where building a table fails: making its builder, a setter, or finishing */
export type BuildStep =
    | { at: 'constructor' }
    | { at: 'field'; field: number }
    | { at: 'finish' };

/**
 * A build error, of a kind that every implementation reports with these
 * numbers, in its own words
 */
export type BuildErrorDescription =
    | { kind: 'version-too-large'; version: number; offsetType: OffsetType }
    | { kind: 'header-too-long'; fields: number; offsetType: OffsetType }
    | { kind: 'too-many-fields'; fields: number }
    | {
          kind: 'too-long';
          index: number;
          length: number;
          offsetType: OffsetType;
      }
    | { kind: 'incomplete'; set: number; fields: number }
    | { kind: 'not-whole-structs'; length: number; size: number };

/**
 * A table that a builder rejects at `fails`, with `error`, and the
 * neighbouring table that it builds
 */
export interface Rejection {
    name: string;
    description: string;
    table: RejectionTable;
    fails: BuildStep;
    error: BuildErrorDescription;
    /**
     * The nearest table that builds, the largest where the rejected one is
     * too large. It's built up to the step at which the rejected table
     * fails, and finished into `length` bytes where a length is given.
     */
    neighbour: { table: RejectionTable; length?: number };
}

export interface Suite {
    valid: ValidCase[];
    equivalent: EquivalentCase[];
    invalid: InvalidCase[];
    conversions: Conversion[];
    reads: Read[];
    rejections: Rejection[];
}

/**
 * Returns a number as JSON holds it, with the floats that JSON has no number
 * for as their names
 */
export function toJsonNumber(value: number): JsonNumber {
    if (Number.isNaN(value)) {
        return 'NaN';
    }

    if (value === Number.POSITIVE_INFINITY) {
        return 'Infinity';
    }

    if (value === Number.NEGATIVE_INFINITY) {
        return '-Infinity';
    }

    return Object.is(value, -0) ? '-0' : value;
}

/**
 * Returns a number that JSON holds as a number or the name of a float.
 *
 * @throws {TypeError} If `value` is any other string, such as a 64-bit
 * integer's.
 */
export function fromJsonNumber(value: JsonNumber): number {
    switch (value) {
        case 'NaN':
            return Number.NaN;

        case 'Infinity':
            return Number.POSITIVE_INFINITY;

        case '-Infinity':
            return Number.NEGATIVE_INFINITY;

        case '-0':
            return -0;
    }

    if (typeof value !== 'number') {
        throw new TypeError(`Not a number: ${value}`);
    }

    return value;
}
