#!/bin/sh
# Builds ReaderApp, an app that only reads tables, for release, and fails if it
# holds TableBuilder's methods or the generated serializers. The manifests
# pass -internalize-at-link for Tafla and Schemas, only to the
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

name=$("$app")
if [ "$name" != a ]; then
    echo "error: expected ReaderApp to read the name 'a', got '$name'" >&2
    exit 1
fi

# The linker can keep type metadata even when it drops the methods.
# Check each tool's exit status before searching the demangled names.
symbols=$(nm "$app")
names=$(printf '%s\n' "$symbols" | xcrun swift-demangle)
methods=$(printf '%s\n' "$names" | awk '
    /Tafla\.TableBuilder\.[a-z][A-Za-z0-9]*\(/
    /Schemas\.[A-Za-z0-9_]+\.serialize\(/
')

if [ -n "$methods" ]; then
    count=$(printf '%s\n' "$methods" | wc -l | tr -d ' ')

    echo "error: ReaderApp retains $count unused writer symbols" >&2
    printf '%s\n' "$methods" | head -5 >&2
    echo "Check the compiler guards for -internalize-at-link in RELEASING.md." >&2
    exit 1
fi

echo "ReaderApp holds no TableBuilder methods or generated serializers ($(stat -f %z "$app") bytes, with its symbols)."
