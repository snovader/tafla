package tafla_test

// An aligned vector's items each start at a multiple of its alignment from
// the start of the table that holds the vector, so that the arrays in them
// are read in place wherever that table's own arrays are. The padding before
// the first item lies before the vector's count, and the padding before each
// later item after the item before it, within its end. The last item has
// none after it.
//
// The properties that draw any table draw the alignment of each of its
// vectors too, in round_trip_test.go, format_test.go and table_writer_test.go,
// and these are the examples and the limits.

import (
	"bytes"
	"testing"
	"unsafe"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

// tagged returns a table of offsetType offsets of two bytes: an offset and
// a uint8
func tagged(offsetType tafla.OffsetType, tag uint8) tables.Nested {
	return tables.Nested{
		From:  tables.FromBuilder,
		Table: tables.Table{Layout: tables.Headerless(offsetType), Fields: []tables.Field{tables.Uint8(tag)}},
	}
}

// writesAndReads checks that every way of writing table writes expected, and
// that it reads back
func writesAndReads(t *testing.T, name string, table tables.Table, expected []byte) {
	t.Helper()

	for _, write := range writes {
		if written, err := write.write(table); err != nil || !bytes.Equal(written, expected) {
			t.Errorf("%s, %s: wrote % x, %v\nrather than % x", name, write.name, written, err, expected)
		}
	}
	if recorded, err := table.BytesInPlace(); err != nil || !bytes.Equal(recorded, expected) {
		t.Errorf("%s: recorded % x, %v\nrather than % x", name, recorded, err, expected)
	}
	if read, err := tables.ReadTable(expected, table); err != nil || !tables.Equal(read, table) {
		t.Errorf("%s: read %+v, %v", name, read, err)
	}
}

// A table of uint8 offsets holds a uint8 and a vector of three items of two
// bytes each. Its two offsets and the uint8 take 3 bytes, and the vector's
// count and ends 4, so the first item would start at 7.
func TestPadsTheItemsOfAnAlignedVectorToItsAlignment(t *testing.T) {
	examples := []struct {
		alignment tafla.Alignment
		expected  []byte
	}{
		// Not aligned: the items lie at 7, 9 and 11
		{0, []byte{2, 3, 7, 3, 6, 8, 10, 1, 10, 1, 11, 1, 12}},
		// Aligned to 1, which is the same
		{tafla.Align1, []byte{2, 3, 7, 3, 6, 8, 10, 1, 10, 1, 11, 1, 12}},
		// A byte before the count brings the first item to 8, and the others
		// follow at 10 and 12
		{tafla.Align2, []byte{2, 4, 7, 0, 3, 6, 8, 10, 1, 10, 1, 11, 1, 12}},
		// Two bytes after each item but the last bring the next to 12 and 16,
		// within the end of the one before, which counts from the count
		{tafla.Align4, []byte{2, 4, 7, 0, 3, 8, 12, 14, 1, 10, 0, 0, 1, 11, 0, 0, 1, 12}},
		// Six bytes after each item but the last bring the next to 16 and 24
		{tafla.Align8, []byte{
			2, 4, 7, 0, 3, 12, 20, 22,
			1, 10, 0, 0, 0, 0, 0, 0,
			1, 11, 0, 0, 0, 0, 0, 0,
			1, 12,
		}},
	}

	for _, example := range examples {
		items := []tables.Nested{tagged(tafla.Uint8, 10), tagged(tafla.Uint8, 11), tagged(tafla.Uint8, 12)}
		table := tables.Table{
			Layout: tables.Headerless(tafla.Uint8),
			Fields: []tables.Field{tables.Uint8(7), tables.Vector{Items: items, Alignment: example.alignment}},
		}

		writesAndReads(t, "aligned to "+alignmentName(example.alignment), table, example.expected)
	}
}

func alignmentName(alignment tafla.Alignment) string {
	return string(rune('0' + alignment))
}

// A vector of no items has no item to align, so it isn't padded, though its
// count lies at 3, and a vector of one item is padded only before its count
func TestPadsAnAlignedVectorOfNoItemsNotAtAllAndOfOneItemOnlyBeforeItsCount(t *testing.T) {
	for _, alignment := range []tafla.Alignment{tafla.Align2, tafla.Align4, tafla.Align8} {
		empty := tables.Table{
			Layout: tables.Headerless(tafla.Uint8),
			Fields: []tables.Field{tables.Uint8(7), tables.Vector{Alignment: alignment}, tables.Uint8(9)},
		}
		writesAndReads(t, "no items, aligned to "+alignmentName(alignment), empty, []byte{3, 4, 5, 7, 0, 9})

		// Three offsets and the uint8 take 4 bytes, and the count and end 2,
		// so the item would start at 6: 2 bytes bring it to 8, and none to 6
		single := tables.Table{
			Layout: tables.Headerless(tafla.Uint8),
			Fields: []tables.Field{
				tables.Uint8(7),
				tables.Vector{Items: []tables.Nested{tagged(tafla.Uint8, 10)}, Alignment: alignment},
				tables.Uint8(9),
			},
		}
		expected := []byte{3, 6, 10, 7, 0, 0, 1, 4, 1, 10, 9}
		if alignment == tafla.Align2 {
			expected = []byte{3, 4, 8, 7, 1, 4, 1, 10, 9}
		}
		writesAndReads(t, "one item, aligned to "+alignmentName(alignment), single, expected)
	}
}

// Whatever its items, of any layout and from their builders or their bytes
func TestAVectorAlignedTo1HoldsTheBytesOfOneThatIsntAligned(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		layout := tables.Layouts().Draw(t, "layout")
		drawn := rapid.SliceOfN(tables.TablesOf(tables.Layouts()), 0, 3).Draw(t, "items")
		headerless := rapid.Bool().Draw(t, "headerless")

		items := make([]tables.Nested, len(drawn))
		for index, item := range drawn {
			items[index] = tables.Nested{From: rapid.SampledFrom([]tables.Source{tables.FromBuilder, tables.FromBytes}).Draw(t, "from"), Table: item}
			if headerless {
				// Items that the writers write too, in place
				item = item.WithoutNestedHeaders()
				item.Layout, item.Version = tables.Headerless(item.Layout.OffsetType), 0
				items[index] = tables.Nested{From: tables.FromBuilder, Table: item}
			}
		}
		holding := func(alignment tafla.Alignment) tables.Table {
			vector := tables.Vector{Items: items, Alignment: alignment}
			return tables.Table{Layout: layout, Fields: []tables.Field{tables.Uint8(1), vector, tables.String("after")}}
		}

		unaligned, err := holding(0).Bytes()
		if err != nil {
			t.Skip("the table doesn't fit")
		}

		for _, write := range writes {
			if !headerless && write.name != "TableBuilder" {
				continue
			}
			if written, err := write.write(holding(tafla.Align1)); err != nil || !bytes.Equal(written, unaligned) {
				t.Fatalf("%s: wrote % x, %v\nrather than % x", write.name, written, err, unaligned)
			}
		}
	})
}

