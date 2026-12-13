package tables

import (
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"strings"

	tafla "github.com/snovader/tafla/go"
)

// Rejection is a table that a builder rejects at Fails with Error, beside
// Neighbour, the nearest table that it builds, which every rejection has,
// and which is built up to the same step and, with a NeighbourLength of 0 or
// more, finished into that many bytes. See conformance/README.md at the root of the repository.
type Rejection struct {
	Name            string
	Table           RejectionTable
	Fails           BuildStep
	Error           *tafla.BuildError
	Neighbour       RejectionTable
	NeighbourLength int
}

// BuildStep is where building a table fails: making its builder, setting its
// field at Field, or finishing it.
type BuildStep struct {
	At    string `json:"at"`
	Field int    `json:"field"`
}

// RejectionTable is a table of a rejection, whose builder is made for Count
// fields, which may be more or fewer than it sets.
type RejectionTable struct {
	Layout  Layout
	Version uint32
	Count   int
	Fields  []RejectionField
}

// RejectionField is a field of a rejection: a Field, or one of the fields
// that only rejections describe, StructArrayBytes, RejectionNested,
// RejectionVector and RepeatedVector.
type RejectionField any

type (
	// StructArrayBytes is an array of structs of Size bytes, as their
	// bytes.
	StructArrayBytes struct {
		Bytes     []byte
		Size      int
		Alignment tafla.Alignment
	}
	RejectionNested struct {
		From      Source
		Table     RejectionTable
		Alignment tafla.Alignment
	}
	RejectionVector []RejectionNested
	// RepeatedVector is a vector of Count copies of one item, nested from
	// one builder or one table's bytes, so that a vector of large items
	// takes no more memory than one.
	RepeatedVector struct {
		Item  RejectionNested
		Count int
	}
)

type jsonRejection struct {
	Name      string             `json:"name"`
	Table     jsonRejectionTable `json:"table"`
	Fails     BuildStep          `json:"fails"`
	Error     jsonBuildError     `json:"error"`
	Neighbour *struct {
		Table  jsonRejectionTable `json:"table"`
		Length *int               `json:"length"`
	} `json:"neighbour"`
}

type jsonRejectionTable struct {
	Layout  jsonLayout           `json:"layout"`
	Version uint32               `json:"version"`
	Count   *int                 `json:"count"`
	Fields  []jsonRejectionField `json:"fields"`
}

type jsonRejectionField struct {
	jsonField
	// The size of each struct and the bytes of an array of structs
	Size  *int   `json:"size"`
	Bytes []byte `json:"bytes"`
	// A nested table of a rejection, which jsonField.Table can't hold
	RejectionTable *jsonRejectionTable `json:"table"`
}

// jsonFill is `length` copies of `fill`
type jsonFill struct {
	Fill   json.RawMessage `json:"fill"`
	Length int             `json:"length"`
}

type jsonBuildError struct {
	Kind       string     `json:"kind"`
	Version    uint32     `json:"version"`
	OffsetType offsetType `json:"offsetType"`
	Fields     int        `json:"fields"`
	Set        int        `json:"set"`
	Index      int        `json:"index"`
	Length     uint64     `json:"length"`
	Size       int        `json:"size"`
}

func (r jsonRejection) rejection() (Rejection, error) {
	table, err := r.Table.table()
	if err != nil {
		return Rejection{}, err
	}
	buildError, err := r.Error.buildError()
	if err != nil {
		return Rejection{}, err
	}

	if r.Neighbour == nil {
		return Rejection{}, errors.New("the rejection has no neighbour")
	}
	neighbour, err := r.Neighbour.Table.table()
	if err != nil {
		return Rejection{}, err
	}

	rejection := Rejection{
		Name: r.Name, Table: table, Fails: r.Fails, Error: buildError,
		Neighbour: neighbour, NeighbourLength: -1,
	}
	if r.Neighbour.Length != nil {
		rejection.NeighbourLength = *r.Neighbour.Length
	}

	return rejection, nil
}

