package generated_test

// The code generated from tests/narrow_tails.tafla: a message of uint16
// offsets whose nested tables end in arrays, with its own offset type, a
// narrower one and a wider one. The generated code reserves a table that
// ends in arrays whole only where its offsets and its parent's are uint32,
// so it writes the others field by field, each in its own offset type.

import (
	"bytes"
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
// writes, the padding's zeros too, whichever arrays are empty: in the tables
// of narrow offsets, which it writes field by field, in the wider one in
// them, and in the tables of uint32 offsets in that one, which it reserves
// whole. The name shifts the tables after it, whose arrays are aligned from
// their own table's start.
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
