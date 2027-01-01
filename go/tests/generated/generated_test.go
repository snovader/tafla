package generated_test

// The code that tafla-gen generates from the example schemas in schemas/,
// whose golden files lie in the directories beside this one, reads back
// what it writes wherever its bytes lie, writes the tables that TableBuilder
// writes by hand, or fails as it fails, rejects other versions, and reads
// corrupted and arbitrary bytes as values or decode errors, through its
// getters and the views that they return, without panicking.

import (
	"bytes"
	"encoding"
	"encoding/binary"
	"errors"
	"flag"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"testing"
	"unsafe"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/arraytails"
	alltypes "github.com/snovader/tafla/go/tests/generated/all_types"
	"github.com/snovader/tafla/go/tests/generated/fixed_fields"
	"github.com/snovader/tafla/go/tests/generated/layouts"
	"github.com/snovader/tafla/go/tests/generated/presence"
	"github.com/snovader/tafla/go/tests/generated/shapes"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"github.com/snovader/tafla/go/tests/narrowtails"
	"github.com/snovader/tafla/go/tests/stringfields"
	"pgregory.net/rapid"
)

// TestMain runs 256 cases of each property, as proptest does in the Rust
// tests, unless -rapid.checks asks for another number.
func TestMain(m *testing.M) {
	flag.Parse()

	checks := flag.Lookup("rapid.checks")
	set := false
	flag.Visit(func(f *flag.Flag) { set = set || f == checks })
	if checks != nil && !set {
		_ = checks.Value.Set("256")
	}

	os.Exit(m.Run())
}

// message is a message of an example schema, with how to read and write it
type message struct {
	name    string
	layout  tables.Layout
	version uint32
	// The struct of its fields, which writes it
	fields reflect.Type
	// Reads bytes with New<Message>, which checks a versioned message's
	// version
	read func([]byte) (reflect.Value, error)
	// <Message>VersionOf, of a versioned message
	versionOf func([]byte) (uint32, error)
}

// writer is the struct of a message's fields
type writer interface {
	encoding.BinaryMarshaler
	AppendBinary(bytes []byte) ([]byte, error)
}

func unversioned[R any, F writer](name string, offsetType tafla.OffsetType, sized bool, read func([]byte) R) message {
	return message{
		name:   name,
		layout: tables.Layout{Sized: sized, OffsetType: offsetType},
		fields: reflect.TypeFor[F](),
		read: func(bytes []byte) (reflect.Value, error) {
			return reflect.ValueOf(read(bytes)), nil
		},
	}
}

func versioned[R any, F writer](
	name string,
	offsetType tafla.OffsetType,
	sized bool,
	version uint32,
	read func([]byte) (R, error),
	versionOf func([]byte) (uint32, error),
) message {
	return message{
		name:    name,
		layout:  tables.Layout{Sized: sized, Versioned: true, OffsetType: offsetType},
		version: version,
		fields:  reflect.TypeFor[F](),
		read: func(bytes []byte) (reflect.Value, error) {
			reader, err := read(bytes)
			return reflect.ValueOf(reader), err
		},
		versionOf: versionOf,
	}
}

