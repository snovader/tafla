#!/usr/bin/env bash
#
# Checks that native modules are built as the release's: stripped of their
# symbols, aborting on a panic, and with a standard library built without
# backtraces. A build that loses one of them works all the same, but is up to
# twice the size: a stable Cargo ignores core/.cargo/config.toml, for one.
#
#   scripts/check-native.sh <wheel or module>...
#
# Needs uv to read a wheel, whose Python runs wheel_member.py.
#
# The wheel that pip builds from the source distribution fails, as it should:
# it's built with any Rust, and without that configuration.

set -euo pipefail

if [[ $# == 0 ]]; then
    echo "usage: scripts/check-native.sh <wheel or module>..." >&2
    exit 2
fi

scripts=$(cd "$(dirname "$0")" && pwd)

# The module's bytes, for a wheel without the stub beside it, _native.pyi.
# A wheel without a module, such as the pure-Python one, has none:
# wheel_member.py says so and fails, and the file is then reported as not the
# native module's. So is a wheel that it couldn't read, with its error.
module() {
    case "$1" in
        *.whl) uv run --no-project python -I "$scripts/wheel_member.py" "$1" 'tafla/_native*[!i]' || true ;;
        *) cat "$1" ;;
    esac
}

holds() {
    [[ "$(module "$1" | LC_ALL=C grep -a -c -E "$2")" != 0 ]]
}

status=0
fail() {
    echo "error: $1" >&2
    status=1
}

for file in "$@"; do
    name=$(basename "$file")
    size=$(module "$file" | wc -c | tr -d ' ')
    echo "$name: the native module is $size bytes"

    # The function that Python loads the module with
    if ! holds "$file" 'Py(Init|ModExport)__native'; then
        fail "$name isn't tafla's native module, or a wheel that holds it."
        continue
    fi

    # The variable that the standard library reads to print a backtrace. Its
    # prebuilt library also unwinds, so only one of the two is reported.
    if holds "$file" RUST_BACKTRACE; then
        fail "$name holds the standard library's backtraces: Cargo built it without core/.cargo/config.toml.
Build from core or below, with the nightly that core/rust-toolchain.toml pins: a stable Cargo ignores that file."
    # What Linux's and macOS's modules import to unwind. Windows' don't.
    elif holds "$file" _Unwind_; then
        fail "$name unwinds on a panic: [profile.release] in core/native/Cargo.toml must set panic = \"abort\"."
    fi

    # Rust's mangled names, with the length of a path's first name, so that
    # no three bytes of code match. Windows' are in a file of their own.
    if holds "$file" '_RNv|_ZN[0-9]+[A-Za-z_]'; then
        fail "$name holds its symbols: [profile.release] in core/native/Cargo.toml must set strip = true."
    fi
done

exit "$status"
