import { SIZEOF_8, SIZEOF_16, SIZEOF_32, SIZEOF_64 } from './constants.ts';
import {
    setFloat16Elements,
    setFloat32Elements,
    setFloat64Elements,
    setInt8Elements,
    setInt16Elements,
    setInt32Elements,
    setInt64Elements,
    setUint8Elements,
    setUint16Elements,
    setUint32Elements,
    setUint64Elements
} from './elements.ts';
import { encodeInto } from './encoding.ts';
import { BuildError } from './errors.ts';
import {
    assertAlignment,
    assertCount,
    headerLength,
    maxLength,
    offsetSizeOf,
    offsetTypeOf,
    padding,
    TableLayout
} from './layout.ts';
import {
    setSlot,
    storeFloat16,
    storeFloat32,
    storeFloat64,
    storeInt8,
    storeInt16,
    storeInt32,
    storeInt64
} from './scalars.ts';
import {
    copyScratchStrings,
    encodeScratchStringVector,
    holdsScratchStrings,
    scratchStringVectorEnd
} from './string-scratch.ts';
import {
    arrayBytes,
    stringBytes,
    stringVectorBytes,
    vectorBytes
} from './table-length.ts';
import { assertStructSize } from './table-reader.ts';
import type { ElementSize, OffsetSize, OffsetType } from './types.ts';

/**
 * The parent that `startTable()` returns for a table of its own offset type
 * is its parent's start times this, plus the parent's offset size, which is
 * 1, 2 or 4: the two in one number, so that the caller holds one value for
 * `endTableWithOffsetType()`, as it holds the start for `endTable()`. A start
 * is under 2^32, so the number is exact. Returning the two in an object made
 * some vectors of tables over 20% slower to write in Node.
 */
const PARENT_SIZES = 8;

/**
 * Ends the fields of a nested table that `startTable(fields, offsetType)`
 * started with its own offset type, on a `TableSizer` or a `TableWriter`,
 * and gives the parent its offset type back. Call it where `endTable()`
 * would end the table: after its last field, and before a vector's
 * `setItemEnd()`.
 *
 * It's a function rather than an argument of `endTable()`, where even an
 * optional one made V8 inline fewer setters into the writes of vectors whose
 * items have their parent's offset type.
 *
 * @param parent - What that `startTable()` returned.
 * @throws {BuildError} Of kind `'too-long'` if the table is longer than its
 * offset type addresses: past 255 bytes, 64 KiB or 4 GiB.
 */
export function endTableWithOffsetType(
    writer: TableSizer | TableWriter,
    parent: number
): void {
    const size = writer.offsetSize();
    const length = writer.tableLength();
    if (!(length <= maxLength(size))) {
        throw tooLongError(length, offsetTypeOf(size));
    }

    // The low three bits, of a token that may be past 2^32
    const parentSize = (parent & (PARENT_SIZES - 1)) as OffsetSize;
    writer.endTable((parent - parentSize) / PARENT_SIZES);
    writer.restoreOffsetSize(parentSize);
}

/**
 * The zeros that pad a vector's item to its alignment, by their number, 0
 * to 7. The writer copies them as it copies a table's bytes, with its check
 * that they fit, so that it needs no write of padding besides its own, which
 * every consumer of the class would hold. They're views of the same bytes,
 * made once, since a view made for each item would cost more than its copy.
 */
const PADDINGS: readonly Uint8Array[] = /* @__PURE__ */ (() => {
    const zeros = new Uint8Array(SIZEOF_64 - 1);

    return Array.from({ length: SIZEOF_64 }, (_, length) =>
        zeros.subarray(0, length)
    );
})();

/**
 * Writes the offset and count of vector field `index`, of `count` tables, as
 * `TableWriter.setVector()` does, for a vector whose items each start at a
 * multiple of `alignment` from the table's start, so that a reader borrows
 * their typed arrays in place. `alignment` is the items' own: the largest
 * element size of the arrays that they and the tables nested in them hold.
 *
 * The padding of the first item lies before the vector's count, so that the
 * item still follows the ends, where readers look for it. Each item then
 * ends with {@link setItemEndAligned}, which pads before the next one. An
 * empty vector takes no padding.
 *
 * The sizer takes no call of its own for it: add the vector with
 * `addVector(count)`, and then call `addTable(alignment)` before each item's
 * `startTable()`, the first included. The sizer then pads the first item
 * after the count and the ends, and the writer before them, which is the
 * same number of bytes.
 *
 * It and `setItemEndAligned()` are functions rather than methods of the
 * writer, so that a bundler leaves them out of code that writes no aligned
 * vector, and so that `setVector()` and `setItemEnd()` stay as they are.
 *
 * @returns The vector's position, which `setItemEndAligned()` takes.
 * @throws {RangeError} If `count` isn't a non-negative integer, `alignment`
 * isn't 1, 2, 4 or 8, or the padding, the count and the ends don't fit, in
 * which case none of them is written.
 */
export function setVectorAligned(
    writer: TableWriter,
    index: number,
    count: number,
    alignment: ElementSize
): number {
    assertCount(count);
    assertAlignment(alignment);

    if (count !== 0) {
        const slots = vectorBytes(count, writer.offsetSize());
        const length = padding(writer.tableLength() + slots, alignment);
        // Before the padding is written, so that a vector that doesn't fit
        // leaves the writer and its bytes as they were
        assertFits(writer.target(), writer.position() + length + slots);
        TableWriter.copyTable(writer, PADDINGS[length]);
    }

    return writer.setVector(index, count);
}

/**
 * Writes the end of item `item` of a vector that {@link setVectorAligned}
 * started, as `TableWriter.setItemEnd()` does, after the padding that the
 * next item needs, which the end includes. The last item takes none, so the
 * vector ends where its last item does.
 *
 * @param count - The count that `setVectorAligned()` took.
 * @param alignment - The alignment that `setVectorAligned()` took.
 * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8, or the padding
 * doesn't fit, before any of it is written.
 */
export function setItemEndAligned(
    writer: TableWriter,
    vector: number,
    item: number,
    count: number,
    alignment: ElementSize
): void {
    assertAlignment(alignment);
    if (item + 1 < count) {
        const length = padding(writer.tableLength(), alignment);
        TableWriter.copyTable(writer, PADDINGS[length]);
    }

    writer.setItemEnd(vector, item);
}

/**
 * Counts the bytes of a table, so that a {@link TableWriter} can write it
 * into bytes of exactly that length. It's for code that knows a table's
 * fields before it writes them, such as the code that tafla-gen generates,
 * which writes tables without recording their fields as `TableBuilder` does.
 *
 * The fields are added in order, each with its type's method, which takes
 * what decides its length: nothing for a scalar, the count of an array, the
 * string itself. A nested table is added with `addTable()`, and a vector
 * with `addVector()`, and the fields of each such table then follow between
 * `startTable()` and `endTable()`. The sizer pads arrays and nested tables
 * as the writer pads them, so a writer that takes the same fields in the same
 * order writes each where the sizer counted it.
 */