// messages are the messages of the example schemas and of the Go tests' own
var messages = []message{
	unversioned[shapes.Point, shapes.PointFields]("shapes.Point", tafla.Uint32, false, shapes.NewPoint),
	versioned[shapes.Document, shapes.DocumentFields](
		"shapes.Document", tafla.Uint32, true, 1, shapes.NewDocument, shapes.DocumentVersionOf),
	unversioned[shapes.ItemList, shapes.ItemListFields]("shapes.ItemList", tafla.Uint32, false, shapes.NewItemList),
	unversioned[shapes.Task, shapes.TaskFields]("shapes.Task", tafla.Uint32, false, shapes.NewTask),

	versioned[layouts.Uint8OffsetsVersioned, layouts.Uint8OffsetsVersionedFields](
		"layouts.Uint8OffsetsVersioned", tafla.Uint8, false, 255,
		layouts.NewUint8OffsetsVersioned, layouts.Uint8OffsetsVersionedVersionOf),
	unversioned[layouts.Uint16OffsetsSized, layouts.Uint16OffsetsSizedFields](
		"layouts.Uint16OffsetsSized", tafla.Uint16, true, layouts.NewUint16OffsetsSized),
	versioned[layouts.Uint16OffsetsVersioned, layouts.Uint16OffsetsVersionedFields](
		"layouts.Uint16OffsetsVersioned", tafla.Uint16, false, 65535,
		layouts.NewUint16OffsetsVersioned, layouts.Uint16OffsetsVersionedVersionOf),
	unversioned[layouts.Uint32OffsetsSized, layouts.Uint32OffsetsSizedFields](
		"layouts.Uint32OffsetsSized", tafla.Uint32, true, layouts.NewUint32OffsetsSized),

	unversioned[alltypes.Scalars, alltypes.ScalarsFields]("all_types.Scalars", tafla.Uint32, false, alltypes.NewScalars),
	unversioned[alltypes.Arrays, alltypes.ArraysFields]("all_types.Arrays", tafla.Uint32, false, alltypes.NewArrays),
	unversioned[alltypes.Nested, alltypes.NestedFields]("all_types.Nested", tafla.Uint32, false, alltypes.NewNested),
	unversioned[alltypes.Reserved, alltypes.ReservedFields]("all_types.Reserved", tafla.Uint32, false, alltypes.NewReserved),
	unversioned[alltypes.Structs, alltypes.StructsFields]("all_types.Structs", tafla.Uint32, false, alltypes.NewStructs),
	unversioned[alltypes.Enums, alltypes.EnumsFields]("all_types.Enums", tafla.Uint32, false, alltypes.NewEnums),
	unversioned[alltypes.StringVectors, alltypes.StringVectorsFields](
		"all_types.StringVectors", tafla.Uint32, false, alltypes.NewStringVectors),
	unversioned[alltypes.NarrowStringVectors, alltypes.NarrowStringVectorsFields](
		"all_types.NarrowStringVectors", tafla.Uint16, false, alltypes.NewNarrowStringVectors),

	// Fixed fields, which the generated code lays out itself. Overflow, which
	// is always too long, has a test of its own.
	unversioned[fixedfields.Tiny, fixedfields.TinyFields]("fixed_fields.Tiny", tafla.Uint8, true, fixedfields.NewTiny),
	versioned[fixedfields.Tagged, fixedfields.TaggedFields](
		"fixed_fields.Tagged", tafla.Uint8, true, 3, fixedfields.NewTagged, fixedfields.TaggedVersionOf),
	unversioned[fixedfields.Header, fixedfields.HeaderFields]("fixed_fields.Header", tafla.Uint8, false, fixedfields.NewHeader),
	versioned[fixedfields.Pixel, fixedfields.PixelFields](
		"fixed_fields.Pixel", tafla.Uint16, true, 2, fixedfields.NewPixel, fixedfields.PixelVersionOf),
	unversioned[fixedfields.Strip, fixedfields.StripFields]("fixed_fields.Strip", tafla.Uint16, false, fixedfields.NewStrip),
	versioned[fixedfields.Box, fixedfields.BoxFields](
		"fixed_fields.Box", tafla.Uint32, false, 1, fixedfields.NewBox, fixedfields.BoxVersionOf),
	unversioned[fixedfields.Track, fixedfields.TrackFields]("fixed_fields.Track", tafla.Uint32, false, fixedfields.NewTrack),
	unversioned[fixedfields.Label, fixedfields.LabelFields]("fixed_fields.Label", tafla.Uint32, false, fixedfields.NewLabel),
	unversioned[fixedfields.Span, fixedfields.SpanFields]("fixed_fields.Span", tafla.Uint32, false, fixedfields.NewSpan),
	unversioned[fixedfields.Series, fixedfields.SeriesFields]("fixed_fields.Series", tafla.Uint16, false, fixedfields.NewSeries),

	// Two required strings after a fixed prefix, from tests/string_fields.tafla
	unversioned[stringfields.Label, stringfields.LabelFields]("string_fields.Label", tafla.Uint32, false, stringfields.NewLabel),
	// The same after offsets and counts of a byte, and of two
	unversioned[stringfields.ShortLabel, stringfields.ShortLabelFields](
		"string_fields.ShortLabel", tafla.Uint8, false, stringfields.NewShortLabel),
	unversioned[stringfields.Caption, stringfields.CaptionFields](
		"string_fields.Caption", tafla.Uint16, false, stringfields.NewCaption),

	// Nested tables that end in arrays of numbers, from tests/array_tails.tafla
	unversioned[arraytails.Trace, arraytails.TraceFields]("array_tails.Trace", tafla.Uint32, false, arraytails.NewTrace),

	// Tables of narrow offsets that end in arrays, and a wider one nested in
	// them, from tests/narrow_tails.tafla
	unversioned[narrowtails.Ledger, narrowtails.LedgerFields]("narrow_tails.Ledger", tafla.Uint16, false, narrowtails.NewLedger),
	unversioned[narrowtails.Archive, narrowtails.ArchiveFields]("narrow_tails.Archive", tafla.Uint32, false, narrowtails.NewArchive),
	unversioned[narrowtails.Shelf, narrowtails.ShelfFields]("narrow_tails.Shelf", tafla.Uint8, false, narrowtails.NewShelf),
	unversioned[narrowtails.Roll, narrowtails.RollFields]("narrow_tails.Roll", tafla.Uint16, false, narrowtails.NewRoll),
}

