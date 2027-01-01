import { fc } from 'hypotes/fast-check';
import { SCALAR_VALUES, STRINGS } from '../conformance/arbitraries.ts';
import type {
    Alignment,
    FieldDescription,
    OffsetType,
    ScalarType
} from '../conformance/description.ts';
import { ELEMENT_SIZES } from '../conformance/tables.ts';
import * as descriptions from './descriptions.ts';
import { readItems, readItemsFromLast, type View } from './views.ts';

// The kinds of the fields of the tables and structs that tafla-gen
// generates, which the tests name for each, since TypeScript's types are gone
// at runtime and don't tell which scalar a number is. From the kinds of a
// table or a struct, the tests derive, the same way for each:
//
// - readFields(), which reads every field through its getter, into the
//   fields that write it, with the items of views read in order or from the
//   last,
// - describeFields(), which describes the fields as the conformance suite
//   describes a table, for buildTable() to build with TableBuilder,
// - fieldsOf(), which draws fields of any values,
// - structBytes(), which writes a struct with a DataView rather than tafla,
// - wholeReadsIn() and viewsIn(), which find what fields() reads and the
//   views that the getters return.
//
// The kinds of a table or a struct are in the schema's order of its fields,
// which is the order that its description sets them in.

type BigIntType = 'int64' | 'uint64';

/** The scalar types of numbers, and of the enums that they store */
type NumberType = Exclude<ScalarType, BigIntType>;

/** What a field holds, and so how it's read, written and drawn */
export type Kind =
    | ScalarType
    | 'bool'
    | 'string'
    /** A vector of strings */
    | 'strings'
    | ArrayKind
    | TableShape
    | StructShape
    | VectorKind
    | StructArrayKind
    | OptionalKind;

/** An array of scalars or of bools, which its getter reads in place */
export interface ArrayKind<
    Element extends ScalarType | 'bool' = ScalarType | 'bool'
> {
    kind: 'array';
    element: Element;
}

/** The fields of a table, by their names */
export interface TableShape<F = unknown> {
    kind: 'table';
    fields: Record<string, Kind>;
    offsetType?: OffsetType;
    /** Whether its class reads every field in one call with `fields()` */
    whole: boolean;
    /** The type of the fields that write the table, for the type checker */
    fieldsType?: F;
}

/** The fields of a struct, which hold scalars, bools and structs */
export interface StructShape<F = unknown> {
    kind: 'struct';
    fields: Record<string, Kind>;
    /** The type of the fields that write the struct, for the type checker */
    fieldsType?: F;
}

/** A vector of tables, whose view reads each item when it's asked for */
export interface VectorKind<F = unknown> {
    kind: 'vector';
    item: TableShape<F>;
    alignment?: Alignment;
    /** Whether its view reads every item in one call with `fields()` */
    whole: boolean;
}

/** An array of structs, whose view reads each struct when it's asked for */
export interface StructArrayKind<F = unknown> {
    kind: 'structs';
    item: StructShape<F>;
}

/**
 * A field that a table may leave out. Its getter returns undefined then, or
 * a scalar's getter its default, and its `has<Field>()` false.
 */
export interface OptionalKind<Of extends Kind = Kind> {
    kind: 'optional';
    of: Of;
}

/**
 * The kinds of the fields of `F`, each one that a value of its type can be
 * written as. A field that may be undefined is optional.
 */
export type Kinds<F> = { [Name in keyof F]-?: KindOf<F[Name]> };

type KindOf<V> = undefined extends V
    ? OptionalKind<RequiredKindOf<Exclude<V, undefined>>>
    : RequiredKindOf<V>;

type RequiredKindOf<V> = [V] extends [bigint]
    ? BigIntType
    : [V] extends [number]
      ? NumberType
      : [V] extends [boolean]
        ? 'bool'
        : [V] extends [string]
          ? 'string'
          : [V] extends [readonly string[]]
            ? 'strings'
            : [V] extends [readonly boolean[]]
              ? ArrayKind<'bool'>
              : [V] extends [ArrayLike<bigint>]
                ? ArrayKind<BigIntType>
                : [V] extends [ArrayLike<number>]
                  ? ArrayKind<NumberType>
                  : [V] extends [ReadonlyArray<infer Item>]
                    ? VectorKind<Item> | StructArrayKind<Item>
                    : TableShape<V> | StructShape<V>;

