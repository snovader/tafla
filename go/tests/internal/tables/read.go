package tables

import (
	"bytes"
	"errors"
	"fmt"

	tafla "github.com/snovader/tafla/go"
)

// Reads tables with TableReader as their descriptions set them out, and
// returns the descriptions with the values read in place of theirs, so that
// they equal the descriptions when the bytes hold the described values. A
// field described as absent must have the offset 0, and a table's Missing
// fields are counted from its offsets, as a reader of a later revision of it
// finds them missing.
//
// A nested table, from SetTable or in a vector, is read in place when it has
// no header and its parent's offset type: a field from its position in its
// parent's bytes, and a vector item from the bytes that
// Vector.ItemsInPlace returns, which end where its parent's do. Any other is
// read as a table of its own: a field from its position to the end of its
// parent, since its length isn't written, and a vector item from the bytes
// that Vector.Items returns. The scalars of structs are read at their
// offsets in the bytes that GetStruct and GetStructArray return. A vector of
// strings is read whole with StringVector.Strings, and each of its strings
// from its ends with StringVector.Get, which must find the same strings, and
// fail where Strings fails.

// ErrMismatch is the error of bytes that read without a decode error, but
// otherwise than their description: a sized table whose header holds
// another length, a vector of another number of items, one whose items Get
// finds otherwise than iterating does, or whose strings it finds otherwise
// than reading every string does, or a field described as absent whose
// offset isn't 0.
var ErrMismatch = errors.New("the bytes don't read as described")

// ReadTable reads a table from its own bytes, as the root or a vector item is
// read: its header, whose size must be the table's byte length when it's
// sized, and then its fields.
func ReadTable(bytes []byte, table Table) (Table, error) {
	return readItem(bytes, table, tafla.Align1)
}

// readItem reads a table as ReadTable does, from the bytes of a vector item
// that the item after it is aligned to nextAlignment after. Those bytes end
// with the padding before the next item, which a sized table's header
// doesn't count: the item starts at a multiple of the alignment, so the
// padding is what brings its size to one.
func readItem(bytes []byte, table Table, nextAlignment tafla.Alignment) (Table, error) {
	r := descriptionReader{tafla.NewTableReader(bytes, table.Layout.TableLayout())}

	if table.Layout.Sized {
		size, err := r.reader.Size()
		if err != nil {
			return Table{}, err
		}
		if size < 0 || size > len(bytes) || len(bytes)-size != -size&(nextAlignment.Bytes()-1) {
			return Table{}, fmt.Errorf("%w: the header holds the size %d of %d bytes", ErrMismatch, size, len(bytes))
		}
	}

	read := Table{Layout: table.Layout}
	if table.Layout.Versioned {
		version, err := r.reader.Version()
		if err != nil {
			return Table{}, err
		}
		read.Version = version
	}

	for index, field := range table.Fields {
		value, err := r.readRootField(index, field)
		if err != nil {
			return Table{}, err
		}
		read.Fields = append(read.Fields, value)
	}

	missing, err := r.countMissing(0, true, table)
	if err != nil {
		return Table{}, err
	}
	read.Missing = missing

	return read, nil
}

// ReadRootField reads root field index of a table of layout as field,
// without reading the header.
func ReadRootField(bytes []byte, layout Layout, index int, field Field) (Field, error) {
	r := descriptionReader{tafla.NewTableReader(bytes, layout.TableLayout())}
	return r.readRootField(index, field)
}

// ReadField reads field at position of a table of layout.
func ReadField(bytes []byte, layout Layout, position int, field Field) (Field, error) {
	r := descriptionReader{tafla.NewTableReader(bytes, layout.TableLayout())}
	return r.readField(position, field)
}

type descriptionReader struct {
	reader tafla.TableReader
}

func (r descriptionReader) readRootField(index int, field Field) (Field, error) {
	position, err := r.reader.RootOffset(index)
	if err != nil {
		return nil, err
	}
	if _, ok := field.(Absent); ok {
		return readAbsent(position)
	}

	return r.readField(position, field)
}

// readAbsent reads a field described as absent, whose offset, from its
// table's start, must be 0
func readAbsent(offset int) (Field, error) {
	if offset != 0 {
		return nil, fmt.Errorf("%w: a field described as absent has the offset %d", ErrMismatch, offset)
	}

	return Absent{}, nil
}

