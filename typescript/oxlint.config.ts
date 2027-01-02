import { builtinModules } from 'node:module';
import oxlint from '@snovader/oxc-config/oxlint';
import hypotes from '@snovader/oxc-config/oxlint/hypotes';
import { defineConfig, type OxlintConfig } from 'oxlint';

// The shared runtime imports local modules and lets the package choose
// each companion. A relative path would bypass that choice.
const portableImports = {
    group: ['*', '!./**', '!#platform/*', '*.node.*', '*.isomorphic.*'],
    caseSensitive: true,
    message: 'Use local modules and select companions through #platform/.'
};

const nodeImports = {
    group: ['*', '!./**', '*.isomorphic.*'],
    caseSensitive: true,
    message: 'Import only shared or Node modules in a Node companion.'
};

const bufferImports = {
    group: ['*', '!node:buffer'],
    caseSensitive: true,
    message: 'Import only node:buffer in buffer.node.ts.'
};

// no-restricted-imports misses import(`node:buffer`). no-nodejs-modules
// checks it too, and takes the modules to allow. The shared configuration
// requires the node: prefix.
const otherBuiltins = builtinModules
    .map(name => (name.startsWith('node:') ? name : `node:${name}`))
    .filter(name => name !== 'node:buffer');

const nodeGlobals = [
    'Buffer',
    'process',
    'global',
    'require',
    'module',
    'exports',
    '__dirname',
    '__filename',
    'setImmediate',
    'clearImmediate',
    'gc'
];

// no-restricted-globals misses destructuring, such as
// `const { process } = globalThis`. Check the properties separately.
function restrictGlobals(globals: string[]): OxlintConfig['rules'] {
    const properties = ['globalThis', 'global', 'self', 'window'].flatMap(
        object => globals.map(property => ({ object, property }))
    );

    return {
        'eslint/no-restricted-globals': ['error', ...globals],
        'eslint/no-restricted-properties': ['error', ...properties]
    };
}

export default defineConfig<OxlintConfig>({
    extends: [oxlint, hypotes],
    ignorePatterns: ['.cache', 'core/.bundle', '.yarn', '**/dist'],
    rules: {
        // Even code that needs a Node Buffer must import it.
        ...restrictGlobals(['Buffer']),
        'typescript/no-restricted-types': [
            'error',
            { types: { 'globalThis.Buffer': true } }
        ],
        // `.slice()`, which copies a typed array
        'unicorn/prefer-spread': 'off',
        // Escapes of code units in lower case, as JSON writes them
        'unicorn/escape-case': 'off',
        // The readonly arrays that the runtime's and the generated code's
        // methods take and never change, and the runtime's lookup tables,
        // which AGENTS.md allows besides class fields and exported constants
        'snovader/no-readonly-types': 'off',
        // A class's own fields are `declare private _name`, since V8 holds
        // a `#name` field, which is defined before it's assigned, as mutable
        // and of any type
        'eslint/no-underscore-dangle': ['error', { allowAfterThis: true }],
        // The shared base's, which allows a JSDoc cast inline, and the
        // `/* @__PURE__ */` annotation that goes just before a call or
        // constructor in the runtime and generated code
        'eslint/no-inline-comments': [
            'error',
            { ignorePattern: String.raw`^\*\s*@type\s|^\s*[@#]__PURE__\s*$` }
        ]
    },
    overrides: [
        {
            // The excluded files can import both the value and the type.
            files: ['**/*'],
            excludeFiles: [
                'core/source/buffer.node.ts',
                'core/test/**',
                'gen/test/**',
                'benchmarks/**'
            ],
            rules: {
                'import/no-nodejs-modules': ['error', { allow: otherBuiltins }],
                'typescript/no-restricted-types': [
                    'error',
                    { types: { Buffer: true, 'globalThis.Buffer': true } }
                ]
            }
        },
        {
            files: ['core/source/**/*.ts'],
            rules: {
                'import/no-nodejs-modules': ['error', { allow: [] }],
                'eslint/no-restricted-imports': [
                    'error',
                    { patterns: [portableImports] }
                ],
                ...restrictGlobals(nodeGlobals)
            }
        },
        {
            files: ['core/source/**/*.node.ts'],
            rules: {
                'eslint/no-restricted-imports': [
                    'error',
                    { patterns: [nodeImports] }
                ]
            }
        },
        {
            files: ['core/source/buffer.node.ts'],
            rules: {
                'import/no-nodejs-modules': [
                    'error',
                    { allow: ['node:buffer'] }
                ],
                'eslint/no-restricted-imports': [
                    'error',
                    { patterns: [bufferImports] }
                ]
            }
        },
        {
            // Written by hand in the shape that flatc generates
            files: [
                'benchmarks/comparison/generated/flatbuffers.ts',
                'benchmarks/strings/generated/flatbuffers.ts'
            ],
            rules: {
                'eslint/no-underscore-dangle': 'off',
                'typescript/no-unnecessary-type-assertion': 'off',
                'typescript/prefer-nullish-coalescing': 'off',
                'typescript/prefer-return-this-type': 'off',
                'unicorn/no-zero-fractions': 'off',
                'unicorn/prefer-bigint-literals': 'off'
            }
        }
    ]
});
