// Command comparison times tafla's codecs and the libraries that it's
// compared with on every workload, interleaved, with an A/A copy of tafla's,
// and writes every round as JSON with -json, which
// typescript/benchmarks/report compares in tables of each call's time, its
// ratio to tafla's and what a call allocates. After them, the nested writes
// time tafla's writes of nested tables in place, as its codec writes them,
// against separate builders. README.md describes the method.
//
//	go run ./cmd/comparison [-run regexp] [-rounds n] [-warmup n] [-sample duration] [-quick] [-json path]
package main

import (
	"bytes"
	"errors"
	"fmt"
	"os"
	"runtime"

	"github.com/snovader/tafla/go/benchmarks/codecs"
	"github.com/snovader/tafla/go/benchmarks/harness"
	"github.com/snovader/tafla/go/benchmarks/itemaccess"
	"github.com/snovader/tafla/go/benchmarks/workloads"
)

// The results of the timed calls, which the loops store so that the
// compiler can't leave the calls out
var (
	sinkBytes    []byte
	sinkErr      error
	sinkRecord   workloads.Record
	sinkDocument workloads.Document
	sinkList     workloads.List
	sinkSeries   workloads.SeriesList
	sinkSample   workloads.Sample
	sinkFloat    float64
)

// benchmark is a row of the report: a workload's operation, and each
// library's variant of it
type benchmark struct {
	name     string
	variants []harness.Variant
}

func main() {
	command := harness.ParseFlags()

	benchmarks, err := benchmarks()
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

	run := command.Start("comparison")
	for _, benchmark := range benchmarks {
		run.Measure(benchmark.name, benchmark.variants)
	}

	if err := run.Finish(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

	keepResults()
}

// keepResults keeps the last results of the timed calls alive to the end
func keepResults() {
	runtime.KeepAlive(sinkBytes)
	runtime.KeepAlive(sinkErr)
	runtime.KeepAlive(sinkRecord)
	runtime.KeepAlive(sinkDocument)
	runtime.KeepAlive(sinkList)
	runtime.KeepAlive(sinkSeries)
	runtime.KeepAlive(sinkSample)
	runtime.KeepAlive(sinkFloat)
}

// benchmarks returns every benchmark, after checking that each codec reads
// back exactly what it wrote, and sums column a to the same bits, and the
// arrays of the series to the sums of their values
func benchmarks() ([]benchmark, error) {
	record := workloads.TheRecord
	list := workloads.NewList(workloads.ListItems)
	series := workloads.NewSeriesList(workloads.ListItems)
	sample := workloads.TheSample

	documents := make([]workloads.Document, len(workloads.DocumentRows))
	for index, rows := range workloads.DocumentRows {
		documents[index] = workloads.NewDocument(rows)
	}

	var all []benchmark
	all = append(all, recordBenchmarks(record)...)
	for _, document := range documents {
		all = append(all, documentBenchmarks(document)...)
	}
	all = append(all, listBenchmarks(list)...)
	all = append(all, narrowListBenchmarks(list)...)
	all = append(all, seriesBenchmarks(series)...)
	all = append(all, structsBenchmarks(list)...)
	all = append(all, sampleBenchmarks(sample)...)

	items, err := itemBenchmarks(list)
	if err != nil {
		return nil, err
	}
	all = append(all, items...)
	all = append(all, nestedWriteBenchmarks(documents, list)...)

	if err := check(record, list, sample); err != nil {
		return nil, err
	}
	if err := checkSeries(series); err != nil {
		return nil, err
	}

	return all, checkNestedWrites(documents, list)
}

func recordBenchmarks(record workloads.Record) []benchmark {
	serialize := benchmark{name: "record: serialize"}
	deserialize := benchmark{name: "record: deserialize"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.RecordCodec)
		if !ok {
			continue
		}
		bytes, _ := codec.SerializeRecord(record)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeRecord(record)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkRecord, sinkErr = codec.DeserializeRecord(bytes)
			}
		}})
	}

	return []benchmark{serialize, deserialize}
}

func documentBenchmarks(document workloads.Document) []benchmark {
	rows := fmt.Sprintf("document of %s rows", harness.Thousands(len(document.A)))
	serialize := benchmark{name: rows + ": serialize"}
	deserialize := benchmark{name: rows + ": deserialize"}
	sum := benchmark{name: rows + ": sum a column per element"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.DocumentCodec)
		if !ok {
			continue
		}
		bytes, _ := codec.SerializeDocument(document)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeDocument(document)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkDocument, sinkErr = codec.DeserializeDocument(bytes)
			}
		}})
		sum.variants = append(sum.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkFloat, sinkErr = codec.SumA(bytes)
			}
		}})
	}

	benchmarks := []benchmark{serialize, deserialize, sum}
	if len(document.A) == reusedRows {
		benchmarks = append(benchmarks, serializeIntoBenchmark(rows, document))
	}

	return benchmarks
}

