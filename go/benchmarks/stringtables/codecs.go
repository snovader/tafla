package stringtables

import (
	"errors"
	"fmt"

	flatbuffers "github.com/google/flatbuffers/go"
	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/generated/fbs"
	"github.com/snovader/tafla/go/benchmarks/generated/pb"
	gen "github.com/snovader/tafla/go/benchmarks/generated/strings"
	"github.com/vmihailenco/msgpack/v5"
	"google.golang.org/protobuf/proto"
)

// Codec is a library's encoding of a table's 16 strings.
type Codec interface {
	// Name returns the library's name, which names its variants.
	Name() string
	// Serialize writes the strings into new bytes.
	Serialize(strings *Strings) ([]byte, error)
	// Deserialize reads every string, in order, sharing the bytes where the
	// library reads strings in place, and copying them otherwise.
	Deserialize(bytes []byte) (Strings, error)
}

// Codecs are every library, in the order that the report lists them, and
// tafla's codec again, an A/A pair that shows the harness's noise.
func Codecs() []Codec {
	return []Codec{
		Tafla{name: "tafla"},
		TaflaGen{},
		FlatBuffers{},
		Protobuf{},
		VTProtobuf{},
		MessagePack{},
		Tafla{name: "tafla A/A"},
	}
}

// Check checks that a codec reads back exactly the strings of a shape that
// it wrote, in order.
func Check(codec Codec, shape Shape) error {
	bytes, err := codec.Serialize(&shape.Strings)
	if err != nil {
		return fmt.Errorf("%s can't write %s: %w", codec.Name(), shape.Name, err)
	}

	read, err := codec.Deserialize(bytes)
	if err != nil {
		return fmt.Errorf("%s doesn't read back %s: %v", codec.Name(), shape.Name, err)
	}
	if read != shape.Strings {
		return fmt.Errorf("%s reads back other strings than %s", codec.Name(), shape.Name)
	}

	return nil
}

// errCount is the error of a vector, repeated field or array that doesn't
// hold 16 strings
var errCount = errors.New("the strings aren't 16")

// Tafla writes a table of 16 string fields with a TableBuilder, and reads
// each with TableReader.GetString(), finding it with Uint32Offsets(), as the
// comparison's tafla codec reads the record. Its strings share the bytes.
type Tafla struct {
	name string
}

func (t Tafla) Name() string { return t.name }

func (Tafla) Serialize(strings *Strings) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(Count, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	for _, value := range strings {
		if err := builder.SetString(value); err != nil {
			return nil, err
		}
	}

	return builder.Bytes()
}

func (Tafla) Deserialize(bytes []byte) (Strings, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{})
	offsets := reader.Uint32Offsets()

	var strings Strings
	for index := range strings {
		position, err := offsets.RootOffset(index)
		if err != nil {
			return Strings{}, err
		}
		if strings[index], err = reader.GetString(position); err != nil {
			return Strings{}, err
		}
	}

	return strings, nil
}

// TaflaGen writes and reads the same table with the code that tafla-gen
// generates from strings.tafla, in generated/strings. It creates the
// generated fields in each call, as the protobuf codecs create their
// message, and writes them with MarshalBinary(), which counts the table with
// a TableSizer and writes it with a TableWriter into bytes of its exact
// length. It reads the table whole, with the generated Fields(), whose
// strings share the bytes.
type TaflaGen struct{}

func (TaflaGen) Name() string { return "tafla-gen" }

func (TaflaGen) Serialize(s *Strings) ([]byte, error) {
	fields := gen.StringsFields{
		S0: s[0], S1: s[1], S2: s[2], S3: s[3],
		S4: s[4], S5: s[5], S6: s[6], S7: s[7],
		S8: s[8], S9: s[9], S10: s[10], S11: s[11],
		S12: s[12], S13: s[13], S14: s[14], S15: s[15],
	}

	return fields.MarshalBinary()
}

func (TaflaGen) Deserialize(bytes []byte) (Strings, error) {
	f, err := gen.NewStrings(bytes).Fields()
	if err != nil {
		return Strings{}, err
	}

	return Strings{
		f.S0, f.S1, f.S2, f.S3, f.S4, f.S5, f.S6, f.S7,
		f.S8, f.S9, f.S10, f.S11, f.S12, f.S13, f.S14, f.S15,
	}, nil
}

