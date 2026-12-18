import { describe, expect, it } from 'hypotes';
import { ENUMS, LEFT_OUT, MESSAGES, STRUCTS } from './messages.ts';
import { heldIn, moduleOf, SCHEMAS, TARGETS, type SchemaName } from './schemas.ts';

// The tables of messages.ts list every message, struct and enum that
// tafla-gen generates from the example schemas, so that a new one can't be
// left out of the properties that every one has. Only names are there at
// runtime, so the tables name the kinds of the fields, and the enums their
// values, which their generated constants are checked against here.

/**
 * The names of a schema's messages, structs and enums, by what each export
 * is: a message's class writes into the caller's bytes, a struct's writes
 * an array of structs, and an enum is an object of constants. The classes
 * of nested tables and views are neither.
 */
function exportsOf(schema: SchemaName, module: object): Record<string, string[]> {
    const exports: Record<string, string[]> = { messages: [], structs: [], enums: [] };

    for (const [name, value] of Object.entries(module)) {
        const qualified = `${schema}.${name}`;
        if (typeof value !== 'function') {
            exports.enums.push(qualified);
        } else if ('serializeInto' in value) {
            exports.messages.push(qualified);
        } else if ('serializeArray' in value) {
            exports.structs.push(qualified);
        }
    }

    return exports;
}

/** The names that the tables list of a schema */
function listedOf(schema: SchemaName): Record<string, string[]> {
    const ofSchema = (names: string[]): string[] =>
        names.filter(name => name.startsWith(`${schema}.`));

    return {
        messages: ofSchema([...MESSAGES.map(({ name }) => name), ...LEFT_OUT]),
        structs: ofSchema(STRUCTS.map(({ name }) => name)),
        enums: ofSchema(ENUMS.map(({ name }) => name))
    };
}

describe.each(TARGETS)('%s', target => {
    const modules = (Object.keys(SCHEMAS) as SchemaName[]).flatMap(schema => {
        const module = moduleOf(schema, target);
        return module == null ? [] : [{ schema, module }];
    });

    it.each(modules)(
        'should list every message, struct and enum of $schema',
        ({ schema, module }) => {
            const listed = listedOf(schema);
            const exports = exportsOf(schema, module);

            for (const names of [listed, exports]) {
                for (const kind of Object.keys(names)) {
                    names[kind].sort();
                }
            }
            expect(exports).toEqual(listed);
        }
    );

    it.each(heldIn(ENUMS, target))(
        'should hold the values that the schema names of $name, as constants',
        item => {
            const constants = item.in(target);

            expect(constants).toStrictEqual(item.values);
            expect(Object.isFrozen(constants)).toBe(true);
        }
    );
});