// reusedRows are the rows of the document that's also written into reused
// bytes, the large one, whose write new bytes slow most
const reusedRows = 100_000

// serializeIntoBenchmark writes the document into bytes that each variant
// keeps between calls, as long as the document that it writes
func serializeIntoBenchmark(rows string, document workloads.Document) benchmark {
	serialize := benchmark{name: rows + ": serialize into reused bytes"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.DocumentIntoCodec)
		if !ok {
			continue
		}
		written, _ := codec.SerializeDocumentInto(document, nil)
		reused := make([]byte, 0, len(written))

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeDocumentInto(document, reused)
			}
		}})
	}

	return serialize
}

func listBenchmarks(list workloads.List) []benchmark {
	name := fmt.Sprintf("vector of %d nested tables", len(list.Items))
	serialize := benchmark{name: name + ": serialize"}
	deserialize := benchmark{name: name + ": deserialize"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.ListCodec)
		if !ok {
			continue
		}
		bytes, _ := codec.SerializeList(list)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeList(list)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkList, sinkErr = codec.DeserializeList(bytes)
			}
		}})
	}

	return []benchmark{serialize, deserialize}
}

// narrowListBenchmarks are the vector of nested tables in tables of narrow
// offsets, which only tafla-gen's code writes
func narrowListBenchmarks(list workloads.List) []benchmark {
	name := fmt.Sprintf("vector of %d nested tables, narrow offsets", len(list.Items))
	serialize := benchmark{name: name + ": serialize"}
	deserialize := benchmark{name: name + ": deserialize"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.NarrowListCodec)
		if !ok {
			continue
		}
		bytes, _ := codec.SerializeNarrowList(list)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeNarrowList(list)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkList, sinkErr = codec.DeserializeNarrowList(bytes)
			}
		}})
	}

	return []benchmark{serialize, deserialize}
}

// seriesVector is one of the two vectors of series, as a codec writes and
// reads it
type seriesVector struct {
	codec             string
	serialize         func(workloads.SeriesList) ([]byte, error)
	deserialize       func([]byte) (workloads.SeriesList, error)
	sumLast, sumEvery func([]byte) (float64, error)
}

// seriesWorkload is a vector of series, by the name of its rows, and how to
// find it in a codec that has it
type seriesWorkload struct {
	name string
	of   func(codec codecs.Codec) (seriesVector, bool)
}

// seriesWorkloads are the vector whose items follow one another, and the
// one that the schema declares aligned
func seriesWorkloads(count int) []seriesWorkload {
	return []seriesWorkload{
		{fmt.Sprintf("vector of %d series", count), unalignedSeries},
		{fmt.Sprintf("vector of %d series, aligned", count), alignedSeries},
	}
}

func unalignedSeries(codec codecs.Codec) (seriesVector, bool) {
	series, ok := codec.(codecs.SeriesCodec)
	if !ok {
		return seriesVector{}, false
	}

	return seriesVector{
		codec:       codec.Name(),
		serialize:   series.SerializeSeries,
		deserialize: series.DeserializeSeries,
		sumLast:     series.SumLastSeries,
		sumEvery:    series.SumEverySeries,
	}, true
}

func alignedSeries(codec codecs.Codec) (seriesVector, bool) {
	series, ok := codec.(codecs.AlignedSeriesCodec)
	if !ok {
		return seriesVector{}, false
	}

	return seriesVector{
		codec:       codec.Name(),
		serialize:   series.SerializeAlignedSeries,
		deserialize: series.DeserializeAlignedSeries,
		sumLast:     series.SumLastAlignedSeries,
		sumEvery:    series.SumEveryAlignedSeries,
	}, true
}

// vectors returns the workload's vector of each codec that has it, which is
// tafla-gen's alone
func (w seriesWorkload) vectors() []seriesVector {
	var vectors []seriesVector
	for _, codec := range codecs.All() {
		if vector, ok := w.of(codec); ok {
			vectors = append(vectors, vector)
		}
	}

	return vectors
}

