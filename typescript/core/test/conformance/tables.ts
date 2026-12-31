import {
    addBoolArray,
    addFloat16Array,
    addFloat32Array,
    addFloat64Array,
    addInt8Array,
    addInt16Array,
    addInt32Array,
    addInt64Array,
    addString,
    addStringVector,
    addStruct,
    addStructArray,
    addTable,
    addUint8Array,
    addUint16Array,
    addUint32Array,
    addUint64Array,
    addVector,
    getBoolArray,
    getFloat16Array,
    getFloat32Array,
    getFloat64Array,
    getInt8Array,
    getInt16Array,
    getInt32Array,
    getInt64Array,
    getString,
    getStrings,
    getStringVectorItem,
    getStruct,
    getStructArray,
    getUint8Array,
    getUint16Array,
    getUint32Array,
    getUint64Array,
    getVectorItemBytes,
    getVectorOffsets,
    readFloat16,
    readFloat32,
    readFloat64,
    readInt8,
    readInt16,
    readInt32,
    readInt64,
    readUint8,
    readUint16,
    readUint32,
    readUint64,
    setAbsent,
    setBoolArray,
    setFloat16Array,
    setFloat32Array,
    setFloat64Array,
    setInt8Array,
    setInt16Array,
    setInt32Array,
    setInt64Array,
    setItemEnd,
    setString,
    setStringVector,
    setStruct,
    setStructArray,
    setTable,
    setUint8Array,
    setUint16Array,
    setUint32Array,
    setUint64Array,
    setVector,
    StringVector,
    StructWriter,
    TableBuilder,
    TableLayout,
    TableReader,
    TableSizer,
    TableWriter,
    type TableItem
} from 'tafla';
import {
    addStringRun,
    addTableBytes,
    copyScratchStrings,
    encodeScratchString,
    endTableWithOffsetType,
    finishTable,
    forwardWriter,
    reserveStringRun,
    reserveStructArray,
    reserveTableBytes,
    reserveTableVector,
    setItemEndAligned,
    setVectorAligned,
    stringScratchWriter,
    takeStringScratch,
    withStringScratch
} from 'tafla/generated';
import {
    elementTypeOf,
    fromJsonNumber,
    isArrayField,
    toJsonNumber,
    type AbsentField,
    type Alignment,
    type ArrayField,
    type ArrayType,
    type FieldDescription,
    type JsonNumber,
    type LayoutDescription,
    type NestedTable,
    type OffsetType,
    type ScalarType,
    type StructArrayField,
    type TableDescription,
    type TableField
} from './description.ts';
import { headerSizeOf, OFFSET_SIZES } from './format.ts';

/** The byte size of each scalar type, which its arrays are aligned to */
export const ELEMENT_SIZES: Readonly<Record<ScalarType, Alignment>> = {
    int8: 1,
    uint8: 1,
    int16: 2,
    uint16: 2,
    int32: 4,
    uint32: 4,
    int64: 8,
    uint64: 8,
    float16: 2,
    float32: 4,
    float64: 8
};

/** A field of one of the scalar types: an integer or a float */
type ScalarField = Extract<FieldDescription, { type: ScalarType }>;

/** Whether a field is an integer or a float, rather than a bool */
function isScalarField(field: FieldDescription): field is ScalarField {
    return Object.hasOwn(ELEMENT_SIZES, field.type);
}

/**
 * The layout that a description sets out, with `version` when it's
 * versioned. A reader reads tables of any version, so it needs none.
 * Writers take {@link writtenLayoutOf}, which requires the version.
 */
export function layoutOf(
    { sized, versioned, offsetType }: LayoutDescription,
    version = 0
): TableLayout {
    return TableLayout.create({
        sized,
        version: versioned ? version : undefined,
        offsetType
    });
}

/**
 * The layout that a table's writers take, with the version that its
 * description gives
 *
 * @throws {TypeError} If the layout is versioned and the description has
 * no version, which would otherwise be written as 0.
 */
export function writtenLayoutOf({
    layout,
    version
}: Pick<TableDescription, 'layout' | 'version'>): TableLayout {
    if (layout.versioned && version == null) {
        throw new TypeError('A versioned table needs a version');
    }

    return layoutOf(layout, version);
}

/** Builds a table as its description sets it out */
export function buildTable(table: TableDescription): TableBuilder {
    const builder = createBuilder(table);
    for (const field of table.fields) {
        setField(builder, field);
    }

    return builder;
}

/**
 * Builds a table as {@link buildTable} does, but records each table nested
 * from a builder that it writes in place with `setTableInPlace()`, and
 * each vector of them whose items hold as many fields with
 * `setVectorInPlace()`, rather than from their builders
 */
export function buildTableInPlace(table: TableDescription): TableBuilder {
    const builder = createBuilder(table);
    for (const field of table.fields) {
        setFieldInPlace(builder, field, table.layout.offsetType);
    }

    return builder;
}

/**
 * Sets a field as {@link setField} does, on a builder of `offsetType`
 * offsets or a table that it records in place, and records the tables nested
 * in it in place as {@link buildTableInPlace} does
 */
function setFieldInPlace(
    target: TableItem,
    field: FieldDescription,
    offsetType: OffsetType
): void {
    if (
        field.type === 'table' &&
        field.alignment == null &&
        recordsInPlace(field, offsetType)
    ) {
        const { fields } = field.table;
        target.setTableInPlace(fields.length, table => {
            for (const nested of fields) {
                setFieldInPlace(table, nested, offsetType);
            }
        });
    } else if (
        field.type === 'vector' &&
        field.alignment == null &&
        itemsInPlace(field.items, offsetType)
    ) {
        const { items } = field;
        const fields = items.length === 0 ? 0 : items[0].table.fields.length;
        target.setVectorInPlace(items.length, fields, (item, index) => {
            for (const nested of items[index].table.fields) {
                setFieldInPlace(item, nested, offsetType);
            }
        });
    } else {
        setField(target, field);
    }
}

