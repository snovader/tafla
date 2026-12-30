package tafla

import (
	"encoding/binary"
	"math"
	"math/bits"
)

// TableSizer counts the bytes of a table, so that a [TableWriter] can write
// it into bytes of exactly that length.
//
// It's for code that knows a table's fields before it writes them, such as
// the code that tafla-gen generates, which writes tables without recording
// their fields as [TableBuilder] does.
//
// The fields are added in order, each with its type's method, which takes
// what decides its length: nothing for a scalar, the count of an array, the
// string itself. A nested table is added with [TableSizer.AddTable], and a
// vector with [TableSizer.AddVector], and the fields of each such table then
// follow between [TableSizer.StartTable] and [TableSizer.EndTable], or after
// [TableSizer.StartTableWithOffsetType] for a table whose offset type isn't
// its parent's. The sizer pads arrays and nested tables as TableBuilder does,
// so a writer that takes the same fields in the same order writes each where
// the sizer counted it.
//
// Fields whose sizes the schema fixes, which code generated from it can lay
// out itself, are added together: a table's first such fields with
// [TableSizer.AddFields], and nested tables of only such fields, or that end
// in numeric arrays after them, with [TableSizer.AddTableBytes].
//
// Adding a field doesn't fail: [TableSizer.Writer] returns the error of a
// table too long for its layout's offset type, of a nested table too long
// for an offset type of its own, or of an array of 0-byte structs, as
// TableBuilder's setter of the field would have.
//
// A sizer is one that [NewTableSizer] returned without an error. The zero
// TableSizer, which it returns with an error, isn't a sizer: what it counts
// is unspecified, and its writer may panic.
type TableSizer struct {
	// The table's length so far, which is where the next field goes. It's in
	// uint64, so that it holds lengths past any table, and past any int on a
	// 32-bit host, up to past.
	position uint64
	// The start of the table being sized, which arrays are aligned from: 0
	// for the root, and past its header for the tables nested in it
	table uint64
	// The number of the root's fields
	fields int
	// The longest table that the offset type addresses, and an int holds
	maxLength uint64
	// The offset size of the table being sized, which width returns: the
	// layout's, or that of a nested table started with an offset type of its
	// own. It fits in the padding before failure, so the sizer is no larger
	// for it.
	offsetSize uint8
	// NotWholeStructs, after an array of 0-byte structs, or TooLong, after a
	// nested table too long for an offset type of its own, which ByteLength
	// reports. It's kept as a value, so that AddStructArray, which can fail,
	// is cheap enough to inline.
	//
	// A sizer that failed with TooLong counts no table that it can write, so
	// it keeps that table's error in the fields that it counted the root
	// with, rather than in fields of its own, which every sizer would hold:
	// the table's number of fields in fields, its length in maxLength and its
	// offset type in layout.
	failure BuildErrorKind
	layout  TableLayout
}

// SizerParent is the table that a nested table or vector item was started
// in, which [TableSizer.EndTable] takes back.
type SizerParent struct {
	table uint64
	// The number of fields of a table started with an offset type of its
	// own, whose last one its error names, and 0 for one started with its
	// parent's
	fields int
	// The parent's offset size, for a table started with an offset type of
	// its own, and 0 for one started with its parent's, which EndTable has
	// nothing to check or restore for. Where both calls are inlined, the
	// compiler sees the 0 and drops the comparison, as it does for
	// [WriterParent].
	offsetSize uint8
}

// NewTableSizer starts sizing a table of fields fields in layout, which its
// readers must use too, and whose version its writer writes in the header
// when it has one. It fails with
// VersionTooLarge or HeaderTooLong, as [NewTableBuilder] does, and panics,
// as it does, if fields is negative.
func NewTableSizer(fields int, layout TableLayout) (TableSizer, error) {
	if layout.version > layout.offsetType.MaxValue() || uint64(fields) > layout.maxFields() {
		return TableSizer{}, layout.sizerFailure(fields)
	}

	// Built in place, rather than built and then copied. The header's length
	// is counted in uint64, since a header of uint32 offsets can be longer
	// than a 32-bit int holds.
	return TableSizer{
		position:   uint64(layout.HeaderSize()) + uint64(fields)*uint64(layout.offsetType.Size()),
		fields:     fields,
		maxLength:  layout.maxLength(),
		offsetSize: uint8(layout.offsetType.Size()),
		layout:     layout,
	}, nil
}

// sizerFailure panics for a negative number of fields, and returns the
// error of a version or header that doesn't fit
func (l TableLayout) sizerFailure(fields int) error {
	if err := l.checkVersion(); err != nil {
		return err
	}
	_, err := l.headerLength(fields)

	return err
}

// ByteLength returns the byte length of the table, with every field added.
//
// It fails with TooLong if the table is too long for its layout's offset
// type: longer than 255 bytes, 64 KiB or 4 GiB, or than an int on a 32-bit
// host. Since the sizer checks the length once, with every field added, the
// error names the root's last field and the length that all the fields make
// the table, rather than the field that made it too long, which
// TableBuilder's setters name, as Java's and C#'s sizers do. A nested table
// too long for an offset type of its own, which
// [TableSizer.StartTableWithOffsetType] started, fails with TooLong the same
// way, whether or not the root is too long: with that table's last field,
// the length of all its fields, and its offset type, and the first such
// table's when there are several. It fails with NotWholeStructs if an array
// of 0-byte structs was added, whether or not a table is too long.
func (s *TableSizer) ByteLength() (int, error) {
	if s.failure == 0 && s.position <= s.maxLength {
		return int(s.position), nil
	}

	return 0, s.failed()
}

