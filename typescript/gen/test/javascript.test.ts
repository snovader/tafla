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

/** Loads the module that a schema generates, without its types */
async function load<Module>(schema: string, target: Target): Promise<Module> {
    const runtime = new URL('../../core/source/index.ts', import.meta.url).href;
    const [file] = compile('samples.tafla', schema, target, { runtime });
    const code = target === 'typescript' ? stripTypeScriptTypes(file.contents) : file.contents;

    return (await import(`data:text/javascript,${encodeURIComponent(code)}`)) as Module;
}

/** A generated struct whose only field is `x` */
interface StructClass {
    serialize(fields: { x: number | bigint }): Uint8Array;
    serializeArray(items: Array<{ x: number | bigint }>): Uint8Array;
}

/** A generated message with an array of structs and an array of scalars */
interface SamplesClass {
    new (bytes: Uint8Array): { points(): unknown; readings(): unknown; fields(): unknown };
    serialize(fields: object): Uint8Array;
}

/** Each struct whose array's view is named after a typed array */
const TYPED_ARRAY_STRUCTS = [
    { name: 'Uint8', scalar: 'uint8', x: 255, readings: Uint8Array.of(42) },
    { name: 'Uint16', scalar: 'uint16', x: 65_535, readings: Uint16Array.of(42) },
    { name: 'Uint32', scalar: 'uint32', x: 4_294_967_295, readings: Uint32Array.of(42) },
    { name: 'BigInt64', scalar: 'int64', x: -1n, readings: BigInt64Array.of(42n) },
    { name: 'BigUint64', scalar: 'uint64', x: 1n, readings: BigUint64Array.of(42n) },
    { name: 'Float16', scalar: 'float16', x: 1.5, readings: Float16Array.of(0.5) },
    { name: 'Float32', scalar: 'float32', x: 1.5, readings: Float32Array.of(0.5) },
    { name: 'Float64', scalar: 'float64', x: 1.5, readings: Float64Array.of(0.5) }
];

describe.each(['typescript', 'javascript'] as Target[])('names of built-ins in %s', target => {
    it.each(TYPED_ARRAY_STRUCTS)(
        'should read and write an array of a struct named $name',
        async ({ name, scalar, x, readings }) => {
            const module = await load<Record<string, unknown>>(
                `
struct ${name} { x: ${scalar}; }
message Samples { points: [${name}]; readings: [${scalar}]; }
`,
                target
            );
            const Struct = module[name] as StructClass;
            const View = module[`${name}Array`] as new () => unknown;
            const Samples = module.Samples as SamplesClass;
            const fields = { points: [{ x }, { x }], readings };

            const bytes = Struct.serialize({ x });
            expect(bytes).toBeInstanceOf(Uint8Array);
            expect(Struct.serializeArray(fields.points)).toStrictEqual(
                Uint8Array.of(...bytes, ...bytes)
            );

            const samples = new Samples(Samples.serialize(fields));
            expect(samples.points()).toBeInstanceOf(View);
            expect(samples.readings()).toStrictEqual(readings);
            expect(samples.fields()).toStrictEqual(fields);
        }
    );

    it('should read and write structs named DataView and Float16Array', async () => {
        const { Samples } = await load<{ Samples: SamplesClass }>(
            `
struct DataView { x: float32; }
struct Float16Array { z: bool; }
message Samples { points: [DataView]; readings: [float16]; enabled: Float16Array; }
`,
            target
        );
        // Enough items that they're written through a built-in DataView
        const fields = {
            points: Array.from({ length: 100 }, (_, index) => ({ x: index })),
            readings: Float16Array.of(0.5),
            enabled: { z: true }
        };

        const samples = new Samples(Samples.serialize(fields));
        expect(samples.readings()).toStrictEqual(fields.readings);
        expect(samples.fields()).toStrictEqual(fields);
    });

    it('should read and write enums named DataView and Float16Array', async () => {
        const { DataView: Mode, Samples } = await load<{
            DataView: { On: number };
            Samples: SamplesClass;
        }>(
            `
enum DataView: uint8 { off = 0; on = 1; }
enum Float16Array: uint8 { off = 0; on = 1; }
struct Point { x: float32; mode: DataView; }
message Samples { points: [Point]; readings: [float16]; enabled: Float16Array; }
`,
            target
        );
        const fields = {
            points: Array.from({ length: 100 }, (_, index) => ({ x: index, mode: Mode.On })),
            readings: Float16Array.of(0.5),
            enabled: 1
        };

        const samples = new Samples(Samples.serialize(fields));
        expect(samples.readings()).toStrictEqual(fields.readings);
        expect(samples.fields()).toStrictEqual(fields);
    });
});

describe('JavaScript', () => {
    const schemas = readdirSync(SCHEMAS).filter(name => name.endsWith('.tafla'));

    it.each(schemas)('should be the TypeScript without its types, of %s', name => {
        const typeScript = stripTypeScriptTypes(generate(name, 'typescript'));
        const javaScript = generate(name, 'javascript');

        expect(program('stripped.js', typeScript)).toBe(program('generated.js', javaScript));
    });
});
