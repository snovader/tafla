// Removes Node's `Buffer` before the package loads, so that tafla runs as in a
// browser, where it writes and counts every string with its own loops and
// `TextEncoder`. `yarn test` preloads it for a second run of the tests, and
// `yarn bench:strings:no-buffer` for the strings suite, whose other libraries
// then run without `Buffer` too.
delete (globalThis as { Buffer?: unknown }).Buffer;
