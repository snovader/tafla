package tafla

import (
	"math"
	"slices"
	"strconv"
	"unsafe"
)

// TableBuilder builds a table, which a [TableReader] reads back.
//
// A table is a header with one offset per field, after the table's total
// length and version when its layout has them, followed by the fields in the
// order they're set. Arrays, strings and vectors start with their count, and
// a vector then holds the end of each item. Arrays of scalars and of structs
// are padded so their elements are aligned from the start of the table.
// Fields are read back by index with [TableReader.RootOffset], or
// [TableReader.FieldOffset] for a table nested in another.
//
// Setting a field records it, keeping its value, and [TableBuilder.Bytes]
// then writes every field through a [TableWriter], into bytes of the table's
// exact length. Arrays, strings and the bytes of structs and tables aren't
// copied until then, so their elements must not change in between. Tables
// nested from their builders are written by the same writer, straight into
// this one, when they have its offset type and no header.
//
// A setter returns a *[BuildError], and leaves the builder as it was, when
// the table already holds all its fields or the field would make it too long
// for the layout's offset type: longer than 255 bytes, 64 KiB or 4 GiB, or
// than an int on a 32-bit host.
//
// [TableBuilder.SetTableFunc] and [TableBuilder.SetVectorFunc] record a
// nested table, or each item of a vector, in place, straight among the
// builder's own fields, through the [Item] that their function sets the
// fields on, rather than from a builder of its own. They write the bytes that
// nested builders write, without allocating a builder per table.
//
// A builder is used through the pointer that its constructor returns, and
// isn't copied, since it holds the fields of a small table within itself.
type TableBuilder struct {
	tableFields
}

// tableFields are the fields of a table that a [TableBuilder] records, and
// the setters that record them, which TableBuilder embeds, adding Bytes, and
// [Item] embeds a pointer to, so that a function that fills a table in place
// sets its fields but can't write the builder or nest it.
type tableFields struct {
	// The fields set so far, which a small table holds in the allocation of
	// its builder. A table recorded in place is a field followed by its own
	// fields, and a vector of them a field followed by each item's fields.
	values []field
	// The counters below are those of the table whose fields are being set:
	// the builder's own, or those of a table that it records in place, which
	// counts its fields as a builder of its own would.
	//
	// The index in values past the table's last field: the table holds all
	// its fields when values reaches it. A table recorded in place among the
	// fields moves it past that table's own fields.
	end int
	// The number of fields that the table holds
	fields uint32
	// The table's length so far, which is where the next field goes
	length uint32
	layout TableLayout
	// The largest alignment that a field needs from the table's start, which
	// a parent pads this table to when it nests it
	alignment Alignment
	// The layout's offset size, and the longest table that its offset type
	// addresses and an int holds, which the setters read rather than
	// computing them from the layout for every field. Both fit in the padding
	// after alignment, so the builder is no larger for them.
	width     uint8
	maxLength uint32
}

// NewTableBuilder starts a table of fields fields in layout, which its
// readers must use too, with the layout's version in its header when it has
// one. A nested table has a builder of its own, whose layout's offset type
// may differ from this table's; the default layout, the zero [TableLayout],
// has uint32 offsets. It fails with VersionTooLarge if the layout's version
// doesn't fit in its offset type, or with HeaderTooLong if the header alone
// is too long for it, and panics if fields is negative.
func NewTableBuilder(fields int, layout TableLayout) (*TableBuilder, error) {
	if err := layout.checkVersion(); err != nil {
		return nil, err
	}

	header, err := layout.headerLength(fields)
	if err != nil {
		return nil, err
	}

	// The header check keeps fields within a uint32
	builder := allocateBuilder(fields)
	builder.end = fields
	builder.fields = uint32(fields)
	builder.length = header
	builder.layout = layout
	builder.alignment = Align1
	builder.width = uint8(layout.offsetType.Size())
	builder.maxLength = uint32(layout.maxLength())

	return builder, nil
}

// allocateBuilder allocates a builder of fields fields, in one allocation of
// the builder and its fields for a table of up to 4, as each of a vector's
// nested tables is. Against a builder with room for 4 fields, a vector of 100
// tables of 2 fields took 16% less time and 30% fewer bytes, and a table of 4
// fields as long; against room for 2, the table of 4 fields took 17% less
// time, in one allocation rather than two.
func allocateBuilder(fields int) *TableBuilder {
	switch fields {
	case 1:
		with := new(builderWith[[1]field])
		with.builder.values = with.values[:0]
		return &with.builder
	case 2:
		with := new(builderWith[[2]field])
		with.builder.values = with.values[:0]
		return &with.builder
	case 3:
		with := new(builderWith[[3]field])
		with.builder.values = with.values[:0]
		return &with.builder
	case 4:
		with := new(builderWith[[4]field])
		with.builder.values = with.values[:0]
		return &with.builder
	default:
		return &TableBuilder{tableFields{values: make([]field, 0, fields)}}
	}
}

// builderWith is a builder and the array of its fields, which it points into
type builderWith[Fields any] struct {
	builder TableBuilder
	values  Fields
}

