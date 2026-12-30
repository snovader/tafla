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
# inline itself; TableBuilder's setters, methods of the tableFields that it
# and Item embed, into the code that sets its fields; Uint32Offsets and its
# methods into the readers that find fields with them.
# TableReader's getters of scalars, arrays and structs inline into the code
# that reads fields, and Uint32FieldOffset, Uint16FieldOffset and
# Uint8FieldOffset into tafla-gen's getters of the fields of a table of each
# offset type; byteRange into the getters of structs and arrays,
# readSlot into the read of an array's or a string's count and getSlot into
# the reads of offsets and the version; endAt, itemsStart and itemInPlace
# into the loops over a vector's items, so that each item is read without a
# call; longRest into the readers of strings, so that a short rest after
# their ASCII takes one call. itemInPlace costs exactly the budget.
# TableWriter's StartTable, EndTable and SetItemEnd inline into the code that
# writes each nested table and vector item, where EndTable's test of whether
# the table had an offset type of its own folds away after an inlined
# StartTable, as it does in TableSizer's; each one's StartTableWithOffsetType
# inlines beside them, and Vector.Tables into the loops over items of another
# offset type than their vector's. TableSizer's EndTable costs 70, of which
# 57 are its call of endOffsetType for a table of an offset type of its own,
# so a function that starts and ends a table is past the budget itself.
# SetItemEnd ends each item of a vector that isn't aligned, which
# SetItemEndAligned must never take the place of: that one writes padding
# too, costs 117, and is a call for each item of an aligned vector. A
# function that doesn't inline today, such as it, AddStringVector, SetBool,
# SetFloat16, GetFloat16 or GetString, isn't listed.
set -eu

cd "$(dirname "$0")"

functions='
(*TableSizer).add
(*TableSizer).addArray
(*TableSizer).width
(*TableSizer).StartTable
(*TableSizer).StartTableWithOffsetType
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
(*TableSizer).AddStruct
(*TableSizer).AddTable
(*TableSizer).AddVector
(*TableSizer).AddFields
(*TableSizer).AddTableBytes
(*TableWriter).StartTable
(*TableWriter).StartTableWithOffsetType
(*TableWriter).EndTable
(*TableWriter).SetItemEnd
(*tableFields).SetInt8
(*tableFields).SetUint8
(*tableFields).SetInt16
(*tableFields).SetUint16
(*tableFields).SetInt32
(*tableFields).SetUint32
(*tableFields).SetInt64
(*tableFields).SetUint64
(*tableFields).SetFloat32
(*tableFields).SetFloat64
(*tableFields).SetInt8Array
(*tableFields).SetUint8Array
(*tableFields).SetInt16Array
(*tableFields).SetUint16Array
(*tableFields).SetInt32Array
(*tableFields).SetUint32Array
(*tableFields).SetInt64Array
(*tableFields).SetUint64Array
(*tableFields).SetFloat16Array
(*tableFields).SetFloat32Array
(*tableFields).SetFloat64Array
(*tableFields).SetBoolArray
(*tableFields).SetString
(*tableFields).SetAbsent
(*tableFields).SetStruct
TableReader.Uint32Offsets
Uint32Offsets.RootOffset
Uint32Offsets.FieldOffset
Uint32FieldOffset
Uint16FieldOffset
Uint8FieldOffset
longRest
readSlot
TableReader.byteRange
TableReader.getSlot
TableReader.GetInt8
TableReader.GetUint8
TableReader.GetInt16
TableReader.GetUint16
TableReader.GetInt32
TableReader.GetUint32
TableReader.GetInt64
TableReader.GetUint64
TableReader.GetFloat32
TableReader.GetFloat64
TableReader.GetInt8Array
TableReader.GetUint8Array
TableReader.GetInt16Array
TableReader.GetUint16Array
TableReader.GetInt32Array
TableReader.GetUint32Array
TableReader.GetInt64Array
TableReader.GetUint64Array
TableReader.GetFloat16Array
TableReader.GetFloat32Array
TableReader.GetFloat64Array
TableReader.GetStruct
TableReader.GetStructArray
TableReader.GetStringVector
Vector.itemsStart
Vector.endAt
Vector.itemInPlace
Vector.Tables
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