// seriesBenchmarks are each vector of series, written and read by the codecs
// that have it: every field of every series, then the array of the last
// series, and then the arrays of them all, each summed
func seriesBenchmarks(series workloads.SeriesList) []benchmark {
	var all []benchmark

	for _, workload := range seriesWorkloads(len(series.Series)) {
		serialize := benchmark{name: workload.name + ": serialize"}
		deserialize := benchmark{name: workload.name + ": deserialize"}
		last := benchmark{name: workload.name + ": read the last item's array"}
		every := benchmark{name: workload.name + ": sum every item's array"}

		for _, vector := range workload.vectors() {
			bytes, _ := vector.serialize(series)

			serialize.variants = append(serialize.variants, harness.Variant{Name: vector.codec, Loop: func(n int) {
				for range n {
					sinkBytes, sinkErr = vector.serialize(series)
				}
			}})
			deserialize.variants = append(deserialize.variants, harness.Variant{Name: vector.codec, Loop: func(n int) {
				for range n {
					sinkSeries, sinkErr = vector.deserialize(bytes)
				}
			}})
			last.variants = append(last.variants, harness.Variant{Name: vector.codec, Loop: func(n int) {
				for range n {
					sinkFloat, sinkErr = vector.sumLast(bytes)
				}
			}})
			every.variants = append(every.variants, harness.Variant{Name: vector.codec, Loop: func(n int) {
				for range n {
					sinkFloat, sinkErr = vector.sumEvery(bytes)
				}
			}})
		}

		all = append(all, serialize, deserialize, last, every)
	}

	return all
}

func structsBenchmarks(list workloads.List) []benchmark {
	name := fmt.Sprintf("array of %d structs", len(list.Items))
	serialize := benchmark{name: name + ": serialize"}
	deserialize := benchmark{name: name + ": deserialize"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.StructsCodec)
		if !ok {
			continue
		}
		bytes, _ := codec.SerializeStructs(list)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeStructs(list)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkList, sinkErr = codec.DeserializeStructs(bytes)
			}
		}})
	}

	return []benchmark{serialize, deserialize}
}

func sampleBenchmarks(sample workloads.Sample) []benchmark {
	serialize := benchmark{name: "fixed-size record: serialize"}
	deserialize := benchmark{name: "fixed-size record: deserialize"}

	for _, codec := range codecs.All() {
		codec, ok := codec.(codecs.SampleCodec)
		if !ok {
			continue
		}
		bytes, _ := codec.SerializeSample(sample)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.SerializeSample(sample)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkSample, sinkErr = codec.DeserializeSample(bytes)
			}
		}})
	}

	return []benchmark{serialize, deserialize}
}

// itemBenchmarks are the groups that read tafla's items in each way
func itemBenchmarks(list workloads.List) ([]benchmark, error) {
	tables, err := codecs.Tafla{}.SerializeList(list)
	if err != nil {
		return nil, err
	}
	structs, err := codecs.Tafla{}.SerializeStructs(list)
	if err != nil {
		return nil, err
	}

	tablesName := fmt.Sprintf("vector of %d nested tables", len(list.Items))
	structsName := fmt.Sprintf("array of %d structs", len(list.Items))
	groups := []struct {
		name  string
		bytes []byte
		read  func(itemaccess.Way) func([]byte) (float64, error)
	}{
		{tablesName + ": read the last item", tables, func(way itemaccess.Way) func([]byte) (float64, error) { return way.LastTable }},
		{tablesName + ": sum every item", tables, func(way itemaccess.Way) func([]byte) (float64, error) { return way.EveryTable }},
		{structsName + ": read the last item", structs, func(way itemaccess.Way) func([]byte) (float64, error) { return way.LastStruct }},
		{structsName + ": sum every item", structs, func(way itemaccess.Way) func([]byte) (float64, error) { return way.EveryStruct }},
	}

	var benchmarks []benchmark
	for _, group := range groups {
		benchmark := benchmark{name: group.name}
		for _, way := range itemaccess.Ways() {
			read, bytes := group.read(way), group.bytes
			benchmark.variants = append(benchmark.variants, harness.Variant{Name: way.Name(), Loop: func(n int) {
				for range n {
					sinkFloat, sinkErr = read(bytes)
				}
			}})
		}
		benchmarks = append(benchmarks, benchmark)
	}

	narrow, err := narrowItemBenchmarks(list)

	return append(benchmarks, narrow...), err
}

