package tafla_test

// Builders write any table that fits in its offset type, and reject what
// they can't write with a BuildError from the setter, leaving the builder as
// it was. The examples document the errors.

import (
	"bytes"
	"errors"
	"math"
	"reflect"
	"runtime"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

// After any fields, a field as long as fits is written and reads back, and a
// unit longer is rejected with the length that it would make the table
func TestTheLongestFieldThatFitsIsWrittenAndAUnitMoreIsRejected(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := tablesOfShortOffsets().Draw(t, "table")
		long := rapid.SampledFrom(longFields).Draw(t, "long")

		offsetType := table.Layout.OffsetType
		maxLength := int(offsetType.MaxValue())
		unit := long.unit(offsetType.Size())

		// The fields can leave no room for even the empty field
		empty := withField(table, long.field(0))
		emptyBytes, err := empty.Bytes()
		if err != nil {
			t.Skip("no room for the field")
		}

		units := (maxLength - len(emptyBytes)) / unit
		longest := withField(table, long.field(units))
		built := must(longest.Bytes())
		if len(built) <= maxLength-unit || len(built) > maxLength {
			t.Fatalf("%d bytes", len(built))
		}

		read, err := tables.ReadTable(built, longest)
		if err != nil || !tables.Equal(read, longest) {
			t.Fatalf("read %+v, %v", read, err)
		}

		builder := must(empty.Builder())
		for _, field := range table.Fields {
			check2(t, tables.Set(builder, field))
		}

		length := len(emptyBytes) + (units+1)*unit
		expected := &tafla.BuildError{Kind: tafla.TooLong, Index: len(table.Fields), Length: uint64(length), OffsetType: offsetType}
		if err := tables.Set(builder, long.field(units+1)); !equalErrors(err, expected) {
			t.Fatalf("%#v rather than %#v", err, expected)
		}

		check2(t, tables.Set(builder, empty.Fields[len(empty.Fields)-1]))
		if rebuilt := must(builder.Bytes()); !bytes.Equal(rebuilt, emptyBytes) {
			t.Fatalf("wrote % x rather than % x", rebuilt, emptyBytes)
		}
	})
}

// A field longer than the offsets address on its own, set after any of the
// fields, is rejected, and the builder writes the same table once the other
// fields are set
func TestAFieldTooLongForTheOffsetTypeIsRejectedAndLeavesTheBuilderAsItWas(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := tablesOfShortOffsets().Draw(t, "table")
		long := rapid.SampledFrom(longFields).Draw(t, "long")
		if len(table.Fields) == 0 {
			t.Skip("no fields to set it after")
		}
		at := rapid.IntRange(0, len(table.Fields)-1).Draw(t, "at")

		offsetType := table.Layout.OffsetType
		maxLength := int(offsetType.MaxValue())
		tooLong := long.field(maxLength/long.unit(offsetType.Size()) + 1)

		builder := must(table.Builder())
		for _, field := range table.Fields[:at] {
			check2(t, tables.Set(builder, field))
		}

		var buildError *tafla.BuildError
		err := tables.Set(builder, tooLong)
		if !errors.As(err, &buildError) || buildError.Kind != tafla.TooLong || buildError.Index != at ||
			buildError.Length <= uint64(maxLength) || buildError.OffsetType != offsetType {
			t.Fatalf("%#v", err)
		}

		for _, field := range table.Fields[at:] {
			check2(t, tables.Set(builder, field))
		}

		if built := must(builder.Bytes()); !bytes.Equal(built, must(table.Bytes())) {
			t.Fatalf("wrote % x rather than % x", built, must(table.Bytes()))
		}
	})
}

// A table nested from its builder writes the same parent as from its bytes:
// the builder is written in place when it has the parent's offset type and
// no header, and in its own layout otherwise. The table starts at the
// alignment it's set with and holds its bytes, and the vector's items read
// back as its bytes.
func TestATableNestedFromItsBuilderWritesTheSameParentAsFromItsBytes(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := tables.Tables().Draw(t, "table")
		before := rapid.IntRange(0, 7).Draw(t, "before")

		built, err := table.Bytes()
		if err != nil {
			t.Skip("the table doesn't fit")
		}

		// Of the table's offset type when the parent fits in it, so that a
		// builder without a header is written in place whatever its offset
		// type, and otherwise of uint32 offsets
		offsetType := table.Layout.OffsetType
		if longestParent(offsetType, before, len(built)) > int(offsetType.MaxValue()) {
			offsetType = tafla.Uint32
		}
		layout := tafla.TableLayout{}.WithOffsetType(offsetType)

		nested := must(table.Build())
		fromBuilder := must(parentOf(func() tafla.NestedTable { return nested }, before, layout))
		fromBytes := must(parentOf(func() tafla.NestedTable { return tafla.TableBytes(built) }, before, layout))
		if !bytes.Equal(fromBuilder, fromBytes) {
			t.Fatalf("wrote % x\nfrom the builder and % x\nfrom bytes", fromBuilder, fromBytes)
		}

		reader := tafla.NewTableReader(fromBytes, layout)
		position := must(reader.RootOffset(1))
		if position%8 != 0 || !bytes.Equal(fromBytes[position:position+len(built)], built) {
			t.Fatalf("the table at %d holds % x", position, fromBytes[position:])
		}

		vector := must(reader.GetVector(must(reader.RootOffset(2))))
		for item, err := range vector.Items() {
			if err != nil || !bytes.Equal(item, built) {
				t.Fatalf("read % x, %v", item, err)
			}
		}
	})
}