// structs are every struct of the example schemas and of the Go tests' own,
// with their sizes and their Read<Struct> functions
var structs = []struct {
	name string
	t    reflect.Type
	size int
	read reflect.Value
}{
	{"shapes.Sample", reflect.TypeFor[shapes.Sample](), 12, reflect.ValueOf(shapes.ReadSample)},
	{"shapes.Step", reflect.TypeFor[shapes.Step](), 7, reflect.ValueOf(shapes.ReadStep)},
	{"all_types.Segment", reflect.TypeFor[alltypes.Segment](), 16, reflect.ValueOf(alltypes.ReadSegment)},
	{"all_types.Point", reflect.TypeFor[alltypes.Point](), 8, reflect.ValueOf(alltypes.ReadPoint)},
	{"all_types.Packed", reflect.TypeFor[alltypes.Packed](), 45, reflect.ValueOf(alltypes.ReadPacked)},
	{"all_types.Documented", reflect.TypeFor[alltypes.Documented](), 7, reflect.ValueOf(alltypes.ReadDocumented)},
	{"all_types.Mark", reflect.TypeFor[alltypes.Mark](), 24, reflect.ValueOf(alltypes.ReadMark)},
	{"all_types.Turn", reflect.TypeFor[alltypes.Turn](), 9, reflect.ValueOf(alltypes.ReadTurn)},
	{"fixed_fields.Vec2", reflect.TypeFor[fixedfields.Vec2](), 8, reflect.ValueOf(fixedfields.ReadVec2)},
	{"fixed_fields.Quad", reflect.TypeFor[fixedfields.Quad](), 64, reflect.ValueOf(fixedfields.ReadQuad)},
	{"fixed_fields.Block", reflect.TypeFor[fixedfields.Block](), 256, reflect.ValueOf(fixedfields.ReadBlock)},
	{"narrow_tails.Corner", reflect.TypeFor[narrowtails.Corner](), 8, reflect.ValueOf(narrowtails.ReadCorner)},
}

// write writes a message's fields with the generated code
func write(fields reflect.Value) ([]byte, error) {
	return fields.Interface().(writer).MarshalBinary()
}

// readAll reads bytes as the message, every field through its getter, and
// every item of the views of its vectors and arrays of structs, and fails
// unless its Fields(), where it has one, reads the same
func (m message) readAll(bytes []byte) (reflect.Value, error) {
	reader, err := m.read(bytes)
	if err != nil {
		return reflect.Value{}, err
	}

	fields, err := readFields(reader, m.fields)
	if wholeErr := checkWhole(reader, fields, err); wholeErr != nil {
		return fields, wholeErr
	}

	return fields, err
}

// written draws a message's fields, and writes them, skipping a draw that's
// too long for the message's offset type
func (m message) written(t *rapid.T) (reflect.Value, []byte) {
	fields := drawFields(t, m.fields, 4)
	written, err := write(fields)

	var buildError *tafla.BuildError
	if errors.As(err, &buildError) && buildError.Kind == tafla.TooLong {
		t.Skip("too long for the offset type")
	}
	if err != nil {
		t.Fatal(err)
	}

	return fields, written
}

func TestEveryMessageReadsBackItsFieldsWhereverItsBytesLie(t *testing.T) {
	for _, message := range messages {
		t.Run(message.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				fields, written := message.written(t)
				byteOffset := rapid.IntRange(0, 7).Draw(t, "byteOffset")

				read, err := message.readAll(tables.AtByteOffset(written, byteOffset))
				if err != nil || !sameValues(read, fields) {
					t.Fatalf("read %+v, %v\nrather than %+v", read, err, fields)
				}
			})
		})
	}
}

func TestEveryMessageIsWrittenAsTableBuilderWritesItOrFailsAsItFails(t *testing.T) {
	for _, message := range messages {
		t.Run(message.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				fields := drawFields(t, message.fields, 4)
				written, writeErr := write(fields)
				built, buildErr := describe(fields, message.layout, message.version).Bytes()

				var writeError, buildError *tafla.BuildError
				switch {
				case writeErr == nil && buildErr == nil:
					if !bytes.Equal(written, built) {
						t.Fatalf("wrote % x\nrather than % x", written, built)
					}
				case errors.As(writeErr, &writeError) && errors.As(buildErr, &buildError):
					if *writeError != *buildError {
						t.Fatalf("%#v rather than %#v", writeError, buildError)
					}
				default:
					t.Fatalf("%v rather than %v", writeErr, buildErr)
				}
			})
		})
	}
}

// A message whose fixed fields alone are too long for its offset type is
// written field by field, rather than laid out, and fails as TableBuilder
// fails, naming the field that makes it too long
func TestAMessageWhoseFixedFieldsAreTooLongFailsAsTableBuilderFails(t *testing.T) {
	layout := tables.Layout{OffsetType: tafla.Uint8}

	rapid.Check(t, func(t *rapid.T) {
		fields := drawFields(t, reflect.TypeFor[fixedfields.OverflowFields](), 4)
		_, writeErr := write(fields)
		_, buildErr := describe(fields, layout, 0).Bytes()

		// The offsets, the id and then the block's 256 bytes
		expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 259, OffsetType: tafla.Uint8}
		if !sameError(writeErr, expected) || !sameError(buildErr, expected) {
			t.Fatalf("wrote %v and built %v rather than %v", writeErr, buildErr, expected)
		}
	})
}

