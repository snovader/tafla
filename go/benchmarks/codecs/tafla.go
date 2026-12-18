package codecs

import (
	"encoding/binary"
	"errors"
	"math"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/benchmarks/workloads"
)

// Tafla writes tables with TableBuilder, recording nested tables in place
// among their parent builder's fields with SetTableFunc() and SetVectorFunc().
// The builders write each array in bulk into a table of its exact size. It
// reads the tables with TableReader's getters, with strings and columns in
// place.
type Tafla struct{}

// documentLayout is the document's header: its length and version
var documentLayout = tafla.TableLayout{}.Sized().WithVersion(documentVersion)

const documentVersion = 1

func (Tafla) Name() string { return "tafla" }

func (Tafla) SerializeRecord(record workloads.Record) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(4, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = errors.Join(
		builder.SetFloat64(record.X),
		builder.SetFloat64(record.Y),
		builder.SetInt64(record.ID),
		builder.SetString(record.Name),
	)
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

func (Tafla) DeserializeRecord(bytes []byte) (workloads.Record, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{})
	offsets := reader.Uint32Offsets()
	var record workloads.Record

	position, err := offsets.RootOffset(0)
	if err != nil {
		return workloads.Record{}, err
	}
	if record.X, err = reader.GetFloat64(position); err != nil {
		return workloads.Record{}, err
	}

	if position, err = offsets.RootOffset(1); err != nil {
		return workloads.Record{}, err
	}
	if record.Y, err = reader.GetFloat64(position); err != nil {
		return workloads.Record{}, err
	}

	if position, err = offsets.RootOffset(2); err != nil {
		return workloads.Record{}, err
	}
	if record.ID, err = reader.GetInt64(position); err != nil {
		return workloads.Record{}, err
	}

	if position, err = offsets.RootOffset(3); err != nil {
		return workloads.Record{}, err
	}
	if record.Name, err = reader.GetString(position); err != nil {
		return workloads.Record{}, err
	}

	return record, nil
}

