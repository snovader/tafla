import {
    mkdirSync,
    mkdtempSync,
    realpathSync,
    rmSync,
    symlinkSync,
    writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gzipSync } from 'node:zlib';
import { rolldown, type OutputOptions } from 'rolldown';

/** The directory of tafla's package */
const PACKAGE = realpathSync(fileURLToPath(new URL('../..', import.meta.url)));

/** The runtime and entries each consumer should get from the package exports */
const DIST = {
    browser: files('.js'),
    node: files('.node.js')
};

function files(extension: string): { runtime: string; entries: Set<string> } {
    return {
        runtime: join(PACKAGE, 'dist', `runtime${extension}`),
        entries: new Set([
            join(PACKAGE, 'dist', `index${extension}`),
            join(PACKAGE, 'dist', `generated${extension}`)
        ])
    };
}

interface BundleOptions {
    platform?: keyof typeof DIST;
    minify?: OutputOptions['minify'];
}

/** A consumer's bundle of an entry module, minified as a site ships it */
export interface ConsumerBundle {
    code: string;
    /** The byte length of the minified code */
    bytes: number;
    /** The byte length of the minified code, compressed with gzip */
    gzipBytes: number;
}

/**
 * A package that depends on tafla, and bundles it with rolldown as an
 * application does: a directory of its own, outside tafla's package, whose
 * `tafla` resolves to the package's build in `dist`, without the conditions
 * of tafla's source or test bundle. It holds no `sideEffects` field, so that
 * the bundler keeps its modules' statements that may have side effects, as
 * it keeps an application's.
 *
 * `yarn workspace tafla build` builds `dist` first.
 */
export class Consumer {
    readonly #directory: string;
    #bundles = 0;

    private constructor(directory: string) {
        this.#directory = directory;
    }

    static create(): Consumer {
        const directory = mkdtempSync(join(tmpdir(), 'tafla-consumer-'));

        writeFileSync(
            join(directory, 'package.json'),
            '{ "type": "module" }\n'
        );
        mkdirSync(join(directory, 'node_modules'));
        symlinkSync(PACKAGE, join(directory, 'node_modules', 'tafla'), 'dir');

        return new Consumer(directory);
    }

    /** Writes the consumer's module at `path` */
    write(path: string, contents: string): void {
        writeFileSync(join(this.#directory, path), contents);
    }

    /**
     * Bundles the module at `input` and the modules that it imports, which
     * import tafla, minified with rolldown's defaults, or as `minify` sets
     *
     * @throws {Error} If the bundle doesn't hold tafla's build, or holds
     * another module of tafla's package, such as its source.
     */
    async bundle(
        input: string,
        { platform = 'browser', minify = true }: BundleOptions = {}
    ): Promise<ConsumerBundle> {
        const { runtime, entries } = DIST[platform];
        const build = await rolldown({
            input: join(this.#directory, input),
            platform,
            logLevel: 'warn'
        });

        try {
            const { output } = await build.generate({ format: 'esm', minify });
            const [chunk] = output;
            const other = chunk.moduleIds.find(
                id =>
                    id.startsWith(PACKAGE) && id !== runtime && !entries.has(id)
            );

            // Without the build, a bundle that leaves tafla to be imported
            // as it runs would measure the consumer's code alone
            if (!chunk.moduleIds.includes(runtime)) {
                throw new Error(
                    `The bundle of ${input} doesn't hold ${runtime}`
                );
            }
            if (other != null) {
                throw new Error(
                    `The bundle of ${input} imports tafla's ${other}, not its build`
                );
            }

            const bytes = new TextEncoder().encode(chunk.code);
            return {
                code: chunk.code,
                bytes: bytes.length,
                gzipBytes: gzipSync(bytes, { level: 9 }).length
            };
        } finally {
            await build.close();
        }
    }

    /**
     * Compiles the module at `input` into JavaScript at `output`, and returns
     * it, without comments, and so without annotations such as `@__PURE__`,
     * as a library compiled without comments ships it to a bundler. It
     * imports tafla rather than bundling it.
     */
    async stripComments(input: string, output: string): Promise<string> {
        const build = await rolldown({
            input: join(this.#directory, input),
            external: ['tafla', 'tafla/generated'],
            logLevel: 'warn'
        });

        try {
            const { output: chunks } = await build.generate({
                format: 'esm',
                comments: false
            });
            const [chunk] = chunks;

            this.write(output, chunk.code);
            return chunk.code;
        } finally {
            await build.close();
        }
    }

    /**
     * Runs a bundle in this process, and returns its module's exports
     *
     * @throws {Error} If running it throws, with that error as its cause.
     */
    async run(bundle: ConsumerBundle): Promise<Record<string, unknown>> {
        // Each in a file of its own, since a module is evaluated once per URL
        this.#bundles += 1;
        const path = join(this.#directory, `bundle-${this.#bundles}.js`);

        writeFileSync(path, bundle.code);

        try {
            return (await import(pathToFileURL(path).href)) as Record<
                string,
                unknown
            >;
        } catch (error) {
            // Rethrown from here, since Node would print the line of
            // minified code that threw, the whole bundle
            throw new Error(`The bundle ${path} threw`, { cause: error });
        }
    }

    /** Removes the consumer's directory */
    remove(): void {
        rmSync(this.#directory, { recursive: true, force: true });
    }
}
