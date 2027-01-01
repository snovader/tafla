// Exercise the published Node entry and the portable build without a
// global Buffer. The strings suite also preloads this for other libraries.
if (!Reflect.deleteProperty(globalThis, 'Buffer')) {
    throw new Error('Could not remove the global Buffer');
}
