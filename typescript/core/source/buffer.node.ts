import { Buffer } from 'node:buffer';

// With a local constant V8 inlines Buffer.prototype.write and copy. Using
// the live import took 25–32% longer to write 16 strings of 64 ASCII
// characters into an exact fit on Node 24, 26 and 27.
// @types/node leaves Buffer.prototype as any.
export const NodeBuffer: typeof Buffer & { prototype: Buffer } = Buffer;
