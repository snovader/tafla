package generated_test

// The code generated from tests/narrow_tails.tafla: messages of each offset
// type whose nested tables end in arrays, with their own offset type, a
// narrower one and a wider one. The generated code reserves each table that
// ends in arrays whole, and writes its offsets and counts in its own offset
// type, and the tables that hold other tables or arrays of structs field by
// field.

import (
	"bytes"
	"fmt"
	"math"
	"reflect"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"github.com/snovader/tafla/go/tests/narrowtails"
)

var ledgerLayout = tables.Headerless(tafla.Uint16)

// builtLedger builds the table that a ledger's fields write with
// TableBuilder, each nested table from a builder of its own offset type
func builtLedger(fields narrowtails.LedgerFields) ([]byte, error) {
	return describe(reflect.ValueOf(fields), ledgerLayout, 0).Bytes()
}

// Into bytes that aren't zeroed, the generated code writes what TableBuilder
// writes, the padding's zeros too, whichever arrays are empty: in the totals,
// which it reserves whole at their uint16 offsets, in the entries, which it
// writes field by field, in the wider table in the ledger, and in the tables
// of uint32 offsets in that one, which it reserves whole. The name shifts
// the tables after it, whose arrays are aligned from their own table's
// start.
func TestNarrowTablesThatEndInArraysAreWrittenWhicheverArraysAreEmpty(t *testing.T) {
	sums := []int64{math.MinInt64, -1, math.MaxInt64}
	codes := []uint16{math.MaxUint16, 1, 2}
	amounts := []int32{math.MinInt32, -1, math.MaxInt32}
	corners := []narrowtails.Corner{{X: 1.5, Y: -2.5}, {X: float32(math.Copysign(0, -1)), Y: math.MaxFloat32}, {X: 3, Y: 4}}
	marks := []byte{0xff, 0, 1}
	samples := []float64{math.Copysign(0, -1), math.NaN(), math.Inf(1)}
	keys := []uint32{math.MaxUint32, 1, 2}
	levels := []int16{math.MinInt16, -1, math.MaxInt16}

	// The lengths of each table's arrays, each of up to 3 elements
	for lengths := range 4 * 4 * 4 * 4 {
		first, second, third, fourth := lengths%4, lengths/4%4, lengths/16%4, lengths/64
		fields := narrowtails.LedgerFields{
			Name:   "shifts"[:lengths%7],
			Totals: narrowtails.TotalsFields{Count: 0xff, Sums: sums[:first], Codes: codes[:second]},
			Entries: []narrowtails.EntryFields{{}, {
				Id:      0xfe,
				Amounts: amounts[:second],
				Corners: corners[:third],
				Marks:   marks[:fourth],
			}},
			Corners: corners[:fourth],
			Wide: narrowtails.WideFields{
				Base:    math.MaxUint32,
				Samples: samples[:third],
				Keys:    keys[:first],
				Inner:   narrowtails.InnerFields{Level: 0xfd, Samples: samples[:fourth], Marks: levels[:second]},
				Items:   []narrowtails.InnerFields{{}, {Level: 0xfc, Samples: samples[:first], Marks: levels[:third]}},
			},
		}

		built := must(builtLedger(fields))
		reused := bytes.Repeat([]byte{0xa5}, len(built))
		if written := must(fields.AppendBinary(reused[:0])); !bytes.Equal(written, built) {
			t.Fatalf("arrays of %d, %d, %d and %d elements: wrote % x\nrather than % x",
				first, second, third, fourth, written, built)
		}

		read, err := readFields(reflect.ValueOf(narrowtails.NewLedger(built)), reflect.TypeFor[narrowtails.LedgerFields]())
		if err != nil || !sameValues(read, reflect.ValueOf(fields)) {
			t.Fatalf("arrays of %d, %d, %d and %d elements: read %+v, %v", first, second, third, fourth, read, err)
		}
	}
}

// entryOf returns an entry of length bytes: its 4 offsets, its id, the counts
// of its two empty arrays, each padded to end at a multiple of 4, the count
// of its marks, and then the marks
func entryOf(length int) narrowtails.EntryFields {
	return narrowtails.EntryFields{Id: 1, Marks: bytes.Repeat([]byte{0x5a}, length-13)}
}