/**
 * Whether a nested table is written in place in a table of `offsetType`
 * offsets: from its builder, without a header and with those offsets
 */
function recordsInPlace(
    { from, table: { layout } }: NestedTable,
    offsetType: OffsetType
): boolean {
    return (
        from === 'builder' &&
        !layout.sized &&
        !layout.versioned &&
        layout.offsetType === offsetType
    );
}

/** Whether every item is written in place, and they hold as many fields */
function itemsInPlace(items: NestedTable[], offsetType: OffsetType): boolean {
    return items.every(
        item =>
            recordsInPlace(item, offsetType) &&
            item.table.fields.length === items[0].table.fields.length
    );
}

/** Creates the builder of a table, with none of its fields set */
export function createBuilder(table: TableDescription): TableBuilder {
    return new TableBuilder(table.fields.length, writtenLayoutOf(table));
}

/**
 * Sets a field as its description sets it out, on a builder or a table that
 * one records in place
 */
export function setField(builder: TableItem, field: FieldDescription): void {
    if (isScalarField(field)) {
        BUILDER_SCALARS[field.type](builder, field.value);
        return;
    }

    if (isArrayField(field)) {
        BUILDER_ARRAYS[field.type](builder, field.value);
        return;
    }

    switch (field.type) {
        case 'absent':
            builder.setAbsent();
            break;

        case 'bool':
            builder.setUint8(field.value ? 1 : 0);
            break;

        case 'bool[]':
            builder.setBoolArray(field.value);
            break;

        case 'string':
            builder.setString(field.value);
            break;

        case 'string[]':
            builder.setStringVector(field.value);
            break;

        case 'struct':
            builder.setStruct(
                packStructs(
                    field.fields.map(({ type }) => type),
                    [field.fields.map(({ value }) => value)]
                )
            );
            break;

        case 'struct[]':
            builder.setStructArray(
                packStructs(field.fields, field.items),
                structSize(field.fields),
                structAlignment(field.fields)
            );
            break;

        case 'table':
            builder.setTable(buildNested(field), field.alignment);
            break;

        case 'vector':
            builder.setVector(field.items.map(buildNested), field.alignment);
            break;
    }
}

/**
 * Sets a scalar after the previous field of a builder or a table that one
 * records in place, or after the previous scalar of a struct writer, whose
 * setters take the same values
 */
type SetScalar = (target: TableItem | StructWriter, value: JsonNumber) => void;

/** The setter of each scalar type, on a builder or a struct writer */
const BUILDER_SCALARS: Record<ScalarType, SetScalar> = {
    int8: (target, value) => target.setInt8(fromJsonNumber(value)),
    uint8: (target, value) => target.setUint8(fromJsonNumber(value)),
    int16: (target, value) => target.setInt16(fromJsonNumber(value)),
    uint16: (target, value) => target.setUint16(fromJsonNumber(value)),
    int32: (target, value) => target.setInt32(fromJsonNumber(value)),
    uint32: (target, value) => target.setUint32(fromJsonNumber(value)),
    int64: (target, value) => target.setInt64(BigInt(value)),
    uint64: (target, value) => target.setUint64(BigInt(value)),
    float16: (target, value) => target.setFloat16(fromJsonNumber(value)),
    float32: (target, value) => target.setFloat32(fromJsonNumber(value)),
    float64: (target, value) => target.setFloat64(fromJsonNumber(value))
};

/** The builder's setter of each array type */
const BUILDER_ARRAYS: Record<
    ArrayType,
    (builder: TableItem, values: JsonNumber[]) => void
> = {
    'int8[]': (builder, values) =>
        builder.setInt8Array(values.map(fromJsonNumber)),
    'uint8[]': (builder, values) =>
        builder.setUint8Array(values.map(fromJsonNumber)),
    'int16[]': (builder, values) =>
        builder.setInt16Array(values.map(fromJsonNumber)),
    'uint16[]': (builder, values) =>
        builder.setUint16Array(values.map(fromJsonNumber)),
    'int32[]': (builder, values) =>
        builder.setInt32Array(values.map(fromJsonNumber)),
    'uint32[]': (builder, values) =>
        builder.setUint32Array(values.map(fromJsonNumber)),
    'int64[]': (builder, values) => builder.setInt64Array(values.map(toBigInt)),
    'uint64[]': (builder, values) =>
        builder.setUint64Array(values.map(toBigInt)),
    'float16[]': (builder, values) =>
        builder.setFloat16Array(values.map(fromJsonNumber)),
    'float32[]': (builder, values) =>
        builder.setFloat32Array(values.map(fromJsonNumber)),
    'float64[]': (builder, values) =>
        builder.setFloat64Array(values.map(fromJsonNumber))
};

/**
 * Sizes and writes a table with `TableSizer` and `TableWriter`, as its
 * description sets it out, into new bytes or the start of `bytes`. They
 * write the nested tables directly, so those must have no header. Each
 * can have its own offset type.
 */
export function writeTable(
    table: TableDescription,
    bytes?: Uint8Array
): Uint8Array {
    const sizer = createSizer(table);
    for (const field of table.fields) {
        addField(sizer, field, table.layout.offsetType);
    }

    return writeFields(sizer.writer(bytes), table);
}

