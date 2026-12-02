#!/bin/sh
# Fails unless the compiler can inline each function below, whose inlining
# the runtime's speed relies on, and prints each one's cost of the budget of
# 80. Nothing else fails when one stops inlining: a change that adds a few
# nodes to one, or a Go release that costs them differently, only makes the
# code slower. TableSizer's adders inline into the code that tafla-gen
# generates, and addArray, the most expensive of them, into each array's
# adder; TableBuilder's setScalar into each scalar's setter.
set -eu

cd "$(dirname "$0")"

functions='
(*TableSizer).add
(*TableSizer).addArray
(*TableSizer).startField
(*TableSizer).width
(*TableSizer).StartTable
(*TableBuilder).setScalar
'

# The compiler's report of each function that it can or can't inline, which
# go build replays from its cache when nothing changed
if ! report=$(go build -gcflags=-m=2 . 2>&1); then
	printf '%s\n' "$report" >&2
	exit 1
fi

# Split at newlines, without matching the names' asterisks to files
set -f
IFS='
'
failed=0
for name in $functions; do
	line=$(printf '%s\n' "$report" | grep -F ": can inline $name with cost " || true)
	if [ -n "$line" ]; then
		cost=${line#*with cost }
		echo "$name: ${cost%% *}"
	else
		reason=$(printf '%s\n' "$report" | grep -F ": cannot inline $name: " || true)
		echo "$name: not inlined: ${reason#*: cannot inline "$name": }" >&2
		failed=1
	fi
done

exit $failed