// countMissing counts the fields after the table's own that it doesn't hold,
// of the Missing fields that a reader of a later revision knows there, as
// SPEC.md's Revisions describes: a field whose offset would end after the
// table's first value starts, which its first field's offset gives, or
// whose offset is 0, as an offset in the padding before the first value
// reads, or an absent field's. A table that holds one of them counts fewer
// than Missing. The table is the root, after its header, or a table nested
// at position, whose offsets count from its start.
func (r descriptionReader) countMissing(position int, root bool, table Table) (int, error) {
	if table.Missing == 0 {
		return 0, nil
	}

	header := 0
	offset := func(index int) (int, error) {
		offset, err := r.reader.FieldOffset(position, index)
		return offset - position, err
	}
	if root {
		header = table.Layout.HeaderSize()
		offset = r.reader.RootOffset
	}
	width := table.Layout.OffsetType.Size()

	firstValue, err := offset(0)
	if err != nil {
		return 0, err
	}

	count := 0
	for index := len(table.Fields); index < len(table.Fields)+table.Missing; index++ {
		if header+(index+1)*width > firstValue {
			count++
			continue
		}

		fieldOffset, err := offset(index)
		if err != nil {
			return 0, err
		}
		if fieldOffset == 0 {
			count++
		}
	}

	return count, nil
}

func (r descriptionReader) readField(position int, field Field) (Field, error) {
	reader := r.reader

	switch field := field.(type) {
	case Int8:
		value, err := reader.GetInt8(position)
		return Int8(value), err
	case Uint8:
		value, err := reader.GetUint8(position)
		return Uint8(value), err
	case Int16:
		value, err := reader.GetInt16(position)
		return Int16(value), err
	case Uint16:
		value, err := reader.GetUint16(position)
		return Uint16(value), err
	case Int32:
		value, err := reader.GetInt32(position)
		return Int32(value), err
	case Uint32:
		value, err := reader.GetUint32(position)
		return Uint32(value), err
	case Int64:
		value, err := reader.GetInt64(position)
		return Int64(value), err
	case Uint64:
		value, err := reader.GetUint64(position)
		return Uint64(value), err
	case Float16:
		value, err := reader.GetFloat16(position)
		return Float16(value), err
	case Float32:
		value, err := reader.GetFloat32(position)
		return Float32(value), err
	case Float64:
		value, err := reader.GetFloat64(position)
		return Float64(value), err
	case Bool:
		value, err := reader.GetUint8(position)
		return Bool(value != 0), err
	case Int8Array:
		values, err := reader.GetInt8Array(position)
		return Int8Array(values.Append(nil)), err
	case Uint8Array:
		values, err := reader.GetUint8Array(position)
		return Uint8Array(bytes.Clone(values)), err
	case Int16Array:
		values, err := reader.GetInt16Array(position)
		return Int16Array(values.Append(nil)), err
	case Uint16Array:
		values, err := reader.GetUint16Array(position)
		return Uint16Array(values.Append(nil)), err
	case Int32Array:
		values, err := reader.GetInt32Array(position)
		return Int32Array(values.Append(nil)), err
	case Uint32Array:
		values, err := reader.GetUint32Array(position)
		return Uint32Array(values.Append(nil)), err
	case Int64Array:
		values, err := reader.GetInt64Array(position)
		return Int64Array(values.Append(nil)), err
	case Uint64Array:
		values, err := reader.GetUint64Array(position)
		return Uint64Array(values.Append(nil)), err
	case Float16Array:
		values, err := reader.GetFloat16Array(position)
		return Float16Array(values.Append(nil)), err
	case Float32Array:
		values, err := reader.GetFloat32Array(position)
		return Float32Array(values.Append(nil)), err
	case Float64Array:
		values, err := reader.GetFloat64Array(position)
		return Float64Array(values.Append(nil)), err
	case BoolArray:
		values, err := reader.GetBoolArray(position)
		return BoolArray(values), err
	case String:
		value, err := reader.GetString(position)
		return String(value), err
	case StringVector:
		return r.readStringVector(position)
	case Struct:
		types := StructTypes(field)
		bytes, err := reader.GetStruct(position, StructSize(types))
		if err != nil {
			return nil, err
		}
		scalars, err := readStruct(bytes, types)
		return Struct(scalars), err
	case StructArray:
		size := StructSize(field.Types)
		bytes, err := reader.GetStructArray(position, size)
		if err != nil {
			return nil, err
		}
		read := StructArray{Types: field.Types, Items: [][]Field{}}
		for start := 0; start < len(bytes); start += size {
			scalars, err := readStruct(bytes[start:start+size], field.Types)
			if err != nil {
				return nil, err
			}
			read.Items = append(read.Items, scalars)
		}
		return read, nil
	case TableField:
		table, err := r.readNested(position, field.Nested.Table)
		if err != nil {
			return nil, err
		}
		return TableField{Nested: Nested{From: field.Nested.From, Table: table}, Alignment: field.Alignment}, nil
	case Vector:
		return r.readVector(position, field)
	default:
		panic("unknown field")
	}
}

