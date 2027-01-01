// Node exposes Buffer through a getter. Read it once, outside the string
// loops. A bundler can drop the whole lookup for a reader-only consumer.
export const NodeBuffer = /* @__PURE__ */ (() => Buffer)();

// @types/node leaves Buffer.prototype as any.
export const bufferPrototype = /* @__PURE__ */ (() =>
    NodeBuffer.prototype as Buffer)();
