package tafla_test

// Readers decode untrusted bytes: any bytes, and valid tables cut short or
// overwritten, read as values or fail with a DecodeError, and never panic.
// The examples document the errors.

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math"
	"math/bits"
	"reflect"
	"slices"
	"strconv"
	"testing"
	"unicode/utf8"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

// A field that lies before the cut reads the value that the table was built
// with, and any other fails with OutOfRange
func TestTruncatedTablesReadTheirValuesOrOutOfRange(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := tables.Tables().Draw(t, "table")
		built := must(table.Bytes())
		if len(built) == 0 {
			t.Skip("an empty table can't be cut")
		}

		cuts := rapid.SliceOfN(rapid.IntRange(0, len(built)-1), 1, 16).Draw(t, "cuts")
		for _, length := range cuts {
			// A copy, so that no read can reach the bytes after the cut
			truncated := slices.Clone(built[:length])

			for index, field := range table.Fields {
				read, err := tables.ReadRootField(truncated, table.Layout, index, field)
				var decodeError *tafla.DecodeError
				switch {
				case err == nil:
					if !tables.EqualFields(read, field) {
						t.Fatalf("field %d cut at %d read %+v rather than %+v", index, length, read, field)
					}
				case !errors.As(err, &decodeError) || decodeError.Kind != tafla.OutOfRange:
					t.Fatalf("field %d cut at %d: %v", index, length, err)
				}
			}
		}
	})
}

// Overwritten bytes can hold other values, offsets, counts and item ends,
// which read as other values, as vectors of another number of items or as a
// size other than the table's length, or fail with a DecodeError. Finding a
// vector item from its ends finds what iterating finds, whatever they hold.
func TestOverwrittenTablesReadValuesOrDecodeErrors(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		table := tables.Tables().Draw(t, "table")
		built := must(table.Bytes())
		if len(built) == 0 {
			t.Skip("an empty table has no bytes to overwrite")
		}

		overwrites := rapid.IntRange(1, 4).Draw(t, "overwrites")
		for range overwrites {
			built[rapid.IntRange(0, len(built)-1).Draw(t, "at")] = drawByte(t)
		}

		errs := []error{second(tables.ReadTable(built, table))}
		for index, field := range table.Fields {
			errs = append(errs, second(tables.ReadRootField(built, table.Layout, index, field)))
		}

		for _, err := range errs {
			checkReadError(t, err)
		}
	})
}

// Every getter, at the root offsets of a table of any layout, in the tables
// nested in it and in its vectors, and at any position and field offset, and
// structs of any size, returns a value or a DecodeError. Bytes read the same
// within larger bytes as on their own, at any address, and an OutOfRange
// error describes a read that would leave them. Finding a vector item from
// its ends finds what iterating finds.
func TestArbitraryBytesReadAsValuesOrDecodeErrors(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		drawn := drawBytes(t, 64, "bytes")
		before := drawBytes(t, 8, "before")
		after := drawBytes(t, 8, "after")
		byteOffset := rapid.IntRange(0, 7).Draw(t, "byteOffset")
		table := tables.Tables().Draw(t, "table")
		position := drawLarge(t, 80, "position")
		index := drawCount(t, 12, "index")
		size := drawCount(t, 16, "size")

		backing := slices.Concat(before, drawn, after)
		within := backing[len(before) : len(before)+len(drawn)]
		copied := tables.AtByteOffset(drawn, byteOffset)

		read := readsOf(copied, table, position, index, size)
		if readWithin := readsOf(within, table, position, index, size); !read.equal(readWithin) {
			t.Fatalf("the bytes read\n%+v\non their own and\n%+v\nwithin others", read, readWithin)
		}

		for _, err := range read.errors() {
			checkReadError(t, err)

			var decodeError *tafla.DecodeError
			if errors.As(err, &decodeError) && decodeError.Kind == tafla.OutOfRange {
				end := float64(decodeError.Position) + float64(decodeError.ByteLength)
				leaves := decodeError.Position < 0 || end > float64(decodeError.Available)
				if !leaves || decodeError.Available > len(drawn) {
					t.Fatalf("%+v doesn't leave the %d bytes", decodeError, len(drawn))
				}
			}
		}
	})
}