/**
 * Writes a table forward into `bytes`, which have room for it, with the
 * `TableWriter` of `forwardWriter()`, as the `serializeXInto()` that
 * tafla-gen generates writes a message, without a sizer, and returns the
 * view of them that `finish()` returns. Its nested tables must have no header.
 */
export function writeTableForward(
    table: TableDescription,
    bytes: Uint8Array
): Uint8Array {
    const layout = writtenLayoutOf(table);
    const writer = forwardWriter(bytes, table.fields.length, layout);
    for (const [index, field] of table.fields.entries()) {
        writeField(writer, index, field, table.layout.offsetType);
    }

    return finishTable(writer, layout);
}

/**
 * Sizes and writes a table as {@link writeTable} does, with a sizer that
 * encodes its vectors of strings, and those of the tables nested in it, into
 * the string scratch, from `position`, as the code that tafla-gen generates
 * has it do, and a writer that copies them from there, or, into `bytes`, a
 * writer that encodes them
 */
export function writeTableWithStringScratch(
    table: TableDescription,
    position = 0,
    bytes?: Uint8Array
): Uint8Array {
    const sizer = withStringScratch(
        table.fields.length,
        writtenLayoutOf(table),
        takeStringScratch(0, 0),
        position
    );
    for (const field of table.fields) {
        addField(sizer, field, table.layout.offsetType);
    }

    const writer =
        bytes == null ? stringScratchWriter(sizer) : sizer.writer(bytes);

    return writeFields(writer, table);
}

/** An aligned vector's count decides whether an item needs trailing padding. */
type IndexOf = (index: number, alignedCount?: number) => number;

/**
 * Writes into the caller's `bytes`. To exercise out-of-range positions,
 * `indexOf` may substitute another index for any field or vector item.
 */
export function writeTableInto(
    table: TableDescription,
    bytes: Uint8Array,
    indexOf?: IndexOf
): Uint8Array {
    return writeFields(createWriter(table, bytes), table, indexOf);
}

/**
 * Writes a table with a `TableSizer` and a `TableWriter`, as
 * {@link writeTable} does, but with the fields that the code that tafla-gen
 * generates writes into the room that the writer reserves for them, as their
 * bytes: its nested tables, the items of its vectors of tables of one length,
 * and its arrays of structs. Its nested tables must be in place, as
 * {@link nestedInPlace} makes them.
 */
export function writeTableReserving(table: TableDescription): Uint8Array {
    const sizer = createSizer(table);
    for (const field of table.fields) {
        addReserved(sizer, field, table.layout.offsetType);
    }

    const writer = sizer.writer();
    for (const [index, field] of table.fields.entries()) {
        writeReserved(writer, index, field, table.layout.offsetType);
    }

    return writer.bytes();
}

/** Adds a field as {@link writeTableReserving} writes it */
function addReserved(
    sizer: TableSizer,
    field: FieldDescription,
    offsetType: OffsetType
): void {
    switch (field.type) {
        case 'table':
            addTable(sizer, alignmentOf(field));
            addTableBytes(sizer, 1, writeTable(field.table).length);
            break;

        case 'vector': {
            const length =
                field.alignment == null ? itemLength(field.items) : undefined;
            if (length == null) {
                addField(sizer, field, offsetType);
                break;
            }

            addVector(sizer, field.items.length);
            addTableBytes(sizer, field.items.length, length);
            break;
        }

        default:
            addField(sizer, field, offsetType);
    }
}

/** Writes field `index` into the room that the writer reserves for it */
function writeReserved(
    writer: TableWriter,
    index: number,
    field: FieldDescription,
    offsetType: OffsetType
): void {
    switch (field.type) {
        case 'struct[]': {
            const structs = packStructs(field.fields, field.items);
            const position = reserveStructArray(
                writer,
                index,
                field.items.length,
                structSize(field.fields),
                structAlignment(field.fields)
            );
            writer.target().set(structs, position);
            break;
        }

        case 'table': {
            const nested = writeTable(field.table);
            setTable(writer, index, alignmentOf(field));
            writer
                .target()
                .set(nested, reserveTableBytes(writer, nested.length));
            break;
        }

        case 'vector': {
            const length =
                field.alignment == null ? itemLength(field.items) : undefined;
            if (length == null) {
                writeField(writer, index, field, offsetType);
                break;
            }

            let position = reserveTableVector(
                writer,
                index,
                field.items.length,
                length
            );
            for (const { table } of field.items) {
                writer.target().set(writeTable(table), position);
                position += length;
            }
            break;
        }

        default:
            writeField(writer, index, field, offsetType);
    }
}

/** A run of string fields in the string scratch, from `start` to `end` */
interface ScratchRun {
    start: number;
    end: number;
    /** Where the run goes in the table, once the sizer has added it */
    position: number;
}

/**
 * Writes a table with a `TableSizer` and a `TableWriter`, as
 * {@link writeTable} does, but with its own strings encoded once, into the
 * string scratch, as the code that tafla-gen generates writes a message:
 * the strings of fields that follow one another as a run, which the sizer
 * adds by its length, and which is copied to its position in the table,
 * with each string's offset, before the writer writes the other fields. Strings that may need more room than
 * the scratch keeps are counted and encoded, as `writeTable()` writes them.
 */