/**
 * Whether the class of a table or the view of a vector reads it whole, with
 * `fields()`. tafla-gen generates `fields()` for every table and vector but
 * those whose reads could take more bytes than the table or the vector
 * holds, as a corrupted offset can repeat its bytes for each item:
 *
 * - a table that holds a field that may be missing, optional or added by a
 *   later version or revision, whose getter checks for it,
 * - a vector whose tables hold more than scalars, structs and such tables,
 * - a table that holds such a vector, or a table that isn't read whole.
 *
 * The tables name these for each, rather than work them out from the kinds,
 * so that a fields() that the generated code leaves out, or adds, fails.
 * Every array of structs has `fields()`.
 */
export interface Whole {
    whole?: boolean;
}

export function table<F>(
    fields: Kinds<F>,
    { whole = true, offsetType }: Whole & { offsetType?: OffsetType } = {}
): TableShape<F> {
    return { kind: 'table', fields, whole, offsetType };
}

export function struct<F>(fields: Kinds<F>): StructShape<F> {
    return { kind: 'struct', fields };
}

export function array<Element extends ScalarType | 'bool'>(
    element: Element
): ArrayKind<Element> {
    return { kind: 'array', element };
}

export function vector<F>(
    item: TableShape<F>,
    { whole = true, alignment }: Whole & { alignment?: Alignment } = {}
): VectorKind<F> {
    return { kind: 'vector', item, whole, alignment };
}

export function structs<F>(item: StructShape<F>): StructArrayKind<F> {
    return { kind: 'structs', item };
}

export function optional<Of extends Kind>(of: Of): OptionalKind<Of> {
    return { kind: 'optional', of };
}

/** A table, a struct or a view, as its getters read it */
type Getters = Record<string, (...args: unknown[]) => unknown>;

/** The view of a vector of strings */
interface StringView extends View<string> {
    toArray(): string[];
}

// Reading every field through its getter, with arrays copied to plain arrays
// to compare with the fields that were written

/** How {@link readFields} reads the items of views */
export interface Order {
    /**
     * Whether it reads them from the last to the first, by index, as a
     * reader that skips items would, or in order: a vector of strings with
     * `toArray()`, and other views by index
     */
    fromLast: boolean;
    /** How many levels of vectors of tables it reads */
    levels: number;
}

export const IN_ORDER: Order = {
    fromLast: false,
    levels: Number.POSITIVE_INFINITY
};

/**
 * Reads items from the last to the first, with vectors of tables as many
 * levels deep as the bytes are long at most.
 *
 * A view reads an item without the items before it, so corrupted ends can
 * give it a table that holds itself, as SPEC.md's Validation describes,
 * which a walk would follow without end. A table, read in place, lies at or
 * after its parent, and one at its parent's position reads as its parent,
 * which then holds itself. So a table nested deeper than the bytes are long
 * lies below one that holds itself, and reads as a table a level above it,
 * which the walk reads.
 */
export function fromLast(byteLength: number): Order {
    return { fromLast: true, levels: byteLength };
}

/**
 * Reads every field of a table or a struct through its getter, into the
 * fields that write it: an absent field as undefined, and so a scalar that
 * may be missing where its `has<Field>()` doesn't find it
 */
export function readFields<F>(
    shape: TableShape<F> | StructShape<F>,
    reader: object,
    order: Order
): F {
    const getters = reader as Getters;
    const fields: Record<string, unknown> = {};

    for (const [name, kind] of Object.entries(shape.fields)) {
        const value = getters[name]();
        fields[name] = isOptionalScalar(kind)
            ? optionalScalarOf(getters, name, value)
            : readValue(kind, value, order);
    }

    return fields as F;
}

/** Whether a field is a scalar, a bool or an enum that may be missing */
function isOptionalScalar(kind: Kind): boolean {
    return (
        typeof kind === 'object' &&
        kind.kind === 'optional' &&
        typeof kind.of === 'string' &&
        kind.of !== 'string' &&
        kind.of !== 'strings'
    );
}