// An entry is limited by its own uint8 offsets, in a ledger of uint16
// offsets that has room for it: one of 255 bytes is written as TableBuilder
// writes it and read back, and one of 256 fails as the builder of the entry
// fails, with the entry's field and offset type
func TestAnEntryAsLongAsItsUint8OffsetsAddressIsWrittenAndOneAByteLongerFails(t *testing.T) {
	longest := narrowtails.LedgerFields{Entries: []narrowtails.EntryFields{entryOf(255)}}
	written := must(longest.MarshalBinary())
	if built := must(builtLedger(longest)); !bytes.Equal(written, built) {
		t.Fatalf("wrote % x\nrather than % x", written, built)
	}

	reader := tafla.NewTableReader(written, tafla.TableLayout{}.WithOffsetType(tafla.Uint16))
	entries := must(reader.GetVector(must(reader.RootOffset(2))))
	if item := must(entries.GetTable(0, tafla.Uint8)); len(item) != 255 {
		t.Fatalf("the entry has %d bytes", len(item))
	}
	entry := must(must(narrowtails.NewLedger(written).Entries()).Get(0))
	if marks := must(entry.Marks()); !bytes.Equal(marks, longest.Entries[0].Marks) {
		t.Fatalf("read %d marks", len(marks))
	}

	tooLong := narrowtails.LedgerFields{Entries: []narrowtails.EntryFields{{}, entryOf(256)}}
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 3, Length: 256, OffsetType: tafla.Uint8}
	reused := []byte{0xa5, 0xa5}
	if written, err := tooLong.AppendBinary(reused[:1]); written != nil || !sameError(err, expected) {
		t.Errorf("wrote %d bytes, %v rather than %v", len(written), err, expected)
	}
	if !bytes.Equal(reused, []byte{0xa5, 0xa5}) {
		t.Errorf("overwrote the bytes with % x", reused)
	}
	if _, err := builtLedger(tooLong); !sameError(err, expected) {
		t.Errorf("built with %v rather than %v", err, expected)
	}
}

// The wide table, whose uint32 offsets address 4 GiB, is limited by the
// ledger that holds it, whose uint16 offsets address 65,535 bytes. The
// ledger's length is even, since the wide table starts at a multiple of 8
// and ends in int16s: it's written at 65,534 bytes, and fails at 65,536,
// naming the ledger's field and offset type, as TableBuilder fails.
func TestAWideTableThatFitsFailsWhereItsLedgerIsTooLongForItsUint16Offsets(t *testing.T) {
	empty := len(must(narrowtails.LedgerFields{}.MarshalBinary()))
	holding := func(length int) narrowtails.LedgerFields {
		marks := make([]int16, (length-empty)/2)
		for index := range marks {
			marks[index] = int16(index)
		}
		return narrowtails.LedgerFields{Wide: narrowtails.WideFields{Inner: narrowtails.InnerFields{Marks: marks}}}
	}

	longest := holding(65534)
	written := must(longest.MarshalBinary())
	if built := must(builtLedger(longest)); len(written) != 65534 || !bytes.Equal(written, built) {
		t.Fatalf("wrote %d bytes, which aren't the builder's", len(written))
	}
	read, err := readFields(reflect.ValueOf(narrowtails.NewLedger(written)), reflect.TypeFor[narrowtails.LedgerFields]())
	if err != nil || !sameValues(read, reflect.ValueOf(longest)) {
		t.Fatalf("read back other fields, %v", err)
	}

	tooLong := holding(65536)
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 4, Length: 65536, OffsetType: tafla.Uint16}
	if written, err := tooLong.MarshalBinary(); written != nil || !sameError(err, expected) {
		t.Errorf("wrote %d bytes, %v rather than %v", len(written), err, expected)
	}
	if _, err := builtLedger(tooLong); !sameError(err, expected) {
		t.Errorf("built with %v rather than %v", err, expected)
	}
}

// builtArchive and builtShelf build the table that each message's fields
// write with TableBuilder, as builtLedger does
func builtArchive(fields narrowtails.ArchiveFields) ([]byte, error) {
	return describe(reflect.ValueOf(fields), tables.Headerless(tafla.Uint32), 0).Bytes()
}

func builtShelf(fields narrowtails.ShelfFields) ([]byte, error) {
	return describe(reflect.ValueOf(fields), tables.Headerless(tafla.Uint8), 0).Bytes()
}