// failed returns the failure that ByteLength reports
func (s *TableSizer) failed() error {
	if s.failure == NotWholeStructs {
		return &BuildError{Kind: NotWholeStructs}
	}

	// The root's length so far, or that of the nested table that
	// endOffsetType kept
	length := s.position
	if s.failure == TooLong {
		length = s.maxLength
	}

	return &BuildError{Kind: TooLong, Index: max(s.fields-1, 0), Length: length, OffsetType: s.layout.offsetType}
}

// Writer returns a writer of the table into new bytes of its length, which
// takes its fields in the order that they were added. It fails with the
// errors of [TableSizer.ByteLength], before allocating the bytes.
func (s *TableSizer) Writer() (TableWriter, error) {
	return s.AppendWriter(nil)
}

// AppendWriter returns a writer of the table after the bytes of dst, into its
// capacity when it has room and into new bytes otherwise, as append does.
// [TableWriter.Bytes] returns dst with the table appended. It fails with the
// errors of [TableSizer.ByteLength], before writing or allocating any bytes.
//
// The table's arrays are aligned from its start, so they're aligned in
// memory only when it starts at a multiple of 8 from an aligned address, as
// it does after an empty dst. Otherwise, readers copy them.
func (s *TableSizer) AppendWriter(dst []byte) (TableWriter, error) {
	length, err := s.ByteLength()
	if err != nil {
		return TableWriter{}, err
	}

	return newTableWriter(dst, length, s.fields, s.layout), nil
}

// AppendTable appends a table of fields fields in layout, of length bytes,
// to dst, into its capacity when it has room and into new bytes otherwise,
// as append does, and writes its header, with the layout's version when it
// has one. It returns dst with the table appended, and the table's bytes,
// header included, which the caller writes every other byte of, since they
// aren't zeroed in bytes that it reuses: each field's offset and the field.
//
// It's for the code that tafla-gen generates, outside the compatibility
// promise of the rest of the API: it may change in any release, with the
// generator. Like [TableSizer.ByteLength], AppendTable fails with TooLong,
// naming the last field, if length is past what the layout's offset type
// addresses or an int holds. It fails with
// VersionTooLarge or HeaderTooLong and panics as [NewTableSizer] does, and
// panics if length is shorter than the header.
func AppendTable(dst []byte, fields int, layout TableLayout, length uint64) (whole, table []byte, err error) {
	if layout.version > layout.offsetType.MaxValue() || uint64(fields) > layout.maxFields() {
		return nil, nil, layout.sizerFailure(fields)
	}
	// The header fits, so its length doesn't overflow
	if length < uint64(layout.HeaderSize())+uint64(fields)*uint64(layout.offsetType.Size()) {
		panic("tafla: a table's length is shorter than its header")
	}
	if length > layout.maxLength() {
		return nil, nil, &BuildError{Kind: TooLong, Index: max(fields-1, 0), Length: length, OffsetType: layout.offsetType}
	}

	whole, table = appendBytes(dst, int(length))
	if layout.sized || layout.versioned {
		putHeader(table, layout)
	}

	return whole, table, nil
}

// StartTable starts the fields of a nested table or vector item of fields
// fields, after its parent's [TableSizer.AddTable] or
// [TableSizer.AddVector]. The table has its parent's offset type.
func (s *TableSizer) StartTable(fields int) SizerParent {
	parent := SizerParent{table: s.table}
	s.table = s.position
	s.position = min(s.position+elements(fields)*s.width(), past)

	return parent
}

// StartTableWithOffsetType starts the fields of a nested table or vector
// item as [TableSizer.StartTable] does, for a table whose offsets, counts
// and item ends are of offsetType, which may differ from its parent's, as
// [TableWriter.StartTableWithOffsetType] then writes it.
//
// The table's length is limited by its own offset type, which
// [TableSizer.EndTable] checks: [TableSizer.ByteLength] fails with TooLong
// for a table longer than offsetType addresses, though its parent has room
// for it.
func (s *TableSizer) StartTableWithOffsetType(fields int, offsetType OffsetType) SizerParent {
	parent := SizerParent{table: s.table, fields: fields, offsetSize: s.offsetSize}

	s.offsetSize = uint8(offsetType.Size())
	s.table = s.position
	s.position = min(s.position+elements(fields)*s.width(), past)

	return parent
}

// EndTable ends the fields of the table that [TableSizer.StartTable] or
// [TableSizer.StartTableWithOffsetType] started. After the latter, it checks
// the table's length against its own offset type, and returns to its
// parent's.
func (s *TableSizer) EndTable(parent SizerParent) {
	if parent.offsetSize != 0 {
		s.endOffsetType(parent)
	}

	s.table = parent.table
}

// endOffsetType ends a table started with an offset type of its own: it
// keeps the error of the first one that's too long for it, for ByteLength,
// and restores the parent's offset size. It's a call, rather than a part of
// EndTable, so that EndTable stays cheap to inline for the tables that have
// their parent's offset type, which never reach it.
//
//go:noinline
func (s *TableSizer) endOffsetType(parent SizerParent) {
	// 4, 2 and 1 bytes are Uint32, Uint16 and Uint8
	offsetType := OffsetType(3 - bits.Len8(s.offsetSize))
	length := s.position - s.table

	if s.failure == 0 && length > (TableLayout{offsetType: offsetType}).maxLength() {
		s.failure = TooLong
		s.fields = parent.fields
		s.maxLength = length
		s.layout.offsetType = offsetType
	}

	s.offsetSize = parent.offsetSize
}

// AddInt8 adds an int8 field.
func (s *TableSizer) AddInt8() { s.add(1) }