/** A scalar's value, or undefined where `has<Field>()` doesn't find it */
function optionalScalarOf(
    getters: Getters,
    name: string,
    value: unknown
): unknown {
    const has = `has${name[0].toUpperCase()}${name.slice(1)}`;

    return getters[has]() ? value : undefined;
}

/**
 * Reads a field's value from what its getter returned, which is undefined
 * where the table leaves the field out: one that's optional, or one that a
 * version after the table's added, which a table of every version that the
 * class reads may lack, whatever its kind
 */
function readValue(kind: Kind, value: unknown, order: Order): unknown {
    if (value == null) {
        return undefined;
    }

    if (typeof kind === 'string') {
        return kind === 'strings'
            ? readStrings(value as StringView, order)
            : value;
    }

    switch (kind.kind) {
        case 'array':
            // An array of bools reads as their bytes in place
            return kind.element === 'bool'
                ? Array.from(value as Uint8Array, byte => byte !== 0)
                : Array.from(value as ArrayLike<unknown>);

        case 'table':
        case 'struct':
            return readFields(kind, value, order);

        case 'vector':
            return readVector(kind.item, value as View<object>, order);

        case 'structs':
            return readView(value as View<object>, order, item =>
                readFields(kind.item, item, order)
            );

        case 'optional':
            return readValue(kind.of, value, order);
    }
}

function readStrings(view: StringView, order: Order): string[] {
    return order.fromLast
        ? readItemsFromLast(view, item => item)
        : view.toArray();
}

function readVector(
    item: TableShape,
    view: View<object>,
    order: Order
): unknown[] {
    if (order.levels === 0) {
        return [];
    }

    const below = { ...order, levels: order.levels - 1 };
    return readView(view, order, table => readFields(item, table, below));
}

function readView<T>(
    view: View<T>,
    order: Order,
    read: (item: T) => unknown
): unknown[] {
    return order.fromLast
        ? readItemsFromLast(view, read)
        : readItems(view, read);
}

// Finding what the getters return, to read it in other ways

/**
 * What a message's or a table's `fields()` reads, and every view's
 * `fields()` and getters of a struct by index, beside what the getters read
 * of it, with typed arrays copied to plain arrays, at the getters' path. Of
 * a table or a view that isn't read whole, or of one that is but has no
 * `fields()`, it's the type of its `fields`, beside the type expected.
 */
export interface WholeRead {
    path: string;
    whole: unknown;
    getters: unknown;
}

/**
 * Reads every `fields()` of a table, of each table nested in it and of the
 * views of its vectors and arrays of structs, where they're read whole, and
 * each field of a struct of an array by index through the array's getter,
 * beside what the getters read of each
 */
export function wholeReadsIn(
    shape: TableShape,
    reader: object,
    path = ''
): WholeRead[] {
    const getters = reader as Getters;
    const reads = [
        wholeRead(getters, shape.whole, path, () =>
            readFields(shape, reader, IN_ORDER)
        )
    ];

    for (const { name, kind, value } of nestedIn(shape, getters)) {
        const at = `${path}${name}().`;

        if (kind.kind === 'table') {
            reads.push(...wholeReadsIn(kind, value, at));
        } else {
            reads.push(...viewReadsIn(kind, value as View<object>, at));
        }
    }

    return reads;
}

function viewReadsIn(
    kind: VectorKind | StructArrayKind,
    view: View<object>,
    path: string
): WholeRead[] {
    const getters = view as unknown as Getters;
    const whole = kind.kind === 'structs' || kind.whole;
    const reads = [
        wholeRead(getters, whole, path, () => readValue(kind, view, IN_ORDER))
    ];

    for (let index = 0; index < view.length(); index++) {
        const item = view.get(index);

        if (kind.kind === 'vector') {
            reads.push(
                ...wholeReadsIn(kind.item, item, `${path}get(${index}).`)
            );
            continue;
        }

        const struct = item as Getters;
        for (const [name, field] of Object.entries(kind.item.fields)) {
            reads.push({
                path: `${path}${name}(${index})`,
                whole: readValue(field, getters[name](index), IN_ORDER),
                getters: readValue(field, struct[name](), IN_ORDER)
            });
        }
    }

    return reads;
}

