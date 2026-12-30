package tables

import (
	"encoding/binary"

	tafla "github.com/snovader/tafla/go"
)

// Writes tables as code that lays out their fields of fixed size itself
// does, as the code that tafla-gen generates for Go does: a table's first
// such fields with TableSizer.AddFields and TableWriter.ReserveFields, nested
// tables of only such fields with AddTableBytes and ReserveTableBytes, and a
// table of only such fields, and a string after them, with AppendTable.

// WriteLaidOut writes the table after dst, laying out its fields of fixed
// size itself. The tables nested in it are written in place, each in its own
// offset type, so they must have no header, as WithoutNestedHeaders and
// NestedInPlace make them.
func (t Table) WriteLaidOut(dst []byte) ([]byte, error) {
	width := t.Layout.OffsetType.Size()
	first := leadingFixed(t.Fields)
	rest := t.Fields[first:]
	if _, isString := lastOf(rest).(String); len(rest) == 0 || len(rest) == 1 && isString {
		return t.appendLaidOut(dst, first)
	}

	sizer, err := t.Sizer()
	if err != nil {
		return nil, err
	}
	fixed := fixedLength(t.Fields[:first])
	sizer.AddFields(first, fixed)
	for _, field := range rest {
		addLaidOut(&sizer, field, t.Layout.OffsetType)
	}

	writer, err := sizer.AppendWriter(dst)
	if err != nil {
		return nil, err
	}
	putFixed(writer.ReserveFields(fixed), t.Layout.HeaderSize(), len(t.Fields), t.Fields[:first], width)
	for index, field := range rest {
		writeLaidOut(&writer, first+index, field, t.Layout.OffsetType)
	}

	return writer.Bytes()
}

// appendLaidOut writes the table, whose fields after its first fields of
// fixed size are at most a string, with AppendTable
func (t Table) appendLaidOut(dst []byte, first int) ([]byte, error) {
	width := t.Layout.OffsetType.Size()
	header := t.Layout.HeaderSize()
	end := header + len(t.Fields)*width + fixedLength(t.Fields[:first])
	length := uint64(end)
	value, hasString := lastOf(t.Fields[first:]).(String)
	if hasString {
		length += uint64(width + len(value))
	}

	whole, table, err := tafla.AppendTable(dst, len(t.Fields), t.TableLayout(), length)
	if err != nil {
		return nil, err
	}

	putFixed(table, header, len(t.Fields), t.Fields[:first], width)
	if hasString {
		putOffset(table, header+first*width, width, end)
		putOffset(table, end, width, len(value))
		copy(table[end+width:], value)
	}

	return whole, nil
}

// addLaidOut adds a field of a table of offsetType offsets, as Add does, with
// the tables nested in it laid out
func addLaidOut(sizer *tafla.TableSizer, field Field, offsetType tafla.OffsetType) {
	switch value := field.(type) {
	case TableField:
		sizer.AddTable(FieldAlignment(value))
		value.Nested.Table.addNestedLaidOut(sizer, offsetType)
	case Vector:
		// Only the items of a vector that isn't aligned follow each other
		// without padding, as AddTableBytes adds them
		sizer.AddVector(len(value.Items))
		if length, ok := sameFixedLength(value.Items); ok && value.ItemAlignment() == tafla.Align1 {
			sizer.AddTableBytes(len(value.Items), length)
			return
		}
		for _, item := range value.Items {
			if value.Alignment != 0 {
				sizer.AddTable(value.Alignment)
			}
			item.Table.addNestedLaidOut(sizer, offsetType)
		}
	default:
		Add(sizer, field, offsetType)
	}
}

// addNestedLaidOut adds a nested table to the sizer of its parent, of the
// offset type parent: whole, when its fields all have fixed sizes, and
// otherwise its first such fields together and then the others, in its own
// offset type, as addNested starts it.
func (t Table) addNestedLaidOut(sizer *tafla.TableSizer, parent tafla.OffsetType) {
	first := leadingFixed(t.Fields)
	if first == len(t.Fields) {
		sizer.AddTableBytes(1, t.fixedTableLength())
		return
	}

	start := t.startSizing(sizer, parent)
	sizer.AddFields(first, fixedLength(t.Fields[:first]))
	for _, field := range t.Fields[first:] {
		addLaidOut(sizer, field, t.Layout.OffsetType)
	}
	sizer.EndTable(start)
}

func writeLaidOut(writer *tafla.TableWriter, index int, field Field, offsetType tafla.OffsetType) {
	switch value := field.(type) {
	case TableField:
		writer.SetTable(index, FieldAlignment(value))
		value.Nested.Table.writeNestedLaidOut(writer, offsetType)
	case Vector:
		count := len(value.Items)
		if value.Alignment != 0 {
			vector := writer.SetVectorAligned(index, count, value.Alignment)
			for item, nested := range value.Items {
				nested.Table.writeNestedLaidOut(writer, offsetType)
				writer.SetItemEndAligned(vector, item, count, value.Alignment)
			}
			return
		}

		vector := writer.SetVector(index, count)
		for item, nested := range value.Items {
			nested.Table.writeNestedLaidOut(writer, offsetType)
			writer.SetItemEnd(vector, item)
		}
	default:
		Write(writer, index, field, offsetType)
	}
}