// Bytes writes the table, at its exact size, into new bytes. It fails with
// Incomplete if fewer fields were set than the table holds.
func (b *TableBuilder) Bytes() ([]byte, error) {
	if err := b.checkComplete(); err != nil {
		return nil, err
	}

	// The constructor checked the header and the version, and each setter
	// the table's length, so the writer writes the fields as counted
	writer := newTableWriter(nil, int(b.length), int(b.fields), b.layout)
	if b.valuePerField() {
		// Each field as writeNested writes it, and in a loop of its own for
		// the same reason: through a function of the loop, which doesn't
		// inline, the benchmarks' hand-written record serialized 2% slower
		values, offsetType := b.values, b.layout.offsetType
		for index := range values {
			f := &values[index]
			if f.kind == scalarField {
				writer.setScalar(index, f.bits, int(f.size))
				continue
			}
			f.write(&writer, index, offsetType)
		}
	} else {
		b.writeRecorded(&writer)
	}

	return writer.Bytes()
}

// SetInt8 sets an int8 field. It fails with TooManyFields if the table
// holds all its fields already, or with TooLong if the field would make it
// too long for its offset type.
func (b *tableFields) SetInt8(value int8) error { return b.setScalar(uint64(uint8(value)), 1) }

// SetUint8 sets a uint8 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint8(value uint8) error { return b.setScalar(uint64(value), 1) }

// SetInt16 sets an int16 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt16(value int16) error { return b.setScalar(uint64(uint16(value)), 2) }

// SetUint16 sets a uint16 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint16(value uint16) error { return b.setScalar(uint64(value), 2) }

// SetInt32 sets an int32 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt32(value int32) error { return b.setScalar(uint64(uint32(value)), 4) }

// SetUint32 sets a uint32 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint32(value uint32) error { return b.setScalar(uint64(value), 4) }

// SetInt64 sets an int64 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt64(value int64) error { return b.setScalar(uint64(value), 8) }

// SetUint64 sets a uint64 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint64(value uint64) error { return b.setScalar(value, 8) }

// SetFloat16 sets a float16 field, of value rounded to the nearest float16,
// as [Float16FromFloat32] rounds it. It fails as [TableBuilder.SetInt8]
// does.
func (b *tableFields) SetFloat16(value float32) error {
	return b.setScalar(uint64(Float16FromFloat32(value)), 2)
}

// SetFloat32 sets a float32 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetFloat32(value float32) error {
	return b.setScalar(uint64(math.Float32bits(value)), 4)
}

// SetFloat64 sets a float64 field. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetFloat64(value float64) error {
	return b.setScalar(math.Float64bits(value), 8)
}

// SetInt8Array sets an array field of int8s, which the builder keeps until
// the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt8Array(values []int8) error { return setArray(b, values) }

// SetUint8Array sets an array field of uint8s, which the builder keeps until
// the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint8Array(values []uint8) error { return setArray(b, values) }

// SetInt16Array sets an array field of int16s, which the builder keeps until
// the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt16Array(values []int16) error { return setArray(b, values) }

// SetUint16Array sets an array field of uint16s, which the builder keeps
// until the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint16Array(values []uint16) error { return setArray(b, values) }

// SetInt32Array sets an array field of int32s, which the builder keeps until
// the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt32Array(values []int32) error { return setArray(b, values) }

// SetUint32Array sets an array field of uint32s, which the builder keeps
// until the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint32Array(values []uint32) error { return setArray(b, values) }

// SetInt64Array sets an array field of int64s, which the builder keeps until
// the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetInt64Array(values []int64) error { return setArray(b, values) }

// SetUint64Array sets an array field of uint64s, which the builder keeps
// until the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetUint64Array(values []uint64) error { return setArray(b, values) }

// SetFloat16Array sets an array field of float16s, written as their bits,
// unconverted, which the builder keeps until the table is written. It fails
// as [TableBuilder.SetInt8] does.
func (b *tableFields) SetFloat16Array(values []Float16) error { return setArray(b, values) }

// SetFloat32Array sets an array field of float32s, which the builder keeps
// until the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetFloat32Array(values []float32) error { return setArray(b, values) }

// SetFloat64Array sets an array field of float64s, which the builder keeps
// until the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetFloat64Array(values []float64) error { return setArray(b, values) }

// SetBoolArray sets an array field of bools, written as a uint8 array of 1
// for each true value and 0 for each false one, which the builder keeps
// until the table is written. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetBoolArray(values []bool) error { return setArray(b, boolBytes(values)) }

// SetString sets a string field, of its bytes, which are UTF-8 if it is. It
// fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetString(value string) error {
	return b.addField(field{
		data:      unsafe.Pointer(unsafe.StringData(value)),
		length:    len(value),
		fieldType: fieldType{kind: stringField},
	})
}

// SetStringVector sets a vector of strings: the end of each string, which
// lets readers find any string without reading the others, and then each
// string's bytes, which are UTF-8 if it is. It takes no more bytes for each
// string than its end, where a vector of tables of one string takes each
// table's offset and the string's count too. The builder keeps the slice
// until the table is written, so neither it nor its strings must change in
// between. It fails as [TableBuilder.SetInt8] does.
func (b *tableFields) SetStringVector(values []string) error {
	return b.addField(field{
		data:      unsafe.Pointer(unsafe.SliceData(values)),
		length:    len(values),
		bits:      stringVectorBytes(values, uint64(b.width)),
		fieldType: fieldType{kind: stringVectorField},
	})
}