// series returns a table of uint32 offsets of an odd length: two offsets, an
// array of float64s, which is padded so that its elements start at 16 from
// the table's start, and a uint8
func series(values []float64, id uint8) tables.Nested {
	return tables.Nested{From: tables.FromBuilder, Table: tables.Table{
		Layout: tables.Headerless(tafla.Uint32),
		Fields: []tables.Field{tables.Float64Array(values), tables.Uint8(id)},
	}}
}

// In a vector that isn't aligned, the first item happens to start at 16 and
// the second, after the first one's 33 bytes, at 49, so its array is copied.
// Aligned to 8, the second starts at 56, and both arrays are read in place.
func TestReadsTheArraysOfAnAlignedVectorsItemsInPlace(t *testing.T) {
	items := []tables.Nested{series([]float64{1.5, -2}, 1), series([]float64{0.25, 3}, 2)}

	for _, alignment := range []tafla.Alignment{0, tafla.Align8} {
		table := tables.Table{
			Layout: tables.Headerless(tafla.Uint32),
			Fields: []tables.Field{tables.Vector{Items: items, Alignment: alignment}},
		}
		// At an address that's a multiple of 8
		built := tables.AtByteOffset(must(table.Bytes()), 0)

		reader := tafla.NewTableReader(built, table.TableLayout())
		vector := must(reader.GetVector(must(reader.RootOffset(0))))
		for index := range vector.Len() {
			item := tafla.NewTableReader(must(vector.GetTable(index, tafla.Uint32)), table.TableLayout())
			values := must(item.GetFloat64Array(must(item.RootOffset(0))))

			slice, inPlace := values.AsSlice()
			expected := readsInPlace && (index == 0 || alignment == tafla.Align8)
			if inPlace != expected {
				t.Errorf("aligned to %d, item %d: in place: %v", alignment, index, inPlace)
			}
			if inPlace && &slice[0] != (*float64)(unsafe.Pointer(&values.Bytes()[0])) {
				t.Errorf("aligned to %d, item %d: the slice is a copy", alignment, index)
			}
			if !equalBits(values.Slice(), []float64(items[index].Table.Fields[0].(tables.Float64Array))) {
				t.Errorf("aligned to %d, item %d: read %v", alignment, index, values.Slice())
			}
		}
	}
}