// writesAsBuilt fails unless the generated code writes fields into bytes
// that aren't zeroed as built, the bytes that TableBuilder wrote from them,
// and reads the same fields back from them
func writesAsBuilt[F writer](t *testing.T, name string, fields F, built []byte, reader any) {
	t.Helper()

	reused := bytes.Repeat([]byte{0xa5}, len(built))
	if written := must(fields.AppendBinary(reused[:0])); !bytes.Equal(written, built) {
		t.Fatalf("%s: wrote % x\nrather than % x", name, written, built)
	}

	read, err := readFields(reflect.ValueOf(reader), reflect.TypeFor[F]())
	if err != nil || !sameValues(read, reflect.ValueOf(fields)) {
		t.Fatalf("%s: read %+v, %v", name, read, err)
	}
}

// failsTooLong fails unless the generated code and TableBuilder both fail to
// write fields with expected, and the generated code before it writes a byte
func failsTooLong[F writer](t *testing.T, name string, fields F, buildErr error, expected *tafla.BuildError) {
	t.Helper()

	reused := []byte{0xa5, 0xa5}
	if written, err := fields.AppendBinary(reused[:1]); written != nil || !sameError(err, expected) {
		t.Errorf("%s: wrote %d bytes, %v rather than %v", name, len(written), err, expected)
	}
	if !bytes.Equal(reused, []byte{0xa5, 0xa5}) {
		t.Errorf("%s: overwrote the bytes with % x", name, reused)
	}
	if !sameError(buildErr, expected) {
		t.Errorf("%s: built with %v rather than %v", name, buildErr, expected)
	}
}

// The tables that the generated code reserves whole at uint8 and uint16
// offsets, under a parent of their own offset type, a wider one and a
// narrower one, as fields and as the items of vectors, one of them aligned,
// and the table of uint32 offsets under a message of uint8 offsets, are
// written as TableBuilder writes them, whichever of their arrays are empty,
// and read back
func TestTablesOfAnyOffsetTypeThatEndInArraysAreReservedWholeWhicheverArraysAreEmpty(t *testing.T) {
	counts := []uint32{math.MaxUint32, 1, 2}
	marks := []byte{0xff, 0, 1}
	weights := []float32{float32(math.Copysign(0, -1)), math.MaxFloat32, float32(math.Inf(-1))}
	steps := []int16{math.MinInt16, -1, math.MaxInt16}
	values := []uint16{math.MaxUint16, 1, 2}
	levels := []int8{math.MinInt8, -1, math.MaxInt8}
	starts := []uint64{math.MaxUint64, 1, 2}

	// The lengths of each table's arrays, each of up to 3 elements
	for lengths := range 4 * 4 * 4 {
		first, second, third := lengths%4, lengths/4%4, lengths/16
		name := fmt.Sprintf("arrays of %d, %d and %d elements", first, second, third)

		runs := narrowtails.RunsFields{First: math.MaxUint32, Counts: counts[:first], Marks: marks[:second]}
		tally := narrowtails.TallyFields{Kind: 0xfe, Weights: weights[:first], Steps: steps[:second], Flags: marks[:third]}
		pips := narrowtails.PipsFields{Values: values[:third], Marks: levels[:first]}

		archive := narrowtails.ArchiveFields{
			Runs:    runs,
			Tally:   tally,
			Tallies: []narrowtails.TallyFields{{}, tally, {Kind: 1, Flags: marks[:second]}},
			Aligned: []narrowtails.TallyFields{{Flags: marks[:third]}, tally, {}},
			Drawer:  narrowtails.DrawerFields{Pips: pips, Runs: runs, More: []narrowtails.PipsFields{{}, pips}},
		}
		built := must(builtArchive(archive))
		writesAsBuilt(t, name, archive, built, narrowtails.NewArchive(built))

		shelf := narrowtails.ShelfFields{
			Label: "shifts"[:lengths%7],
			Spans: narrowtails.SpansFields{Base: math.MaxUint16, Starts: starts[:second], Lengths: counts[:third]},
			Pips:  pips,
			Rows:  []narrowtails.PipsFields{{}, pips, {Marks: levels[:second]}},
		}
		built = must(builtShelf(shelf))
		writesAsBuilt(t, name, shelf, built, narrowtails.NewShelf(built))
	}
}

