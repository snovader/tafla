package codecs_test

// Every codec reads back exactly what it wrote, with floats compared by
// their bits, and sums column a to the same bits, which the benchmarks check
// again before timing them

import (
	"bytes"
	"math"
	"testing"

	"github.com/snovader/tafla/go/benchmarks/codecs"
	"github.com/snovader/tafla/go/benchmarks/workloads"
)

func TestEveryCodecReadsBackWhatItWrote(t *testing.T) {
	documents := make([]workloads.Document, len(workloads.DocumentRows))
	for index, rows := range workloads.DocumentRows {
		documents[index] = workloads.NewDocument(rows)
	}
	list := workloads.NewList(workloads.ListItems)
	series := workloads.NewSeriesList(workloads.ListItems)

	for _, codec := range codecs.All() {
		t.Run(codec.Name(), func(t *testing.T) {
			if codec, ok := codec.(codecs.RecordCodec); ok {
				check(t, "record", workloads.TheRecord, codec.SerializeRecord, codec.DeserializeRecord, workloads.Record.Same)
			}

			if codec, ok := codec.(codecs.DocumentCodec); ok {
				for _, document := range documents {
					check(t, "document", document, codec.SerializeDocument, codec.DeserializeDocument, workloads.Document.Same)

					bytes, err := codec.SerializeDocument(document)
					if err != nil {
						t.Fatal(err)
					}
					sum, err := codec.SumA(bytes)
					if expected := workloads.SumColumn(document.A); err != nil || math.Float64bits(sum) != math.Float64bits(expected) {
						t.Errorf("summed column a to %v, %v rather than %v", sum, err, expected)
					}
				}
			}

			if codec, ok := codec.(codecs.DocumentIntoCodec); ok {
				for _, document := range documents {
					checkInto(t, codec, document)
				}
			}

			if codec, ok := codec.(codecs.ListCodec); ok {
				check(t, "vector of nested tables", list, codec.SerializeList, codec.DeserializeList, workloads.List.Same)
			}

			if codec, ok := codec.(codecs.NarrowListCodec); ok {
				check(t, "vector of nested tables, narrow offsets", list,
					codec.SerializeNarrowList, codec.DeserializeNarrowList, workloads.List.Same)
			}

			if codec, ok := codec.(codecs.SeriesCodec); ok {
				check(t, "vector of series", series, codec.SerializeSeries, codec.DeserializeSeries, workloads.SeriesList.Same)
				checkSeriesSums(t, "vector of series", series, codec.SerializeSeries, codec.SumLastSeries, codec.SumEverySeries)
			}

			if codec, ok := codec.(codecs.AlignedSeriesCodec); ok {
				check(t, "vector of series, aligned", series,
					codec.SerializeAlignedSeries, codec.DeserializeAlignedSeries, workloads.SeriesList.Same)
				checkSeriesSums(t, "vector of series, aligned", series,
					codec.SerializeAlignedSeries, codec.SumLastAlignedSeries, codec.SumEveryAlignedSeries)
			}

			if codec, ok := codec.(codecs.StructsCodec); ok {
				check(t, "array of structs", list, codec.SerializeStructs, codec.DeserializeStructs, workloads.List.Same)
			}

			if codec, ok := codec.(codecs.SampleCodec); ok {
				check(t, "fixed-size record", workloads.TheSample, codec.SerializeSample, codec.DeserializeSample, workloads.Sample.Same)
			}
		})
	}
}

func TestSeparateBuildersWriteTheBytesWrittenInPlace(t *testing.T) {
	tafla := codecs.Tafla{}

	for _, rows := range workloads.DocumentRows {
		document := workloads.NewDocument(rows)
		checkSameWrites(t, "document", document, tafla.SerializeDocument, tafla.SerializeDocumentFromBuilders,
			tafla.DeserializeDocument, workloads.Document.Same)
	}

	list := workloads.NewList(workloads.ListItems)
	checkSameWrites(t, "vector of nested tables", list, tafla.SerializeList, tafla.SerializeListFromBuilders,
		tafla.DeserializeList, workloads.List.Same)
}

