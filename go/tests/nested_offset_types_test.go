package tafla_test

// A nested table has an offset type of its own, which limits its own length
// and is the width of its offsets, counts and item ends. A table without a
// header and with its parent's offset type is read in place, through its
// end, and one of another offset type within its end: a vector's item up to
// the end that the vector holds for it, and a field's table up to its
// parent's end.

import (
	"bytes"
	"encoding/binary"
	"errors"
	"slices"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

// named returns a table of offsetType offsets that holds a string, nested
// from its builder
func named(offsetType tafla.OffsetType, name string) tables.Nested {
	return tables.Nested{
		From:  tables.FromBuilder,
		Table: tables.Table{Layout: tables.Headerless(offsetType), Fields: []tables.Field{tables.String(name)}},
	}
}

// readName reads the string of a table that named describes
func readName(bytes []byte, offsetType tafla.OffsetType) (string, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{}.WithOffsetType(offsetType))
	position, err := reader.RootOffset(0)
	if err != nil {
		return "", err
	}

	return reader.GetString(position)
}

func TestGetTableReadsAnItemInPlaceForItsParentsOffsetTypeAndWithinItsEndForAnother(t *testing.T) {
	for _, itemType := range tables.OffsetTypes {
		// Two items of 2 offset sizes and 3 bytes each, and a field after
		// them, in a table of uint16 offsets
		table := tables.Table{
			Layout: tables.Headerless(tafla.Uint16),
			Fields: []tables.Field{tables.Vector{Items: []tables.Nested{named(itemType, "one"), named(itemType, "two")}}, tables.Uint8(9)},
		}
		built := must(table.Bytes())
		itemLength := 2*itemType.Size() + 3

		reader := tafla.NewTableReader(built, table.TableLayout())
		vector := must(reader.GetVector(must(reader.RootOffset(0))))
		inPlace := itemType == tafla.Uint16

		var iterated [][]byte
		for item, err := range vector.Tables(itemType) {
			check(t, err)
			iterated = append(iterated, item)
		}
		if len(iterated) != 2 {
			t.Fatalf("%v: iterated over %d items", itemType, len(iterated))
		}

		for index, name := range []string{"one", "two"} {
			item := must(vector.GetTable(index, itemType))
			// In place, an item runs on to the end of the bytes, through the
			// item and the field after it
			expected := itemLength
			if inPlace {
				expected = (2-index)*itemLength + 1
			}
			if len(item) != expected || cap(item) != expected {
				t.Errorf("%v: item %d is %d bytes of %d, rather than %d", itemType, index, len(item), cap(item), expected)
			}
			if len(iterated[index]) != len(item) || &iterated[index][0] != &item[0] {
				t.Errorf("%v: Tables() finds item %d otherwise than GetTable()", itemType, index)
			}
			if read, err := readName(item, itemType); err != nil || read != name {
				t.Errorf("%v: read %q, %v", itemType, read, err)
			}
		}

		expectPanicMessage(t, "tafla: index 2 out of range of a vector of 2", func() { _, _ = vector.GetTable(2, itemType) })
		expectPanicMessage(t, "tafla: index -1 out of range of a vector of 2", func() { _, _ = vector.GetTable(-1, itemType) })
	}
}