// Tables nested from builders and recorded in place, with SetTableFunc and
// SetVectorFunc, write the bytes that their builders write, and fail as they
// fail, for tables of any offset type and of short ones, whose limits the
// fields reach. A vector whose count and item ends alone make its table too
// long fails before its items, and one whose items make it too long fails at
// the item that does, where its builders fail for its items or count them
// all. Most tables nest only tables that are recorded in place, and others
// any tables, of which those are recorded in place among the others.
func TestTablesRecordedInPlaceWriteWhatTheirBuildersWrite(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := rapid.OneOf(tables.Tables(), tablesOfShortOffsets()).Draw(t, "table")
		if rapid.IntRange(0, 3).Draw(t, "in place") > 0 {
			table = recordedInPlace(table.NestedInPlace())
		}

		inPlace, inPlaceErr := table.BytesInPlace()
		fromBuilders, err := table.Bytes()
		sameFailure := equalErrors(inPlaceErr, err) || failsAsTooLongEarlier(inPlaceErr, err)
		if !bytes.Equal(inPlace, fromBuilders) || !sameFailure {
			t.Fatalf("wrote % x, %v\nin place and % x, %v\nfrom builders", inPlace, inPlaceErr, fromBuilders, err)
		}
	})
}

// failsAsTooLongEarlier reports whether a table recorded in place failed for
// a vector that makes its table too long before all its items are recorded:
// with the length of its count and item ends alone, or up to the item that
// makes it too long, where its builders failed for the vector with all its
// items, which is longer, or for an item of it first
func failsAsTooLongEarlier(inPlace, fromBuilders error) bool {
	var early, late *tafla.BuildError
	if !errors.As(inPlace, &early) || !errors.As(fromBuilders, &late) {
		return false
	}
	if early.Kind != tafla.TooLong || late.Kind != tafla.TooLong {
		return false
	}

	sameField := early.Index == late.Index && early.OffsetType == late.OffsetType
	return !sameField || early.Length < late.Length
}

// recordedInPlace returns a table, of tables nested from builders that are
// written in place, with each of them nested at its own alignment and the
// items of each vector cut to the fields of its shortest, so that
// SetTableFunc and SetVectorFunc record them all
func recordedInPlace(table tables.Table) tables.Table {
	fields := make([]tables.Field, len(table.Fields))
	for index, field := range table.Fields {
		fields[index] = fieldRecordedInPlace(field)
	}
	table.Fields = fields

	return table
}

func fieldRecordedInPlace(field tables.Field) tables.Field {
	switch value := field.(type) {
	case tables.TableField:
		value.Nested.Table = recordedInPlace(value.Nested.Table)
		value.Alignment = 0
		return value
	case tables.Vector:
		shortest := math.MaxInt
		for _, item := range value.Items {
			shortest = min(shortest, len(item.Table.Fields))
		}

		items := make([]tables.Nested, len(value.Items))
		for index, item := range value.Items {
			item.Table.Fields = item.Table.Fields[:shortest]
			item.Table = recordedInPlace(item.Table)
			items[index] = item
		}
		return tables.Vector{Items: items, Alignment: value.Alignment}
	default:
		return field
	}
}