// checkSameWrites checks that a value's separate builders write the bytes
// that it's written in place, every one, which read back as the value
func checkSameWrites[T any](
	t *testing.T,
	name string,
	value T,
	inPlace, fromBuilders func(T) ([]byte, error),
	deserialize func([]byte) (T, error),
	same func(T, T) bool,
) {
	t.Helper()

	expected, err := inPlace(value)
	if err != nil {
		t.Fatalf("%s in place: %v", name, err)
	}
	written, err := fromBuilders(value)
	if err != nil {
		t.Fatalf("%s from separate builders: %v", name, err)
	}
	if !bytes.Equal(written, expected) {
		differs := 0
		for differs < min(len(written), len(expected)) && written[differs] == expected[differs] {
			differs++
		}
		t.Errorf("%s: separate builders wrote %d bytes, which differ from byte %d of the %d written in place",
			name, len(written), differs, len(expected))
	}

	check(t, name+" from separate builders", value, fromBuilders, deserialize, same)
}

// checkInto checks that a codec writes the document into the start of the
// bytes it's given, into their capacity when it has room and into new bytes
// otherwise, as it writes it into new bytes, and reads it back
func checkInto(t *testing.T, codec codecs.DocumentIntoCodec, document workloads.Document) {
	t.Helper()

	written, err := codec.SerializeDocumentInto(document, nil)
	if err != nil {
		t.Fatal(err)
	}

	for _, room := range []int{len(written) - 1, len(written), len(written) + 8} {
		reused := make([]byte, 5, room)
		into, err := codec.SerializeDocumentInto(document, reused)
		if err != nil || !bytes.Equal(into, written) {
			t.Fatalf("wrote % x, %v into bytes of %d", into[:min(len(into), 16)], err, room)
		}
		if inPlace := &into[0] == &reused[0]; inPlace != (room >= len(written)) {
			t.Errorf("wrote into the bytes of %d: %v, for %d", room, inPlace, len(written))
		}
	}

	if reader, ok := codec.(codecs.DocumentCodec); ok {
		check(t, "document written into bytes", document, func(document workloads.Document) ([]byte, error) {
			return codec.SerializeDocumentInto(document, make([]byte, 0, len(written)))
		}, reader.DeserializeDocument, workloads.Document.Same)
	}
}

// The unaligned vector's 100 items of 81 bytes follow its count and ends,
// and the aligned one's are each padded to 88 but the last, after 4 bytes
// that bring the first to a multiple of 8
func TestTaflaGenWritesTheVectorsOfSeriesInTheirSizes(t *testing.T) {
	series := workloads.NewSeriesList(workloads.ListItems)

	unaligned, err := codecs.TaflaGen{}.SerializeSeries(series)
	if err != nil || len(unaligned) != 8508 {
		t.Errorf("wrote the vector of series in %d bytes, %v", len(unaligned), err)
	}
	aligned, err := codecs.TaflaGen{}.SerializeAlignedSeries(series)
	if err != nil || len(aligned) != 9201 {
		t.Errorf("wrote the aligned vector of series in %d bytes, %v", len(aligned), err)
	}
}

// checkSeriesSums checks that a codec sums the last series' array, and
// every series', to the sums of the values written, which are exact
func checkSeriesSums(
	t *testing.T,
	name string,
	series workloads.SeriesList,
	serialize func(workloads.SeriesList) ([]byte, error),
	sumLast, sumEvery func([]byte) (float64, error),
) {
	t.Helper()

	bytes, err := serialize(series)
	if err != nil {
		t.Fatalf("%s: %v", name, err)
	}

	last := workloads.SumValues(series.Series[len(series.Series)-1].Values)
	every := 0.0
	for _, item := range series.Series {
		every += workloads.SumValues(item.Values)
	}

	if sum, err := sumLast(bytes); err != nil || math.Float64bits(sum) != math.Float64bits(last) {
		t.Errorf("%s: summed the last item's array to %v, %v rather than %v", name, sum, err, last)
	}
	if sum, err := sumEvery(bytes); err != nil || math.Float64bits(sum) != math.Float64bits(every) {
		t.Errorf("%s: summed every item's array to %v, %v rather than %v", name, sum, err, every)
	}
}

func check[T any](
	t *testing.T,
	name string,
	value T,
	serialize func(T) ([]byte, error),
	deserialize func([]byte) (T, error),
	same func(T, T) bool,
) {
	t.Helper()

	bytes, err := serialize(value)
	if err != nil {
		t.Fatalf("%s: %v", name, err)
	}

	read, err := deserialize(bytes)
	if err != nil || !same(read, value) {
		t.Errorf("%s: read back %+v, %v", name, read, err)
	}
}