// AddUint8 adds a uint8 field.
func (s *TableSizer) AddUint8() { s.add(1) }

// AddInt16 adds an int16 field.
func (s *TableSizer) AddInt16() { s.add(2) }

// AddUint16 adds a uint16 field.
func (s *TableSizer) AddUint16() { s.add(2) }

// AddInt32 adds an int32 field.
func (s *TableSizer) AddInt32() { s.add(4) }

// AddUint32 adds a uint32 field.
func (s *TableSizer) AddUint32() { s.add(4) }

// AddInt64 adds an int64 field.
func (s *TableSizer) AddInt64() { s.add(8) }

// AddUint64 adds a uint64 field.
func (s *TableSizer) AddUint64() { s.add(8) }

// AddFloat16 adds a float16 field.
func (s *TableSizer) AddFloat16() { s.add(2) }

// AddFloat32 adds a float32 field.
func (s *TableSizer) AddFloat32() { s.add(4) }

// AddFloat64 adds a float64 field.
func (s *TableSizer) AddFloat64() { s.add(8) }

// AddInt8Array adds an array field of count int8s.
func (s *TableSizer) AddInt8Array(count int) { s.addArray(elements(count), Align1) }

// AddUint8Array adds an array field of count uint8s.
func (s *TableSizer) AddUint8Array(count int) { s.addArray(elements(count), Align1) }

// AddInt16Array adds an array field of count int16s.
func (s *TableSizer) AddInt16Array(count int) { s.addArray(elements(count)*2, Align2) }

// AddUint16Array adds an array field of count uint16s.
func (s *TableSizer) AddUint16Array(count int) { s.addArray(elements(count)*2, Align2) }

// AddInt32Array adds an array field of count int32s.
func (s *TableSizer) AddInt32Array(count int) { s.addArray(elements(count)*4, Align4) }

// AddUint32Array adds an array field of count uint32s.
func (s *TableSizer) AddUint32Array(count int) { s.addArray(elements(count)*4, Align4) }

// AddInt64Array adds an array field of count int64s.
func (s *TableSizer) AddInt64Array(count int) { s.addArray(elements(count)*8, Align8) }

// AddUint64Array adds an array field of count uint64s.
func (s *TableSizer) AddUint64Array(count int) { s.addArray(elements(count)*8, Align8) }

// AddFloat16Array adds an array field of count float16s.
func (s *TableSizer) AddFloat16Array(count int) { s.addArray(elements(count)*2, Align2) }

// AddFloat32Array adds an array field of count float32s.
func (s *TableSizer) AddFloat32Array(count int) { s.addArray(elements(count)*4, Align4) }

// AddFloat64Array adds an array field of count float64s.
func (s *TableSizer) AddFloat64Array(count int) { s.addArray(elements(count)*8, Align8) }

// AddBoolArray adds an array field of count bools, a byte each.
func (s *TableSizer) AddBoolArray(count int) { s.addArray(elements(count), Align1) }

// AddString adds a string field, of its bytes, which are UTF-8 if it is.
func (s *TableSizer) AddString(value string) {
	s.add(min(s.width()+uint64(len(value)), past))
}

// AddStringVector adds a vector of strings: its count, the end of each
// string, and the strings' bytes, which are UTF-8 if they are.
func (s *TableSizer) AddStringVector(values []string) {
	s.add(stringVectorBytes(values, s.width()))
}

// AddStruct adds a struct field of size bytes.
func (s *TableSizer) AddStruct(size int) {
	s.add(min(uint64(size), past))
}

// AddStructArray adds an array of count structs of size bytes each, padded
// so that they start at a multiple of alignment from the start of the
// table. [TableSizer.Writer] fails with NotWholeStructs if size is 0, as
// [TableBuilder.SetStructArray] does.
func (s *TableSizer) AddStructArray(count, size int, alignment Alignment) {
	high, byteLength := bits.Mul64(uint64(count), uint64(size))
	if high != 0 {
		byteLength = past
	}
	s.addArray(min(byteLength, past), alignment)

	if size == 0 {
		s.failure = NotWholeStructs
	}
}

// AddTable adds a nested table, padded to start at a multiple of alignment,
// whose fields then follow between [TableSizer.StartTable] and
// [TableSizer.EndTable].
func (s *TableSizer) AddTable(alignment Alignment) {
	s.position = min(s.position+alignment.padding(s.position-s.table), past)
}

// AddAbsent adds an absent field, which [TableWriter.SetAbsent] writes: it
// adds nothing, since the field takes no bytes but its offset, which the
// table's offsets count.
//
// Deprecated: Leave an absent field out of the sizer. AddAbsent remains so
// that code generated before still builds.
func (s *TableSizer) AddAbsent() {}

// AddVector adds a vector of count tables, whose fields then follow, each
// between [TableSizer.StartTable] and [TableSizer.EndTable].
func (s *TableSizer) AddVector(count int) {
	s.add(vectorBytes(elements(count), s.width()))
}

// AddFields adds the first fields of the table being sized, of byteLength
// bytes in all after its offsets, whose sizes the schema fixes:
// scalars, structs, and nested tables of only such fields, which have no
// padding. [TableWriter.ReserveFields] returns their bytes, which the caller
// lays them out in. It's called first, after [NewTableSizer] or
// [TableSizer.StartTable], in place of those fields' adders, and the table's
// other fields follow with theirs.
//
// count, the number of those fields, is unused, since the sizer checks the
// table's length once, rather than between the root's fields: it remains so
// that code generated before still builds.
//
// It's for the code that tafla-gen generates, outside the compatibility
// promise of the rest of the API: it may change in any release, with the
// generator.
func (s *TableSizer) AddFields(count, byteLength int) {
	s.position = min(s.position+min(uint64(byteLength), past), past)
}