func (Tafla) SerializeDocument(document workloads.Document) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(4, documentLayout)
	if err != nil {
		return nil, err
	}
	err = errors.Join(
		builder.SetFloat64(document.X),
		builder.SetFloat64(document.Y),
		builder.SetString(document.Name),
		builder.SetTableFunc(4, func(columns tafla.Item) error {
			return errors.Join(
				columns.SetInt64(document.Base),
				columns.SetUint32Array(document.Keys),
				columns.SetFloat32Array(document.A),
				columns.SetFloat32Array(document.B),
			)
		}),
	)
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// SerializeDocumentFromBuilders writes the document as SerializeDocument
// does, the same bytes, but from separate builders: its columns from a
// builder of their own, which the document's builder nests with SetTable().
// The comparison's nested writes time it against SerializeDocument.
func (Tafla) SerializeDocumentFromBuilders(document workloads.Document) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(4, documentLayout)
	if err != nil {
		return nil, err
	}
	columns, err := tafla.NewTableBuilder(4, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	err = errors.Join(
		columns.SetInt64(document.Base),
		columns.SetUint32Array(document.Keys),
		columns.SetFloat32Array(document.A),
		columns.SetFloat32Array(document.B),
	)
	if err != nil {
		return nil, err
	}
	err = errors.Join(
		builder.SetFloat64(document.X),
		builder.SetFloat64(document.Y),
		builder.SetString(document.Name),
		builder.SetTable(columns),
	)
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

func (Tafla) DeserializeDocument(bytes []byte) (workloads.Document, error) {
	reader := tafla.NewTableReader(bytes, documentLayout)
	offsets := reader.Uint32Offsets()
	if err := checkVersion(reader); err != nil {
		return workloads.Document{}, err
	}

	var document workloads.Document

	position, err := offsets.RootOffset(0)
	if err != nil {
		return workloads.Document{}, err
	}
	if document.X, err = reader.GetFloat64(position); err != nil {
		return workloads.Document{}, err
	}

	if position, err = offsets.RootOffset(1); err != nil {
		return workloads.Document{}, err
	}
	if document.Y, err = reader.GetFloat64(position); err != nil {
		return workloads.Document{}, err
	}

	if position, err = offsets.RootOffset(2); err != nil {
		return workloads.Document{}, err
	}
	if document.Name, err = reader.GetString(position); err != nil {
		return workloads.Document{}, err
	}

	columns, err := offsets.RootOffset(3)
	if err != nil {
		return workloads.Document{}, err
	}
	if err := readColumns(reader, columns, &document); err != nil {
		return workloads.Document{}, err
	}

	return document, nil
}

// readColumns reads the document's nested table of columns, at columns,
// with each column in place where it's aligned
func readColumns(reader tafla.TableReader, columns int, document *workloads.Document) error {
	offsets := reader.Uint32Offsets()

	position, err := offsets.FieldOffset(columns, 0)
	if err != nil {
		return err
	}
	if document.Base, err = reader.GetInt64(position); err != nil {
		return err
	}

	if position, err = offsets.FieldOffset(columns, 1); err != nil {
		return err
	}
	keys, err := reader.GetUint32Array(position)
	if err != nil {
		return err
	}

	if position, err = offsets.FieldOffset(columns, 2); err != nil {
		return err
	}
	a, err := reader.GetFloat32Array(position)
	if err != nil {
		return err
	}

	if position, err = offsets.FieldOffset(columns, 3); err != nil {
		return err
	}
	b, err := reader.GetFloat32Array(position)
	if err != nil {
		return err
	}

	document.Keys, document.A, document.B = keys.Slice(), a.Slice(), b.Slice()

	return nil
}

func (Tafla) SumA(bytes []byte) (float64, error) {
	reader := tafla.NewTableReader(bytes, documentLayout)
	offsets := reader.Uint32Offsets()
	if err := checkVersion(reader); err != nil {
		return 0, err
	}

	columns, err := offsets.RootOffset(3)
	if err != nil {
		return 0, err
	}
	position, err := offsets.FieldOffset(columns, 2)
	if err != nil {
		return 0, err
	}
	a, err := reader.GetFloat32Array(position)
	if err != nil {
		return 0, err
	}

	sum := 0.0
	for value := range a.Values() {
		sum += float64(value)
	}

	return sum, nil
}

func (Tafla) SerializeList(list workloads.List) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	err = builder.SetVectorFunc(len(list.Items), 2, func(index int, item tafla.Item) error {
		return setListItem(item, list.Items[index])
	})
	if err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// setListItem records an item of the vector, and its pair, in place
func setListItem(table tafla.Item, item workloads.Item) error {
	return errors.Join(
		table.SetFloat32(item.Value),
		table.SetTableFunc(2, func(pair tafla.Item) error {
			return errors.Join(pair.SetFloat32(item.First), pair.SetFloat32(item.Second))
		}),
	)
}

// SerializeListFromBuilders writes the vector of nested tables as
// SerializeList does, the same bytes, but from separate builders: each item
// and its pair from builders of their own, the pair nested in its item with
// SetTable(), and the items, from a slice of their own, in the root with
// SetVector(). The comparison's nested writes time it against SerializeList.
func (Tafla) SerializeListFromBuilders(list workloads.List) ([]byte, error) {
	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	items := make([]tafla.NestedTable, len(list.Items))
	for index, item := range list.Items {
		table, err := listItemBuilder(item)
		if err != nil {
			return nil, err
		}
		items[index] = table
	}
	if err := builder.SetVector(items...); err != nil {
		return nil, err
	}

	return builder.Bytes()
}

// listItemBuilder returns a builder of an item of the vector, which nests a
// builder of its pair
func listItemBuilder(item workloads.Item) (*tafla.TableBuilder, error) {
	table, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	pair, err := tafla.NewTableBuilder(2, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}

	if err := errors.Join(pair.SetFloat32(item.First), pair.SetFloat32(item.Second)); err != nil {
		return nil, err
	}
	if err := errors.Join(table.SetFloat32(item.Value), table.SetTable(pair)); err != nil {
		return nil, err
	}

	return table, nil
}

func (Tafla) DeserializeList(bytes []byte) (workloads.List, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{})
	offsets := reader.Uint32Offsets()
	position, err := offsets.RootOffset(0)
	if err != nil {
		return workloads.List{}, err
	}
	vector, err := reader.GetVector(position)
	if err != nil {
		return workloads.List{}, err
	}

	list := workloads.List{Items: make([]workloads.Item, 0, vector.Len())}
	for item, err := range vector.ItemsInPlace() {
		if err != nil {
			return workloads.List{}, err
		}

		// In place, at its start, with a reader of its parent's offset type
		read, err := readListItem(tafla.NewTableReader(item, tafla.TableLayout{}))
		if err != nil {
			return workloads.List{}, err
		}
		list.Items = append(list.Items, read)
	}

	return list, nil
}

