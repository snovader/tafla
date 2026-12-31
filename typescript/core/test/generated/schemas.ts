import type {
    LayoutDescription,
    OffsetType,
    TableDescription
} from '../conformance/description.ts';
import * as allTypesJavaScript from './all_types/javascript/all-types.js';
import * as allTypesTypeScript from './all_types/typescript/all-types.ts';
import * as descriptions from './descriptions.ts';
import * as fixedFieldsTypeScript from './fixed_fields/typescript/fixed-fields.ts';
import {
    describeFields,
    table,
    type Kinds,
    type StructShape,
    type TableShape
} from './kinds.ts';
import * as layoutsTypeScript from './layouts/typescript/layouts.ts';
import * as presenceJavaScript from './presence/javascript/presence.js';
import * as presenceTypeScript from './presence/typescript/presence.ts';
import * as shapesJavaScript from './shapes/javascript/shapes.js';
import * as shapesTypeScript from './shapes/typescript/shapes.ts';

// The code that tafla-gen generates from each example schema, in TypeScript
// and, for some, in JavaScript, and the entries of the tables of its
// messages, structs and enums, which name the kinds of their fields

/** The languages of the generated code that the tests run, alike */
export type Target = 'TypeScript' | 'JavaScript';

export const TARGETS: Target[] = ['TypeScript', 'JavaScript'];

/**
 * The generated code of each example schema, by the schema's name. The
 * JavaScript of fixed_fields and layouts isn't kept: it's their TypeScript
 * without the types, as typescript/gen/test/javascript.test.ts checks.
 */
export const SCHEMAS = {
    all_types: {
        TypeScript: allTypesTypeScript,
        JavaScript: allTypesJavaScript
    },
    fixed_fields: { TypeScript: fixedFieldsTypeScript },
    layouts: { TypeScript: layoutsTypeScript },
    presence: {
        TypeScript: presenceTypeScript,
        JavaScript: presenceJavaScript
    },
    shapes: { TypeScript: shapesTypeScript, JavaScript: shapesJavaScript }
};

export type SchemaName = keyof typeof SCHEMAS;

/** The generated TypeScript of a schema, whose types the tables check */
type Module<S extends SchemaName> = (typeof SCHEMAS)[S]['TypeScript'];

/** The names of a schema's exports of a kind, such as messages */
type NamesOf<S extends SchemaName, Kind> = {
    [Name in keyof Module<S>]: Module<S>[Name] extends Kind ? Name : never;
}[keyof Module<S>] &
    string;

/** Names that have both a view and the corresponding standalone serializer */
type Serialized<S extends SchemaName, Suffix extends string> = {
    [
        Name in keyof Module<S> & string
    ]: `serialize${Name}${Suffix}` extends keyof Module<S> ? Name : never;
}[keyof Module<S> & string];

/** The fields accepted by the standalone serializer */
type FieldsOf<
    S extends SchemaName,
    Name extends string
> = Module<S>[`serialize${Name}` & keyof Module<S>] extends (
    fields: infer F
) => Uint8Array
    ? F
    : never;

/** A schema's generated code in a target, if the tests hold it */
export function moduleOf(
    schema: SchemaName,
    target: Target
): Record<string, unknown> | undefined {
    const modules: Partial<Record<Target, Record<string, unknown>>> =
        SCHEMAS[schema];
    return modules[target];
}

/** The targets in which the tests hold a schema's generated code */
function targetsOf(schema: SchemaName): Target[] {
    return TARGETS.filter(target => moduleOf(schema, target) != null);
}

/** The messages, structs or enums whose generated code the tests hold in `target` */
export function heldIn<T extends { targets: Target[] }>(
    items: T[],
    target: Target
): T[] {
    return items.filter(item => item.targets.includes(target));
}

/** An export of a schema's generated code in a target */
function exportOf(schema: SchemaName, target: Target, name: string): unknown {
    const module = moduleOf(schema, target);
    if (module == null) {
        throw new Error(`The tests hold no ${target} of ${schema}`);
    }
    return module[name];
}

/** Exports for one message, as the tests call them */
interface MessageExports {
    View: new (bytes: Uint8Array) => object;
    /** The version that it writes, when it's versioned */
    formatVersion?: number;
    /** The first version that it reads, when it reads a range of them */
    firstVersion?: number;
    read?(bytes: Uint8Array): object;
    serialize(fields: object): Uint8Array;
    serializeInto(fields: object, bytes: Uint8Array): Uint8Array;
}

/** Exports for a versioned message */
interface VersionedExports extends MessageExports {
    formatVersion: number;
    versionOf(bytes: Uint8Array): number;
}

/** Exports for one struct */
interface StructExports {
    View: new (bytes: Uint8Array, offset?: number) => object;
    size: number;
    alignment: number;
    read(bytes: Uint8Array, offset?: number): object;
    serialize(fields: object): Uint8Array;
    serializeArray(items: object[]): Uint8Array;
    writeAt(bytes: Uint8Array, offset: number, fields: object): void;
}