// readNested reads a table nested with SetTable
func (r descriptionReader) readNested(position int, table Table) (Table, error) {
	if r.readsInPlace(table) {
		return r.readInPlace(position, table)
	}

	// A position past the end leaves no bytes, which the first read fails for
	bytes := r.reader.Bytes()
	return ReadTable(bytes[min(max(position, 0), len(bytes)):], table)
}

// item is the bytes of a vector's item, or the error of reading it
type item struct {
	bytes []byte
	err   error
}

// readVector reads a vector's items, after checking that finding each from
// its ends alone finds what iterating finds
func (r descriptionReader) readVector(position int, field Vector) (Field, error) {
	items := field.Items
	vector, err := r.reader.GetVector(position)
	if err != nil {
		return nil, err
	}

	var iterated, inPlace []item
	for bytes, err := range vector.Items() {
		iterated = append(iterated, item{bytes, err})
	}
	for bytes, err := range vector.ItemsInPlace() {
		inPlace = append(inPlace, item{bytes, err})
	}

	if len(iterated) != vector.Len() || len(inPlace) != vector.Len() {
		return nil, fmt.Errorf("%w: a vector of %d items iterates over %d and %d in place",
			ErrMismatch, vector.Len(), len(iterated), len(inPlace))
	}

	for index := range vector.Len() {
		bytes, err := vector.Get(index)
		bytesInPlace, errInPlace := vector.GetInPlace(index)
		if !sameItem(item{bytes, err}, iterated[index]) || !sameItem(item{bytesInPlace, errInPlace}, inPlace[index]) {
			return nil, fmt.Errorf("%w: Get finds item %d otherwise than iterating", ErrMismatch, index)
		}
	}

	for index := range iterated {
		if iterated[index].err != nil {
			return nil, iterated[index].err
		}
		if inPlace[index].err != nil {
			return nil, inPlace[index].err
		}
	}

	if vector.Len() != len(items) {
		return nil, fmt.Errorf("%w: a vector of %d items, rather than %d", ErrMismatch, vector.Len(), len(items))
	}

	if err := r.checkTables(vector, items, iterated, inPlace); err != nil {
		return nil, err
	}

	read := Vector{Items: make([]Nested, 0, len(items)), Alignment: field.Alignment}
	for index, nested := range items {
		var table Table
		var err error
		if r.readsInPlace(nested.Table) {
			// At its start, with a reader of its offset type, which is its
			// parent's
			reader := tafla.NewTableReader(inPlace[index].bytes, nested.Table.Layout.TableLayout())
			table, err = descriptionReader{reader}.readInPlace(0, nested.Table)
		} else {
			// Only the last item has no padding after it
			nextAlignment := tafla.Align1
			if index+1 < len(items) {
				nextAlignment = field.ItemAlignment()
			}
			table, err = readItem(iterated[index].bytes, nested.Table, nextAlignment)
		}
		if err != nil {
			return nil, err
		}

		read.Items = append(read.Items, Nested{From: nested.From, Table: table})
	}

	return read, nil
}

// checkTables checks that GetTable and Tables find each item without a
// header as its offset type has it read: in place where that's its parent's,
// and within its own end otherwise
func (r descriptionReader) checkTables(vector tafla.Vector, items []Nested, bounded, inPlace []item) error {
	for _, offsetType := range OffsetTypes {
		expected := bounded
		if offsetType == r.reader.Layout().OffsetType() {
			expected = inPlace
		}
		described := func(index int) bool {
			return items[index].Table.Layout == Headerless(offsetType)
		}

		any := false
		for index := range items {
			if !described(index) {
				continue
			}
			any = true

			bytes, err := vector.GetTable(index, offsetType)
			if !sameItem(item{bytes, err}, expected[index]) {
				return fmt.Errorf("%w: GetTable finds item %d otherwise than its offset type has it read", ErrMismatch, index)
			}
		}
		if !any {
			continue
		}

		index := 0
		for bytes, err := range vector.Tables(offsetType) {
			if described(index) && !sameItem(item{bytes, err}, expected[index]) {
				return fmt.Errorf("%w: Tables finds item %d otherwise than GetTable", ErrMismatch, index)
			}
			index++
		}
		if index != vector.Len() {
			return fmt.Errorf("%w: Tables iterates over %d of %d items", ErrMismatch, index, vector.Len())
		}
	}

	return nil
}