// listOf writes the vector of items that the benchmarks write, each a
// float32 and a nested pair of float32s, recorded in place
func listOf(builder *tafla.TableBuilder, values []float32) ([]byte, error) {
	err := builder.SetVectorFunc(len(values), 2, func(index int, item tafla.Item) error {
		value := values[index]
		return errors.Join(item.SetFloat32(value), item.SetTableFunc(2, func(pair tafla.Item) error {
			return errors.Join(pair.SetFloat32(value+1), pair.SetFloat32(value+2))
		}))
	})
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// listFromBuilders writes listOf's items from a builder each
func listFromBuilders(values []float32) []byte {
	items := make([]tafla.NestedTable, 0, len(values))
	for _, value := range values {
		pair := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
		item := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
		err := errors.Join(
			pair.SetFloat32(value+1),
			pair.SetFloat32(value+2),
			item.SetFloat32(value),
			item.SetTable(pair),
		)
		if err != nil {
			panic(err)
		}
		items = append(items, item)
	}

	builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	if err := builder.SetVector(items...); err != nil {
		panic(err)
	}

	return must(builder.Bytes())
}

// An item has the builder's setters, which take and return the same, but not
// Bytes, and isn't a table to nest, so the function that fills it can set
// its fields but can't write the table or nest it. The function's item is
// addressable, so that holds for the methods of *Item too.
func TestAnItemHasTheBuildersSettersButCantWriteOrNestItsTable(t *testing.T) {
	builder := reflect.TypeFor[*tafla.TableBuilder]()
	nested := reflect.TypeFor[tafla.NestedTable]()
	if !builder.Implements(nested) {
		t.Errorf("a builder isn't a NestedTable")
	}

	for _, item := range []reflect.Type{reflect.TypeFor[tafla.Item](), reflect.TypeFor[*tafla.Item]()} {
		for index := range builder.NumMethod() {
			method := builder.Method(index)
			setter, ok := item.MethodByName(method.Name)
			if method.Name == "Bytes" {
				if ok {
					t.Errorf("%v has Bytes", item)
				}
				continue
			}
			if !ok {
				t.Errorf("%v hasn't %s", item, method.Name)
			} else if !sameSignature(method.Type, setter.Type) {
				t.Errorf("%v's %s is %v, and the builder's %v", item, method.Name, setter.Type, method.Type)
			}
		}
		if item.NumMethod() != builder.NumMethod()-1 {
			t.Errorf("%v has %d methods, and the builder %d", item, item.NumMethod(), builder.NumMethod())
		}

		if item.Implements(nested) {
			t.Errorf("%v is a NestedTable", item)
		}
	}
}

// sameSignature reports whether two methods' types, whose first parameter is
// the receiver, take and return the same types
func sameSignature(a, b reflect.Type) bool {
	if a.NumIn() != b.NumIn() || a.NumOut() != b.NumOut() || a.IsVariadic() != b.IsVariadic() {
		return false
	}
	for index := 1; index < a.NumIn(); index++ {
		if a.In(index) != b.In(index) {
			return false
		}
	}
	for index := range a.NumOut() {
		if a.Out(index) != b.Out(index) {
			return false
		}
	}
	return true
}

// What an item's function returns, an item left incomplete, and a table
// nested in it left incomplete, each leave the builder as it was, without
// the fields recorded before, so that the vector can be set again
func TestAnItemThatFailsLeavesTheBuilderAsItWas(t *testing.T) {
	values := []float32{1, 2, 3}
	expected := listFromBuilders(values)

	callers := errors.New("the caller's")
	failing := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	err := failing.SetVectorFunc(3, 2, func(index int, item tafla.Item) error {
		check(t, item.SetFloat32(1))
		if index == 2 {
			return callers
		}
		return item.SetFloat32(2)
	})
	if err != callers {
		t.Errorf("returned %v", err)
	}
	if built := must(listOf(failing, values)); !bytes.Equal(built, expected) {
		t.Errorf("wrote % x rather than % x", built, expected)
	}

	incomplete := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	err = incomplete.SetVectorFunc(3, 2, func(index int, item tafla.Item) error {
		check(t, item.SetFloat32(1))
		if index == 1 {
			return nil
		}
		return item.SetFloat32(2)
	})
	expectError(t, err, &tafla.BuildError{Kind: tafla.Incomplete, Set: 1, Fields: 2})
	if built := must(listOf(incomplete, values)); !bytes.Equal(built, expected) {
		t.Errorf("wrote % x rather than % x", built, expected)
	}

	nestedIncomplete := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	err = nestedIncomplete.SetVectorFunc(3, 2, func(_ int, item tafla.Item) error {
		check(t, item.SetFloat32(1))
		return item.SetTableFunc(2, func(pair tafla.Item) error { return pair.SetFloat32(2) })
	})
	expectError(t, err, &tafla.BuildError{Kind: tafla.Incomplete, Set: 1, Fields: 2})
	if built := must(listOf(nestedIncomplete, values)); !bytes.Equal(built, expected) {
		t.Errorf("wrote % x rather than % x", built, expected)
	}
}

func TestRejectsAFieldBeyondAnItemsCount(t *testing.T) {
	builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	err := builder.SetTableFunc(1, func(table tafla.Item) error {
		check(t, table.SetUint8(1))
		return table.SetUint8(2)
	})
	expectError(t, err, &tafla.BuildError{Kind: tafla.TooManyFields, Fields: 1})

	check(t, builder.SetTableFunc(1, func(table tafla.Item) error { return table.SetUint8(1) }))
	if table := must(builder.Bytes()); !bytes.Equal(table, []byte{4, 0, 0, 0, 4, 0, 0, 0, 1}) {
		t.Errorf("wrote % x", table)
	}
	expectError(t, builder.SetTableFunc(0, nil), &tafla.BuildError{Kind: tafla.TooManyFields, Fields: 1})
	expectError(t, builder.SetVectorFunc(0, 0, nil), &tafla.BuildError{Kind: tafla.TooManyFields, Fields: 1})
}

// A vector's count is checked before any item is recorded, and its items
// once they are
func TestRejectsAVectorTooLongForItsOffsetType(t *testing.T) {
	layout := tafla.TableLayout{}.WithOffsetType(tafla.Uint8)
	builder := must(tafla.NewTableBuilder(1, layout))
	err := builder.SetVectorFunc(254, 0, func(int, tafla.Item) error {
		t.Fatal("recorded an item")
		return nil
	})
	expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: 256, OffsetType: tafla.Uint8})

	// The offset, the count and 2 item ends, and 2 items of 127 bytes, an
	// offset and an array of a count and 125 bytes
	array := make([]byte, 125)
	err = builder.SetVectorFunc(2, 1, func(_ int, item tafla.Item) error { return item.SetUint8Array(array) })
	expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: 258, OffsetType: tafla.Uint8})

	check(t, builder.SetVectorFunc(253, 0, func(int, tafla.Item) error { return nil }))
	if table := must(builder.Bytes()); len(table) != 255 {
		t.Errorf("wrote %d bytes", len(table))
	}
}

