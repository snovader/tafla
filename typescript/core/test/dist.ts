// Imports the build as a dependent package would, without the source
// condition, reads back a table it wrote, and checks what V8 makes of the
// bundles. `yarn package:check` runs it.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { parseSync } from 'rolldown/utils';
import {
    addTable,
    getString,
    setTable,
    TableBuilder,
    TableReader,
    TableSizer
} from 'tafla';
import {
    endTableWithOffsetType,
    fieldOffset8,
    newTableSizer,
    schemaLayout
} from 'tafla/generated';

const dist = new URL('../dist/', import.meta.url);
const node = new URL('runtime.node.js', dist);
const portable = new URL('runtime.js', dist);

assert.equal(import.meta.resolve('tafla'), new URL('index.node.js', dist).href);
assert.equal(
    import.meta.resolve('tafla/generated'),
    new URL('generated.node.js', dist).href
);

const builder = new TableBuilder(1);
const string = 'taflá'.repeat(16);
builder.setString(string);
const reader = new TableReader(builder.bytes());

if (getString(reader, reader.rootOffset(0)) !== string) {
    throw new Error('The build read back another string');
}

// The generated entry must use the same classes as the public entry.
const sizer = newTableSizer(1, schemaLayout());
assert.ok(sizer instanceof TableSizer);

// Write and read a nested table with uint8 offsets through both entries.
addTable(sizer, 1);
const parent = sizer.startTable(1, 'uint8');
sizer.addUint16();
endTableWithOffsetType(sizer, parent);

const writer = sizer.writer();
setTable(writer, 0, 1);
const writerParent = writer.startTable(1, 'uint8');
writer.setUint16(0, 0x0102);
endTableWithOffsetType(writer, writerParent);

const nested = new TableReader(writer.bytes());
const end = nested.bytes().length;
const field = fieldOffset8(nested, nested.rootOffset(0), 0, end, 2);

if (nested.getUint16(field) !== 0x0102) {
    throw new Error('The build read back another nested uint16');
}

// TurboFan never inlines a function of more bytecode than V8's
// --max-inlined-bytecode-size, 460 bytes. Keep these functions over it
// so that V8 compiles each on its own with what it calls, as
// table-builder.ts and encoding.ts describe.
const OUT_OF_LINE = ['writeField', '#writeFields', 'encodeIntoOutOfLine'];

// Compiles them, in a process that V8 prints the bytecode of
const BUILD_TABLE = `
const { TableBuilder } = await import(process.argv[1]);
const builder = new TableBuilder(2);
builder.setInt32(1);
builder.setString('taflá');
builder.bytes();
`;

const limit = inliningLimit();

for (const file of [node, portable]) {
    checkBundle(file);

    for (const name of OUT_OF_LINE) {
        const length = bytecodeLength(file, name);

        if (!(length > limit)) {
            throw new Error(
                `${file.pathname}'s ${name}() is ${length} bytes of bytecode, which V8 inlines, rather than more than ${limit}`
            );
        }
    }
}

/** Each runtime is self-contained apart from Node's Buffer import. */
function checkImports(file: URL, bundle: string): void {
    const { module } = parseSync(file.pathname, bundle);
    const imports = module.staticImports.map(({ moduleRequest, entries }) => ({
        from: moduleRequest.value,
        names: entries.map(entry => entry.importName.name)
    }));

    assert.deepEqual(module.dynamicImports, []);
    for (const { entries } of module.staticExports) {
        assert.ok(entries.every(entry => entry.moduleRequest == null));
    }

    if (file === portable) {
        assert.deepEqual(imports, []);
        assert.doesNotMatch(bundle, /\bBuffer\b/);
    } else {
        assert.deepEqual(imports, [{ from: 'node:buffer', names: ['Buffer'] }]);
    }
}

function checkBundle(file: URL): void {
    const bundle = readFileSync(file, 'utf8');
    checkImports(file, bundle);

    // Both builds should use literals for the encoding companion's limits.
    const lookup = /\b(?:ASCII|COUNT|LOOP)_LIMIT\b/.exec(bundle);
    if (lookup != null) {
        throw new Error(`${file.pathname} still reads ${lookup[0]}`);
    }

    // V8 keeps a module's source on its heap, at two bytes per character rather
    // than one if a single character is outside Latin-1.
    const wide = /[Ā-\u{10ffff}]/u.exec(bundle);

    if (wide != null) {
        const codePoint = wide[0].codePointAt(0)!.toString(16).toUpperCase();
        throw new Error(
            `${file.pathname} has U+${codePoint.padStart(4, '0')}, outside Latin-1, at ${wide.index}`
        );
    }

    // Missing the transform still reads and writes the right values, but
    // makes different types share a length load, constructor or method call.
    for (const name of [
        '#readScalar',
        'readArray',
        'setElements',
        '#setScalar',
        'addTypedArray',
        'setArray',
        'reserveBytes',
        'writeScalar',
        'readScalar',
        'store64'
    ]) {
        if (bundle.includes(`${name}(`)) {
            throw new Error(`${file.pathname} still contains ${name}()`);
        }
    }
}

/** V8's --max-inlined-bytecode-size, as Node's V8 sets it by default */
function inliningLimit(): number {
    const options = execFileSync(process.execPath, ['--v8-options'], {
        encoding: 'utf8'
    });
    const limit = /--max-inlined-bytecode-size=(\d+)/.exec(options);

    if (limit == null) {
        throw new Error("V8 doesn't list --max-inlined-bytecode-size");
    }

    return Number(limit[1]);
}

/** The length of the bytecode that V8 compiles for the bundle's `name` */
function bytecodeLength(file: URL, name: string): number {
    const output = execFileSync(
        process.execPath,
        [
            '--print-bytecode',
            `--print-bytecode-filter=${name}`,
            '--input-type=module',
            '--eval',
            BUILD_TABLE,
            file.href
        ],
        { encoding: 'utf8' }
    );
    const length = /^Bytecode length: (\d+)$/m.exec(output);

    if (length == null) {
        throw new Error(`V8 compiled no function ${name} of the bundle`);
    }

    return Number(length[1]);
}
