// Package workloads holds generic table shapes, with the TypeScript
// comparison's values.
//
// The shapes are sized to bracket how tafla is used: small tables of scalars
// and a string, documents whose header nests a table of numeric columns,
// vectors of small nested tables, vectors of tables that each hold an array,
// arrays of structs, and fixed-size records.
// The values come from a port of the TypeScript comparison's seeded
// generator, so that the languages' numbers compare.
//
// Deserialized values share strings and columns with their bytes where a
// codec reads them in place, and own copies otherwise. Same compares floats
// by their bits, so that a codec reads back exactly what it wrote.
package workloads

import (
	"math"
	"slices"
)

// DocumentRows are the rows of the documents: a small one and a large one.
var DocumentRows = []int{100, 100_000}

// ListItems are the items of the vector of nested tables and of the array of
// structs.
const ListItems = 100

// SeriesValues are the float64s of each series, which make its table 81
// bytes long.
const SeriesValues = 8

// Record is a small table: two float64s, an int64 and a 16-byte string.
//
// Its tags name its fields for MessagePack, as serde names them in Rust.
type Record struct {
	X    float64 `msgpack:"x"`
	Y    float64 `msgpack:"y"`
	ID   int64   `msgpack:"id"`
	Name string  `msgpack:"name"`
}

// Document is a sized, versioned table of two float64s and a string, with a
// nested table of an int64 and three columns of the same length.
type Document struct {
	X    float64   `msgpack:"x"`
	Y    float64   `msgpack:"y"`
	Name string    `msgpack:"name"`
	Base int64     `msgpack:"base"`
	Keys []uint32  `msgpack:"keys"`
	A    []float32 `msgpack:"a"`
	B    []float32 `msgpack:"b"`
}

// Item is a table of a float32 and a nested table of two float32s, First and
// Second, or a struct of the three float32s.
type Item struct {
	Value  float32 `msgpack:"value"`
	First  float32 `msgpack:"first"`
	Second float32 `msgpack:"second"`
}

// List is a table holding a vector of item tables, or an array of item
// structs.
type List struct {
	Items []Item `msgpack:"items"`
}

// Series is a table of an array of float64s and a uint8 after it, which
// makes its length odd.
type Series struct {
	Values []float64
	ID     uint8
}

// SeriesList is a table holding a vector of series tables.
type SeriesList struct {
	Series []Series
}

// Sample is a fixed-size record of a uint32 and two float32s.
type Sample struct {
	Key uint32  `msgpack:"key"`
	A   float32 `msgpack:"a"`
	B   float32 `msgpack:"b"`
}

// TheRecord is the record that every codec writes.
var TheRecord = Record{X: 59.3293, Y: 18.0686, ID: -631_152_000, Name: "tafla-benchmarks"}

// TheSample is the fixed-size record that every codec writes.
var TheSample = Sample{Key: 2_743_826_400, A: 21.75, B: 3.25}

// NewDocument returns the document of rows rows.
func NewDocument(rows int) Document {
	random := NewXorshift(rows)

	// Keys below 2^24 take 4 bytes in protobuf's varints, like the floats
	keys := make([]uint32, rows)
	a := make([]float32, rows)
	b := make([]float32, rows)
	for row := range rows {
		keys[row] = uint32(math.Floor(random.Next() * (1 << 24)))
		a[row] = float32((random.Next() - 0.5) * 100)
		b[row] = float32((random.Next() - 0.5) * 100)
	}

	return Document{
		X:    TheRecord.X,
		Y:    TheRecord.Y,
		Name: TheRecord.Name,
		Base: TheRecord.ID,
		Keys: keys,
		A:    a,
		B:    b,
	}
}

// NewList returns the list of items items.
func NewList(items int) List {
	random := NewXorshift(items)

	// Float32 values, so that every format reads them back exactly. Fields
	// are evaluated in the order they're written, as in JavaScript.
	list := List{Items: make([]Item, items)}
	for index := range list.Items {
		value := float32(random.Next() * 30)
		first := float32(random.Next()*4 - 2)
		second := float32(random.Next() * 50)
		list.Items[index] = Item{Value: value, First: first, Second: second}
	}

	return list
}