export class TableSizer {
    declare private readonly _layout: TableLayout;
    declare private readonly _fields: number;
    /** The offset size, the width of offsets, lengths and header slots */
    declare private _size: OffsetSize;
    /** The table's length so far, which is where the next field goes */
    declare private _position: number;
    /** The start of the table being sized, which arrays are aligned from */
    private _table = 0;
    /**
     * The vectors of strings that the sizer encodes into the string scratch
     * that `withStringScratch()` gave it, or `undefined` if it counts them
     */
    private _scratch: ScratchVectors | undefined = undefined;
    /**
     * Where the next vector of strings that the sizer encodes goes in the
     * scratch, or -1 once it counts them, as it does once one didn't fit, or
     * the scratch was taken since. The scratch's take and start lie in
     * `_scratch`, and the writers find where each vector ends from its count
     * and ends there, so that the class's field initializer stays within the
     * 27 bytes of bytecode that Node 24 inlines without counting it.
     */
    private _strings = -1;

    /**
     * @param fields - The number of fields that the table holds.
     * @param layout - The table's header and offset type, which its readers
     * must use too, with the version that the writer writes to the header
     * when it has one.
     * @throws {RangeError} If `fields` isn't a non-negative integer.
     * @throws {BuildError} If the header alone is longer than the layout
     * addresses.
     */
    constructor(fields: number, layout: TableLayout = TableLayout.DEFAULT) {
        this._layout = layout;
        this._fields = fields;
        this._size = layout.offsetSize();
        this._position = headerLength(fields, layout);
    }

    /**
     * The byte length of the table, with every field added
     *
     * @throws {BuildError} If the table is too long for its offset type:
     * longer than 255 bytes, 64 KiB or 4 GiB. It names no field, since the
     * sizer checks the length once every field is added.
     */
    byteLength(): number {
        const length = this._position;
        assertAddressable(length, this._layout);

        return length;
    }

    /**
     * Returns a writer of the table, which takes its fields in the order
     * that they were added. It writes into new bytes of the table's length,
     * or into the start of `bytes`, and its `bytes()` then returns the view
     * of them that holds the table.
     *
     * Bytes that are written again, as by the next table written into them,
     * change that view and what's read from it. The caller decides when, so
     * the bytes are theirs: the writer keeps no reference to them once it's
     * done. Reusing them saves allocating and zeroing new bytes: in Node 27,
     * about 0.2 µs for a table of 1-3 KB, and 12 µs for one of 1.2 MB, whose
     * new pages fault on their first write, but nothing for a table of up to
     * 64 bytes, which V8 allocates on its heap.
     *
     * @param bytes - Bytes to write the table into, from their start, which
     * needn't be zero.
     * @throws {BuildError} If the table is too long for its offset type,
     * before anything is written.
     * @throws {RangeError} If it's longer than `bytes`, before anything is
     * written.
     */
    writer(bytes?: Uint8Array): TableWriter {
        const length = this.byteLength();

        return newTableWriter(
            bytes === undefined
                ? new Uint8Array(length)
                : tableBytes(bytes, length),
            this._fields,
            this._layout
        );
    }

    /**
     * Returns a writer of the table into new bytes, as `writer()` does, that
     * copies the vectors of strings that a sizer of `withStringScratch()`
     * encoded into the string scratch, while the scratch holds them, rather
     * than encoding them again. `writer()` leaves this out, so that the code
     * that tafla-gen generates for a message without vectors of strings
     * inlines less bytecode.
     *
     * It's for the code that tafla-gen generates, and may change with it.
     *
     * @throws {BuildError} As `writer()` does: if the table is too long for
     * its offset type.
     */
    stringScratchWriter(): TableWriter {
        const writer = this.writer();
        const scratch = this._scratch;
        if (scratch != null) {
            TableWriter.useScratchStrings(writer, scratch);
        }

        return writer;
    }

    /**
     * Returns a sizer of a table of `fields` fields in `layout`, as the
     * constructor does, that encodes each vector of strings added to it,
     * the table's own and those of the tables nested in it, into the string
     * scratch of take `take`, one after another from `position`, as they lie
     * in the table, until one may need more room than the scratch keeps: it
     * and the vectors after it are counted. Strings are counted, as they are
     * without the scratch.
     *
     * The writers that its `stringScratchWriter()` returns copy the vectors
     * that it encoded, rather than encoding them again, unless the scratch
     * was taken since, and those of `writer()` encode them. Each
     * `setStringVector()` copies the next vector that the sizer encoded when
     * it's given the same array, which the sizer added, and otherwise
     * encodes it and every vector after it, so the table holds the vectors
     * that the writer is given. An array changed between the passes is
     * written as the sizer encoded it.
     *
     * `take` must be the caller's, from `takeStringScratch()`, and given to
     * no other sizer. A take of 0, or a `position` that isn't a non-negative
     * integer, leaves the sizer counting every vector, as the constructor's
     * does, and so does a take that's no longer the scratch's, from the
     * vector at which it was taken since. The sizer asks whether it holds
     * the scratch before each vector, so a getter of the fields, run between
     * two vectors, may take it. It doesn't ask between the strings of a
     * vector: an array whose elements are getters that take the scratch, as
     * generated code never gives it, may have the sizer encode its strings
     * over those of the sizer that took it.
     *
     * It's for the code that tafla-gen generates, which encodes a message's
     * strings once, and may change with it.
     *
     * @throws {RangeError} As the constructor does: if `fields` isn't a
     * non-negative integer.
     * @throws {BuildError} As the constructor does: if the header alone is
     * longer than the layout addresses.
     */
    static withStringScratch(
        fields: number,
        layout: TableLayout,
        take: number,
        position: number
    ): TableSizer {
        const sizer = new TableSizer(fields, layout);
        // `>>> 0` keeps a non-negative integer of up to 32 bits as it is
        if (take !== 0 && position >>> 0 === position) {
            sizer.#useStringScratch(take, position);
        }

        return sizer;
    }

    /**
     * Starts the fields of a nested table or vector item of `fields` fields,
     * after its parent's `addTable()` or `addVector()`.
     *
     * A headerless table whose offset type differs from its parent's takes
     * its own `offsetType`, which its counts, lengths and offsets then have
     * until `endTableWithOffsetType()` ends it, as
     * `TableWriter.startTable()` describes.
     *
     * @returns The parent's start, which `endTable()` takes back. With an
     * `offsetType`, the parent's start and offset size, which only
     * `endTableWithOffsetType()` takes back.
     * @throws {RangeError} If `fields` isn't a non-negative integer, or
     * `offsetType` isn't `'uint8'`, `'uint16'` or `'uint32'`.
     */
    startTable(fields: number, offsetType?: OffsetType): number {
        assertCount(fields);

        // A table of its parent's offset type, which is nearly every table,
        // pays one comparison for it
        let parent = this._table;
        if (offsetType !== undefined) {
            parent = parent * PARENT_SIZES + this._size;
            this._size = offsetSizeOf(offsetType);
        }
        this._table = this._position;
        this._position += fields * this._size;

        return parent;
    }

    /** Ends the fields of the table that `startTable(fields)` started */
    endTable(parent: number): void {
        this._table = parent;
    }

    /**
     * The offset size of the table being sized, which is the size of the
     * offset type that the last `startTable()` gave it
     *
     * @internal
     */
    offsetSize(): OffsetSize {
        return this._size;
    }

    /**
     * The length so far of the table being sized, from its start
     *
     * @internal
     */
    tableLength(): number {
        return this._position - this._table;
    }

    /**
     * Gives the parent its offset size back, once
     * `endTableWithOffsetType()` has checked the table's length
     *
     * @internal
     */
    restoreOffsetSize(parentSize: OffsetSize): void {
        this._size = parentSize;
    }

    addInt8(): void {
        this._position += SIZEOF_8;
    }

    addUint8(): void {
        this._position += SIZEOF_8;
    }