// Builders nested at any depth are written once, rather than once for each
// level that they're nested in, and allocate in proportion to their table:
// here a chain of 2,000 builders, each of a string of 100 bytes and the
// builder before it
func TestBuildersNestedDeeplyAllocateInProportionToTheirTable(t *testing.T) {
	const depth = 2_000
	value := strings.Repeat("a", 100)

	var table []byte
	allocated := allocatedBy(func() {
		inner := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
		check(t, inner.SetString(value))
		for range depth {
			outer := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
			check(t, outer.SetString(value))
			check(t, outer.SetTable(inner))
			inner = outer
		}
		table = must(inner.Bytes())
	})
	if allocated > 16*uint64(len(table)) {
		t.Errorf("allocated %d bytes for a table of %d", allocated, len(table))
	}

	reader := tafla.NewTableReader(table, tafla.TableLayout{})
	position := 0
	for level := range depth + 1 {
		read := must(reader.GetString(must(reader.FieldOffset(position, 0))))
		if read != value {
			t.Fatalf("read %q at level %d", read, level)
		}
		if level < depth {
			position = must(reader.FieldOffset(position, 1))
		}
	}
}

// Tables recorded in place at any depth allocate in proportion to their
// table, as their builders do: here 2,000 tables, each of a string of 100
// bytes and the table nested in it
func TestTablesNestedDeeplyInPlaceAllocateInProportionToTheirTable(t *testing.T) {
	const depth = 2_000
	value := strings.Repeat("a", 100)

	// The innermost table holds the string alone
	fields := func(depth int) int { return min(depth, 1) + 1 }
	var level func(table tafla.Item, depth int) error
	level = func(table tafla.Item, depth int) error {
		if err := table.SetString(value); err != nil || depth == 0 {
			return err
		}
		return table.SetTableFunc(fields(depth-1), func(inner tafla.Item) error { return level(inner, depth-1) })
	}

	var table []byte
	allocated := allocatedBy(func() {
		builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
		check(t, builder.SetTableFunc(fields(depth), func(outer tafla.Item) error { return level(outer, depth) }))
		table = must(builder.Bytes())
	})
	if allocated > 16*uint64(len(table)) {
		t.Errorf("allocated %d bytes for a table of %d", allocated, len(table))
	}

	reader := tafla.NewTableReader(table, tafla.TableLayout{})
	position := must(reader.RootOffset(0))
	for level := range depth + 1 {
		read := must(reader.GetString(must(reader.FieldOffset(position, 0))))
		if read != value {
			t.Fatalf("read %q at level %d", read, level)
		}
		if level < depth {
			position = must(reader.FieldOffset(position, 1))
		}
	}
}

// allocatedBy returns the bytes that call allocates on the heap. It reads the
// process's count, which other goroutines add to, so it runs call on one
// processor, as testing.AllocsPerRun does, and the tests that call it mustn't
// call t.Parallel, which would run them alongside other tests.
func allocatedBy(call func()) uint64 {
	defer runtime.GOMAXPROCS(runtime.GOMAXPROCS(1))

	var before, after runtime.MemStats
	runtime.ReadMemStats(&before)
	call()
	runtime.ReadMemStats(&after)

	return after.TotalAlloc - before.TotalAlloc
}

