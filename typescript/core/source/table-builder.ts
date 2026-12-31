import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import { BuildError } from './errors.ts';
import {
    assertAlignment,
    assertCount,
    headerLength,
    nestedHeaderLength,
    padding,
    DEFAULT_LAYOUT,
    type Layout,
    type TableLayout
} from './layout.ts';
import {
    storeFloat32,
    storeFloat64,
    storeInt8,
    storeInt16,
    storeInt32,
    storeInt64
} from './scalars.ts';
import {
    arrayBytes,
    stringBytes,
    stringVectorBytes,
    vectorBytes
} from './table-length.ts';
import { newTableReader, TableReader } from './table-reader.ts';
import {
    copyTable,
    endTableWithOffsetType,
    newTableWriter,
    reserveScalar,
    setAbsent,
    setBoolArray,
    setItemEnd,
    setItemEndAligned,
    setString,
    setStringVector,
    setStruct,
    setStructArray,
    setTable,
    setVector,
    setVectorAligned,
    structCount,
    FLOAT32,
    FLOAT64,
    INT8,
    INT16,
    INT32,
    INT64,
    UINT8,
    UINT16,
    UINT32,
    UINT64,
    type TableWriter
} from './table-writer.ts';
import type { ElementSize, OffsetSize } from './types.ts';
import {
    setFloat16Array,
    setFloat32Array,
    setFloat64Array,
    setInt8Array,
    setInt16Array,
    setInt32Array,
    setInt64Array,
    setUint8Array,
    setUint16Array,
    setUint32Array,
    setUint64Array
} from './write-arrays.ts';

// The kinds of field, which finalize() switches on to write each value: the
// writer's scalar types, INT8 to FLOAT64, which are 0 to 9, and then the
// others
const INT8_ARRAY = 10;
const UINT8_ARRAY = 11;
const INT16_ARRAY = 12;
const UINT16_ARRAY = 13;
const INT32_ARRAY = 14;
const UINT32_ARRAY = 15;
const INT64_ARRAY = 16;
const UINT64_ARRAY = 17;
const FLOAT32_ARRAY = 18;
const FLOAT64_ARRAY = 19;
const STRING = 20;
const TABLE = 21;
const VECTOR = 22;
const STRUCT = 23;
const STRUCT_ARRAY = 24;
/** A table recorded in place, whose fields' records follow its own */
const TABLE_IN_PLACE = 25;
/** A vector recorded in place, whose items' fields' records follow its own */
const VECTOR_IN_PLACE = 26;
/** A vector of strings, whose strings are encoded when it's written */
const STRING_VECTOR = 27;
/** An array of bools, written as a `uint8` array of 1 and 0 */
const BOOL_ARRAY = 28;
/**
 * A float16, which `writeField()` writes rather than `#writeFields()`, so
 * that the scalars before it are written as they were
 */
const FLOAT16 = 29;
const FLOAT16_ARRAY = 30;
/** A field left out, which takes an offset of 0 and no bytes */
const ABSENT = 31;
/**
 * A vector whose items are padded, which `writeField()` writes rather than
 * `#writeFields()`, so that the vectors whose items aren't are written as
 * they were. Its value is the builder that holds it, with its items.
 */
const VECTOR_ALIGNED = 32;

/** The size of a scalar of each kind, INT8 to FLOAT64 */
const SIZES: readonly ElementSize[] = [1, 1, 2, 2, 4, 4, 8, 8, 4, 8];

/** The longest that an array can be, 2^32 - 1 */
const MAX_ARRAY_LENGTH = 0xffff_ffff;

// What `_records` is in every builder that has written its table. No setter
// stores into it: each of them rejects a written builder, and a `fill` can't
// write the builder that it's recording in, as `#assertComplete()` checks.
const NO_RECORDS: unknown[] = [];

/**
 * The value of a field of kind `VECTOR_ALIGNED`: the builder that holds the
 * vector, whose offset type decides how each item is written, and its items
 */
type AlignedVector = [TableBuilder, ReadonlyArray<TableBuilder | Uint8Array>];

/**
 * The fields of a table that a {@link TableBuilder} records in place, which
 * its `setTableInPlace()` and `setVectorInPlace()` give to `fill`: the
 * builder itself, without `bytes()` and `finalize()`, whose setters set the
 * nested table's fields while `fill` runs.
 */
export type TableItem = Omit<TableBuilder, 'bytes' | 'finalize'>;