    addInt16(): void {
        this._position += SIZEOF_16;
    }

    addUint16(): void {
        this._position += SIZEOF_16;
    }

    addInt32(): void {
        this._position += SIZEOF_32;
    }

    addUint32(): void {
        this._position += SIZEOF_32;
    }

    addInt64(): void {
        this._position += SIZEOF_64;
    }

    addUint64(): void {
        this._position += SIZEOF_64;
    }

    addFloat16(): void {
        this._position += SIZEOF_16;
    }

    addFloat32(): void {
        this._position += SIZEOF_32;
    }

    addFloat64(): void {
        this._position += SIZEOF_64;
    }

    // The array adders take the count of the elements, and throw a RangeError
    // for one that isn't a non-negative integer

    addInt8Array(count: number): void {
        this.#addArray(count, SIZEOF_8, SIZEOF_8);
    }

    addUint8Array(count: number): void {
        this.#addArray(count, SIZEOF_8, SIZEOF_8);
    }

    addInt16Array(count: number): void {
        this.#addArray(count, SIZEOF_16, SIZEOF_16);
    }

    addUint16Array(count: number): void {
        this.#addArray(count, SIZEOF_16, SIZEOF_16);
    }

    addInt32Array(count: number): void {
        this.#addArray(count, SIZEOF_32, SIZEOF_32);
    }

    addUint32Array(count: number): void {
        this.#addArray(count, SIZEOF_32, SIZEOF_32);
    }

    addInt64Array(count: number): void {
        this.#addArray(count, SIZEOF_64, SIZEOF_64);
    }

    addUint64Array(count: number): void {
        this.#addArray(count, SIZEOF_64, SIZEOF_64);
    }

    addFloat16Array(count: number): void {
        this.#addArray(count, SIZEOF_16, SIZEOF_16);
    }

    addFloat32Array(count: number): void {
        this.#addArray(count, SIZEOF_32, SIZEOF_32);
    }

    addFloat64Array(count: number): void {
        this.#addArray(count, SIZEOF_64, SIZEOF_64);
    }

    /**
     * Adds an array of `count` bools, a byte each, which needs no padding
     *
     * @throws {RangeError} If `count` isn't a non-negative integer.
     */
    addBoolArray(count: number): void {
        this.#addArray(count, SIZEOF_8, SIZEOF_8);
    }

    /** Adds a string, as UTF-8 with lone surrogates replaced by U+FFFD */
    addString(string: string): void {
        this._position += stringBytes(string, this._size);
    }

    /**
     * Adds a struct of `size` bytes, which may be 0
     *
     * @throws {RangeError} If `size` isn't a non-negative integer.
     */
    addStruct(size: number): void {
        if (!(Number.isSafeInteger(size) && size >= 0)) {
            throw new RangeError(
                `A struct's size must be a non-negative integer, not ${size}`
            );
        }

        this._position += size;
    }

    /**
     * Adds `count` structs of `size` bytes, padded so that they start at a
     * multiple of `alignment` from the start of the table
     *
     * @throws {RangeError} If `count` isn't a non-negative integer, `size` a
     * positive one, or `alignment` 1, 2, 4 or 8.
     * @throws {BuildError} If `size` is 0, which no bytes of structs are a
     * whole number of.
     */
    addStructArray(count: number, size: number, alignment: ElementSize): void {
        assertStructArraySize(size);
        assertAlignment(alignment);
        this.#addArray(count, size, alignment);
    }

    /**
     * Adds a nested table, padded to start at a multiple of `alignment`,
     * whose fields then follow between `startTable()` and `endTable()`
     *
     * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8.
     */
    addTable(alignment: ElementSize): void {
        assertAlignment(alignment);
        this._position += padding(this._position - this._table, alignment);
    }

    /**
     * Adds a vector of `count` tables, whose fields then follow, each
     * between `startTable()` and `endTable()`
     *
     * @throws {RangeError} If `count` isn't a non-negative integer.
     */
    addVector(count: number): void {
        assertCount(count);
        this._position += vectorBytes(count, this._size);
    }

    /**
     * Adds a vector of strings: its count, the end of each string, and each
     * string as UTF-8, with lone surrogates replaced by U+FFFD
     */
    addStringVector(strings: readonly string[]): void {
        this._position +=
            this._strings < 0
                ? stringVectorBytes(strings, this._size)
                : this.#encodeStringVector(strings);
    }

    /**
     * Adds a run of strings, fields that follow one another, which were
     * encoded already, as `encodeScratchString()` encodes them: `byteLength`
     * bytes of each string's count and UTF-8. The writer's
     * `reserveStringRun()` then moves past them, and the writer's caller
     * writes them, and each string's offset. It takes the place of each
     * string's `addString()`, which would count its UTF-8.
     *
     * It's for the code that tafla-gen generates, which encodes a message's
     * strings once, and may change with it.
     *
     * @returns The run's position in the writer's `target()`.
     */
    addStringRun(byteLength: number): number {
        const start = this._position;
        this._position = start + byteLength;

        return start;
    }

    /**
     * Adds `count` nested tables of `byteLength` bytes each, whose fields'
     * sizes the schema fixes, which the writer's caller writes whole: a
     * field's table, after `addTable()`, or a vector's items, after
     * `addVector()`. It takes the place of each table's `startTable()`,
     * adders and `endTable()`.
     *
     * It's for the code that tafla-gen generates, which knows each such
     * table's length, and may change with it.
     */
    addTableBytes(count: number, byteLength: number): void {
        this._position += count * byteLength;
    }

    /**
     * Has the sizer encode its vectors of strings into the string scratch of
     * take `take`, from `position`, for `withStringScratch()`
     */
    #useStringScratch(take: number, position: number): void {
        this._scratch = new ScratchVectors(take, position);
        this._strings = position;
    }

    /**
     * Encodes `strings` into the string scratch, as `addStringVector()` does
     * after `withStringScratch()`, and returns their bytes. Once the scratch
     * was taken since, as by a getter that serialized another message, the
     * sizer counts them, and the vectors after them, rather than write over
     * the strings of whoever took it.
     */
    #encodeStringVector(strings: readonly string[]): number {
        const start = this._strings;
        const scratch = this._scratch;
        if (scratch != null && holdsScratchStrings(scratch.take())) {
            const end = encodeScratchStringVector(start, strings, this._size);
            if (end >= 0) {
                scratch.add(strings);
                this._strings = end;
                return end - start;
            }
        }

        // The vectors added from now on are counted
        this._strings = -1;
        return stringVectorBytes(strings, this._size);
    }

    /**
     * Adds an array of `count` elements of `size` bytes, padded so that they
     * are aligned after the count
     */
    #addArray(count: number, size: number, alignment: ElementSize): void {
        assertCount(count);

        this._position += arrayBytes(
            this._position - this._table,
            this._size,
            count * size,
            alignment
        );
    }
}

/**
 * The vectors of strings that a sizer of `TableSizer.withStringScratch()`
 * encodes into the string scratch, one after another, which its writers
 * copy: the scratch's take, where they start in it, and the array of each,
 * which a writer copies only when it's given the same one. They belong to
 * the sizer and its writers, so the arrays are kept no longer than those
 * are, and each writer copies them from the start with a cursor of its own.
 */