// AppendBinary appends a message to bytes, into their capacity when they
// have room, which it overwrites, and into new bytes otherwise, as
// MarshalBinary writes it
func TestEveryMessageIsAppendedAsItsWritten(t *testing.T) {
	for _, message := range messages {
		t.Run(message.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				fields, written := message.written(t)
				before := rapid.SliceOfN(rapid.Byte(), 0, 9).Draw(t, "before")
				room := rapid.IntRange(0, len(written)+8).Draw(t, "room")

				backing := bytes.Repeat([]byte{0xa5}, len(before)+room)
				dst := backing[:len(before)]
				copy(dst, before)

				appended, err := fields.Interface().(writer).AppendBinary(dst)
				if err != nil || !bytes.Equal(appended, append(append([]byte{}, before...), written...)) {
					t.Fatalf("appended % x, %v", appended, err)
				}
				inPlace := len(backing) > 0 && &appended[0] == &backing[0]
				if fits := room >= len(written); fits != inPlace {
					t.Fatalf("appended into the given bytes: %v, with room for %d of %d", inPlace, room, len(written))
				}
			})
		})
	}
}

func TestEveryVersionedMessageRejectsOtherVersionsWithUnsupportedVersion(t *testing.T) {
	for _, message := range messages {
		if message.versionOf == nil {
			continue
		}

		t.Run(message.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				_, written := message.written(t)
				width := message.layout.OffsetType.Size()
				version := rapid.Uint32Range(0, message.layout.OffsetType.MaxValue()).Draw(t, "version")

				slot := 0
				if message.layout.Sized {
					slot = width
				}
				for index := range width {
					written[slot+index] = byte(version >> (8 * index))
				}

				if read, err := message.versionOf(written); read != version || err != nil {
					t.Fatalf("read version %d, %v", read, err)
				}

				_, err := message.read(written)
				expected := tafla.NewUnsupportedVersionError(version, message.version)
				if version == message.version && err != nil || version != message.version && !sameError(err, expected) {
					t.Fatalf("%v rather than %v", err, expected)
				}

				// Bytes that don't hold the version's slot
				short := written[:slot+width-1]
				var decodeError *tafla.DecodeError
				if _, err := message.versionOf(short); !errors.As(err, &decodeError) || decodeError.Kind != tafla.OutOfRange {
					t.Fatalf("%v rather than OutOfRange", err)
				}
			})
		})
	}
}

// Overwritten bytes read as values, which may be others than those written,
// or fail with the decode error, through the getters and their views
func TestEveryCorruptedMessageReadsAsValuesOrDecodeErrors(t *testing.T) {
	for _, message := range messages {
		t.Run(message.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				_, written := message.written(t)
				overwrites := rapid.IntRange(1, 4).Draw(t, "overwrites")
				for range overwrites {
					at := rapid.IntRange(0, len(written)-1).Draw(t, "at")
					written[at] = rapid.SampledFrom([]byte{0, 1, 2, 7, 0x80, 0xff}).Draw(t, "byte")
				}
				cut := rapid.IntRange(0, len(written)).Draw(t, "cut")

				for _, bytes := range [][]byte{written, written[:cut:cut]} {
					checkReadError(t, message, bytes)
				}
			})
		})
	}
}

func TestArbitraryBytesReadAsEveryMessageOrDecodeErrors(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		bytes := rapid.SliceOfN(rapid.SampledFrom([]byte{0, 1, 2, 4, 8, 12, 0x80, 0xff}), 0, 64).Draw(t, "bytes")

		for _, message := range messages {
			checkReadError(t, message, bytes)
		}
	})
}

// checkReadError reads bytes as the message, which may fail only with the
// decode error
func checkReadError(t *rapid.T, message message, bytes []byte) {
	_, err := message.readAll(bytes)
	var decodeError *tafla.DecodeError
	if err != nil && !errors.As(err, &decodeError) {
		t.Fatalf("%s: %v rather than a decode error", message.name, err)
	}
}