export function writeTableFromScratch(table: TableDescription): Uint8Array {
    const size = OFFSET_SIZES[table.layout.offsetType];
    const strings = table.fields.filter(field => field.type === 'string');
    const units = strings.reduce((sum, { value }) => sum + value.length, 0);
    if (takeStringScratch(units, strings.length * size) === 0) {
        return writeTable(table);
    }

    // The end of each string in the scratch, by its field's index, and the
    // runs, by the index of the first field of each
    const ends = new Map<number, number>();
    const runs = new Map<number, ScratchRun>();
    let run: ScratchRun | undefined;
    let end = 0;
    for (const [index, field] of table.fields.entries()) {
        if (field.type !== 'string') {
            run = undefined;
            continue;
        }

        if (run == null) {
            run = { start: end, end, position: 0 };
            runs.set(index, run);
        }
        end = encodeScratchString(end, field.value, size);
        ends.set(index, end);
        run.end = end;
    }

    const sizer = createSizer(table);
    for (const [index, field] of table.fields.entries()) {
        const first = runs.get(index);
        if (first != null) {
            first.position = addStringRun(sizer, first.end - first.start);
        } else if (field.type !== 'string') {
            addField(sizer, field, table.layout.offsetType);
        }
    }

    const writer = sizer.writer();
    const target = writer.target();
    const header = headerSizeOf(table.layout);
    for (const [first, { start, end: runEnd, position }] of runs) {
        copyScratchStrings(start, runEnd, target, position);

        // Each string's offset, as the generated code writes it: its
        // run's position, and its own from the start of the run
        let stringStart = start;
        for (let index = first; ends.has(index); index++) {
            writeUnsigned(
                target,
                header + index * size,
                size,
                position + stringStart - start
            );
            stringStart = ends.get(index)!;
        }
    }

    for (const [index, field] of table.fields.entries()) {
        const first = runs.get(index);
        if (first != null) {
            reserveStringRun(writer, first.end - first.start);
        } else if (field.type !== 'string') {
            writeField(writer, index, field, table.layout.offsetType);
        }
    }

    return writer.bytes();
}

/** Writes an offset of `size` bytes at `position`, little-endian */
function writeUnsigned(
    target: Uint8Array,
    position: number,
    size: number,
    value: number
): void {
    for (let i = 0; i < size; i++) {
        target[position + i] = value >>> (8 * i);
    }
}

/** The byte length of each of a vector's items, when they're of one length */
function itemLength(items: NestedTable[]): number | undefined {
    const lengths = new Set(items.map(({ table }) => writeTable(table).length));

    return lengths.size > 1 ? undefined : ([...lengths][0] ?? 0);
}

/**
 * Returns the description with every table nested in it made one that a
 * `TableWriter` writes in place as a table of its parent's: from its
 * builder, without a header, and with the root's offset type
 */
export function nestedInPlace(table: TableDescription): TableDescription {
    return headerlessChildren(table, 'builder', table.layout.offsetType);
}

/**
 * Returns the description with every table nested in it built on its own
 * and nested from its bytes, without a header and with its own offset type
 */
export function nestedAsBytes(table: TableDescription): TableDescription {
    return headerlessChildren(table, 'bytes');
}

/**
 * Returns the description with every table nested in it made one that a
 * `TableWriter` writes between `startTable()` and its end: from its
 * builder, without a header, and with its own offset type, which may differ
 * from its parent's
 */
export function nestedHeaderless(table: TableDescription): TableDescription {
    return headerlessChildren(table, 'builder');
}

function headerlessChildren(
    table: TableDescription,
    from: NestedTable['from'],
    offsetType?: OffsetType
): TableDescription {
    const child = (nested: TableDescription): TableDescription => {
        const layout = {
            sized: false,
            versioned: false,
            offsetType: offsetType ?? nested.layout.offsetType
        };
        const fields = nested.fields.map(field);

        return nested.missing == null
            ? { layout, fields }
            : { layout, fields, missing: nested.missing };
    };
    const field = (description: FieldDescription): FieldDescription => {
        switch (description.type) {
            case 'table':
                return {
                    ...description,
                    from,
                    table: child(description.table)
                };

            case 'vector':
                return {
                    ...description,
                    items: description.items.map((item): NestedTable => ({
                        from,
                        table: child(item.table)
                    }))
                };

            default:
                return description;
        }
    };

    return { ...table, fields: table.fields.map(field) };
}

function createSizer(table: TableDescription): TableSizer {
    return new TableSizer(table.fields.length, writtenLayoutOf(table));
}

function createWriter(table: TableDescription, bytes: Uint8Array): TableWriter {
    return new TableWriter(bytes, table.fields.length, writtenLayoutOf(table));
}

/** Writes the table's fields, and returns its bytes */
function writeFields(
    writer: TableWriter,
    table: TableDescription,
    indexOf?: IndexOf
): Uint8Array {
    for (const [index, field] of table.fields.entries()) {
        writeField(writer, index, field, table.layout.offsetType, indexOf);
    }

    return writer.bytes();
}

/** Adds a field to the sizer as its description sets it out */
function addField(
    sizer: TableSizer,
    field: FieldDescription,
    offsetType: OffsetType
): void {
    if (isScalarField(field)) {
        SIZER_SCALARS[field.type](sizer);
        return;
    }

    if (isArrayField(field)) {
        SIZER_ARRAYS[field.type](sizer, field.value.length);
        return;
    }

    switch (field.type) {
        // An absent field takes no bytes but its offset
        case 'absent':
            break;

        case 'bool':
            sizer.addUint8();
            break;

        case 'bool[]':
            addBoolArray(sizer, field.value.length);
            break;

        case 'string':
            addString(sizer, field.value);
            break;

        case 'string[]':
            addStringVector(sizer, field.value);
            break;

        case 'struct':
            addStruct(sizer, structSize(field.fields.map(({ type }) => type)));
            break;

        case 'struct[]':
            addStructArray(
                sizer,
                field.items.length,
                structSize(field.fields),
                structAlignment(field.fields)
            );
            break;

        case 'table':
            addTable(sizer, alignmentOf(field));
            addNested(sizer, field.table, offsetType);
            break;

        case 'vector':
            addVector(sizer, field.items.length);
            for (const item of field.items) {
                if (field.alignment != null) {
                    addTable(sizer, field.alignment);
                }

                addNested(sizer, item.table, offsetType);
            }
            break;
    }
}