/** A message of an example schema, with the kinds of its fields */
export interface Message {
    /** The schema's name and the message's, such as `shapes.Point` */
    name: string;
    /** The targets in which the tests hold its generated code */
    targets: Target[];
    shape: TableShape<object>;
    layout: LayoutDescription;
    /** The version that it writes, when it's versioned, from the schema */
    version?: number;
    /**
     * The first version that it reads, when it reads a range of them, from
     * the schema
     */
    firstVersion?: number;
    exportsIn(target: Target): MessageExports;
}

/** A versioned message, with its version reader */
export interface VersionedMessage extends Message {
    version: number;
    exportsIn(target: Target): VersionedExports;
}

/** A struct of an example schema, with the kinds of its fields */
export interface Struct {
    /** The schema's name and the struct's, such as `shapes.Sample` */
    name: string;
    /** The targets in which the tests hold its generated code */
    targets: Target[];
    shape: StructShape<object>;
    exportsIn(target: Target): StructExports;
}

/** An enum of an example schema, with the values that the schema names */
export interface Enum {
    /** The schema's name and the enum's, such as `shapes.State` */
    name: string;
    /** The targets in which the tests hold its generated code */
    targets: Target[];
    values: Record<string, number | bigint>;
    in(target: Target): unknown;
}

/**
 * A message's layout and versions, as its attributes in the schema set them,
 * written out here rather than taken from the generated code, which the
 * tests check them against, and whether its class reads it whole
 */
export interface MessageOptions {
    offsetType?: OffsetType;
    sized?: boolean;
    /** The version that it writes, which makes it versioned */
    version?: number;
    /** The first version that it reads, `since` in the schema */
    firstVersion?: number;
    /**
     * Whether its class reads every field in one call with `fields()`, as by
     * default: see {@link table}
     */
    whole?: boolean;
}

/** The prefix of a definition's named constants */
function prefixOf(name: string): string {
    return name.replaceAll(/(?!^)[A-Z]/g, letter => `_${letter}`).toUpperCase();
}

/**
 * The message `name` of a schema, with the kinds of its fields, which
 * type-check against the fields that its serializer takes, in the
 * schema's order, and its layout and versions
 */
export function messageOf<
    S extends SchemaName,
    Name extends Serialized<S, 'Into'>
>(
    schema: S,
    name: Name,
    kinds: Kinds<FieldsOf<S, Name>>,
    {
        offsetType = 'uint32',
        sized = false,
        version,
        firstVersion,
        whole
    }: MessageOptions = {}
): Message {
    return {
        name: `${schema}.${name}`,
        targets: targetsOf(schema),
        shape: table(kinds, { whole }) as TableShape<object>,
        layout: { sized, versioned: version != null, offsetType },
        version,
        firstVersion,
        exportsIn: target =>
            ({
                View: exportOf(schema, target, name),
                serialize: exportOf(schema, target, `serialize${name}`),
                serializeInto: exportOf(schema, target, `serialize${name}Into`),
                read: exportOf(schema, target, `read${name}`),
                formatVersion: exportOf(
                    schema,
                    target,
                    `${prefixOf(name)}_FORMAT_VERSION`
                ),
                firstVersion: exportOf(
                    schema,
                    target,
                    `${prefixOf(name)}_FIRST_VERSION`
                ),
                versionOf: exportOf(schema, target, `versionOf${name}`)
            }) as MessageExports
    };
}

/** The struct `name` of a schema, with the kinds of its fields */
export function structOf<
    S extends SchemaName,
    Name extends Serialized<S, 'Array'>
>(schema: S, name: Name, shape: StructShape<FieldsOf<S, Name>>): Struct {
    return {
        name: `${schema}.${name}`,
        targets: targetsOf(schema),
        shape: shape as StructShape<object>,
        exportsIn: target =>
            ({
                View: exportOf(schema, target, name),
                serialize: exportOf(schema, target, `serialize${name}`),
                serializeArray: exportOf(
                    schema,
                    target,
                    `serialize${name}Array`
                ),
                read: exportOf(schema, target, `read${name}`),
                writeAt: exportOf(schema, target, `write${name}At`),
                size: exportOf(schema, target, `${prefixOf(name)}_SIZE`),
                alignment: exportOf(
                    schema,
                    target,
                    `${prefixOf(name)}_ALIGNMENT`
                )
            }) as StructExports
    };
}

/** The enum `name` of a schema, with the values that the schema names */
export function enumOf<S extends SchemaName>(
    schema: S,
    name: NamesOf<S, Readonly<Record<string, number | bigint>>>,
    values: Record<string, number | bigint>
): Enum {
    return {
        name: `${schema}.${name}`,
        targets: targetsOf(schema),
        values,
        in: target => exportOf(schema, target, name)
    };
}

/** Describes the table of a message's fields, in its own version by default */
export function describeMessage(
    { shape, layout, version }: Message,
    fields: object,
    otherVersion = version
): TableDescription {
    return descriptions.message(
        layout,
        describeFields(shape, fields),
        otherVersion
    );
}
