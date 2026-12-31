// Bundles the generated TypeScript and JavaScript of `schemas/shapes.tafla`
// with the package's build, as a consumer's bundler would, checks that a
// consumer importing one operation leaves out the other messages and the
// enums, and that the code it keeps writes and reads its tables, with and
// without the `@__PURE__` annotations of the generated code. Also checks
// the cost of the public nested layout in `schemas/layouts.tafla`.
// `yarn package:check` runs it, and prints the bundles' sizes.
import { readFileSync } from 'node:fs';
import { SUITE_DIRECTORY } from '../conformance/files.ts';
import { Consumer, type ConsumerBundle } from './consumer.ts';

/** The generated code of each target, and the consumer's module of it */
const TARGETS = [
    { name: 'TypeScript', golden: 'typescript/shapes.ts', module: 'shapes.ts' },
    { name: 'JavaScript', golden: 'javascript/shapes.js', module: 'shapes.js' }
];

/** The entry of the bundle that exports every export of the module */
const EVERY_EXPORT = 'every export';

/**
 * A reader needs no writer or layout option checks, and a whole-message
 * read needs no generated view. With both targets, reading Point and
 * Document takes about 10% and 24% of the full module. Reading only
 * Document's version takes 3%. Reading a list takes 15% without views,
 * 17% with just views and 18% with both. Keeping even the other
 * layouts takes Sample from 5% to about 8%.
 */
const MAX_SHARES = new Map([
    ['readPoint', 0.13],
    ['versionOfDocument', 0.05],
    ['readDocument', 0.27],
    ['readItemList', 0.18],
    ['readItemListView', 0.2],
    ['readItemListBoth', 0.21],
    ['Sample', 0.07],
    ['Point', 0.43],
    ['Document, versioned', 0.68]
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
 * whose layout reads `DOCUMENT_FORMAT_VERSION`
 */
function entries(shapes: string): Record<string, string> {
    return {
        readPoint: "import './read-point.js';\n",
        versionOfDocument: "import './version.js';\n",
        readDocument: "import './read-document.js';\n",
        readItemList: "import './read-list.js';\n",
        readItemListView: "import './view-list.js';\n",
        readItemListBoth:
            "import './read-list.js';\nimport './view-list.js';\n",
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
    // Reading the conformance tables needs no serializer in either bundle.
    const directory = new URL('generated/shapes/', SUITE_DIRECTORY);
    const point = readFileSync(new URL('point.bin', directory));
    const document = readFileSync(new URL('document.bin', directory));
    const list = readFileSync(new URL('item-list.bin', directory));

    return {
        'read-point.js': `
import { readPoint } from '${shapes}';
const point = readPoint(Uint8Array.of(${point.join(', ')}));
if (!Object.is(point.x, -0) || !Number.isNaN(point.y) || point.id !== -(2n ** 63n) || point.name !== 'aå世🦀') {
    throw new Error('readPoint returned other values');
}
`,
        'version.js': `
import { versionOfDocument } from '${shapes}';
const header = Uint8Array.of(${document.subarray(0, 8).join(', ')});
if (versionOfDocument(header) !== 1) {
    throw new Error('versionOfDocument returned another version');
}
`,
        'read-document.js': `
import { DecodeError } from 'tafla';
import { readDocument } from '${shapes}';
const bytes = Uint8Array.of(${document.join(', ')});
const document = readDocument(bytes);
if (document.name !== '\\ufeffdocument' || document.columns.keys[2] !== 0xffffffff) {
    throw new Error('readDocument returned other values');
}
let error;
try {
    readDocument(bytes.subarray(0, bytes.length - 1));
} catch (thrown) {
    error = thrown;
}
if (!(error instanceof DecodeError)) {
    throw new Error("readDocument didn't reject a short table", { cause: error });
}
`,
        'list-bytes.js': `export const bytes = Uint8Array.of(${list.join(', ')});`,
        'read-list.js': `
import { readItemList } from '${shapes}';
import { bytes } from './list-bytes.js';

const { items } = readItemList(bytes);
if (items.length !== 3 || !Object.is(items[0].pair.first, -0) || items[2].pair.second !== -Infinity) {
    throw new Error('readItemList returned other values');
}
`,
        'view-list.js': `
import { ItemList } from '${shapes}';
import { bytes } from './list-bytes.js';

const items = new ItemList(bytes).items();
if (items.length() !== 3 || items.get(1).value() !== -1.5 || items.get(2).pair().first() !== 0.25) {
    throw new Error('An ItemList view returned other values');
}
`,
        'sample.js': `
import { readSample, serializeSample } from '${shapes}';

const sample = readSample(serializeSample({ key: 7, a: 1.5, b: -2 }));
if (sample.key !== 7 || sample.a !== 1.5 || sample.b !== -2) {
    throw new Error('A Sample read back other values');
}
`,
        'point.js': `
import { serializePoint, Point } from '${shapes}';

const point = new Point(serializePoint({ x: 1.5, y: -2, id: 3n, name: 'tafla' }));
if (point.x() !== 1.5 || point.y() !== -2 || point.id() !== 3n || point.name() !== 'tafla') {
    throw new Error('A Point read back other values');
}
`,
        'document.js': `
import { DecodeError } from 'tafla';
import { serializeDocument, versionOfDocument, Document } from '${shapes}';

const columns = { base: 5n, keys: [1, 2], a: [0.5, 1], b: [2, 4] };
const bytes = serializeDocument({ x: 1, y: 2, name: 'tafla', columns });
const document = new Document(bytes);
if (versionOfDocument(bytes) !== 1 || document.columns().keys()[1] !== 2) {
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
    await checkNestedLayout(consumer);

    for (const target of TARGETS) {
        const golden = new URL(
            `../generated/shapes/${target.golden}`,
            import.meta.url
        );
        consumer.write(target.module, readFileSync(golden, 'utf8'));

        const bundles = await bundleEntries(consumer, target.module);
        record(target.name, 'annotated', bundles);
        checkLeftOut(target.name, bundles);

        // A build without annotations can keep unused layouts. Its
        // serializers and readers still have to agree.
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
 * Batch reads pages with 8-bit offsets inside a message with 16-bit
 * offsets. With Rolldown, importing just the reader takes about 83% of
 * the bytes of importing it with the public layout. Sharing PAGE_LAYOUT
 * with the reader would put the two bundles within a few bytes.
 */
async function checkNestedLayout(consumer: Consumer): Promise<void> {
    const golden = new URL(
        '../generated/layouts/typescript/layouts.ts',
        import.meta.url
    );
    consumer.write('layouts.ts', readFileSync(golden, 'utf8'));
    consumer.write('batch.js', "export { Batch } from './layouts.ts';\n");
    consumer.write(
        'both.js',
        "export { Batch, PAGE_LAYOUT } from './layouts.ts';\n"
    );

    const reader = await consumer.bundle('batch.js');
    const both = await consumer.bundle('both.js');
    if (reader.bytes > 0.9 * both.bytes) {
        throw new Error(
            `Batch takes ${reader.bytes} bytes alone and ${both.bytes} with PAGE_LAYOUT`
        );
    }
}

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
        if (name.startsWith('read') && code.includes('TextEncoder')) {
            throw new Error(
                `The ${target} bundle of ${name} keeps the encoder`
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