// narrowItemBenchmarks are the groups that read the items of the vector of
// nested tables in narrow offsets, in the ways that read them: tafla-gen's
func narrowItemBenchmarks(list workloads.List) ([]benchmark, error) {
	bytes, err := codecs.TaflaGen{}.SerializeNarrowList(list)
	if err != nil {
		return nil, err
	}

	name := fmt.Sprintf("vector of %d nested tables, narrow offsets", len(list.Items))
	last := benchmark{name: name + ": read the last item"}
	every := benchmark{name: name + ": sum every item"}

	for _, way := range itemaccess.NarrowWays() {
		last.variants = append(last.variants, harness.Variant{Name: way.Name(), Loop: func(n int) {
			for range n {
				sinkFloat, sinkErr = way.LastNarrowTable(bytes)
			}
		}})
		every.variants = append(every.variants, harness.Variant{Name: way.Name(), Loop: func(n int) {
			for range n {
				sinkFloat, sinkErr = way.EveryNarrowTable(bytes)
			}
		}})
	}

	return []benchmark{last, every}, nil
}

// nestedWriteBenchmarks are the groups that time tafla's writes of nested
// tables, apart from the libraries: in place, as the tafla codec writes
// them, which the others are compared with, and from separate builders, a
// builder for every nested table, which write the same bytes
func nestedWriteBenchmarks(documents []workloads.Document, list workloads.List) []benchmark {
	var benchmarks []benchmark
	for _, document := range documents {
		name := fmt.Sprintf("nested writes: document of %s rows", harness.Thousands(len(document.A)))
		benchmarks = append(benchmarks, benchmark{name: name, variants: []harness.Variant{
			{Name: "in place", Loop: func(n int) {
				for range n {
					sinkBytes, sinkErr = codecs.Tafla{}.SerializeDocument(document)
				}
			}},
			{Name: "separate builders", Loop: func(n int) {
				for range n {
					sinkBytes, sinkErr = codecs.Tafla{}.SerializeDocumentFromBuilders(document)
				}
			}},
		}})
	}

	name := fmt.Sprintf("nested writes: vector of %d nested tables", len(list.Items))
	benchmarks = append(benchmarks, benchmark{name: name, variants: []harness.Variant{
		{Name: "in place", Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codecs.Tafla{}.SerializeList(list)
			}
		}},
		{Name: "separate builders", Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codecs.Tafla{}.SerializeListFromBuilders(list)
			}
		}},
	}})

	return benchmarks
}

// check checks that every codec reads back exactly what it wrote, with
// floats compared by their bits, and sums column a to the same bits, before
// any is timed
func check(record workloads.Record, list workloads.List, sample workloads.Sample) error {
	for _, codec := range codecs.All() {
		if codec, ok := codec.(codecs.RecordCodec); ok {
			if err := roundTrip(codec, "the record", record, codec.SerializeRecord, codec.DeserializeRecord, workloads.Record.Same); err != nil {
				return err
			}
		}
		if codec, ok := codec.(codecs.DocumentCodec); ok {
			for _, rows := range workloads.DocumentRows {
				document := workloads.NewDocument(rows)
				if err := roundTrip(codec, "a document", document, codec.SerializeDocument, codec.DeserializeDocument, workloads.Document.Same); err != nil {
					return err
				}
				bytes, _ := codec.SerializeDocument(document)
				if sum, _ := codec.SumA(bytes); sum != workloads.SumColumn(document.A) {
					return fmt.Errorf("%s sums column a to %v", codec.Name(), sum)
				}
			}
		}
		if codec, ok := codec.(codecs.DocumentIntoCodec); ok {
			if err := checkInto(codec, workloads.NewDocument(reusedRows)); err != nil {
				return err
			}
		}
		if codec, ok := codec.(codecs.ListCodec); ok {
			if err := roundTrip(codec, "the vector", list, codec.SerializeList, codec.DeserializeList, workloads.List.Same); err != nil {
				return err
			}
		}
		if codec, ok := codec.(codecs.NarrowListCodec); ok {
			if err := roundTrip(codec, "the vector in narrow offsets", list, codec.SerializeNarrowList, codec.DeserializeNarrowList, workloads.List.Same); err != nil {
				return err
			}
		}
		if codec, ok := codec.(codecs.StructsCodec); ok {
			if err := roundTrip(codec, "the structs", list, codec.SerializeStructs, codec.DeserializeStructs, workloads.List.Same); err != nil {
				return err
			}
		}
		if codec, ok := codec.(codecs.SampleCodec); ok {
			if err := roundTrip(codec, "the fixed-size record", sample, codec.SerializeSample, codec.DeserializeSample, workloads.Sample.Same); err != nil {
				return err
			}
		}
	}

	return nil
}