// Uint32FieldOffset, with which the generated code reads uint32 offsets,
// reads what FieldOffset reads of a nested table at any position, and the
// positions that RootOffset reads of a root of uint32 offsets after its
// header, from any bytes. A root's offset past the largest int, which only
// a 32-bit int can't hold, fails with OutOfRange from either, at the table's
// position or at the offset's.
func TestUint32FieldOffsetReadsTheOffsetsThatTheBufferReads(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		bytes := drawBytes(t, 64, "bytes")
		table := max(drawLarge(t, 80, "table"), 0)
		index := rapid.IntRange(0, 20).Draw(t, "index")

		nested := tafla.NewTableReader(bytes, tafla.TableLayout{})
		position, err := tafla.Uint32FieldOffset(bytes, table, table+4*index)
		expected, expectedErr := nested.FieldOffset(table, index)
		if position != expected || !reflect.DeepEqual(err, expectedErr) {
			t.Fatalf("read %d, %v rather than %d, %v", position, err, expected, expectedErr)
		}

		for _, layout := range []tafla.TableLayout{
			{}, tafla.TableLayout{}.Sized(), tafla.TableLayout{}.WithVersion(0), tafla.TableLayout{}.Sized().WithVersion(0),
		} {
			root := tafla.NewTableReader(bytes, layout)
			position, err := tafla.Uint32FieldOffset(bytes, 0, layout.HeaderSize()+4*index)
			expected, expectedErr := root.RootOffset(index)

			var decodeError, expectedDecodeError *tafla.DecodeError
			bothFail := errors.As(err, &decodeError) && errors.As(expectedErr, &expectedDecodeError) &&
				decodeError.Kind == tafla.OutOfRange && expectedDecodeError.Kind == tafla.OutOfRange
			if !bothFail && (position != expected || err != nil || expectedErr != nil) {
				t.Fatalf("%+v: read %d, %v rather than %d, %v", layout, position, err, expected, expectedErr)
			}
		}
	})
}

// Uint32Offsets reads what RootOffset and FieldOffset read, and fails as they
// do, from any bytes, in every layout of uint32 offsets: with the same error,
// and with OutOfRange at a negative table position, where they name the
// position and it names the slot
func TestUint32OffsetsReadWhatTheReaderReads(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		bytes := drawBytes(t, 64, "bytes")
		table := drawLarge(t, 80, "table")
		index := rapid.IntRange(0, 20).Draw(t, "index")

		for _, layout := range []tafla.TableLayout{
			{}, tafla.TableLayout{}.Sized(), tafla.TableLayout{}.WithVersion(0), tafla.TableLayout{}.Sized().WithVersion(0),
		} {
			reader := tafla.NewTableReader(bytes, layout)
			offsets := reader.Uint32Offsets()

			position, err := offsets.RootOffset(index)
			expected, expectedErr := reader.RootOffset(index)
			if position != expected || !reflect.DeepEqual(err, expectedErr) {
				t.Fatalf("%+v: read the root's %d, %v rather than %d, %v", layout, position, err, expected, expectedErr)
			}

			position, err = offsets.FieldOffset(table, index)
			expected, expectedErr = reader.FieldOffset(table, index)
			if table < 0 {
				var decodeError *tafla.DecodeError
				if !errors.As(err, &decodeError) || decodeError.Kind != tafla.OutOfRange || expectedErr == nil {
					t.Fatalf("%+v: read %d, %v at %d", layout, position, err, table)
				}
			} else if position != expected || !reflect.DeepEqual(err, expectedErr) {
				t.Fatalf("%+v: read %d, %v rather than %d, %v", layout, position, err, expected, expectedErr)
			}
		}
	})
}