class ScratchVectors {
    declare private readonly _take: number;
    declare private readonly _start: number;
    /** The number of vectors encoded */
    private _count = 0;
    /**
     * The first vector's array, kept in the object, so that a message whose
     * vectors that fit are one allocates nothing more: an array of them took
     * 224 more bytes for each message, in Node 26
     */
    private _first: readonly string[] | undefined = undefined;
    /** The arrays of the vectors after the first, once there are any */
    private _rest: Array<readonly string[]> | undefined = undefined;

    constructor(take: number, start: number) {
        this._take = take;
        this._start = start;
    }

    /** The take of the scratch that holds the vectors */
    take(): number {
        return this._take;
    }

    /** Where the vectors start in the scratch */
    start(): number {
        return this._start;
    }

    /** Adds the array of the vector encoded next */
    add(strings: readonly string[]): void {
        const count = this._count;
        if (count === 0) {
            this._first = strings;
        } else if (this._rest == null) {
            this._rest = [strings];
        } else {
            this._rest.push(strings);
        }
        this._count = count + 1;
    }

    /** Whether `strings` is the array of vector `index`, counted from 0 */
    isArray(index: number, strings: readonly string[]): boolean {
        // A writer may be given undefined, where a getter returns a vector
        // for the check of its presence and not for the read of its value,
        // which the first vector's field is before it's added
        if (index === 0) {
            return this._count > 0 && this._first === strings;
        }

        return index < this._count && this._rest?.[index - 1] === strings;
    }
}

// The scalar types, which are also the kinds of `TableBuilder`'s scalar fields
export const INT8 = 0;
export const UINT8 = 1;
export const INT16 = 2;
export const UINT16 = 3;
export const INT32 = 4;
export const UINT32 = 5;
export const INT64 = 6;
export const UINT64 = 7;
export const FLOAT32 = 8;
export const FLOAT64 = 9;

/**
 * Passed to `TableWriter`'s constructor by {@link newTableWriter}, whose
 * callers checked what the constructor would. Only the package can pass it,
 * so the constructor checks every other caller's arguments.
 */
const CHECKED = /* @__PURE__ */ Symbol('checked');

/** `TableWriter`'s constructor, as `newTableWriter()` calls it */
type CheckedTableWriter = new (
    bytes: Uint8Array,
    fields: number,
    layout: TableLayout,
    checked: typeof CHECKED
) => TableWriter;

/**
 * Writes a table forward into bytes of exactly its length, which a
 * {@link TableSizer} counted. Its writer comes from `TableSizer.writer()`, and
 * takes the fields that the sizer added, in the same order, each with its
 * index in its table.
 *
 * Each field's offset is written as the writer reaches the field. A nested
 * table follows its parent's `setTable()`, between `startTable()` and
 * `endTable()`; the items of a vector follow its `setVector()` the same way,
 * each followed by `setItemEnd()`, which writes where it ends. `TableBuilder`
 * writes through a writer too, once it has recorded its fields and counted
 * their length, so the two write the same bytes for the same fields.
 *
 * It's the target of the code that tafla-gen generates, whose calls follow
 * from the schema, so it doesn't check them again: fields are set in index
 * order, each once, as the sizer added them, and each vector item is followed
 * by its `setItemEnd()`. A field index outside its table, or an item outside
 * its vector, writes an offset or end over another slot or field, so the
 * table's bytes are undefined, though never outside them: a slot past them
 * isn't written. Hand-written tables use `TableBuilder`, which checks every
 * field. Counts that aren't non-negative integers, and alignments other than
 * 1, 2, 4 or 8, throw a `RangeError` before the writer moves.
 *
 * Every write stays within the bytes, even when they're part of a larger
 * buffer. A field that doesn't fit in them, as when it's longer than the one
 * that the sizer counted, throws a `RangeError` and leaves the writer where
 * it was, without writing any of the field: its offset, its count or length,
 * or its values. Only a string, whose UTF-8 length is known once it's
 * written, has then written what fits of it after the position, which may
 * end with the first bytes of a character. An array is written as long as
 * its `length` was when the setter read it, and one that has grown by the
 * time its elements are written throws the same way.
 *
 * Typed arrays of a field's element type are copied as bytes; any other
 * array-like, such as a `number[]` or a typed array of another type, is
 * converted as the typed array's constructor would. Values that don't fit
 * their type are written as `DataView`'s setters write them, and a `number`
 * given for an `int64` throws a `TypeError`, as they do. A scalar is checked
 * before its value is converted, so one that doesn't fit throws the
 * `RangeError` whatever its value.
 */
export class TableWriter {
    // Scalars, offsets and lengths are written as bytes rather than through
    // a DataView. V8 keeps a Uint8Array of up to 64 bytes on its heap until
    // something asks for its ArrayBuffer, as a DataView does: in Node 26 that
    // took 140 ns of the 290 ns that writing a Point of 60 bytes took, and
    // writing it as bytes took 140 ns in all. A vector of 100 tables of
    // scalars took 5-15% longer, which arrays of structs write faster anyway.
    declare private readonly _bytes: Uint8Array;
    /** The offset size, the width of offsets, lengths and header slots */
    declare private _size: OffsetSize;
    declare private readonly _headerSize: number;
    /** Where the next field goes */
    declare private _position: number;
    /** The start of the table being written, which its offsets count from */
    private _table = 0;
    /** The position of that table's first offset, after the root's header */
    declare private _slots: number;
    /**
     * The vectors of strings that the sizer encoded into the string scratch,
     * which the writer copies, or `undefined` once it encodes every vector
     */
    private _scratch: ScratchVectors | undefined = undefined;
    /** Where the next vector that the sizer encoded lies in the scratch */
    private _strings = 0;
    /** The number of the sizer's vectors that the writer copied */
    private _copied = 0;

    /**
     * Returns bytes for a table of `fields` fields in `layout`, `length`
     * bytes long, with its header written, the layout's version included
     * when it has one: new bytes, which are zero, or the start of `bytes`,
     * which needn't be. The caller writes every other byte, but for the zero
     * bytes of new ones: each field's offset, and the field.
     *
     * It's for the code that tafla-gen generates, which writes a message of
     * fields whose sizes the schema fixes, and a string after them, at
     * positions that it works out, without a sizer and a writer. It may
     * change with the generator.
     *
     * @throws {RangeError} As `TableSizer`'s constructor and its `writer()`
     * throw: if `fields` isn't a non-negative integer, or `length` is longer
     * than `bytes`, before writing any of them.
     * @throws {BuildError} As they throw too: if the header alone is longer
     * than the layout addresses, or `length` is longer than it addresses,
     * before writing any of them.
     */
    static tableBytes(
        fields: number,
        layout: TableLayout,
        length: number,
        bytes?: Uint8Array
    ): Uint8Array {
        return newTableBytes(fields, layout, length, bytes);
    }

    /**
     * Returns a writer of a table of `fields` fields in `layout` that writes
     * forward into the start of `bytes`, without a sizer: each string is
     * encoded once, straight into the table. `finish()` then writes the
     * header, once the table's length is known, and returns the table.
     *
     * The caller makes sure that the table fits, before it writes any byte:
     * `bytes` must have room for the most bytes that its fields can take,
     * and that room must be no longer than the layout addresses, so that
     * the writer never runs out of bytes, and the table's offsets never out
     * of range. The bytes past the table are left as they were.
     *
     * It's for the code that tafla-gen generates, whose `serializeInto()`
     * adds up that room from the fields' lengths. It may change with the
     * generator.
     *
     * @throws {RangeError} As `TableSizer`'s constructor throws: if `fields`
     * isn't a non-negative integer.
     * @throws {BuildError} As it throws too: if the header alone is longer
     * than the layout addresses.
     */
    static forward(
        bytes: Uint8Array,
        fields: number,
        layout: TableLayout
    ): TableWriter {
        headerLength(fields, layout);

        // The header that the constructor writes, of the bytes' length, is
        // written again by finish()
        return newTableWriter(bytes, fields, layout);
    }