// AddTableBytes adds count blocks of byteLength bytes each, of nested tables
// that the caller lays out itself, as [TableSizer.AddFields] adds a table's
// first fields. A nested table whose fields' sizes the schema fixes is one
// block: a field's table, after [TableSizer.AddTable], or each item of a
// vector, all of the same length, after [TableSizer.AddVector]. A nested
// table that ends in numeric arrays, after fields of fixed size, is one block
// of its bytes without the arrays' elements, and then each array's elements,
// as blocks of their size. The caller counts every offset, count and byte of
// padding in them.
//
// It takes the place of each table's [TableSizer.StartTable], adders and
// [TableSizer.EndTable]. [TableWriter.ReserveTableBytes] returns each table's
// bytes, with its arrays' elements, in one call, or
// [TableWriter.ReserveFixedVector] all the items' bytes together.
//
// It's for the code that tafla-gen generates, outside the compatibility
// promise of the rest of the API: it may change in any release, with the
// generator.
func (s *TableSizer) AddTableBytes(count, byteLength int) {
	high, length := bits.Mul64(uint64(count), uint64(byteLength))
	if high != 0 {
		length = past
	}
	s.position = min(s.position+min(length, past), past)
}

// add adds a field of byteLength bytes, without padding
func (s *TableSizer) add(byteLength uint64) {
	s.position = min(s.position+byteLength, past)
}

// addArray adds an array of byteLength bytes after its count, padded so
// that its elements are aligned
func (s *TableSizer) addArray(byteLength uint64, alignment Alignment) {
	s.position = min(s.position+arrayBytes(s.position-s.table, s.width(), byteLength, alignment), past)
}

// width returns the offset size, the width of offsets, lengths and header
// slots. It reads the size that NewTableSizer stored, rather than calling
// [OffsetType.Size], which would cost the inliner 6 more in each adder. The
// load is also 4 instructions shorter than Size()'s shift, whose count Go
// checks.
func (s *TableSizer) width() uint64 {
	return uint64(s.offsetSize)
}

// elements returns a count of elements of up to 8 bytes, as a number whose
// product with their size is at most past
func elements(count int) uint64 {
	return min(uint64(count), past/8)
}

// TableWriter writes a table forward into bytes of exactly its length, which
// a [TableSizer] counted.
//
// It doesn't record the fields first, as [TableBuilder] does before it writes
// them through a writer of its own. It comes from [TableSizer.Writer] or
// [TableSizer.AppendWriter], and takes the fields that the sizer added, in
// the same order, each with its index in its table.
//
// Each field's offset is written as the writer reaches the field. A nested
// table follows its parent's [TableWriter.SetTable], between
// [TableWriter.StartTable] and [TableWriter.EndTable]; the items of a vector
// follow its [TableWriter.SetVector] the same way, each followed by
// [TableWriter.SetItemEnd], which writes where it ends, or its
// [TableWriter.SetVectorAligned] and [TableWriter.SetItemEndAligned], which
// pad each item to an alignment. Arrays and nested
// tables are padded so that their elements are aligned from their table's
// start, as the sizer counts them. The writer writes every byte of a table
// whose fields are as sized, its padding's zeros too, so the bytes that
// AppendWriter writes into needn't be zero. Fields that the sizer added
// together, which the caller lays out itself, it reserves together:
// [TableWriter.ReserveFields] for a table's first fields,
// [TableWriter.ReserveTableBytes] for a nested table and
// [TableWriter.ReserveFixedVector] for a vector of such tables.
//
// It's the target of the code that tafla-gen generates, whose calls follow
// from the schema, so it doesn't check them again: fields are set in index
// order, each once, as the sizer added them, and each item of a vector
// started with [TableWriter.SetVector] is followed by its
// [TableWriter.SetItemEnd]. A field index outside its table, or an item
// outside its vector, writes an offset or item end over another slot or
// field, so the table's bytes are undefined, though never outside
// the table's bytes: a write past them panics, as indexing a slice past its
// length does. Hand-written tables use TableBuilder, which checks every
// field.
//
// Fields that differ from those that the sizer added, such as values that
// changed in between, never write outside the table's bytes either. A field
// that would end past them panics, and [TableWriter.Bytes] fails with
// NotAsSized for fields that didn't fill the table.
type TableWriter struct {
	// The table's bytes, of its length exactly
	bytes []byte
	// The bytes that Bytes returns, which end with the table's
	whole []byte
	// Where the next field goes, from the table's start
	position int
	// The start of the table being written, which its offsets count from: 0
	// for the root
	table int
	// The position of that table's first offset
	slots int
	// The byte length of the root's header slots, which its offsets follow
	headerSize int
	// The offset size, the width of offsets, counts, item ends and header
	// slots
	width int
	// The first error of an array of structs given bytes that aren't whole
	// structs, which Bytes returns
	err *BuildError
}

// WriterParent is the table that a nested table or vector item was started
// in, which [TableWriter.EndTable] takes back.
type WriterParent struct {
	table int
	// The parent's offset size, for a table started with an offset type of
	// its own, and 0 for one started with its parent's, whose EndTable has
	// none to restore. Where both calls are inlined, the compiler sees the 0
	// and drops the comparison, so that a table of its parent's offset type
	// is started and ended in the instructions that it took before nested
	// tables had offset types.
	width int
}

// VectorPosition is the position of a vector that [TableWriter.SetVector]
// wrote, which [TableWriter.SetItemEnd] takes.
type VectorPosition struct {
	position int
}