// A vector recorded in place whose count and item ends alone make its table
// too long reports that length, since its items aren't recorded, where a
// vector of their builders reports the length with its items
func TestAVectorTooLongBeforeItsItemsReportsItsLengthWithoutThem(t *testing.T) {
	layout := tafla.TableLayout{}.WithOffsetType(tafla.Uint8)
	builder := must(tafla.NewTableBuilder(2, layout))
	check(t, builder.SetUint8Array(make([]byte, 249)))
	item := must(tafla.NewTableBuilder(1, layout))
	check(t, item.SetUint8(1))

	// 2 offsets, a count and 249 bytes, and a vector of a count and 3 ends,
	// and of 3 items of an offset and a byte
	err := builder.SetVectorFunc(3, 1, func(_ int, item tafla.Item) error { return item.SetUint8(1) })
	expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 256, OffsetType: tafla.Uint8})

	err = builder.SetVector(item, item, item)
	expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 262, OffsetType: tafla.Uint8})
}

// A vector recorded in place stops at the item that makes its table too long,
// without calling fill for the items after it, and fails with the length up
// to that item: here 10,000 items of an array of 1,000 bytes, in a table of
// uint16 offsets that 45 of them fit in
func TestAVectorInPlaceStopsAtTheItemThatMakesItTooLong(t *testing.T) {
	layout := tafla.TableLayout{}.WithOffsetType(tafla.Uint16)
	builder := must(tafla.NewTableBuilder(1, layout))
	array := make([]byte, 1_000)

	calls := 0
	err := builder.SetVectorFunc(10_000, 1, func(_ int, item tafla.Item) error {
		calls++
		return item.SetUint8Array(array)
	})

	// The offset, the count and the ends, then 46 items of an offset and an
	// array of a count and 1,000 bytes
	length := 2 + 2 + 10_000*2 + 46*(2+2+1_000)
	expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: uint64(length), OffsetType: tafla.Uint16})
	if calls != 46 {
		t.Errorf("called fill %d times", calls)
	}
	check(t, builder.SetVectorFunc(0, 0, nil))
	if table := must(builder.Bytes()); !bytes.Equal(table, []byte{2, 0, 0, 0}) {
		t.Errorf("wrote % x", table)
	}
}

// Items that make a vector too long fail it at the item that makes it too
// long, with the length up to that item, or with that item's own error,
// without the builder keeping their fields: here 30,000 items of 30 strings
// of 200 bytes, which would make 184 MB in a table of uint16 offsets. The
// first item makes it too long on its own, or, when its strings are empty,
// fits, and the second makes the vector too long.
func TestAVectorOfItemsTooLongFailsWithoutKeepingThem(t *testing.T) {
	layout := tafla.TableLayout{}.WithOffsetType(tafla.Uint16)
	value := strings.Repeat("a", 200)
	callers := errors.New("the caller's")
	fill := func(firstEmpty bool, failing int) func(index int, item tafla.Item) error {
		return func(index int, item tafla.Item) error {
			if index == failing {
				return callers
			}
			for range 30 {
				var err error
				if firstEmpty && index == 0 {
					err = item.SetString("")
				} else {
					err = item.SetString(value)
				}
				if err != nil {
					return err
				}
			}
			return nil
		}
	}

	for _, firstEmpty := range []bool{false, true} {
		builder := must(tafla.NewTableBuilder(1, layout))
		var err error
		allocated := allocatedBy(func() { err = builder.SetVectorFunc(30_000, 30, fill(firstEmpty, -1)) })
		// The offset, the count and the ends, then the items up to the one
		// that makes the table too long, of 30 offsets and 30 strings of a
		// count and 200 bytes, or none in the first
		tooLong := 0
		length := 2 + 2 + 30_000*2 + 30*(2+2+200)
		if firstEmpty {
			tooLong = 1
			length += 30 * (2 + 2)
		}
		expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: uint64(length), OffsetType: tafla.Uint16})
		if allocated > 1<<20 {
			t.Errorf("allocated %d bytes", allocated)
		}

		if err := builder.SetVectorFunc(30_000, 30, fill(firstEmpty, tooLong)); err != callers {
			t.Errorf("returned %v", err)
		}
		check(t, builder.SetVectorFunc(0, 0, nil))
		if table := must(builder.Bytes()); !bytes.Equal(table, []byte{2, 0, 0, 0}) {
			t.Errorf("wrote % x", table)
		}
	}
}

