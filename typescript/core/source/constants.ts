export const SIZEOF_8 = 1;
export const SIZEOF_16 = 2;
export const SIZEOF_32 = 4;
export const SIZEOF_64 = 8;

// Mark the whole test as pure. A bundler can drop an unused constructor
// but keeps the property reads of its result, here .buffer and [0].
export const IS_LITTLE_ENDIAN = /* @__PURE__ */ (() =>
    new Uint16Array(new Uint8Array([1, 0]).buffer)[0] === 1)();