func TestAnEndThatCutsAnItemShortFailsItsReadsOnlyWhereItsOffsetTypeIsntItsParents(t *testing.T) {
	for _, itemType := range tables.OffsetTypes {
		table := tables.Table{
			Layout: tables.Headerless(tafla.Uint16),
			Fields: []tables.Field{tables.Vector{Items: []tables.Nested{named(itemType, "one"), named(itemType, "two")}}},
		}
		built := must(table.Bytes())
		itemLength := 2*itemType.Size() + 3

		// The first item's end, after the root's offset and the count, a
		// byte early, within its string
		end := binary.LittleEndian.Uint16(built[4:])
		binary.LittleEndian.PutUint16(built[4:], end-1)

		reader := tafla.NewTableReader(built, table.TableLayout())
		vector := must(reader.GetVector(must(reader.RootOffset(0))))
		for item, err := range vector.Tables(itemType) {
			check(t, err)
			if got := must(vector.GetTable(0, itemType)); len(got) != len(item) || &got[0] != &item[0] {
				t.Errorf("%v: Tables() finds the item otherwise than GetTable()", itemType)
			}

			name, err := readName(item, itemType)
			if itemType == tafla.Uint16 {
				// In place, the item's reads reach past its end
				if err != nil || name != "one" {
					t.Errorf("%v: read %q, %v in place", itemType, name, err)
				}
			} else {
				width := itemType.Size()
				expected := &tafla.DecodeError{Kind: tafla.OutOfRange, Position: 2 * width, ByteLength: 3, Available: itemLength - 1}
				expectError(t, err, expected)
			}
			break
		}

		// An end before the item's start, and one past the bytes, fail
		// whichever way the item is read
		binary.LittleEndian.PutUint16(built[4:], end+uint16(itemLength)+1)
		vector = must(reader.GetVector(must(reader.RootOffset(0))))
		var decodeError *tafla.DecodeError
		if _, err := vector.GetTable(0, itemType); !errors.As(err, &decodeError) || decodeError.Kind != tafla.OutOfRange {
			t.Errorf("%v: %v rather than OutOfRange", itemType, err)
		}
		if _, err := vector.GetTable(1, itemType); !errors.As(err, &decodeError) || decodeError.Kind != tafla.ItemEndsBeforeStart {
			t.Errorf("%v: %v rather than ItemEndsBeforeStart", itemType, err)
		}
		index := 0
		for _, err := range vector.Tables(itemType) {
			if _, getErr := vector.GetTable(index, itemType); !sameError(err, getErr) {
				t.Errorf("%v: Tables() fails with %v where GetTable() fails with %v", itemType, err, getErr)
			}
			index++
		}
	}
}

// The writer writes a table of another offset type in place: its parent
// writes the field's offset, in its own offset type, and the table's
// offsets and counts are of the table's. The sizer counts it the same way,
// and both return to the parent's offset type for the fields after it.
func TestWritesANestedTableOfItsOwnOffsetTypeInPlace(t *testing.T) {
	// A table of uint8 offsets, of a uint8 and a string, in a table of
	// uint32 offsets, before a uint8 and a string
	sizer := must(tafla.NewTableSizer(3, tafla.TableLayout{}))
	sizer.AddTable(tafla.Align1)
	nested := sizer.StartTableWithOffsetType(2, tafla.Uint8)
	sizer.AddUint8()
	sizer.AddString("ab")
	sizer.EndTable(nested)
	sizer.AddUint8()
	sizer.AddString("c")

	writer := must(sizer.Writer())
	writer.SetTable(0, tafla.Align1)
	parent := writer.StartTableWithOffsetType(2, tafla.Uint8)
	writer.SetUint8(0, 7)
	writer.SetString(1, "ab")
	writer.EndTable(parent)
	writer.SetUint8(1, 9)
	writer.SetString(2, "c")

	expected := []byte{
		12, 0, 0, 0, 18, 0, 0, 0, 19, 0, 0, 0,
		2, 3, 7, 2, 'a', 'b',
		9,
		1, 0, 0, 0, 'c',
	}
	if written := must(writer.Bytes()); !bytes.Equal(written, expected) {
		t.Errorf("wrote % x", written)
	}

	table := tables.Table{Layout: tables.Headerless(tafla.Uint32), Fields: []tables.Field{
		tables.TableField{Nested: tables.Nested{From: tables.FromBuilder, Table: tables.Table{
			Layout: tables.Headerless(tafla.Uint8),
			Fields: []tables.Field{tables.Uint8(7), tables.String("ab")},
		}}},
		tables.Uint8(9),
		tables.String("c"),
	}}
	if built := must(table.Bytes()); !bytes.Equal(built, expected) {
		t.Errorf("built % x", built)
	}
	if read, err := tables.ReadTable(expected, table); err != nil || !tables.Equal(read, table) {
		t.Errorf("read %+v, %v", read, err)
	}
}

