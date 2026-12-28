package tables

import (
	"slices"

	tafla "github.com/snovader/tafla/go"
)

// Sizes and writes tables as their descriptions set them out, with
// TableSizer and TableWriter, which write tables nested in them in place,
// each in its own offset type.

// Sizer starts a sizer of the table's layout, version and number of fields,
// with no field added.
func (t Table) Sizer() (tafla.TableSizer, error) {
	return tafla.NewTableSizer(len(t.Fields), t.TableLayout())
}

// Write sizes and writes the table. The tables nested in it are written in
// place, so they must have no header, as WithoutNestedHeaders and
// NestedInPlace make them. A nested table whose offset type differs from its
// parent's is started with that offset type.
func (t Table) Write() ([]byte, error) {
	return t.WriteAs(t, nil)
}

// WriteAs sizes the table, and writes the fields of written after dst, into
// the bytes that it sized, which fails unless they're as long as its own.
func (t Table) WriteAs(written Table, dst []byte) ([]byte, error) {
	sizer, err := t.Sizer()
	if err != nil {
		return nil, err
	}
	for _, field := range t.Fields {
		Add(&sizer, field, t.Layout.OffsetType)
	}

	writer, err := sizer.AppendWriter(dst)
	if err != nil {
		return nil, err
	}
	for index, field := range written.Fields {
		Write(&writer, index, field, t.Layout.OffsetType)
	}

	return writer.Bytes()
}

// NestedInPlace returns the table with every table nested in it made one that
// its parent reads in place, and a TableBuilder records in place: from its
// builder, without a header, and with the root's offset type.
func (t Table) NestedInPlace() Table {
	root := Headerless(t.Layout.OffsetType)
	return t.withNested(func(Layout) Layout { return root })
}

// WithoutNestedHeaders returns the table with every table nested in it made
// one that a TableWriter writes: from its builder and without a header, in
// its own offset type, which may differ from its parent's.
func (t Table) WithoutNestedHeaders() Table {
	return t.withNested(func(layout Layout) Layout { return Headerless(layout.OffsetType) })
}

// HasNestedHeaders reports whether a table nested in the table, at any
// depth, has a header, which a TableWriter can't write.
func (t Table) HasNestedHeaders() bool {
	headed := func(nested Nested) bool {
		layout := nested.Table.Layout
		return layout.Sized || layout.Versioned || nested.Table.HasNestedHeaders()
	}

	for _, field := range t.Fields {
		switch value := field.(type) {
		case TableField:
			if headed(value.Nested) {
				return true
			}
		case Vector:
			if slices.ContainsFunc(value.Items, headed) {
				return true
			}
		}
	}

	return false
}

// withNested returns the table with every table nested in it nested from its
// builder, in the layout that layoutOf returns for its own
func (t Table) withNested(layoutOf func(Layout) Layout) Table {
	fields := make([]Field, len(t.Fields))
	for index, field := range t.Fields {
		fields[index] = withNested(field, layoutOf)
	}

	return Table{Layout: t.Layout, Version: t.Version, Fields: fields, Missing: t.Missing}
}

// Alignment returns the alignment that SetTable pads the table to when given
// its builder: the largest alignment of its arrays, of scalars and of
// structs, and of its nested tables, or 1 if it has none.
func (t Table) Alignment() tafla.Alignment {
	alignment := tafla.Align1
	for _, field := range t.Fields {
		alignment = max(alignment, FieldAlignment(field))
	}

	return alignment
}

// addNested adds the fields of a nested table or vector item to the sizer of
// its parent, of the offset type parent, in its own offset type, which the
// sizer checks its length against where it isn't its parent's
func (t Table) addNested(sizer *tafla.TableSizer, parent tafla.OffsetType) {
	start := t.startSizing(sizer, parent)
	for _, field := range t.Fields {
		Add(sizer, field, t.Layout.OffsetType)
	}
	sizer.EndTable(start)
}

// startSizing starts a nested table in its parent's sizer, with its offset
// type when that isn't its parent's, as startNested starts it in the writer
func (t Table) startSizing(sizer *tafla.TableSizer, parent tafla.OffsetType) tafla.SizerParent {
	if own := t.Layout.OffsetType; own != parent {
		return sizer.StartTableWithOffsetType(len(t.Fields), own)
	}

	return sizer.StartTable(len(t.Fields))
}