/**
 * Builds a table: a header with one offset per field, after the table's total
 * length and version when its layout has them, followed by the fields in the
 * order they're set. Arrays, strings and vectors start with their count, and a
 * vector then holds the end of each item. Arrays of scalars and of structs are
 * padded so their elements are aligned from the start of the table. Fields are read back by index with `TableReader.rootOffset()`, or
 * `TableReader.fieldOffset()` for a table nested in another.
 *
 * Setting a field records it and counts the table's length. `finalize()` then
 * writes every field, in order, through a {@link TableWriter} into bytes of
 * exactly that length, so the values must not change in between: arrays whose
 * lengths changed so that the fields no longer fit the table, or no longer
 * fill it, make it throw a `RangeError` and leave the builder unfinalized.
 * Tables nested from their builders are written by the same writer, straight
 * into this one. `setTableInPlace()` and `setVectorInPlace()` record a
 * nested table, or each item of a vector, among this builder's own fields
 * instead, without a builder of its own, and write the same bytes as nested
 * builders. A setter throws a `RangeError`, and leaves the builder as it
 * was, when its field would make the table longer than the layout's
 * `offsetType` addresses: 255 bytes, 64 KiB or 4 GiB. Typed arrays of a
 * field's element type are copied as bytes; any other array-like, such as a
 * `number[]` or a typed array of another type, is converted as the typed
 * array's constructor would.
 */
export class TableBuilder {
    /**
     * The table once written: its bytes, and then the reader of them that
     * `finalize()` returns
     */
    declare private _written: Uint8Array | TableReader | undefined;

    declare private readonly _layout: Layout;

    // What the builder counts of the table whose fields it's recording: its
    // own, or, while a `fill` runs, those of the table that it records in
    // place, until it restores its own
    declare private _fields: number;
    /** The number of fields set so far */
    private _count = 0;
    /** The table's length so far, which is where the next field goes */
    declare private _offset: number;
    /**
     * The largest alignment that a field needs from the table's start, which
     * a parent pads this table to when it nests it
     */
    private _alignment: ElementSize = SIZEOF_8;
    /** The number of tables being recorded in place, one in another */
    private _nesting = 0;

    // A record of three slots per field, in one plain array sized up front
    // for the table's own fields: its kind, the alignment that it's padded
    // to, if it is, and its value. The writer pads each field and writes its
    // offset as it reaches it, so the record needn't hold either. A table
    // recorded in place holds its number of fields, and its fields' records
    // follow, and a vector recorded in place holds its count, and its items'
    // number of fields in place of an alignment, since items aren't padded,
    // and each item's records follow. Small typed arrays took four times as
    // long to allocate, and an array per slot made setting a small table's
    // fields take twice as long. The slots are literals, since named
    // constants made building a small table 5-9% slower in d8.
    declare private _records: unknown[];
    /** The number of slots recorded, where the next record goes */
    private _recorded = 0;
    /**
     * The slots that the records have room for, at least: those recorded,
     * and three for each field that the tables being recorded have left to
     * set. Every record is stored within them, so that a store never grows
     * the array: once one did, V8 slowed every builder's stores, and a small
     * table took a third longer to build.
     */
    declare private _reserved: number;

    /**
     * @param fields - The number of fields that the table will hold.
     * @param layout - The table's header and offset type, which its readers
     * must use too, with the version to write to the header when it has one.
     * @throws {RangeError} If `fields` isn't a non-negative integer.
     * @throws {BuildError} If the header alone is longer than the layout
     * addresses.
     */
    constructor(fields: number, layout?: TableLayout);
    constructor(fields: number, layout: Layout = DEFAULT_LAYOUT) {
        this._layout = layout;
        this._fields = fields;
        this._offset = headerLength(fields, layout);

        this._records = new Array(fields * 3);
        this._reserved = fields * 3;
    }

    /**
     * Writes the table, once, and returns a `TableReader` that reads it; later
     * calls return the same reader.
     *
     * @throws {BuildError} If fewer fields were set than the table holds, or
     * the fields no longer fill the table.
     * @throws {RangeError} If the fields no longer fit the table.
     */
    finalize(): TableReader {
        const written = this._written ?? this.#write();
        if (written instanceof TableReader) {
            return written;
        }

        const reader = newTableReader(written, this._layout);
        this._written = reader;

        return reader;
    }

    /**
     * Writes the table, once, as `finalize()` does, and returns its bytes,
     * which `finalize()` then returns a reader of
     *
     * @throws {BuildError} If fewer fields were set than the table holds, or
     * the fields no longer fill the table.
     * @throws {RangeError} If the fields no longer fit the table.
     */
    bytes(): Uint8Array {
        const written = this._written ?? this.#write();
        return written instanceof TableReader ? written.bytes() : written;
    }

    setInt8(value: number): void {
        this.#setScalar(value, INT8, SIZEOF_8);
    }

    setUint8(value: number): void {
        this.#setScalar(value, UINT8, SIZEOF_8);
    }

    setInt16(value: number): void {
        this.#setScalar(value, INT16, SIZEOF_16);
    }

    setUint16(value: number): void {
        this.#setScalar(value, UINT16, SIZEOF_16);
    }

    setInt32(value: number): void {
        this.#setScalar(value, INT32, SIZEOF_32);
    }

    setUint32(value: number): void {
        this.#setScalar(value, UINT32, SIZEOF_32);
    }

    setInt64(value: bigint): void {
        this.#setScalar(value, INT64, SIZEOF_64);
    }

    setUint64(value: bigint): void {
        this.#setScalar(value, UINT64, SIZEOF_64);
    }