// SetAbsent sets the next field as absent: an offset of 0 and no value. A
// reader finds it by comparing the field's offset, from
// [TableReader.RootOffset], with 0, or one from [TableReader.FieldOffset]
// with the nested table's position, before it reads the field, so only a
// format whose readers make that check for the field can leave it out. It
// fails with TooManyFields if the table holds all its fields already.
func (b *tableFields) SetAbsent() error {
	return b.addField(field{fieldType: fieldType{kind: absentField}})
}

// SetStruct sets a struct field from its bytes: its scalars, little-endian,
// one after another, which are written as they are, without padding. The
// builder keeps the bytes until the table is written. It fails as
// [TableBuilder.SetInt8] does.
func (b *tableFields) SetStruct(bytes []byte) error {
	return b.addField(field{data: bytesData(bytes), length: len(bytes), fieldType: fieldType{kind: structField}})
}

// SetStructArray sets an array of structs of size bytes each, from their
// bytes one after another, which it counts. It's padded so that the structs
// start at a multiple of alignment from the start of the table, which is the
// size of the structs' largest scalar. The builder keeps the bytes until the
// table is written. It fails with NotWholeStructs if size isn't positive or
// the bytes aren't a whole number of structs, or as [TableBuilder.SetInt8]
// does, and panics if alignment isn't 1, 2, 4 or 8.
func (b *tableFields) SetStructArray(bytes []byte, size int, alignment Alignment) error {
	alignment.mustBeValid()
	if size <= 0 || len(bytes)%size != 0 {
		return &BuildError{Kind: NotWholeStructs, Length: uint64(len(bytes)), Size: size}
	}

	return b.addField(field{
		data:      bytesData(bytes),
		length:    len(bytes),
		bits:      uint64(size),
		fieldType: fieldType{kind: structArrayField, alignment: alignment},
	})
}

// NestedTable is a table to nest with [TableBuilder.SetTable] or in
// [TableBuilder.SetVector]: a *[TableBuilder], or [TableBytes].
//
// A builder with its parent's offset type and no header is written straight
// into its parent. Bytes, and other builders, are copied.
type NestedTable interface {
	nestedTable()
}

func (*TableBuilder) nestedTable() {}

// TableBytes are a table's bytes, as its builder wrote them, to nest in
// another table.
type TableBytes []byte

func (TableBytes) nestedTable() {}

// SetTable embeds a table, from its builder or its bytes, without a length
// prefix. Readers find the fields of a table without a header and with the
// parent's offset type in place, with [TableReader.FieldOffset] from the
// field's position, which reads offsets of the parent's offset type. A
// table of another offset type is read with a [TableReader] of its own
// layout, over the bytes from the field's position to its parent's end,
// which bounds it.
//
// A builder must have all its fields set. Without a header and with this
// table's offset type, it's written straight into this table when this
// table is written, without bytes of its own. Otherwise it's written in its
// own layout, and copied. The builder and the bytes are kept until the table
// is written.
//
// The nested table's arrays are aligned from its own start, so it's padded
// to start at a multiple of an alignment, which they need to be read in
// place. For a builder, that's the largest alignment of its arrays, of
// scalars and of structs, and of its nested tables, or 1 if it has neither.
// For bytes, it's 4, which suits tables of 8-, 16- and 32-bit elements;
// [TableBuilder.SetTableAligned] takes another.
//
// It fails with Incomplete if the builder has fields left to set, or as
// [TableBuilder.SetInt8] does, and panics if the table is nil.
func (b *tableFields) SetTable(table NestedTable) error {
	alignment := Align4
	if builder, ok := table.(*TableBuilder); ok && builder != nil {
		alignment = builder.alignment
	}

	return b.setTable(table, alignment)
}

// SetTableAligned embeds a table like [TableBuilder.SetTable], padded to
// start at a multiple of alignment, such as [Align8] for a table of 64-bit
// arrays given as bytes. It fails as SetTable does, and panics if the
// alignment isn't 1, 2, 4 or 8.
func (b *tableFields) SetTableAligned(table NestedTable, alignment Alignment) error {
	alignment.mustBeValid()
	return b.setTable(table, alignment)
}

// SetVector writes a vector of tables, from their builders or their bytes,
// after the end of each, which lets readers find any item without reading
// the others. Builders must have all their fields set, and are written as
// [TableBuilder.SetTable] writes them: straight into this table, or in their
// own layout, and copied. Items aren't padded, so their arrays are read in
// place only when they happen to be aligned. The builder keeps the items
// until the table is written, but not the slice of them.
//
// It fails with Incomplete if a builder has fields left to set, or as
// [TableBuilder.SetInt8] does, and panics if an item is nil.
func (b *tableFields) SetVector(items ...NestedTable) error {
	for _, item := range items {
		if err := checkNested(item); err != nil {
			return err
		}
	}

	// A copy, so that the caller's slice can change
	items = append([]NestedTable(nil), items...)
	return b.addField(field{
		data:      unsafe.Pointer(unsafe.SliceData(items)),
		length:    len(items),
		fieldType: fieldType{kind: vectorField},
	})
}