// tallyOf returns a tally of length bytes: its 4 offsets, its kind, the
// counts of its two empty arrays, each padded, the count of its flags, and
// then the flags
func tallyOf(length int) narrowtails.TallyFields {
	return narrowtails.TallyFields{Kind: 1, Flags: bytes.Repeat([]byte{0x5a}, length-11)}
}

// A tally is limited by its own uint8 offsets, in an archive of uint32
// offsets that has room for it, wherever it's nested: one of 255 bytes is
// written as TableBuilder writes it and read back, and one of 256 fails as
// the builder of the tally fails, with the tally's last field and offset
// type
func TestATallyReservedWholeIsLimitedByItsUint8OffsetsUnderUint32Ones(t *testing.T) {
	places := map[string]func(narrowtails.TallyFields) narrowtails.ArchiveFields{
		"a field": func(tally narrowtails.TallyFields) narrowtails.ArchiveFields {
			return narrowtails.ArchiveFields{Tally: tally}
		},
		"an item": func(tally narrowtails.TallyFields) narrowtails.ArchiveFields {
			return narrowtails.ArchiveFields{Tallies: []narrowtails.TallyFields{{}, tally, {}}}
		},
		"an aligned item": func(tally narrowtails.TallyFields) narrowtails.ArchiveFields {
			return narrowtails.ArchiveFields{Aligned: []narrowtails.TallyFields{{}, tally, {}}}
		},
	}
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 3, Length: 256, OffsetType: tafla.Uint8}

	for name, holding := range places {
		longest := holding(tallyOf(255))
		built := must(builtArchive(longest))
		writesAsBuilt(t, name, longest, built, narrowtails.NewArchive(built))

		tooLong := holding(tallyOf(256))
		_, buildErr := builtArchive(tooLong)
		failsTooLong(t, name, tooLong, buildErr, expected)
	}

	// The tally itself, read as a table of its own, has 255 bytes
	written := must(places["an item"](tallyOf(255)).MarshalBinary())
	reader := tafla.NewTableReader(written, tafla.TableLayout{})
	tallies := must(reader.GetVector(must(reader.RootOffset(2))))
	if item := must(tallies.GetTable(1, tafla.Uint8)); len(item) != 255 {
		t.Fatalf("the tally has %d bytes", len(item))
	}
}

// Runs are limited by their own uint16 offsets under uint32 ones: of 65,535
// bytes, their 3 offsets, their first, the counts of their arrays and their
// marks, they're written as TableBuilder writes them, and of 65,536 they
// fail as the builder of the runs fails
func TestRunsReservedWholeAreLimitedByTheirUint16OffsetsUnderUint32Ones(t *testing.T) {
	holding := func(length int) narrowtails.ArchiveFields {
		marks := bytes.Repeat([]byte{0x5a}, length-14-4*3)
		return narrowtails.ArchiveFields{Runs: narrowtails.RunsFields{First: 1, Counts: []uint32{1, 2, 3}, Marks: marks}}
	}

	longest := holding(65535)
	built := must(builtArchive(longest))
	writesAsBuilt(t, "runs of 65,535 bytes", longest, built, narrowtails.NewArchive(built))

	// The runs end where their marks, their last field, do
	position := must(tafla.NewTableReader(built, tafla.TableLayout{}).RootOffset(0))
	reader := tafla.NewTableReader(built, tafla.TableLayout{}.WithOffsetType(tafla.Uint16))
	marks := must(reader.FieldOffset(position, 2))
	if length := marks + 2 + len(must(reader.GetUint8Array(marks))) - position; length != 65535 {
		t.Fatalf("the runs have %d bytes", length)
	}

	tooLong := holding(65536)
	_, buildErr := builtArchive(tooLong)
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 2, Length: 65536, OffsetType: tafla.Uint16}
	failsTooLong(t, "runs of 65,536 bytes", tooLong, buildErr, expected)
}

// pipsOf returns pips of length bytes: their 2 offsets, a byte of padding,
// the counts of their arrays, and then their marks
func pipsOf(length int) narrowtails.PipsFields {
	marks := make([]int8, length-5)
	for index := range marks {
		marks[index] = int8(index)
	}
	return narrowtails.PipsFields{Marks: marks}
}