// RootOffset and FieldOffset read the offset at a field's slot, as wide as
// the offset type, after the root's header or from the nested table's
// position, in every offset type, and fail where the general case fails:
// at a negative table's position, at a slot outside the bytes, and on a
// 32-bit host, at the slot of a root's offset past the largest int or at
// the position of a nested table that it would take past it.
func TestFieldOffsetsFailAtTheirSlotInEveryOffsetType(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		bytes := drawBytes(t, 64, "bytes")
		table := drawLarge(t, 80, "table")
		index := rapid.IntRange(0, 20).Draw(t, "index")
		failure := func(position int, byteLength uint64) error {
			return &tafla.DecodeError{Kind: tafla.OutOfRange, Position: position, ByteLength: byteLength, Available: len(bytes)}
		}

		for _, offsetType := range tables.OffsetTypes {
			size := offsetType.Size()
			nested := tafla.TableLayout{}.WithOffsetType(offsetType)

			for _, layout := range []tafla.TableLayout{nested, nested.Sized(), nested.WithVersion(0), nested.Sized().WithVersion(0)} {
				slot := layout.HeaderSize() + index*size
				offset, ok := slotAt(bytes, slot, offsetType)

				var expected error
				if !ok {
					expected = failure(slot, uint64(size))
				} else if !fitsInt(uint64(offset)) {
					expected = failure(slot, uint64(offset))
				}

				position, err := tafla.NewTableReader(bytes, layout).RootOffset(index)
				if expected != nil && !reflect.DeepEqual(err, expected) {
					t.Fatalf("%+v: %#v rather than %#v", layout, err, expected)
				} else if expected == nil && (position != int(offset) || err != nil) {
					t.Fatalf("%+v: read %d, %v rather than %d", layout, position, err, offset)
				}
			}

			// A slot past the largest int wraps to a negative position, as
			// the reader computes it
			slot := table + index*size
			offset, ok := slotAt(bytes, slot, offsetType)

			var expected error
			if table < 0 {
				expected = failure(table, uint64(size))
			} else if !ok {
				expected = failure(slot, uint64(size))
			} else if !fitsInt(uint64(table) + uint64(offset)) {
				expected = failure(table, uint64(offset))
			}

			position, err := tafla.NewTableReader(bytes, nested).FieldOffset(table, index)
			if expected != nil && !reflect.DeepEqual(err, expected) {
				t.Fatalf("%v: %#v rather than %#v", offsetType, err, expected)
			} else if expected == nil && (position != table+int(offset) || err != nil) {
				t.Fatalf("%v: read %d, %v rather than %d", offsetType, position, err, table+int(offset))
			}
		}
	})
}

// checkReadError fails unless err is nil, a decode error or a mismatch of
// the values read, which the description of other bytes reads
func checkReadError(t *rapid.T, err error) {
	var decodeError *tafla.DecodeError
	if err != nil && !errors.As(err, &decodeError) && !errors.Is(err, tables.ErrMismatch) {
		t.Fatalf("%v", err)
	}

	if errors.Is(err, tables.ErrMismatch) && bytes.Contains([]byte(err.Error()), []byte("Get finds")) {
		t.Fatalf("%v", err)
	}
}

// drawByte draws bytes, mostly small, so that offsets, counts and lengths
// often lie within them, and some 0xff
func drawByte(t *rapid.T) byte {
	switch choice := rapid.IntRange(0, 9).Draw(t, "kind"); {
	case choice < 4:
		return 0
	case choice < 8:
		return rapid.ByteRange(1, 15).Draw(t, "small")
	case choice < 9:
		return 0xff
	default:
		return rapid.Byte().Draw(t, "byte")
	}
}

func drawBytes(t *rapid.T, most int, label string) []byte {
	drawn := make([]byte, rapid.IntRange(0, most).Draw(t, label))
	for index := range drawn {
		drawn[index] = drawByte(t)
	}

	return drawn
}

// drawLarge draws positions, indexes and sizes, mostly below small, so that
// they lie within small bytes or tables, and up to the largest int, either
// sign
func drawLarge(t *rapid.T, small int, label string) int {
	switch choice := rapid.IntRange(0, 9).Draw(t, label+"Kind"); {
	case choice < 8:
		return rapid.IntRange(0, small-1).Draw(t, label)
	case choice < 9:
		return rapid.SampledFrom([]int{math.MaxInt, math.MinInt, -1}).Draw(t, label)
	default:
		return rapid.Int().Draw(t, label)
	}
}

// drawCount draws indexes and sizes, which callers never make negative,
// mostly below small, and up to the largest int
func drawCount(t *rapid.T, small int, label string) int {
	switch choice := rapid.IntRange(0, 9).Draw(t, label+"Kind"); {
	case choice < 8:
		return rapid.IntRange(0, small-1).Draw(t, label)
	case choice < 9:
		return math.MaxInt
	default:
		return rapid.IntRange(0, math.MaxInt).Draw(t, label)
	}
}

// reads is everything that a test reads from arbitrary bytes, to compare
// between copies of them
type reads struct {
	table       tables.Table
	tableErr    error
	fields      []tables.Field
	fieldErrs   []error
	size        int
	sizeErr     error
	version     uint32
	versionErr  error
	fieldOffset int
	offsetErr   error
	structBytes []byte
	structErr   error
	structArray []byte
	arrayErr    error
}