// SetVectorAligned writes a vector of tables as [TableBuilder.SetVector]
// does, with each item padded to start at a multiple of alignment from this
// table's start, so that an array of elements of up to alignment bytes in an
// item is read in place wherever this table's own arrays are. The first
// item's padding goes before the vector's count, and each later item's
// before the item, within the end of the one before it; the last item has
// none after it. This table is aligned to alignment in turn, where it's
// nested. An alignment of [Align1] writes what SetVector writes.
//
// It fails as SetVector does, with TooLong where the padding alone makes
// this table too long, and panics if an item is nil or if alignment isn't 1,
// 2, 4 or 8.
func (b *tableFields) SetVectorAligned(alignment Alignment, items ...NestedTable) error {
	alignment.mustBeValid()
	if alignment == Align1 {
		return b.SetVector(items...)
	}

	for _, item := range items {
		if err := checkNested(item); err != nil {
			return err
		}
	}

	// A copy, so that the caller's slice can change
	items = append([]NestedTable(nil), items...)
	err := b.addField(field{
		data:      unsafe.Pointer(unsafe.SliceData(items)),
		length:    len(items),
		fieldType: fieldType{kind: alignedVectorField, alignment: alignment},
	})

	// Raised here, rather than by addField from the field's
	// alignmentFromStart, which would then compare the kind of every other
	// field with this one too
	if err == nil {
		b.alignment = max(b.alignment, alignment)
	}

	return err
}

// SetTableFunc records a table of fields fields nested in this one, in
// place, as [TableBuilder.SetTable] nests a builder of them in the default
// layout of this table's offset type, but without a builder of its own: fill
// sets its fields, in order, on the [Item] that it's given, and each is
// recorded straight among this builder's fields. The table is written into
// this one, and padded to start at a multiple of its largest alignment, as
// SetTable pads a builder, so the bytes are those that SetTable writes.
//
// fill sets the fields on the Item, not on this builder, and the Item is
// valid only while fill runs. The builder makes room for fields fields
// before fill runs, as [NewTableBuilder] does for a builder of them, so
// fields costs its memory even if fill then fails.
//
// It fails with TooManyFields if this table holds all its fields already,
// with HeaderTooLong if the nested table's offsets alone are too long for
// the offset type, with Incomplete if fill leaves fields of the nested table
// unset, with the error of a setter of the Item, or with TooLong if the
// nested table makes this one too long, and returns what fill returns,
// leaving the builder as it was in each case. It panics if fields is
// negative. If fill panics, the builder is left recording the nested table,
// and mustn't be used again.
func (b *tableFields) SetTableFunc(fields int, fill func(table Item) error) error {
	if len(b.values) == b.end {
		return b.tooManyFields()
	}
	header, fits := b.nestedHeader(fields)
	if !fits {
		return b.nestedHeaderError(fields)
	}

	// Room for the table's field and a value for each of its own, as a
	// builder of the table allocates them, rather than growing the values
	// field by field: for a table of 20,000 uint32s, that took twice as long
	// as a builder of it did
	b.reserve(1+uint64(fields), uint64(b.length))

	parent := b.counters()
	start := len(b.values)
	b.values = append(b.values, field{length: fields, fieldType: fieldType{kind: tableInPlaceField}})
	b.startInPlace(fields, header)
	err := fill(Item{b})
	if err == nil {
		err = b.checkComplete()
	}
	if err != nil {
		b.rollBack(parent, start)
		return err
	}

	// Padded from this table's length, as a nested builder is
	table := b.counters()
	b.restore(parent)
	length := uint64(b.length) + table.alignment.padding(uint64(b.length)) + uint64(table.length)
	if err := b.checkLength(b.setAt(start), length); err != nil {
		b.rollBack(parent, start)
		return err
	}

	b.values[start].alignment = table.alignment
	b.inPlace(start, length, table.alignment)
	return nil
}