/**
 * What `fields()` reads of a table or a view that's read whole, beside what
 * `read` reads through its getters, or else the type of its `fields`
 */
function wholeRead(
    getters: Getters,
    whole: boolean,
    path: string,
    read: () => unknown
): WholeRead {
    const method = typeof getters.fields;
    if (!whole || method !== 'function') {
        const expected = whole ? 'function' : 'undefined';
        return { path: `${path}fields`, whole: method, getters: expected };
    }

    return {
        path: `${path}fields()`,
        whole: withPlainArrays(getters.fields()),
        getters: read()
    };
}

/** A view that a getter returns, and the kind of its field */
export interface ViewAt {
    path: string;
    kind: VectorKind | StructArrayKind | 'strings';
    view: View<unknown>;
}

/**
 * The views of a table's vectors, vectors of strings and arrays of structs,
 * and those of the tables nested in it and in its vectors, in order
 */
export function viewsIn(
    shape: TableShape,
    reader: object,
    path = ''
): ViewAt[] {
    const getters = reader as Getters;
    const views: ViewAt[] = [];

    for (const [name, field] of Object.entries(shape.fields)) {
        const kind = isOptional(field) ? field.of : field;
        if (kind !== 'strings') {
            continue;
        }

        const view = getters[name]() as View<string> | undefined;
        if (view != null) {
            views.push({ path: `${path}${name}()`, kind, view });
        }
    }

    for (const { name, kind, value } of nestedIn(shape, getters)) {
        const at = `${path}${name}()`;
        if (kind.kind === 'table') {
            views.push(...viewsIn(kind, value, `${at}.`));
            continue;
        }

        const view = value as View<object>;
        views.push({ path: at, kind, view });
        if (kind.kind === 'vector') {
            for (let index = 0; index < view.length(); index++) {
                views.push(
                    ...viewsIn(
                        kind.item,
                        view.get(index),
                        `${at}.get(${index}).`
                    )
                );
            }
        }
    }

    return views;
}

/** Whether a table holds a view, or a table nested in it does */
export function holdsViews(shape: TableShape): boolean {
    return Object.values(shape.fields).some(field => {
        const kind = isOptional(field) ? field.of : field;
        if (kind === 'strings') {
            return true;
        }

        return (
            typeof kind === 'object' &&
            (kind.kind === 'vector' ||
                kind.kind === 'structs' ||
                (kind.kind === 'table' && holdsViews(kind)))
        );
    });
}

interface Nested {
    name: string;
    kind: TableShape | VectorKind | StructArrayKind;
    value: object;
}

/**
 * The nested tables of a table, and the views of its vectors of tables and
 * arrays of structs, which the getters return, but those that it leaves out
 */
function nestedIn(shape: TableShape, getters: Getters): Nested[] {
    const nested: Nested[] = [];

    for (const [name, field] of Object.entries(shape.fields)) {
        const kind = isOptional(field) ? field.of : field;
        if (
            typeof kind === 'object' &&
            (kind.kind === 'table' ||
                kind.kind === 'vector' ||
                kind.kind === 'structs')
        ) {
            const value = getters[name]() as object | undefined;
            if (value != null) {
                nested.push({ name, kind, value });
            }
        }
    }

    return nested;
}

function isOptional(kind: Kind): kind is OptionalKind {
    return typeof kind === 'object' && kind.kind === 'optional';
}

/**
 * A value with each typed array in it copied to a plain array, to compare
 * what `fields()` reads, whose arrays are typed, with the getters' fields
 */
function withPlainArrays(value: unknown): unknown {
    if (ArrayBuffer.isView(value)) {
        return Array.from(value as unknown as ArrayLike<unknown>);
    }
    if (Array.isArray(value)) {
        return value.map(withPlainArrays);
    }
    if (typeof value === 'object' && value !== null) {
        const entries = Object.entries(value).map(([key, field]) => [
            key,
            withPlainArrays(field)
        ]);
        return Object.fromEntries(entries);
    }

    return value;
}

// Describing the fields in the conformance suite's model, as the table that
// the generated code writes: an enum as the integer type that stores it, and
// a struct's bool as the uint8 that stores it