func (e jsonBuildError) buildError() (*tafla.BuildError, error) {
	kinds := map[string]tafla.BuildErrorKind{
		"version-too-large": tafla.VersionTooLarge, "header-too-long": tafla.HeaderTooLong,
		"too-many-fields": tafla.TooManyFields, "too-long": tafla.TooLong, "incomplete": tafla.Incomplete,
		"not-whole-structs": tafla.NotWholeStructs,
	}
	kind, ok := kinds[e.Kind]
	if !ok {
		return nil, fmt.Errorf("unknown kind of build error %s", e.Kind)
	}

	return &tafla.BuildError{
		Kind: kind, OffsetType: tafla.OffsetType(e.OffsetType), Version: e.Version, Fields: e.Fields,
		Set: e.Set, Index: e.Index, Length: e.Length, Size: e.Size,
	}, nil
}

func (t jsonRejectionTable) table() (RejectionTable, error) {
	table := RejectionTable{Layout: t.Layout.layout(), Version: t.Version, Count: len(t.Fields)}
	if t.Count != nil {
		table.Count = *t.Count
	}

	for _, described := range t.Fields {
		field, err := described.field()
		if err != nil {
			return RejectionTable{}, err
		}
		table.Fields = append(table.Fields, field)
	}

	return table, nil
}

func (f jsonRejectionField) field() (RejectionField, error) {
	switch {
	case f.Type == "struct[]" && f.Size != nil:
		return StructArrayBytes{Bytes: f.Bytes, Size: *f.Size, Alignment: tafla.Alignment(*f.Alignment)}, nil
	case f.Type == "table":
		return nestedRejectionOf(f.From, f.RejectionTable, f.Alignment)
	case f.Type == "vector":
		return vectorRejectionOf(f.Items)
	case f.Type == "string[]":
		return stringsOf(f.Value)
	case isFill(f.Value):
		return arrayFillOf(f.Type, f.Value)
	default:
		return f.jsonField.field()
	}
}

func nestedRejectionOf(from string, table *jsonRejectionTable, alignment *int) (RejectionNested, error) {
	source, err := sourceOf(from)
	if err != nil {
		return RejectionNested{}, err
	}
	nested, err := table.table()
	if err != nil {
		return RejectionNested{}, err
	}

	rejection := RejectionNested{From: source, Table: nested}
	if alignment != nil {
		rejection.Alignment = tafla.Alignment(*alignment)
	}

	return rejection, nil
}

type jsonRejectionItem struct {
	From  string             `json:"from"`
	Table jsonRejectionTable `json:"table"`
}

// vectorRejectionOf returns a vector of the items, or of copies of an item
func vectorRejectionOf(items json.RawMessage) (RejectionField, error) {
	if isFill(items) {
		var fill jsonFill
		var item jsonRejectionItem
		if err := json.Unmarshal(items, &fill); err != nil {
			return nil, err
		}
		if err := json.Unmarshal(fill.Fill, &item); err != nil {
			return nil, err
		}

		nested, err := nestedRejectionOf(item.From, &item.Table, nil)
		return RepeatedVector{Item: nested, Count: fill.Length}, err
	}

	var described []jsonRejectionItem
	if err := json.Unmarshal(items, &described); err != nil {
		return nil, err
	}
	vector := make(RejectionVector, 0, len(described))
	for _, item := range described {
		nested, err := nestedRejectionOf(item.From, &item.Table, nil)
		if err != nil {
			return nil, err
		}
		vector = append(vector, nested)
	}

	return vector, nil
}

// stringsOf returns a vector of strings, each a string or a character
// repeated
func stringsOf(value json.RawMessage) (Field, error) {
	values, err := elements(value, func(described json.RawMessage) (string, error) {
		if !isFill(described) {
			var value string
			err := json.Unmarshal(described, &value)
			return value, err
		}

		var fill jsonFill
		var character string
		if err := json.Unmarshal(described, &fill); err != nil {
			return "", err
		}
		err := json.Unmarshal(fill.Fill, &character)
		return strings.Repeat(character, fill.Length), err
	})

	return StringVector(values), err
}