func (t Table) writeNestedLaidOut(writer *tafla.TableWriter, parent tafla.OffsetType) {
	width := t.Layout.OffsetType.Size()
	first := leadingFixed(t.Fields)
	if first == len(t.Fields) {
		table := writer.ReserveTableBytes(t.fixedTableLength())
		putFixed(table, 0, len(t.Fields), t.Fields, width)
		return
	}

	start := t.startNested(writer, parent)
	putFixed(writer.ReserveFields(fixedLength(t.Fields[:first])), 0, len(t.Fields), t.Fields[:first], width)
	for index, field := range t.Fields[first:] {
		writeLaidOut(writer, first+index, field, t.Layout.OffsetType)
	}
	writer.EndTable(start)
}

// fixedTableLength returns the byte length of a nested table of only fields
// of fixed size: its offsets, of its own offset type, and its fields
func (t Table) fixedTableLength() int {
	return len(t.Fields)*t.Layout.OffsetType.Size() + fixedLength(t.Fields)
}

// leadingFixed returns how many of the first fields have fixed sizes: a
// scalar, a bool, a struct, or a table nested in place without padding,
// whose fields all have fixed sizes
func leadingFixed(fields []Field) int {
	for index, field := range fields {
		if _, ok := fixedSize(field); !ok {
			return index
		}
	}

	return len(fields)
}

// fixedSize returns the byte length of a field of fixed size, or false for
// any other field. A nested table's offsets are of its own offset type, and
// it's of fixed size only where that type addresses its length, as the
// generator lays out only the tables that fit.
func fixedSize(field Field) (int, bool) {
	switch value := field.(type) {
	case Bool:
		return 1, true
	case Struct:
		return StructSize(StructTypes(value)), true
	case TableField:
		table := value.Nested.Table
		if value.Nested.From != FromBuilder || FieldAlignment(value) != tafla.Align1 || !table.isFixed() {
			return 0, false
		}
		return table.fixedTableLength(), true
	case Int8, Uint8, Int16, Uint16, Int32, Uint32, Int64, Uint64, Float16, Float32, Float64:
		return ScalarTypeOf(value).Size(), true
	default:
		return 0, false
	}
}

// isFixed reports whether a nested table holds only fields of fixed size,
// within the length that its offset type addresses
func (t Table) isFixed() bool {
	return leadingFixed(t.Fields) == len(t.Fields) && uint64(t.fixedTableLength()) <= uint64(t.Layout.OffsetType.MaxValue())
}

// fixedLength returns the byte length of fields of fixed size
func fixedLength(fields []Field) int {
	length := 0
	for _, field := range fields {
		size, _ := fixedSize(field)
		length += size
	}

	return length
}

// sameFixedLength returns the byte length of tables of only fields of fixed
// size, when every one of them is such a table of the same length
func sameFixedLength(items []Nested) (int, bool) {
	length := -1
	for _, item := range items {
		if !item.Table.isFixed() {
			return 0, false
		}
		itemLength := item.Table.fixedTableLength()
		if length >= 0 && itemLength != length {
			return 0, false
		}
		length = itemLength
	}

	return length, length >= 0
}

// putFixed writes the offsets and values of a table's first fields, of fixed
// size, into its bytes, after the header of header bytes, and returns where
// they end
func putFixed(table []byte, header, fields int, fixed []Field, width int) int {
	position := header + fields*width
	for index, field := range fixed {
		putOffset(table, header+index*width, width, position)
		position = putValue(table, position, field)
	}

	return position
}

// putValue writes a field of fixed size at position, and returns where it
// ends. A nested table's offsets are of its own offset type.
func putValue(table []byte, position int, field Field) int {
	switch value := field.(type) {
	case Bool:
		table[position] = boolByte(bool(value))
		return position + 1
	case Struct:
		return position + copy(table[position:], StructBytes(value))
	case TableField:
		nested := value.Nested.Table
		return position + putFixed(table[position:], 0, len(nested.Fields), nested.Fields, nested.Layout.OffsetType.Size())
	default:
		return position + copy(table[position:], AppendScalar(nil, field))
	}
}

// putOffset writes an offset, a count or a length in width bytes
func putOffset(table []byte, position, width, value int) {
	switch width {
	case 1:
		table[position] = uint8(value)
	case 2:
		binary.LittleEndian.PutUint16(table[position:], uint16(value))
	default:
		binary.LittleEndian.PutUint32(table[position:], uint32(value))
	}
}

func lastOf(fields []Field) Field {
	if len(fields) == 0 {
		return nil
	}

	return fields[len(fields)-1]
}

// FixedFields returns the table with only its first fields of fixed size,
// which WriteLaidOut writes with AppendTable.
func (t Table) FixedFields() Table {
	first := leadingFixed(t.Fields)
	return Table{Layout: t.Layout, Version: t.Version, Fields: t.Fields[:first:first]}
}
