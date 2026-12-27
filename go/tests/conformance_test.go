package tafla_test

// Reads and rebuilds the tables of tafla's conformance suite, which the
// TypeScript runtime writes, and its cases of presence, which lie apart from
// it: tables with absent fields, whose offsets must be 0, and tables that a
// reader of a later revision reads, whose descriptions give how many fields
// that reader finds missing. See conformance/README.md at the root of the
// repository for the format of their descriptions in cases.json.

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"iter"
	"math"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
)

func loadSuite(t *testing.T) *tables.Suite {
	t.Helper()

	suite, err := tables.LoadSuite()
	if err != nil {
		t.Fatal(err)
	}

	return suite
}

// eachSuite runs test with the conformance suite, and then with its cases of
// presence
func eachSuite(t *testing.T, test func(t *testing.T, suite *tables.Suite)) {
	t.Run("suite", func(t *testing.T) {
		test(t, loadSuite(t))
	})

	t.Run("presence", func(t *testing.T) {
		suite, err := tables.LoadPresenceSuite()
		if err != nil {
			t.Fatal(err)
		}
		test(t, suite)
	})
}

func TestConformanceReadsEveryValidTable(t *testing.T) {
	eachSuite(t, func(t *testing.T, suite *tables.Suite) {
		for _, valid := range suite.Valid {
			read, err := tables.ReadTable(valid.Bytes, valid.Table)
			if err != nil {
				t.Errorf("%s: %v", valid.Name, err)
			} else if !tables.Equal(read, valid.Table) {
				t.Errorf("%s: read %+v\nrather than %+v", valid.Name, read, valid.Table)
			}
		}
	})
}

func TestConformanceRebuildsEveryValidTableByteForByte(t *testing.T) {
	eachSuite(t, func(t *testing.T, suite *tables.Suite) {
		for _, valid := range suite.Valid {
			built, err := valid.Table.Bytes()
			if err != nil {
				t.Errorf("%s: %v", valid.Name, err)
			} else if !bytes.Equal(built, valid.Bytes) {
				t.Errorf("%s: built % x\nrather than % x", valid.Name, built, valid.Bytes)
			}
		}
	})
}

// A TableSizer and a TableWriter, which write each nested table in place, in
// its own offset type, write every valid table whose nested tables have no
// header, which they can't write, byte for byte: with a call for each field,
// and with the fields of fixed size laid out, as generated code writes them
func TestConformanceWritesEveryValidTableWithoutNestedHeadersByteForByte(t *testing.T) {
	eachSuite(t, func(t *testing.T, suite *tables.Suite) {
		written := 0
		for _, valid := range suite.Valid {
			if valid.Table.HasNestedHeaders() {
				continue
			}
			written++

			if wrote, err := valid.Table.Write(); err != nil || !bytes.Equal(wrote, valid.Bytes) {
				t.Errorf("%s: wrote % x, %v\nrather than % x", valid.Name, wrote, err, valid.Bytes)
			}
			if laidOut, err := valid.Table.WriteLaidOut(nil); err != nil || !bytes.Equal(laidOut, valid.Bytes) {
				t.Errorf("%s: laid out % x, %v\nrather than % x", valid.Name, laidOut, err, valid.Bytes)
			}
		}

		if written == 0 {
			t.Error("no table was written")
		}
	})
}

// Reads every equivalent table, whose bytes differ from its valid case's, as
// the valid case's description, header included
func TestConformanceReadsEquivalentTablesAsTheirValidCase(t *testing.T) {
	eachSuite(t, func(t *testing.T, suite *tables.Suite) {
		for _, equivalent := range suite.Equivalent {
			table := suite.TableOf(equivalent.Case)
			read, err := tables.ReadTable(equivalent.Bytes, table)
			if err != nil {
				t.Errorf("%s: %v", equivalent.Name, err)
			} else if !tables.Equal(read, table) {
				t.Errorf("%s: read %+v\nrather than %+v", equivalent.Name, read, table)
			}
		}
	})
}