// readsOf reads bytes as table, and reads each of its root fields at its own
// root offset, at root offset index and at position, and a struct and an
// array of structs of size bytes at position
func readsOf(bytes []byte, table tables.Table, position, index, size int) reads {
	layout := table.Layout
	var read reads
	for rootIndex, field := range table.Fields {
		for _, read2 := range []func() (tables.Field, error){
			func() (tables.Field, error) { return tables.ReadRootField(bytes, layout, rootIndex, field) },
			func() (tables.Field, error) { return tables.ReadRootField(bytes, layout, index, field) },
			func() (tables.Field, error) { return tables.ReadField(bytes, layout, position, field) },
		} {
			value, err := read2()
			read.fields = append(read.fields, value)
			read.fieldErrs = append(read.fieldErrs, err)
		}
	}

	unversioned := layout
	unversioned.Versioned = false
	reader := tafla.NewTableReader(bytes, unversioned.TableLayout())
	versioned := tafla.NewTableReader(bytes, unversioned.TableLayout().WithVersion(0))

	read.table, read.tableErr = tables.ReadTable(bytes, table)
	read.size, read.sizeErr = reader.Size()
	read.version, read.versionErr = versioned.Version()
	read.fieldOffset, read.offsetErr = reader.FieldOffset(position, index)
	read.structBytes, read.structErr = reader.GetStruct(position, size)
	read.structArray, read.arrayErr = reader.GetStructArray(position, size)

	return read
}

func (r reads) errors() []error {
	errs := append([]error{r.tableErr, r.sizeErr, r.versionErr, r.offsetErr, r.structErr, r.arrayErr}, r.fieldErrs...)
	return slices.DeleteFunc(errs, func(err error) bool { return err == nil })
}

func (r reads) equal(other reads) bool {
	return tables.Equal(r.table, other.table) && sameError(r.tableErr, other.tableErr) &&
		slices.EqualFunc(r.fields, other.fields, equalField) &&
		slices.EqualFunc(r.fieldErrs, other.fieldErrs, sameError) &&
		r.size == other.size && sameError(r.sizeErr, other.sizeErr) &&
		r.version == other.version && sameError(r.versionErr, other.versionErr) &&
		r.fieldOffset == other.fieldOffset && sameError(r.offsetErr, other.offsetErr) &&
		bytes.Equal(r.structBytes, other.structBytes) && sameError(r.structErr, other.structErr) &&
		bytes.Equal(r.structArray, other.structArray) && sameError(r.arrayErr, other.arrayErr)
}

func equalField(a, b tables.Field) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && tables.EqualFields(a, b))
}

// sameError reports whether two errors are both nil, or the same
func sameError(a, b error) bool {
	if a == nil || b == nil {
		return a == b
	}

	return reflect.DeepEqual(a, b) || a.Error() == b.Error()
}

func second[T any](_ T, err error) error {
	return err
}

func TestReturnsAnErrorOutsideTheBytes(t *testing.T) {
	backing := make([]byte, 32)
	reader := tafla.NewTableReader(backing[:8], tafla.TableLayout{})

	_, err := reader.GetFloat64(4)
	expectError(t, err, &tafla.DecodeError{Kind: tafla.OutOfRange, Position: 4, ByteLength: 8, Available: 8})

	_, err = reader.GetInt64(math.MaxInt)
	expectMessage(t, err, "tafla: read exceeds the supplied bytes: 8 bytes at "+strconv.Itoa(math.MaxInt)+" of 8")
	_, err = reader.GetInt64(-1)
	expectError(t, err, &tafla.DecodeError{Kind: tafla.OutOfRange, Position: -1, ByteLength: 8, Available: 8})

	for _, read := range []func() error{
		func() error { return second(reader.GetUint32(5)) },
		func() error { return second(reader.GetInt8(8)) },
		func() error { return second(reader.RootOffset(math.MaxInt)) },
		func() error { return second(reader.FieldOffset(math.MaxInt, math.MaxInt)) },
		func() error { return second(reader.FieldOffset(-4, 1)) },
		func() error { return second(reader.FieldOffset(4, 1)) },
	} {
		var decodeError *tafla.DecodeError
		if err := read(); !errors.As(err, &decodeError) {
			t.Errorf("%v rather than a decode error", err)
		}
	}

	if value, err := reader.GetUint32(4); value != 0 || err != nil {
		t.Errorf("read %d, %v", value, err)
	}

	_, err = reader.GetStruct(4, 5)
	expectError(t, err, outside(4, 5))
	if read := must(reader.GetStruct(4, 4)); !bytes.Equal(read, []byte{0, 0, 0, 0}) {
		t.Errorf("read % x", read)
	}
}