// newTableWriter writes the header of the root table of fields fields after
// dst, into length bytes that it appends, which the sizer or TableBuilder
// checked are at least the header and at most what the offset type
// addresses
func newTableWriter(dst []byte, length, fields int, layout TableLayout) TableWriter {
	whole, table := appendBytes(dst, length)
	if layout.sized || layout.versioned {
		putHeader(table, layout)
	}

	// Built in place, rather than built and then copied
	width := layout.offsetType.Size()
	headerSize := layout.HeaderSize()
	return TableWriter{
		bytes:      table,
		whole:      whole,
		position:   headerSize + fields*width,
		slots:      headerSize,
		headerSize: headerSize,
		width:      width,
	}
}

// appendBytes appends length bytes to dst, and returns dst with them
// appended and those bytes. They're new zeros unless dst has room for them
// in its capacity, and exactly as many when dst is nil.
func appendBytes(dst []byte, length int) (whole, appended []byte) {
	start := len(dst)
	switch {
	case dst == nil:
		whole = make([]byte, length)
	case cap(dst)-start >= length:
		whole = dst[:start+length]
	default:
		whole = append(dst, make([]byte, length)...)
	}

	return whole, whole[start : start+length : start+length]
}

// putHeader writes the header slots of table in layout: its length, when
// it's sized, and then the layout's version, when it has one
func putHeader(table []byte, layout TableLayout) {
	width := layout.offsetType.Size()
	if layout.sized {
		putSlot(table, 0, width, uint32(len(table)))
	}
	if layout.versioned {
		putSlot(table, layout.HeaderSize()-width, width, layout.version)
	}
}

// Bytes returns the bytes that the writer wrote the table into, rather than a
// copy: the table's own, from [TableSizer.Writer], or dst with the table
// appended, from [TableSizer.AppendWriter]. It fails with NotAsSized if the
// fields didn't fill the table, as when they differ from those that the
// sizer added, and with NotWholeStructs if an array of structs was given
// bytes that aren't whole structs.
func (w *TableWriter) Bytes() ([]byte, error) {
	if w.err != nil {
		return nil, w.err
	}

	if w.position != len(w.bytes) {
		return nil, &BuildError{Kind: NotAsSized, Written: w.position, Length: uint64(len(w.bytes))}
	}

	return w.whole, nil
}

// StartTable starts the fields of a nested table or vector item of fields
// fields, after its parent's [TableWriter.SetTable] or
// [TableWriter.SetVector]. The table has its parent's offset type.
func (w *TableWriter) StartTable(fields int) WriterParent {
	parent := WriterParent{table: w.table}

	w.table = w.position
	w.slots = w.position
	w.position += fields * w.width

	return parent
}

// StartTableWithOffsetType starts the fields of a nested table or vector
// item as [TableWriter.StartTable] does, for a table whose offsets, counts
// and item ends are of offsetType, which may differ from its parent's. The
// parent's own slots, the field's offset or the vector's count and ends,
// keep the parent's offset type, which [TableWriter.EndTable] restores.
//
// The table's length is limited by its own offset type, which the writer
// doesn't check. Its sizer does, for a table that it started with
// [TableSizer.StartTableWithOffsetType], which mirrors this call.
func (w *TableWriter) StartTableWithOffsetType(fields int, offsetType OffsetType) WriterParent {
	parent := WriterParent{table: w.table, width: w.width}

	w.width = offsetType.Size()
	w.table = w.position
	w.slots = w.position
	w.position += fields * w.width

	return parent
}

// EndTable ends the fields of the table that [TableWriter.StartTable] or
// [TableWriter.StartTableWithOffsetType] started, and returns to its
// parent's offset type.
func (w *TableWriter) EndTable(parent WriterParent) {
	if parent.width != 0 {
		w.width = parent.width
	}

	w.table = parent.table
	// Only the root starts at 0, and only its offsets follow a header
	if parent.table == 0 {
		w.slots = w.headerSize
	} else {
		w.slots = parent.table
	}
}

// SetInt8 writes int8 field index.
func (w *TableWriter) SetInt8(index int, value int8) {
	w.SetUint8(index, uint8(value))
}

// SetUint8 writes uint8 field index.
func (w *TableWriter) SetUint8(index int, value uint8) {
	w.setOffset(index)
	w.bytes[w.position] = value
	w.position++
}

// SetInt16 writes int16 field index.
func (w *TableWriter) SetInt16(index int, value int16) {
	w.SetUint16(index, uint16(value))
}

// SetUint16 writes uint16 field index.
func (w *TableWriter) SetUint16(index int, value uint16) {
	w.setOffset(index)
	binary.LittleEndian.PutUint16(w.bytes[w.position:], value)
	w.position += 2
}

// SetInt32 writes int32 field index.
func (w *TableWriter) SetInt32(index int, value int32) {
	w.SetUint32(index, uint32(value))
}

// SetUint32 writes uint32 field index.
func (w *TableWriter) SetUint32(index int, value uint32) {
	w.setOffset(index)
	binary.LittleEndian.PutUint32(w.bytes[w.position:], value)
	w.position += 4
}

// SetInt64 writes int64 field index.
func (w *TableWriter) SetInt64(index int, value int64) {
	w.SetUint64(index, uint64(value))
}

// SetUint64 writes uint64 field index.
func (w *TableWriter) SetUint64(index int, value uint64) {
	w.setOffset(index)
	binary.LittleEndian.PutUint64(w.bytes[w.position:], value)
	w.position += 8
}