// checkSeries checks that each vector of series reads back what was written,
// and that its sums are those of the values written, which are exact, before
// any is timed. The bytes are new, so they're aligned in memory, as the
// aligned vector's arrays then are.
func checkSeries(series workloads.SeriesList) error {
	last := workloads.SumValues(series.Series[len(series.Series)-1].Values)
	every := 0.0
	for _, item := range series.Series {
		every += workloads.SumValues(item.Values)
	}

	for _, workload := range seriesWorkloads(len(series.Series)) {
		for _, vector := range workload.vectors() {
			bytes, err := vector.serialize(series)
			if err != nil {
				return fmt.Errorf("%s can't write the %s: %w", vector.codec, workload.name, err)
			}
			read, err := vector.deserialize(bytes)
			if err != nil || !read.Same(series) {
				return fmt.Errorf("%s doesn't read back the %s: %v", vector.codec, workload.name, err)
			}

			lastSum, lastErr := vector.sumLast(bytes)
			everySum, everyErr := vector.sumEvery(bytes)
			if lastErr != nil || everyErr != nil || lastSum != last || everySum != every {
				return fmt.Errorf("%s sums the %s to %v and %v: %v", vector.codec, workload.name, lastSum, everySum,
					errors.Join(lastErr, everyErr))
			}
		}
	}

	return nil
}

// checkNestedWrites checks that tafla's separate builders write the bytes
// that it writes in place, which read back as the documents and the list,
// with floats compared by their bits, before the nested writes are timed
func checkNestedWrites(documents []workloads.Document, list workloads.List) error {
	tafla := codecs.Tafla{}
	for _, document := range documents {
		err := sameWrites("a document", document, tafla.SerializeDocument, tafla.SerializeDocumentFromBuilders,
			tafla.DeserializeDocument, workloads.Document.Same)
		if err != nil {
			return err
		}
	}

	return sameWrites("the vector", list, tafla.SerializeList, tafla.SerializeListFromBuilders,
		tafla.DeserializeList, workloads.List.Same)
}

// sameWrites checks that two writes of a value write the same bytes, which
// read back as the value
func sameWrites[T any](
	name string,
	value T,
	inPlace, fromBuilders func(T) ([]byte, error),
	deserialize func([]byte) (T, error),
	same func(T, T) bool,
) error {
	expected, err := inPlace(value)
	if err != nil {
		return fmt.Errorf("tafla can't write %s in place: %w", name, err)
	}
	written, err := fromBuilders(value)
	if err != nil {
		return fmt.Errorf("tafla can't write %s from separate builders: %w", name, err)
	}
	if !bytes.Equal(written, expected) {
		return fmt.Errorf("tafla's separate builders don't write the bytes of %s that it writes in place", name)
	}

	read, err := deserialize(written)
	if err != nil || !same(read, value) {
		return fmt.Errorf("tafla doesn't read back %s written from separate builders: %v", name, err)
	}

	return nil
}

// checkInto checks that a codec writes the document into the start of the
// bytes that it's given when they have room, as it writes it into new
// bytes, and reads it back
func checkInto(codec codecs.DocumentIntoCodec, document workloads.Document) error {
	written, err := codec.SerializeDocumentInto(document, nil)
	if err != nil {
		return fmt.Errorf("%s can't write a document into bytes: %w", codec.Name(), err)
	}

	reused := make([]byte, 3, len(written))
	into, err := codec.SerializeDocumentInto(document, reused)
	if err != nil || !bytes.Equal(into, written) || &into[0] != &reused[0] {
		return fmt.Errorf("%s doesn't write a document into the bytes it's given: %v", codec.Name(), err)
	}

	if reader, ok := codec.(codecs.DocumentCodec); ok {
		read, err := reader.DeserializeDocument(into)
		if err != nil || !read.Same(document) {
			return fmt.Errorf("%s doesn't read back a document written into bytes: %v", codec.Name(), err)
		}
	}

	return nil
}

func roundTrip[T any](
	codec codecs.Codec,
	name string,
	value T,
	serialize func(T) ([]byte, error),
	deserialize func([]byte) (T, error),
	same func(T, T) bool,
) error {
	bytes, err := serialize(value)
	if err != nil {
		return fmt.Errorf("%s can't write %s: %w", codec.Name(), name, err)
	}
	read, err := deserialize(bytes)
	if err != nil || !same(read, value) {
		return fmt.Errorf("%s doesn't read back %s: %v", codec.Name(), name, err)
	}

	return nil
}
