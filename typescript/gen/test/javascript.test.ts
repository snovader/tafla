// The JavaScript that tafla-gen generates is its TypeScript without the
// types: for each example schema, the two parse to the same program once
// Node strips the TypeScript's types, but for comments, whitespace and
// parentheses. The JavaScript of every schema thus runs as the TypeScript
// does, though core/test/generated holds the JavaScript of only some of
// them, whose tests run it and whose JSDoc the type checker checks.
import { readdirSync, readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compile, type Target } from '@tafla/gen';
import { describe, expect, it } from 'hypotes';
import { parseSync } from 'oxc-parser';

const SCHEMAS = new URL('../../../schemas/', import.meta.url);

/** The only file that a schema generates in `target` */
function generate(name: string, target: Target): string {
    const source = readFileSync(new URL(name, SCHEMAS), 'utf8');
    const files = compile(`schemas/${name}`, source, target);

    expect(files).toHaveLength(1);
    return files[0].contents;
}

/**
 * A JavaScript module's program, as JSON without the positions of its nodes,
 * the parentheses that change nothing, and the comments, which the parser
 * keeps apart from it
 */
function program(path: string, source: string): string {
    const { program: parsed, errors } = parseSync(path, source, {
        lang: 'js',
        sourceType: 'module',
        preserveParens: false
    });

    expect(errors).toStrictEqual([]);
    return JSON.stringify(parsed, withoutPositions);
}

/** A replacer of `JSON.stringify()` that leaves out positions and writes bigints */
function withoutPositions(key: string, value: unknown): unknown {
    if (key === 'start' || key === 'end') {
        return undefined;
    }
    return typeof value === 'bigint' ? `${value}n` : value;
}

/** Loads a schema's generated module, stripping the types for TypeScript */
function loadModule(schema: string, target: Target): Promise<unknown> {
    const runtime = new URL('../../core/source/index.ts', import.meta.url).href;
    const [file] = compile('samples.tafla', schema, target, { runtime });
    const code = target === 'typescript' ? stripTypeScriptTypes(file.contents) : file.contents;

    return import(`data:text/javascript,${encodeURIComponent(code)}`);
}

describe('JavaScript', () => {
    const schemas = readdirSync(SCHEMAS).filter(name => name.endsWith('.tafla'));
    const targets: Target[] = ['typescript', 'javascript'];

    it.each(targets)(
        'should export the view of a struct named Uint8 alongside native bytes in %s',
        async target => {
            const schema = `
struct Uint8 { x: uint8; }
message Samples { points: [Uint8]; readings: [uint8]; }
`;
            const point = { x: 255 };
            const fields = { points: [point], readings: Uint8Array.of(42) };
            const {
                Samples,
                Uint8,
                Uint8Array: Points
            } = (await loadModule(schema, target)) as {
                Uint8: {
                    serialize(value: typeof point): Uint8Array;
                    serializeArray(values: typeof fields.points): Uint8Array;
                };
                Uint8Array: new (reader: unknown, position: number) => unknown;
                Samples: {
                    new (bytes: Uint8Array): { points(): unknown; readings(): Uint8Array };
                    serialize(values: typeof fields): Uint8Array;
                };
            };

            expect(Uint8.serialize(point)).toStrictEqual(Uint8Array.of(255));
            expect(Uint8.serializeArray(fields.points)).toStrictEqual(Uint8Array.of(255));

            const samples = new Samples(Samples.serialize(fields));
            expect(samples.points()).toBeInstanceOf(Points);
            expect(samples.readings()).toStrictEqual(fields.readings);
        }
    );

    it.each(schemas)('should be the TypeScript without its types, of %s', name => {
        const typeScript = stripTypeScriptTypes(generate(name, 'typescript'));
        const javaScript = generate(name, 'javascript');

        expect(program('stripped.js', typeScript)).toBe(program('generated.js', javaScript));
    });
});