// SetVectorFunc records a vector of count tables of fields fields each, in
// place, as [TableBuilder.SetTableFunc] records one: fill(index, item) sets
// the fields of item index, for each in order. The vector's bytes are those
// that [TableBuilder.SetVector] writes for builders of the items. Items
// aren't padded, as SetVector doesn't pad them.
//
// It fails with TooLong before recording any item if the vector's count and
// the ends of its items alone make the table too long, with the length that
// they make it, and once fill has set the item that makes the table too
// long, with the length up to that item, without calling fill for the items
// after it. So however long such a vector is, it allocates no more than the
// longest table that fits would, and the item that makes it too long. It
// fails otherwise as SetTableFunc does, for each item, and returns what fill
// returns, leaving the builder as it was in each case. It panics if count or
// fields is negative. If fill panics, the builder is left recording the
// item, and mustn't be used again.
func (b *tableFields) SetVectorFunc(count, fields int, fill func(index int, item Item) error) error {
	if count < 0 {
		panic("tafla: a vector can't hold " + strconv.Itoa(count) + " items")
	}
	if len(b.values) == b.end {
		return b.tooManyFields()
	}

	// The table's length with the count and the ends of the items, which
	// fail before any item is recorded, as does a count past what any table
	// holds
	length := uint64(math.MaxUint64)
	if uint64(count) < math.MaxUint32 {
		length = uint64(b.length) + vectorBytes(uint64(count), uint64(b.width))
	}
	if err := b.checkLength(b.set(), length); err != nil {
		return err
	}
	// Only an item fails for its header, as its builder would, but negative
	// fields panic
	header, fits := b.nestedHeader(fields)
	if !fits {
		if err := b.nestedHeaderError(fields); count > 0 {
			return err
		}
	}

	limit := uint64(b.maxLength)
	parent := b.counters()
	start := len(b.values)
	b.values = append(b.values, field{length: count, bits: uint64(fields), fieldType: fieldType{kind: vectorInPlaceField}})

	// The first item reserves room for the others, once it shows what an item
	// records, so that recording them grows the values once, unless they record
	// more. Against room for one value per field of each item, reserved before
	// the first, which nested tables recorded in place outgrow, the benchmarks'
	// vector of 100 nested tables took 8% less time and 26% fewer bytes. The
	// first item is recorded apart from the others, which leaves each of them
	// one comparison, with the limit. In the suite of nested tables that
	// cmd/nesting timed until 2026-12-18, with a second, to tell the first,
	// its vector of 100,000 tables of a uint32 took 3-5% longer, and with a
	// bound that the first item passes and the others pass only past the
	// limit, which the loop keeps on the stack across fill, its deep tree, of
	// vectors of 2 items, took 2-4% longer.
	// A function that recorded an item, called in both places, would be too
	// large to inline.
	if count > 0 {
		b.startInPlace(fields, header)
		err := fill(0, Item{b})
		if err == nil {
			err = b.checkComplete()
		}
		if err != nil {
			b.rollBack(parent, start)
			return err
		}

		length += uint64(b.length)
		if length > limit {
			b.rollBack(parent, start)
			return b.tooLong(b.set(), length)
		}
		b.reserve(uint64(count-1)*uint64(len(b.values)-start-1), length)
	}
	for index := 1; index < count; index++ {
		b.startInPlace(fields, header)
		err := fill(index, Item{b})
		if err == nil {
			err = b.checkComplete()
		}
		if err != nil {
			b.rollBack(parent, start)
			return err
		}

		length += uint64(b.length)
		if length > limit {
			b.rollBack(parent, start)
			return b.tooLong(b.set(), length)
		}
	}

	b.restore(parent)
	b.inPlace(start, length, Align1)
	return nil
}

func (b *tableFields) setTable(table NestedTable, alignment Alignment) error {
	if err := checkNested(table); err != nil {
		return err
	}

	switch table := table.(type) {
	case *TableBuilder:
		return b.addField(field{data: unsafe.Pointer(table), fieldType: fieldType{kind: builderField, alignment: alignment}})
	default:
		bytes := table.(TableBytes)
		return b.addField(field{
			data:      bytesData(bytes),
			length:    len(bytes),
			fieldType: fieldType{kind: bytesField, alignment: alignment},
		})
	}
}

// checkNested checks that a nested table is a complete builder or bytes
func checkNested(table NestedTable) error {
	switch table := table.(type) {
	case *TableBuilder:
		if table == nil {
			panic("tafla: a nested table is nil")
		}
		return table.checkComplete()
	case TableBytes:
		return nil
	default:
		panic("tafla: a nested table is nil")
	}
}

func setArray[T Element](b *tableFields, values []T) error {
	elements := elementBytes(values)
	return b.addField(field{
		data:      bytesData(elements),
		length:    len(elements),
		fieldType: fieldType{kind: arrayField, size: uint8(sizeOf[T]())},
	})
}

// addField records a field after the padding that it needs. Checking the
// table's length here, rather than when writing it, reports a field too long
// for the layout from its own setter and leaves the builder as it was. Every
// offset, count, length and item end is at most the table's length, so
// that's the one value to check.
func (b *tableFields) addField(f field) error {
	if len(b.values) == b.end {
		return b.tooManyFields()
	}

	length := uint64(b.length) + f.byteLength(uint64(b.length), uint64(b.width))
	if length > uint64(b.maxLength) {
		return b.tooLong(b.set(), length)
	}

	b.length = uint32(length)
	b.alignment = max(b.alignment, f.alignmentFromStart())
	b.values = append(b.values, f)

	return nil
}

// setScalar records a scalar field of size bytes, as addField records any
// other field. A scalar needs no padding and no alignment from the table's
// start, so its length is its size, without a call to byteLength, and it's
// recorded from its bits and size, which its setters pass in two registers,
// rather than from a field that addField stores to pass byteLength.
func (b *tableFields) setScalar(bits uint64, size uint8) error {
	if len(b.values) == b.end {
		return b.tooManyFields()
	}

	length := uint64(b.length) + uint64(size)
	if length > uint64(b.maxLength) {
		return b.tooLong(b.set(), length)
	}

	b.length = uint32(length)
	b.values = append(b.values, field{bits: bits, fieldType: fieldType{kind: scalarField, size: size}})

	return nil
}