// sliceOf returns a backing array whose 8 bytes from 4 hold uint32s,
// followed by bytes that a read past their end would return
func sliceOf(uint32s ...uint32) []byte {
	backing := bytes.Repeat([]byte{65}, 32)
	for index, value := range uint32s {
		binary.LittleEndian.PutUint32(backing[4+index*4:], value)
	}

	return backing
}

// outside returns the error of a read of byteLength bytes at position of the
// 8 bytes of sliceOf
func outside(position int, byteLength uint64) error {
	return &tafla.DecodeError{Kind: tafla.OutOfRange, Position: position, ByteLength: byteLength, Available: 8}
}

// The bytes hold a vector's count of 1 and its item's end at 13, which is
// also read as the count of an array, string or array of structs
func TestPanicsForANegativeFieldIndexOrStructSize(t *testing.T) {
	reader := tafla.NewTableReader(sliceOf(8, 0), tafla.TableLayout{})

	expectPanic(t, "a negative root index", func() { _, _ = reader.RootOffset(-1) })
	expectPanic(t, "a negative nested index", func() { _, _ = reader.FieldOffset(0, -1) })

	offsets := reader.Uint32Offsets()
	expectPanic(t, "a negative root index of Uint32Offsets", func() { _, _ = offsets.RootOffset(-1) })
	expectPanic(t, "a negative nested index of Uint32Offsets", func() { _, _ = offsets.FieldOffset(0, -1) })
	expectPanic(t, "the largest root index of Uint32Offsets", func() { _, _ = offsets.RootOffset(math.MaxInt) })
	expectPanic(t, "the largest nested index of Uint32Offsets", func() { _, _ = offsets.FieldOffset(0, math.MaxInt) })
	for _, offsetType := range []tafla.OffsetType{tafla.Uint16, tafla.Uint8} {
		layout := tafla.TableLayout{}.WithOffsetType(offsetType)
		expectPanic(t, "Uint32Offsets of "+offsetType.String()+" offsets", func() {
			_ = tafla.NewTableReader(sliceOf(8, 0), layout).Uint32Offsets()
		})
	}
	expectPanic(t, "a negative struct size", func() { _, _ = reader.GetStruct(0, -1) })
	expectPanic(t, "a negative struct array size", func() { _, _ = reader.GetStructArray(4, -1) })
	expectPanic(t, "the smallest struct size", func() { _, _ = reader.GetStructArray(4, math.MinInt) })
}

func TestRejectsAnArrayStringStructAndVectorItemOutsideTheBytes(t *testing.T) {
	backing := sliceOf(1, 13)
	reader := tafla.NewTableReader(backing[4:12], tafla.TableLayout{})

	expectError(t, second(reader.GetUint8Array(4)), outside(8, 13))
	expectError(t, second(reader.GetBoolArray(4)), outside(8, 13))
	expectError(t, second(reader.GetString(4)), outside(8, 13))
	expectError(t, second(reader.GetFloat16Array(4)), outside(8, 26))
	expectError(t, second(reader.GetFloat32Array(4)), outside(8, 52))
	expectError(t, second(reader.GetStructArray(4, 2)), outside(8, 26))

	// The vector's end lies within the bytes, and its item doesn't
	vector := must(reader.GetVector(0))
	expectError(t, second(vector.GetInPlace(0)), outside(8, 5))
	expectError(t, second(vector.Get(0)), outside(8, 5))
	for _, err := range vector.ItemsInPlace() {
		expectError(t, err, outside(8, 5))
	}
	for _, err := range vector.Items() {
		expectError(t, err, outside(8, 5))
	}
}

func TestRejectsAVectorWhoseEndsLieOutsideTheBytes(t *testing.T) {
	backing := sliceOf(3)
	reader := tafla.NewTableReader(backing[4:12], tafla.TableLayout{})

	// The count of 3, at 0, has three ends, of 12 bytes from 4, which is
	// checked before any item is found
	expectError(t, second(reader.GetVector(0)), outside(4, 12))
}

