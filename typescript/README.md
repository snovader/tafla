# tafla for TypeScript

`core/` holds `tafla`, the runtime. Its tests also generate the repository's
conformance suite. `benchmarks/` times it, and compares it with other libraries;
its README describes how. `gen/` holds `@tafla/gen`, the npm package of
tafla-gen, the schema compiler in `rust/gen`, whose WebAssembly module it runs.

## Development

This is a Yarn project with its release in `.yarn/releases`, so `yarn` runs the
pinned version from here. Run the commands below from this directory. Yarn
installs a version of a package only a day after it's published, except of
`@snovader/*`, `hypotes` and `rolldown-plugin-inline-functions`, which
`.yarnrc.yml` approves with `npmPreapprovedPackages`.

```sh
yarn install
yarn format:check
yarn lint:check
yarn typecheck
yarn test
```

`yarn test:bun` runs the bundled runtime tests on Bun. It also needs Node to
build the bundles. Run it separately from `yarn test` since the commands share
`core/.bundle`.

`yarn test:gen` builds `@tafla/gen` and runs its tests against the build, as its
users run it. It builds the generator's module with cargo, so it needs Rust with
the `wasm32-unknown-unknown` target, which the other commands don't:
`yarn typecheck` checks the package's source without the module.

`yarn format:write` and `yarn lint:write` fix what they can.
`TAFLA_LARGE_BUFFER_TESTS=1 yarn test` also runs the tests that allocate buffers
of more than 4 GiB, which are skipped by default. `yarn test:watch` runs the
tests again as their files and the package's source change.
`yarn conformance:generate` regenerates the conformance suite at the root of the
repository from `core/test/conformance/cases.ts`, and the tables of the
generated code in its `generated` directory from
`core/test/generated/shapes-cases.ts`.