// set returns the number of the table's fields that are set
func (b *tableFields) set() int {
	return len(b.values) - b.end + int(b.fields)
}

// checkLength checks that the table's length with field index fits in its
// offset type, and in an int
func (b *tableFields) checkLength(index int, length uint64) error {
	if length > uint64(b.maxLength) {
		return b.tooLong(index, length)
	}

	return nil
}

func (b *tableFields) tooManyFields() error {
	return &BuildError{Kind: TooManyFields, Fields: int(b.fields)}
}

func (b *tableFields) tooLong(index int, length uint64) error {
	return &BuildError{Kind: TooLong, Index: index, Length: length, OffsetType: b.layout.offsetType}
}

// counters are the counters of the table whose fields the builder is
// setting, which it sets aside while it records a table in place
type counters struct {
	end       int
	fields    uint32
	length    uint32
	alignment Alignment
}

func (b *tableFields) counters() counters {
	return counters{end: b.end, fields: b.fields, length: b.length, alignment: b.alignment}
}

func (b *tableFields) restore(counters counters) {
	b.end = counters.end
	b.fields = counters.fields
	b.length = counters.length
	b.alignment = counters.alignment
}

// nestedHeader returns the length of the offsets of a table of fields fields
// nested in this one in place, in the default layout of its offset type,
// and whether they fit in it: no more fields than that layout's maxFields.
// Negative fields are more, as a uint64. Its callers call nestedHeaderError
// when they don't fit, rather than headerLength for every table, whose call
// took a third of the instructions that recording a table of 2 float32s
// added to SetTableFunc's.
func (b *tableFields) nestedHeader(fields int) (uint32, bool) {
	if uint64(fields) > (TableLayout{offsetType: b.layout.offsetType}).maxFields() {
		return 0, false
	}

	return uint32(fields) * uint32(b.width), true
}

// nestedHeaderError returns the error of a nested table's offsets that don't
// fit, as headerLength does, which panics if fields is negative
func (b *tableFields) nestedHeaderError(fields int) error {
	_, err := TableLayout{offsetType: b.layout.offsetType}.headerLength(fields)
	return err
}

// startInPlace starts counting the fields of a table of fields fields that
// the builder records in place, after its offsets, of header bytes, rather
// than this table's
func (b *tableFields) startInPlace(fields int, header uint32) {
	b.end = len(b.values) + fields
	b.fields = uint32(fields)
	b.length = header
	b.alignment = Align1
}

// inPlace finishes recording the table or vector of tables in place whose
// field is at start, once the builder counts this table's fields again: it
// counts as one of them, and its tables' fields follow it
func (b *tableFields) inPlace(start int, length uint64, alignment Alignment) {
	b.end += len(b.values) - start - 1
	b.length = uint32(length)
	b.alignment = max(b.alignment, alignment)
}

// rollBack removes what was recorded from start, and counts the fields of
// the table of counters again, leaving the builder as it was
func (b *tableFields) rollBack(counters counters, start int) {
	// Cleared, so that the builder doesn't keep their values
	clear(b.values[start:])
	b.values = b.values[:start]
	b.restore(counters)
}

// setAt returns the number of the table's fields that were set when it had
// start values
func (b *tableFields) setAt(start int) int {
	return start - b.end + int(b.fields)
}

// reserve makes room for values more values, after a table of length bytes
// so far. Each value takes an offset after that length, so it never reserves
// more than a table that fits in its offset type records.
func (b *tableFields) reserve(values, length uint64) {
	room := (uint64(b.maxLength) - length) / uint64(b.width)
	b.values = slices.Grow(b.values, int(min(values, room)))
}

func (b *tableFields) checkComplete() error {
	if len(b.values) != b.end {
		return &BuildError{Kind: Incomplete, Set: b.set(), Fields: int(b.fields)}
	}

	return nil
}

// valuePerField returns whether each field is one of the values, which they
// are unless tables were recorded in place, or only tables of no fields were,
// which field.write writes too
func (b *tableFields) valuePerField() bool {
	return len(b.values) == int(b.fields)
}

// writeRecorded writes the fields of a table that recorded tables in place
// into the table that writer is writing
func (b *tableFields) writeRecorded(writer *TableWriter) {
	writeFields(writer, b.values, 0, int(b.fields), b.layout.offsetType)
}

// writeFields writes fields fields of a table of offsetType offsets from
// values[next:], each at its index, and returns the index after them. A
// table recorded in place, and each item of a vector of them, is written
// from the values after its field, as a nested builder is written from its
// own.
func writeFields(writer *TableWriter, values []field, next, fields int, offsetType OffsetType) int {
	for index := range fields {
		f := &values[next]
		next++
		// A scalar is written here, rather than through write, whose frame
		// and jump table cost more than the scalar's store. The fields of
		// tables recorded in place are written here, and are often scalars.
		if f.kind == scalarField {
			writer.setScalar(index, f.bits, int(f.size))
			continue
		}
		if f.kind < tableInPlaceField {
			f.write(writer, index, offsetType)
			continue
		}
		// A table recorded in place is written here too, rather than through
		// writeInPlace, which costs a frame more for each nested table, and
		// a level more of recursion for each level of nesting
		if f.kind == tableInPlaceField {
			writer.SetTable(index, f.alignment)
			parent := writer.StartTable(f.length)
			next = writeFields(writer, values, next, f.length, offsetType)
			writer.EndTable(parent)
			continue
		}

		next = f.writeInPlace(writer, index, values, next, offsetType)
	}

	return next
}