// NewSeriesList returns the list of count series, at most 256. Series i has
// the id i and the values (8*i + j) / 4 for j from 0 to 7, which are exact
// in a float64, as are their sums: 79,900 for 100 series, and 1,591 for the
// last of them.
func NewSeriesList(count int) SeriesList {
	list := SeriesList{Series: make([]Series, count)}
	for i := range list.Series {
		values := make([]float64, SeriesValues)
		for j := range values {
			values[j] = float64(SeriesValues*i+j) / 4
		}
		list.Series[i] = Series{Values: values, ID: uint8(i)}
	}

	return list
}

// SumValues returns the sum of values in their order, as every read of a
// series' array sums it.
func SumValues(values []float64) float64 {
	sum := 0.0
	for _, value := range values {
		sum += value
	}

	return sum
}

// SumColumn returns the sum of values in their order, in a float64, as the
// TypeScript comparison adds them to a number. Every codec sums its column
// with it, so that their sums have the same bits.
func SumColumn(values []float32) float64 {
	sum := 0.0
	for _, value := range values {
		sum += float64(value)
	}

	return sum
}

// Xorshift is the TypeScript generator's xorshift, in [0, 1), so that every
// run sees the same values, and every suite that ports a TypeScript suite's
// values sees that suite's. Its state is a uint32, whose bits JavaScript's
// 32-bit shifts keep the same.
type Xorshift struct {
	state uint32
}

// NewXorshift seeds a generator, wrapping the seed to 32 bits, as
// JavaScript's ^ wraps its operands.
func NewXorshift(seed int) *Xorshift {
	return &Xorshift{state: 0x2545_f491 ^ uint32(seed)}
}

// Next returns the generator's next value, its next state over 2^32.
func (x *Xorshift) Next() float64 {
	x.state ^= x.state << 13
	x.state ^= x.state >> 17
	x.state ^= x.state << 5

	return float64(x.state) / 4_294_967_296
}

// Below returns floor(Next() * n), an index below n, as the TypeScript
// suites pick one. The product is exact in a float64 for any n below 2^21,
// so it's computed in integers.
func (x *Xorshift) Below(n int) int {
	x.Next()

	return int(uint64(x.state) * uint64(n) >> 32)
}

// Same reports whether two records are the same, with floats by their bits.
func (r Record) Same(other Record) bool {
	return sameFloat64(r.X, other.X) && sameFloat64(r.Y, other.Y) && r.ID == other.ID && r.Name == other.Name
}

// Same reports whether two documents are the same, with floats by their
// bits.
func (d Document) Same(other Document) bool {
	return sameFloat64(d.X, other.X) && sameFloat64(d.Y, other.Y) && d.Name == other.Name &&
		d.Base == other.Base && slices.Equal(d.Keys, other.Keys) &&
		sameFloat32s(d.A, other.A) && sameFloat32s(d.B, other.B)
}

// Same reports whether two lists are the same, with floats by their bits.
func (l List) Same(other List) bool {
	return slices.EqualFunc(l.Items, other.Items, func(a, b Item) bool {
		return sameFloat32(a.Value, b.Value) && sameFloat32(a.First, b.First) && sameFloat32(a.Second, b.Second)
	})
}

// Same reports whether two lists of series are the same, with floats by
// their bits.
func (l SeriesList) Same(other SeriesList) bool {
	return slices.EqualFunc(l.Series, other.Series, func(a, b Series) bool {
		return a.ID == b.ID && slices.EqualFunc(a.Values, b.Values, sameFloat64)
	})
}

// Same reports whether two samples are the same, with floats by their bits.
func (s Sample) Same(other Sample) bool {
	return s.Key == other.Key && sameFloat32(s.A, other.A) && sameFloat32(s.B, other.B)
}

func sameFloat32(a, b float32) bool {
	return math.Float32bits(a) == math.Float32bits(b)
}

func sameFloat64(a, b float64) bool {
	return math.Float64bits(a) == math.Float64bits(b)
}

func sameFloat32s(a, b []float32) bool {
	return slices.EqualFunc(a, b, sameFloat32)
}