// longTable returns a table of offsetType offsets that is length bytes
// long: an offset, a count and bytes
func longTable(offsetType tafla.OffsetType, length int) tables.Nested {
	return tables.Nested{From: tables.FromBuilder, Table: tables.Table{
		Layout: tables.Headerless(offsetType),
		Fields: []tables.Field{tables.Uint8Array(make([]byte, length-2*offsetType.Size()))},
	}}
}

// writes are the ways that the tests write a table: TableBuilder, and the
// sizer and the writer, with a call for each field and with the fields of
// fixed size laid out
var writes = []struct {
	name  string
	write func(table tables.Table) ([]byte, error)
	// Whether a table too long fails at the field that makes it so, as
	// TableBuilder's setters fail, rather than with all its fields, as the
	// sizer fails
	checksEachField bool
}{
	{"TableBuilder", tables.Table.Bytes, true},
	{"TableWriter", tables.Table.Write, false},
	{"TableWriter, laid out", func(table tables.Table) ([]byte, error) { return table.WriteLaidOut(nil) }, false},
}

// A nested table's length is limited by its own offset type, whatever its
// parent's: 255 bytes for uint8 and 65,535 for uint16
func TestANestedTableAsLongAsItsOffsetTypeAddressesIsWrittenAndOneAByteLongerFails(t *testing.T) {
	for _, offsetType := range []tafla.OffsetType{tafla.Uint8, tafla.Uint16} {
		maxLength := int(offsetType.MaxValue())
		holding := func(nested tables.Nested) []tables.Table {
			return []tables.Table{
				{Layout: tables.Headerless(tafla.Uint32), Fields: []tables.Field{tables.Uint8(1), tables.TableField{Nested: nested}, tables.Uint8(2)}},
				{Layout: tables.Headerless(tafla.Uint32), Fields: []tables.Field{tables.Vector{Items: []tables.Nested{nested, nested}}, tables.Uint8(2)}},
			}
		}

		for _, table := range holding(longTable(offsetType, maxLength)) {
			built := must(table.Bytes())
			for _, write := range writes {
				if written, err := write.write(table); err != nil || !bytes.Equal(written, built) {
					t.Errorf("%v, %s: wrote %d bytes, %v", offsetType, write.name, len(written), err)
				}
			}
			if read, err := tables.ReadTable(built, table); err != nil || !tables.Equal(read, table) {
				t.Errorf("%v: read a table of %d fields, %v", offsetType, len(read.Fields), err)
			}
		}

		// The nested table's only field makes it too long, and is its last
		expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: uint64(maxLength) + 1, OffsetType: offsetType}
		for _, table := range holding(longTable(offsetType, maxLength+1)) {
			for _, write := range writes {
				if _, err := write.write(table); !sameError(err, expected) {
					t.Errorf("%v, %s: %v rather than %v", offsetType, write.name, err, expected)
				}
			}
		}
	}
}