// writeInPlace writes field index, a table or a vector of tables recorded in
// place, whose fields start at values[next], and returns the index after
// them. writeFields writes a table itself, and field.write one of no fields
// through it.
func (f *field) writeInPlace(writer *TableWriter, index int, values []field, next int, offsetType OffsetType) int {
	if f.kind == tableInPlaceField {
		writer.SetTable(index, f.alignment)
		parent := writer.StartTable(f.length)
		next = writeFields(writer, values, next, f.length, offsetType)
		writer.EndTable(parent)
		return next
	}

	vector := writer.SetVector(index, f.length)
	fields := int(f.bits)
	for item := range f.length {
		parent := writer.StartTable(fields)
		next = writeFields(writer, values, next, fields, offsetType)
		writer.EndTable(parent)
		writer.SetItemEnd(vector, item)
	}

	return next
}

// writeNested writes the table as a field or vector item of a table of
// offsetType offsets. It's written in place when the writer's StartTable
// writes it as it is, with that offset type and without a header. Otherwise
// it's written by a writer of its own into the bytes that it takes in its
// parent, rather than into bytes of its own that are then copied.
//
// When each field is one of the values, it writes them itself, as Bytes
// does: a scalar through the writer's setScalar, since field.write's frame
// and jump table cost more than the scalar's store, and any other field
// through field.write. A function of that loop, with its two calls, costs
// more than the compiler inlines, and its call for each nested builder made
// the benchmarks' chains of 200 and 400 builders 8-9% slower, and padded
// nesting of depth 100 12%. The loop reads the values and the offset type
// once, before it: read from the builder, the compiler reloads them after
// each call, which a string field took 3 instructions more for.
func (b *tableFields) writeNested(writer *TableWriter, offsetType OffsetType) {
	if b.layout.offsetType == offsetType && !b.layout.sized && !b.layout.versioned {
		parent := writer.StartTable(int(b.fields))
		if b.valuePerField() {
			values := b.values
			for index := range values {
				f := &values[index]
				if f.kind == scalarField {
					writer.setScalar(index, f.bits, int(f.size))
					continue
				}
				f.write(writer, index, offsetType)
			}
		} else {
			b.writeRecorded(writer)
		}
		writer.EndTable(parent)
		return
	}

	start := writer.position
	end := start + int(b.length)
	nested := newTableWriter(writer.bytes[start:start:end], int(b.length), int(b.fields), b.layout)
	if b.valuePerField() {
		values, own := b.values, b.layout.offsetType
		for index := range values {
			f := &values[index]
			if f.kind == scalarField {
				nested.setScalar(index, f.bits, int(f.size))
				continue
			}
			f.write(&nested, index, own)
		}
	} else {
		b.writeRecorded(&nested)
	}
	writer.position = end
}

// writeNestedTable writes a table nested in a table of offsetType offsets,
// after the field's offset or before the item's end
func writeNestedTable(writer *TableWriter, table NestedTable, offsetType OffsetType) {
	switch table := table.(type) {
	case *TableBuilder:
		table.writeNested(writer, offsetType)
	case TableBytes:
		writer.copyTable(table)
	}
}

// bytesData returns the address of the first of bytes, which a field keeps
// with their length
func bytesData(bytes []byte) unsafe.Pointer {
	return unsafe.Pointer(unsafe.SliceData(bytes))
}

type fieldKind uint8

const (
	// bits holds the scalar's bits, and size its size
	scalarField fieldKind = iota
	// data and length hold the elements' bytes, in the host's byte order,
	// and size the elements' size
	arrayField
	// data and length hold the string's bytes
	stringField
	// data and length hold the struct's bytes
	structField
	// data and length hold the structs' bytes, bits their size, and
	// alignment their alignment
	structArrayField
	// data holds the *TableBuilder, and alignment the table's alignment
	builderField
	// data and length hold the table's bytes, and alignment its alignment
	bytesField
	// data and length hold the items, a []NestedTable
	vectorField
	// data and length hold the strings, a []string, and bits the vector's
	// byte length
	stringVectorField
	// data and length hold the items, a []NestedTable, and alignment the
	// alignment of each from the table's start, which isn't 1
	alignedVectorField
	// A field left out, which takes an offset of 0 and no bytes
	absentField

	// The tables recorded in place come last, which writeFields tells from
	// the others in one comparison.

	// A table recorded in place, whose fields follow: length holds their
	// number, and alignment the table's alignment. It's recorded without
	// addField, once its fields are.
	tableInPlaceField
	// A vector of tables recorded in place, whose items' fields follow, item
	// after item: length holds the number of items, and bits the number of
	// each one's fields. It's recorded without addField, once they are.
	vectorInPlaceField
)

