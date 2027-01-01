import { join } from 'node:path';
import { defineConfig, type BuildOptions } from 'rolldown';
import { inlineFunctions } from 'rolldown-plugin-inline-functions';

/** The package's one module, which holds all its code */
const RUNTIME = 'runtime';

/**
 * The package's entries, `tafla` and `tafla/generated`, by the name of each
 * one's source module and built file
 */
const ENTRIES = ['index', 'generated'];

type Platform = 'neutral' | 'node';

/**
 * Bundles one runtime per platform. The platform selects the companions
 * through the `#platform/` imports. Both entries re-export their names from
 * the same runtime. Tests and benchmarks build only one platform at a time
 * and use the same file names for either one.
 *
 * The entries share the one module rather than being bundled each on its
 * own, which would split the code that both reach into a module that they
 * import: a consumer's bundle through such an entry is the bundle of the
 * module itself, and Node links an entry's names to the module's bindings.
 *
 * V8 loads an imported binding from its module at every use, and checks that
 * it's initialized: 5 bytes of bytecode where a literal or a local function
 * takes 2 or 3, which its optimized code keeps too. In one module, functions
 * and classes are local, and `inlineConst` writes the value of an imported
 * constant, such as `SIZEOF_64`, at each use. Without it, the bundle exports
 * the constants, and its uses still load them as module variables.
 *
 * V8 also keeps a module's source text on its heap for as long as the module
 * lives, at two bytes per character if any character is outside Latin-1.
 * Comments were nearly half of the bundle, and a few en dashes in them made
 * every character take two bytes. Keep the JSDoc in the declarations and
 * only the annotations in the bundle. Without `@__PURE__`, even a consumer
 * of readUint32() keeps TableLayout.DEFAULT and the global Buffer lookup,
 * and with them the code for creating layouts and a dependency on Node.
 * The package's `sideEffects: false` can't drop them: it applies to a
 * module that nothing is imported from, and the bundle is a single module.
 */
export function bundleOptions(
    directory: string,
    platform: Platform,
    extension = '.js'
): BuildOptions[] {
    return [
        runtimeOptions(join(directory, `${RUNTIME}${extension}`), platform),
        entryOptions(directory, extension)
    ];
}

function runtimeOptions(file: string, platform: Platform): BuildOptions {
    return {
        input: join(import.meta.dirname, `source/${RUNTIME}.ts`),
        platform,
        // Without either check, a copy is the code that would be written by
        // hand in its caller: it reads an imported constant where it's used,
        // which `inlineConst` replaces with its value, and reads no private
        // method to check its receiver. With them, the bundle is 4.8 kB
        // longer, and a getter of `TableReader` 8 bytes of bytecode longer.
        plugins: [
            inlineFunctions({ checkInitialized: false, checkReceiver: false })
        ],
        // As `tsconfig.dist.json` compiles the declarations
        transform: { target: 'es2022' },
        optimization: { inlineConst: { mode: 'all', pass: 1 } },
        output: {
            file,
            format: 'esm',
            comments: { annotation: true, legal: false, jsdoc: false }
        }
    };
}

/**
 * The entries' files: each entry's source module with what it imports left
 * external, as the one module, so that only its re-exports remain
 */
function entryOptions(directory: string, extension: string): BuildOptions {
    const runtime = `./${RUNTIME}${extension}`;

    /** Redirects every import of either entry to its platform's runtime */
    function resolveToRuntime(
        _source: string,
        importer: string | undefined
    ): { id: string; external: true } | undefined {
        return importer == null ? undefined : { id: runtime, external: true };
    }

    return {
        input: Object.fromEntries(
            ENTRIES.map(entry => [
                entry,
                join(import.meta.dirname, `source/${entry}.ts`)
            ])
        ),
        platform: 'neutral',
        plugins: [{ name: 'tafla-one-module', resolveId: resolveToRuntime }],
        output: {
            dir: directory,
            format: 'esm',
            entryFileNames: `[name]${extension}`
        }
    };
}

const dist = join(import.meta.dirname, 'dist');

export default defineConfig([
    ...bundleOptions(dist, 'neutral'),
    ...bundleOptions(dist, 'node', '.node.js')
]);
