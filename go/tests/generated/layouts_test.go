package generated_test

// The code generated from the pages of schemas/layouts.tafla: tables of
// uint8 offsets, which hold a vector of themselves, nested in a message of
// uint16 offsets, whose reader bounds each page by its end, and in one of
// uint8 offsets, which reads its pages in place.
//
// The tests read a page through its getters into the conformance suite's
// description of its table, as presence_test.go reads its records, so that
// it compares with the description of the fields that wrote it, which
// TableBuilder builds from a builder of each page's own offset type.

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"slices"
	"strings"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/generated/layouts"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

var (
	batchLayout      = tables.Layout{Sized: true, OffsetType: tafla.Uint16}
	smallBatchLayout = tables.Layout{OffsetType: tafla.Uint8}
)

// drawPage draws a page whose children hold pages depth deep, of few enough
// values to fit in its 255 bytes more often than not
func drawPage(t *rapid.T, depth int) layouts.PageFields {
	page := layouts.PageFields{
		Values: rapid.SliceOfN(rapid.Custom(float64s), 0, 3).Draw(t, "values"),
		Label:  drawOptional(t, "label", text),
	}
	if depth > 0 {
		page.Children = drawOptional(t, "children", func(t *rapid.T) []layouts.PageFields {
			return drawPages(t, depth-1)
		})
	}

	return page
}

func drawPages(t *rapid.T, depth int) []layouts.PageFields {
	pages := make([]layouts.PageFields, rapid.IntRange(0, 3).Draw(t, "pages"))
	for index := range pages {
		pages[index] = drawPage(t, depth)
	}

	return pages
}

func drawBatch(t *rapid.T) layouts.BatchFields {
	return layouts.BatchFields{
		Tag:   rapid.Uint8().Draw(t, "tag"),
		Pages: drawPages(t, 2),
		Tail:  rapid.Uint8().Draw(t, "tail"),
	}
}

func drawSmallBatch(t *rapid.T) layouts.SmallBatchFields {
	return layouts.SmallBatchFields{First: drawPage(t, 1), Pages: drawPages(t, 1)}
}

// describePage describes the table that a page's fields write: from a
// builder of uint8 offsets, whatever its parent's
func describePage(page layouts.PageFields) tables.Nested {
	return tables.Nested{From: tables.FromBuilder, Table: tables.Table{
		Layout: tables.Headerless(tafla.Uint8),
		Fields: []tables.Field{
			tables.Float64Array(page.Values),
			describeOptional(page.Label, describeString),
			describeOptional(page.Children, describePages),
		},
	}}
}

func describePages(pages []layouts.PageFields) tables.Field {
	vector := tables.Vector{}
	for _, page := range pages {
		vector = append(vector, describePage(page))
	}

	return vector
}

func describePageBatch(fields layouts.BatchFields) tables.Table {
	return tables.Table{Layout: batchLayout, Fields: []tables.Field{
		tables.Uint8(fields.Tag),
		describePages(fields.Pages),
		tables.Uint8(fields.Tail),
	}}
}

func describeSmallBatch(fields layouts.SmallBatchFields) tables.Table {
	return tables.Table{Layout: smallBatchLayout, Fields: []tables.Field{
		tables.TableField{Nested: describePage(fields.First)},
		describePages(fields.Pages),
	}}
}

// readPage reads every field of a page, and of the pages that it holds,
// through their getters
func readPage(page layouts.Page) (tables.Nested, error) {
	fields, err := readEach(nil, []func() (tables.Field, error){
		func() (tables.Field, error) {
			values, err := page.Values()
			if err != nil {
				return nil, err
			}
			return readValues(values)
		},
		func() (tables.Field, error) { return readOptional(page.Label, justString) },
		func() (tables.Field, error) { return readOptional(page.Children, readPages) },
	})

	return tables.Nested{From: tables.FromBuilder, Table: tables.Table{Layout: tables.Headerless(tafla.Uint8), Fields: fields}}, err
}

// readPages reads the pages of a vector, by index and by iterating, and
// fails unless both read the same pages
func readPages(pages layouts.PageVector) (tables.Field, error) {
	byIndex := tables.Vector{}
	for index := range pages.Len() {
		page, err := pages.Get(index)
		if err != nil {
			return nil, err
		}
		read, err := readPage(page)
		if err != nil {
			return nil, err
		}
		byIndex = append(byIndex, read)
	}

	iterated := tables.Vector{}
	for page, err := range pages.All() {
		if err != nil {
			return nil, err
		}
		read, err := readPage(page)
		if err != nil {
			return nil, err
		}
		iterated = append(iterated, read)
	}

	if !tables.EqualFields(byIndex, iterated) {
		return nil, fmt.Errorf("All() reads %+v rather than %+v", iterated, byIndex)
	}

	return byIndex, nil
}