    /**
     * Writes the header of a table of `fields` fields into `bytes`, which
     * must be as long as the table, as `TableSizer.writer()` makes them. They
     * needn't be zero: the writer writes every byte of the table, padding
     * included.
     *
     * @throws {RangeError} If `fields` isn't a non-negative integer, or
     * `bytes` are longer than the layout addresses.
     * @throws {BuildError} If the header alone is longer than the layout
     * addresses.
     */
    constructor(bytes: Uint8Array, fields: number, layout?: TableLayout);
    constructor(
        bytes: Uint8Array,
        fields: number,
        layout: TableLayout = TableLayout.DEFAULT,
        checked?: typeof CHECKED
    ) {
        if (checked !== CHECKED) {
            assertWritable(bytes, fields, layout);
        }

        const size = layout.offsetSize();
        const headerSize = layout.headerSize();
        this._bytes = bytes;
        this._size = size;
        this._headerSize = headerSize;
        this._slots = headerSize;
        this._position = headerSize + fields * size;

        writeHeader(bytes, layout);
    }

    /**
     * Returns the table's bytes.
     *
     * @throws {BuildError} If the fields didn't fill the bytes, as when they
     * differ from those that the sizer counted.
     */
    bytes(): Uint8Array {
        if (this._position !== this._bytes.length) {
            throw notAsSized(this._position, this._bytes.length);
        }

        return this._bytes;
    }

    /**
     * Ends a table that a writer from `forward()` wrote: writes the header of
     * `layout`, the layout that the writer was created with, for the
     * table's length, which is where its last field ended, and returns the
     * view of the bytes that holds the table.
     *
     * @throws {BuildError} Of kind `'not-as-sized'` if the fields ended past
     * the bytes, as when they changed after their room was added up: a
     * nested table's offsets and padding are written without a check, so
     * that their writes past the end are dropped, and the table's view
     * would be cut short at the end of the bytes. And as
     * `TableSizer.writer()` throws: if the table is too long for the
     * layout's offset type.
     */
    finish(layout: TableLayout): Uint8Array {
        const length = this._position;
        if (!(length <= this._bytes.length)) {
            throw notAsSized(length, this._bytes.length);
        }
        assertAddressable(length, layout);

        const table = this._bytes.subarray(0, length);
        if (this._headerSize !== 0) {
            writeHeader(table, layout);
        }

        return table;
    }

    /**
     * Starts the fields of a nested table or vector item of `fields` fields,
     * after its parent's `setTable()` or `setVector()`.
     *
     * A headerless table whose offset type differs from its parent's takes
     * its own `offsetType`: its offsets, counts, lengths and item ends, and
     * those of the tables that start within it without an offset type of
     * their own, are then of that type. End it with
     * `endTableWithOffsetType(writer, parent)`, of `tafla/generated`, rather
     * than `endTable()`, which checks its length against its offset type and
     * gives the parent its own back. A `TableSizer` counts it between the
     * same two calls.
     *
     * @returns The parent's start, which `endTable()` takes back. With an
     * `offsetType`, the parent's start and offset size, which only
     * `endTableWithOffsetType()` takes back.
     * @throws {RangeError} If `fields` isn't a non-negative integer, or
     * `offsetType` isn't `'uint8'`, `'uint16'` or `'uint32'`.
     */
    startTable(fields: number, offsetType?: OffsetType): number {
        assertCount(fields);

        // A table of its parent's offset type, which is nearly every table,
        // pays one comparison for it
        let parent = this._table;
        if (offsetType !== undefined) {
            parent = parent * PARENT_SIZES + this._size;
            this._size = offsetSizeOf(offsetType);
        }
        this._table = this._position;
        this._slots = this._position;
        this._position += fields * this._size;

        return parent;
    }

    /** Ends the fields of the table that `startTable(fields)` started */
    endTable(parent: number): void {
        this._table = parent;
        // Only the root starts at 0, and only its offsets follow a header
        this._slots = parent === 0 ? this._headerSize : parent;
    }

    /**
     * The offset size of the table being written, which is the size of the
     * offset type that the last `startTable()` gave it
     *
     * @internal
     */
    offsetSize(): OffsetSize {
        return this._size;
    }

    /**
     * The length so far of the table being written, from its start
     *
     * @internal
     */
    tableLength(): number {
        return this._position - this._table;
    }

    /**
     * Where the next field is written, from the start of `target()`
     *
     * @internal
     */
    position(): number {
        return this._position;
    }

    /**
     * Gives the parent its offset size back, once
     * `endTableWithOffsetType()` has checked the table's length
     *
     * @internal
     */
    restoreOffsetSize(parentSize: OffsetSize): void {
        this._size = parentSize;
    }

    setInt8(index: number, value: number): void {
        this.#setScalar(index, value, storeInt8, SIZEOF_8);
    }

    setUint8(index: number, value: number): void {
        this.#setScalar(index, value, storeInt8, SIZEOF_8);
    }

    setInt16(index: number, value: number): void {
        this.#setScalar(index, value, storeInt16, SIZEOF_16);
    }

    setUint16(index: number, value: number): void {
        this.#setScalar(index, value, storeInt16, SIZEOF_16);
    }

    setInt32(index: number, value: number): void {
        this.#setScalar(index, value, storeInt32, SIZEOF_32);
    }

    setUint32(index: number, value: number): void {
        this.#setScalar(index, value, storeInt32, SIZEOF_32);
    }

    setInt64(index: number, value: bigint): void {
        this.#setScalar(index, value, storeInt64, SIZEOF_64);
    }

    setUint64(index: number, value: bigint): void {
        this.#setScalar(index, value, storeInt64, SIZEOF_64);
    }

    /**
     * Writes `value` rounded to the nearest float16, ties to even, as
     * `DataView.setFloat16()` rounds it: magnitudes from 65,520 round to
     * infinity, and every NaN is written as the quiet NaN 0x7e00
     */
    setFloat16(index: number, value: number): void {
        this.#setScalar(index, value, storeFloat16, SIZEOF_16);
    }

    setFloat32(index: number, value: number): void {
        this.#setScalar(index, value, storeFloat32, SIZEOF_32);
    }

    setFloat64(index: number, value: number): void {
        this.#setScalar(index, value, storeFloat64, SIZEOF_64);
    }

