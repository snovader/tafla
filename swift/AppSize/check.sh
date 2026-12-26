#!/bin/sh
# Builds ReaderApp, an app that only reads tables, for release, and fails if it
# holds any of TableBuilder's methods. The package's manifests pass the
# compiler -internalize-at-link so that the linker leaves them out, only to the
# versions of Swift that they name. So this fails with a version that they
# don't name yet, or one that no longer strips the methods: RELEASING.md says
# what to do then.
#
# For Apple's platforms, where the manifests pass the flag. Run it from any
# directory.
set -eu

cd "$(dirname "$0")"

swift build -c release --product ReaderApp
app="$(swift build -c release --show-bin-path)/ReaderApp"

# The type's metadata stays, which the reader's module refers to. Its methods
# demangle as Tafla.TableBuilder.name(, and its nested types' as
# Tafla.TableBuilder.Name.
methods=$(nm "$app" | xcrun swift-demangle | grep -E 'Tafla\.TableBuilder\.[a-z][A-Za-z0-9]*\(' || true)

if [ -n "$methods" ]; then
    count=$(printf '%s\n' "$methods" | wc -l | tr -d ' ')

    echo "error: an app that only reads tables holds $count symbols of TableBuilder's methods, such as:" >&2
    printf '%s\n' "$methods" | head -5 >&2
    echo "The manifests may not pass this version of Swift -internalize-at-link: see RELEASING.md." >&2
    exit 1
fi

echo "ReaderApp holds none of TableBuilder's methods ($(stat -f %z "$app") bytes, with its symbols)."