// writeNested writes a nested table or vector item with the writer of its
// parent, of the offset type parent, in its own offset type
func (t Table) writeNested(writer *tafla.TableWriter, parent tafla.OffsetType) {
	start := t.startNested(writer, parent)
	for index, field := range t.Fields {
		Write(writer, index, field, t.Layout.OffsetType)
	}
	writer.EndTable(start)
}

// startNested starts a nested table, with its offset type when that isn't
// its parent's
func (t Table) startNested(writer *tafla.TableWriter, parent tafla.OffsetType) tafla.WriterParent {
	if t.Layout.Sized || t.Layout.Versioned {
		panic("a TableWriter writes nested tables without a header")
	}

	if own := t.Layout.OffsetType; own != parent {
		return writer.StartTableWithOffsetType(len(t.Fields), own)
	}

	return writer.StartTable(len(t.Fields))
}

// Add adds a field of a table of offsetType offsets to the table's sizer,
// with what decides its length.
func Add(sizer *tafla.TableSizer, field Field, offsetType tafla.OffsetType) {
	switch value := field.(type) {
	case Int8:
		sizer.AddInt8()
	case Uint8, Bool:
		sizer.AddUint8()
	case Int16:
		sizer.AddInt16()
	case Uint16:
		sizer.AddUint16()
	case Int32:
		sizer.AddInt32()
	case Uint32:
		sizer.AddUint32()
	case Int64:
		sizer.AddInt64()
	case Uint64:
		sizer.AddUint64()
	case Float16:
		sizer.AddFloat16()
	case Float32:
		sizer.AddFloat32()
	case Float64:
		sizer.AddFloat64()
	case Int8Array:
		sizer.AddInt8Array(len(value))
	case Uint8Array:
		sizer.AddUint8Array(len(value))
	case Int16Array:
		sizer.AddInt16Array(len(value))
	case Uint16Array:
		sizer.AddUint16Array(len(value))
	case Int32Array:
		sizer.AddInt32Array(len(value))
	case Uint32Array:
		sizer.AddUint32Array(len(value))
	case Int64Array:
		sizer.AddInt64Array(len(value))
	case Uint64Array:
		sizer.AddUint64Array(len(value))
	case Float16Array:
		sizer.AddFloat16Array(len(value))
	case Float32Array:
		sizer.AddFloat32Array(len(value))
	case Float64Array:
		sizer.AddFloat64Array(len(value))
	case BoolArray:
		sizer.AddBoolArray(len(value))
	case String:
		sizer.AddString(string(value))
	case StringVector:
		sizer.AddStringVector(value)
	case Absent:
		// The sizer adds nothing for an absent field
	case Struct:
		sizer.AddStruct(StructSize(StructTypes(value)))
	case StructArray:
		sizer.AddStructArray(len(value.Items), StructSize(value.Types), StructAlignment(value.Types))
	case TableField:
		sizer.AddTable(FieldAlignment(value))
		value.Nested.Table.addNested(sizer, offsetType)
	case Vector:
		// An aligned vector has no adder of its own: each item's padding is
		// added as a nested table's is
		sizer.AddVector(len(value.Items))
		for _, item := range value.Items {
			if value.Alignment != 0 {
				sizer.AddTable(value.Alignment)
			}
			item.Table.addNested(sizer, offsetType)
		}
	default:
		panic("unknown field")
	}
}

