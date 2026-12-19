package generated_test

import (
	"bytes"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"github.com/snovader/tafla/go/tests/vectors"
)

// The 32- and 33-byte tables of tests/vectors.tafla, on either side of
// the size limit. An optional vector can be absent, empty, or populated.
func TestFixedVectorsWriteTheBuildersBytes(t *testing.T) {
	small := []vectors.SmallFields{{}, {X: 11, Y: 22, Z: 33}}
	large := []vectors.LargeFields{{}, {X: 44, Y: 55, Z: vectors.Tagged{Value: 66, Tag: 255}}}
	describe := func(items []vectors.SmallFields) tables.Field {
		vector := tables.Vector{}
		for _, item := range items {
			vector = append(vector, nested(tables.Uint64(item.X), tables.Uint64(item.Y), tables.Uint32(item.Z)))
		}
		return vector
	}
	wide := tables.Vector{}
	for _, item := range large {
		tag := tables.Struct{tables.Uint32(item.Z.Value), tables.Uint8(item.Z.Tag)}
		wide = append(wide, nested(tables.Uint64(item.X), tables.Uint64(item.Y), tag))
	}

	for _, optional := range []tafla.Optional[[]vectors.SmallFields]{{}, tafla.Some(small[:0]), tafla.Some(small)} {
		fields := vectors.BatchFields{Small: optional, Large: large}
		table := tables.Table{
			Layout: tables.Headerless(tafla.Uint32),
			Fields: []tables.Field{describeOptional(optional, describe), wide},
		}
		want := must(table.Bytes())
		if got := must(fields.MarshalBinary()); !bytes.Equal(got, want) {
			t.Fatalf("wrote % x, want % x", got, want)
		}
		reused := bytes.Repeat([]byte{0xff}, 1+len(want))
		written := must(fields.AppendBinary(reused[:1]))
		if written[0] != 0xff || !bytes.Equal(written[1:], want) {
			t.Fatalf("appended % x, want a prefix of ff and % x", written, want)
		}

		batch := vectors.NewBatch(written[1:])
		items, present := optional.Get()
		view, ok, err := batch.Small()
		if err != nil || ok != present || view.Len() != len(items) {
			t.Fatalf("read %d small items, present %t, %v, want %d, present %t", view.Len(), ok, err, len(items), present)
		}
		for i, item := range items {
			if got := must(must(view.Get(i)).Fields()); got != item {
				t.Fatalf("small item %d is %v, want %v", i, got, item)
			}
		}

		other := must(batch.Large())
		if other.Len() != len(large) {
			t.Fatalf("read %d large items, want %d", other.Len(), len(large))
		}
		for i, item := range large {
			if got := must(must(other.Get(i)).Fields()); got != item {
				t.Fatalf("large item %d is %v, want %v", i, got, item)
			}
		}
	}
}
