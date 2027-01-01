package codecs

import (
	"errors"

	gen "github.com/snovader/tafla/go/benchmarks/generated/tafla"
	"github.com/snovader/tafla/go/benchmarks/workloads"
)

// TaflaGen writes and reads tafla's tables with the code that tafla-gen
// generates from workloads.tafla, in generated/tafla. A message's
// MarshalBinary writes it into bytes of its exact length, in one allocation,
// and lays out the fields whose sizes the schema fixes itself, as it lays out
// structs: the record, whose only other field is a string, into the bytes
// that tafla.AppendTable returns, without a sizer and a writer, and the
// others with a TableSizer and a TableWriter, which take the document's
// first scalars together and each of the vector's items whole. It reads the
// record, the document and each of the vector's items whole, with their
// Fields(), which shares strings and columns with the bytes, as tafla's
// readers do.
//
// It takes the workloads' types, as the other codecs do, so it collects the
// generated fields of the vector's items into a slice in each call, as the
// protobuf codecs collect their messages. The getter of the vector returns a
// view, which reads each item when it's asked for, and the codec reads every
// item through its All(), with its Fields(). The getter of the array returns
// a view too, whose Slice() returns the structs in place where the bytes are
// aligned to them in memory, as they are here.
//
// The two vectors of series differ in the schema alone, SeriesList and
// AlignedSeriesList, so each is written and read by the same calls. A
// series' array is read with its getter's Slice(), which returns it in place
// where it's aligned in memory, as every array of the aligned vector is in
// the bytes that MarshalBinary returns, and copies it otherwise, as most
// arrays of the other vector.
type TaflaGen struct{}

var errNoSeries = errors.New("the vector holds no series")

func (TaflaGen) Name() string { return "tafla-gen" }

func (TaflaGen) SerializeRecord(record workloads.Record) ([]byte, error) {
	return gen.RecordFields{X: record.X, Y: record.Y, Id: record.ID, Name: record.Name}.MarshalBinary()
}

func (TaflaGen) DeserializeRecord(bytes []byte) (workloads.Record, error) {
	fields, err := gen.NewRecord(bytes).Fields()
	if err != nil {
		return workloads.Record{}, err
	}

	return workloads.Record{X: fields.X, Y: fields.Y, ID: fields.Id, Name: fields.Name}, nil
}

func (TaflaGen) SerializeDocument(document workloads.Document) ([]byte, error) {
	return documentFields(document).MarshalBinary()
}

// SerializeDocumentInto appends the document to bytes from their start,
// with the generated AppendBinary, which writes it into their capacity when
// it has room, without allocating or zeroing new bytes.
func (TaflaGen) SerializeDocumentInto(document workloads.Document, bytes []byte) ([]byte, error) {
	return documentFields(document).AppendBinary(bytes[:0])
}

// documentFields are the generated fields of a document, which share its
// string and columns
func documentFields(document workloads.Document) gen.DocumentFields {
	return gen.DocumentFields{
		X:    document.X,
		Y:    document.Y,
		Name: document.Name,
		Columns: gen.ColumnsFields{
			Base: document.Base,
			Keys: document.Keys,
			A:    document.A,
			B:    document.B,
		},
	}
}

func (TaflaGen) DeserializeDocument(bytes []byte) (workloads.Document, error) {
	reader, err := gen.NewDocument(bytes)
	if err != nil {
		return workloads.Document{}, err
	}
	fields, err := reader.Fields()
	if err != nil {
		return workloads.Document{}, err
	}

	columns := fields.Columns
	return workloads.Document{
		X:    fields.X,
		Y:    fields.Y,
		Name: fields.Name,
		Base: columns.Base,
		Keys: columns.Keys,
		A:    columns.A,
		B:    columns.B,
	}, nil
}