    /**
     * Sets a float16: the value rounded to the nearest float16, ties to even,
     * as `TableWriter.setFloat16()` writes it
     */
    setFloat16(value: number): void {
        this.#setScalar(value, FLOAT16, SIZEOF_16);
    }

    setFloat32(value: number): void {
        this.#setScalar(value, FLOAT32, SIZEOF_32);
    }

    setFloat64(value: number): void {
        this.#setScalar(value, FLOAT64, SIZEOF_64);
    }

    /* @inline */
    #setScalar(value: number | bigint, kind: number, size: ElementSize): void {
        this.#addField(kind, value, size);
    }

    /**
     * Sets an array field. An `Int8Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Int8Array(values)` would, which takes several times as long.
     */
    setInt8Array(values: ArrayLike<number> | Int8Array): void {
        this.#setArray(values, INT8_ARRAY, SIZEOF_8);
    }

    /**
     * Sets an array field. A `Uint8Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Uint8Array(values)` would, which takes several times as long.
     */
    setUint8Array(values: ArrayLike<number> | Uint8Array): void {
        this.#setArray(values, UINT8_ARRAY, SIZEOF_8);
    }

    /**
     * Sets an array field. An `Int16Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Int16Array(values)` would, which takes several times as long.
     */
    setInt16Array(values: ArrayLike<number> | Int16Array): void {
        this.#setArray(values, INT16_ARRAY, SIZEOF_16);
    }

    /**
     * Sets an array field. A `Uint16Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Uint16Array(values)` would, which takes several times as long.
     */
    setUint16Array(values: ArrayLike<number> | Uint16Array): void {
        this.#setArray(values, UINT16_ARRAY, SIZEOF_16);
    }

    /**
     * Sets an array field. An `Int32Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Int32Array(values)` would, which takes several times as long.
     */
    setInt32Array(values: ArrayLike<number> | Int32Array): void {
        this.#setArray(values, INT32_ARRAY, SIZEOF_32);
    }

    /**
     * Sets an array field. A `Uint32Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Uint32Array(values)` would, which takes several times as long.
     */
    setUint32Array(values: ArrayLike<number> | Uint32Array): void {
        this.#setArray(values, UINT32_ARRAY, SIZEOF_32);
    }

    /**
     * Sets an array field. A `BigInt64Array` is copied as bytes; any other
     * array-like, such as a `bigint[]` or another typed array, is converted as
     * `new BigInt64Array(values)` would, which takes several times as long.
     */
    setInt64Array(values: ArrayLike<bigint> | BigInt64Array): void {
        this.#setArray(values, INT64_ARRAY, SIZEOF_64);
    }

    /**
     * Sets an array field. A `BigUint64Array` is copied as bytes; any other
     * array-like, such as a `bigint[]` or another typed array, is converted as
     * `new BigUint64Array(values)` would, which takes several times as long.
     */
    setUint64Array(values: ArrayLike<bigint> | BigUint64Array): void {
        this.#setArray(values, UINT64_ARRAY, SIZEOF_64);
    }

    /**
     * Sets an array field. A `Float16Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is rounded to
     * float16s as `new Float16Array(values)` would, as `setFloat16()` rounds
     * a value.
     */
    setFloat16Array(values: ArrayLike<number> | Float16Array): void {
        this.#setArray(values, FLOAT16_ARRAY, SIZEOF_16);
    }

    /**
     * Sets an array field. A `Float32Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Float32Array(values)` would, which takes several times as long.
     */
    setFloat32Array(values: ArrayLike<number> | Float32Array): void {
        this.#setArray(values, FLOAT32_ARRAY, SIZEOF_32);
    }

    /**
     * Sets an array field. A `Float64Array` is copied as bytes; any other
     * array-like, such as a `number[]` or another typed array, is converted as
     * `new Float64Array(values)` would, which takes several times as long.
     */
    setFloat64Array(values: ArrayLike<number> | Float64Array): void {
        this.#setArray(values, FLOAT64_ARRAY, SIZEOF_64);
    }

    // Inlining gives each setter its own length load. Rolldown then folds
    // the size check, leaving just values.length for 8-bit elements.
    /* @inline */
    #setArray(
        values: ArrayLike<number> | ArrayLike<bigint>,
        kind: number,
        elementSize: ElementSize
    ): void {
        this.#addArray(
            kind,
            values,
            elementSize === 1 ? values.length : values.length * elementSize,
            elementSize
        );
    }

    /**
     * Sets an array of bools, which is written as a `uint8` array, 1 for
     * each true value and 0 for each false one
     */
    setBoolArray(values: ArrayLike<boolean>): void {
        this.#addArray(BOOL_ARRAY, values, values.length, SIZEOF_8);
    }

    /** Writes `string` as UTF-8, with lone surrogates replaced by U+FFFD */
    setString(string: string): void {
        // The writer encodes it in place, so only its length is counted here
        this.#addField(STRING, string, stringBytes(string, this.#size()));
    }

    /**
     * Writes a vector of strings, each as UTF-8 with lone surrogates
     * replaced by U+FFFD, after the end of each, which lets readers find any
     * string without reading the others. It takes no more bytes for each
     * string than the end of it, where a vector of tables of one string
     * takes each table's offset and the string's count too.
     *
     * It takes an array, rather than any array-like, since a string is an
     * array-like of strings too, of one character each.
     */
    setStringVector(strings: readonly string[]): void {
        // The writer encodes them in place, so only their lengths are
        // counted here
        this.#addField(
            STRING_VECTOR,
            strings,
            stringVectorBytes(strings, this.#size())
        );
    }

    /**
     * Sets the next field as absent: an offset of 0 and no value. A reader
     * finds it by comparing the field's offset, from
     * `TableReader.rootOffset()`, with 0, or one from `fieldOffset()` with
     * the nested table's position, before it reads the field, so only a
     * format whose readers make that check for the field can leave it out.
     */
    setAbsent(): void {
        this.#addField(ABSENT, undefined, 0);
    }

    /**
     * Sets a struct field from its bytes: its scalars, little-endian, one
     * after another, which are written as they are, without padding.
     */
    setStruct(bytes: Uint8Array): void {
        this.#addField(STRUCT, bytes, bytes.length);
    }

    /**
     * Sets an array of structs of `size` bytes each, from their bytes one
     * after another. It's padded so that the structs start at a multiple of
     * `alignment` from the start of the table, which is the size of the
     * structs' largest scalar.
     *
     * @throws {RangeError} If `size` isn't a non-negative integer, or
     * `alignment` isn't 1, 2, 4 or 8.
     * @throws {BuildError} If `bytes` aren't a whole number of structs, or
     * `size` is 0.
     */
    setStructArray(
        bytes: Uint8Array,
        size: number,
        alignment: ElementSize
    ): void {
        structCount(bytes.length, size);
        assertAlignment(alignment);

        this.#addField(
            STRUCT_ARRAY,
            [bytes, size],
            arrayBytes(this._offset, this.#size(), bytes.length, alignment),
            alignment
        );
        this.#alignTo(alignment);
    }

    /**
     * Embeds a table, from its builder or its bytes, without a length prefix.
     * Readers find the fields of a headerless table of this table's offset
     * type with `TableReader.fieldOffset()` from the field's offset, and read
     * a table of another offset type from that offset to this table's end,
     * with a `TableReader` of its own layout.
     *
     * A builder must have all its fields set. `finalize()` writes it straight
     * into this table, without bytes of its own, so its values must not change
     * until then either. It can still be finalized or nested elsewhere too,
     * since a complete builder doesn't change. A builder that was finalized
     * already, or whose layout has a header, is finalized and copied instead.
     * A headerless builder of another `offsetType` is written in place with
     * its own offsets, and `finalize()` throws a `BuildError` if it's longer
     * than its offset type addresses.
     *
     * The nested table's typed arrays are aligned from its own start, so it's
     * padded to start at a multiple of `alignment`, which they need to be read
     * as views rather than copies. For a builder, the default is the largest
     * alignment of its arrays and nested tables, or 1 if it has neither. For bytes, the default of 4 suits tables of 8-, 16-
     * and 32-bit elements; pass 8 for a table with 64-bit arrays.
     *
     * @throws {BuildError} If the builder has fields left to set.
     * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8.
     */
    setTable(
        table: TableBuilder | Uint8Array,
        alignment: ElementSize = table instanceof TableBuilder
            ? // oxlint-disable-next-line eslint/no-underscore-dangle -- another builder's own field, which the rule allows only after `this`
              table._alignment
            : SIZEOF_32
    ): void {
        assertAlignment(alignment);

        this.#addField(
            TABLE,
            table,
            padding(this._offset, alignment) + TableBuilder.#lengthOf(table),
            alignment
        );
        this.#alignTo(alignment);
    }

    /**
     * Writes a vector of tables, from their builders or their bytes, after
     * the end of each, which lets readers find any item without reading the
     * others. Builders must have all their fields set, and are written
     * straight into this table as `setTable()` writes them, with their own
     * offset type, except for those finalized already and those whose layout
     * has a header, which are finalized and copied.
     *
     * By default items aren't padded, so their typed arrays are read as
     * copies when they don't happen to be aligned. With an `alignment`,
     * each item is padded to start at a multiple of it from the start of
     * this table, as `setTable()` pads a single table, so that the arrays
     * are read in place: pass the largest element size of the arrays that
     * the items and the tables nested in them hold. The padding of the
     * first item lies before the vector's count, and the last item takes
     * none after it. An alignment of 1 pads nothing.
     *
     * @throws {BuildError} If a builder has fields left to set.
     * @throws {RangeError} If `alignment` is given and isn't 1, 2, 4 or 8.
     */
    setVector(
        vector: ReadonlyArray<TableBuilder | Uint8Array>,
        alignment?: ElementSize
    ): void {
        if (alignment !== undefined) {
            this.#setVectorAligned(vector, alignment);
            return;
        }

        let byteLength = vectorBytes(vector.length, this.#size());
        for (let i = 0; i < vector.length; i++) {
            byteLength += TableBuilder.#lengthOf(vector[i]);
        }

        this.#addField(VECTOR, vector, byteLength);
    }

    /**
     * `setVector()` with an alignment: the vector's length counts the
     * padding before each item, as a sizer adds it, after the count and the
     * ends for the first item, which is as long as the padding that the
     * writer puts before them
     */
    #setVectorAligned(
        vector: ReadonlyArray<TableBuilder | Uint8Array>,
        alignment: ElementSize
    ): void {
        assertAlignment(alignment);
        let byteLength = vectorBytes(vector.length, this.#size());
        for (let i = 0; i < vector.length; i++) {
            byteLength += padding(this._offset + byteLength, alignment);
            byteLength += TableBuilder.#lengthOf(vector[i]);
        }

        const value: AlignedVector = [this, vector];
        this.#addField(VECTOR_ALIGNED, value, byteLength, alignment);
        this.#alignTo(alignment);
    }

    /**
     * Records a table of `fields` fields nested in this one, in place,
     * without a builder of its own: `fill` sets its fields, in order, on the
     * {@link TableItem} that it's given, and each is recorded straight among
     * this builder's fields. It's written as a nested builder of this
     * table's offset type and no header is: padded to start at a multiple of
     * its largest alignment, as `setTable()` pads a builder by default, and
     * into the same bytes.
     *
     * The item is this builder, whose setters set the nested table's fields
     * until `fill` returns. The table can't be finalized or nested meanwhile.
     *
     * @throws {RangeError} If `fields` isn't a non-negative integer, `fill`
     * leaves fields of the table unset, or as the other setters throw.
     * @throws What `fill` throws. Either way, the builder is left as it was.
     */
    setTableInPlace(fields: number, fill: (table: TableItem) => void): void {
        this.#recordTable(fields, fill);
    }

    /**
     * Records a vector of `count` tables of `fields` fields each, in place,
     * as `setTableInPlace()` records one: `fill(item, index)` sets the fields
     * of item `index`, for each in order. Items aren't padded, as
     * `setVector()` doesn't pad them.
     *
     * @throws {RangeError} If `count` or `fields` isn't a non-negative
     * integer.
     * @throws {BuildError} If the vector's count and item ends and its items'
     * offsets make the table too long, before any item is recorded, `fill`
     * leaves fields of an item unset, or as the other setters throw.
     * @throws What `fill` throws. Either way, the builder is left as it was.
     */
    setVectorInPlace(
        count: number,
        fields: number,
        fill: (item: TableItem, index: number) => void
    ): void {
        this.#recordVector(count, fields, fill);
    }

    /** The offset size, the width of offsets, lengths and header slots */
    #size(): OffsetSize {
        return this._layout.offsetSize();
    }

    /** `setTableInPlace()` */
    #recordTable(fields: number, fill: (table: TableItem) => void): void {
        this.#assertRoom();
        const header = nestedHeaderLength(fields, this._layout);

        const parentFields = this._fields;
        const count = this._count;
        const offset = this._offset;
        const alignment = this._alignment;
        const record = this._recorded;
        const reserved = this._reserved;

        this.#startInPlace(TABLE_IN_PLACE, 0, fields);
        try {
            this.#startTable(fields, header);
            fill(this);
            this.#assertSet();
        } catch (error) {
            this.#restore(parentFields, count, offset, alignment);
            this.#truncate(record, reserved);
            throw error;
        }

        const length = this._offset;
        const tableAlignment = this._alignment;
        this.#restore(parentFields, count, offset, alignment);

        // Padded from this table's length, as a nested builder is
        const total = offset + padding(offset, tableAlignment) + length;
        if (!(total <= this._layout.maxLength())) {
            this.#truncate(record, reserved);
            throw tooLong(count, total, this._layout);
        }

        this._records[record + 1] = tableAlignment;
        this._offset = total;
        this._count = count + 1;
        this.#alignTo(tableAlignment);
    }

    /** `setVectorInPlace()` */
    #recordVector(
        count: number,
        fields: number,
        fill: (item: TableItem, index: number) => void
    ): void {
        assertCount(count);
        this.#assertRoom();

        // The count, the items' ends and their offsets, which fail before
        // any item is recorded, rather than after a `fill` for each
        const header = nestedHeaderLength(fields, this._layout);
        const index = this._count;
        const offset = this._offset;
        const start = offset + vectorBytes(count, this.#size());
        const headers = start + count * header;
        if (!(headers <= this._layout.maxLength())) {
            throw tooLong(index, headers, this._layout);
        }

        const parentFields = this._fields;
        const alignment = this._alignment;
        const record = this._recorded;
        const reserved = this._reserved;

        // Room for the fewest records that the items record, one for each
        // of their fields, which is all of them unless they nest tables of
        // their own. Their offsets fit in the table, so there are at most a
        // few slots for each of its bytes.
        const fewest = reserved + count * fields * 3;
        if (fewest > this._records.length) {
            this._records.length = fewest;
        }

        let length = start;
        this.#startInPlace(VECTOR_IN_PLACE, fields, count);
        try {
            for (let item = 0; item < count; item++) {
                this.#startTable(fields, header);
                fill(this, item);
                this.#assertSet();

                length += this._offset;
            }
        } catch (error) {
            this.#restore(parentFields, index, offset, alignment);
            this.#truncate(record, reserved);
            throw error;
        }

        this.#restore(parentFields, index, offset, alignment);
        if (!(length <= this._layout.maxLength())) {
            this.#truncate(record, reserved);
            throw tooLong(index, length, this._layout);
        }

        this._offset = length;
        this._count = index + 1;
    }

    /**
     * Records a table or vector in place, as a field of the table being
     * recorded, whose fields' or items' records follow, and starts counting
     * their fields rather than this table's
     */
    #startInPlace(kind: number, alignment: number, value: number): void {
        const records = this._records;
        const record = this._recorded;
        records[record] = kind;
        records[record + 1] = alignment;
        records[record + 2] = value;

        this._recorded = record + 3;
        this._nesting++;
    }

    /**
     * Counts the fields of a table of `fields` fields recorded in place,
     * whose header of `header` bytes holds only their offsets
     */
    #startTable(fields: number, header: number): void {
        const reserved = this._reserved + fields * 3;
        if (reserved > this._records.length) {
            this.#grow(reserved);
        }
        this._reserved = reserved;

        this._fields = fields;
        this._count = 0;
        this._offset = header;
        this._alignment = SIZEOF_8;
    }

    /**
     * Counts the table's own fields again, or its parent's, after recording
     * one in place: those set so far, its length and its alignment
     */
    #restore(
        fields: number,
        count: number,
        offset: number,
        alignment: ElementSize
    ): void {
        this._fields = fields;
        this._count = count;
        this._offset = offset;
        this._alignment = alignment;
        this._nesting--;
    }

    /**
     * Grows the records to at least `slots` slots, at least doubling them
     * up to the longest array, so that recording many tables in place grows
     * them a few times
     *
     * @throws {RangeError} If `slots` is longer than an array can be.
     */
    #grow(slots: number): void {
        const records = this._records;
        records.length = Math.max(
            slots,
            Math.min(2 * records.length, MAX_ARRAY_LENGTH)
        );
    }

    /**
     * Removes the records from `recorded` on, which leaves the builder as it
     * was before a table that failed, with room for `reserved` slots, and
     * releases their values, which may be large arrays
     */
    #truncate(recorded: number, reserved: number): void {
        this._records.fill(undefined, recorded, this._recorded);
        this._recorded = recorded;
        this._reserved = reserved;
    }

    /** Pads the array so that its elements, after the length, are aligned */
    #addArray(
        kind: number,
        values: unknown,
        byteLength: number,
        alignment: ElementSize
    ): void {
        this.#addField(
            kind,
            values,
            arrayBytes(this._offset, this.#size(), byteLength, alignment),
            alignment
        );
        this.#alignTo(alignment);
    }

    #alignTo(alignment: ElementSize): void {
        if (alignment > this._alignment) {
            this._alignment = alignment;
        }
    }

    /**
     * The byte length of a table to nest, which a builder knows once all its
     * fields are set
     *
     * @throws {RangeError} If the builder has fields left to set.
     */
    static #lengthOf(table: TableBuilder | Uint8Array): number {
        if (!(table instanceof TableBuilder)) {
            return table.length;
        }

        table.#assertComplete();
        // oxlint-disable-next-line eslint/no-underscore-dangle -- another builder's own field, which the rule allows only after `this`
        return table._offset;
    }

    /**
     * @throws {TypeError} If a table is being recorded in place, whose fields
     * the builder is counting rather than its own.
     * @throws {RangeError} If the table has fields left to set.
     */
    #assertComplete(): void {
        if (this._nesting !== 0) {
            throw new TypeError(
                "A table can't be finalized or nested while a table is recorded in place in it"
            );
        }

        this.#assertSet();
    }

    /** @throws {BuildError} If the table being counted has fields left to set. */
    #assertSet(): void {
        if (this._count !== this._fields) {
            throw incomplete(this._count, this._fields);
        }
    }

    /**
     * Checks that a field can be added, as `#addField()` does, before
     * recording a table in place
     *
     * @throws {BuildError} If the table already holds all its fields.
     * @throws {TypeError} If the table is already written.
     */
    #assertRoom(): void {
        if (this._written !== undefined) {
            throw new TypeError('The table was already finalized');
        }

        if (this._count === this._fields) {
            throw tooManyFields(this._fields);
        }
    }

    /**
     * Records a field of `byteLength` bytes, which include the padding that
     * aligns it to `alignment`, if it's padded. Checking the table's length
     * here, rather than in finalize(), reports a field too long for the
     * layout from its own setter and leaves the builder as it was. Every
     * offset and length is shorter than the table, so the table's length is
     * the one value to check.
     *
     * @throws {BuildError} If the table already holds all its fields, or the
     * field would make it longer than the layout addresses.
     * @throws {TypeError} If the table is already written.
     */
    #addField(
        kind: number,
        value: unknown,
        byteLength: number,
        alignment?: ElementSize
    ): void {
        if (this._written !== undefined) {
            throw new TypeError('The table was already finalized');
        }

        const index = this._count;
        if (index === this._fields) {
            throw tooManyFields(this._fields);
        }

        const length = this._offset + byteLength;
        const layout = this._layout;
        if (!(length <= layout.maxLength())) {
            throw tooLong(index, length, layout);
        }

        const records = this._records;
        const record = this._recorded;
        records[record] = kind;
        records[record + 1] = alignment;
        records[record + 2] = value;

        this._recorded = record + 3;
        this._offset = length;
        this._count = index + 1;
    }

    /**
     * Writes the table into bytes of the length that its fields counted
     *
     * @throws {RangeError} If fewer fields were set than the table holds, or
     * the fields no longer fit the bytes or fill them.
     */
    #write(): Uint8Array {
        this.#assertComplete();

        const writer = newTableWriter(
            new Uint8Array(this._offset),
            this._fields,
            this._layout
        );
        this.#writeFields(writer, 0, this._fields);
        const bytes = writer.bytes();

        // Release the values, which may be large arrays
        this._records = NO_RECORDS;
        this._written = bytes;

        return bytes;
    }

    /**
     * Writes the `fields` fields of a table, whose records start at slot
     * `start`, in order, each with its index in the table, and returns where
     * their records, and those of the tables recorded in place in them, end
     */
    #writeFields(writer: TableWriter, start: number, fields: number): number {
        const records = this._records;
        let record = start;

        for (let index = 0; index < fields; index++) {
            const kind = records[record] as number;
            const alignment = records[record + 1] as ElementSize;
            const value = records[record + 2];
            record += 3;

            if (kind <= FLOAT64) {
                // The writer reserves the scalar and writes its offset, and
                // its store follows here, rather than in a function, which
                // V8 could compile on its own first: TurboFan would then
                // count the stores that it inlined against the budget.
                // #writeFields() itself stays over V8's limit for inlining,
                // 460 bytes of bytecode, as `yarn package:check` checks, so
                // that V8 doesn't inline it into #writeInPlace(), where the
                // scalars would take the budget of the nested tables' calls
                const position = reserveScalar(writer, index, SIZES[kind]);
                const bytes = writer.target();
                switch (kind) {
                    case INT8:
                    case UINT8:
                        storeInt8(bytes, position, value as number);
                        break;

                    case INT16:
                    case UINT16:
                        storeInt16(bytes, position, value as number);
                        break;

                    case INT32:
                    case UINT32:
                        storeInt32(bytes, position, value as number);
                        break;

                    case INT64:
                    case UINT64:
                        storeInt64(bytes, position, value as bigint);
                        break;

                    case FLOAT32:
                        storeFloat32(bytes, position, value as number);
                        break;

                    case FLOAT64:
                        storeFloat64(bytes, position, value as number);
                        break;
                }
            } else if (kind === TABLE) {
                setTable(writer, index, alignment);
                this.#writeTable(writer, value as TableBuilder | Uint8Array);
            } else if (kind === VECTOR) {
                this.#writeVector(
                    writer,
                    index,
                    value as ReadonlyArray<TableBuilder | Uint8Array>
                );
            } else if (kind === TABLE_IN_PLACE) {
                setTable(writer, index, alignment);
                record = this.#writeInPlace(writer, record, value as number);
            } else if (kind === VECTOR_IN_PLACE) {
                // A vector recorded in place holds its items' fields in
                // place of an alignment
                const vector = setVector(writer, index, value as number);
                for (let item = 0; item < (value as number); item++) {
                    record = this.#writeInPlace(writer, record, alignment);
                    setItemEnd(writer, vector, item);
                }
            } else {
                writeField(writer, index, kind, value, alignment);
            }
        }

        return record;
    }

    /**
     * Writes a table recorded in place, of `fields` fields whose records
     * start at slot `start`, and returns where they end
     */
    #writeInPlace(writer: TableWriter, start: number, fields: number): number {
        const parent = writer.startTable(fields);
        const end = this.#writeFields(writer, start, fields);
        writer.endTable(parent);

        return end;
    }

    #writeVector(
        writer: TableWriter,
        index: number,
        items: ReadonlyArray<TableBuilder | Uint8Array>
    ): void {
        const vector = setVector(writer, index, items.length);

        for (let i = 0; i < items.length; i++) {
            this.#writeTable(writer, items[i]);
            setItemEnd(writer, vector, i);
        }
    }

    /**
     * Writes field `index`, a vector whose items are padded to `alignment`,
     * as its builder's `#writeVector()` writes one whose items aren't. It's
     * static, and internal to the package, so that `writeField()` can call
     * it: `#writeFields()` then stays as it was.
     *
     * @internal
     */
    static writeVectorAligned(
        writer: TableWriter,
        index: number,
        vector: AlignedVector,
        alignment: ElementSize
    ): void {
        // By index, since destructuring an array takes its iterator
        const builder = vector[0];
        const items = vector[1];
        const count = items.length;
        const position = setVectorAligned(writer, index, count, alignment);

        for (let i = 0; i < count; i++) {
            builder.#writeTable(writer, items[i]);
            setItemEndAligned(writer, position, i, count, alignment);
        }
    }

    /**
     * Writes a builder straight into the writer, between `startTable()` and
     * `endTable()`, unless it was finalized already or its layout has a
     * header, which a table nested in the writer's doesn't. Those tables,
     * and bytes, are copied. A builder of another offset type than this
     * table's starts with its own, and ends with the check of its length.
     */
    #writeTable(writer: TableWriter, table: TableBuilder | Uint8Array): void {
        /* oxlint-disable eslint/no-underscore-dangle -- another builder's own field, which the rule allows only after `this` */
        if (!(table instanceof TableBuilder)) {
            copyTable(writer, table);
        } else if (
            table._written === undefined &&
            table.#size() === this.#size() &&
            table._layout.headerSize() === 0
        ) {
            const parent = writer.startTable(table._fields);
            table.#writeFields(writer, 0, table._fields);
            writer.endTable(parent);
        } else if (
            table._written === undefined &&
            table._layout.headerSize() === 0
        ) {
            const parent = writer.startTable(
                table._fields,
                table._layout.offsetType()
            );
            table.#writeFields(writer, 0, table._fields);
            endTableWithOffsetType(writer, parent);
        } else {
            copyTable(writer, table.bytes());
        }
        /* oxlint-enable eslint/no-underscore-dangle */
    }
}