// A table whose items fill it to the last byte that its offset type
// addresses, where they aren't aligned, is too long by the padding alone
// where they are. An alignment that needs no padding writes the same bytes.
//
// uint8: an offset, the count and two ends, and items of 16 and 235 bytes,
// are 255 bytes. The first item starts at 4, which 8 pads by 4 bytes.
//
// uint16: an offset, the count and two ends, and items of 5 and 65,522
// bytes, are 65,535 bytes. The first item starts at 8, and the second at
// 13, which 2 pads by a byte and 4 and 8 by 3.
func TestRejectsATableThatThePaddingOfAnAlignedVectorAloneMakesTooLong(t *testing.T) {
	examples := []struct {
		offsetType tafla.OffsetType
		lengths    [2]int
		alignment  tafla.Alignment
		// The table's length where it's too long, and 0 where it fits
		tooLong uint64
	}{
		{tafla.Uint8, [2]int{16, 235}, tafla.Align1, 0},
		{tafla.Uint8, [2]int{16, 235}, tafla.Align2, 0},
		{tafla.Uint8, [2]int{16, 235}, tafla.Align4, 0},
		{tafla.Uint8, [2]int{16, 235}, tafla.Align8, 259},
		{tafla.Uint16, [2]int{5, 65522}, tafla.Align1, 0},
		{tafla.Uint16, [2]int{5, 65522}, tafla.Align2, 65536},
		{tafla.Uint16, [2]int{5, 65522}, tafla.Align4, 65538},
		{tafla.Uint16, [2]int{5, 65522}, tafla.Align8, 65538},
	}

	for _, example := range examples {
		items := []tables.Nested{
			longTable(example.offsetType, example.lengths[0]),
			longTable(example.offsetType, example.lengths[1]),
		}
		holding := func(alignment tafla.Alignment) tables.Table {
			return tables.Table{
				Layout: tables.Headerless(example.offsetType),
				Fields: []tables.Field{tables.Vector{Items: items, Alignment: alignment}},
			}
		}

		unaligned := must(holding(0).Bytes())
		if len(unaligned) != int(example.offsetType.MaxValue()) {
			t.Fatalf("%v: the table that isn't aligned is %d bytes", example.offsetType, len(unaligned))
		}

		// The vector is the table's only field, so TableBuilder's setter and
		// the sizer name the same field and length
		expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: example.tooLong, OffsetType: example.offsetType}
		for _, write := range writes {
			written, err := write.write(holding(example.alignment))
			switch {
			case example.tooLong == 0 && (err != nil || !bytes.Equal(written, unaligned)):
				t.Errorf("%v, aligned to %d, %s: wrote %d bytes, %v", example.offsetType, example.alignment, write.name, len(written), err)
			case example.tooLong != 0 && !sameError(err, expected):
				t.Errorf("%v, aligned to %d, %s: %v rather than %v", example.offsetType, example.alignment, write.name, err, expected)
			}
		}
	}
}

// The vector that failed is left out of the builder, with the alignment
// that it would have given the table: the same items then fit without it,
// and the table is nested without padding
func TestAnAlignedVectorTooLongLeavesTheBuilderAsItWas(t *testing.T) {
	first := must(longTable(tafla.Uint8, 16).Build())
	second := must(longTable(tafla.Uint8, 235).Build())

	build := func(failFirst bool) []byte {
		builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}.WithOffsetType(tafla.Uint8)))
		if failFirst {
			expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: 259, OffsetType: tafla.Uint8}
			if err := builder.SetVectorAligned(tafla.Align8, first, second); !sameError(err, expected) {
				t.Fatalf("%v rather than %v", err, expected)
			}
		}
		check(t, builder.SetVector(first, second))

		// Nested after a byte, which a table aligned to 8 would be padded
		// after
		parent := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
		check(t, parent.SetUint8(1))
		check(t, parent.SetTable(builder))

		return must(parent.Bytes())
	}

	if failed, built := build(true), build(false); !bytes.Equal(failed, built) {
		t.Errorf("after a vector that failed, wrote % x\nrather than % x", failed, built)
	}
}