// sameItem reports whether two items are the same bytes, from the same
// position, or the same error
func sameItem(a, b item) bool {
	if a.err != nil || b.err != nil {
		var x, y *tafla.DecodeError
		return errors.As(a.err, &x) && errors.As(b.err, &y) && *x == *y
	}

	return len(a.bytes) == len(b.bytes) && (len(a.bytes) == 0 || &a.bytes[0] == &b.bytes[0])
}

// readStringVector reads every string of a vector of strings, after checking
// that finding each from its ends alone finds what reading every string
// finds, and fails where reading any of them fails, with the error of the
// first that does
func (r descriptionReader) readStringVector(position int) (Field, error) {
	vector, err := r.reader.GetStringVector(position)
	if err != nil {
		return nil, err
	}

	strings, err := vector.Strings()
	if len(strings) != vector.Len() && err == nil {
		return nil, fmt.Errorf("%w: a vector of %d strings reads %d", ErrMismatch, vector.Len(), len(strings))
	}

	var firstErr error
	for index := range vector.Len() {
		value, valueErr := vector.Get(index)
		if valueErr != nil && firstErr == nil {
			firstErr = valueErr
		}
		if valueErr == nil && err == nil && value != strings[index] {
			return nil, fmt.Errorf("%w: Get finds string %d otherwise than Strings", ErrMismatch, index)
		}
	}
	if !sameItem(item{err: err}, item{err: firstErr}) {
		return nil, fmt.Errorf("%w: Get finds the strings failing with %v where Strings fails with %v", ErrMismatch, firstErr, err)
	}
	if err != nil {
		return nil, err
	}

	return StringVector(strings), nil
}

// readsInPlace reports whether a nested table is read in place: it has no
// header, and its parent's offset type
func (r descriptionReader) readsInPlace(table Table) bool {
	layout := table.Layout
	return !layout.Sized && !layout.Versioned && layout.OffsetType == r.reader.Layout().OffsetType()
}

// readInPlace reads the fields of a table nested at position, from offsets
// counted from its start, within its parent's bytes
func (r descriptionReader) readInPlace(position int, table Table) (Table, error) {
	read := Table{Layout: table.Layout}
	for index, field := range table.Fields {
		offset, err := r.reader.FieldOffset(position, index)
		if err != nil {
			return Table{}, err
		}

		var value Field
		if _, ok := field.(Absent); ok {
			// Its offset counts from the table's start
			value, err = readAbsent(offset - position)
		} else {
			value, err = r.readField(offset, field)
		}
		if err != nil {
			return Table{}, err
		}
		read.Fields = append(read.Fields, value)
	}

	missing, err := r.countMissing(position, false, table)
	if err != nil {
		return Table{}, err
	}
	read.Missing = missing

	return read, nil
}

// readStruct reads the scalars of a struct of types at their offsets in its
// bytes, which a TableReader reads in any layout
func readStruct(bytes []byte, types []ScalarType) ([]Field, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{})
	scalars := make([]Field, 0, len(types))

	offset := 0
	for _, scalar := range types {
		value, err := readScalar(reader, scalar, offset)
		if err != nil {
			return nil, err
		}
		scalars = append(scalars, value)
		offset += scalar.Size()
	}

	return scalars, nil
}

func readScalar(reader tafla.TableReader, scalar ScalarType, position int) (Field, error) {
	switch scalar {
	case Int8Type:
		value, err := reader.GetInt8(position)
		return Int8(value), err
	case Uint8Type:
		value, err := reader.GetUint8(position)
		return Uint8(value), err
	case Int16Type:
		value, err := reader.GetInt16(position)
		return Int16(value), err
	case Uint16Type:
		value, err := reader.GetUint16(position)
		return Uint16(value), err
	case Int32Type:
		value, err := reader.GetInt32(position)
		return Int32(value), err
	case Uint32Type:
		value, err := reader.GetUint32(position)
		return Uint32(value), err
	case Int64Type:
		value, err := reader.GetInt64(position)
		return Int64(value), err
	case Uint64Type:
		value, err := reader.GetUint64(position)
		return Uint64(value), err
	case Float16Type:
		value, err := reader.GetFloat16(position)
		return Float16(value), err
	case Float32Type:
		value, err := reader.GetFloat32(position)
		return Float32(value), err
	default:
		value, err := reader.GetFloat64(position)
		return Float64(value), err
	}
}