// A vector recorded in place that fails, as too long or for an item's own
// error, leaves the builder holding none of the arrays that its items set,
// which the builder keeps by reference until it writes them: here 1,000
// items of an array of 1,000 bytes each, in a table of uint16 offsets, whose
// 64th makes it too long
func TestAVectorThatFailsKeepsNoneOfItsItemsArrays(t *testing.T) {
	layout := tafla.TableLayout{}.WithOffsetType(tafla.Uint16)
	callers := errors.New("the caller's")

	for _, failing := range []int{-1, 50} {
		builder := must(tafla.NewTableBuilder(1, layout))
		var collected atomic.Int64
		err := builder.SetVectorFunc(1_000, 1, func(index int, item tafla.Item) error {
			if index == failing {
				return callers
			}
			array := new([1_000]byte)
			runtime.SetFinalizer(array, func(*[1_000]byte) { collected.Add(1) })
			return item.SetUint8Array(array[:])
		})
		var buildError *tafla.BuildError
		tooLong := errors.As(err, &buildError) && buildError.Kind == tafla.TooLong
		if failing < 0 && !tooLong || failing >= 0 && err != callers {
			t.Fatalf("returned %v", err)
		}

		set := int64(64)
		if failing >= 0 {
			set = int64(failing)
		}
		for range 100 {
			if collected.Load() == set {
				break
			}
			runtime.GC()
			time.Sleep(time.Millisecond)
		}
		if got := collected.Load(); got != set {
			t.Errorf("failing at %d: %d of %d arrays collected", failing, got, set)
		}
		runtime.KeepAlive(builder)
	}
}

func TestPanicsForANegativeCountOrNumberOfFields(t *testing.T) {
	builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	expectPanic(t, "a table of -1 fields", func() { _ = builder.SetTableFunc(-1, nil) })
	expectPanic(t, "a vector of -1 items", func() { _ = builder.SetVectorFunc(-1, 0, nil) })
	expectPanic(t, "items of -1 fields", func() { _ = builder.SetVectorFunc(0, -1, nil) })
}

// parentOf writes a parent of before bytes in a uint8[], the table at
// alignment 8, and a vector of the table twice
func parentOf(table func() tafla.NestedTable, before int, layout tafla.TableLayout) ([]byte, error) {
	parent, err := tafla.NewTableBuilder(3, layout)
	if err != nil {
		return nil, err
	}

	err = errors.Join(
		parent.SetUint8Array(make([]byte, before)),
		parent.SetTableAligned(table(), tafla.Align8),
		parent.SetVector(table(), table()),
	)
	if err != nil {
		return nil, err
	}

	return parent.Bytes()
}

// longestParent returns the most bytes that parentOf writes for a table of
// length bytes, with offsetType offsets
func longestParent(offsetType tafla.OffsetType, before, length int) int {
	width := offsetType.Size()
	offsets := 3 * width
	array := width + before
	table := (8 - 1) + length
	vector := 3*width + 2*length

	return offsets + array + table + vector
}

// tablesOfShortOffsets generates tables of uint8 and uint16 offsets, whose
// limits a test can reach
func tablesOfShortOffsets() *rapid.Generator[tables.Table] {
	return tables.TablesOf(tables.LayoutsOf(rapid.SampledFrom([]tafla.OffsetType{tafla.Uint8, tafla.Uint16})))
}

func withField(table tables.Table, field tables.Field) tables.Table {
	table.Fields = append(append([]tables.Field(nil), table.Fields...), field)
	return table
}

// longField is a field whose byte length grows by a unit with each of its
// units
type longField uint8

const (
	longBytes longField = iota
	longFloats
	longString
	// An array of structs of a uint16 and a uint8, of 3 bytes aligned to 2
	longStructs
	// A vector of empty tables, each an end of its own
	longEmptyItems
	// A vector of a table of bytes, from its builder
	longItem
	// A table of bytes, nested from its bytes
	longNestedBytes
	// A table of bytes, nested from its builder
	longNestedBuilder
	// A vector of one string
	longStrings
	// A vector of empty strings, each an end of its own
	longEmptyStrings
)

var longFields = []longField{
	longBytes, longFloats, longString, longStructs, longEmptyItems, longItem, longNestedBytes, longNestedBuilder,
	longStrings, longEmptyStrings,
}

func (l longField) field(units int) tables.Field {
	bytesTable := func() []tables.Field { return []tables.Field{tables.Uint8Array(make([]byte, units))} }

	switch l {
	case longBytes:
		return tables.Uint8Array(make([]byte, units))
	case longFloats:
		return tables.Float64Array(make([]float64, units))
	case longString:
		return tables.String(strings.Repeat("a", units))
	case longStructs:
		items := make([][]tables.Field, units)
		for index := range items {
			items[index] = []tables.Field{tables.Uint16(1), tables.Uint8(2)}
		}
		return tables.StructArray{Types: []tables.ScalarType{tables.Uint16Type, tables.Uint8Type}, Items: items}
	case longEmptyItems:
		items := make([]tables.Nested, units)
		for index := range items {
			items[index] = nestedOf(tables.FromBytes, nil)
		}
		return tables.Vector{Items: items}
	case longItem:
		return tables.Vector{Items: []tables.Nested{nestedOf(tables.FromBuilder, bytesTable())}}
	case longNestedBytes:
		return tables.TableField{Nested: nestedOf(tables.FromBytes, bytesTable())}
	case longStrings:
		return tables.StringVector{strings.Repeat("a", units)}
	case longEmptyStrings:
		return make(tables.StringVector, units)
	default:
		return tables.TableField{Nested: nestedOf(tables.FromBuilder, bytesTable())}
	}
}