// Reads the root fields before the invalid case's field, which must hold
// their described values, or be absent, and then the field, which must fail
// with a decode error, and with its error when the case describes one
func TestConformanceReadsInvalidTablesUpToTheFieldThatFails(t *testing.T) {
	eachSuite(t, func(t *testing.T, suite *tables.Suite) {
		for _, invalid := range suite.Invalid {
			table := suite.TableOf(invalid.Case)

			for index, expected := range table.Fields[:invalid.Field] {
				read, err := tables.ReadRootField(invalid.Bytes, table.Layout, index, expected)
				if err != nil || !tables.EqualFields(read, expected) {
					t.Errorf("%s/%d: read %+v, %v rather than %+v", invalid.Name, index, read, err, expected)
				}
			}

			field := table.Fields[invalid.Field]
			_, err := tables.ReadRootField(invalid.Bytes, table.Layout, invalid.Field, field)

			isVector := false
			switch field.(type) {
			case tables.Vector, tables.StringVector:
				isVector = true
			}
			expected := onThisHost(invalid.Error, isVector && table.Layout.OffsetType == tafla.Uint32)

			var decodeError *tafla.DecodeError
			if !errors.As(err, &decodeError) {
				t.Errorf("%s/%d: %v rather than a decode error", invalid.Name, invalid.Field, err)
			} else if expected != nil && *decodeError != *expected {
				t.Errorf("%s/%d: %+v rather than %+v", invalid.Name, invalid.Field, decodeError, expected)
			}
		}
	})
}

// Performs each of the suite's reads of bytes that aren't a table's, which
// must return its value or fail with its error
func TestConformanceReadsReturnTheirValuesOrErrors(t *testing.T) {
	for _, read := range loadSuite(t).Reads {
		value, err := performRead(t, read)
		expected := expectedReadError(read)

		var decodeError *tafla.DecodeError
		switch {
		case expected == nil && err != nil:
			t.Errorf("%s: %v", read.Name, err)
		case expected == nil && !jsonEqual(t, value, read.Value):
			t.Errorf("%s: read %s rather than %s", read.Name, value, read.Value)
		case expected != nil && (!errors.As(err, &decodeError) || *decodeError != *expected):
			t.Errorf("%s: read %s, %v rather than %+v", read.Name, value, err, expected)
		}
	}
}

// expectedReadError returns the error that a read fails with
func expectedReadError(read tables.Read) *tafla.DecodeError {
	isVector := read.Read == "vector" || read.Read == "string[]"
	return onThisHost(read.Error, isVector && read.Layout.OffsetType == tafla.Uint32)
}

// onThisHost returns the error that the suite describes, as this host reads
// it. A vector's ends lie after its count, so on a 64-bit host, a count too
// large for the bytes fails where its ends would lie, with the uint32 count
// times 4 as their length. On a 32-bit host, an int doesn't hold a count
// past the largest int, which fails where the count lies, with the count as
// its length, before the ends are found: a disagreement for SPEC.md to
// settle.
func onThisHost(expected *tafla.DecodeError, vectorOfUint32Offsets bool) *tafla.DecodeError {
	if strconv.IntSize == 64 || !vectorOfUint32Offsets || expected == nil || expected.Kind != tafla.OutOfRange {
		return expected
	}

	count := expected.ByteLength / 4
	if expected.ByteLength%4 != 0 || count <= math.MaxInt || count > math.MaxUint32 {
		return expected
	}
	return &tafla.DecodeError{Kind: tafla.OutOfRange, Position: expected.Position - 4, ByteLength: count, Available: expected.Available}
}

// performRead performs a read, and returns its value as the suite describes
// values
func performRead(t *testing.T, read tables.Read) (json.RawMessage, error) {
	reader := tafla.NewTableReader(read.Bytes, read.Layout.TableLayout())

	switch {
	case read.Read == "field-offset":
		return asJSON(reader.FieldOffset(read.Position, *read.Index))
	case read.Read == "struct":
		return asJSON(asNumbers(reader.GetStruct(read.Position, read.Size)))
	case read.Read == "struct[]":
		return asJSON(asNumbers(reader.GetStructArray(read.Position, read.Size)))
	case read.Read == "vector":
		vector, err := reader.GetVector(read.Position)
		if err != nil || read.Index == nil {
			return asJSON(vector.Len(), err)
		}
		return asJSON(asNumbers(vectorItem(t, vector, *read.Index)))
	case read.Read == "string[]" && read.Index != nil:
		view, err := reader.GetStringVector(read.Position)
		if err != nil {
			return nil, err
		}
		return asJSON(view.Get(*read.Index))
	default:
		return readAsField(t, read)
	}
}

