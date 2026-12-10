package stringtables_test

// The shapes are the TypeScript suite's strings, and every codec reads back
// exactly what it wrote, which cmd/strings checks again before timing them

import (
	"bytes"
	"fmt"
	"hash/fnv"
	"testing"

	flatbuffers "github.com/google/flatbuffers/go"
	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/generated/fbs"
	"github.com/snovader/tafla/go/benchmarks/generated/pb"
	"github.com/snovader/tafla/go/benchmarks/stringtables"
	"github.com/vmihailenco/msgpack/v5"
	"google.golang.org/protobuf/proto"
)

// Each shape's name, the UTF-8 length of each of its strings, and the FNV-1a
// hash of every string's UTF-8 and a line feed after it, which the
// TypeScript suite's shape() gives, with the seeds of Shapes
var typescript = []struct {
	name   string
	length int
	hash   uint32
}{
	{"empty", 0, 0xddeb9545},
	{"8 chars of ASCII", 8, 0x944e0341},
	{"8 chars, one of 2 bytes", 9, 0xf08fd4ac},
	{"8 chars of 3 bytes", 24, 0x1f51e0e7},
	{"16 chars, two of 2 bytes", 18, 0xdbd066f1},
	{"15 chars, one of 4 bytes", 18, 0x6c90f418},
	{"16 chars of ASCII", 16, 0x5938ef10},
	{"31 chars, last of 2 bytes", 32, 0x6122f083},
	{"32 chars of ASCII", 32, 0xbc01508b},
	{"32 chars of 3 bytes", 96, 0xee897ac6},
	{"33 chars of ASCII", 33, 0x02c2c56d},
	{"33 chars, last of 2 bytes", 34, 0x50dab433},
	{"64 chars of ASCII", 64, 0x099fe1ac},
	{"256 chars of ASCII", 256, 0x2b4aaf62},
	{"255 chars, first of 2 bytes", 256, 0xca6c1c38},
	{"255 chars, last of 2 bytes", 256, 0xc33cc448},
	{"256 chars of 3 bytes", 768, 0x33059e70},
	{"1,024 chars of ASCII", 1024, 0x392cc15b},
}

func TestTheShapesAreTheTypeScriptSuitesStrings(t *testing.T) {
	if len(stringtables.Shapes) != len(typescript) {
		t.Fatalf("%d shapes rather than %d", len(stringtables.Shapes), len(typescript))
	}

	for index, shape := range stringtables.Shapes {
		expected := typescript[index]
		hash := fnv.New32a()
		for _, value := range shape.Strings {
			fmt.Fprintf(hash, "%s\n", value)
			if len(value) != expected.length {
				t.Errorf("%s: a string of %d bytes rather than %d", shape.Name, len(value), expected.length)
			}
		}

		if shape.Name != expected.name || hash.Sum32() != expected.hash {
			t.Errorf("%s hashed to %x, rather than %+v", shape.Name, hash.Sum32(), expected)
		}
	}

	if first := stringtables.Shapes[1].Strings[0]; first != "2I8eEZQc" {
		t.Errorf("the first string of 8 chars of ASCII is %q", first)
	}
}

func TestEveryCodecReadsBackWhatItWrote(t *testing.T) {
	for _, codec := range stringtables.Codecs() {
		for _, shape := range stringtables.Shapes {
			if err := stringtables.Check(codec, shape); err != nil {
				t.Error(err)
			}
		}
	}
}

// tafla-gen's code writes the table that TableBuilder writes
func TestTaflaGenWritesTableBuildersTable(t *testing.T) {
	for _, shape := range stringtables.Shapes {
		built, err := stringtables.Tafla{}.Serialize(&shape.Strings)
		if err != nil {
			t.Fatal(err)
		}
		generated, err := stringtables.TaflaGen{}.Serialize(&shape.Strings)
		if err != nil || !bytes.Equal(generated, built) {
			t.Errorf("%s: wrote %d bytes rather than TableBuilder's %d, %v", shape.Name, len(generated), len(built), err)
		}
	}
}

// Every codec fails, rather than reading 16 strings, from bytes of its
// library's encoding of 15
func TestEveryCodecFailsForFewerStrings(t *testing.T) {
	strings := stringtables.Shapes[1].Strings[:stringtables.Count-1]
	fewer := fewerStrings(t, strings)

	for _, codec := range stringtables.Codecs() {
		if read, err := codec.Deserialize(fewer[codec.Name()]); err == nil {
			t.Errorf("%s read 16 strings: %q", codec.Name(), read)
		}
	}
}

// fewerStrings returns each codec's library's encoding of strings, by the
// codec's name
func fewerStrings(t *testing.T, strings []string) map[string][]byte {
	t.Helper()

	builder, err := tafla.NewTableBuilder(len(strings), tafla.TableLayout{})
	if err != nil {
		t.Fatal(err)
	}
	for _, value := range strings {
		if err := builder.SetString(value); err != nil {
			t.Fatal(err)
		}
	}
	table, err := builder.Bytes()
	if err != nil {
		t.Fatal(err)
	}

	message, err := proto.Marshal(&pb.Strings{Items: strings})
	if err != nil {
		t.Fatal(err)
	}
	packed, err := msgpack.Marshal(strings)
	if err != nil {
		t.Fatal(err)
	}

	return map[string][]byte{
		"tafla":       table,
		"tafla-gen":   table,
		"tafla A/A":   table,
		"flatbuffers": flatBuffersVector(strings),
		"protobuf":    message,
		"vtprotobuf":  message,
		"msgpack":     packed,
	}
}

// flatBuffersVector returns a FlatBuffers table of a vector of strings
func flatBuffersVector(strings []string) []byte {
	builder := flatbuffers.NewBuilder(0)
	offsets := make([]flatbuffers.UOffsetT, len(strings))
	for index, value := range strings {
		offsets[index] = builder.CreateString(value)
	}

	fbs.StringsStartItemsVector(builder, len(offsets))
	for index := len(offsets) - 1; index >= 0; index-- {
		builder.PrependUOffsetT(offsets[index])
	}
	items := builder.EndVector(len(offsets))

	fbs.StringsStart(builder)
	fbs.StringsAddItems(builder, items)
	builder.Finish(fbs.StringsEnd(builder))

	return builder.FinishedBytes()
}