// arrayFillOf returns an array of copies of one element
func arrayFillOf(typeName string, value json.RawMessage) (Field, error) {
	var fill jsonFill
	if err := json.Unmarshal(value, &fill); err != nil {
		return nil, err
	}

	one, err := FieldOf(typeName, json.RawMessage("["+string(fill.Fill)+"]"))
	if err != nil {
		return nil, err
	}

	switch array := one.(type) {
	case Int8Array:
		return slices.Repeat(array, fill.Length), nil
	case Uint8Array:
		return slices.Repeat(array, fill.Length), nil
	case Int16Array:
		return slices.Repeat(array, fill.Length), nil
	case Uint16Array:
		return slices.Repeat(array, fill.Length), nil
	case Int32Array:
		return slices.Repeat(array, fill.Length), nil
	case Uint32Array:
		return slices.Repeat(array, fill.Length), nil
	case Int64Array:
		return slices.Repeat(array, fill.Length), nil
	case Uint64Array:
		return slices.Repeat(array, fill.Length), nil
	case Float16Array:
		return slices.Repeat(array, fill.Length), nil
	case Float32Array:
		return slices.Repeat(array, fill.Length), nil
	case Float64Array:
		return slices.Repeat(array, fill.Length), nil
	case BoolArray:
		return slices.Repeat(array, fill.Length), nil
	default:
		return nil, fmt.Errorf("%s isn't an array to fill", typeName)
	}
}

// isFill reports whether a value is a fill: an object, rather than the array
// or string that it stands for
func isFill(value json.RawMessage) bool {
	return len(value) > 0 && value[0] == '{'
}

// BuildTo builds the table up to step, which it returns the error of, after
// checking that every step before it succeeds: a step before it that fails
// returns an error that isn't a build error, so that it can't pass for the
// step's. A table of fewer fields than a field step's index sets them all.
// With finish, a step that succeeds is followed by the rest, and the table's
// bytes are returned.
func (t RejectionTable) BuildTo(step BuildStep, finish bool) ([]byte, error) {
	if step.At != "constructor" && step.At != "field" && step.At != "finish" {
		return nil, fmt.Errorf("%q isn't a step", step.At)
	}

	builder, err := tafla.NewTableBuilder(t.Count, t.tableLayout())
	if step.At == "constructor" && (err != nil || !finish) {
		return nil, err
	}
	if err != nil {
		return nil, fmt.Errorf("the constructor failed before %+v: %v", step, err)
	}

	before := len(t.Fields)
	if step.At == "field" {
		before = min(step.Field, len(t.Fields))
	}
	for index, field := range t.Fields[:before] {
		if err := setRejection(builder, field); err != nil {
			return nil, fmt.Errorf("field %d failed before %+v: %v", index, step, err)
		}
	}

	if step.At == "field" {
		if before < len(t.Fields) {
			if err := setRejection(builder, t.Fields[before]); err != nil {
				return nil, err
			}
		}
		if !finish {
			return nil, nil
		}

		for _, field := range t.Fields[min(before+1, len(t.Fields)):] {
			if err := setRejection(builder, field); err != nil {
				return nil, err
			}
		}
	}

	return builder.Bytes()
}

func (t RejectionTable) tableLayout() tafla.TableLayout {
	return Table{Layout: t.Layout, Version: t.Version}.TableLayout()
}

// build builds the table to nest, as its builder or its bytes
func (n RejectionNested) build() (tafla.NestedTable, error) {
	builder, err := tafla.NewTableBuilder(n.Table.Count, n.Table.tableLayout())
	if err != nil {
		return nil, err
	}
	for _, field := range n.Table.Fields {
		if err := setRejection(builder, field); err != nil {
			return nil, err
		}
	}

	if n.From == FromBuilder {
		return builder, nil
	}

	bytes, err := builder.Bytes()
	return tafla.TableBytes(bytes), err
}

func setRejection(builder *tafla.TableBuilder, field RejectionField) error {
	switch value := field.(type) {
	case StructArrayBytes:
		return builder.SetStructArray(value.Bytes, value.Size, value.Alignment)
	case RejectionNested:
		table, err := value.build()
		if err != nil {
			return err
		}
		if value.Alignment != 0 {
			return builder.SetTableAligned(table, value.Alignment)
		}
		return builder.SetTable(table)
	case RejectionVector:
		items := make([]tafla.NestedTable, 0, len(value))
		for _, nested := range value {
			item, err := nested.build()
			if err != nil {
				return err
			}
			items = append(items, item)
		}
		return builder.SetVector(items...)
	case RepeatedVector:
		item, err := value.Item.build()
		if err != nil {
			return err
		}
		return builder.SetVector(slices.Repeat([]tafla.NestedTable{item}, value.Count)...)
	case Field:
		return Set(builder, value)
	default:
		panic(fmt.Sprintf("unknown field %T", field))
	}
}