    // A scalar's room is checked, and its value converted and stored, before
    // its offset is written, so that one that doesn't fit, or a number for an
    // int64, writes nothing. One that doesn't fit throws before its value is
    // converted.
    /* @inline */
    #setScalar<T extends number | bigint>(
        index: number,
        value: T,
        store: (bytes: Uint8Array, offset: number, value: T) => void,
        size: ElementSize
    ): void {
        assertFits(this._bytes, this._position + size);
        store(this._bytes, this._position, value);
        this.#setOffset(index);
        this._position += size;
    }

    setInt8Array(index: number, values: ArrayLike<number> | Int8Array): void {
        this.#setArray(index, values, setInt8Elements, SIZEOF_8);
    }

    setUint8Array(index: number, values: ArrayLike<number> | Uint8Array): void {
        this.#setArray(index, values, setUint8Elements, SIZEOF_8);
    }

    setInt16Array(index: number, values: ArrayLike<number> | Int16Array): void {
        this.#setArray(index, values, setInt16Elements, SIZEOF_16);
    }

    setUint16Array(
        index: number,
        values: ArrayLike<number> | Uint16Array
    ): void {
        this.#setArray(index, values, setUint16Elements, SIZEOF_16);
    }

    setInt32Array(index: number, values: ArrayLike<number> | Int32Array): void {
        this.#setArray(index, values, setInt32Elements, SIZEOF_32);
    }

    setUint32Array(
        index: number,
        values: ArrayLike<number> | Uint32Array
    ): void {
        this.#setArray(index, values, setUint32Elements, SIZEOF_32);
    }

    setInt64Array(
        index: number,
        values: ArrayLike<bigint> | BigInt64Array
    ): void {
        this.#setArray(index, values, setInt64Elements, SIZEOF_64);
    }

    setUint64Array(
        index: number,
        values: ArrayLike<bigint> | BigUint64Array
    ): void {
        this.#setArray(index, values, setUint64Elements, SIZEOF_64);
    }

    /**
     * Writes an array of float16s. A `Float16Array` is copied as its bytes;
     * any other array-like is rounded as `setFloat16()` rounds a value.
     */
    setFloat16Array(
        index: number,
        values: ArrayLike<number> | Float16Array
    ): void {
        this.#setArray(index, values, setFloat16Elements, SIZEOF_16);
    }

    setFloat32Array(
        index: number,
        values: ArrayLike<number> | Float32Array
    ): void {
        this.#setArray(index, values, setFloat32Elements, SIZEOF_32);
    }

    setFloat64Array(
        index: number,
        values: ArrayLike<number> | Float64Array
    ): void {
        this.#setArray(index, values, setFloat64Elements, SIZEOF_64);
    }

    /* @inline */
    #setArray<T extends number | bigint>(
        index: number,
        values: ArrayLike<T>,
        write: (
            bytes: Uint8Array,
            position: number,
            values: ArrayLike<T>,
            count: number
        ) => void,
        elementSize: ElementSize
    ): void {
        const count = values.length;
        const elements = this.#arrayElements(count, elementSize, elementSize);

        write(this._bytes, elements, values, count);
        this.#endArray(index, count, elements, count * elementSize);
    }

    /**
     * Writes an array of bools as a `uint8` array, 1 for each true value and
     * 0 for each false one. A loop writes them, since a `Uint8Array`'s
     * `set()` took 14 µs to convert 1,000 bools, where the loop took 1.2 µs,
     * in Node 26.
     */
    setBoolArray(index: number, values: ArrayLike<boolean>): void {
        const count = values.length;
        const elements = this.#arrayElements(count, SIZEOF_8, SIZEOF_8);

        const bytes = this._bytes;
        for (let i = 0; i < count; i++) {
            bytes[elements + i] = values[i] ? 1 : 0;
        }
        this.#endArray(index, count, elements, count);
    }

    /** Writes `string` as UTF-8, with lone surrogates replaced by U+FFFD */
    setString(index: number, string: string): void {
        // Its UTF-8 length is known once it's written, so a string that
        // doesn't fit throws before its offset and length are written
        const start = this._position + this._size;
        assertFits(this._bytes, start);
        const length = encodeInto(string, this._bytes, start);
        this.#setOffset(index);
        this.#setLength(this._position, length);
        this._position = start + length;
    }

    /**
     * Writes a struct field from its bytes: its scalars, little-endian, one
     * after another, without padding
     */
    setStruct(index: number, bytes: Uint8Array): void {
        assertFits(this._bytes, this._position + bytes.length);
        this.#setOffset(index);

        this._bytes.set(bytes, this._position);
        this._position += bytes.length;
    }

    /**
     * Writes an array of structs of `size` bytes each, from their bytes one
     * after another, padded so that they start at a multiple of `alignment`
     * from the start of the table
     *
     * @throws {RangeError} If `size` isn't a positive integer, `bytes` aren't
     * a whole number of structs, or `alignment` isn't 1, 2, 4 or 8.
     */
    setStructArray(
        index: number,
        bytes: Uint8Array,
        size: number,
        alignment: ElementSize
    ): void {
        const count = structCount(bytes.length, size);
        assertAlignment(alignment);
        const elements = this.#arrayElements(count, size, alignment);

        this._bytes.set(bytes, elements);
        this.#endArray(index, count, elements, bytes.length);
    }

    /**
     * Writes field `index` as absent: an offset of 0 and no value, which a
     * reader finds by comparing the field's offset, from
     * `TableReader.rootOffset()`, with 0, or one from `fieldOffset()` with
     * the nested table's position, before it reads the field. The sizer adds
     * nothing for it. Only a format whose readers make that check for the
     * field, such as code generated from a schema that declares it optional,
     * can leave it out.
     */
    setAbsent(index: number): void {
        this.#setLength(this._slots + index * this._size, 0);
    }

    /**
     * Writes the offset of a nested table, padded to start at a multiple of
     * `alignment`, whose fields then follow between `startTable()` and
     * `endTable()`
     *
     * @throws {RangeError} If `alignment` isn't 1, 2, 4 or 8.
     */
    setTable(index: number, alignment: ElementSize): void {
        assertAlignment(alignment);
        this.#pad(padding(this._position - this._table, alignment));
        this.#setOffset(index);
    }

    /**
     * Writes the offset and count of a vector of `count` tables, whose items
     * then follow, each between `startTable()` and `endTable()` and then
     * `setItemEnd()`.
     *
     * @returns The vector's position, which `setItemEnd()` takes.
     * @throws {RangeError} If `count` isn't a non-negative integer.
     */
    setVector(index: number, count: number): number {
        assertCount(count);
        const vector = this._position;
        const end = vector + vectorBytes(count, this._size);
        assertFits(this._bytes, end);
        this.#setOffset(index);

        this.#setLength(vector, count);
        this._position = end;

        return vector;
    }

    /** Writes the end of item `item` of the vector, which was just written */
    setItemEnd(vector: number, item: number): void {
        this.#setLength(
            vector + (item + 1) * this._size,
            this._position - vector
        );
    }

    /**
     * Writes a vector of strings: its count, the end of each string from the
     * vector's position, and then each string as UTF-8, one after another,
     * with lone surrogates replaced by U+FFFD.
     *
     * A string's UTF-8 length is known once it's written, so a vector that
     * doesn't fit throws before its offset and count are written, and has
     * then written the strings that fit, and their ends, after the position.
     *
     * The writer that `stringScratchWriter()` returns, of a sizer that
     * `TableSizer.withStringScratch()` made, copies the next vector that the
     * sizer encoded into the string scratch, while the scratch holds it, if
     * `strings` is the array that the sizer was given.
     */
    setStringVector(index: number, strings: readonly string[]): void {
        const size = this._size;
        const scratch = this._scratch;
        if (
            scratch != null &&
            this.#copyStringVector(scratch, index, strings)
        ) {
            return;
        }

        const count = strings.length;

        const bytes = this._bytes;
        const vector = this._position;
        let position = vector + vectorBytes(count, size);
        assertFits(bytes, position);

        for (let i = 0; i < count; i++) {
            position += encodeInto(strings[i], bytes, position);
            setSlot(bytes, vector + (i + 1) * size, size, position - vector);
        }

        this.#setOffset(index);
        this.#setLength(vector, count);
        this._position = position;
    }

    // The writer's caller writes the fields that the next four reserve
    // into target() at the position that each returns, as the code that
    // tafla-gen generates writes them: strings that it encoded already,
    // and fields whose sizes the schema fixes, at positions that it works
    // out. They may change with the generator.

    /**
     * Reserves a run of strings of `byteLength` bytes, the fields that the
     * sizer's `addStringRun()` added, and returns its position in
     * `target()`. The caller writes the run there, each string's count and
     * UTF-8, as it lies in the string scratch, and each string's offset
     * from the table's start in the field's slot, at any time before
     * `bytes()`. It takes the place of each string's `setString()`, which
     * would encode it.
     *
     * @throws {RangeError} If the run doesn't fit, without moving.
     */
    reserveStringRun(byteLength: number): number {
        const start = this._position;
        assertFits(this._bytes, start + byteLength);
        this._position = start + byteLength;

        return start;
    }

    /**
     * Reserves a nested table of `byteLength` bytes, which the sizer's
     * `addTableBytes()` added, after its parent's `setTable()`, and returns
     * its position in `target()`. The caller writes it whole there: its
     * offsets, and its fields at them. It takes the place of the table's
     * `startTable()`, setters and `endTable()`.
     *
     * @throws {RangeError} If the table doesn't fit, without moving.
     */
    reserveTableBytes(byteLength: number): number {
        const start = this._position;
        assertFits(this._bytes, start + byteLength);
        this._position = start + byteLength;

        return start;
    }

    /**
     * Writes the offset and count of field `index`, a vector of `count`
     * tables of `byteLength` bytes each, which the sizer's `addVector()` and
     * `addTableBytes()` added, and the end of each, and returns the position
     * of the first in `target()`. The caller writes each whole, one after
     * another from there. It takes the place of each item's `startTable()`,
     * setters, `endTable()` and `setItemEnd()`.
     *
     * @throws {RangeError} If `count` isn't a non-negative integer, or the
     * vector doesn't fit, without writing any of it.
     */
    reserveTableVector(
        index: number,
        count: number,
        byteLength: number
    ): number {
        assertCount(count);
        const size = this._size;
        const vector = this._position;
        const items = vector + vectorBytes(count, size);
        assertFits(this._bytes, items + count * byteLength);
        this.#setOffset(index);

        this.#setLength(vector, count);
        let end = vectorBytes(count, size);
        for (let item = 1; item <= count; item++) {
            end += byteLength;
            this.#setLength(vector + item * size, end);
        }
        this._position = items + count * byteLength;

        return items;
    }

    /**
     * Writes the offset and count of field `index`, an array of `count`
     * structs of `size` bytes each, padded so that they start at a multiple
     * of `alignment` from the start of the table, and returns their position
     * in `target()`. The caller writes each struct's scalars there,
     * little-endian, one struct after another, rather than collecting their
     * bytes for `setStructArray()`.
     *
     * @throws {RangeError} If `count` isn't a non-negative integer, `size` a
     * positive one, `alignment` 1, 2, 4 or 8, or the array doesn't fit,
     * without writing any of it.
     * @throws {BuildError} If `size` is 0, which no bytes of structs are a
     * whole number of.
     */
    reserveStructArray(
        index: number,
        count: number,
        size: number,
        alignment: ElementSize
    ): number {
        assertCount(count);
        assertStructArraySize(size);
        assertAlignment(alignment);
        const elements = this.#arrayElements(count, size, alignment);

        this.#endArray(index, count, elements, count * size);

        return elements;
    }

    /**
     * The bytes that the writer writes the table into, from its start, which
     * the positions that the reserving methods return are in: new bytes, or
     * the start of those that `TableSizer.writer(bytes)` took
     */
    target(): Uint8Array {
        return this._bytes;
    }

    /**
     * Writes a table that was written already, from its bytes as they are,
     * in place of the fields that `startTable()` and `endTable()` would
     * enclose: after its parent's `setTable()`, or as a vector item before
     * its `setItemEnd()`. `TableBuilder` copies the tables that it can't
     * write in place with it: tables nested as bytes, builders that were
     * written already, and builders whose layout has a header or another
     * offset type. Generated code writes every nested table in place, so
     * it's internal to the package.
     *
     * It and the package's other writes into a writer's fields are static
     * methods of the class, which can reach its private fields, rather than
     * private members that a static block assigned to module variables, so
     * that a bundler can leave the class out of a consumer that only reads:
     * the static block was a side effect, which kept the class and every
     * write that it calls. They're left out of the package's declarations.
     *
     * @throws {RangeError} If the bytes don't fit, without writing any of
     * them.
     * @internal
     */
    static copyTable(writer: TableWriter, table: Uint8Array): void {
        writer.#copyTable(table);
    }

    /**
     * Gives a writer the vectors of strings that its sizer encoded into the
     * string scratch, which its `setStringVector()` then copies, in order,
     * while the scratch holds them. Internal to the package, as
     * {@link TableWriter.copyTable} is.
     *
     * @internal
     */
    static useScratchStrings(
        writer: TableWriter,
        scratch: ScratchVectors
    ): void {
        writer.#useScratchStrings(scratch);
    }

    /**
     * Reserves field `index`, a scalar of `size` bytes, as a setter does
     * before it stores its value: it throws a `RangeError` if the scalar
     * doesn't fit, and otherwise writes its offset, moves past it, and
     * returns its position in `target()`, where `TableBuilder` then stores it
     * with the setter's store. Each is a function that inlines little, so
     * that TurboFan inlines the builder's scalars whole. Internal to the
     * package, as {@link TableWriter.copyTable} is.
     *
     * @internal
     */
    static reserveScalar(
        writer: TableWriter,
        index: number,
        size: ElementSize
    ): number {
        /* oxlint-disable eslint/no-underscore-dangle -- another writer's own field, which the rule allows only after `this` */
        const bytes = writer._bytes;
        const position = writer._position;
        assertFits(bytes, position + size);

        const offsetSize = writer._size;
        setSlot(
            bytes,
            writer._slots + index * offsetSize,
            offsetSize,
            position - writer._table
        );
        writer._position = position + size;
        /* oxlint-enable eslint/no-underscore-dangle */

        return position;
    }

    /** {@link TableWriter.copyTable}'s write */
    #copyTable(table: Uint8Array): void {
        assertFits(this._bytes, this._position + table.length);

        this._bytes.set(table, this._position);
        this._position += table.length;
    }

    /** Takes the vectors that the sizer encoded, for `useScratchStrings()` */
    #useScratchStrings(scratch: ScratchVectors): void {
        this._scratch = scratch;
        this._strings = scratch.start();
    }

    /**
     * Where an array's elements go, after the padding that aligns them and
     * its count, once its count and its elements fit. It writes nothing, so
     * that elements that throw leave the writer where it was.
     */
    #arrayElements(
        count: number,
        elementSize: number,
        alignment: ElementSize
    ): number {
        const start = this._position + this._size;
        const elements = start + padding(start - this._table, alignment);
        assertFits(this._bytes, elements + count * elementSize);

        return elements;
    }

    /**
     * Writes the offset and count of an array whose elements were written
     * at `elements`, and moves past them
     */
    #endArray(
        index: number,
        count: number,
        elements: number,
        byteLength: number
    ): void {
        this.#pad(elements - this._size - this._position);
        this.#setOffset(index);
        this.#setLength(this._position, count);
        this._position = elements + byteLength;
    }

    /**
     * Writes `length` bytes of zero padding at the position, and moves past
     * them. The bytes needn't be new, so their padding is written rather
     * than left as it was.
     *
     * Most arrays and nested tables need none, and calling `fill()` for no
     * bytes took a fifth of the time that writing a vector of 100 tables of
     * scalars took, in Node 27 and d8.
     */
    #pad(length: number): void {
        if (length === 0) {
            return;
        }

        const position = this._position;
        this._bytes.fill(0, position, position + length);
        this._position = position + length;
    }

    #setOffset(index: number): void {
        this.#setLength(
            this._slots + index * this._size,
            this._position - this._table
        );
    }

    /**
     * Writes field `index`, the vector of strings that the sizer encoded
     * next into the string scratch, by copying it, if the scratch still
     * holds the vectors that the sizer encoded, and `strings` is the array
     * that the sizer encoded. Once either isn't so, the writer encodes every
     * vector, since the vectors after it may no longer be those that the
     * sizer encoded next, as when a getter returned a vector that may be
     * left out for one pass and not the other.
     *
     * @returns Whether it copied the vector.
     * @throws {RangeError} If it doesn't fit, before it's written.
     */
    #copyStringVector(
        scratch: ScratchVectors,
        index: number,
        strings: readonly string[]
    ): boolean {
        const copied = this._copied;
        if (
            !holdsScratchStrings(scratch.take()) ||
            !scratch.isArray(copied, strings)
        ) {
            this._scratch = undefined;
            return false;
        }

        const start = this._strings;
        const end = scratchStringVectorEnd(start, this._size);
        const position = this._position;
        assertFits(this._bytes, position + end - start);
        this.#setOffset(index);

        copyScratchStrings(start, end, this._bytes, position);
        this._strings = end;
        this._copied = copied + 1;
        this._position = position + end - start;
        return true;
    }

    /** Writes an offset, length or count at `position`, as `setSlot()` does */
    #setLength(position: number, value: number): void {
        setSlot(this._bytes, position, this._size, value);
    }
}