// SetFloat16 writes float16 field index, of value rounded to the nearest
// float16, as [Float16FromFloat32] rounds it.
func (w *TableWriter) SetFloat16(index int, value float32) {
	w.SetUint16(index, uint16(Float16FromFloat32(value)))
}

// SetFloat32 writes float32 field index.
func (w *TableWriter) SetFloat32(index int, value float32) {
	w.SetUint32(index, math.Float32bits(value))
}

// SetFloat64 writes float64 field index.
func (w *TableWriter) SetFloat64(index int, value float64) {
	w.SetUint64(index, math.Float64bits(value))
}

// SetInt8Array writes array field index of int8s.
func (w *TableWriter) SetInt8Array(index int, values []int8) {
	putElements(w.reserveArray(index, len(values), Align1), values)
}

// SetUint8Array writes array field index of uint8s.
func (w *TableWriter) SetUint8Array(index int, values []uint8) {
	putElements(w.reserveArray(index, len(values), Align1), values)
}

// SetInt16Array writes array field index of int16s.
func (w *TableWriter) SetInt16Array(index int, values []int16) {
	putElements(w.reserveArray(index, len(values), Align2), values)
}

// SetUint16Array writes array field index of uint16s.
func (w *TableWriter) SetUint16Array(index int, values []uint16) {
	putElements(w.reserveArray(index, len(values), Align2), values)
}

// SetInt32Array writes array field index of int32s.
func (w *TableWriter) SetInt32Array(index int, values []int32) {
	putElements(w.reserveArray(index, len(values), Align4), values)
}

// SetUint32Array writes array field index of uint32s.
func (w *TableWriter) SetUint32Array(index int, values []uint32) {
	putElements(w.reserveArray(index, len(values), Align4), values)
}

// SetInt64Array writes array field index of int64s.
func (w *TableWriter) SetInt64Array(index int, values []int64) {
	putElements(w.reserveArray(index, len(values), Align8), values)
}

// SetUint64Array writes array field index of uint64s.
func (w *TableWriter) SetUint64Array(index int, values []uint64) {
	putElements(w.reserveArray(index, len(values), Align8), values)
}

// SetFloat16Array writes array field index of float16s, as their bits,
// unconverted.
func (w *TableWriter) SetFloat16Array(index int, values []Float16) {
	putElements(w.reserveArray(index, len(values), Align2), values)
}

// SetFloat32Array writes array field index of float32s.
func (w *TableWriter) SetFloat32Array(index int, values []float32) {
	putElements(w.reserveArray(index, len(values), Align4), values)
}

// SetFloat64Array writes array field index of float64s.
func (w *TableWriter) SetFloat64Array(index int, values []float64) {
	putElements(w.reserveArray(index, len(values), Align8), values)
}

// SetBoolArray writes array field index of bools, as a uint8 array of 1 for
// each true value and 0 for each false one.
func (w *TableWriter) SetBoolArray(index int, values []bool) {
	w.SetUint8Array(index, boolBytes(values))
}

// SetString writes string field index, as its bytes, which are UTF-8 if it
// is.
func (w *TableWriter) SetString(index int, value string) {
	bytes, position, width := w.bytes, w.position, w.width
	w.putOffsetAndCount(bytes, index, position, width, len(value))

	position += width
	w.position = position + copy(bytes[position:position+len(value)], value)
}

// SetStringVector writes field index, a vector of strings: its count, the
// end of each string from the vector's position, and then the strings'
// bytes, which are UTF-8 if they are, one after another.
func (w *TableWriter) SetStringVector(index int, values []string) {
	bytes, vector, width := w.bytes, w.position, w.width
	w.putOffsetAndCount(bytes, index, vector, width, len(values))

	// The end of each string, which is written after the string
	position := vector + (len(values)+1)*width
	for item, value := range values {
		position += copy(bytes[position:position+len(value)], value)
		putSlot(bytes, vector+(item+1)*width, width, uint32(position-vector))
	}
	w.position = position
}

// SetAbsent writes field index as absent: an offset of 0 and no value, which
// the sizer adds nothing for. A reader finds it by comparing the field's
// offset, from [TableReader.RootOffset], with 0, or one from
// [TableReader.FieldOffset] with the nested table's position, before it
// reads the field, so only a format whose readers make that check for the
// field, such as code generated from a schema that declares it optional, can
// leave it out. The offset is written as any other, since the bytes that
// [TableSizer.AppendWriter] reuses aren't zeroed.
func (w *TableWriter) SetAbsent(index int) {
	w.putSlot(w.slots+index*w.width, 0)
}

// SetStruct writes struct field index from its bytes: its scalars,
// little-endian, one after another, which are written as they are, without
// padding.
func (w *TableWriter) SetStruct(index int, bytes []byte) {
	w.setOffset(index)
	w.position += copy(w.bytes[w.position:w.position+len(bytes)], bytes)
}

// ReserveStruct writes the offset of struct field index, of size bytes, and
// returns its bytes, which the caller writes the struct's scalars into,
// little-endian, before the next field, as the code that tafla-gen generates
// writes its structs. They aren't zeroed in bytes that
// [TableSizer.AppendWriter] reuses.
func (w *TableWriter) ReserveStruct(index, size int) []byte {
	w.setOffset(index)

	start := w.position
	w.position += size
	return w.bytes[start:w.position:w.position]
}

