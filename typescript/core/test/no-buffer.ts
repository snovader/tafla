// bundle.ts --portable selects tafla's browser build. Remove Node's global
// Buffer too, for the tests and the other libraries in the strings suite.
delete (globalThis as { Buffer?: unknown }).Buffer;