/**
 * Writes a table's header at the start of `bytes`: their length when the
 * layout is sized, and then the layout's version when it has one
 */
function writeHeader(bytes: Uint8Array, layout: TableLayout): void {
    const size = layout.offsetSize();
    const version = layout.version();

    let slot = 0;
    if (layout.isSized()) {
        setSlot(bytes, slot, size, bytes.length);
        slot += size;
    }

    if (version !== undefined) {
        setSlot(bytes, slot, size, version);
    }
}

/**
 * `TableWriter.tableBytes()`, which checks the header and the length as a
 * sizer and its `writer()` check them.
 *
 * A layout without header slots, as the code that tafla-gen generates for
 * most messages has, never calls `writeHeader()`, so V8 leaves it out of
 * the bytecode that it inlines into the generated serializers.
 */
function newTableBytes(
    fields: number,
    layout: TableLayout,
    length: number,
    bytes: Uint8Array | undefined
): Uint8Array {
    headerLength(fields, layout);
    assertAddressable(length, layout);

    const table =
        bytes === undefined
            ? new Uint8Array(length)
            : tableBytes(bytes, length);
    if (layout.headerSize() !== 0) {
        writeHeader(table, layout);
    }

    return table;
}

/**
 * Checks that a table of `length` bytes is no longer than offsets of the
 * layout's type address
 *
 * @throws {BuildError} If it's longer: past 255 bytes, 64 KiB or 4 GiB.
 */
