import { globSync, unlinkSync } from 'node:fs';
import { join, relative } from 'node:path';
import { API } from 'typescript/sync';
import manifest from './package.json' with { type: 'json' };

// tsc emits a declaration for every module it compiles. Follow only the
// imports that remain in the declarations of the published entries.
const cwd = import.meta.dirname;
const entries = Object.values(manifest.publishConfig.exports).map(
    entry => entry.types
);
using compiler = new API({ cwd });
using program = compiler.createProgram(entries, { noLib: true, types: [] });
const declarations = new Set(
    program.getSourceFileNames().map(file => relative(cwd, file))
);

for (const file of globSync('dist/**/*.d.ts', { cwd })) {
    if (!declarations.has(file)) {
        unlinkSync(join(cwd, file));
    }
}