// A table that fits in its own offset type fails where the table that
// holds it, of a narrower one, is too long for its own: both are nested in
// a table of uint32 offsets, which has room for them.
//
// TableBuilder checks the parent's length as each field is set, so its error
// names the field that makes the parent too long, with the length that it
// makes it. The sizer checks a table's length once, with every field added,
// so the writers' error names the parent's last field, with the length of
// all its fields.
func TestANestedTableThatFitsFailsWhereItsParentIsTooLongForANarrowerOffsetType(t *testing.T) {
	for _, offsetType := range []tafla.OffsetType{tafla.Uint8, tafla.Uint16} {
		maxLength := int(offsetType.MaxValue())
		width := offsetType.Size()
		wider := tafla.Uint32
		if offsetType == tafla.Uint8 {
			wider = tafla.Uint16
		}

		// A parent of length bytes: its three offsets, a uint8, the wider
		// table, and a uint8 after it
		holding := func(length int) tables.Table {
			parent := tables.Nested{From: tables.FromBuilder, Table: tables.Table{
				Layout: tables.Headerless(offsetType),
				Fields: []tables.Field{tables.Uint8(1), tables.TableField{Nested: longTable(wider, length-3*width-2)}, tables.Uint8(3)},
			}}
			return tables.Table{Layout: tables.Headerless(tafla.Uint32), Fields: []tables.Field{tables.Vector{Items: []tables.Nested{parent}}, tables.Uint8(2)}}
		}

		table := holding(maxLength)
		built := must(table.Bytes())
		for _, write := range writes {
			if written, err := write.write(table); err != nil || !bytes.Equal(written, built) {
				t.Errorf("%v, %s: wrote %d bytes, %v", offsetType, write.name, len(written), err)
			}
		}
		if read, err := tables.ReadTable(built, table); err != nil || !tables.Equal(read, table) {
			t.Errorf("%v: read a table of %d fields, %v", offsetType, len(read.Fields), err)
		}

		// A byte longer, the parent's last field makes it too long, which
		// every way names. Two bytes longer, the wider table does, which only
		// TableBuilder names, with the parent's length up to its end.
		for _, excess := range []int{1, 2} {
			length := uint64(maxLength + excess)
			bySetter := &tafla.BuildError{Kind: tafla.TooLong, Index: 3 - excess, Length: uint64(maxLength) + 1, OffsetType: offsetType}
			bySizer := &tafla.BuildError{Kind: tafla.TooLong, Index: 2, Length: length, OffsetType: offsetType}

			for _, write := range writes {
				expected := bySizer
				if write.checksEachField {
					expected = bySetter
				}
				if _, err := write.write(holding(int(length))); !sameError(err, expected) {
					t.Errorf("%v, %s, %d too long: %v rather than %v", offsetType, write.name, excess, err, expected)
				}
			}
		}
	}
}

// sizedWithNested returns a sizer of a table of rootType offsets that holds
// a vector of tables of nestedType offsets, each of two fields and of one
// of lengths bytes, and then an array of structs of structSize bytes
func sizedWithNested(rootType, nestedType tafla.OffsetType, structSize int, lengths ...int) tafla.TableSizer {
	sizer := must(tafla.NewTableSizer(2, tafla.TableLayout{}.WithOffsetType(rootType)))
	sizer.AddVector(len(lengths))
	for _, length := range lengths {
		// The table's two offsets, a uint8, and an array's count and bytes
		width := nestedType.Size()
		parent := sizer.StartTableWithOffsetType(2, nestedType)
		sizer.AddUint8()
		sizer.AddUint8Array(length - 3*width - 1)
		sizer.EndTable(parent)
	}
	sizer.AddStructArray(1, structSize, tafla.Align1)

	return sizer
}

// The sizer checks a table that it started with an offset type of its own
// when the table ends: its length fails with the table's last field, the
// length of all its fields and its own offset type, whatever the parent's
func TestTheSizerChecksANestedTablesLengthAgainstItsOwnOffsetType(t *testing.T) {
	for _, nestedType := range []tafla.OffsetType{tafla.Uint8, tafla.Uint16} {
		maxLength := int(nestedType.MaxValue())
		tooLong := &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: uint64(maxLength) + 1, OffsetType: nestedType}

		for _, rootType := range tables.OffsetTypes {
			if rootType == nestedType {
				continue
			}

			// At its limit, a table fails only where its parent, of a
			// narrower offset type, has no room for it: with the parent's
			// error, of its last field and of all its fields
			fits := sizedWithNested(rootType, nestedType, 1, maxLength)
			length, err := fits.ByteLength()
			rootLength := 2*rootType.Size() + 2*rootType.Size() + maxLength + rootType.Size() + 1
			if uint32(rootLength) > rootType.MaxValue() {
				expectError(t, err, &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: uint64(rootLength), OffsetType: rootType})
			} else if err != nil || length != rootLength {
				t.Errorf("%v in %v: sized %d bytes, %v, rather than %d", nestedType, rootType, length, err, rootLength)
			}

			// A byte longer, it fails with its own error, whether or not
			// its parent has room for it, and so does its writer
			sizer := sizedWithNested(rootType, nestedType, 1, maxLength+1)
			expectError(t, second(sizer.ByteLength()), tooLong)
			expectError(t, second(sizer.ByteLength()), tooLong)
			expectError(t, second(sizer.Writer()), tooLong)
			reused := []byte{0xa5, 0xa5}
			if writer, err := sizer.AppendWriter(reused[:1]); !sameError(err, tooLong) || !bytes.Equal(reused, []byte{0xa5, 0xa5}) {
				t.Errorf("%v in %v: a writer %+v, %v, and bytes % x", nestedType, rootType, writer, err, reused)
			}

			// The first table that's too long fails, after ones that fit and
			// before others that don't
			sizer = sizedWithNested(rootType, nestedType, 1, maxLength, maxLength+1, maxLength+9, maxLength)
			expectError(t, second(sizer.ByteLength()), tooLong)

			// An array of 0-byte structs fails, whether or not a table is
			// too long
			sizer = sizedWithNested(rootType, nestedType, 0, maxLength+1)
			expectError(t, second(sizer.ByteLength()), &tafla.BuildError{Kind: tafla.NotWholeStructs})
		}
	}
}

