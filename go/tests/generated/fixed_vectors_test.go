package generated_test

import (
	"bytes"
	"encoding/binary"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/fixedvectors"
	"github.com/snovader/tafla/go/tests/internal/tables"
)

// The 32-, 33-, 128- and 129-byte tables of rust/gen/tests/fixed_vectors.tafla,
// on either side of Go's size limit and of C#'s and Rust's, which each take
// their fields from the start of the same rows. An optional vector can be
// absent, empty, or populated, and holds the rows in the other order than the
// required ones, so that a writer of one vector's items in another's place
// fails.
func TestFixedVectorsWriteTheBuildersBytes(t *testing.T) {
	rows := make([][125]byte, 2)
	for i := range rows[1] {
		rows[1][i] = byte(255 - i)
	}
	reversed := [][125]byte{rows[1], rows[0]}
	optional, required := itemsOf(rows), itemsOf(reversed)

	// The number of items of each optional vector, or -1 where it's absent
	for _, counts := range []struct{ optional32, optional128 int }{{-1, 0}, {0, 2}, {2, -1}} {
		fields := fixedvectors.BatchFields{
			Optional32:  prefix(optional.at32, counts.optional32),
			At32:        required.at32,
			Past32:      required.past32,
			Optional128: prefix(optional.at128, counts.optional128),
			At128:       required.at128,
			Past128:     required.past128,
		}
		want := must(describeBatch(rows, reversed, counts.optional32, counts.optional128).Bytes())
		if got := must(fields.MarshalBinary()); !bytes.Equal(got, want) {
			t.Fatalf("wrote % x, want % x", got, want)
		}
		reused := bytes.Repeat([]byte{0xff}, 1+len(want))
		written := must(fields.AppendBinary(reused[:1]))
		if written[0] != 0xff || !bytes.Equal(written[1:], want) {
			t.Fatalf("appended % x, want a prefix of ff and % x", written, want)
		}

		batch := fixedvectors.NewBatch(written[1:])
		optional32, present32, err := batch.Optional32()
		if err != nil || present32 != (counts.optional32 >= 0) {
			t.Fatalf("read optional32 as present %t, %v, want %t", present32, err, counts.optional32 >= 0)
		}
		checkItems(t, "optional32", optional32, optional.at32[:max(counts.optional32, 0)])
		checkItems(t, "at32", must(batch.At32()), required.at32)
		checkItems(t, "past32", must(batch.Past32()), required.past32)
		optional128, present128, err := batch.Optional128()
		if err != nil || present128 != (counts.optional128 >= 0) {
			t.Fatalf("read optional128 as present %t, %v, want %t", present128, err, counts.optional128 >= 0)
		}
		checkItems(t, "optional128", optional128, optional.at128[:max(counts.optional128, 0)])
		checkItems(t, "at128", must(batch.At128()), required.at128)
		checkItems(t, "past128", must(batch.Past128()), required.past128)
	}
}

// rowItems are the fields of each item type that rows convert to
type rowItems struct {
	at32    []fixedvectors.At32Fields
	past32  []fixedvectors.Past32Fields
	at128   []fixedvectors.At128Fields
	past128 []fixedvectors.Past128ByteItemLimitFields
}

// itemsOf converts each row to the fields of each item type
func itemsOf(rows [][125]byte) rowItems {
	var items rowItems
	for _, row := range rows {
		x, y := binary.LittleEndian.Uint64(row[:]), binary.LittleEndian.Uint64(row[8:])
		items.at32 = append(items.at32, fixedvectors.At32Fields{X: x, Y: y, Z: binary.LittleEndian.Uint32(row[16:])})
		items.past32 = append(items.past32, fixedvectors.Past32Fields{X: x, Y: y, Z: must(fixedvectors.ReadTagged(row[16:]))})
		items.at128 = append(items.at128, fixedvectors.At128Fields{Value: must(fixedvectors.ReadBlock(row[:]))})
		items.past128 = append(items.past128, fixedvectors.Past128ByteItemLimitFields{Value: must(fixedvectors.ReadTaggedBlock(row[:]))})
	}

	return items
}

// prefix returns the first count items, or an absent vector where count is -1
func prefix[T any](items []T, count int) tafla.Optional[[]T] {
	if count < 0 {
		return tafla.Optional[[]T]{}
	}

	return tafla.Some(items[:count])
}

// describeBatch describes the Batch whose required vectors hold a table of
// each of required, and whose optional vectors hold the first optional32 and
// optional128 of optional, or none where either is -1
func describeBatch(optional, required [][125]byte, optional32, optional128 int) tables.Table {
	describe := func(rows [][125]byte, count int, item func(row []byte) tables.Nested) tables.Field {
		if count < 0 {
			return absent
		}
		vector := tables.Vector{}
		for _, row := range rows[:count] {
			vector.Items = append(vector.Items, item(row[:]))
		}
		return vector
	}
	at32 := func(row []byte) tables.Nested {
		x, y := binary.LittleEndian.Uint64(row), binary.LittleEndian.Uint64(row[8:])
		return nested(tables.Uint64(x), tables.Uint64(y), tables.Uint32(binary.LittleEndian.Uint32(row[16:])))
	}
	past32 := func(row []byte) tables.Nested {
		x, y := binary.LittleEndian.Uint64(row), binary.LittleEndian.Uint64(row[8:])
		return nested(tables.Uint64(x), tables.Uint64(y), structOf(row[16:21]))
	}
	at128 := func(row []byte) tables.Nested { return nested(structOf(row[:124])) }
	past128 := func(row []byte) tables.Nested { return nested(structOf(row)) }

	return tables.Table{
		Layout: tables.Headerless(tafla.Uint32),
		Fields: []tables.Field{
			describe(optional, optional32, at32),
			describe(required, len(required), at32),
			describe(required, len(required), past32),
			describe(optional, optional128, at128),
			describe(required, len(required), at128),
			describe(required, len(required), past128),
		},
	}
}

// structOf describes a struct of the bytes
func structOf(bytes []byte) tables.Struct {
	value := tables.Struct{}
	for _, b := range bytes {
		value = append(value, tables.Uint8(b))
	}
	return value
}

type itemVector[T any] interface {
	Len() int
	Get(index int) (T, error)
}

type fieldsReader[F any] interface {
	Fields() (F, error)
}

// checkItems checks that the vector named name reads as the items
func checkItems[V itemVector[T], T fieldsReader[F], F comparable](t *testing.T, name string, view V, items []F) {
	t.Helper()
	if view.Len() != len(items) {
		t.Fatalf("read %d items of %s, want %d", view.Len(), name, len(items))
	}
	for i, item := range items {
		if got := must(must(view.Get(i)).Fields()); got != item {
			t.Fatalf("item %d of %s is %v, want %v", i, name, got, item)
		}
	}
}