// An item's length is limited by its own offset type, and the padding after
// it is its parent's: an item of 255 bytes of uint8 offsets is written
// before another, with a byte of padding within its end, and one of 256
// bytes fails with its own length, whatever follows it
func TestAnItemAsLongAsItsOffsetTypeAddressesIsntChargedForThePaddingAfterIt(t *testing.T) {
	for _, parent := range []tafla.OffsetType{tafla.Uint16, tafla.Uint32} {
		holding := func(length int) tables.Table {
			items := []tables.Nested{longTable(tafla.Uint8, length), tagged(tafla.Uint8, 5)}
			return tables.Table{
				Layout: tables.Headerless(parent),
				Fields: []tables.Field{tables.Vector{Items: items, Alignment: tafla.Align8}, tables.Uint8(2)},
			}
		}

		table := holding(255)
		built := must(table.Bytes())
		for _, write := range writes {
			if written, err := write.write(table); err != nil || !bytes.Equal(written, built) {
				t.Errorf("%v, %s: wrote %d bytes, %v", parent, write.name, len(written), err)
			}
		}
		if read, err := tables.ReadTable(built, table); err != nil || !tables.Equal(read, table) {
			t.Errorf("%v: read a table of %d fields, %v", parent, len(read.Fields), err)
		}

		// Two offsets, the count and two ends are 5 offset sizes, which 8
		// pads to 16 for uint16 offsets and to 24 for uint32 ones. The first
		// item's 255 bytes and a byte of padding, the second item's 2 bytes,
		// and the uint8 follow.
		start := map[tafla.OffsetType]int{tafla.Uint16: 16, tafla.Uint32: 24}[parent]
		if len(built) != start+255+1+2+1 {
			t.Errorf("%v: wrote %d bytes", parent, len(built))
		}
		reader := tafla.NewTableReader(built, table.TableLayout())
		vector := must(reader.GetVector(must(reader.RootOffset(0))))
		if first, last := must(vector.Get(0)), must(vector.Get(1)); len(first) != 256 || first[255] != 0 || len(last) != 2 {
			t.Errorf("%v: the items are %d and %d bytes", parent, len(first), len(last))
		}

		expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: 256, OffsetType: tafla.Uint8}
		for _, write := range writes {
			if _, err := write.write(holding(256)); !sameError(err, expected) {
				t.Errorf("%v, %s: %v rather than %v", parent, write.name, err, expected)
			}
		}
	}
}

// A table that holds an aligned vector is aligned to it in turn where it's
// nested from its builder, whether or not the vector holds items, so that
// its items are aligned from the start of the table that holds it too
func TestATableThatHoldsAnAlignedVectorIsNestedAtItsAlignment(t *testing.T) {
	for _, alignment := range []tafla.Alignment{tafla.Align2, tafla.Align4, tafla.Align8} {
		for _, items := range [][]tables.Nested{nil, {tagged(tafla.Uint32, 5)}} {
			nested := tables.Nested{From: tables.FromBuilder, Table: tables.Table{
				Layout: tables.Headerless(tafla.Uint32),
				Fields: []tables.Field{tables.Vector{Items: items, Alignment: alignment}},
			}}
			table := tables.Table{
				Layout: tables.Headerless(tafla.Uint32),
				Fields: []tables.Field{tables.Uint8(1), tables.TableField{Nested: nested}},
			}
			built := must(table.Bytes())

			// Two offsets and the uint8 take 9 bytes
			reader := tafla.NewTableReader(built, table.TableLayout())
			expected := 9 + -9&(alignment.Bytes()-1)
			if position := must(reader.RootOffset(1)); position != expected {
				t.Errorf("aligned to %d, %d items: nested at %d rather than %d", alignment, len(items), position, expected)
			}
			writesAndReads(t, "nested, aligned to "+alignmentName(alignment), table, built)
		}
	}
}
