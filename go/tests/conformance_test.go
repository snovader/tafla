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
	"errors"
	"math"
	"slices"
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
// with a decode error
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
			var decodeError *tafla.DecodeError
			if !errors.As(err, &decodeError) {
				t.Errorf("%s/%d: %v rather than a decode error", invalid.Name, invalid.Field, err)
			}
		}
	})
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
