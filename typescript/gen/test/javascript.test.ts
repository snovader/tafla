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
    const [file, ...others] = compile(`schemas/${name}`, source, target);

    expect(others).toStrictEqual([]);
    return file?.contents ?? '';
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

describe('JavaScript', () => {
    const schemas = readdirSync(SCHEMAS).filter(name => name.endsWith('.tafla'));

    it.each(schemas)('should be the TypeScript without its types, of %s', name => {
        const typeScript = stripTypeScriptTypes(generate(name, 'typescript'));
        const javaScript = generate(name, 'javascript');

        expect(program('stripped.js', typeScript)).toBe(program('generated.js', javaScript));
    });
});