/**
 * Writes a field of a kind that `#writeFields()` doesn't write itself, each
 * through the writer's setter of its kind.
 *
 * Its bytecode stays over V8's limit for inlining, 460 bytes, as `yarn
 * package:check` checks: 624 bytes in Node 26. So TurboFan
 * compiles it on its own, with the setters that it calls, rather than
 * inlining it and them into `#writeFields()`, where they take the budget of
 * `#writeInPlace()`, `startTable()` and `endTable()`.
 */
function writeField(
    writer: TableWriter,
    index: number,
    kind: number,
    value: unknown,
    alignment: ElementSize
): void {
    switch (kind) {
        case INT8_ARRAY:
            setInt8Array(writer, index, value as ArrayLike<number>);
            break;

        case UINT8_ARRAY:
            setUint8Array(writer, index, value as ArrayLike<number>);
            break;

        case INT16_ARRAY:
            setInt16Array(writer, index, value as ArrayLike<number>);
            break;

        case UINT16_ARRAY:
            setUint16Array(writer, index, value as ArrayLike<number>);
            break;

        case INT32_ARRAY:
            setInt32Array(writer, index, value as ArrayLike<number>);
            break;

        case UINT32_ARRAY:
            setUint32Array(writer, index, value as ArrayLike<number>);
            break;

        case INT64_ARRAY:
            setInt64Array(writer, index, value as ArrayLike<bigint>);
            break;

        case UINT64_ARRAY:
            setUint64Array(writer, index, value as ArrayLike<bigint>);
            break;

        case FLOAT32_ARRAY:
            setFloat32Array(writer, index, value as ArrayLike<number>);
            break;

        case FLOAT64_ARRAY:
            setFloat64Array(writer, index, value as ArrayLike<number>);
            break;

        case STRING:
            setString(writer, index, value as string);
            break;

        case STRUCT:
            setStruct(writer, index, value as Uint8Array);
            break;

        case STRUCT_ARRAY: {
            const [bytes, size] = value as [Uint8Array, number];
            setStructArray(writer, index, bytes, size, alignment);
            break;
        }

        // Last, so that the kinds before them are written as they were
        case STRING_VECTOR:
            setStringVector(writer, index, value as readonly string[]);
            break;

        case BOOL_ARRAY:
            setBoolArray(writer, index, value as ArrayLike<boolean>);
            break;

        case FLOAT16:
            writer.setFloat16(index, value as number);
            break;

        case FLOAT16_ARRAY:
            setFloat16Array(writer, index, value as ArrayLike<number>);
            break;

        case ABSENT:
            setAbsent(writer, index);
            break;

        case VECTOR_ALIGNED:
            TableBuilder.writeVectorAligned(
                writer,
                index,
                value as AlignedVector,
                alignment
            );
            break;
    }
}

// The errors are built outside #addField, which stays small enough to inline
// into every setter

function tooManyFields(fields: number): BuildError {
    return new BuildError({ kind: 'too-many-fields', fields });
}

function tooLong(index: number, length: number, layout: Layout): BuildError {
    return new BuildError({
        kind: 'too-long',
        index,
        length,
        offsetType: layout.offsetType()
    });
}

function incomplete(set: number, fields: number): BuildError {
    return new BuildError({ kind: 'incomplete', set, fields });
}
