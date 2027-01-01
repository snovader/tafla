// The package's one module, which rolldown bundles: everything that its
// entries, `tafla` and `tafla/generated`, export. The entries are built as
// files that only re-export their names from it, as `rolldown.config.ts`
// describes. It's also the module to copy as a vendored runtime, which
// `tafla-gen --runtime` names, since generated code then imports both
// entries' names from that one module.
export * from './index.ts';
export * from './generated.ts';