/** The sizer's adder of each scalar type */
const SIZER_SCALARS: Record<ScalarType, (sizer: TableSizer) => void> = {
    int8: sizer => sizer.addInt8(),
    uint8: sizer => sizer.addUint8(),
    int16: sizer => sizer.addInt16(),
    uint16: sizer => sizer.addUint16(),
    int32: sizer => sizer.addInt32(),
    uint32: sizer => sizer.addUint32(),
    int64: sizer => sizer.addInt64(),
    uint64: sizer => sizer.addUint64(),
    float16: sizer => sizer.addFloat16(),
    float32: sizer => sizer.addFloat32(),
    float64: sizer => sizer.addFloat64()
};

/** The sizer's adder of each array type, by its count of elements */
const SIZER_ARRAYS: Record<
    ArrayType,
    (sizer: TableSizer, count: number) => void
> = {
    'int8[]': addInt8Array,
    'uint8[]': addUint8Array,
    'int16[]': addInt16Array,
    'uint16[]': addUint16Array,
    'int32[]': addInt32Array,
    'uint32[]': addUint32Array,
    'int64[]': addInt64Array,
    'uint64[]': addUint64Array,
    'float16[]': addFloat16Array,
    'float32[]': addFloat32Array,
    'float64[]': addFloat64Array
};

function addNested(
    sizer: TableSizer,
    table: TableDescription,
    parentType: OffsetType
): void {
    writeChild(sizer, table, parentType, field =>
        addField(sizer, field, table.layout.offsetType)
    );
}

/** Writes field `index` as its description sets it out */
function writeField(
    writer: TableWriter,
    position: number,
    field: FieldDescription,
    offsetType: OffsetType,
    indexOf?: IndexOf
): void {
    const index = indexOf?.(position) ?? position;
    if (isScalarField(field)) {
        WRITER_SCALARS[field.type](writer, index, field.value);
        return;
    }

    if (isArrayField(field)) {
        writeArrayField(writer, index, field);
        return;
    }

    switch (field.type) {
        case 'absent':
            setAbsent(writer, index);
            break;

        case 'bool':
            writer.setUint8(index, field.value ? 1 : 0);
            break;

        case 'bool[]':
            setBoolArray(writer, index, field.value);
            break;

        case 'string':
            setString(writer, index, field.value);
            break;

        case 'string[]':
            setStringVector(writer, index, field.value);
            break;

        case 'struct':
            setStruct(
                writer,
                index,
                packStructs(
                    field.fields.map(({ type }) => type),
                    [field.fields.map(({ value }) => value)]
                )
            );
            break;

        case 'struct[]':
            setStructArray(
                writer,
                index,
                packStructs(field.fields, field.items),
                structSize(field.fields),
                structAlignment(field.fields)
            );
            break;

        case 'table':
            setTable(writer, index, alignmentOf(field));
            writeNested(writer, field.table, offsetType, indexOf);
            break;

        case 'vector': {
            const { items, alignment } = field;
            const vector =
                alignment == null
                    ? setVector(writer, index, items.length)
                    : setVectorAligned(writer, index, items.length, alignment);
            for (const [i, { table }] of items.entries()) {
                writeNested(writer, table, offsetType, indexOf);
                if (alignment == null) {
                    setItemEnd(writer, vector, indexOf?.(i) ?? i);
                } else {
                    setItemEndAligned(
                        writer,
                        vector,
                        indexOf?.(i, items.length) ?? i,
                        items.length,
                        alignment
                    );
                }
            }
            break;
        }
    }
}

/** The writer's setter of each scalar type, by its field's index */
const WRITER_SCALARS: Record<
    ScalarType,
    (writer: TableWriter, index: number, value: JsonNumber) => void
> = {
    int8: (writer, index, value) =>
        writer.setInt8(index, fromJsonNumber(value)),
    uint8: (writer, index, value) =>
        writer.setUint8(index, fromJsonNumber(value)),
    int16: (writer, index, value) =>
        writer.setInt16(index, fromJsonNumber(value)),
    uint16: (writer, index, value) =>
        writer.setUint16(index, fromJsonNumber(value)),
    int32: (writer, index, value) =>
        writer.setInt32(index, fromJsonNumber(value)),
    uint32: (writer, index, value) =>
        writer.setUint32(index, fromJsonNumber(value)),
    int64: (writer, index, value) => writer.setInt64(index, BigInt(value)),
    uint64: (writer, index, value) => writer.setUint64(index, BigInt(value)),
    float16: (writer, index, value) =>
        writer.setFloat16(index, fromJsonNumber(value)),
    float32: (writer, index, value) =>
        writer.setFloat32(index, fromJsonNumber(value)),
    float64: (writer, index, value) =>
        writer.setFloat64(index, fromJsonNumber(value))
};

const WRITER_ARRAYS = {
    'int8[]': setInt8Array,
    'uint8[]': setUint8Array,
    'int16[]': setInt16Array,
    'uint16[]': setUint16Array,
    'int32[]': setInt32Array,
    'uint32[]': setUint32Array,
    'int64[]': setInt64Array,
    'uint64[]': setUint64Array,
    'float16[]': setFloat16Array,
    'float32[]': setFloat32Array,
    'float64[]': setFloat64Array
};

