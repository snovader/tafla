// Checks the generator's WebAssembly module: it has no imports, so it runs
// with an empty import object, and its `tafla_compile` export generates the
// golden files of every example schema and renders the errors of every
// invalid schema in tests/diagnostics, as the native library does. Its
// `tafla_command` and `tafla_generate` exports run the command for a host
// that reads the schemas and writes the files, as tests/cli.rs checks of the
// native command.
//
// node gen/tests/wasm/check.mjs <tafla_gen.wasm>

import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const TESTS = fileURLToPath(new URL('..', import.meta.url));
const REPOSITORY = join(TESTS, '..', '..', '..');
const SCHEMAS = join(REPOSITORY, 'schemas');
const DIAGNOSTICS = join(TESTS, 'diagnostics');

/**
 * Where each target's golden files lie: a directory of each example schema
 * under `root`, and `subdirectory` of it when targets share the root, and
 * the schemas whose code the target keeps, when it keeps only some, as
 * `GOLDEN_ROOTS` in tests/common/mod.rs lists them
 *
 * @type {Record<string, { root: string, subdirectory?: string, schemas?: string[] }>}
 */
const GOLDEN_ROOTS = {
    typescript: {
        root: 'typescript/core/test/generated',
        subdirectory: 'typescript'
    },
    javascript: {
        root: 'typescript/core/test/generated',
        subdirectory: 'javascript',
        schemas: ['all_types', 'presence', 'shapes']
    },
    python: { root: 'python/core/tests/generated' },
    java: {
        root: 'java/core/src/test/java/io/github/snovader/tafla/test/generated'
    },
    rust: { root: 'rust/gen/tests/golden', subdirectory: 'rust' },
    go: { root: 'go/tests/generated' },
    cpp: { root: 'cpp/tests/generated' },
    swift: { root: 'swift/Tests/Generated' },
    csharp: { root: 'csharp/tests/Tafla.Generated' }
};

/** The Java test module's package of the classes of each example schema */
const JAVA_PACKAGE = 'io.github.snovader.tafla.test.generated';

/**
 * The golden files of a schema's code for a target: their directory, the
 * Java package that the generator takes, or empty for the default, and the
 * directory of the generated paths that the directory stands for
 *
 * @param {string} schema
 * @param {string} target
 * @returns {{ directory: string, packageName: string, prefix: string }}
 */
