import { Buffer } from 'node:buffer';

// A bundler keeps property reads for their possible side effects, even
// Buffer.prototype in an unused call. Mark each read as pure so a reader
// can drop node:buffer altogether. @types/node leaves the prototype as any.
const prototype = /* @__PURE__ */ Reflect.get(Buffer, 'prototype') as Buffer;

export const bufferByteLength = /* @__PURE__ */ Reflect.get(
    Buffer,
    'byteLength'
);
export const bufferCopy = /* @__PURE__ */ Reflect.get(prototype, 'copy');

// Function.call takes the last overload of Buffer.write, which requires
// a length. Select the overload that writes from an offset to the end.
type WriteUtf8 = (this: Uint8Array, value: string, offset: number) => number;
export const bufferWrite: WriteUtf8 = /* @__PURE__ */ Reflect.get(
    prototype,
    'write'
);