function assertAddressable(length: number, layout: TableLayout): void {
    if (!(length <= layout.maxLength())) {
        throw tableLengthError(length, layout);
    }
}

/**
 * The error of a table too long for its offsets, which is checked once
 * every field is counted, so that it names no field
 */
function tableLengthError(length: number, layout: TableLayout): BuildError {
    return tooLongError(length, layout.offsetType());
}

/** The error of a table of `length` bytes, too long for its offset type */
function tooLongError(length: number, offsetType: OffsetType): BuildError {
    return new BuildError({ kind: 'too-long', length, offsetType });
}

/**
 * A writer of a table of `fields` fields into `bytes`, for `TableSizer` and
 * `TableBuilder`. Their constructors checked the fields against the layout,
 * and they checked the table's length as they counted it, so the writer's
 * constructor doesn't check them again. That saves about 15 ns a table: in
 * Node 27, `writer()` took 34 ns rather than 49 ns, and a generated record's
 * write 0.140 µs rather than 0.156 µs.
 */
export function newTableWriter(
    bytes: Uint8Array,
    fields: number,
    layout: TableLayout
): TableWriter {
    return new (TableWriter as CheckedTableWriter)(
        bytes,
        fields,
        layout,
        CHECKED
    );
}

/**
 * The view of the start of `bytes` that a table of `length` bytes is written
 * into
 *
 * @throws {RangeError} If the table is longer than `bytes`.
 */
function tableBytes(bytes: Uint8Array, length: number): Uint8Array {
    if (length > bytes.length) {
        throw new RangeError(
            `The table is ${length} bytes, longer than the ${bytes.length} bytes given`
        );
    }

    return bytes.subarray(0, length);
}

/**
 * Checks what `TableWriter`'s constructor takes from a caller outside the
 * package: the header, as `headerLength()` does, and the bytes' length
 * against the offset type
 */
function assertWritable(
    bytes: Uint8Array,
    fields: number,
    layout: TableLayout
): void {
    headerLength(fields, layout);

    if (!(bytes.length <= layout.maxLength())) {
        throw new RangeError(
            `A table of ${bytes.length} bytes is too long for ${layout.offsetType()} offsets`
        );
    }
}

/**
 * Checks that the table's bytes reach `end`, before a field writes up to it.
 * An array's elements are written through a view of the bytes' buffer, which
 * would write past bytes that are only part of it.
 *
 * @throws {RangeError} If they don't.
 */
function assertFits(bytes: Uint8Array, end: number): void {
    if (!(end <= bytes.length)) {
        throw tooLong(bytes, end);
    }
}

function tooLong(bytes: Uint8Array, end: number): RangeError {
    return new RangeError(
        `The fields need ${end} bytes, more than the table's ${bytes.length}`
    );
}

/**
 * The number of structs of `size` bytes in `byteLength` bytes
 *
 * @throws {RangeError} If `size` isn't a positive integer, or the bytes
 * aren't a whole number of structs.
 */
export function structCount(byteLength: number, size: number): number {
    if (!(Number.isInteger(size) && size > 0 && byteLength % size === 0)) {
        throw structsError(byteLength, size);
    }

    return byteLength / size;
}

/**
 * The error that `structCount()` throws: a `RangeError` for a size that no
 * struct has, and a `BuildError` for bytes that aren't a whole number of
 * structs, which a size of 0 never divides
 */
function structsError(byteLength: number, size: number): RangeError {
    if (size !== 0) {
        assertStructSize(size);
    }

    return new BuildError({
        kind: 'not-whole-structs',
        length: byteLength,
        size
    });
}

/**
 * Checks the size of each struct of an array, which no bytes are a whole
 * number of when it's 0. Any count of such structs is 0 bytes, which is the
 * error's length.
 *
 * @throws {BuildError} If it's 0.
 * @throws {RangeError} If it isn't a non-negative integer.
 */
function assertStructArraySize(size: number): void {
    if (!(Number.isInteger(size) && size > 0)) {
        throw structsError(0, size);
    }
}

function notAsSized(written: number, length: number): BuildError {
    return new BuildError({ kind: 'not-as-sized', written, length });
}