// vectorItem returns item index of a vector, which finding it from its ends,
// in place or not, and iterating to it must all find
func vectorItem(t *testing.T, vector tafla.Vector, index int) ([]byte, error) {
	item, err := vector.Get(index)
	_, inPlaceErr := vector.GetInPlace(index)
	if !sameError(err, inPlaceErr) {
		t.Errorf("Get fails with %v and GetInPlace with %v", err, inPlaceErr)
	}

	for name, items := range map[string]iter.Seq2[[]byte, error]{"Items": vector.Items(), "ItemsInPlace": vector.ItemsInPlace()} {
		position := 0
		for iterated, iteratedErr := range items {
			if position == index && (!bytes.Equal(iterated, item) || !sameError(iteratedErr, err)) {
				t.Errorf("%s finds % x, %v rather than % x, %v", name, iterated, iteratedErr, item, err)
			}
			if iteratedErr != nil || position == index {
				break
			}
			position++
		}
	}

	return item, err
}

// readAsField reads a value of a field's type, as reading a field of a table
// reads it, and returns it as the suite describes it
func readAsField(t *testing.T, read tables.Read) (json.RawMessage, error) {
	// A field of the type, whose value a read that fails doesn't need
	value := read.Value
	if value == nil {
		switch {
		case strings.HasSuffix(read.Read, "[]"):
			value = json.RawMessage("[]")
		case read.Read == "string":
			value = json.RawMessage(`""`)
		default:
			value = json.RawMessage("0")
		}
	}
	field, err := tables.FieldOf(read.Read, value)
	if err != nil {
		t.Fatal(err)
	}

	got, err := tables.ReadField(read.Bytes, read.Layout, read.Position, field)
	if err != nil {
		return nil, err
	}
	if !tables.EqualFields(got, field) {
		t.Errorf("%s: read %+v rather than %+v", read.Name, got, field)
	}

	return value, nil
}

// asNumbers returns bytes as ints, which JSON holds as numbers rather than
// in base64
func asNumbers(bytes []byte, err error) ([]int, error) {
	numbers := make([]int, len(bytes))
	for index, value := range bytes {
		numbers[index] = int(value)
	}

	return numbers, err
}

// asJSON returns a value read as JSON, or the read's error
func asJSON[T int | []int | string](value T, err error) (json.RawMessage, error) {
	if err != nil {
		return nil, err
	}

	// Ints and strings always marshal
	return must(json.Marshal(value)), nil
}

// jsonEqual reports whether two JSON values are the same
func jsonEqual(t *testing.T, a, b json.RawMessage) bool {
	var x, y any
	if json.Unmarshal(a, &x) != nil || json.Unmarshal(b, &y) != nil {
		t.Fatalf("%s or %s isn't JSON", a, b)
	}

	return reflect.DeepEqual(x, y)
}

// Builds each of the suite's rejections, which must fail at its step with
// its error, and its neighbour, which must succeed at that step, and when
// it has a length, finish as that many bytes
func TestConformanceBuildersRejectEachRejectionAndBuildItsNeighbour(t *testing.T) {
	rejections, err := loadSuite(t).Rejections()
	if err != nil {
		t.Fatal(err)
	}

	for _, rejection := range rejections {
		_, err := rejection.Table.BuildTo(rejection.Fails, false)
		var buildError *tafla.BuildError
		if !errors.As(err, &buildError) || *buildError != *rejection.Error {
			t.Errorf("%s: %v rather than %+v", rejection.Name, err, rejection.Error)
		}

		// Only a neighbour without a length, which is past 2 GiB, may be too
		// long for an int
		finish := rejection.NeighbourLength >= 0
		built, err := rejection.Neighbour.BuildTo(rejection.Fails, finish)
		if err != nil && (finish || !tooLongForAnInt(err)) {
			t.Errorf("%s: the neighbour failed with %v", rejection.Name, err)
		} else if finish && len(built) != rejection.NeighbourLength {
			t.Errorf("%s: the neighbour is %d bytes rather than %d", rejection.Name, len(built), rejection.NeighbourLength)
		}
	}
}