function goldenOf(schema, target) {
    const { root, subdirectory = '' } = GOLDEN_ROOTS[target];
    const directory = join(REPOSITORY, root, schema, subdirectory);

    if (target !== 'java') {
        return { directory, packageName: '', prefix: '' };
    }

    const packageName = `${JAVA_PACKAGE}.${schema}`;
    return {
        directory,
        packageName,
        prefix: `${packageName.replaceAll('.', '/')}/`
    };
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * Calls one of the module's operations: a request in memory from
 * `tafla_alloc`, and a response that starts with its own length and a
 * status, which `tafla_free` frees once `read` has read it.
 *
 * @template Result
 * @param {WebAssembly.Instance} instance
 * @param {'tafla_compile' | 'tafla_command' | 'tafla_generate'} operation
 * @param {Array<number | string | Uint8Array>} parts the request's `u32`
 * counts, and its strings, of which bytes needn't be UTF-8
 * @param {(status: number, response: { count: () => number, string: () => string }) => Result} read
 * @returns {Result}
 */
function send(instance, operation, parts, read) {
    const { memory, tafla_alloc, tafla_free } = instance.exports;
    const encoded = parts.map(part =>
        typeof part === 'string' ? encoder.encode(part) : part
    );
    const length = encoded.reduce(
        (sum, part) => sum + 4 + (typeof part === 'number' ? 0 : part.length),
        0
    );

    const request = tafla_alloc(length);
    // Allocating may grow the memory, which detaches earlier views of it
    let view = new DataView(memory.buffer);
    let offset = request;
    for (const part of encoded) {
        if (typeof part === 'number') {
            view.setUint32(offset, part, true);
            offset += 4;
        } else {
            view.setUint32(offset, part.length, true);
            new Uint8Array(memory.buffer, offset + 4, part.length).set(part);
            offset += 4 + part.length;
        }
    }

    const response = instance.exports[operation](request, length);
    view = new DataView(memory.buffer);
    const responseLength = view.getUint32(response, true);
    const status = view.getUint32(response + 4, true);
    offset = response + 8;
    const count = () => {
        const value = view.getUint32(offset, true);
        offset += 4;
        return value;
    };
    const string = () => {
        const byteLength = count();
        const bytes = new Uint8Array(memory.buffer, offset, byteLength);
        offset += byteLength;
        return decoder.decode(bytes);
    };

    try {
        return read(status, { count, string });
    } finally {
        tafla_free(response, responseLength);
    }
}

/**
 * @param {{ count: () => number, string: () => string }} response
 * @returns {Map<string, string>} a count of files, by their paths
 */
function readFiles(response) {
    const files = new Map();
    const count = response.count();
    for (let i = 0; i < count; i++) {
        const path = response.string();
        files.set(path, response.string());
    }
    return files;
}

/**
 * Compiles through `tafla_compile`, whose request is five strings
 *
 * @param {WebAssembly.Instance} instance
 * @param {string[]} strings
 * @returns {{ status: number, files?: Map<string, string>, errors?: string }}
 */
function call(instance, strings) {
    return send(instance, 'tafla_compile', strings, (status, response) =>
        status === 0
            ? { status, files: readFiles(response) }
            : { status, errors: response.string() }
    );
}

/**
 * The response of a command that's over
 *
 * @param {{ count: () => number, string: () => string }} response
 */
function readOutput(response) {
    return {
        code: response.count(),
        stdout: response.string(),
        stderr: response.string()
    };
}

/**
 * Parses the command's arguments through `tafla_command`
 *
 * @param {WebAssembly.Instance} instance
 * @param {string[]} commandArguments
 */
function command(instance, commandArguments) {
    return send(
        instance,
        'tafla_command',
        commandArguments,
        (status, response) => {
            if (status !== 0) {
                return { status, ...readOutput(response) };
            }

            const out = response.string();
            const schemas = Array.from(
                { length: response.count() },
                response.string
            );
            return { status, out, schemas };
        }
    );
}

/**
 * Generates through `tafla_generate` from the schemas that a host read
 *
 * @param {WebAssembly.Instance} instance
 * @param {string[]} commandArguments
 * @param {Array<Uint8Array | string | { error: string }>} sources each
 * schema's bytes or source, or why it can't be read
 */
function generate(instance, commandArguments, sources) {
    const parts = [commandArguments.length, ...commandArguments];
    for (const source of sources) {
        if (typeof source === 'object' && 'error' in source) {
            parts.push(1, source.error);
        } else {
            parts.push(0, source);
        }
    }

    return send(instance, 'tafla_generate', parts, (status, response) => {
        if (status !== 0) {
            return { status, ...readOutput(response) };
        }

        const fileSets = Array.from({ length: response.count() }, () => [
            ...readFiles(response).keys()
        ]);
        const errors = Array.from(
            { length: response.count() },
            response.string
        );
        return { status, fileSets, errors };
    });
}

/**
 * @returns {Map<string, string>} every file under `directory`, by path, but
 * for Python's cache of the modules that its tests import
 */
function readTree(directory) {
    const files = new Map();
    if (!existsSync(directory)) {
        return files;
    }

    const visit = current => {
        for (const name of readdirSync(current).sort()) {
            const path = join(current, name);
            if (name === '__pycache__') {
                continue;
            }
            if (statSync(path).isDirectory()) {
                visit(path);
            } else {
                files.set(
                    relative(directory, path),
                    readFileSync(path, 'utf8')
                );
            }
        }
    };
    visit(directory);
    return files;
}

/** @returns {string[]} the names of the files in `directory` with `extension` */
function namesWith(directory, extension) {
    return readdirSync(directory)
        .filter(name => name.endsWith(extension))
        .map(name => name.slice(0, -extension.length))
        .sort();
}

const failures = [];
const fail = message => failures.push(message);

const wasm = readFileSync(process.argv[2]);
const module = new WebAssembly.Module(wasm);
const imports = WebAssembly.Module.imports(module);
if (imports.length > 0) {
    fail(`the module imports ${JSON.stringify(imports)}`);
}
const instance = new WebAssembly.Instance(module, {});

let compiles = 0;
for (const schema of namesWith(SCHEMAS, '.tafla')) {
    const source = readFileSync(join(SCHEMAS, `${schema}.tafla`), 'utf8');

    for (const [target, { schemas }] of Object.entries(GOLDEN_ROOTS)) {
        if (schemas !== undefined && !schemas.includes(schema)) {
            continue;
        }
        const fileName = `schemas/${schema}.tafla`;
        const { directory, packageName, prefix } = goldenOf(schema, target);
        const response = call(instance, [
            target,
            fileName,
            source,
            '',
            packageName
        ]);
        compiles++;
        if (response.status !== 0) {
            fail(`${fileName} for ${target}: ${response.errors}`);
            continue;
        }

        const golden = readTree(directory);
        const files = new Map(
            [...response.files].map(([path, contents]) => [
                path.startsWith(prefix) ? path.slice(prefix.length) : path,
                contents
            ])
        );
        const paths = [...files.keys()].sort();
        if (JSON.stringify(paths) !== JSON.stringify([...golden.keys()])) {
            fail(`${fileName} for ${target} generates ${paths.join(', ')}`);
            continue;
        }
        for (const [path, contents] of files) {
            if (contents !== golden.get(path)) {
                fail(`${fileName} for ${target}: ${path} differs`);
            }
        }
    }
}

for (const name of namesWith(DIAGNOSTICS, '.tafla')) {
    const fileName = `${name}.tafla`;
    const source = readFileSync(join(DIAGNOSTICS, fileName), 'utf8');
    const expected = readFileSync(join(DIAGNOSTICS, `${name}.stderr`), 'utf8');

    const response = call(instance, ['rust', fileName, source, '', '']);
    compiles++;
    if (response.status !== 1 || response.errors !== expected) {
        fail(`${fileName}: ${response.errors}`);
    }
}

/**
 * Tables nested in pairs, as `tables_in_pairs()` in tests/compile.rs
 * generates them: `T0` of a `uint64`, each table after it of two fields of
 * the one before, up to `T{last}`, of `20 × 2^last - 8` bytes, and a message
 * `Top` of fields of the types in `top`
 *
 * @param {number} last
 * @param {string[]} top
 * @returns {string}
 */
function tablesInPairs(last, top) {
    let source = 'table T0 { x: uint64; }\n';
    for (let index = 1; index <= last; index++) {
        const child = `T${index - 1}`;
        source += `table T${index} { a: ${child}; b: ${child}; }\n`;
    }
    const fields = top.map((fieldType, index) => `f${index}: ${fieldType};`);
    return `${source}message Top { ${fields.join(' ')} }\n`;
}

/**
 * The fields of a `Top` of `tablesInPairs()` up to `T26` whose tables end 4
 * bytes before `uint32` offsets address no more, where the count of a string
 * after them begins, as `tables_before_a_string_count()` in tests/compile.rs
 * lists them: only the count makes the message too long, and only the count
 * overflows a 32-bit `usize`
 */
const TABLES_BEFORE_A_STRING_COUNT = [
    ...[26, 26, 26, 23, 22, 19, 18, 15, 14, 11, 10, 7, 6, 3, 2, 1, 0, 0].map(
        index => `T${index}`
    ),
    'string'
];

/**
 * Finds one exported function in TypeScript or JavaScript. Check
 * `serializeTop()` on its own, since the fallback for a caller's buffer
 * can use a sizer of its own.
 *
 * @param {string} code
 * @param {string} name
 * @returns {string}
 */
function scriptFunction(code, name) {
    const start = code.indexOf(`export function ${name}(`);
    const end = code.indexOf('\n}', start);
    if (start < 0 || end < 0) {
        fail(`Missing exported function ${name}()`);
        return '';
    }

    return code.slice(start, end);
}

const SCRIPT_LAYOUT = {
    /** @param {string} code */
    whole: code =>
        scriptFunction(code, 'serializeTop').includes('newTableBytes('),
    size: '_SIZE = ',
    longest: 0xffffffff
};

/**
 * Whether a target's code writes `Top` whole, at positions that the
 * generator works out, what precedes the length of each nested table that
 * it writes whole, and the longest of those, as `written_whole()` and
 * `whole_table_lengths()` in tests/compile.rs check natively
 *
 * @type {Record<string, { whole: (code: string, fields: number) => boolean, size?: string, longest: number }>}
 */
const LAYING_OUT = {
    typescript: SCRIPT_LAYOUT,
    javascript: SCRIPT_LAYOUT,
    rust: {
        whole: (code, fields) =>
            !code.includes(`TableSizer::new(${fields}, Top::LAYOUT)`),
        size: 'pub const SIZE: usize = ',
        longest: 8192
    },
    go: {
        whole: (code, fields) =>
            code.includes(
                `tafla.AppendTable(bytes, ${fields}, Top{}.layout(),`
            ),
        longest: 0x7fffffff
    },
    cpp: {
        whole: (code, fields) =>
            !code.includes(
                `::tafla::TableSizer sizer_(${fields}, Top::LAYOUT)`
            ),
        size: 'static constexpr std::size_t SIZE = ',
        longest: 0xffffffff
    },
    csharp: {
        whole: (code, fields) =>
            code.includes(
                `TableWriter.CreateTableBytes(${fields}, Top.TableLayout,`
            ),
        size: 'which hold its ',
        longest: 0x7fffffff
    }
};

/** The most room that C#'s `BufferWriterTable` asks a buffer writer for, its `MaxRoom` */
const BUFFER_WRITER_MAX_ROOM = 0x7fffffc7;

/**
 * Checks that generated C#'s `SerializeTo()` of a `Top` of `tablesInPairs()`
 * writes it into new bytes when its room is more than an array's, as native
 * generation does, rather than asking a buffer writer for a room that a
 * 32-bit `usize` wrapped: `Top` falls back to `Serialize()`, no room is a
 * constant that `BufferWriterTable.Get()` takes, and each table's
 * `MaxByteLength()` starts with at most one byte past `MaxRoom`
 *
 * @param {string} what
 * @param {string} code
 */
function checkBufferWriterRooms(what, code) {
    // Only a message has a SerializeTo()
    const serializeTo = code.slice(code.indexOf('public int SerializeTo('));
    if (
        !serializeTo.includes(
            'return global::Tafla.BufferWriterTable.Write(bufferWriter, Serialize());'
        )
    ) {
        fail(`${what}: SerializeTo() doesn't write Top into new bytes`);
    }
    if (/BufferWriterTable\.Get\(bufferWriter, \d/.test(code)) {
        fail(`${what}: SerializeTo() asks for a constant room`);
    }
    for (const [, room] of code.matchAll(
        /long MaxByteLength\(\) => (\d+)L/g
    )) {
        if (Number(room) > BUFFER_WRITER_MAX_ROOM + 1) {
            fail(`${what}: a MaxByteLength() of ${room}`);
        }
    }
}

/**
 * Checks that TypeScript's and JavaScript's `serializeTopInto()` for the
 * `Top` of `tablesInPairs()` counts its room for a forward write in full, as
 * native generation does, rather than in a 32-bit `usize` that wrapped, which
 * would write a message too long for its offsets: the fixed bytes that start
 * `Top`'s room are its offsets, its nested tables of fixed size, a string's
 * count and the 4 bytes that a forward write keeps spare. The room function
 * of each nested table too long to have a fixed size returns its length, as
 * `forward_rooms_count_tables_longer_than_a_32_bit_usize()` in
 * tests/compile.rs checks natively
 *
 * @param {string} what
 * @param {string} code
 * @param {string[]} top
 */
function checkForwardRooms(what, code, top) {
    const lengthOf = fieldType => 20 * 2 ** Number(fieldType.slice(1)) - 8;
    let fixed = 4 * top.length + 4;
    for (const fieldType of top) {
        if (fieldType === 'string') {
            fixed += 4;
        } else if (lengthOf(fieldType) <= 0xffffffff) {
            fixed += lengthOf(fieldType);
        }
    }

    const serializer = scriptFunction(code, 'serializeTopInto');
    const room = /(?:const|let) room = (\d+)/.exec(serializer);
    if (room === null || Number(room[1]) !== fixed) {
        fail(`${what}: a room of ${room?.[1]} rather than ${fixed}`);
    }

    // Each table too long to have a fixed size has its own room function.
    const unfixed = top.filter(fieldType => lengthOf(fieldType) > 0xffffffff);
    for (const table of new Set(unfixed)) {
        const body = scriptFunction(code, `room${table}`);
        const length = /return (\d+);/.exec(body)?.[1];
        if (Number(length) !== lengthOf(table)) {
            fail(
                `${what}: room${table}() returns ${length} rather than ${lengthOf(table)}`
            );
        }
    }
}

// T28 is longer than `uint32` offsets address, and four T26 are too, though
// each isn't, and other tables fit with a string's offset, but not with its
// count
for (const [last, top] of [
    [28, Array(1).fill('T28')],
    [26, Array(4).fill('T26')],
    [26, TABLES_BEFORE_A_STRING_COUNT]
]) {
    const source = tablesInPairs(last, top);
    const fields = top.length;

    for (const target of Object.keys(GOLDEN_ROOTS)) {
        const what = `Top of ${top.join(', ')} for ${target}`;
        // A module of its own, since a trap leaves one unusable
        let response;
        try {
            response = call(new WebAssembly.Instance(module, {}), [
                target,
                'pairs.tafla',
                source,
                '',
                ''
            ]);
        } catch (error) {
            fail(`${what}: ${error}`);
            continue;
        }
        compiles++;
        if (response.status !== 0) {
            fail(`${what}: ${response.errors}`);
            continue;
        }
        const layingOut = LAYING_OUT[target];
        if (layingOut === undefined) {
            continue;
        }

        const code = [...response.files.values()][0];
        if (target === 'csharp') {
            checkBufferWriterRooms(what, code);
        }
        if (target === 'typescript' || target === 'javascript') {
            checkForwardRooms(what, code, top);
        }
        if (layingOut.whole(code, fields)) {
            fail(`${what}: Top is written whole`);
        }
        if (layingOut.size !== undefined) {
            const lengths = code
                .split(layingOut.size)
                .slice(1)
                .map(rest =>
                    Number(/^[\d_]+/.exec(rest)[0].replaceAll('_', ''))
                );
            const expected = [];
            for (let index = 0; index <= last; index++) {
                const length = 20 * 2 ** index - 8;
                if (length > layingOut.longest) {
                    break;
                }
                expected.push(length);
            }
            expectEqual(
                `${what}: the nested tables' lengths`,
                lengths,
                expected
            );
        }
    }
}

const unknown = call(instance, ['cobol', 'point.tafla', '', '', '']);
if (
    unknown.status !== 1 ||
    !unknown.errors.startsWith('unknown target `cobol`: the targets are')
) {
    fail(`an unknown target: ${JSON.stringify(unknown)}`);
}

const invalidPackage = call(instance, [
    'java',
    'point.tafla',
    'message Point { x: uint8; }',
    '',
    '../generated'
]);
if (
    invalidPackage.status !== 1 ||
    !invalidPackage.errors.startsWith("`../generated` isn't a Java package")
) {
    fail(`an invalid package: ${JSON.stringify(invalidPackage)}`);
}

// Two strings rather than five
const malformed = call(instance, ['rust', 'point.tafla']);
if (malformed.status !== 1 || malformed.errors !== 'malformed request\n') {
    fail(`a malformed request: ${JSON.stringify(malformed)}`);
}

/**
 * Fails unless `actual` is `expected`, compared as JSON
 *
 * @param {string} what
 * @param {unknown} actual
 * @param {unknown} expected
 */
function expectEqual(what, actual, expected) {
    if (JSON.stringify(actual) !== JSON.stringify(expected)) {
        fail(`${what}: ${JSON.stringify(actual)}`);
    }
}

const POINT = 'message Point { x: uint8; }\n';
const USAGE =
    'usage: tafla-gen <typescript|javascript|python|java|rust|go|cpp|swift|csharp> <schema>... ' +
    '[--out <dir>] [--runtime <module>] [--package <package>]';

// The directory to write under and the schemas to read, each once
expectEqual(
    'the schemas of a command',
    command(instance, [
        '--out',
        'generated',
        'py',
        'a.tafla',
        'b.tafla',
        'a.tafla'
    ]),
    { status: 0, out: 'generated', schemas: ['a.tafla', 'b.tafla'] }
);
expectEqual('the default directory', command(instance, ['py', 'a.tafla']), {
    status: 0,
    out: '.',
    schemas: ['a.tafla']
});

const version = command(instance, ['rust', 'point.tafla', '--version']);
if (
    version.status !== 1 ||
    version.code !== 0 ||
    !/^tafla-gen \d+\.\d+\.\d+\n$/.test(version.stdout) ||
    version.stderr !== ''
) {
    fail(`the version: ${JSON.stringify(version)}`);
}
const help = command(instance, ['-h']);
if (help.code !== 0 || !help.stdout.includes(`\n${USAGE}\n`)) {
    fail(`the help: ${JSON.stringify(help)}`);
}

const usageError = {
    status: 1,
    code: 2,
    stdout: '',
    stderr: `error: no schema is given\n${USAGE}\nRun \`tafla-gen --help\` for more.\n`
};
expectEqual('wrong arguments', command(instance, ['rust']), usageError);
// The same answer where a host should have stopped at the first
expectEqual(
    'generating from wrong arguments',
    generate(instance, ['rust'], []),
    usageError
);

// A schema's files, another's errors, one that can't be read, one that isn't
// UTF-8 and two that write the same file, in the order of the command's
// errors
const generated = generate(
    instance,
    [
        'py',
        'pair.tafla',
        'bad.tafla',
        'missing.tafla',
        'latin.tafla',
        'a/point.tafla',
        'b/point.tafla'
    ],
    [
        'message Pair { a: uint8; }\n',
        'message Point { x: flaot64; }\n',
        { error: 'No such file' },
        new Uint8Array([0x2f, 0x2f, 0x20, 0xe9, 0x0a]),
        POINT,
        encoder.encode(POINT)
    ]
);
expectEqual('the files of a command', generated.fileSets, [['pair.py']]);
expectEqual(
    'the errors of a command',
    generated.errors?.map(error => error.split('\n')[0]),
    [
        'error: unknown type `flaot64`',
        'missing.tafla: No such file',
        "error: the schema isn't UTF-8",
        'a/point.tafla and b/point.tafla both write point.py'
    ]
);
if (generated.errors?.some(error => !error.endsWith('\n'))) {
    fail(`an error doesn't end its line: ${JSON.stringify(generated.errors)}`);
}

// A schema too few, a schema too many, and a source that's neither read nor
// failed
const malformedCommand = {
    status: 1,
    code: 2,
    stdout: '',
    stderr: 'malformed request\n'
};
for (const [what, sources] of [
    ['too few schemas', []],
    ['too many schemas', [POINT, POINT]]
]) {
    expectEqual(
        what,
        generate(instance, ['py', 'point.tafla'], sources),
        malformedCommand
    );
}
expectEqual(
    'an unknown kind of source',
    send(
        instance,
        'tafla_generate',
        [2, 'py', 'point.tafla', 2, POINT],
        (status, response) => ({
            status,
            ...readOutput(response)
        })
    ),
    malformedCommand
);
// A count of arguments beyond the request
expectEqual(
    'a count beyond the request',
    send(
        instance,
        'tafla_generate',
        [0xffffffff, 'py'],
        (status, response) => ({
            status,
            ...readOutput(response)
        })
    ),
    malformedCommand
);

if (failures.length > 0) {
    console.error(failures.join('\n'));
    process.exit(1);
}
console.log(
    `${wasm.length} bytes, no imports, ${compiles} compiles match the native output, and the command runs`
);
