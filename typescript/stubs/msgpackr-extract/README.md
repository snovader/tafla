# msgpackr-extract, not installed

`package.json` resolves msgpackr's optional dependency `msgpackr-extract` to
this directory, so that Yarn installs neither it nor node-gyp, which Yarn adds
to a package that has a `binding.gyp`, and node-gyp's own dependencies.

The benchmarks import msgpackr's plain JavaScript entry points, `msgpackr/pack`
and `msgpackr/unpack`, which never load its native string extractor. This
directory has no entry point, so msgpackr's root, which tries to load the
extractor, goes without it too, as it does on a platform that the extractor
isn't built for.