// A table of an offset type of its own that holds another is checked
// against its own, and the one in it against that one's: the innermost
// table that's too long ends first, so its error is the sizer's
func TestTheSizerChecksTablesOfTheirOwnOffsetTypesNestedInEachOther(t *testing.T) {
	// A table of uint8 offsets that holds a string and a table of uint16
	// offsets, of an array of inner bytes after its offset and count, in a
	// table of uint32 offsets
	sized := func(inner int) tafla.TableSizer {
		sizer := must(tafla.NewTableSizer(1, tafla.TableLayout{}))
		sizer.AddTable(tafla.Align1)
		outer := sizer.StartTableWithOffsetType(2, tafla.Uint8)
		sizer.AddString("ab")
		sizer.AddTable(tafla.Align1)
		nested := sizer.StartTableWithOffsetType(1, tafla.Uint16)
		sizer.AddUint8Array(inner)
		sizer.EndTable(nested)
		sizer.EndTable(outer)

		return sizer
	}

	// The root's offset, and the outer table's two offsets, its string of a
	// count and two bytes, and the inner table of an offset, a count and its
	// bytes
	sizer := sized(246)
	if length, err := sizer.ByteLength(); length != 4+255 || err != nil {
		t.Errorf("sized %d bytes, %v", length, err)
	}

	sizer = sized(247)
	expectError(t, second(sizer.ByteLength()), &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 256, OffsetType: tafla.Uint8})

	sizer = sized(65532)
	expectError(t, second(sizer.ByteLength()), &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: 65536, OffsetType: tafla.Uint16})
}

// itemBounds returns where item index of the vector at position starts and
// ends in bytes, from its count and ends of width bytes each
func itemBounds(bytes []byte, position, width, index int) (start, end int) {
	slot := func(at int) int {
		value := 0
		for byteIndex := range width {
			value |= int(bytes[position+at*width+byteIndex]) << (8 * byteIndex)
		}
		return value
	}

	start = (slot(0) + 1) * width
	if index > 0 {
		start = slot(index)
	}

	return position + start, position + slot(index+1)
}