/**
 * Writes the array from its JSON values. A test can supply an array-like
 * that exposes the same values through a changing length.
 */
export function writeArrayField(
    writer: TableWriter,
    index: number,
    { type, value }: ArrayField,
    asInput: <T>(values: T[]) => ArrayLike<T> = values => values
): void {
    if (type === 'int64[]' || type === 'uint64[]') {
        WRITER_ARRAYS[type](writer, index, asInput(value.map(toBigInt)));
    } else {
        WRITER_ARRAYS[type](writer, index, asInput(value.map(fromJsonNumber)));
    }
}

function writeNested(
    writer: TableWriter,
    table: TableDescription,
    parentType: OffsetType,
    indexOf?: IndexOf
): void {
    writeChild(writer, table, parentType, (field, index) =>
        writeField(writer, index, field, table.layout.offsetType, indexOf)
    );
}

/**
 * Starts a nested table on a sizer or a writer, visits its fields, and ends
 * it: as a table of its parent's when it has the offset type of the table
 * that holds it, `parentType`, and otherwise with its own offset type
 */
function writeChild(
    target: TableSizer | TableWriter,
    table: TableDescription,
    parentType: OffsetType,
    visit: (field: FieldDescription, index: number) => void
): void {
    const { offsetType } = table.layout;
    const changes = offsetType !== parentType;
    const parent = changes
        ? target.startTable(table.fields.length, offsetType)
        : target.startTable(table.fields.length);

    for (const [index, field] of table.fields.entries()) {
        visit(field, index);
    }

    if (changes) {
        endTableWithOffsetType(target, parent);
    } else {
        target.endTable(parent);
    }
}

/** The byte length of a struct of scalars of these types */
export function structSize(types: ScalarType[]): number {
    return types.reduce((size, type) => size + ELEMENT_SIZES[type], 0);
}

/** The alignment of an array of structs: their largest scalar's size */
export function structAlignment(types: ScalarType[]): Alignment {
    let largest: Alignment = 1;
    for (const type of types) {
        if (ELEMENT_SIZES[type] > largest) {
            largest = ELEMENT_SIZES[type];
        }
    }

    return largest;
}

/** The bytes of structs of scalars of these types, one after another */
function packStructs(types: ScalarType[], items: JsonNumber[][]): Uint8Array {
    const writer = new StructWriter(
        new Uint8Array(items.length * structSize(types))
    );
    for (const values of items) {
        for (const [index, type] of types.entries()) {
            BUILDER_SCALARS[type](writer, values[index]);
        }
    }

    return writer.bytes();
}

/**
 * Reads the scalars of a struct at `offset` in its bytes with the runtime's
 * read functions, as descriptions hold them
 */
function readStruct(
    bytes: Uint8Array,
    types: ScalarType[],
    offset: number
): JsonNumber[] {
    let position = offset;

    return types.map(type => {
        const value = readScalar(bytes, type, position);
        position += ELEMENT_SIZES[type];
        return value;
    });
}

function readScalar(
    bytes: Uint8Array,
    type: ScalarType,
    offset: number
): JsonNumber {
    switch (type) {
        case 'int8':
            return readInt8(bytes, offset);

        case 'uint8':
            return readUint8(bytes, offset);

        case 'int16':
            return readInt16(bytes, offset);

        case 'uint16':
            return readUint16(bytes, offset);

        case 'int32':
            return readInt32(bytes, offset);

        case 'uint32':
            return readUint32(bytes, offset);

        case 'int64':
            return String(readInt64(bytes, offset));

        case 'uint64':
            return String(readUint64(bytes, offset));

        case 'float16':
            return toJsonNumber(readFloat16(bytes, offset));

        case 'float32':
            return toJsonNumber(readFloat32(bytes, offset));

        case 'float64':
            return toJsonNumber(readFloat64(bytes, offset));
    }
}

function buildNested({ from, table }: NestedTable): TableBuilder | Uint8Array {
    const builder = buildTable(table);
    return from === 'builder' ? builder : builder.bytes();
}

function toBigInt(value: JsonNumber): bigint {
    return BigInt(value);
}

/**
 * The alignment that `setTable()` pads a nested table to: the one passed, or
 * by default for a builder the largest alignment of its arrays and nested
 * tables, or 1 if it has neither, and for bytes 4.
 */
export function alignmentOf({ from, alignment, table }: TableField): Alignment {
    if (alignment != null) {
        return alignment;
    }

    if (from === 'bytes') {
        return 4;
    }

    let largest: Alignment = 1;
    for (const field of table.fields) {
        const fieldAlignment = alignmentWithin(field);
        if (fieldAlignment > largest) {
            largest = fieldAlignment;
        }
    }

    return largest;
}

/** The alignment that a field needs from the start of its table */
function alignmentWithin(field: FieldDescription): Alignment {
    if (isArrayField(field)) {
        return ELEMENT_SIZES[elementTypeOf(field.type)];
    }

    if (field.type === 'struct[]') {
        return structAlignment(field.fields);
    }

    if (field.type === 'vector') {
        return field.alignment ?? 1;
    }

    // Scalars, arrays of bools, strings and structs aren't padded
    return field.type === 'table' ? alignmentOf(field) : 1;
}

/**
 * Thrown by {@link DescriptionReader} when bytes read as values that don't
 * match the shape of a description: a size slot that doesn't hold the
 * table's length, or a vector of another number of items. Unlike a
 * `DecodeError`, the bytes were read.
 */
export class DescriptionMismatch extends Error {
    constructor(message: string) {
        super(message);
        this.name = 'DescriptionMismatch';
    }
}