// FlatBuffers writes a vector of strings, with a new Builder, which starts
// empty and doubles as it grows, and the functions that flatc --go generates
// from schemas/strings.fbs, in generated/fbs. A message is the builder's
// bytes from FinishedBytes(), without a copy. It reads each string through
// the vector's accessor, whose bytes it copies into a string, since Go's
// FlatBuffers returns a string's bytes rather than a string. Go's
// FlatBuffers has no verifier, so it reads the bytes unchecked.
type FlatBuffers struct{}

func (FlatBuffers) Name() string { return "flatbuffers" }

func (FlatBuffers) Serialize(strings *Strings) ([]byte, error) {
	builder := flatbuffers.NewBuilder(0)
	var offsets [Count]flatbuffers.UOffsetT
	for index, value := range strings {
		offsets[index] = builder.CreateString(value)
	}

	fbs.StringsStartItemsVector(builder, Count)
	for index := Count - 1; index >= 0; index-- {
		builder.PrependUOffsetT(offsets[index])
	}
	items := builder.EndVector(Count)

	fbs.StringsStart(builder)
	fbs.StringsAddItems(builder, items)
	builder.Finish(fbs.StringsEnd(builder))

	return builder.FinishedBytes(), nil
}

func (FlatBuffers) Deserialize(bytes []byte) (Strings, error) {
	table := fbs.GetRootAsStrings(bytes, 0)
	if table.ItemsLength() != Count {
		return Strings{}, errCount
	}

	var strings Strings
	for index := range strings {
		strings[index] = string(table.Items(index))
	}

	return strings, nil
}

// Protobuf writes a repeated string, in the message that protoc-gen-go
// generates from schemas/strings.proto, in generated/pb, with
// proto.Marshal(), which sizes the bytes first. The message holds a slice of
// the input's strings, without copying them. proto.Unmarshal() copies each
// string, which the codec returns.
type Protobuf struct{}

func (Protobuf) Name() string { return "protobuf" }

func (Protobuf) Serialize(strings *Strings) ([]byte, error) {
	return proto.Marshal(&pb.Strings{Items: strings[:]})
}

func (Protobuf) Deserialize(bytes []byte) (Strings, error) {
	var message pb.Strings
	if err := proto.Unmarshal(bytes, &message); err != nil {
		return Strings{}, err
	}

	return stringsOf(message.Items)
}

// VTProtobuf writes and reads the same message with the MarshalVT() and
// UnmarshalVT() that protoc-gen-go-vtproto generates beside it, which copies
// each string too.
type VTProtobuf struct{}

func (VTProtobuf) Name() string { return "vtprotobuf" }

func (VTProtobuf) Serialize(strings *Strings) ([]byte, error) {
	message := pb.Strings{Items: strings[:]}

	return message.MarshalVT()
}

func (VTProtobuf) Deserialize(bytes []byte) (Strings, error) {
	var message pb.Strings
	if err := message.UnmarshalVT(bytes); err != nil {
		return Strings{}, err
	}

	return stringsOf(message.Items)
}

// stringsOf returns a repeated field's or an array's strings, which must be
// 16
func stringsOf(items []string) (Strings, error) {
	if len(items) != Count {
		return Strings{}, errCount
	}

	return Strings(items), nil
}

// MessagePack packs the strings as an array, with msgpack.Marshal() of a
// slice of them, and unpacks them into a slice with msgpack.Unmarshal(),
// which copies each string. The library packs and unpacks a slice of
// strings directly, and an array of them a string at a time through
// reflection, which took 0.15 µs longer to pack 16 strings. Unpacked into
// an array of 16, it would also leave the strings that the bytes lack
// empty, without an error.
type MessagePack struct{}

func (MessagePack) Name() string { return "msgpack" }

func (MessagePack) Serialize(strings *Strings) ([]byte, error) {
	return msgpack.Marshal(strings[:])
}

func (MessagePack) Deserialize(bytes []byte) (Strings, error) {
	var items []string
	if err := msgpack.Unmarshal(bytes, &items); err != nil {
		return Strings{}, err
	}

	return stringsOf(items)
}