// field is a field that a setter recorded, in 32 bytes: data points at its
// value, so that the garbage collector keeps it while the builder holds it,
// and the kind says what it points at
//
// Its kind, size and alignment are a struct of their own, so that it has 4
// members, which the compiler keeps in registers: a struct of more stays in
// memory, so that addField and setScalar built each field on the stack and
// copied it into the values through runtime.wbMove.
type field struct {
	data   unsafe.Pointer
	length int
	bits   uint64
	fieldType
}

// fieldType is what kind of field a field is, and the size and alignment
// that its kind uses
type fieldType struct {
	kind      fieldKind
	size      uint8
	alignment Alignment
}

func (f *field) bytes() []byte {
	return unsafe.Slice((*byte)(f.data), f.length)
}

func (f *field) items() []NestedTable {
	return unsafe.Slice((*NestedTable)(f.data), f.length)
}

// alignmentFromStart returns the alignment that the field needs from the
// table's start
func (f *field) alignmentFromStart() Alignment {
	switch f.kind {
	case arrayField:
		return Alignment(f.size)
	case structArrayField, builderField, bytesField:
		return f.alignment
	default:
		return Align1
	}
}

// byteLength returns the field's byte length when it would start at offset,
// with the padding that aligns an array's elements after its count and a
// nested table's start, which a vector that nests a table many times can
// make longer than any table
func (f *field) byteLength(offset, width uint64) uint64 {
	switch f.kind {
	case scalarField:
		return uint64(f.size)
	case arrayField:
		return arrayBytes(offset, width, uint64(f.length), Alignment(f.size))
	case structArrayField:
		return arrayBytes(offset, width, uint64(f.length), f.alignment)
	case stringField:
		return width + uint64(f.length)
	case builderField:
		return f.alignment.padding(offset) + uint64((*TableBuilder)(f.data).length)
	case bytesField:
		return f.alignment.padding(offset) + uint64(f.length)
	case vectorField:
		length := vectorBytes(uint64(f.length), width)
		for _, item := range f.items() {
			length += nestedLength(item)
		}
		return length
	case stringVectorField:
		return f.bits
	case alignedVectorField:
		// Each item follows the padding that aligns it, the first one's
		// counted after the ends, where it's as long as before the count
		length := vectorBytes(uint64(f.length), width)
		for _, item := range f.items() {
			length += f.alignment.padding(offset+length) + nestedLength(item)
		}
		return length
	default:
		return uint64(f.length)
	}
}

// nestedLength returns the byte length of a nested table
func nestedLength(table NestedTable) uint64 {
	if builder, ok := table.(*TableBuilder); ok {
		return uint64(builder.length)
	}

	return uint64(len(table.(TableBytes)))
}

// write writes the field as field index of the table that writer is
// writing, of offsetType offsets, unless it's a scalar, which its callers
// write themselves, through the writer's setScalar
func (f *field) write(writer *TableWriter, index int, offsetType OffsetType) {
	switch f.kind {
	case arrayField:
		f.writeArray(writer, index)
	case stringField:
		writer.SetString(index, unsafe.String((*byte)(f.data), f.length))
	case structField:
		writer.SetStruct(index, f.bytes())
	case structArrayField:
		size := int(f.bits)
		copy(writer.ReserveStructArray(index, f.length/size, size, f.alignment), f.bytes())
	case builderField:
		writer.SetTable(index, f.alignment)
		(*TableBuilder)(f.data).writeNested(writer, offsetType)
	case bytesField:
		writer.SetTable(index, f.alignment)
		writer.copyTable(f.bytes())
	case vectorField:
		items := f.items()
		vector := writer.SetVector(index, len(items))
		for item, table := range items {
			writeNestedTable(writer, table, offsetType)
			writer.SetItemEnd(vector, item)
		}
	case stringVectorField:
		writer.SetStringVector(index, unsafe.Slice((*string)(f.data), f.length))
	case alignedVectorField:
		items := f.items()
		vector := writer.SetVectorAligned(index, len(items), f.alignment)
		for item, table := range items {
			writeNestedTable(writer, table, offsetType)
			writer.SetItemEndAligned(vector, item, len(items), f.alignment)
		}
	case absentField:
		writer.SetAbsent(index)
	case tableInPlaceField, vectorInPlaceField:
		// Of no fields, when each field is one of the values
		f.writeInPlace(writer, index, nil, 0, offsetType)
	}
}

// writeArray writes an array field from its elements' bytes in the host's
// byte order, as elements of their size, which are aligned to it in memory
func (f *field) writeArray(writer *TableWriter, index int) {
	count := f.length / int(f.size)
	switch f.size {
	case 1:
		writer.SetUint8Array(index, f.bytes())
	case 2:
		writer.SetUint16Array(index, unsafe.Slice((*uint16)(f.data), count))
	case 4:
		writer.SetUint32Array(index, unsafe.Slice((*uint32)(f.data), count))
	default:
		writer.SetUint64Array(index, unsafe.Slice((*uint64)(f.data), count))
	}
}