func (TaflaGen) SumA(bytes []byte) (float64, error) {
	reader, err := gen.NewDocument(bytes)
	if err != nil {
		return 0, err
	}
	columns, err := reader.Columns()
	if err != nil {
		return 0, err
	}
	a, err := columns.A()
	if err != nil {
		return 0, err
	}

	sum := 0.0
	for value := range a.Values() {
		sum += float64(value)
	}

	return sum, nil
}

func (TaflaGen) SerializeList(list workloads.List) ([]byte, error) {
	items := make([]gen.ItemFields, len(list.Items))
	for index, item := range list.Items {
		items[index] = gen.ItemFields{
			Value: item.Value,
			Pair:  gen.PairFields{First: item.First, Second: item.Second},
		}
	}

	return gen.ItemListFields{Items: items}.MarshalBinary()
}

func (TaflaGen) DeserializeList(bytes []byte) (workloads.List, error) {
	items, err := gen.NewItemList(bytes).Items()
	if err != nil {
		return workloads.List{}, err
	}

	list := workloads.List{Items: make([]workloads.Item, 0, items.Len())}
	for item, err := range items.All() {
		if err != nil {
			return workloads.List{}, err
		}
		fields, err := item.Fields()
		if err != nil {
			return workloads.List{}, err
		}
		list.Items = append(list.Items, workloads.Item{
			Value:  fields.Value,
			First:  fields.Pair.First,
			Second: fields.Pair.Second,
		})
	}

	return list, nil
}

// SerializeNarrowList writes the list as SerializeList does, from the
// schema's NarrowItemList: a table of uint16 offsets, whose items and their
// pairs have uint8 offsets.
func (TaflaGen) SerializeNarrowList(list workloads.List) ([]byte, error) {
	items := make([]gen.NarrowItemFields, len(list.Items))
	for index, item := range list.Items {
		items[index] = gen.NarrowItemFields{
			Value: item.Value,
			Pair:  gen.NarrowPairFields{First: item.First, Second: item.Second},
		}
	}

	return gen.NarrowItemListFields{Items: items}.MarshalBinary()
}

func (TaflaGen) DeserializeNarrowList(bytes []byte) (workloads.List, error) {
	items, err := gen.NewNarrowItemList(bytes).Items()
	if err != nil {
		return workloads.List{}, err
	}

	list := workloads.List{Items: make([]workloads.Item, 0, items.Len())}
	for item, err := range items.All() {
		if err != nil {
			return workloads.List{}, err
		}
		fields, err := item.Fields()
		if err != nil {
			return workloads.List{}, err
		}
		list.Items = append(list.Items, workloads.Item{
			Value:  fields.Value,
			First:  fields.Pair.First,
			Second: fields.Pair.Second,
		})
	}

	return list, nil
}

func (TaflaGen) SerializeSeries(list workloads.SeriesList) ([]byte, error) {
	return gen.SeriesListFields{Series: seriesFields(list)}.MarshalBinary()
}

func (TaflaGen) DeserializeSeries(bytes []byte) (workloads.SeriesList, error) {
	series, err := gen.NewSeriesList(bytes).Series()
	if err != nil {
		return workloads.SeriesList{}, err
	}

	return readSeries(series)
}

func (TaflaGen) SumLastSeries(bytes []byte) (float64, error) {
	series, err := gen.NewSeriesList(bytes).Series()
	if err != nil {
		return 0, err
	}

	return sumLastSeries(series)
}

func (TaflaGen) SumEverySeries(bytes []byte) (float64, error) {
	series, err := gen.NewSeriesList(bytes).Series()
	if err != nil {
		return 0, err
	}

	return sumEverySeries(series)
}

func (TaflaGen) SerializeAlignedSeries(list workloads.SeriesList) ([]byte, error) {
	return gen.AlignedSeriesListFields{Series: seriesFields(list)}.MarshalBinary()
}

func (TaflaGen) DeserializeAlignedSeries(bytes []byte) (workloads.SeriesList, error) {
	series, err := gen.NewAlignedSeriesList(bytes).Series()
	if err != nil {
		return workloads.SeriesList{}, err
	}

	return readSeries(series)
}