// unit returns the bytes that each unit adds in a table of width-byte
// offsets
func (l longField) unit(width int) int {
	switch l {
	case longFloats:
		return 8
	case longStructs:
		return 3
	case longEmptyItems, longEmptyStrings:
		return width
	default:
		return 1
	}
}

// nestedOf returns a table of fields with no header and uint32 offsets,
// which fits in any parent
func nestedOf(from tables.Source, fields []tables.Field) tables.Nested {
	return tables.Nested{From: from, Table: tables.Table{Layout: tables.Headerless(tafla.Uint32), Fields: fields}}
}

// The suite's rejections give each error's kind and numbers, and these its
// messages
func TestDescribesBuildErrors(t *testing.T) {
	cases := []struct {
		err     *tafla.BuildError
		message string
	}{
		{&tafla.BuildError{Kind: tafla.VersionTooLarge, Version: 256, OffsetType: tafla.Uint8}, "tafla: version 256 doesn't fit in a uint8 slot"},
		{&tafla.BuildError{Kind: tafla.HeaderTooLong, Fields: 256, OffsetType: tafla.Uint8}, "tafla: a header of 256 fields doesn't fit in uint8 offsets"},
		{&tafla.BuildError{Kind: tafla.TooManyFields, Fields: 1}, "tafla: can't add field 2 to a table of 1"},
		{&tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 256, OffsetType: tafla.Uint8}, "tafla: the table's length at field 2 is 256 bytes, too long for uint8 offsets"},
		{&tafla.BuildError{Kind: tafla.Incomplete, Set: 2, Fields: 3}, "tafla: only 2 of the table's 3 fields were set"},
		{&tafla.BuildError{Kind: tafla.NotWholeStructs, Length: 5, Size: 2}, "tafla: 5 bytes aren't a whole number of 2-byte structs"},
		{&tafla.BuildError{Kind: tafla.NotWholeStructs, Length: 4, Size: 0}, "tafla: a struct can't be 0 bytes"},
	}

	for _, c := range cases {
		expectMessage(t, c.err, c.message)
	}
}

// A field that a builder rejects leaves it as it was, whatever the error
func TestARejectedFieldLeavesTheBuilderAsItWas(t *testing.T) {
	full := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	check(t, full.SetUint8(1))
	table := must(full.Bytes())
	expectError(t, full.SetUint8(2), &tafla.BuildError{Kind: tafla.TooManyFields, Fields: 1})
	if !bytes.Equal(must(full.Bytes()), table) {
		t.Error("the rejected field changed the table")
	}

	structs := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	expectError(t, structs.SetStructArray(make([]byte, 5), 2, tafla.Align1),
		&tafla.BuildError{Kind: tafla.NotWholeStructs, Length: 5, Size: 2})
	check(t, structs.SetStructArray([]byte{1, 2, 3, 4}, 2, tafla.Align2))
	if table := must(structs.Bytes()); !bytes.Equal(table, []byte{4, 0, 0, 0, 2, 0, 0, 0, 1, 2, 3, 4}) {
		t.Errorf("wrote % x", table)
	}

	incomplete := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
	check(t, incomplete.SetUint8(1))
	nested := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
	check(t, nested.SetUint8(1))
	check(t, nested.SetUint8(2))

	parent := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
	expectError(t, parent.SetTable(incomplete), &tafla.BuildError{Kind: tafla.Incomplete, Set: 1, Fields: 2})
	expectError(t, parent.SetVector(tafla.TableBytes{0}, incomplete), &tafla.BuildError{Kind: tafla.Incomplete, Set: 1, Fields: 2})
	check(t, parent.SetTable(nested))
	check(t, parent.SetVector(nested))

	reader := tafla.NewTableReader(must(parent.Bytes()), tafla.TableLayout{})
	position := must(reader.RootOffset(0))
	if position != 8 || must(reader.GetUint8(must(reader.FieldOffset(position, 1)))) != 2 {
		t.Errorf("read the nested table at %d", position)
	}
	vector := must(reader.GetVector(must(reader.RootOffset(1))))
	if item := must(vector.Get(0)); vector.Len() != 1 || !bytes.Equal(item, must(nested.Bytes())) {
		t.Errorf("read % x", item)
	}
}

