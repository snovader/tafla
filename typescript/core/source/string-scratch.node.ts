import { Buffer } from 'node:buffer';
import { copyRange as copyWithSet } from './string-scratch.isomorphic.ts';

const bufferCopy = /* @__PURE__ */ findBufferCopy();

/** Check that copy() accepts plain Uint8Arrays at both ends. */
function findBufferCopy(): Buffer['copy'] | undefined {
    const { copy } = Buffer.prototype as { copy: Buffer['copy'] };

    try {
        const target = new Uint8Array(4);
        const copied = copy.call(Uint8Array.of(1, 2, 3, 4), target, 1, 1, 3);
        const valid =
            copied === 2 &&
            target[0] === 0 &&
            target[1] === 2 &&
            target[2] === 3 &&
            target[3] === 0;

        return valid ? copy : undefined;
    } catch {
        return undefined;
    }
}

// V8 keeps up to 64 bytes on its heap until native code asks for them.
// Keep the loop for those targets to avoid allocating a backing store.
export const MIN_COPY_TARGET_BYTES = bufferCopy === undefined ? 0 : 65;

export function copyRange(
    source: Uint8Array,
    start: number,
    end: number,
    target: Uint8Array,
    position: number
): void {
    if (bufferCopy === undefined) {
        copyWithSet(source, start, end, target, position);
    } else {
        bufferCopy.call(source, target, position, start, end);
    }
}
