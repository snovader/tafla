package generated_test

import (
	"bytes"
	"math"
	"reflect"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/arraytails"
	"github.com/snovader/tafla/go/tests/internal/tables"
)

// The generated code reserves a nested table that ends in arrays of numbers
// whole, and writes each array where the one before it ends, whichever of
// them are empty: into bytes that aren't zeroed, it writes what TableBuilder
// writes, the padding's zeros too. The name shifts the tables after it, whose
// arrays are aligned from their own table's start.
func TestTablesThatEndInArraysAreWrittenWhicheverArraysAreEmpty(t *testing.T) {
	summary := arraytails.SummaryFields{
		Totals: []int64{math.MinInt64, -1, math.MaxInt64},
		Counts: []uint32{math.MaxUint32, 1, 2},
		Ratios: []tafla.Float16{0x3c00, 0x8000, 0x7d01},
		Levels: []int8{-128, 127, -1},
	}
	series := arraytails.SeriesFields{
		Channel:    0xff,
		Samples:    []float64{math.Copysign(0, -1), math.NaN(), math.Inf(1)},
		Timestamps: []int64{-1, 0, 1},
		Keys:       []uint64{math.MaxUint64, 0, 1},
		Offsets:    []int16{math.MinInt16, -1, math.MaxInt16},
	}

	// The lengths of the four arrays, each of up to 3 elements
	for lengths := range 4 * 4 * 4 * 4 {
		first, second, third, fourth := lengths%4, lengths/4%4, lengths/16%4, lengths/64
		fields := arraytails.TraceFields{
			Summary: arraytails.SummaryFields{
				Totals: summary.Totals[:first],
				Counts: summary.Counts[:second],
				Ratios: summary.Ratios[:third],
				Levels: summary.Levels[:fourth],
			},
			Name: "shifts"[:lengths%7],
			Series: []arraytails.SeriesFields{{}, {
				Channel:    series.Channel,
				Samples:    series.Samples[:first],
				Timestamps: series.Timestamps[:second],
				Keys:       series.Keys[:third],
				Offsets:    series.Offsets[:fourth],
			}},
		}

		built := must(describe(reflect.ValueOf(fields), tables.Headerless(tafla.Uint32), 0).Bytes())
		reused := bytes.Repeat([]byte{0xa5}, len(built))
		if written := must(fields.AppendBinary(reused[:0])); !bytes.Equal(written, built) {
			t.Fatalf("arrays of %d, %d, %d and %d elements: wrote % x\nrather than % x",
				first, second, third, fourth, written, built)
		}
	}
}

// Series that share one array of samples make a message of 4 GiB, a byte
// longer than uint32 offsets address, without as much memory. It fails before
// it writes a byte, with the length of all its fields, which overflows a
// 32-bit int.
func TestATableOfArraysAByteTooLongForItsOffsetsFailsBeforeItsWritten(t *testing.T) {
	const length uint64 = 1 << 32
	samples := make([]float64, 1<<17)
	fields := arraytails.TraceFields{Series: make([]arraytails.SeriesFields, 4095)}
	empty := uint64(len(must(fields.MarshalBinary())))
	rest := length - empty - uint64(len(fields.Series))*uint64(len(samples))*8

	for index := range fields.Series {
		fields.Series[index].Samples = samples
	}
	fields.Flagged.Flags = make([]bool, rest)

	reused := []byte{0xa5, 0xa5}
	written, err := fields.AppendBinary(reused[:1])
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 5, Length: length, OffsetType: tafla.Uint32}
	if written != nil || !sameError(err, expected) {
		t.Errorf("wrote %d bytes, %v rather than %v", len(written), err, expected)
	}
	if !bytes.Equal(reused, []byte{0xa5, 0xa5}) {
		t.Errorf("overwrote the bytes with % x", reused)
	}
}