func TestRejectsAVectorItemThatEndsBeforeItStarts(t *testing.T) {
	// A count of 2 puts the first item after the ends, at 12, but it ends at
	// 11
	table := []byte{2, 0, 0, 0, 11, 0, 0, 0, 12, 0, 0, 0}
	vector := must(tafla.NewTableReader(table, tafla.TableLayout{}).GetVector(0))

	expected := &tafla.DecodeError{Kind: tafla.ItemEndsBeforeStart, Position: 12, End: 11}
	expectError(t, second(vector.GetInPlace(0)), expected)
	expectError(t, second(vector.Get(0)), expected)
	for _, err := range vector.ItemsInPlace() {
		expectError(t, err, expected)
		break
	}
	for _, err := range vector.Items() {
		expectError(t, err, expected)
		break
	}
	expectMessage(t, expected, "tafla: the vector item at 12 ends before it starts, at 11")
	expectPanic(t, "an index past the items", func() { _, _ = vector.Get(2) })
}

func TestRejectsAnArrayWhoseByteLengthOverflows(t *testing.T) {
	table := []byte{255, 255, 255, 255, 0, 0, 0, 0}
	reader := tafla.NewTableReader(table, tafla.TableLayout{})

	expected := &tafla.DecodeError{Kind: tafla.OutOfRange, Position: 4, ByteLength: 8 * 0xffff_ffff, Available: 8}
	expectError(t, second(reader.GetFloat64Array(0)), expected)

	// Structs as large as an int make byte lengths past a uint64 on 64-bit
	// hosts, which saturate
	byteLength := uint64(math.MaxUint64)
	if high, low := bits.Mul64(0xffff_ffff, math.MaxInt); high == 0 {
		byteLength = low
	}
	expected = &tafla.DecodeError{Kind: tafla.OutOfRange, Position: 4, ByteLength: byteLength, Available: 8}
	expectError(t, second(reader.GetStructArray(0, math.MaxInt)), expected)
}

func TestRejectsInvalidUTF8(t *testing.T) {
	cases := []struct {
		name string
		utf8 []byte
	}{
		{"a lone continuation byte", []byte{0x80}},
		{"a truncated sequence", []byte{0xe2, 0x82}},
		{"an overlong encoding", []byte{0xc0, 0xaf}},
		{"an encoded surrogate", []byte{0xed, 0xa0, 0x80}},
	}

	for _, c := range cases {
		table := binary.LittleEndian.AppendUint32(nil, uint32(len(c.utf8)))
		table = append(table, c.utf8...)

		_, err := tafla.NewTableReader(table, tafla.TableLayout{}).GetString(0)
		expectError(t, err, &tafla.DecodeError{Kind: tafla.InvalidUTF8, Position: 0})
		expectMessage(t, err, "tafla: the string at 0 isn't valid UTF-8")
	}
}

// Strings of up to 256 bytes are checked for ASCII 16 bytes at a time, the
// last 16 overlapping the 16 before them, and shorter strings as their first
// and last 8 or 4 bytes, or their first, middle and last byte, before the
// rest is checked. Every length on either side of those parts and of 256
// reads an ASCII string and its characters of 2, 3 and 4 bytes at every
// position, in the last part too, and fails at a continuation or a leading
// byte alone at every position, and at a character cut short at its end, at
// every alignment in memory, through GetString and a vector of strings.
func TestChecksEveryByteOfAStringOfAnyLength(t *testing.T) {
	lengths := slices.Concat(intRange(0, 41), intRange(56, 73), intRange(248, 265))
	for _, length := range lengths {
		ascii := bytes.Repeat([]byte("abcdefgh"), 34)[:length]
		expectString(t, ascii, true)

		for _, cut := range [][]byte{{0xc2}, {0xe2, 0x82}, {0xf0, 0x9f, 0x8c}} {
			if len(cut) <= length {
				expectString(t, slices.Concat(ascii[:length-len(cut)], cut), false)
			}
		}

		for at := range length {
			for _, character := range []string{"é", "€", "🌍"} {
				if at+len(character) <= length {
					expectString(t, slices.Concat(ascii[:at], []byte(character), ascii[at+len(character):]), true)
				}
			}
			for _, alone := range []byte{0x80, 0xe2} {
				invalid := slices.Clone(ascii)
				invalid[at] = alone
				expectString(t, invalid, false)
			}
		}
	}
}

// intRange returns the ints from start up to end
func intRange(start, end int) []int {
	ints := make([]int, 0, end-start)
	for value := start; value < end; value++ {
		ints = append(ints, value)
	}

	return ints
}