/**
 * Reads the bytes of a table as descriptions of its fields set them out, and
 * returns those descriptions with the values that were read in place of
 * theirs, so that they equal the descriptions when the bytes hold the values.
 *
 * A nested table, from `setTable()` or in a vector, is read in place when it
 * has no header and its parent's offset type. Any other is read as a table of
 * its own: a vector item from its bytes, and a field from its position to the
 * end of its parent.
 */
export class DescriptionReader {
    readonly #reader: TableReader;
    readonly #layout: LayoutDescription;

    constructor(bytes: Uint8Array, layout: LayoutDescription) {
        this.#reader = new TableReader(bytes, layoutOf(layout));
        this.#layout = layout;
    }

    /**
     * Reads the header and every field of the table, which must have the
     * reader's layout.
     *
     * @throws {DescriptionMismatch} If the size slot doesn't hold the table's
     * length.
     */
    readTable(
        table: TableDescription,
        endAlignment: Alignment = 1
    ): TableDescription {
        const reader = this.#reader;
        const { layout } = table;

        // An aligned vector includes the padding before the next item in
        // this item's end. The size slot holds the table's own bytes.
        if (
            layout.sized &&
            Math.ceil(reader.size() / endAlignment) * endAlignment !==
                reader.bytes().length
        ) {
            throw new DescriptionMismatch(
                `The size slot holds ${reader.size()}, but the table has ${reader.bytes().length} bytes`
            );
        }

        const version = layout.versioned ? reader.version() : undefined;
        const fields = table.fields.map((field, index) =>
            this.readRootField(index, field)
        );
        const read: TableDescription =
            version == null ? { layout, fields } : { layout, version, fields };

        if (table.missing != null) {
            read.missing = this.#countMissing(0, table);
        }

        return read;
    }

    /**
     * @throws {DescriptionMismatch} If the field is described as absent and
     * its offset isn't 0.
     */
    readRootField(index: number, field: FieldDescription): FieldDescription {
        const position = this.#reader.rootOffset(index);

        return field.type === 'absent'
            ? readAbsent(position, field)
            : this.#readField(position, field);
    }

    /**
     * Reads a field at `position`, as reading a field of a table reads it
     *
     * @throws {DescriptionMismatch} If the field is described as absent and
     * `position` isn't 0.
     */
    readField(position: number, field: FieldDescription): FieldDescription {
        return field.type === 'absent'
            ? readAbsent(position, field)
            : this.#readField(position, field);
    }

    /**
     * Counts the fields after the table's own that it doesn't hold, of the
     * `missing` fields that a reader of a later revision knows there: a
     * field whose offset would end after the table's first value starts, or
     * whose offset is 0, as padding before the first value reads. A table
     * that holds one of them counts fewer than `missing`.
     */
    #countMissing(position: number, table: TableDescription): number {
        const reader = this.#reader;
        const { fields, missing = 0 } = table;

        // The root's offsets follow its header, and a nested table's count
        // from its own start, where it has no header
        const headerSize = position === 0 ? headerSizeOf(this.#layout) : 0;
        const offsetSize = OFFSET_SIZES[this.#layout.offsetType];
        const firstValue =
            position === 0
                ? reader.rootOffset(0)
                : reader.fieldOffset(position, 0) - position;

        let count = 0;
        for (
            let index = fields.length;
            index < fields.length + missing;
            index++
        ) {
            const holdsOffset =
                headerSize + (index + 1) * offsetSize <= firstValue;
            const offset = holdsOffset
                ? position === 0
                    ? reader.rootOffset(index)
                    : reader.fieldOffset(position, index) - position
                : 0;

            if (offset === 0) {
                count++;
            }
        }

        return count;
    }

    #readField(
        position: number,
        field: Exclude<FieldDescription, AbsentField>
    ): FieldDescription {
        const reader = this.#reader;

        switch (field.type) {
            case 'int8':
                return { ...field, value: reader.getInt8(position) };

            case 'uint8':
                return { ...field, value: reader.getUint8(position) };

            case 'int16':
                return { ...field, value: reader.getInt16(position) };

            case 'uint16':
                return { ...field, value: reader.getUint16(position) };

            case 'int32':
                return { ...field, value: reader.getInt32(position) };

            case 'uint32':
                return { ...field, value: reader.getUint32(position) };

            case 'int64':
                return { ...field, value: String(reader.getInt64(position)) };

            case 'uint64':
                return { ...field, value: String(reader.getUint64(position)) };

            case 'float16':
                return {
                    ...field,
                    value: toJsonNumber(reader.getFloat16(position))
                };

            case 'float32':
                return {
                    ...field,
                    value: toJsonNumber(reader.getFloat32(position))
                };

            case 'float64':
                return {
                    ...field,
                    value: toJsonNumber(reader.getFloat64(position))
                };

            case 'bool':
                return { ...field, value: reader.getUint8(position) !== 0 };

            case 'bool[]':
                return { ...field, value: getBoolArray(reader, position) };

            case 'int8[]':
                return {
                    ...field,
                    value: Array.from(getInt8Array(reader, position))
                };

            case 'uint8[]':
                return {
                    ...field,
                    value: Array.from(getUint8Array(reader, position))
                };

            case 'int16[]':
                return {
                    ...field,
                    value: Array.from(getInt16Array(reader, position))
                };

            case 'uint16[]':
                return {
                    ...field,
                    value: Array.from(getUint16Array(reader, position))
                };

            case 'int32[]':
                return {
                    ...field,
                    value: Array.from(getInt32Array(reader, position))
                };

            case 'uint32[]':
                return {
                    ...field,
                    value: Array.from(getUint32Array(reader, position))
                };

            case 'int64[]':
                return {
                    ...field,
                    value: Array.from(getInt64Array(reader, position), String)
                };

            case 'uint64[]':
                return {
                    ...field,
                    value: Array.from(getUint64Array(reader, position), String)
                };

            case 'float16[]':
                return {
                    ...field,
                    value: Array.from(
                        getFloat16Array(reader, position),
                        toJsonNumber
                    )
                };

            case 'float32[]':
                return {
                    ...field,
                    value: Array.from(
                        getFloat32Array(reader, position),
                        toJsonNumber
                    )
                };

            case 'float64[]':
                return {
                    ...field,
                    value: Array.from(
                        getFloat64Array(reader, position),
                        toJsonNumber
                    )
                };

            case 'string':
                return { ...field, value: getString(reader, position) };

            case 'string[]':
                return { ...field, value: this.#readStringVector(position) };

            case 'struct': {
                const types = field.fields.map(({ type }) => type);
                const values = readStruct(
                    getStruct(reader, position, structSize(types)),
                    types,
                    0
                );

                return {
                    ...field,
                    fields: field.fields.map((scalar, index) => ({
                        ...scalar,
                        value: values[index]
                    }))
                };
            }

            case 'struct[]':
                return {
                    ...field,
                    items: this.#readStructArray(position, field)
                };

            case 'table':
                return {
                    ...field,
                    table: this.#readNested(position, field.table)
                };

            case 'vector':
                return {
                    ...field,
                    items: this.#readVector(
                        position,
                        field.items,
                        field.alignment
                    )
                };
        }
    }