// SetStructArray writes field index, an array of structs of size bytes each,
// from their bytes one after another, which it counts. It's padded so that
// the structs start at a multiple of alignment from the start of the table,
// which is the size of the structs' largest scalar. [TableWriter.Bytes]
// fails with NotWholeStructs if size is 0 or the bytes aren't a whole number
// of structs.
func (w *TableWriter) SetStructArray(index int, bytes []byte, size int, alignment Alignment) {
	if size <= 0 || len(bytes)%size != 0 {
		if w.err == nil {
			w.err = &BuildError{Kind: NotWholeStructs, Length: uint64(len(bytes)), Size: size}
		}
		return
	}

	copy(w.ReserveStructArray(index, len(bytes)/size, size, alignment), bytes)
}

// ReserveStructArray writes the offset and count of field index, an array of
// count structs of size bytes each, padded so that they start at a multiple
// of alignment from the start of the table, which is the size of the
// structs' largest scalar. It returns the bytes of the structs, count times
// size, which the caller writes each struct's scalars into, little-endian,
// before the next field, as the code that tafla-gen generates writes its
// structs without collecting their bytes first. They aren't zeroed in bytes
// that [TableSizer.AppendWriter] reuses.
func (w *TableWriter) ReserveStructArray(index, count, size int, alignment Alignment) []byte {
	w.startArray(index, count, alignment)

	start := w.position
	w.position += count * size
	return w.bytes[start:w.position:w.position]
}

// ReserveFields returns the bytes of the table being written from its start,
// a root's header included, to the end of its first fields, of byteLength
// bytes after its offsets, which [TableSizer.AddFields] added. The caller
// writes those fields' offsets into their slots, and the fields at those
// offsets: every byte of them, since they aren't zeroed in bytes that
// [TableSizer.AppendWriter] reuses, and none of the header. It's called
// first, after AppendWriter or [TableWriter.StartTable], in place of those
// fields' setters, and the table's other fields follow with theirs. The
// bytes start at the table's start, as its offsets count, so that the caller
// writes each field at its offset.
//
// It's for the code that tafla-gen generates, outside the compatibility
// promise of the rest of the API: it may change in any release, with the
// generator.
func (w *TableWriter) ReserveFields(byteLength int) []byte {
	w.position += byteLength
	return w.bytes[w.table:w.position:w.position]
}

// ReserveTableBytes returns the bytes of a nested table of byteLength bytes,
// which [TableSizer.AddTableBytes] added, and which the caller writes whole,
// its offsets and its fields, in place of [TableWriter.StartTable], its
// setters and [TableWriter.EndTable]: after its parent's
// [TableWriter.SetTable], or as a vector item before its
// [TableWriter.SetItemEnd]. They aren't zeroed in bytes that
// [TableSizer.AppendWriter] reuses, so the caller zeroes the padding before
// an array too, and writes the array's elements with [PutElements].
//
// It's for the code that tafla-gen generates, outside the compatibility
// promise of the rest of the API: it may change in any release, with the
// generator.
func (w *TableWriter) ReserveTableBytes(byteLength int) []byte {
	start := w.position
	w.position += byteLength
	return w.bytes[start:w.position:w.position]
}

// SetTable writes the offset of nested table field index, padded to start at
// a multiple of alignment, whose fields then follow between
// [TableWriter.StartTable] and [TableWriter.EndTable].
func (w *TableWriter) SetTable(index int, alignment Alignment) {
	// A table that needs no alignment, as one of scalars and strings, which
	// most tables nested in place are, skips the setup of padding it by 0
	if alignment != Align1 {
		w.pad(int(alignment.padding(uint64(w.position - w.table))))
	}
	w.setOffset(index)
}

// SetVector writes the offset and count of vector field index, of count
// tables, whose items then follow, each between [TableWriter.StartTable] and
// [TableWriter.EndTable] and then [TableWriter.SetItemEnd].
func (w *TableWriter) SetVector(index, count int) VectorPosition {
	// The count, and then the end of each item, which is written after the
	// item
	position, width := w.position, w.width
	w.putOffsetAndCount(w.bytes, index, position, width, count)
	w.position = position + (count+1)*width

	return VectorPosition{position: position}
}

// SetVectorAligned writes the offset and count of vector field index as
// [TableWriter.SetVector] does, for a vector whose items each start at a
// multiple of alignment from the table's start, so that the arrays in them
// are read in place wherever the table's are. It pads before the count, so
// that the first item, which follows the count and the ends, is aligned; a
// vector of no items isn't padded. Each item then follows as SetVector's do,
// with [TableWriter.SetItemEndAligned] in place of SetItemEnd.
//
// The sizer has no call of its own for it: the vector is added with
// [TableSizer.AddVector], and each item, the first too, with
// [TableSizer.AddTable] of alignment before its fields. The sizer then pads
// after the ends where the writer pads before the count, which are as many
// bytes, since the count and the ends between them are as long either way.
func (w *TableWriter) SetVectorAligned(index, count int, alignment Alignment) VectorPosition {
	if count > 0 && alignment != Align1 {
		first := w.position - w.table + (count+1)*w.width
		w.pad(int(alignment.padding(uint64(first))))
	}

	return w.SetVector(index, count)
}

// ReserveFixedVector writes the offset and count of vector field index and
// returns the bytes of its item ends and of its tables. The sizer added
// them with [TableSizer.AddVector] and [TableSizer.AddTableBytes], count
// tables of byteLength bytes each.
//
// The count and each end use the writer's offset size. The first table
// starts just after the ends, at byte (count+1)*layout.OffsetSize() from
// the start of the count. Write each end little-endian as the offset
// just past its table, measured from the same start.
//
// Write both slices in full. Storage that [TableSizer.AppendWriter]
// reuses isn't zeroed.
//
// It's for the code that tafla-gen generates, outside the compatibility
// promise of the rest of the API. It may change in any release, with the
// generator.
func (w *TableWriter) ReserveFixedVector(index, count, byteLength int) (ends, tables []byte) {
	vector := w.SetVector(index, count)
	ends = w.bytes[vector.position+w.width : w.position : w.position]
	// The sizer checked that the tables fit before the writer was made.
	tables = w.ReserveTableBytes(count * byteLength)

	return ends, tables
}

