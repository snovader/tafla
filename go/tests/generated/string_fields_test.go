package generated_test

// The code generated from tests/string_fields.tafla: messages that end in
// several required strings, which the generated code lays out in a loop,
// their offsets and counts at the width of each message's offset type.

import (
	"bytes"
	"reflect"
	"strings"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"github.com/snovader/tafla/go/tests/stringfields"
)

// A short label's offsets and counts are a byte each: of 255 bytes, its 4
// offsets, its id, the 3 counts and its strings, whichever of them holds
// them, it's written as TableBuilder writes it and read back, and of 256 it
// fails before it writes a byte, as TableBuilder fails
func TestStringsLaidOutAtUint8OffsetsAreLimitedByThem(t *testing.T) {
	layout := tables.Headerless(tafla.Uint8)
	built := func(fields stringfields.ShortLabelFields) ([]byte, error) {
		return describe(reflect.ValueOf(fields), layout, 0).Bytes()
	}
	holding := func(length, first, second int) stringfields.ShortLabelFields {
		return stringfields.ShortLabelFields{
			Id:   0xfffe,
			Name: strings.Repeat("n", first),
			Text: strings.Repeat("t", second),
			Unit: strings.Repeat("u", length-9-first-second),
		}
	}
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 3, Length: 256, OffsetType: tafla.Uint8}

	for _, lengths := range [][2]int{{0, 0}, {246, 0}, {0, 246}, {100, 100}, {1, 245}} {
		longest := holding(255, lengths[0], lengths[1])
		table := must(built(longest))
		if len(table) != 255 {
			t.Fatalf("the label has %d bytes", len(table))
		}
		writesAsBuilt(t, "a label of 255 bytes", longest, table, stringfields.NewShortLabel(table))

		tooLong := holding(256, lengths[0], lengths[1])
		_, buildErr := built(tooLong)
		failsTooLong(t, "a label of 256 bytes", tooLong, buildErr, expected)
	}
}

// A caption's offsets and counts are two bytes each: of 65,535 bytes, its 2
// offsets, the 2 counts and its strings, it's written as TableBuilder writes
// it and read back, and of 65,536 it fails as TableBuilder fails
func TestStringsLaidOutAtUint16OffsetsAreLimitedByThem(t *testing.T) {
	layout := tables.Headerless(tafla.Uint16)
	built := func(fields stringfields.CaptionFields) ([]byte, error) {
		return describe(reflect.ValueOf(fields), layout, 0).Bytes()
	}
	holding := func(length, title int) stringfields.CaptionFields {
		return stringfields.CaptionFields{Title: strings.Repeat("t", title), Body: strings.Repeat("b", length-8-title)}
	}
	expected := &tafla.BuildError{Kind: tafla.TooLong, Index: 1, Length: 65536, OffsetType: tafla.Uint16}

	for _, title := range []int{0, 255, 256, 65527} {
		longest := holding(65535, title)
		table := must(built(longest))
		if len(table) != 65535 {
			t.Fatalf("the caption has %d bytes", len(table))
		}
		writesAsBuilt(t, "a caption of 65,535 bytes", longest, table, stringfields.NewCaption(table))

		tooLong := holding(65536, title)
		_, buildErr := built(tooLong)
		failsTooLong(t, "a caption of 65,536 bytes", tooLong, buildErr, expected)
	}
}

// Into bytes that aren't zeroed, each message of strings is written as
// TableBuilder writes it, whichever strings are empty
func TestStringsLaidOutAtNarrowOffsetsAreWrittenWhicheverAreEmpty(t *testing.T) {
	texts := []string{"", "a", "h\u00e9llo \U0001f600"}

	for lengths := range 3 * 3 * 3 {
		name, text, unit := texts[lengths%3], texts[lengths/3%3], texts[lengths/9]

		label := stringfields.ShortLabelFields{Id: 0x0102, Name: name, Text: text, Unit: unit}
		built := must(describe(reflect.ValueOf(label), tables.Headerless(tafla.Uint8), 0).Bytes())
		writesAsBuilt(t, "a short label", label, built, stringfields.NewShortLabel(built))

		caption := stringfields.CaptionFields{Title: name, Body: text}
		built = must(describe(reflect.ValueOf(caption), tables.Headerless(tafla.Uint16), 0).Bytes())
		writesAsBuilt(t, "a caption", caption, built, stringfields.NewCaption(built))
	}
}

// The strings are read as they were written, from bytes that the loop wrote
// over others
func TestStringsLaidOutAtNarrowOffsetsOverwriteReusedBytes(t *testing.T) {
	label := stringfields.ShortLabelFields{Id: 7, Name: "name", Text: "", Unit: "m/s"}
	reused := bytes.Repeat([]byte{0xa5}, 64)
	written := must(label.AppendBinary(reused[:3]))

	if !bytes.Equal(written[:3], []byte{0xa5, 0xa5, 0xa5}) {
		t.Fatalf("overwrote the bytes before the label with % x", written[:3])
	}
	read := must(stringfields.NewShortLabel(written[3:]).Fields())
	if read != label {
		t.Fatalf("read %+v", read)
	}
}
