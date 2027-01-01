# tafla for Python

`core/` holds `tafla`, the runtime, whose package and module share its name.
Its `native/` holds the native implementation of the classes that generated
code uses, a Rust crate that maturin builds into the module `tafla._native`
with PyO3, on the Rust runtime in `rust/core`.

`gen/` packages tafla-gen, the schema compiler in `rust/gen`, as the
distribution `tafla-gen` on PyPI, whose wheels hold the command built for
each platform. It has no Python, and isn't a member of this workspace; its
[README](gen/README.md) describes it.

`benchmarks/` compares tafla with FlatBuffers, protobuf, MessagePack and
`struct` in pyperf benchmarks, on the same workloads as the TypeScript
comparison. Its [README](benchmarks/README.md) describes them and has results.
It isn't published, and its libraries are its own dependencies, not
`tafla`'s.

## Development

This is a uv workspace. Run the commands below from this directory; `uv run`
creates the environment from `uv.lock` first, which builds the native module
with maturin, so it needs [rustup](https://rustup.rs). uv rebuilds it when its
sources or the Rust runtime's change, and puts it in `core/src/tafla`, which
Git ignores.

The module builds with a nightly Rust, which `core/rust-toolchain.toml` pins
by its date and rustup installs, and with the standard library's sources,
which `core/.cargo/config.toml` has Cargo build without the code that prints
backtraces. rustup and Cargo find the two files from the directory that they
run in, so run them from `core` or below, as the commands here and the
release's do. Dependabot moves the pin to the newest nightly once a month. To
move it sooner, change the date in `rust-toolchain.toml`. Either pull request
builds and tests the wheels for every platform. Merge it once they've passed:
`main` doesn't require them, so Dependabot's isn't auto-merged.

```sh
uv run ruff format --check
uv run ruff check
uv run ty check
uv run python -m unittest discover -s core/tests -t core
uv run python -m unittest discover -s benchmarks/tests -t benchmarks
```

On the free-threaded 3.14t and 3.15t, the tests skip reading arrays from
one buffer in several threads at once, and the pure-Python classes' strings
too, since those builds release a `memoryview` that threads slice at once:
[python/cpython#127716](https://github.com/python/cpython/issues/127716).

The tests run against the native classes, and again against the pure-Python
ones with `TAFLA_PUREPYTHON` set, which `tafla.IMPLEMENTATION` confirms. The
tests in `core/tests/test_implementations.py` compare the two directly, call
by call, whichever `tafla` uses, within the contract that its docstring
states:

```sh
TAFLA_PUREPYTHON=1 uv run python -m unittest discover -s core/tests -t core
TAFLA_PUREPYTHON=1 uv run python -m unittest discover -s benchmarks/tests -t benchmarks
```

The native crate has Rust's checks of its own, run from `core/native`, where
`PYO3_PYTHON` names the Python that `cargo test` links its tests with:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --all-features -- -D warnings
PYO3_PYTHON=python3.14 cargo test --all-features
```

Its feature `test-hooks` adds the tests' hooks, such as one that treats the
host as big-endian, so that the tests take the byte-swapping branches on any
host. The development environment builds the module with it, as
`config-settings-package` in `pyproject.toml` asks, and the wheels without
it, so the tests that need a hook skip with a wheel. CI runs the crate's
tests with its `rust-version`, 1.101, too.

`uv build --package tafla` builds the runtime's source distribution, which
holds the Rust sources, and a wheel from it with the native module for this
platform, into `dist/`. The source distribution leaves out the pinned nightly
and Cargo's configuration, so that it builds with any Rust from the crate's
`rust-version` up, and so that wheel has the prebuilt standard library. With
`--wheel`, uv builds the wheel from this directory, with both, as the release
does. Without `--package`, `uv build` fails, since the workspace's
root isn't a package. The pure-Python wheel, `py3-none-any`, is built from
the same sources by uv_build, which `[tool.uv.build-backend]` in
`core/pyproject.toml` configures, from `core/`:

```sh
mkdir -p ../dist
uv run --isolated --locked --only-group pure-wheel python -c "import uv_build; print(uv_build.build_wheel('../dist'))"
```

`scripts/test-wheels.sh` tests each wheel in a directory on its own. It
installs the wheel alone in each Python that its tags name, checks that
`tafla` uses the implementation that the wheel holds, and runs the core tests
against it. The release builds a native wheel for each platform and Python,
which [RELEASING.md](../RELEASING.md) lists, and tests each with it:

```sh
scripts/test-wheels.sh dist
```

`scripts/check-native.sh` checks that a wheel's native module, or the
development environment's, is as small as the release builds it: stripped,
aborting on a panic, and with the standard library that `core/.cargo/config.toml`
describes. A build that misses one of them runs as well, but is larger, up to
560 KB rather than 360 KB on macOS arm64 with the prebuilt library. CI checks
the module of the tests' job, and the release every native wheel. The wheel
that `uv build` builds from the source distribution fails it, as it should:

```sh
scripts/check-native.sh core/src/tafla/_native*.so
```

The benchmarks' tests check that their workloads have the TypeScript
comparison's values, and that every codec in the comparison reads back what it
wrote. `uv run --python 3.15 ...` runs the commands with another Python. Where
uv would pick a free-threaded build, `--python 3.14+gil` picks one with the
GIL.

`core/tests/generated` holds the Python that tafla-gen generates from the
example schemas in `schemas/`, in a directory of each schema, and the tests
that run it. They're the generator's golden files, which `rust/gen/README.md`
describes: rewrite them with the generator rather than by hand. The same
tests run the code in `core/tests/array_tables`, which it generates from
`core/tests/array_tables.tafla`, whose nested tables end in arrays of numbers.
