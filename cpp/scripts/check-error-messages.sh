#!/usr/bin/env bash
#
# Checks that tafla::detail::error_message() is the one function of the
# runtime that builds text, and that it's compiled cold and out of line. A
# compiler inlines the concatenation of strings wherever it's written: when
# each error built its own message so, that was half of the code that
# tafla-gen's writers and readers of the benchmarks' workloads took.
#
#   scripts/check-error-messages.sh
#
# Needs GCC, the g++ on the path or the one that CXX names, since only GCC
# compiles inline functions that nothing calls. That covers every error of
# the headers, and of their templates that the code generated from
# all_types.tafla uses.

set -euo pipefail

cd "$(dirname "$0")/.."

compiler=${CXX:-g++}
if [[ "$("$compiler" --version)" == *clang* ]]; then
    echo "error: $compiler is Clang. Set CXX to GCC, such as CXX=g++-16 with Homebrew's." >&2
    exit 1
fi

# Prints "cold" or "hot" and the name of error_message(), and "builds" and the
# name of each other function of the namespace tafla, or lambda in one, _ZZN,
# that calls one that builds text: a member of std::string, but for those that
# destroy it, std::string's operator+, std::to_string(), std::to_chars() or
# std::format(). It doesn't see a string that's built without them, as from
# the characters that snprintf() wrote.
# GCC inlines few calls at -O1, which would hide them, and puts cold functions
# in a section of their own with -freorder-functions, as it does at -O2. The
# names are mangled, and macOS's start with another underscore.
functions=$(
    printf '#include "%s"\n' tafla/tafla.hpp all_types/all_types.hpp |
        "$compiler" -std=c++23 -O1 -freorder-functions -fkeep-inline-functions \
            -Iinclude -Itests/generated -x c++ -S -o - - |
        awk '
            $1 == ".text" || $1 == ".section" { heat = /unlikely|text_cold/ ? "cold" : "hot" }
            /^_[^ ]*:/ {
                name = substr($1, 1, length($1) - 1)
                messages = name ~ /^_?_ZN5tafla6detail13error_message/
                if (messages && name ~ /basic_string_view/) print heat, name
            }
            $1 ~ /^(call|jmp|bl|b)$/ && name ~ /^_?_Z+NK?5tafla/ && !messages {
                member = $2 ~ /^_?_ZNK?St7__cxx1112basic_string/ && $2 !~ /_M_dispose|D[012]Ev/
                if (member || $2 ~ /^_?_ZN?St(pl|.*(to_string|to_chars|format))/) print "builds", name
            }
        ' | sort -u | c++filt
)

builders=$(sed -n 's/^builds //p' <<< "$functions")
if [[ -n "$builders" ]]; then
    echo "error: these functions build text, which compilers inline into every program that uses them:" >&2
    echo "    ${builders//$'\n'/$'\n    '}" >&2
    echo "Build an error's message with detail::error_message(), in errors.hpp." >&2
    exit 1
fi

# Without the attributes, Clang inlines it into each of its callers at -Os
case "$functions" in
    cold\ *) echo "detail::error_message() alone builds text, out of line." ;;
    hot\ *)
        echo "error: detail::error_message() isn't TAFLA_COLD, so compilers may inline it into every error" >&2
        exit 1
        ;;
    *)
        echo "error: $compiler compiled no detail::error_message(), which this check looks for" >&2
        exit 1
        ;;
esac
