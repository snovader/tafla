// The generated JavaScript before and after bundling. The generated
// code marks the layouts of tafla's runtime as removable, which
// `core/test/consumer/generated.ts` checks, and leaves another runtime's to
// be created as written, which these tests check.
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { compile } from '@tafla/gen';
import { describe, expect, it } from 'hypotes';
import { rolldown } from 'rolldown';

/** The exports of a module that holds the runtime's layouts as it created them */
interface Recorded {
    layouts: unknown[];
}

const SCHEMA = `
message Point { x: float64; }
message Versioned (sized, version: 0) { x: float64; }
struct Sample { key: uint32; }
`;

/**
 * A runtime whose layouts record their creation. Every other value that
 * the generated code imports is undefined, which defining its classes
 * doesn't read.
 */
function runtime(names: string[]): string {
    const others = names
        .filter(name => name !== 'TableLayout')
        .map(name => `export const ${name} = undefined;\n`);

    return `
export const layouts = [];

export class TableLayout {
    static get DEFAULT() {
        layouts.push('DEFAULT');
        return 'DEFAULT';
    }

    static create(options) {
        layouts.push(options);
        return options;
    }
}
${others.join('')}`;
}

/** Write the generated module and the runtime that records its layouts. */
function writeSchema(directory: string, source: string): void {
    const [file] = compile('schema.tafla', source, 'javascript', {
        runtime: './runtime.js'
    });
    // The names that the module imports from the runtime, which are
    // all missing, and the bundle fails, if it imports none
    const imports = /^import \{([^}]*)\} from '\.\/runtime\.js';$/m.exec(file.contents);
    const names = imports?.[1].split(',').map(name => name.trim()) ?? [];

    writeFileSync(join(directory, 'package.json'), '{ "type": "module" }\n');
    writeFileSync(join(directory, file.path), file.contents);
    writeFileSync(join(directory, 'runtime.js'), runtime(names));
}

describe('a bundle of generated code', () => {
    it('should return a number for the room of a table named Infinity', async () => {
        const directory = mkdtempSync(join(tmpdir(), 'tafla-gen-room-'));

        try {
            writeSchema(
                directory,
                `message Envelope { entries: [Infinity]; }
                table Infinity (offset_type: uint8) { label: string; }`
            );
            const url = pathToFileURL(join(directory, 'schema.js')).href;
            const { Infinity: Entry } = (await import(url)) as {
                Infinity: { room(fields: { label: string }): number };
            };

            // The offset, count and 254 bytes of text exceed the child's limit.
            expect(Entry.room({ label: 'a'.repeat(254) })).toBe(Number.POSITIVE_INFINITY);
        } finally {
            rmSync(directory, { recursive: true, force: true });
        }
    });

    it("should create the layouts of another runtime's messages that it doesn't import", async () => {
        const directory = mkdtempSync(join(tmpdir(), 'tafla-gen-bundle-'));

        try {
            writeSchema(directory, SCHEMA);
            writeFileSync(
                join(directory, 'entry.js'),
                "export { Sample } from './schema.js';\nexport { layouts } from './runtime.js';\n"
            );

            const build = await rolldown({ input: join(directory, 'entry.js') });
            const { output } = await build.generate({ format: 'esm', minify: true });
            await build.close();
            writeFileSync(join(directory, 'bundle.js'), output[0].code);

            const url = (path: string): string => pathToFileURL(join(directory, path)).href;
            const { layouts: bundled } = (await import(url('bundle.js'))) as Recorded;
            await import(url('schema.js'));
            const { layouts: unbundled } = (await import(url('runtime.js'))) as Recorded;

            expect(bundled).toStrictEqual(['DEFAULT', { sized: true, version: 0 }]);
            expect(bundled).toStrictEqual(unbundled);
        } finally {
            rmSync(directory, { recursive: true, force: true });
        }
    });
});