func readBatch(batch layouts.Batch) ([]tables.Field, error) {
	return readEach(nil, []func() (tables.Field, error){
		func() (tables.Field, error) {
			tag, err := batch.Tag()
			return tables.Uint8(tag), err
		},
		func() (tables.Field, error) {
			pages, err := batch.Pages()
			if err != nil {
				return nil, err
			}
			return readPages(pages)
		},
		func() (tables.Field, error) {
			tail, err := batch.Tail()
			return tables.Uint8(tail), err
		},
	})
}

func readSmallBatch(batch layouts.SmallBatch) ([]tables.Field, error) {
	return readEach(nil, []func() (tables.Field, error){
		func() (tables.Field, error) {
			first, err := batch.First()
			if err != nil {
				return nil, err
			}
			page, err := readPage(first)
			return tables.TableField{Nested: page}, err
		},
		func() (tables.Field, error) {
			pages, err := batch.Pages()
			if err != nil {
				return nil, err
			}
			return readPages(pages)
		},
	})
}

// drawn is a message that holds pages, drawn and written: its bytes, or the
// error of writing it, the description of its table, and how to read its
// bytes
type drawn struct {
	written   []byte
	err       error
	described tables.Table
	read      func([]byte) ([]tables.Field, error)
}

// batches are the messages that hold pages, by name
var batches = []struct {
	name string
	draw func(t *rapid.T) drawn
}{
	{"Batch", func(t *rapid.T) drawn {
		fields := drawBatch(t)
		written, err := fields.MarshalBinary()
		return drawn{written, err, describePageBatch(fields), func(bytes []byte) ([]tables.Field, error) {
			return readBatch(layouts.NewBatch(bytes))
		}}
	}},
	{"SmallBatch", func(t *rapid.T) drawn {
		fields := drawSmallBatch(t)
		written, err := fields.MarshalBinary()
		return drawn{written, err, describeSmallBatch(fields), func(bytes []byte) ([]tables.Field, error) {
			return readSmallBatch(layouts.NewSmallBatch(bytes))
		}}
	}},
}

func TestPagesOfTheirOwnOffsetTypeReadBackWhereverTheirBytesLie(t *testing.T) {
	for _, batch := range batches {
		t.Run(batch.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				drawn := batch.draw(t)
				if drawn.err != nil {
					t.Skip("too long for an offset type")
				}
				byteOffset := rapid.IntRange(0, 7).Draw(t, "byteOffset")

				fields, err := drawn.read(tables.AtByteOffset(drawn.written, byteOffset))
				if err != nil || !sameFields(fields, drawn.described.Fields) {
					t.Fatalf("read %+v, %v\nrather than %+v", fields, err, drawn.described.Fields)
				}
			})
		})
	}
}

// TableBuilder writes each page from a builder of uint8 offsets, and fails
// where a page is too long for them, or its parent for its own. The
// generated code fails for the same tables, with the error of the same
// offset type.
func TestPagesOfTheirOwnOffsetTypeAreWrittenAsTableBuilderWritesThemOrFailAsItFails(t *testing.T) {
	for _, batch := range batches {
		t.Run(batch.name, func(t *testing.T) {
			rapid.Check(t, func(t *rapid.T) {
				drawn := batch.draw(t)
				built, buildErr := drawn.described.Bytes()

				var writeError, buildError *tafla.BuildError
				switch {
				case drawn.err == nil && buildErr == nil:
					if !bytes.Equal(drawn.written, built) {
						t.Fatalf("wrote % x\nrather than % x", drawn.written, built)
					}
				case errors.As(drawn.err, &writeError) && errors.As(buildErr, &buildError):
					if writeError.Kind != tafla.TooLong || buildError.Kind != tafla.TooLong || writeError.OffsetType != buildError.OffsetType {
						t.Fatalf("%v rather than %v", drawn.err, buildErr)
					}
				default:
					t.Fatalf("%v rather than %v", drawn.err, buildErr)
				}
			})
		})
	}
}

// labelled returns a page of length bytes: its three offsets, the count of
// its empty array, padded so that its elements would start at 8, and then
// its label, after a count of a byte
func labelled(length int) layouts.PageFields {
	return layouts.PageFields{Label: tafla.Some(strings.Repeat("x", length-9))}
}