// Write writes a field as field index of the writer's table, of offsetType
// offsets.
func Write(writer *tafla.TableWriter, index int, field Field, offsetType tafla.OffsetType) {
	switch value := field.(type) {
	case Int8:
		writer.SetInt8(index, int8(value))
	case Uint8:
		writer.SetUint8(index, uint8(value))
	case Int16:
		writer.SetInt16(index, int16(value))
	case Uint16:
		writer.SetUint16(index, uint16(value))
	case Int32:
		writer.SetInt32(index, int32(value))
	case Uint32:
		writer.SetUint32(index, uint32(value))
	case Int64:
		writer.SetInt64(index, int64(value))
	case Uint64:
		writer.SetUint64(index, uint64(value))
	case Float16:
		writer.SetFloat16(index, float32(value))
	case Float32:
		writer.SetFloat32(index, float32(value))
	case Float64:
		writer.SetFloat64(index, float64(value))
	case Bool:
		writer.SetUint8(index, boolByte(bool(value)))
	case Int8Array:
		writer.SetInt8Array(index, value)
	case Uint8Array:
		writer.SetUint8Array(index, value)
	case Int16Array:
		writer.SetInt16Array(index, value)
	case Uint16Array:
		writer.SetUint16Array(index, value)
	case Int32Array:
		writer.SetInt32Array(index, value)
	case Uint32Array:
		writer.SetUint32Array(index, value)
	case Int64Array:
		writer.SetInt64Array(index, value)
	case Uint64Array:
		writer.SetUint64Array(index, value)
	case Float16Array:
		writer.SetFloat16Array(index, value)
	case Float32Array:
		writer.SetFloat32Array(index, value)
	case Float64Array:
		writer.SetFloat64Array(index, value)
	case BoolArray:
		writer.SetBoolArray(index, value)
	case String:
		writer.SetString(index, string(value))
	case StringVector:
		writer.SetStringVector(index, value)
	case Absent:
		writer.SetAbsent(index)
	case Struct:
		writer.SetStruct(index, StructBytes(value))
	case StructArray:
		var bytes []byte
		for _, item := range value.Items {
			bytes = append(bytes, StructBytes(item)...)
		}
		writer.SetStructArray(index, bytes, StructSize(value.Types), StructAlignment(value.Types))
	case TableField:
		writer.SetTable(index, FieldAlignment(value))
		value.Nested.Table.writeNested(writer, offsetType)
	case Vector:
		count := len(value.Items)
		if value.Alignment != 0 {
			vector := writer.SetVectorAligned(index, count, value.Alignment)
			for item, nested := range value.Items {
				nested.Table.writeNested(writer, offsetType)
				writer.SetItemEndAligned(vector, item, count, value.Alignment)
			}
			return
		}

		vector := writer.SetVector(index, count)
		for item, nested := range value.Items {
			nested.Table.writeNested(writer, offsetType)
			writer.SetItemEnd(vector, item)
		}
	default:
		panic("unknown field")
	}
}

// FieldAlignment returns the alignment that a field needs from its table's
// start: an array's element size, an array of structs' largest scalar's,
// the alignment that a nested table is set with or a vector's items are
// aligned to, or else 1.
func FieldAlignment(field Field) tafla.Alignment {
	switch value := field.(type) {
	case Int16Array, Uint16Array, Float16Array:
		return tafla.Align2
	case Int32Array, Uint32Array, Float32Array:
		return tafla.Align4
	case Int64Array, Uint64Array, Float64Array:
		return tafla.Align8
	case StructArray:
		return StructAlignment(value.Types)
	case TableField:
		if value.Alignment != 0 {
			return value.Alignment
		}
		if value.Nested.From == FromBytes {
			return tafla.Align4
		}
		return value.Nested.Table.Alignment()
	case Vector:
		return value.ItemAlignment()
	default:
		// Arrays of bytes and of bools, and the fields that aren't padded
		return tafla.Align1
	}
}

// withNested returns the field with the tables nested in it nested from
// their builders, each in the layout that layoutOf returns for its own
func withNested(field Field, layoutOf func(Layout) Layout) Field {
	nested := func(nested Nested) Nested {
		table := nested.Table.withNested(layoutOf)
		table.Layout, table.Version = layoutOf(table.Layout), 0
		return Nested{From: FromBuilder, Table: table}
	}

	switch value := field.(type) {
	case TableField:
		return TableField{Nested: nested(value.Nested), Alignment: value.Alignment}
	case Vector:
		items := make([]Nested, len(value.Items))
		for index, item := range value.Items {
			items[index] = nested(item)
		}
		return Vector{Items: items, Alignment: value.Alignment}
	default:
		return field
	}
}