func TestEveryStructIsWrittenAtFixedOffsetsAndReadBackFromTheStartOfItsBytes(t *testing.T) {
	for _, structure := range structs {
		t.Run(structure.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				value := drawFields(t, structure.t, 4)
				written, err := value.Interface().(encoding.BinaryMarshaler).MarshalBinary()

				expected := tables.StructBytes(structScalars(value))
				if err != nil || len(written) != structure.size || !bytes.Equal(written, expected) {
					t.Fatalf("wrote % x, %v\nrather than % x", written, err, expected)
				}

				// From the start of longer bytes, wherever they lie
				after := rapid.SliceOfN(rapid.Byte(), 0, 8).Draw(t, "after")
				byteOffset := rapid.IntRange(0, 7).Draw(t, "byteOffset")
				longer := tables.AtByteOffset(append(written, after...), byteOffset)

				read := reflect.New(structure.t)
				err = read.Interface().(encoding.BinaryUnmarshaler).UnmarshalBinary(longer)
				if err != nil || !sameValues(read.Elem(), value) {
					t.Fatalf("read %+v, %v", read.Elem(), err)
				}
				returned, err := readStruct(structure.read, longer)
				if err != nil || !sameValues(returned, value) {
					t.Fatalf("Read returned %+v, %v", returned, err)
				}

				expectedError := &tafla.DecodeError{Kind: tafla.OutOfRange, ByteLength: uint64(structure.size), Available: len(written) - 1}
				err = read.Interface().(encoding.BinaryUnmarshaler).UnmarshalBinary(written[:len(written)-1])
				if !sameError(err, expectedError) {
					t.Fatalf("%v rather than %v", err, expectedError)
				}
				returned, err = readStruct(structure.read, written[:len(written)-1])
				if !sameError(err, expectedError) || !returned.IsZero() {
					t.Fatalf("Read returned %+v, %v rather than %v", returned, err, expectedError)
				}
			})
		})
	}
}

// readStruct calls a struct's Read<Struct> function, read, with bytes
func readStruct(read reflect.Value, bytes []byte) (reflect.Value, error) {
	results := read.Call([]reflect.Value{reflect.ValueOf(bytes)})
	err, _ := results[1].Interface().(error)
	return results[0], err
}

// An item of a vector is read in place, within the bytes of the message
// that holds it, so that an offset of its own can lead past its end, at
// bytes that it reads as every other target does
func TestAnItemIsReadInPlacePastItsEndWithinTheBytesOfItsItemList(t *testing.T) {
	fields := shapes.ItemListFields{Items: []shapes.ItemFields{
		{Value: 1.5, Pair: shapes.PairFields{First: 2.5, Second: 3.5}},
	}}
	written := must(fields.MarshalBinary())

	// The vector at 4 holds its count and the item's end, 36, and then the
	// item at 12: its two offsets, its value at 20 and its Pair at 24. An end
	// of 16 leaves the item only its offsets, which point past it.
	if !bytes.Equal(written[8:12], []byte{36, 0, 0, 0}) {
		t.Fatalf("the item ends at % x", written[8:12])
	}
	copy(written[8:12], []byte{16, 0, 0, 0})

	read, err := readFields(reflect.ValueOf(shapes.NewItemList(written)), reflect.TypeFor[shapes.ItemListFields]())
	if err != nil || !sameValues(read, reflect.ValueOf(fields)) {
		t.Fatalf("read %+v, %v", read, err)
	}
}

// Stopping early leaves the view ready for another iteration from the start.
func TestAVectorCanBeIteratedAgainAfterAnEarlyBreak(t *testing.T) {
	fields := shapes.ItemListFields{Items: []shapes.ItemFields{
		{Value: math.Float32frombits(0x80000000)},
		{Value: math.Float32frombits(0x7fc00042)},
		{Value: 3},
	}}
	written := must(fields.MarshalBinary())
	items := must(shapes.NewItemList(written).Items())
	all := items.All()

	for limit := 1; limit <= len(fields.Items); limit++ {
		seen := 0
		for item, err := range all {
			if err != nil {
				t.Fatal(err)
			}
			if got := math.Float32bits(must(item.Value())); got != math.Float32bits(fields.Items[seen].Value) {
				t.Fatalf("item %d has bits %08x", seen, got)
			}
			seen++
			if seen == limit {
				break
			}
		}
		if seen != limit {
			t.Fatalf("read %d items, want %d", seen, limit)
		}
	}
}

// The getter of a vector returns its view, which reads each item when it's
// asked for, so an item whose bytes are corrupt fails when it's read, by
// index or by iterating, rather than when the getter is called, and the
// other items read as they were written
func TestACorruptItemFailsWhenItsReadRatherThanWhenTheGetterIsCalled(t *testing.T) {
	first := shapes.ItemFields{Value: 1.5, Pair: shapes.PairFields{First: 2.5, Second: 3.5}}
	second := shapes.ItemFields{Value: 4.5, Pair: shapes.PairFields{First: 5.5, Second: 6.5}}
	written := must(shapes.ItemListFields{Items: []shapes.ItemFields{first, second}}.MarshalBinary())

	// The vector at 4 holds its count and the items' ends, 40 and 68, from
	// its position. An end of 20 ends the second item before it starts.
	if !bytes.Equal(written[8:16], []byte{40, 0, 0, 0, 68, 0, 0, 0}) {
		t.Fatalf("the items end at % x", written[8:16])
	}
	copy(written[12:16], []byte{20, 0, 0, 0})

	items, err := shapes.NewItemList(written).Items()
	if err != nil || items.Len() != 2 {
		t.Fatalf("a view of %d items, %v", items.Len(), err)
	}

	read, err := readFields(reflect.ValueOf(must(items.Get(0))), reflect.TypeFor[shapes.ItemFields]())
	if err != nil || !sameValues(read, reflect.ValueOf(first)) {
		t.Fatalf("read %+v, %v", read, err)
	}

	expected := &tafla.DecodeError{Kind: tafla.ItemEndsBeforeStart, Position: 44, End: 24}
	if _, err := items.Get(1); !sameError(err, expected) {
		t.Fatalf("%v rather than %v", err, expected)
	}

	var errs []error
	for _, err := range items.All() {
		errs = append(errs, err)
	}
	if len(errs) != 2 || errs[0] != nil || !sameError(errs[1], expected) {
		t.Fatalf("iterated with %v rather than nil and %v", errs, expected)
	}
}