// Pips have the uint8 offsets of the drawer that holds them, so nothing
// limits them but the drawer's length, which its own offset type limits in
// an archive of uint32 offsets: the drawer is written at 255 bytes, and
// fails at 256 with its last field, which holds the pips
func TestPipsReservedWholeAreLimitedByTheDrawerOfTheirOwnUint8Offsets(t *testing.T) {
	holding := func(pips int) narrowtails.ArchiveFields {
		return narrowtails.ArchiveFields{Drawer: narrowtails.DrawerFields{More: []narrowtails.PipsFields{{}, pipsOf(pips)}}}
	}
	// The drawer is the archive's last field, so it ends where the archive
	// does, and a mark more makes both a byte longer
	drawerLength := func(written []byte) int {
		reader := tafla.NewTableReader(written, tafla.TableLayout{})
		return len(written) - must(reader.RootOffset(4))
	}
	pips := 5 + 255 - drawerLength(must(holding(5).MarshalBinary()))

	longest := holding(pips)
	built := must(builtArchive(longest))
	if length := drawerLength(built); length != 255 {
		t.Fatalf("the drawer has %d bytes", length)
	}
	writesAsBuilt(t, "a drawer of 255 bytes", longest, built, narrowtails.NewArchive(built))

	tooLong := holding(pips + 1)
	_, buildErr := builtArchive(tooLong)
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 2, Length: 256, OffsetType: tafla.Uint8}
	failsTooLong(t, "a drawer of 256 bytes", tooLong, buildErr, expected)
}

// A shelf's uint8 offsets limit the tables that it reserves whole: the pips
// of its own offset type, and the spans, whose uint32 offsets address more.
// It's written at 255 bytes, and fails at 256, naming its own last field and
// offset type, as TableBuilder fails.
func TestAShelfOfUint8OffsetsLimitsTheTablesThatItReservesWhole(t *testing.T) {
	holding := func(pips int) narrowtails.ShelfFields {
		return narrowtails.ShelfFields{
			Label: "shelf",
			Spans: narrowtails.SpansFields{Base: 7, Starts: []uint64{1, math.MaxUint64}, Lengths: []uint32{3}},
			Pips:  narrowtails.PipsFields{Values: []uint16{1, 2}, Marks: []int8{-1}},
			Rows:  []narrowtails.PipsFields{{}, pipsOf(pips)},
		}
	}
	pips := 5 + 255 - len(must(holding(5).MarshalBinary()))

	longest := holding(pips)
	built := must(builtShelf(longest))
	if len(built) != 255 {
		t.Fatalf("the shelf has %d bytes", len(built))
	}
	writesAsBuilt(t, "a shelf of 255 bytes", longest, built, narrowtails.NewShelf(built))

	tooLong := holding(pips + 1)
	_, buildErr := builtShelf(tooLong)
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 3, Length: 256, OffsetType: tafla.Uint8}
	failsTooLong(t, "a shelf of 256 bytes", tooLong, buildErr, expected)
}

// Strokes have the uint16 offsets of the roll that holds them, whose length
// limits them: the roll, its offset, the strokes' 2 offsets, the counts of
// their arrays, their beats and their taps, is written at 65,535 bytes, and
// fails at 65,536, naming its own field and offset type, as TableBuilder
// fails
func TestARollOfUint16OffsetsLimitsTheStrokesThatItReservesWhole(t *testing.T) {
	layout := tables.Headerless(tafla.Uint16)
	built := func(fields narrowtails.RollFields) ([]byte, error) {
		return describe(reflect.ValueOf(fields), layout, 0).Bytes()
	}
	holding := func(length int) narrowtails.RollFields {
		beats := []uint16{math.MaxUint16, 1, 2}
		taps := bytes.Repeat([]byte{0x5a}, length-2-2*2-2*2-2*len(beats))
		return narrowtails.RollFields{Strokes: narrowtails.StrokesFields{Beats: beats, Taps: taps}}
	}

	longest := holding(65535)
	table := must(built(longest))
	if len(table) != 65535 {
		t.Fatalf("the roll has %d bytes", len(table))
	}
	writesAsBuilt(t, "a roll of 65,535 bytes", longest, table, narrowtails.NewRoll(table))

	tooLong := holding(65536)
	_, buildErr := built(tooLong)
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 0, Length: 65536, OffsetType: tafla.Uint16}
	failsTooLong(t, "a roll of 65,536 bytes", tooLong, buildErr, expected)
}