// An item of another offset type than its vector's table is bounded by its
// end. Whatever its bytes hold, reading it, with its nested tables and
// every kind of field, gives the same values or the same error whatever
// lies after its end: the items and fields after it, other bytes, or none.
func TestACorruptedItemOfAnotherOffsetTypeReadsTheSameWhateverLiesAfterIt(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		layout := tables.Layouts().Draw(t, "layout")
		others := slices.DeleteFunc(slices.Clone(tables.OffsetTypes), func(offsetType tafla.OffsetType) bool {
			return offsetType == layout.OffsetType
		})
		itemType := rapid.SampledFrom(others).Draw(t, "itemType")
		items := rapid.SliceOfN(tables.TablesOf(rapid.Just(tables.Headerless(itemType))), 1, 3).Draw(t, "items")

		vector := tables.Vector{Items: make([]tables.Nested, len(items))}
		for index, item := range items {
			vector.Items[index] = tables.Nested{From: tables.FromBuilder, Table: item}
		}
		table := tables.Table{Layout: layout, Fields: []tables.Field{tables.Uint8(1), vector, tables.String("after")}}
		built, err := table.Bytes()
		if err != nil {
			t.Skip("the table doesn't fit")
		}

		index := rapid.IntRange(0, len(items)-1).Draw(t, "item")
		reader := tafla.NewTableReader(built, table.TableLayout())
		position := must(reader.RootOffset(1))
		start, end := itemBounds(built, position, layout.OffsetType.Size(), index)
		tables.CorruptWithin(t, built[start:end])

		read := func(bytes []byte) (tables.Table, error) {
			reader := tafla.NewTableReader(bytes, table.TableLayout())
			item, err := must(reader.GetVector(must(reader.RootOffset(1)))).GetTable(index, itemType)
			if err != nil {
				return tables.Table{}, err
			}
			if len(item) != end-start {
				t.Fatalf("an item of %d bytes, rather than %d", len(item), end-start)
			}
			return tables.ReadTable(item, items[index])
		}
		expected, expectedErr := read(built)
		checkReadError(t, expectedErr)

		for _, after := range tables.BytesAfter(t, len(built)-end) {
			item, err := read(slices.Concat(built[:end], after))
			if !sameError(err, expectedErr) || err == nil && !tables.Equal(item, expected) {
				t.Fatalf("read %+v, %v\nrather than %+v, %v with % x after the item", item, err, expected, expectedErr, after)
			}
		}
	})
}

// The sizer and the writer, started with each nested table's offset type,
// write any table whose nested tables have other offset types than their
// parents, narrower and wider, as TableBuilder writes it, and it reads back
func TestWritesTablesNestedInTablesOfOtherOffsetTypesAsTableBuilderDoes(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := mixedOffsetTypes(t, tables.Layouts().Draw(t, "layout"), 2)
		built, err := table.Bytes()
		if err != nil {
			t.Skip("the table doesn't fit")
		}

		for _, write := range writes {
			if written, err := write.write(table); err != nil || !bytes.Equal(written, built) {
				t.Fatalf("%s: wrote % x, %v\nrather than % x", write.name, written, err, built)
			}
		}
		if recorded, err := table.BytesInPlace(); err != nil || !bytes.Equal(recorded, built) {
			t.Fatalf("recorded % x, %v\nrather than % x", recorded, err, built)
		}

		byteOffset := rapid.IntRange(0, 7).Draw(t, "byteOffset")
		read, err := tables.ReadTable(tables.AtByteOffset(built, byteOffset), table)
		if err != nil || !tables.Equal(read, table) {
			t.Fatalf("read %+v, %v\nrather than %+v", read, err, table)
		}
	})
}

// mixedOffsetTypes draws a table of layout that holds values, a table and a
// vector of tables, aligned or not, depth deep, each of another offset type
// than the table that holds it
func mixedOffsetTypes(t *rapid.T, layout tables.Layout, depth int) tables.Table {
	values := tables.TablesOf(rapid.Just(tables.Headerless(layout.OffsetType))).Draw(t, "values").WithoutNestedHeaders()
	table := tables.Table{Layout: layout, Fields: values.Fields[:min(len(values.Fields), 2)]}
	if depth == 0 {
		return table
	}

	nested := func() tables.Nested {
		others := slices.DeleteFunc(slices.Clone(tables.OffsetTypes), func(offsetType tafla.OffsetType) bool {
			return offsetType == layout.OffsetType
		})
		offsetType := rapid.SampledFrom(others).Draw(t, "offsetType")
		return tables.Nested{From: tables.FromBuilder, Table: mixedOffsetTypes(t, tables.Headerless(offsetType), depth-1)}
	}

	items := make([]tables.Nested, rapid.IntRange(0, 2).Draw(t, "items"))
	for index := range items {
		items[index] = nested()
	}
	vector := tables.Vector{Items: items, Alignment: tables.ItemAlignments().Draw(t, "item alignment")}
	table.Fields = append(table.Fields, tables.TableField{Nested: nested()}, vector)

	return table
}
