// Builds tafla-gen's WebAssembly module, as rust/gen/README.md describes, which needs Rust with
// the wasm32-unknown-unknown target, and copies it into the package. TAFLA_GEN_WASM names a
// module built elsewhere to copy instead, as the release workflow builds one for every package
// of tafla-gen.

import { execFileSync } from 'node:child_process';
import { copyFileSync } from 'node:fs';

const rust = new URL('../../rust/', import.meta.url);
const destination = new URL('tafla_gen.wasm', import.meta.url);

function buildModule(): URL {
    execFileSync(
        'cargo',
        [
            'build',
            '-p',
            'tafla-gen',
            '--lib',
            '--target',
            'wasm32-unknown-unknown',
            '--profile',
            'wasm'
        ],
        { cwd: rust, stdio: 'inherit' }
    );
    return new URL('target/wasm32-unknown-unknown/wasm/tafla_gen.wasm', rust);
}

// An empty TAFLA_GEN_WASM, as a workflow sets from an expression without a value, names none
function moduleToCopy(): string | URL {
    const prebuilt = process.env.TAFLA_GEN_WASM;
    if (prebuilt) {
        return prebuilt;
    }
    return buildModule();
}

copyFileSync(moduleToCopy(), destination);