    /**
     * @throws {DescriptionMismatch} If the vector holds another number of
     * items.
     */
    #readVector(
        position: number,
        items: NestedTable[],
        alignment: Alignment = 1
    ): NestedTable[] {
        const offsets = getVectorOffsets(this.#reader, position);
        if (offsets.length !== items.length) {
            throw new DescriptionMismatch(
                `The vector holds ${offsets.length} items rather than ${items.length}`
            );
        }

        // Finding each item from its ends alone finds the same item
        for (const [index, offset] of offsets.entries()) {
            const found = this.#reader.getVectorOffset(position, index);
            if (found !== offset) {
                throw new DescriptionMismatch(
                    `Item ${index} of the vector is at ${found} from its ends, but at ${offset} among every item`
                );
            }
        }

        const vector = getVectorItemBytes(this.#reader, position);

        return items.map((item, index) => ({
            ...item,
            table: this.#readsInPlace(item.table)
                ? this.#readInPlace(offsets[index], item.table)
                : new DescriptionReader(
                      vector[index],
                      item.table.layout
                  ).readTable(
                      item.table,
                      index + 1 < items.length ? alignment : 1
                  )
        }));
    }

    /**
     * Reads every string of a vector of strings, and each from its ends
     * alone.
     *
     * @throws {DescriptionMismatch} If a string read from its ends alone
     * isn't the one read among every string, or a view of the vector reads
     * another.
     */
    #readStringVector(position: number): string[] {
        const reader = this.#reader;
        const strings = getStrings(reader, position);
        const count = reader.getVectorLength(position);
        const view = new StringVector(reader, position);
        if (count !== strings.length || view.length() !== strings.length) {
            throw new DescriptionMismatch(
                `The vector holds ${count} strings, a view of it ${view.length()}, and reading them all ${strings.length}`
            );
        }

        for (const [index, string] of strings.entries()) {
            const found = getStringVectorItem(reader, position, count, index);
            if (found !== string || view.get(index) !== string) {
                throw new DescriptionMismatch(
                    `String ${index} of the vector isn't the same from its ends as among every string`
                );
            }
        }

        return strings;
    }

    #readStructArray(
        position: number,
        { fields }: StructArrayField
    ): JsonNumber[][] {
        const size = structSize(fields);
        const bytes = getStructArray(this.#reader, position, size);

        return Array.from({ length: bytes.length / size }, (_, index) =>
            readStruct(bytes, fields, index * size)
        );
    }

    /** Reads a table nested with `setTable()` */
    #readNested(position: number, table: TableDescription): TableDescription {
        if (this.#readsInPlace(table)) {
            return this.#readInPlace(position, table);
        }

        // Its length isn't written, so it's read up to the end of its parent
        return readTable(this.#reader.bytes().subarray(position), table);
    }

    #readsInPlace({ layout }: TableDescription): boolean {
        return (
            !layout.sized &&
            !layout.versioned &&
            layout.offsetType === this.#layout.offsetType
        );
    }

    #readInPlace(position: number, table: TableDescription): TableDescription {
        const reader = this.#reader;

        const read: TableDescription = {
            layout: table.layout,
            fields: table.fields.map((field, index) => {
                const offset = reader.fieldOffset(position, index);

                // A nested table's offsets count from its own start
                return field.type === 'absent'
                    ? readAbsent(offset - position, field)
                    : this.#readField(offset, field);
            })
        };

        if (table.missing != null) {
            read.missing = this.#countMissing(position, table);
        }

        return read;
    }
}

/**
 * Reads a field described as absent, whose offset must be 0.
 *
 * @throws {DescriptionMismatch} If the table holds the field.
 */
function readAbsent(offset: number, field: AbsentField): AbsentField {
    if (offset !== 0) {
        throw new DescriptionMismatch(
            `A field described as absent has the offset ${offset}`
        );
    }

    return field;
}

/** Reads a table from its own bytes, as {@link DescriptionReader.readTable} does */
export function readTable(
    bytes: Uint8Array,
    table: TableDescription
): TableDescription {
    return new DescriptionReader(bytes, table.layout).readTable(table);
}