// An array of bools is written as bytes of 1 and 0, which its getter returns
// in place, and which Fields() reads as new bools, true where a byte isn't 0
func TestAnArrayOfBoolsIsReadAsItsBytesInPlaceAndAsBoolsByFields(t *testing.T) {
	written := must(alltypes.ArraysFields{Bool: []bool{true, false, true}}.MarshalBinary())
	message := alltypes.NewArrays(written)

	inPlace := must(message.Bool())
	if !bytes.Equal(inPlace, []byte{1, 0, 1}) || !within(inPlace, written) {
		t.Fatalf("read % x, within the bytes: %v", inPlace, within(inPlace, written))
	}

	inPlace[0], inPlace[1] = 0x80, 2
	if read := must(message.Fields()).Bool; !slices.Equal(read, []bool{true, true, true}) {
		t.Fatalf("read %v", read)
	}
}

// A float16 field, and a struct's float16 scalar, are float32s, which the
// generated code writes rounded to the nearest float16, and a NaN as the
// quiet NaN of its sign, and reads back widened. Packed's float16 lies at
// 43, an odd offset.
func TestAFloat16IsWrittenRoundedFromAFloat32AndReadBackWidened(t *testing.T) {
	signalingNaN := math.Float32frombits(0xff80_0001)
	for _, test := range []struct {
		value float32
		bits  uint16
	}{
		{0.1, 0x2e66},
		{65520, 0x7c00},
		{2049, 0x6800},
		{float32(math.Copysign(0, -1)), 0x8000},
		{0x1p-25, 0x0000},
		{signalingNaN, 0xfe00},
	} {
		expected := tafla.Float16(test.bits).Float32()

		written := must(alltypes.ScalarsFields{Float16: test.value}.MarshalBinary())
		if bits := binary.LittleEndian.Uint16(written[len(written)-2:]); bits != test.bits {
			t.Errorf("wrote %v as %#04x rather than %#04x", test.value, bits, test.bits)
		}
		message := alltypes.NewScalars(written)
		read := []float32{must(message.Float16()), must(message.Fields()).Float16}

		packed := must(alltypes.Packed{Float16: test.value}.MarshalBinary())
		if bits := binary.LittleEndian.Uint16(packed[43:]); bits != test.bits {
			t.Errorf("wrote %v in Packed as %#04x rather than %#04x", test.value, bits, test.bits)
		}
		read = append(read, must(alltypes.ReadPacked(packed)).Float16)

		for _, value := range read {
			if math.Float32bits(value) != math.Float32bits(expected) {
				t.Errorf("read %v back as %v rather than %v", test.value, value, expected)
			}
		}
	}
}

// An array of float16s is written from their bits, a NaN's payload too, and
// read as a view of them, in place where it's aligned in memory on a
// little-endian host, which Fields() returns as Slice() returns them
func TestAnArrayOfFloat16sIsWrittenAndReadAsTheirBits(t *testing.T) {
	bits := []tafla.Float16{0x3c00, 0x7d01, 0xffff, 0x0001}
	written := must(alltypes.ArraysFields{Float16: bits}.MarshalBinary())
	message := alltypes.NewArrays(written)

	view := must(message.Float16())
	if read := view.Append(nil); !slices.Equal(read, bits) {
		t.Fatalf("read %#04x", read)
	}
	if inPlace, ok := view.AsSlice(); ok && !within(inPlace, written) {
		t.Fatal("the elements in place aren't the bytes")
	}
	if value := view.At(0).Float32(); value != 1 {
		t.Fatalf("read %v", value)
	}
	if read := must(message.Fields()).Float16; !slices.Equal(read, bits) {
		t.Fatalf("read %#04x", read)
	}
}