The configurations of oxfmt, oxlint and TypeScript extend the shared ones of
[`@snovader/oxc-config`](https://github.com/snovader/tooling/tree/main/packages/oxc-config)
and
[`@snovader/tsconfig`](https://github.com/snovader/tooling/tree/main/packages/tsconfig),
which need Node 26 to load oxfmt's and oxlint's. `oxfmt.config.ts` adds the
paths that oxfmt ignores and the name `tafla`, which sorts after the other
packages. `oxlint.config.ts` restricts imports and globals in the runtime and
allows its `this._name` fields and inline `/* @__PURE__ */` annotations.
`AGENTS.md` lists the local rule exceptions, including those for the FlatBuffers
codec written in the shape that flatc generates. The shared base allows the
idioms that `AGENTS.md` lists, such as `== null` and truthiness checks of
nullable values, and reports a disable directive that suppresses nothing. Files
are named in kebab-case, as the shared rule checks, and as tafla-gen names the
modules that it generates. `tsconfig.base.json`, `tsconfig.node.json` and
`tsconfig.isomorphic.json` extend the presets of the same names, with the
composite preset for `tsrs -b`, and add the `tafla-source` condition; every
project here extends one of them. tsrs, a Rust port of TypeScript 7, checks them
in its fast mode for `yarn typecheck`, and runs oxlint's type-aware rules. The
packages' builds still compile their declarations with tsc.

`core/test/generated` holds the TypeScript that tafla-gen generates from the
example schemas in `schemas/`, in a directory of each schema, and the JavaScript
of `all_types`, `presence` and `shapes`, and the tests that run them, of the
JavaScript through its JSDoc types. They're the generator's golden files, which
`rust/gen/README.md` describes: rewrite them with the generator rather than by
hand. The JavaScript of the other schemas is their TypeScript without the types:
`gen/test/javascript.test.ts` checks that for every example schema, by the
program that each parses to, but not the JSDoc of the JavaScript that isn't
kept, which nothing type-checks.

The runtime tests use `node:test` through
[hypotes](https://github.com/snovader/hypotes), which declares them with
Vitest's API and asserts with Vitest's matchers. Tests import `describe`, `it`,
`expect` and `vi` from `hypotes`, as they would from `vitest`, and `fc` and
`it`, with `it.prop()`, from `hypotes/fast-check`, as they would from
`@fast-check/vitest`. oxlint's rules for Vitest see only what is imported from
`vitest`, so the rules of `hypotes/oxlint` lint these tests, such as that each
test asserts. CI tests both bundles on Node 24.13.1, the latest 24.x and 26.x,
and the latest stable Bun. `bun test` provides the `node:test` API that hypotes
uses for these tests.

Node runs this project's TypeScript through the hook of
[`@snovader/node-hooks`](https://github.com/snovader/tooling/tree/main/packages/node-hooks),
which strips the types with oxc. The scripts pass
`--no-strip-types --import @snovader/node-hooks/register` to Node for
`bundle.ts` and for the tests and benchmarks that Node runs. Bun loads the
TypeScript tests directly. Pass the same flags to run a `.ts` file by hand with
Node. Node's own stripping of a module larger than about 1.2–1.7 KB detaches an
`ArrayBuffer`, and V8's optimized code then checks every access to a typed array
for a detached buffer, for the rest of the process. Use Node 24.13.1 or later on
the 24.x line, or Node 26 or later. These versions support calling
`Buffer.prototype.write` on a plain `Uint8Array`.

## Source and build

Within this project, the `tafla-source` condition resolves `tafla` and its `#`
imports to its TypeScript source: the TypeScript configs set it in
`customConditions`, and the generators of the conformance suite pass it to Node.
Without it, as for the package's users, they resolve to the build in `dist`.

The private imports `#platform/encoding` and `#platform/string-scratch` select
the `.node.ts` companions in Node and the `.isomorphic.ts` companions elsewhere.
`buffer.node.ts` imports `Buffer` from `node:buffer` and assigns the constructor
to one local constant, `NodeBuffer`. With that constant V8 inlines
`Buffer.prototype.write` and `copy`. Using the live import at each call took
25–32% longer to write 16 strings of 64 ASCII characters into an exact fit on
Node 24, 26 and 27. Rolldown can drop the constant and the import for readers.
Both encoding companions use `text-encoder.ts` for the long-string counter and
writes with `TextEncoder`. Each companion sets its own limits for counting and
writing. TypeScript resolves `#platform/` to the isomorphic signatures through
the `types` condition.

`core/tsconfig.json` checks the shared and portable source with the WebWorker
library. `core/tsconfig.node.json` checks the Node companions with `@types/node`
and references the portable project. Its compile-only `core/companions.ts`
checks that each pair has the same exports and compatible signatures in both
directions, allowing the numeric limits to differ. Both projects run under
`yarn typecheck` and oxlint's type-aware rules. Shared code selects companions
through `#platform/`. Oxlint rejects Node globals in the runtime. Its only
built-in import is `node:buffer` in `core/source/buffer.node.ts`. Consumers need
no Node types.

Oxlint forbids the global `Buffer` throughout the workspace, including through
`globalThis`. Tests and benchmarks use `Uint8Array`, `TextEncoder` and
`TextDecoder` where they suffice. When they need Node-specific behavior, such as
the way `Buffer.slice()` shares bytes, they import `Buffer` directly from
`node:buffer`.

Tests and benchmarks import the package bundled, as it's published. `bundle.ts`
bundles it into `core/.bundle`, which the `tafla-bundle` condition resolves,
runs a command, and removes the bundle. It builds for Node by default.
`yarn test` and `yarn test:bun` each run the tests once with that build and
again with `bundle.ts --portable`. The second run and
`yarn bench:strings:no-buffer` preload `core/test/no-buffer.ts` to remove the
global `Buffer`.

The big-endian tests run on the source in Node only. They mock
`source/constants.ts`, which is part of the bundle once built. `vi.mock()` needs
the preload `hypotes/register`, which that process and `yarn test:watch` import
after `@snovader/node-hooks`. Node runs the hook registered last first, and the
TypeScript hook ends the chain, so hypotes' hook hoists the mocks in the
JavaScript that oxc writes. `yarn test:watch` runs every test of the source,
each file in a process of its own, as nothing bundles the package again when it
changes.

`yarn workspace tafla build` bundles `source/runtime.ts` with rolldown for each
platform. In `dist`, the portable entries `index.js` and `generated.js`
re-export their names from `runtime.js`. In Node, `tafla` and `tafla/generated`
resolve to `index.node.js` and `generated.node.js`, which both re-export their
names from `runtime.node.js`. Both builds use the declarations that tsc emits
from the portable project. `core/prune-declarations.ts` asks TypeScript which
declarations the published entries reach and removes the rest.

In one module, the package's functions and classes are local, and rolldown
writes the value of each constant, such as `SIZEOF_64`, where it's used. V8
loads an imported binding from its module at every use, even in optimized code.
The bundle keeps the `@__PURE__` annotations so a consumer's bundler can drop
unused initializers. The declarations keep the JSDoc. The inline-functions
plugin specializes `readArray`, `addTypedArray` and `setArray` from the reader
and writer modules at each typed call in `read-arrays.ts` and `write-arrays.ts`.
The package check verifies that these cross-module calls disappear from the
build. `stripInternal` in `core/tsconfig.dist.json` leaves out members marked
`@internal`, which only the package's modules call. `yarn package:check` checks
both runtimes for characters outside Latin-1. V8 keeps a module's source on its
heap, at two bytes per character if one is outside Latin-1.
`core/rolldown.config.ts` configures the bundle. Packing the package builds it
first. The package holds only `dist`, so its `publishConfig` replaces `exports`
and `imports` with copies that omit the workspace conditions and source paths.
Pack and publish it with Yarn, since npm doesn't apply them.
`yarn package:check` loads the Node entry and reads back a table with the global
`Buffer` removed. It checks that the Node runtime imports only `Buffer` from
`node:buffer` and that the portable runtime has no imports or references to
`Buffer`. In both builds `writeField()`, `#writeFields()` and
`encodeIntoOutOfLine()` must take more bytecode than V8's limit for inlining,
460 bytes, so that V8 compiles each on its own.

`yarn package:check` then bundles the TypeScript and JavaScript that tafla-gen
generates from `schemas/shapes.tafla` with the build, as a consumer's bundler
does, with `core/test/consumer/generated.ts`. `core/test/consumer/consumer.ts`
makes the consumer: a package of its own, outside tafla's, whose `tafla` is the
build in `dist`, which each bundle must hold. The check runs a round trip for
`Sample`, `Point` and `Document`. It also reads the conformance suite's tables
with `readPoint` and `readDocument` on their own, and tests `readItemList`, the
`ItemList` view and both together. Each bundle must leave out the enums and stay
below its share of a bundle of every export. The reader-only bundles must also
leave out the string encoder. The check repeats the round trips without
`@__PURE__` annotations, which can retain otherwise unused layouts, and prints
the bundles' sizes, minified and compressed with gzip.

Last, `core/test/consumer/runtime.ts` bundles each build for its platform. It
takes `SIZEOF_8`, `readUint32`, `TableReader`, `TableWriter`, `TableBuilder` and
every export, each from an entry that only exports it, so that each bundle's
size is tafla's code alone. The script then calls each bundle's exports, and
checks the values they read, the bytes they write, against the build's, and the
errors they throw. Code that runs as the module loads stays in every consumer's
bundle, with all that it reaches, unless the bundler can tell that it's unused.
Mark such an initializer with `/* @__PURE__ */`, wrapped in a function if it
reads a property, and let nothing that only a writer calls run then. The bundle
of `SIZEOF_8`, a constant, may take at most 0.1% of every export's, which an
initializer that Rolldown keeps exceeds. The script also checks that
`readUint32`'s bundle takes at most 4% of every export's and caps the shares of
`TableReader` and `TableWriter` with and without the string functions. The
limits in `core/test/consumer/runtime.ts` catch bulk operations retained by a
scalar-only caller. Scalar and reader bundles must also drop `node:buffer`. It
bundles the reader, sizer and writer with and without the exports of
`tafla/generated`, and checks that the classes alone leave those functions out,
and that the functions write and read a nested table of another offset type. It
bundles every export again with the properties whose names start with `_`
renamed, as a consumer's minifier may rename them, and runs the same checks.
Every read and write of those fields must use the same property access, as
`writer._bytes`, so that it's renamed alike: a name in brackets, as
`writer['_bytes']`, keeps its name, and reads undefined. The check of the string
scratch writes a vector changed after the sizer encoded it, which only a writer
that copies the sizer's vectors writes as the sizer encoded it.

### Inlining scalar and array operations

The build inlines the helpers marked `/* @inline */` into the functions that
forward to them, with
[rolldown-plugin-inline-functions](https://github.com/snovader/rolldown-plugin-inline-functions),
before Rolldown strips types and inlines constants. Its README describes what a
helper and its callers may look like, and the build fails for a marked helper
that it can't inline.

Each numeric setter in `TableBuilder` records its field directly, with each
array setter reading the length of its own inputs. Each numeric setter in
`TableWriter` calls its scalar store or array element writer directly. The
standalone scalar writes in `utils.ts` also call their stores directly and
retain the separate bounds check for 64-bit writes.

The standalone reads of 8, 16, 32 and 64 bits in `utils.ts` each check their own
range and call their load directly, and the other widths' reads go through them.
The three 64-bit reads share the one that loads both words, and each calls its
own `DataView` method, as do the 64-bit stores and the scalar getters in
`TableReader`. The multibyte array getters and element writers each have their
own typed array constructor calls, even in a program that reads and writes many
types. The big-endian tests run the same helpers from source without the
transform. `yarn package:check` checks that the bundle contains none of the
helpers.

The build turns off the plugin's `checkInitialized` and `checkReceiver`, so a
copy reads an imported constant, such as `SIZEOF_16`, where it's used, and
doesn't check its receiver, as code written in its caller wouldn't. The bundle
is then what it was with each copy written by hand.
