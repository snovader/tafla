package generated_test

import (
	"bytes"
	"errors"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/generated/layouts"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

// The pages in layouts.tafla have optional fields and a vector of their
// own type, like the tables tested in presence_test.go.
func TestAlignedPages(t *testing.T) {
	page := func(values []float64, label string, children ...layouts.PageFields) layouts.PageFields {
		return layouts.PageFields{Values: values, Label: tafla.Some(label), Children: tafla.Some(children)}
	}
	fields := layouts.BatchFields{
		Tag: 7,
		Pages: []layouts.PageFields{
			page([]float64{1.5}, "a"),
			page(nil, "", page([]float64{-2}, "bc")),
		},
		Tail: 9,
	}
	want := must(os.ReadFile(filepath.Join(tables.Conformance(), "valid", "aligned-pages.bin")))
	for start := range 8 {
		buffer := bytes.Repeat([]byte{0xff}, start+len(want)+1)
		written := must(fields.AppendBinary(buffer[:start]))[start:]
		if !bytes.Equal(written, want) || buffer[len(buffer)-1] != 0xff {
			t.Fatalf("wrote % x at %d, want % x", written, start, want)
		}
		pages := must(layouts.NewBatch(written).Pages())
		inner, ok, err := must(pages.Get(1)).Children()
		if err != nil || !ok || inner.Len() != 1 {
			t.Fatalf("children: %v, %v, %v", inner, ok, err)
		}
		values := must(must(inner.Get(0)).Values())
		if values.Len() != 1 || math.Float64bits(values.At(0)) != math.Float64bits(-2) {
			t.Fatalf("read %v", values.Slice())
		}
	}
}

func TestPageBoundsFollowTheOffsetTypes(t *testing.T) {
	cut := must(os.ReadFile(filepath.Join(tables.Conformance(), "invalid", "aligned-page-cut-short.bin")))
	pages := must(layouts.NewBatch(cut).Pages())
	var decodeError *tafla.DecodeError
	if _, err := must(pages.Get(0)).Values(); !errors.As(err, &decodeError) {
		t.Fatalf("a narrower page read beyond its end: %v", err)
	}

	small := layouts.SmallBatchFields{Pages: []layouts.PageFields{{Values: []float64{1.5}}}}
	written := must(small.MarshalBinary())
	// One count and one end, then eight bytes up to the array elements.
	written[int(written[1])+1] = 2 + 8
	for page, err := range must(layouts.NewSmallBatch(written).Pages()).All() {
		if err != nil || math.Float64bits(must(page.Values()).At(0)) != math.Float64bits(1.5) {
			t.Fatalf("an in-place page should read through its end: %v", err)
		}
	}
}

func TestPageAndBatchLimits(t *testing.T) {
	rapid.Check(t, func(t *rapid.T) {
		// The first page takes eight bytes up to the empty array's elements,
		// then a label with its one-byte length. Only the parent pays for
		// padding between pages.
		n := rapid.IntRange(230, 260).Draw(t, "label length")
		label := strings.Repeat("x", n)
		fields := layouts.BatchFields{Pages: []layouts.PageFields{{Label: tafla.Some(label)}, {}}}
		written, err := fields.MarshalBinary()
		if n+9 > 255 {
			var buildError *tafla.BuildError
			if !errors.As(err, &buildError) || buildError.Kind != tafla.TooLong || buildError.OffsetType != tafla.Uint8 {
				t.Fatalf("page of %d bytes: %v", n+9, err)
			}
			return
		}
		if err != nil || len(written) != 16+(n+9+7)/8*8+8+1 {
			t.Fatalf("page of %d bytes: wrote %d bytes, %v", n+9, len(written), err)
		}
		first := must(must(layouts.NewBatch(written).Pages()).Get(0))
		if read, ok, err := first.Label(); err != nil || !ok || read != label {
			t.Fatalf("label: %q, %v, %v", read, ok, err)
		}
	})
}
