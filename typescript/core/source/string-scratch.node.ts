import { NodeBuffer } from './buffer.node.ts';

// V8 keeps up to 64 bytes on its heap until native code asks for them.
// Keep the loop for those targets to avoid allocating a backing store.
export const MIN_COPY_TARGET_BYTES = 65;

export function copyRange(
    source: Uint8Array,
    start: number,
    end: number,
    target: Uint8Array,
    position: number
): void {
    NodeBuffer.prototype.copy.call(source, target, position, start, end);
}