// readListItem reads an item of the vector, whose table starts at 0
func readListItem(reader tafla.TableReader) (workloads.Item, error) {
	offsets := reader.Uint32Offsets()

	var item workloads.Item

	position, err := offsets.FieldOffset(0, 0)
	if err != nil {
		return workloads.Item{}, err
	}
	if item.Value, err = reader.GetFloat32(position); err != nil {
		return workloads.Item{}, err
	}

	pair, err := offsets.FieldOffset(0, 1)
	if err != nil {
		return workloads.Item{}, err
	}

	if position, err = offsets.FieldOffset(pair, 0); err != nil {
		return workloads.Item{}, err
	}
	if item.First, err = reader.GetFloat32(position); err != nil {
		return workloads.Item{}, err
	}

	if position, err = offsets.FieldOffset(pair, 1); err != nil {
		return workloads.Item{}, err
	}
	if item.Second, err = reader.GetFloat32(position); err != nil {
		return workloads.Item{}, err
	}

	return item, nil
}

// tripleSize is the size of a struct of an item's three float32s
const tripleSize = 12

func (Tafla) SerializeStructs(list workloads.List) ([]byte, error) {
	structs := make([]byte, 0, len(list.Items)*tripleSize)
	for _, item := range list.Items {
		structs = binary.LittleEndian.AppendUint32(structs, math.Float32bits(item.Value))
		structs = binary.LittleEndian.AppendUint32(structs, math.Float32bits(item.First))
		structs = binary.LittleEndian.AppendUint32(structs, math.Float32bits(item.Second))
	}

	builder, err := tafla.NewTableBuilder(1, tafla.TableLayout{})
	if err != nil {
		return nil, err
	}
	if err := builder.SetStructArray(structs, tripleSize, tafla.Align4); err != nil {
		return nil, err
	}

	return builder.Bytes()
}

func (Tafla) DeserializeStructs(bytes []byte) (workloads.List, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{})
	offsets := reader.Uint32Offsets()
	position, err := offsets.RootOffset(0)
	if err != nil {
		return workloads.List{}, err
	}
	structs, err := reader.GetStructArray(position, tripleSize)
	if err != nil {
		return workloads.List{}, err
	}

	list := workloads.List{Items: make([]workloads.Item, len(structs)/tripleSize)}
	for index := range list.Items {
		triple := structs[index*tripleSize : (index+1)*tripleSize]
		list.Items[index] = workloads.Item{
			Value:  math.Float32frombits(binary.LittleEndian.Uint32(triple[0:])),
			First:  math.Float32frombits(binary.LittleEndian.Uint32(triple[4:])),
			Second: math.Float32frombits(binary.LittleEndian.Uint32(triple[8:])),
		}
	}

	return list, nil
}

// SerializeSample writes the fixed-size record with encoding/binary, as
// tafla's README recommends, since it has no header or offsets.
func (Tafla) SerializeSample(sample workloads.Sample) ([]byte, error) {
	return Binary{}.SerializeSample(sample)
}

// DeserializeSample reads the fixed-size record with TableReader's getters,
// which check each read's range.
func (Tafla) DeserializeSample(bytes []byte) (workloads.Sample, error) {
	reader := tafla.NewTableReader(bytes, tafla.TableLayout{})
	var sample workloads.Sample

	var err error
	if sample.Key, err = reader.GetUint32(0); err != nil {
		return workloads.Sample{}, err
	}
	if sample.A, err = reader.GetFloat32(4); err != nil {
		return workloads.Sample{}, err
	}
	if sample.B, err = reader.GetFloat32(8); err != nil {
		return workloads.Sample{}, err
	}

	return sample, nil
}

func checkVersion(reader tafla.TableReader) error {
	version, err := reader.Version()
	if err != nil {
		return err
	}
	if version != documentVersion {
		return tafla.NewUnsupportedVersionError(version, documentVersion)
	}

	return nil
}