// tooLongForAnInt reports whether err rejects a table longer than the
// largest int, which on a 32-bit host is too long for Go's builder, though
// not for its offset type
func tooLongForAnInt(err error) bool {
	var buildError *tafla.BuildError
	return strconv.IntSize == 32 && errors.As(err, &buildError) && buildError.Kind == tafla.TooLong &&
		buildError.Length > math.MaxInt
}

// What a vector of strings adds to the format is how its items are read, so
// the vector of strings that is the first field of string-vectors, built
// alone, holds the bytes of a vector whose items are each string's UTF-8
func TestConformanceVectorOfStringsHoldsAVectorOfEachStringsUTF8(t *testing.T) {
	table := loadSuite(t).TableOf("string-vectors")
	values, ok := table.Fields[0].(tables.StringVector)
	if !ok {
		t.Fatalf("the first field of string-vectors is %+v", table.Fields[0])
	}

	built, err := tables.Table{Layout: table.Layout, Fields: []tables.Field{values}}.Bytes()
	if err != nil {
		t.Fatal(err)
	}
	reader := tafla.NewTableReader(built, table.Layout.TableLayout())
	vector := must(reader.GetVector(must(reader.RootOffset(0))))

	var items []string
	for item, err := range vector.Items() {
		check(t, err)
		items = append(items, string(item))
	}
	if !slices.Equal(items, values) {
		t.Errorf("read the items %q rather than %q", items, values)
	}

	read, err := tables.ReadRootField(built, table.Layout, 0, values)
	if err != nil || !tables.EqualFields(read, values) {
		t.Errorf("read %+v, %v", read, err)
	}
}

// Writes each conversion's value as a float16 field, with the builder and
// the writer, and as an array's element, rounded as Float16FromFloat32
// rounds it, into the conversion's bytes, which read back as the float16
// that they are
func TestConformanceRoundsEveryConversionToItsBytes(t *testing.T) {
	conversions := loadSuite(t).Conversions
	if len(conversions) == 0 {
		t.Fatal("the suite has no conversions")
	}

	for _, conversion := range conversions {
		field := append([]byte{4, 0, 0, 0}, conversion.Bytes...)
		array := append([]byte{4, 0, 0, 0, 1, 0, 0, 0}, conversion.Bytes...)

		builder := must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
		check(t, builder.SetFloat16(conversion.Value))
		if built := must(builder.Bytes()); !bytes.Equal(built, field) {
			t.Errorf("%s: built % x rather than % x", conversion.Name, built, field)
		}

		sizer := must(tafla.NewTableSizer(1, tafla.TableLayout{}))
		sizer.AddFloat16()
		writer := must(sizer.Writer())
		writer.SetFloat16(0, conversion.Value)
		if written := must(writer.Bytes()); !bytes.Equal(written, field) {
			t.Errorf("%s: wrote % x rather than % x", conversion.Name, written, field)
		}

		element := tafla.Float16FromFloat32(conversion.Value)
		builder = must(tafla.NewTableBuilder(1, tafla.TableLayout{}))
		check(t, builder.SetFloat16Array([]tafla.Float16{element}))
		if built := must(builder.Bytes()); !bytes.Equal(built, array) {
			t.Errorf("%s: built the array % x rather than % x", conversion.Name, built, array)
		}

		// The float16 of the bytes, as the model of float16s reads it
		bits := binary.LittleEndian.Uint16(conversion.Bytes)
		expected := float16Value(bits)

		reader := tafla.NewTableReader(field, tafla.TableLayout{})
		read := must(reader.GetFloat16(must(reader.RootOffset(0))))
		reader = tafla.NewTableReader(array, tafla.TableLayout{})
		readElement := must(reader.GetFloat16Array(must(reader.RootOffset(0)))).At(0).Float32()

		for _, value := range []float32{read, readElement} {
			same := math.Float64bits(float64(value)) == math.Float64bits(expected)
			if math.IsNaN(expected) {
				same = math.IsNaN(float64(value)) && math.Signbit(float64(value)) == (bits&0x8000 != 0)
			}
			if !same {
				t.Errorf("%s: read % x as %v rather than %v", conversion.Name, conversion.Bytes, value, expected)
			}
		}
	}
}