// Counts are ints, which the suite's counts can't be
func TestRejectsAHeaderOfTheLargestIntFieldsAndPanicsForANegativeNumber(t *testing.T) {
	_, err := tafla.NewTableBuilder(math.MaxInt, tafla.TableLayout{})
	expectError(t, err, &tafla.BuildError{Kind: tafla.HeaderTooLong, Fields: math.MaxInt, OffsetType: tafla.Uint32})
	expectPanic(t, "a negative number of fields", func() { _, _ = tafla.NewTableBuilder(-1, tafla.TableLayout{}) })
}

// A table recorded in place has the default layout of its parent's offset
// type, and fails for its header as a builder of it does. A vector of no
// items records none, and fails for none.
func TestRejectsAHeaderTooLongInPlace(t *testing.T) {
	setNone := func(tafla.Item) error { return nil }
	setNoItem := func(int, tafla.Item) error { return nil }

	for _, offsetType := range []tafla.OffsetType{tafla.Uint8, tafla.Uint16, tafla.Uint32} {
		layout := tafla.TableLayout{}.WithOffsetType(offsetType)
		// Divided as a uint32, whose largest value an int of 32 bits can't hold
		fields := int(offsetType.MaxValue() / uint32(offsetType.Size()))
		tooLong := &tafla.BuildError{Kind: tafla.HeaderTooLong, Fields: fields + 1, OffsetType: offsetType}

		builder := must(tafla.NewTableBuilder(1, layout))
		if offsetType != tafla.Uint32 {
			// Fails for the fields that fill leaves unset, past the header
			err := builder.SetTableFunc(fields, setNone)
			expectError(t, err, &tafla.BuildError{Kind: tafla.Incomplete, Fields: fields})
		}
		expectError(t, builder.SetTableFunc(fields+1, setNone), tooLong)
		expectError(t, builder.SetVectorFunc(1, fields+1, setNoItem), tooLong)
		check(t, builder.SetVectorFunc(0, fields+1, setNoItem))
	}

	builder := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
	expectError(t, builder.SetTableFunc(math.MaxInt, setNone),
		&tafla.BuildError{Kind: tafla.HeaderTooLong, Fields: math.MaxInt, OffsetType: tafla.Uint32})
	expectPanic(t, "a table of negative fields", func() { _ = builder.SetTableFunc(-1, setNone) })
	expectPanic(t, "a vector of no tables of negative fields", func() { _ = builder.SetVectorFunc(0, -1, setNoItem) })
}

func TestWritesTheLayoutsVersion(t *testing.T) {
	first := tafla.TableLayout{}.Sized().WithVersion(1)
	second := first.WithVersion(2)

	if version, ok := second.Version(); version != 2 || !ok || !second.IsSized() {
		t.Errorf("version %d, %v", version, ok)
	}
	if version, ok := (tafla.TableLayout{}).Version(); version != 0 || ok {
		t.Errorf("version %d, %v", version, ok)
	}

	bytes := must(must(tafla.NewTableBuilder(0, second)).Bytes())

	// A reader reads a table of any version, whatever its layout's
	for _, layout := range []tafla.TableLayout{first, second} {
		if version := must(tafla.NewTableReader(bytes, layout).Version()); version != 2 {
			t.Errorf("read version %d", version)
		}
	}
}

func TestPanicsForANilOrInvalidNestedTableOrAlignment(t *testing.T) {
	builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	var nilBuilder *tafla.TableBuilder

	expectPanic(t, "a nil table", func() { _ = builder.SetTable(nil) })
	expectPanic(t, "a nil builder", func() { _ = builder.SetTable(nilBuilder) })
	expectPanic(t, "a nil item", func() { _ = builder.SetVector(nil) })
	expectPanic(t, "an alignment of 3", func() { _ = builder.SetTableAligned(tafla.TableBytes{}, 3) })
	expectPanic(t, "an alignment of 0", func() { _ = builder.SetVectorAligned(0) })
	expectPanic(t, "a nil aligned item", func() { _ = builder.SetVectorAligned(tafla.Align8, nil) })
	expectPanic(t, "an alignment of 0", func() { _ = builder.SetStructArray(nil, 1, 0) })
	expectPanic(t, "an offset type of 3", func() { tafla.TableLayout{}.WithOffsetType(3) })
}

// The builder copies the slice of a vector's items, so that it writes the
// items that it was given
func TestWritesTheItemsOfAVectorThatItWasGiven(t *testing.T) {
	items := []tafla.NestedTable{tafla.TableBytes{1}}
	builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
	check(t, builder.SetVector(items...))
	items[0] = tafla.TableBytes{2, 3, 4}

	if table := must(builder.Bytes()); !bytes.Equal(table, []byte{4, 0, 0, 0, 1, 0, 0, 0, 9, 0, 0, 0, 1}) {
		t.Errorf("wrote % x", table)
	}
}

func check2(t *rapid.T, err error) {
	if err != nil {
		t.Fatal(err)
	}
}

func equalErrors(err error, expected error) bool {
	return sameError(err, expected)
}