// An array of a struct whose Go struct lies in memory as its bytes do, such
// as Segment, is read in place where it's aligned to the struct in memory on
// a little-endian host, and an array of another struct, such as Documented,
// whose uint16 lies at 1, never is. Slice() reads the same structs either
// way, and in place it shares the table's bytes.
func TestAnArrayOfStructsIsReadInPlaceWhereItsStructLiesAsItsBytesAndIsAligned(t *testing.T) {
	segments := []alltypes.Segment{
		{Start: alltypes.Point{X: 1.5, Y: float32(math.Copysign(0, -1))}, End: alltypes.Point{X: math.MaxFloat32, Y: math.Float32frombits(tables.QuietNaN32)}},
		{Start: alltypes.Point{X: -2.25, Y: 3}, End: alltypes.Point{X: math.SmallestNonzeroFloat32, Y: float32(math.Inf(-1))}},
	}
	documented := []alltypes.Documented{{One: 1, Two: 0xfffe, Undocumented: math.MaxUint32}, {One: 0xff, Two: 2, Undocumented: 3}}
	written := must(alltypes.StructsFields{Documented: documented, Segments: segments}.MarshalBinary())

	for byteOffset := range 8 {
		bytes := tables.AtByteOffset(written, byteOffset)
		message := alltypes.NewStructs(bytes)

		segmentArray := must(message.Segments())
		inPlace := readsInPlace && byteOffset%int(unsafe.Alignof(alltypes.Segment{})) == 0
		inPlaceSegments, ok := segmentArray.AsSlice()
		if ok != inPlace {
			t.Errorf("at %d, the segments are in place: %v", byteOffset, ok)
		}
		slice := segmentArray.Slice()
		if !sameValues(reflect.ValueOf(slice), reflect.ValueOf(segments)) {
			t.Errorf("at %d, read %+v", byteOffset, slice)
		}
		if ok && (!sameValues(reflect.ValueOf(inPlaceSegments), reflect.ValueOf(segments)) || !within(slice, bytes)) {
			t.Errorf("at %d, read %+v in place, within the bytes: %v", byteOffset, inPlaceSegments, within(slice, bytes))
		}

		documentedArray := must(message.Documented())
		if structs, ok := documentedArray.AsSlice(); ok || structs != nil {
			t.Errorf("at %d, read %+v, %v in place", byteOffset, structs, ok)
		}
		if slice := documentedArray.Slice(); !sameValues(reflect.ValueOf(slice), reflect.ValueOf(documented)) {
			t.Errorf("at %d, read %+v", byteOffset, slice)
		}
	}
}

// structArray is an array of a struct in a message of the example schemas:
// how to write the message after bytes, with values in the array, and to read
// the array's bytes back
type structArray struct {
	name   string
	values reflect.Type
	write  func(bytes []byte, values any) ([]byte, error)
	read   func(message []byte) ([]byte, error)
}

// structArrays are the example schemas' arrays of structs, which the
// generated code copies where a struct lies in memory as its bytes do, such
// as Point and Segment, and writes struct by struct where it doesn't, such as
// Documented and Mark
var structArrays = []structArray{
	{
		"Documented", reflect.TypeFor[[]alltypes.Documented](),
		func(bytes []byte, values any) ([]byte, error) {
			return alltypes.StructsFields{Documented: values.([]alltypes.Documented)}.AppendBinary(bytes)
		},
		func(message []byte) ([]byte, error) { return readStructArray(message, 7, 1) },
	},
	{
		"Segment", reflect.TypeFor[[]alltypes.Segment](),
		func(bytes []byte, values any) ([]byte, error) {
			return alltypes.StructsFields{Segments: values.([]alltypes.Segment)}.AppendBinary(bytes)
		},
		func(message []byte) ([]byte, error) { return readStructArray(message, 16, 3) },
	},
	{
		"Point", reflect.TypeFor[[]alltypes.Point](),
		func(bytes []byte, values any) ([]byte, error) {
			return alltypes.StructsFields{Path: alltypes.PathFields{Points: values.([]alltypes.Point)}}.AppendBinary(bytes)
		},
		func(message []byte) ([]byte, error) { return readStructArray(message, 8, 4, 1) },
	},
	{
		"Mark", reflect.TypeFor[[]alltypes.Mark](),
		func(bytes []byte, values any) ([]byte, error) {
			return alltypes.EnumsFields{Marks: values.([]alltypes.Mark)}.AppendBinary(bytes)
		},
		func(message []byte) ([]byte, error) { return readStructArray(message, 24, 18) },
	},
}

// readStructArray returns the bytes of the array of structs of size bytes in
// the last field of path, which leads to it through nested tables
func readStructArray(message []byte, size int, path ...int) ([]byte, error) {
	reader := tafla.NewTableReader(message, tafla.TableLayout{})
	position, err := reader.RootOffset(path[0])
	for _, field := range path[1:] {
		if err != nil {
			return nil, err
		}
		position, err = reader.FieldOffset(position, field)
	}
	if err != nil {
		return nil, err
	}

	return reader.GetStructArray(position, size)
}

// marshalEach returns the bytes of each struct of a slice, one after another,
// from its own MarshalBinary(), which writes its scalars one by one
func marshalEach(values reflect.Value) []byte {
	var all []byte
	for index := range values.Len() {
		structure := values.Index(index).Interface().(encoding.BinaryMarshaler)
		all = append(all, must(structure.MarshalBinary())...)
	}

	return all
}

