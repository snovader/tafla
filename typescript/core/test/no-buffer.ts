// Removes Node's `Buffer` before the package loads, so that the tests run
// tafla as a browser does, where it writes and counts every string with its
// own loops and `TextEncoder`. `yarn test` preloads it for a second run.
delete (globalThis as { Buffer?: unknown }).Buffer;