func (TaflaGen) SumLastAlignedSeries(bytes []byte) (float64, error) {
	series, err := gen.NewAlignedSeriesList(bytes).Series()
	if err != nil {
		return 0, err
	}

	return sumLastSeries(series)
}

func (TaflaGen) SumEveryAlignedSeries(bytes []byte) (float64, error) {
	series, err := gen.NewAlignedSeriesList(bytes).Series()
	if err != nil {
		return 0, err
	}

	return sumEverySeries(series)
}

// seriesFields are the generated fields of the series, which share their
// arrays
func seriesFields(list workloads.SeriesList) []gen.SeriesFields {
	series := make([]gen.SeriesFields, len(list.Series))
	for index, item := range list.Series {
		series[index] = gen.SeriesFields{Values: item.Values, Id: item.ID}
	}

	return series
}

// readSeries reads the array and the id of every series of a vector, each
// through its getter
func readSeries(series gen.SeriesVector) (workloads.SeriesList, error) {
	list := workloads.SeriesList{Series: make([]workloads.Series, 0, series.Len())}
	for item, err := range series.All() {
		if err != nil {
			return workloads.SeriesList{}, err
		}
		values, err := item.Values()
		if err != nil {
			return workloads.SeriesList{}, err
		}
		id, err := item.Id()
		if err != nil {
			return workloads.SeriesList{}, err
		}
		list.Series = append(list.Series, workloads.Series{Values: values.Slice(), ID: id})
	}

	return list, nil
}

// sumLastSeries sums the array of the last series of a vector, which its
// view finds without reading the others
func sumLastSeries(series gen.SeriesVector) (float64, error) {
	if series.Len() == 0 {
		return 0, errNoSeries
	}

	item, err := series.Get(series.Len() - 1)
	if err != nil {
		return 0, err
	}
	values, err := item.Values()
	if err != nil {
		return 0, err
	}

	return workloads.SumValues(values.Slice()), nil
}

// sumEverySeries sums the arrays of every series of a vector, in order
func sumEverySeries(series gen.SeriesVector) (float64, error) {
	sum := 0.0
	for item, err := range series.All() {
		if err != nil {
			return 0, err
		}
		values, err := item.Values()
		if err != nil {
			return 0, err
		}
		sum += workloads.SumValues(values.Slice())
	}

	return sum, nil
}

func (TaflaGen) SerializeStructs(list workloads.List) ([]byte, error) {
	items := make([]gen.Triple, len(list.Items))
	for index, item := range list.Items {
		items[index] = gen.Triple{Value: item.Value, First: item.First, Second: item.Second}
	}

	return gen.TriplesFields{Items: items}.MarshalBinary()
}

func (TaflaGen) DeserializeStructs(bytes []byte) (workloads.List, error) {
	items, err := gen.NewTriples(bytes).Items()
	if err != nil {
		return workloads.List{}, err
	}

	// Each generated Triple converts to a workload item, whose fields are its
	// own
	triples := items.Slice()
	list := workloads.List{Items: make([]workloads.Item, len(triples))}
	for index, triple := range triples {
		list.Items[index] = workloads.Item(triple)
	}

	return list, nil
}

func (TaflaGen) SerializeSample(sample workloads.Sample) ([]byte, error) {
	return gen.Sample{Key: sample.Key, A: sample.A, B: sample.B}.MarshalBinary()
}

// DeserializeSample converts the generated Sample, whose fields are the
// workload's, without checking the error, since ReadSample returns the zero
// Sample with it. That keeps the method within Go's inlining budget, so that
// it inlines into the wrapper that the codec's interface calls, as Binary's
// does, rather than costing a second call.
func (TaflaGen) DeserializeSample(bytes []byte) (workloads.Sample, error) {
	sample, err := gen.ReadSample(bytes)
	return workloads.Sample(sample), err
}