/** Describes the fields of a table as the suite describes them, in order */
export function describeFields(
    shape: TableShape,
    fields: object
): FieldDescription[] {
    const values = fields as Record<string, unknown>;

    return Object.entries(shape.fields).map(([name, kind]) =>
        describeValue(kind, values[name])
    );
}

function describeValue(kind: Kind, value: unknown): FieldDescription {
    if (typeof kind === 'string') {
        return describeScalar(kind, value);
    }

    switch (kind.kind) {
        case 'array':
            return kind.element === 'bool'
                ? descriptions.boolArray(value as boolean[])
                : descriptions.array(kind.element, value as ArrayLike<number>);

        case 'table':
            return descriptions.table(
                describeFields(kind, value as object),
                kind.offsetType
            );

        case 'struct':
            return descriptions.struct(structScalars(kind, value as object));

        case 'vector': {
            const items = (value as object[]).map(item =>
                describeFields(kind.item, item)
            );
            return descriptions.vector(
                items,
                kind.item.offsetType,
                kind.alignment
            );
        }

        case 'structs':
            return describeStructArray(kind.item, value as object[]);

        case 'optional':
            return value == null
                ? { type: 'absent' }
                : describeValue(kind.of, value);
    }
}

function describeScalar(
    kind: ScalarType | 'bool' | 'string' | 'strings',
    value: unknown
): FieldDescription {
    switch (kind) {
        case 'bool':
            return descriptions.bool(value as boolean);

        case 'string':
            return descriptions.string(value as string);

        case 'strings':
            return { type: 'string[]', value: [...(value as string[])] };

        default:
            return descriptions.scalar(kind, value as number | bigint);
    }
}

function describeStructArray(
    item: StructShape,
    structs: object[]
): FieldDescription {
    const values = structs.map(fields =>
        structScalars(item, fields).map(([, value]) => value)
    );

    return descriptions.structArray(structTypes(item), values);
}

/**
 * The scalars of a struct in the order that they lie in it, those of a
 * struct within it in its place, with their types and values
 */
function structScalars(
    shape: StructShape,
    fields: object
): Array<[ScalarType, number | bigint]> {
    const values = fields as Record<string, unknown>;

    return Object.entries(shape.fields).flatMap(
        ([name, kind]): Array<[ScalarType, number | bigint]> => {
            const value = values[name];

            if (kind === 'bool') {
                return [['uint8', value ? 1 : 0]];
            }
            if (typeof kind === 'string') {
                return [[kind as ScalarType, value as number | bigint]];
            }
            return structScalars(kind as StructShape, value as object);
        }
    );
}

/** The scalar types of a struct in the order that they lie in it */
export function structTypes(shape: StructShape): ScalarType[] {
    return Object.values(shape.fields).flatMap((kind): ScalarType[] => {
        if (kind === 'bool') {
            return ['uint8'];
        }
        if (typeof kind === 'string') {
            return [kind as ScalarType];
        }
        return structTypes(kind as StructShape);
    });
}

/**
 * A struct as its fields lie at fixed offsets without padding,
 * little-endian, written with DataView rather than tafla
 */
export function structBytes(shape: StructShape, fields: object): Uint8Array {
    const scalars = structScalars(shape, fields);
    const size = scalars.reduce((sum, [type]) => sum + ELEMENT_SIZES[type], 0);
    const bytes = new Uint8Array(size);
    const view = new DataView(bytes.buffer);

    let offset = 0;
    for (const [type, value] of scalars) {
        setScalar(view, offset, type, value);
        offset += ELEMENT_SIZES[type];
    }

    return bytes;
}

function setScalar(
    view: DataView,
    offset: number,
    type: ScalarType,
    value: number | bigint
): void {
    const number = value as number;

    switch (type) {
        case 'int8':
            view.setInt8(offset, number);
            break;
        case 'uint8':
            view.setUint8(offset, number);
            break;
        case 'int16':
            view.setInt16(offset, number, true);
            break;
        case 'uint16':
            view.setUint16(offset, number, true);
            break;
        case 'int32':
            view.setInt32(offset, number, true);
            break;
        case 'uint32':
            view.setUint32(offset, number, true);
            break;
        case 'int64':
            view.setBigInt64(offset, value as bigint, true);
            break;
        case 'uint64':
            view.setBigUint64(offset, value as bigint, true);
            break;
        case 'float16':
            view.setFloat16(offset, number, true);
            break;
        case 'float32':
            view.setFloat32(offset, number, true);
            break;
        case 'float64':
            view.setFloat64(offset, number, true);
            break;
    }
}