// An array of structs holds the bytes that each of its structs writes alone,
// whether the generated code copies the array's memory or writes struct by
// struct, wherever the table lies in memory, and over the bytes that it
// reuses
func TestAnArrayOfStructsIsWrittenAsTheBytesOfEachStruct(t *testing.T) {
	for _, array := range structArrays {
		t.Run(array.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				values := drawFields(t, array.values, 1)
				prefix := rapid.IntRange(0, 8).Draw(t, "prefix")
				reused := bytes.Repeat([]byte{0xa5}, 1024)[:prefix]

				written, err := array.write(reused, values.Interface())
				if err != nil {
					t.Fatal(err)
				}

				expected := marshalEach(values)
				if read := must(array.read(written[prefix:])); !bytes.Equal(read, expected) {
					t.Fatalf("wrote % x rather than % x", read, expected)
				}
			})
		})
	}
}

// A nil slice and an empty one write the same array, of no structs
func TestAnEmptyArrayOfStructsIsWrittenAsItsCountAlone(t *testing.T) {
	for _, array := range structArrays {
		none := must(array.write(nil, reflect.Zero(array.values).Interface()))
		empty := must(array.write(nil, reflect.MakeSlice(array.values, 0, 0).Interface()))

		if !bytes.Equal(none, empty) {
			t.Errorf("%s: nil wrote % x and an empty slice % x", array.name, none, empty)
		}
		if read := must(array.read(none)); len(read) != 0 {
			t.Errorf("%s: read % x", array.name, read)
		}
	}
}

// copiesAsMarshaled checks that CopyStructs() writes any values of a struct
// that lies in memory as its bytes do as its MarshalBinary() writes each
func copiesAsMarshaled[S encoding.BinaryMarshaler](t *testing.T) {
	t.Run(reflect.TypeFor[S]().String(), func(t *testing.T) {
		rapid.Check(t, func(t *rapid.T) {
			values := drawFields(t, reflect.TypeFor[[]S](), 1)
			expected := marshalEach(values)

			copied := make([]byte, len(expected))
			if !tafla.CopyStructs(copied, values.Interface().([]S)) || !bytes.Equal(copied, expected) {
				t.Fatalf("copied % x rather than % x", copied, expected)
			}
		})
	})
}

// The example schemas' other structs that lie in memory as their bytes do,
// which no array holds, are copied as they're written too
func TestCopyStructsWritesEveryStructThatLiesAsItsBytesAsItsMarshalBinary(t *testing.T) {
	if !readsInPlace {
		t.Skip("the host's structs aren't copied")
	}

	copiesAsMarshaled[alltypes.Point](t)
	copiesAsMarshaled[alltypes.Segment](t)
	copiesAsMarshaled[fixedfields.Vec2](t)
	copiesAsMarshaled[fixedfields.Quad](t)
	copiesAsMarshaled[fixedfields.Block](t)
	copiesAsMarshaled[presence.Extent](t)
	copiesAsMarshaled[shapes.Sample](t)
	copiesAsMarshaled[narrowtails.Corner](t)
}

// within says whether the first of structs lies within bytes
func within[S any](structs []S, bytes []byte) bool {
	if len(structs) == 0 || len(bytes) == 0 {
		return false
	}

	first := uintptr(unsafe.Pointer(&structs[0]))
	start := uintptr(unsafe.Pointer(&bytes[0]))
	return first >= start && first < start+uintptr(len(bytes))
}

func sameError(a, b error) bool {
	if a == nil || b == nil {
		return a == b
	}

	return reflect.DeepEqual(a, b)
}

func must[T any](value T, err error) T {
	if err != nil {
		panic(err)
	}

	return value
}

func TestNestedRangeWithinReading(t *testing.T) {
	fields := fixedfields.SeriesFields{Readings: []fixedfields.ReadingFields{
		{Origin: fixedfields.Vec2{X: 1.5, Y: math.Float32frombits(1 << 31)}, Range: fixedfields.RangeFields{Start: 7, End: 42}},
		{Origin: fixedfields.Vec2{X: -2, Y: 3}, Range: fixedfields.RangeFields{Start: 42, End: math.MaxUint32}},
	}}
	want := must(os.ReadFile(filepath.Join(tables.Conformance(), "valid", "mixed-width-readings.bin")))
	if got := must(fields.MarshalBinary()); !bytes.Equal(got, want) {
		t.Fatalf("wrote % x, want % x", got, want)
	}

	cut := must(os.ReadFile(filepath.Join(tables.Conformance(), "invalid", "nested-range-cut-short.bin")))
	series := fixedfields.NewSeries(cut)
	readings := must(series.Readings())
	first := must(readings.Get(0))
	interval := must(first.Range())
	if got := must(interval.Start()); got != 7 {
		t.Fatalf("start: %d", got)
	}
	var decodeError *tafla.DecodeError
	if _, err := interval.End(); !errors.As(err, &decodeError) {
		t.Fatalf("range past end of reading: %v", err)
	}
	if _, err := series.Fields(); !errors.As(err, &decodeError) {
		t.Fatalf("fields past end of reading: %v", err)
	}
}