// expectString reads value as a string, from the start of bytes shifted by
// 0 to 7 bytes, and as the only string of a vector, and expects it back if
// valid, or InvalidUTF8
func expectString(t *testing.T, value []byte, valid bool) {
	t.Helper()

	for shift := range 8 {
		table := make([]byte, shift, shift+4+len(value))
		table = binary.LittleEndian.AppendUint32(table, uint32(len(value)))
		table = append(table, value...)

		read, err := tafla.NewTableReader(table[shift:], tafla.TableLayout{}).GetString(0)
		if valid && (err != nil || read != string(value)) {
			t.Fatalf("read % x, %v, shifted by %d, rather than % x", read, err, shift, value)
		}
		if !valid && !sameError(err, &tafla.DecodeError{Kind: tafla.InvalidUTF8, Position: 0}) {
			t.Fatalf("read % x, %v, shifted by %d, rather than InvalidUTF8", read, err, shift)
		}
	}

	// After the offset, the count and the one end
	view := must(viewOf(must(tableOf([]string{string(value)}, tafla.TableLayout{})), tafla.TableLayout{}))
	read, err := view.Get(0)
	strings, stringsErr := view.Strings()
	if valid && (err != nil || read != string(value) || stringsErr != nil || strings[0] != string(value)) {
		t.Fatalf("read % x, %v and %q, %v from a vector rather than % x", read, err, strings, stringsErr, value)
	}
	expected := &tafla.DecodeError{Kind: tafla.InvalidUTF8, Position: 12}
	if !valid && (!sameError(err, expected) || !sameError(stringsErr, expected)) {
		t.Fatalf("read % x, %v and %q, %v from a vector rather than InvalidUTF8", read, err, strings, stringsErr)
	}
}

// A string reads exactly when utf8.Valid accepts its bytes, through GetString
// and a vector of strings: strings of runs of ASCII, characters of each
// length and the sequences that aren't UTF-8, and then those with a byte
// changed, removed or inserted, and arbitrary bytes. On amd64 and arm64 a
// string's bytes after its ASCII are checked 16 at a time, and the runs of
// ASCII are long enough to fill whole blocks of 64.
func TestReadsAStringExactlyWhenItIsValidUTF8(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		var value []byte
		if rapid.IntRange(0, 9).Draw(t, "arbitrary") == 0 {
			value = rapid.SliceOfN(rapid.Byte(), 0, 300).Draw(t, "bytes")
		} else {
			value = drawText(t)
		}

		valid := utf8.Valid(value)
		shift := rapid.IntRange(0, 7).Draw(t, "shift")
		table := make([]byte, shift, shift+4+len(value))
		table = binary.LittleEndian.AppendUint32(table, uint32(len(value)))
		table = append(table, value...)

		read, err := tafla.NewTableReader(table[shift:], tafla.TableLayout{}).GetString(0)
		if valid && (err != nil || read != string(value)) {
			t.Fatalf("read % x, %v rather than % x", read, err, value)
		}
		if !valid && !sameError(err, &tafla.DecodeError{Kind: tafla.InvalidUTF8, Position: 0}) {
			t.Fatalf("read % x, %v rather than InvalidUTF8", read, err)
		}

		// The string between two of ASCII, which Strings checks as one run
		values := []string{"abc", string(value), "def"}
		view := must(viewOf(must(tableOf(values, tafla.TableLayout{})), tafla.TableLayout{}))
		read, err = view.Get(1)
		strings, stringsErr := view.Strings()
		if valid && (err != nil || read != string(value) || stringsErr != nil || !slices.Equal(strings, values)) {
			t.Fatalf("read % x, %v and %q, %v from a vector rather than % x", read, err, strings, stringsErr, value)
		}
		expected := &tafla.DecodeError{Kind: tafla.InvalidUTF8, Position: 23}
		if !valid && (!sameError(err, expected) || !sameError(stringsErr, expected)) {
			t.Fatalf("read % x, %v and %q, %v from a vector rather than InvalidUTF8", read, err, strings, stringsErr)
		}
	})
}

// textPieces are the sequences that drawText strings together: characters of
// 2, 3 and 4 bytes at the ends of their ranges and of the surrogates', and
// sequences that aren't UTF-8 for each of the ways that bytes fail to be
var textPieces = [][]byte{
	[]byte("é"), {0xc2, 0x80}, {0xdf, 0xbf},
	[]byte("€"), {0xe0, 0xa0, 0x80}, {0xed, 0x9f, 0xbf}, {0xee, 0x80, 0x80}, {0xef, 0xbf, 0xbf},
	[]byte("🌍"), {0xf0, 0x90, 0x80, 0x80}, {0xf4, 0x8f, 0xbf, 0xbf},
	// A continuation alone, and a leading byte without its continuations
	{0x80}, {0xbf}, {0xc2}, {0xe2, 0x82}, {0xf0, 0x9f, 0x8c},
	// Overlong encodings, surrogates, and characters past U+10FFFF
	{0xc0, 0xaf}, {0xc1, 0xbf}, {0xe0, 0x9f, 0xbf}, {0xf0, 0x8f, 0xbf, 0xbf},
	{0xed, 0xa0, 0x80}, {0xed, 0xbf, 0xbf},
	{0xf4, 0x90, 0x80, 0x80}, {0xf5, 0x80, 0x80, 0x80}, {0xff},
}

