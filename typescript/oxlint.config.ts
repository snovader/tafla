import oxlint from '@snovader/oxc-config/oxlint';
import hypotes from '@snovader/oxc-config/oxlint/hypotes';
import { defineConfig } from 'oxlint';

export default defineConfig({
    extends: [oxlint, hypotes],
    ignorePatterns: ['.cache', 'core/.bundle', '.yarn', '**/dist'],
    rules: {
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
        // `/* @__PURE__ */` annotation that tafla-gen writes inline before
        // the calls that create a message's layout and freeze an enum's
        // object, where bundlers expect it
        'eslint/no-inline-comments': [
            'error',
            { ignorePattern: String.raw`^\*\s*@type\s|^\s*[@#]__PURE__\s*$` }
        ]
    },
    overrides: [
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