// A page's length is limited by its own offset type, uint8, whatever its
// parent's: in a batch of uint16 offsets, pages of 255 bytes each are
// written, and a page of 256 fails, though the batch has room for it
func TestAPageAsLongAsItsUint8OffsetsAddressIsWrittenAndOneAByteLongerFails(t *testing.T) {
	longest := layouts.BatchFields{Tag: 1, Pages: []layouts.PageFields{labelled(255), labelled(255)}, Tail: 2}
	written := must(longest.MarshalBinary())
	if built := must(describePageBatch(longest).Bytes()); !bytes.Equal(written, built) {
		t.Fatalf("wrote % x\nrather than % x", written, built)
	}
	// The size, the offsets, the tag, the count and two ends, the pages and
	// the tail
	if len(written) != 2+3*2+1+3*2+2*255+1 {
		t.Errorf("wrote %d bytes", len(written))
	}
	if read, err := readBatch(layouts.NewBatch(written)); err != nil || !sameFields(read, describePageBatch(longest).Fields) {
		t.Errorf("read %+v, %v", read, err)
	}

	// The sizer names the page's last field, with the length of all its
	// fields, and TableBuilder the label, which makes it too long
	sized := &tafla.BuildError{Kind: tafla.TooLong, Index: 2, Length: 256, OffsetType: tafla.Uint8}
	built := &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 256, OffsetType: tafla.Uint8}
	for at := range 2 {
		tooLong := layouts.BatchFields{Pages: []layouts.PageFields{labelled(255), labelled(255)}}
		tooLong.Pages[at] = labelled(256)

		if _, err := tooLong.MarshalBinary(); !sameError(err, sized) {
			t.Errorf("page %d: %v rather than %v", at, err, sized)
		}
		if _, err := describePageBatch(tooLong).Bytes(); !sameError(err, built) {
			t.Errorf("page %d: built %v rather than %v", at, err, built)
		}

		// Nothing is written into the bytes given
		reused := []byte{0xa5, 0xa5}
		if appended, err := tooLong.AppendBinary(reused[:1]); appended != nil || !sameError(err, sized) || reused[1] != 0xa5 {
			t.Errorf("page %d: appended % x, %v", at, appended, err)
		}
	}
}

// Pages that each fit in their uint8 offsets fail where the table that holds
// them doesn't fit in its own: a page that holds them as its children, and
// a message of uint8 offsets
func TestPagesThatFitFailWhereTheirParentIsTooLongForItsOwnOffsetType(t *testing.T) {
	// The offsets and the empty array take 8 bytes, the vector's count and
	// ends 3, and the children 127 and 117: 255
	fits := layouts.BatchFields{Pages: []layouts.PageFields{
		{Children: tafla.Some([]layouts.PageFields{labelled(127), labelled(117)})},
	}}
	written := must(fits.MarshalBinary())
	if built := must(describePageBatch(fits).Bytes()); !bytes.Equal(written, built) {
		t.Fatalf("wrote % x\nrather than % x", written, built)
	}
	vector := int(binary.LittleEndian.Uint16(written[4:]))
	if start, end := itemRange(written, vector, 2, 0); end-start != 255 {
		t.Errorf("the page is %d bytes", end-start)
	}
	if read, err := readBatch(layouts.NewBatch(written)); err != nil || !sameFields(read, describePageBatch(fits).Fields) {
		t.Errorf("read %+v, %v", read, err)
	}

	// A byte more: the sizer and TableBuilder both find the page too long
	// at its last field, its children
	tooLong := layouts.BatchFields{Pages: []layouts.PageFields{
		{Children: tafla.Some([]layouts.PageFields{labelled(127), labelled(118)})},
	}}
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 2, Length: 256, OffsetType: tafla.Uint8}
	if _, err := tooLong.MarshalBinary(); !sameError(err, expected) {
		t.Errorf("%v rather than %v", err, expected)
	}
	if _, err := describePageBatch(tooLong).Bytes(); !sameError(err, expected) {
		t.Errorf("built %v rather than %v", err, expected)
	}

	// Two offsets, 6 bytes of padding, the first page, the vector's count
	// and end, and the second page: 8 + 124 + 2 + 121 is 255
	small := layouts.SmallBatchFields{First: labelled(124), Pages: []layouts.PageFields{labelled(121)}}
	written = must(small.MarshalBinary())
	if built := must(describeSmallBatch(small).Bytes()); len(written) != 255 || !bytes.Equal(written, built) {
		t.Errorf("wrote %d bytes: % x\nrather than % x", len(written), written, built)
	}

	small.Pages[0] = labelled(122)
	expected = &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 256, OffsetType: tafla.Uint8}
	if _, err := small.MarshalBinary(); !sameError(err, expected) {
		t.Errorf("%v rather than %v", err, expected)
	}
	if _, err := describeSmallBatch(small).Bytes(); !sameError(err, expected) {
		t.Errorf("built %v rather than %v", err, expected)
	}
}