// Arbitrary values of the fields, over each type's full range, with -0, NaN
// and the infinities, strings outside the Basic Multilingual Plane, and empty
// arrays and vectors

/** How long fieldsOf() draws strings, arrays and vectors */
export interface Sizes {
    strings: fc.Arbitrary<string>;
    /** The most elements of an array, strings of a vector or structs of an array */
    elements: number;
    /** The most tables of a vector in a message's own fields */
    items: number;
    /**
     * How long fast-check draws arrays and vectors within these, `'='`
     * for its default size, which caps them near 10 elements whatever their
     * most, and `'max'` for any length up to it
     */
    size: fc.SizeForArbitrary;
}

/** The most tables of a vector nested in a table of a vector */
const NESTED_ITEMS = 3;

/**
 * How many levels deep vectors of tables nest at most, as in a table that
 * holds a vector of its own type: the deepest is empty
 */
const VECTOR_DEPTH = 3;

/** Fields of tables of a few hundred bytes at most */
export const SHORT: Sizes = {
    strings: STRINGS,
    elements: 8,
    items: 8,
    size: '='
};

/**
 * Fields of tables of up to tens of kilobytes, too long for `uint8` offsets
 * more often than not, whose generated code writes the runs of structs and
 * of tables of fixed size from 128 bytes through a DataView
 */
export const LONG: Sizes = {
    strings: fc.oneof(
        STRINGS,
        fc.string({ unit: 'binary', maxLength: 100, size: 'max' })
    ),
    elements: 100,
    items: 24,
    size: 'max'
};

/** Arbitrary fields of a table or a struct */
export function fieldsOf<F>(
    shape: TableShape<F> | StructShape<F>,
    sizes: Sizes
): fc.Arbitrary<F> {
    return recordOf(shape, sizes, 0) as fc.Arbitrary<F>;
}

function recordOf(
    shape: TableShape | StructShape,
    sizes: Sizes,
    depth: number
): fc.Arbitrary<object> {
    const values: Record<string, fc.Arbitrary<unknown>> = {};
    for (const [name, kind] of Object.entries(shape.fields)) {
        values[name] = valuesOf(kind, sizes, depth);
    }

    return fc.record(values);
}

function valuesOf(
    kind: Kind,
    sizes: Sizes,
    depth: number
): fc.Arbitrary<unknown> {
    const arrays = <T>(values: fc.Arbitrary<T>): fc.Arbitrary<T[]> =>
        fc.array(values, { maxLength: sizes.elements, size: sizes.size });

    if (typeof kind === 'string') {
        switch (kind) {
            case 'bool':
                return fc.boolean();
            case 'string':
                return sizes.strings;
            case 'strings':
                return arrays(sizes.strings);
            default:
                return SCALAR_VALUES[kind];
        }
    }

    switch (kind.kind) {
        case 'array':
            return arrays<unknown>(
                kind.element === 'bool'
                    ? fc.boolean()
                    : SCALAR_VALUES[kind.element]
            );

        case 'table':
        case 'struct':
            return recordOf(kind, sizes, depth);

        case 'vector':
            return vectorsOf(kind.item, sizes, depth);

        case 'structs':
            return arrays(recordOf(kind.item, sizes, depth));

        case 'optional':
            return fc.option(valuesOf(kind.of, sizes, depth), {
                nil: undefined,
                freq: 2
            });
    }
}

function vectorsOf(
    item: TableShape,
    sizes: Sizes,
    depth: number
): fc.Arbitrary<object[]> {
    if (depth === VECTOR_DEPTH) {
        return fc.constant([]);
    }

    const maxLength = depth === 0 ? sizes.items : NESTED_ITEMS;
    return fc.array(recordOf(item, sizes, depth + 1), {
        maxLength,
        size: sizes.size
    });
}
