#!/bin/sh
# Fails unless the compiler can inline each function below, whose inlining
# the runtime's speed relies on, and prints each one's cost of the budget of
# 80. Nothing else fails when one stops inlining: a change that adds a few
# nodes to one, or a Go release that costs them differently, only makes the
# code slower.
#
# The list holds the methods that callers call, since one of them can pass
# the budget while the function that it inlines stays within it, and the
# functions that they inline. TableSizer's adders inline into the code that
# tafla-gen generates, and addArray into each array's adder, which doesn't
# inline itself; TableBuilder's setters into the code that sets its fields;
# Uint32Offsets and its methods into the readers that find fields with them.
# A method that doesn't inline today, such as AddStringVector, SetBool or
# SetFloat16, isn't listed.
set -eu

cd "$(dirname "$0")"

functions='
(*TableSizer).add
(*TableSizer).addArray
(*TableSizer).startField
(*TableSizer).width
(*TableSizer).StartTable
(*TableSizer).EndTable
(*TableSizer).AddInt8
(*TableSizer).AddUint8
(*TableSizer).AddInt16
(*TableSizer).AddUint16
(*TableSizer).AddInt32
(*TableSizer).AddUint32
(*TableSizer).AddInt64
(*TableSizer).AddUint64
(*TableSizer).AddFloat16
(*TableSizer).AddFloat32
(*TableSizer).AddFloat64
(*TableSizer).AddString
(*TableSizer).AddAbsent
(*TableSizer).AddStruct
(*TableSizer).AddTable
(*TableSizer).AddVector
(*TableSizer).AddFields
(*TableSizer).AddTableBytes
(*TableBuilder).SetInt8
(*TableBuilder).SetUint8
(*TableBuilder).SetInt16
(*TableBuilder).SetUint16
(*TableBuilder).SetInt32
(*TableBuilder).SetUint32
(*TableBuilder).SetInt64
(*TableBuilder).SetUint64
(*TableBuilder).SetFloat32
(*TableBuilder).SetFloat64
(*TableBuilder).SetInt8Array
(*TableBuilder).SetUint8Array
(*TableBuilder).SetInt16Array
(*TableBuilder).SetUint16Array
(*TableBuilder).SetInt32Array
(*TableBuilder).SetUint32Array
(*TableBuilder).SetInt64Array
(*TableBuilder).SetUint64Array
(*TableBuilder).SetFloat16Array
(*TableBuilder).SetFloat32Array
(*TableBuilder).SetFloat64Array
(*TableBuilder).SetBoolArray
(*TableBuilder).SetString
(*TableBuilder).SetAbsent
(*TableBuilder).SetStruct
TableReader.Uint32Offsets
Uint32Offsets.RootOffset
Uint32Offsets.FieldOffset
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
