// Bundles the generated TypeScript and JavaScript of `schemas/shapes.tafla`
// with the package's build, as a consumer's bundler would, checks that a
// consumer importing one class of the module leaves out the others and the
// enums, and that the code it keeps writes and reads its tables, with and
// without the `@__PURE__` annotations of the generated code.
// `yarn package:check` runs it, and prints the bundles' sizes.
import { readFileSync } from 'node:fs';
import { Consumer, type ConsumerBundle } from './consumer.ts';

/** The generated code of each target, and the consumer's module of it */
const TARGETS = [
    { name: 'TypeScript', golden: 'typescript/shapes.ts', module: 'shapes.ts' },
    { name: 'JavaScript', golden: 'javascript/shapes.js', module: 'shapes.js' }
];

/** The entry of the bundle that exports every export of the module */
const EVERY_EXPORT = 'every export';

/**
 * The largest share of the bundle of every export that the bundle of each
 * other entry takes. The shapes module is about the size of the runtime's
 * code that its messages read, so a bundle that keeps the classes that its
 * entry doesn't import takes 97% or more, and one that leaves them out, 44%
 * for `Sample` to 77% for `Document`. `Sample` reads no layout and no
 * table, so its bound is the tighter: a single message kept by its layout,
 * with only its own annotation left out, takes it to 71% for `Point` and
 * 81% for `Document`.
 */
const MAX_SHARES = new Map([
    ['Sample', 0.6],
    ['Point', 0.9],
    ['Document, versioned', 0.9]
]);

/**
 * What the bundle's code holds wherever it keeps an enum, whose object the
 * generated code freezes, as the runtime's code freezes nothing. The enums
 * are too small for a share of the bundle to tell.
 */
const ENUM_CODE = 'freeze';

/**
 * The entry modules, each of which writes and reads back one export, or
 * exports every export of the shapes module at `shapes`: a struct, which has
 * no layout, a message of the default layout, and a message with a version,
 * whose layout reads its class's `FORMAT_VERSION`
 */
function entries(shapes: string): Record<string, string> {
    return {
        Sample: "import './sample.js';\n",
        Point: "import './point.js';\n",
        'Document, versioned': "import './document.js';\n",
        [EVERY_EXPORT]: [
            "import './sample.js';",
            "import './point.js';",
            "import './document.js';",
            `export * from '${shapes}';`,
            ''
        ].join('\n')
    };
}

/** The modules that the entries import, with the shapes module at `shapes` */
function checks(shapes: string): Record<string, string> {
    return {
        'sample.js': `
import { Sample } from '${shapes}';

const sample = Sample.read(Sample.serialize({ key: 7, a: 1.5, b: -2 }));
if (sample.key !== 7 || sample.a !== 1.5 || sample.b !== -2) {
    throw new Error('A Sample read back other values');
}
`,
        'point.js': `
import { Point } from '${shapes}';

const point = new Point(Point.serialize({ x: 1.5, y: -2, id: 3n, name: 'tafla' }));
if (point.x() !== 1.5 || point.y() !== -2 || point.id() !== 3n || point.name() !== 'tafla') {
    throw new Error('A Point read back other values');
}
`,
        'document.js': `
import { DecodeError } from 'tafla';
import { Document } from '${shapes}';

const columns = { base: 5n, keys: [1, 2], a: [0.5, 1], b: [2, 4] };
const bytes = Document.serialize({ x: 1, y: 2, name: 'tafla', columns });
const document = new Document(bytes);
if (Document.versionOf(bytes) !== 1 || document.columns().keys()[1] !== 2) {
    throw new Error('A Document read back other values');
}

// The version follows the length in the header
new DataView(bytes.buffer, bytes.byteOffset).setUint32(4, 2, true);
let error;
try {
    new Document(bytes);
} catch (thrown) {
    error = thrown;
}
if (!(error instanceof DecodeError) || error.detail.kind !== 'unsupported-version') {
    throw new Error("A Document of another version didn't throw its DecodeError", { cause: error });
}
`
    };
}

interface Row {
    target: string;
    pipeline: string;
    entry: string;
    bytes: number;
    gzipBytes: number;
    share: string;
}

const rows: Row[] = [];
const consumer = Consumer.create();

try {
    for (const target of TARGETS) {
        const golden = new URL(
            `../generated/shapes/${target.golden}`,
            import.meta.url
        );
        consumer.write(target.module, readFileSync(golden, 'utf8'));

        const bundles = await bundleEntries(consumer, target.module);
        record(target.name, 'annotated', bundles);
        checkLeftOut(target.name, bundles);

        // A build that leaves out the annotations keeps every class, which
        // still writes and reads its tables
        const stripped = await consumer.stripComments(
            target.module,
            'stripped.js'
        );
        if (stripped.includes('__PURE__')) {
            throw new Error(
                `The ${target.name} compiled without comments keeps an annotation`
            );
        }
        record(
            target.name,
            'without annotations',
            await bundleEntries(consumer, 'stripped.js')
        );
    }
} finally {
    consumer.remove();
}

console.table(rows);

/**
 * Bundles each entry of the consumer's shapes module at `shapes`, and runs
 * its bundle, which throws if a check fails
 */
async function bundleEntries(
    consumer: Consumer,
    shapes: string
): Promise<Map<string, ConsumerBundle>> {
    for (const [path, contents] of Object.entries(checks(`./${shapes}`))) {
        consumer.write(path, contents);
    }

    const bundles = new Map<string, ConsumerBundle>();
    for (const [name, entry] of Object.entries(entries(`./${shapes}`))) {
        consumer.write('entry.js', entry);
        const bundle = await consumer.bundle('entry.js');

        await consumer.run(bundle);
        bundles.set(name, bundle);
    }

    return bundles;
}

/**
 * Checks that the bundle of each export leaves out the classes of others, and
 * the enums, which none of them reads
 */
function checkLeftOut(
    target: string,
    bundles: Map<string, ConsumerBundle>
): void {
    const every = bundles.get(EVERY_EXPORT)!;

    // Otherwise the check below would pass whatever the bundles keep
    if (!every.code.includes(ENUM_CODE)) {
        throw new Error(
            `The ${target} bundle of every export holds no ${ENUM_CODE}, by which the enums are found`
        );
    }

    for (const [name, maxShare] of MAX_SHARES) {
        const { code, bytes } = bundles.get(name)!;

        if (bytes > maxShare * every.bytes) {
            throw new Error(
                `The ${target} bundle of ${name} is ${bytes} bytes, more than ${maxShare} of every export's ${every.bytes}`
            );
        }
        if (code.includes(ENUM_CODE)) {
            throw new Error(
                `The ${target} bundle of ${name} keeps an enum, which it doesn't read`
            );
        }
    }
}

/** Adds the size of each bundle of a target's pipeline to the table */
function record(
    target: string,
    pipeline: string,
    bundles: Map<string, ConsumerBundle>
): void {
    const every = bundles.get(EVERY_EXPORT)!.bytes;

    for (const [entry, { bytes, gzipBytes }] of bundles) {
        const share = (bytes / every).toFixed(2);
        rows.push({ target, pipeline, entry, bytes, gzipBytes, share });
    }
}