// drawText draws up to 8 runs of ASCII and pieces of textPieces, and then
// may change, remove or insert a byte
func drawText(t *rapid.T) []byte {
	var text []byte
	for range rapid.IntRange(1, 8).Draw(t, "parts") {
		if rapid.Bool().Draw(t, "ascii") {
			length := rapid.IntRange(0, 80).Draw(t, "ascii length")
			text = append(text, bytes.Repeat([]byte("abcdefgh"), 10)[:length]...)
		} else {
			text = append(text, rapid.SampledFrom(textPieces).Draw(t, "piece")...)
		}
	}

	if len(text) == 0 {
		return text
	}
	at := rapid.IntRange(0, len(text)-1).Draw(t, "at")
	switch rapid.IntRange(0, 3).Draw(t, "change") {
	case 1:
		text[at] = rapid.Byte().Draw(t, "changed byte")
	case 2:
		text = slices.Delete(text, at, at+1)
	case 3:
		text = slices.Insert(text, at, rapid.Byte().Draw(t, "inserted byte"))
	}

	return text
}

// Every pair of bytes, at each position about the ends of the blocks of 16
// and 64 bytes that amd64 and arm64 check at a time, and in the last block,
// which overlaps the one before, of strings otherwise of ASCII that are
// checked from their first byte and from a run of ASCII, reads exactly when
// it's valid UTF-8
func TestChecksEveryPairOfBytesAtTheEndsOfEachBlock(t *testing.T) {
	positions := map[int][]int{
		20:  {0, 3, 4, 14, 15, 16, 18},
		81:  {0, 14, 15, 16, 31, 47, 62, 63, 64, 78, 79},
		300: {0, 15, 63, 64, 127, 255, 256, 270, 283, 287, 298},
	}

	for length, ats := range positions {
		table := binary.LittleEndian.AppendUint32(nil, uint32(length))
		table = append(table, bytes.Repeat([]byte("abcdefgh"), 38)[:length]...)
		value := table[4:]
		reader := tafla.NewTableReader(table, tafla.TableLayout{})

		for _, at := range ats {
			first, second := value[at], value[at+1]
			for pair := range 1 << 16 {
				value[at], value[at+1] = byte(pair>>8), byte(pair)
				_, err := reader.GetString(0)
				if valid := utf8.Valid(value); (err == nil) != valid {
					t.Fatalf("read %v from % x, which utf8.Valid finds valid: %t", err, value, valid)
				}
			}
			value[at], value[at+1] = first, second
		}
	}
}

func TestDescribesAnUnsupportedVersion(t *testing.T) {
	layout := tafla.TableLayout{}.Sized().WithVersion(2)
	builder := must(tafla.NewTableBuilder(1, layout))
	check(t, builder.SetUint8(42))
	table := must(builder.Bytes())

	version := must(tafla.NewTableReader(table, layout).Version())
	err := tafla.NewUnsupportedVersionError(version, 1)
	expectError(t, err, &tafla.DecodeError{Kind: tafla.UnsupportedVersion, Version: 2, Supported: 1})
	expectMessage(t, err, "tafla: unsupported format version 2; the reader reads version 1")
}

func TestPanicsForTheVersionOfALayoutWithoutOne(t *testing.T) {
	reader := tafla.NewTableReader([]byte{1, 0, 0, 0}, tafla.TableLayout{}.Sized())
	expectPanic(t, "Version", func() { _, _ = reader.Version() })
}

func expectError(t *testing.T, err, expected error) {
	t.Helper()

	if !reflect.DeepEqual(err, expected) {
		t.Errorf("%#v rather than %#v", err, expected)
	}
}

func expectMessage(t *testing.T, err error, expected string) {
	t.Helper()

	if err == nil || err.Error() != expected {
		t.Errorf("%v rather than %q", err, expected)
	}
}
