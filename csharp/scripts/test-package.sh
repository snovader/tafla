#!/usr/bin/env bash
#
# Tests the package Tafla that `dotnet pack` wrote, in artifacts/package/release,
# as a project that uses it would: tests/package restores the package at the
# runtime's version, builds with warnings as errors and runs, and then
# publishes with Native AOT, whose analysis of the trimmed package fails on any
# warning, and runs compiled ahead of time. That app must hold none of .NET's
# formatting of enums, about 70 KB, which the runtime once linked into every
# app that writes a table.
#
#   dotnet pack src/Tafla
#   scripts/test-package.sh
#
# Native AOT needs a C toolchain, and its packages come from nuget.org.

set -euo pipefail

cd "$(dirname "$0")/.."

version=$(dotnet msbuild src/Tafla -getProperty:PackageVersion)
package="artifacts/package/release/Tafla.$version.nupkg"
if [[ ! -f "$package" ]]; then
    echo "$package doesn't exist: run dotnet pack src/Tafla first" >&2
    exit 1
fi

# NuGet doesn't restore a version again once it has extracted it, so the
# version that an earlier run restored is removed, and the package is the one
# that was packed last
rm -rf artifacts/package-test/packages/tafla

dotnet run --project tests/package -p:TaflaVersion="$version"

aot=artifacts/package-test/aot
rm -rf "$aot"
dotnet publish tests/package -p:TaflaVersion="$version" --output "$aot"
"$aot/PackageTest"

# The publish strips the app of its symbols into a file beside it
symbols="$aot/PackageTest.dbg"
if [[ "$(uname)" == Darwin ]]; then
    symbols="$aot/PackageTest.dSYM/Contents/Resources/DWARF/PackageTest"
fi
functions=$(nm "$symbols")
if [[ "$functions" != *Tafla_Tafla_TableBuilder* ]]; then
    echo "error: $symbols names none of TableBuilder's methods, so it can't show what the app holds" >&2
    exit 1
fi

# Enum.GetEnumInfo() finds the names of an enum's values, for every way to
# format one
if [[ "$functions" == *System_Enum__GetEnumInfo* ]]; then
    cat >&2 <<'EOF'
error: the app holds .NET's formatting of enums, about 70 KB, which it held none of before.
Code in src/Tafla probably formats an enum, with ToString() or in an interpolated string, or boxes
one, as an ArgumentOutOfRangeException's value does. Use OffsetType.Name, or the enum's number, as
OffsetTypeExtensions.ThrowNotDefined() does. csharp/README.md says how to tell if .NET links it itself.
EOF
    exit 1
fi

echo "The app holds none of .NET's formatting of enums ($(wc -c < "$aot/PackageTest" | tr -d ' ') bytes)."