// itemRange returns where item index of the vector at position, whose count
// and ends are width bytes each, starts and ends in bytes
func itemRange(bytes []byte, position, width, index int) (start, end int) {
	slot := func(at int) int {
		if width == 1 {
			return int(bytes[at])
		}
		return int(binary.LittleEndian.Uint16(bytes[at:]))
	}

	start = (slot(position) + 1) * width
	if index > 0 {
		start = slot(position + index*width)
	}

	return position + start, position + slot(position+(index+1)*width)
}

// A page in a batch of uint16 offsets has another offset type than the
// batch, so its reader is bounded by the page's end: a page cut short fails,
// rather than reading the bytes of the page after it. A page in a batch of
// uint8 offsets is read in place, through its end, as any table of its
// parent's offset type.
func TestAPageIsBoundedByItsEndOnlyWhereItsOffsetTypeIsntItsParents(t *testing.T) {
	batch := layouts.BatchFields{Pages: []layouts.PageFields{{Values: []float64{1.5}}, {Values: []float64{-2}}}}
	written := must(batch.MarshalBinary())
	// The first page's end, after the count, is 8 bytes early, at its
	// array's elements
	vector := int(binary.LittleEndian.Uint16(written[4:]))
	binary.LittleEndian.PutUint16(written[vector+2:], binary.LittleEndian.Uint16(written[vector+2:])-8)

	first := must(must(layouts.NewBatch(written).Pages()).Get(0))
	expected := &tafla.DecodeError{Kind: tafla.OutOfRange, Position: 8, ByteLength: 8, Available: 8}
	if _, err := first.Values(); !sameError(err, expected) {
		t.Errorf("a page of another offset type read past its end: %v", err)
	}
	for page, err := range must(layouts.NewBatch(written).Pages()).All() {
		if _, valuesErr := page.Values(); err != nil || !sameError(valuesErr, expected) {
			t.Errorf("a page of another offset type, iterated over, read past its end: %v, %v", err, valuesErr)
		}
		break
	}

	small := layouts.SmallBatchFields{Pages: []layouts.PageFields{{Values: []float64{1.5}}, {Values: []float64{-2}}}}
	written = must(small.MarshalBinary())
	// One count and two ends, of a byte each
	vector = int(written[1])
	written[vector+1] -= 8

	page := must(must(layouts.NewSmallBatch(written).Pages()).Get(0))
	values, err := page.Values()
	if err != nil || values.Len() != 1 || math.Float64bits(values.At(0)) != math.Float64bits(1.5) {
		t.Errorf("a page read in place should read through its end: %v", err)
	}
}

// Whatever the bytes of a page in a batch of uint16 offsets hold, reading
// the page gives the same values, or the same decode error, whatever lies
// after its end: the pages after it, other bytes, or none
func TestACorruptedPageOfAnotherOffsetTypeReadsTheSameWhateverLiesAfterIt(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		fields := drawBatch(t)
		if len(fields.Pages) == 0 {
			t.Skip("no pages")
		}
		written, err := fields.MarshalBinary()
		if err != nil {
			t.Skip("too long for an offset type")
		}

		index := rapid.IntRange(0, len(fields.Pages)-1).Draw(t, "page")
		vector := int(binary.LittleEndian.Uint16(written[4:]))
		start, end := itemRange(written, vector, 2, index)
		tables.CorruptWithin(t, written[start:end])

		read := func(bytes []byte) (tables.Nested, error) {
			page, err := must(layouts.NewBatch(bytes).Pages()).Get(index)
			if err != nil {
				return tables.Nested{}, err
			}
			return readPage(page)
		}
		expected, expectedErr := read(written)

		var decodeError *tafla.DecodeError
		if expectedErr != nil && !errors.As(expectedErr, &decodeError) {
			t.Fatalf("%v rather than a decode error", expectedErr)
		}
		for _, after := range tables.BytesAfter(t, len(written)-end) {
			page, err := read(slices.Concat(written[:end], after))
			if !sameError(err, expectedErr) || err == nil && !tables.EqualFields(tables.Vector{page}, tables.Vector{expected}) {
				t.Fatalf("read %+v, %v\nrather than %+v, %v with % x after the page", page, err, expected, expectedErr, after)
			}
		}
	})
}