// SetItemEnd writes the end of item item of the vector, which was just
// written.
func (w *TableWriter) SetItemEnd(vector VectorPosition, item int) {
	// Each end counts from the vector's position, which is its count's
	slot := vector.position + (item+1)*w.width
	w.putSlot(slot, uint32(w.position-vector.position))
}

// SetItemEndAligned writes the end of item item of a vector of count items
// that [TableWriter.SetVectorAligned] started with alignment, after the
// padding that brings the next item to a multiple of alignment from the
// table's start, which the end includes. The last item isn't padded, so the
// vector ends where it does.
func (w *TableWriter) SetItemEndAligned(vector VectorPosition, item, count int, alignment Alignment) {
	if item+1 < count && alignment != Align1 {
		w.pad(int(alignment.padding(uint64(w.position - w.table))))
	}

	w.SetItemEnd(vector, item)
}

// copyTable writes a finished table's bytes as they are, in place of the
// fields that StartTable and EndTable would enclose: after its parent's
// SetTable, or as a vector item before its SetItemEnd. It's for the tables
// that TableBuilder can't write in place: tables nested as bytes, and
// builders with a header or another offset type.
func (w *TableWriter) copyTable(table []byte) {
	w.position += copy(w.bytes[w.position:w.position+len(table)], table)
}

// reserveArray writes the offset and count of an array of count elements,
// each as large as their alignment, and returns the bytes of its elements.
// Its setters write the elements with a generic function that the writer
// isn't passed to, since the compiler doesn't know whether a generic
// function's instantiation keeps its arguments, and would move a writer
// passed to one to the heap where a setter is inlined.
func (w *TableWriter) reserveArray(index, count int, alignment Alignment) []byte {
	w.startArray(index, count, alignment)

	end := w.position + count*int(alignment)
	elements := w.bytes[w.position:end]
	w.position = end

	return elements
}

// startArray pads an array so that its elements, after its count, are
// aligned, and writes its offset and count
func (w *TableWriter) startArray(index, count int, alignment Alignment) {
	w.pad(int(alignment.padding(uint64(w.position + w.width - w.table))))

	bytes, position, width := w.bytes, w.position, w.width
	w.putOffsetAndCount(bytes, index, position, width, count)
	w.position = position + width
}

// setOffset writes the offset of field index of the table being written,
// which is where the field starts
func (w *TableWriter) setOffset(index int) {
	w.putSlot(w.slots+index*w.width, uint32(w.position-w.table))
}

// putOffsetAndCount writes the offset of field index, which starts at
// position, the writer's position, with a count of width bytes, of a
// string's bytes, an array's elements or a vector's items, and that count.
// Its callers read the writer's bytes, position and width once, into
// registers, and write the field and the position after it from them: read
// again from the writer, as the setters of other fields read them, they're
// loaded after each store into the bytes, which the compiler can't tell from
// the writer's own fields.
func (w *TableWriter) putOffsetAndCount(bytes []byte, index, position, width, count int) {
	putSlot(bytes, w.slots+index*width, width, uint32(position-w.table))
	putSlot(bytes, position, width, uint32(count))
}

// setScalar writes scalar field index of size bytes, 1, 2, 4 or 8, from
// its bits, for TableBuilder, which records scalars of every size alike. It
// writes the bits whole, in one store of 8 bytes, wherever the table has 8
// bytes left from the field's start, rather than choosing a store by the
// size. The bytes past the size are zeros, since the setters record a
// scalar's bits zero-extended, and the fields after it overwrite them: the
// writer writes forward, so no byte after the field is written yet.
//
// It reads the writer's bytes and position once, into registers, as
// putOffsetAndCount's callers do.
func (w *TableWriter) setScalar(index int, bits uint64, size int) {
	bytes := w.bytes
	position := w.position
	putSlot(bytes, w.slots+index*w.width, w.width, uint32(position-w.table))

	if len(bytes)-position >= 8 {
		binary.LittleEndian.PutUint64(bytes[position:], bits)
	} else {
		putScalarTail(bytes[position:position+size], bits)
	}
	w.position = position + size
}

// putScalarTail writes a scalar's bytes, little-endian, at the end of a
// table, where fewer than 8 bytes are left
func putScalarTail(bytes []byte, bits uint64) {
	for index := range bytes {
		bytes[index] = byte(bits >> (8 * index))
	}
}

// pad writes count zeros of padding, at most 7
func (w *TableWriter) pad(count int) {
	padding := w.bytes[w.position : w.position+count]
	for index := range padding {
		padding[index] = 0
	}
	w.position += count
}

// putSlot writes an offset, count, length, item end or header slot at
// position. A value is at most the table's length, which fits in the
// offsets, unless the fields differ from those sized.
func (w *TableWriter) putSlot(position int, value uint32) {
	putSlot(w.bytes, position, w.width, value)
}

// putSlot writes value at position in bytes, in width bytes. It tests for
// uint32 offsets first, the default layout's, so the common case takes
// one comparison.
func putSlot(bytes []byte, position, width int, value uint32) {
	if width == 4 {
		binary.LittleEndian.PutUint32(bytes[position:], value)
	} else if width == 2 {
		binary.LittleEndian.PutUint16(bytes[position:], uint16(value))
	} else {
		bytes[position] = uint8(value)
	}
}
