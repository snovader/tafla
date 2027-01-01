package tafla_test

// A setter that fails leaves the builder as it was, wherever it fails: a
// field too long for a table of uint8 or uint16 offsets, or one too many,
// and a table or vector recorded in place whose fill function fails, at any
// depth, or that makes its parent too long, called on the builder or on a
// table that it records in place. The builder goes on to write the table
// that it writes without the call, with the same alignment, and a field
// that fails set again fails as it failed.

import (
	"bytes"
	"errors"
	"math"
	"slices"
	"testing"

	tafla "github.com/snovader/tafla/go"
	"github.com/snovader/tafla/go/tests/internal/tables"
	"pgregory.net/rapid"
)

// Any table, with a long field anywhere, in a builder of a field more, as
// many or a field fewer, with its nested tables recorded in place or not,
// and the fields that the builder has left absent: each setter that fails
// fails again when it's set again. A setter that fails, called before any of
// the table's setters or after the last, on the builder or on a table
// recorded in place, fails with its error, and leaves the builder as it was:
// each of the table's setters fails as it fails without the call, and the
// table's bytes, and those of a parent that it's nested in, which pads it to
// its alignment, are the same.
func TestASetterThatFailsLeavesTheBuilderAsItWas(t *testing.T) {
	rapid.Check(t, checkSettersThatFail)
}

// FuzzTableBuilder checks the property of
// TestASetterThatFailsLeavesTheBuilderAsItWas on the fuzzer's bytes, which
// rapid reads as its draws, 8 bytes each. It has no seeds, and a case often
// draws more than a hundred values, so the fuzzer first has to grow inputs
// that long. A builder that the property test finds wrong in every run of 100
// cases, the fuzzer may not find wrong in a minute from an empty corpus: the
// property test is the check of a change, and the fuzzer looks further from
// the corpus that it keeps.
func FuzzTableBuilder(f *testing.F) {
	f.Fuzz(rapid.MakeFuzz(checkSettersThatFail))
}

func checkSettersThatFail(t *rapid.T) {
	table := tables.Tables().Draw(t, "table")
	inPlace := rapid.IntRange(0, 3).Draw(t, "in place") > 0
	if inPlace && rapid.IntRange(0, 2).Draw(t, "only in place") > 0 {
		table = recordedInPlace(table.NestedInPlace())
	}
	if rapid.Bool().Draw(t, "long") {
		table = withLongField(t, table)
	}
	// Mostly a field more, which leaves room for the failing call wherever
	// it's made: in a builder that holds all its fields, it fails with
	// TooManyFields before it records anything
	more := rapid.SampledFrom([]int{1, 1, 1, 1, 0, -1}).Draw(t, "more fields")
	fields := max(len(table.Fields)+more, 0)

	none := &failingCall{before: -1}
	expected := buildSettingAgain(table, fields, inPlace, none)
	for index, errs := range expected.setters {
		if len(errs) == 2 && !sameError(errs[0], errs[1]) {
			t.Fatalf("field %d failed with %v, and then with %v", index, errs[0], errs[1])
		}
	}

	call := drawFailingCall(t, table.Layout.OffsetType, none.sets)
	built := buildSettingAgain(table, fields, inPlace, call)
	if !call.made || !call.failedAsExpected() {
		t.Fatalf("the failing call of kind %d failed with %v", call.kind, call.err)
	}
	sameErrors := func(a, b []error) bool { return slices.EqualFunc(a, b, sameError) }
	if !slices.EqualFunc(built.setters, expected.setters, sameErrors) {
		t.Fatalf("setters failed with %v\nrather than %v", built.setters, expected.setters)
	}
	if !bytes.Equal(built.bytes, expected.bytes) || !sameError(built.err, expected.err) {
		t.Fatalf("wrote % x, %v\nrather than % x, %v", built.bytes, built.err, expected.bytes, expected.err)
	}
	if !bytes.Equal(built.parent, expected.parent) || !sameError(built.parentErr, expected.parentErr) {
		t.Fatalf("nested, wrote % x, %v\nrather than % x, %v", built.parent, built.parentErr, expected.parent,
			expected.parentErr)
	}
}

// withLongField inserts a field anywhere in the table that's up to 2,000
// units long, or often near as long as fits in a table of uint8 or uint16
// offsets and a unit or two more, or near 2,000 units in a table of uint32
// offsets. Its nested tables have the table's offset type as often as not,
// so that they're recorded in place, and can make it too long there.
func withLongField(t *rapid.T, table tables.Table) tables.Table {
	long := rapid.SampledFrom(longFields).Draw(t, "long field")
	offsetType := table.Layout.OffsetType
	unit := long.unit(offsetType.Size())

	// In uint64, which holds the uint32 limit where an int doesn't
	most := uint64(2_000)
	if offsetType != tafla.Uint32 {
		most = uint64(offsetType.MaxValue())/uint64(unit) + 2
	}
	units := rapid.IntRange(0, int(min(most, 2_000))).Draw(t, "units")
	if rapid.Bool().Draw(t, "near the limit") {
		units = max(int(most)-rapid.IntRange(0, 16).Draw(t, "units under the most"), 0)
	}
	field := long.field(units)
	if rapid.Bool().Draw(t, "nested in the table's offset type") {
		field = withOffsetType(field, offsetType)
	}

	at := rapid.IntRange(0, len(table.Fields)).Draw(t, "long field at")
	table.Fields = slices.Insert(slices.Clone(table.Fields), at, field)

	return table
}

// withOffsetType returns a long field whose nested tables have offsetType
func withOffsetType(field tables.Field, offsetType tafla.OffsetType) tables.Field {
	nested := func(nested tables.Nested) tables.Nested {
		nested.Table.Layout = tables.Headerless(offsetType)
		return nested
	}

	switch value := field.(type) {
	case tables.TableField:
		value.Nested = nested(value.Nested)
		return value
	case tables.Vector:
		items := make([]tables.Nested, len(value.Items))
		for index, item := range value.Items {
			items[index] = nested(item)
		}
		return tables.Vector{Items: items, Alignment: value.Alignment}
	default:
		return field
	}
}

// built is a table built by setting each field again once after it fails:
// the error of each setter of each field, Bytes's bytes or error, and the
// bytes or error of a parent that it's nested in
type built struct {
	setters   [][]error
	bytes     []byte
	err       error
	parent    []byte
	parentErr error
}

// buildSettingAgain builds the table in a builder of fields fields, setting
// each field again once after it fails, makes the failing call where it
// says, and sets the fields left as absent. The tables nested from builders
// without a header and of the table's offset type are recorded in place
// when inPlace, as tables.Table.BytesInPlace records them. The table's
// header and offsets fit in its offset type with a field more.
func buildSettingAgain(table tables.Table, fields int, inPlace bool, call *failingCall) built {
	root := must(tafla.NewTableBuilder(fields, table.TableLayout()))

	setter := setter{offsetType: table.Layout.OffsetType, inPlace: inPlace, call: call, fields: fields}
	setters := make([][]error, len(table.Fields))
	for index, field := range table.Fields {
		errs := setter.setAgain(root, field)
		if errs[len(errs)-1] == nil {
			setter.index++
		}
		setters[index] = errs
	}
	if call.sets == call.before {
		setter.makeFailingCall(root, nil)
	}
	setter.setAbsent(root)

	written, err := root.Bytes()
	parent, parentErr := nestedAfterAByte(root)
	return built{setters: setters, bytes: written, err: err, parent: parent, parentErr: parentErr}
}

// nestedAfterAByte nests the table after a byte in a parent, which pads it
// to its alignment, so that the parent's bytes show its alignment as well
// as its bytes
func nestedAfterAByte(table *tafla.TableBuilder) ([]byte, error) {
	parent := must(tafla.NewTableBuilder(2, tafla.TableLayout{}))
	if err := errors.Join(parent.SetUint8(1), parent.SetTable(table)); err != nil {
		return nil, err
	}

	return parent.Bytes()
}

// setAbsent sets the fields that the root has left as absent, those whose
// setters failed and the one more that it holds, so that it's written, and
// its bytes compared, whichever of its setters fail
func (s setter) setAbsent(root *tafla.TableBuilder) {
	for range s.fields - s.index {
		if err := root.SetAbsent(); err != nil {
			panic(err)
		}
	}
}

// setAgain sets a field of the root, and again once if it fails, and
// returns their errors
func (s setter) setAgain(root *tafla.TableBuilder, field tables.Field) []error {
	var errs []error
	for len(errs) < 2 {
		err := s.set(root, field)
		errs = append(errs, err)
		if err == nil {
			break
		}
	}

	return errs
}

// setter sets fields on a builder or an item, with the tables nested from
// builders without a header and of the root's offset type recorded in place
// when inPlace. Setting the table's fields, it makes the failing call before
// the field where call says. Setting those of the failing call, it fails the
// fill function where failure says. The builder or item that it sets fields
// on holds fields fields, of which index are set.
type setter struct {
	offsetType    tafla.OffsetType
	inPlace       bool
	call          *failingCall
	failure       *fillFailure
	index, fields int
}

func (s setter) set(on tables.Target, field tables.Field) error {
	if s.call != nil {
		if s.call.sets == s.call.before {
			s.makeFailingCall(on, field)
		}
		s.call.sets++
	}

	if setInPlace := s.inPlaceSetter(field); setInPlace != nil {
		return setInPlace(on)
	}
	return tables.Set(on, field)
}

// inPlaceSetter returns the setter of a table, or a vector of them, that
// the setter records in place, or nil for any other field
func (s setter) inPlaceSetter(field tables.Field) func(on tables.Target) error {
	switch value := field.(type) {
	case tables.TableField:
		if value.Alignment == 0 && s.recordsInPlace(value.Nested) {
			fields := value.Nested.Table.Fields
			return func(on tables.Target) error {
				return on.SetTableFunc(len(fields), func(table tafla.Item) error { return s.fill(table, fields) })
			}
		}
	case tables.Vector:
		if value.Alignment == 0 && s.vectorInPlace(value.Items) {
			return func(on tables.Target) error {
				return on.SetVectorFunc(len(value.Items), len(value.Items[0].Table.Fields), func(index int, item tafla.Item) error {
					return s.fill(item, value.Items[index].Table.Fields)
				})
			}
		}
	}

	return nil
}

func (s setter) recordsInPlace(nested tables.Nested) bool {
	layout := nested.Table.Layout
	return s.inPlace && nested.From == tables.FromBuilder && !layout.Sized && !layout.Versioned &&
		layout.OffsetType == s.offsetType
}

// vectorInPlace returns whether every item is recorded in place, and they
// hold as many fields, as SetVectorFunc records them
func (s setter) vectorInPlace(vector []tables.Nested) bool {
	if len(vector) == 0 {
		return false
	}
	for _, item := range vector {
		if !s.recordsInPlace(item) || len(item.Table.Fields) != len(vector[0].Table.Fields) {
			return false
		}
	}

	return true
}

// fill sets the fields of a table recorded in place, unless it's the call
// that fails, and keeps the first error of a setter
func (s setter) fill(table tafla.Item, fields []tables.Field) error {
	s.fields = len(fields)
	if s.failure == nil {
		return setAll(s, table, fields)
	}

	failing := s.failure.calls == s.failure.at
	s.failure.calls++
	if failing {
		return s.failure.fail(s, table, fields)
	}
	err := setAll(s, table, fields)
	s.failure.keep(err)

	return err
}

func setAll(s setter, table tafla.Item, fields []tables.Field) error {
	for index, field := range fields {
		s.index = index
		if err := s.set(table, field); err != nil {
			return err
		}
	}

	return nil
}

// callKind is what the failing call sets
type callKind uint8

const (
	// A field longer than the offset type addresses on its own, aligned to
	// up to 8
	tooLongAField callKind = iota
	// A table or vector recorded in place, of a struct aligned to up to 8
	// and an array that makes it as long as the offset type addresses,
	// which makes its parent too long
	tooLongAParent
	// A vector of an item as long as the offset type addresses, which its
	// count and end make too long, aligned to up to 8, which a table that
	// it fails in mustn't be aligned to
	tooLongAnAlignedVector
	// A table or vector recorded in place whose fill function fails, or that
	// of a table recorded in place in it, however it fails: the field that
	// it's called before, or a table drawn for it
	failingFill
)

// failingCall is a setter that fails, made before the table's setter
// number before, counting the setters that its fill functions call too, on
// the builder or item that that setter is called on, or on the builder
// after the last of them. It's never made when before is -1. sets counts
// the setters called so far. It was made on a table of offsetType that
// holds fields fields, of which index were set.
type failingCall struct {
	t      *rapid.T
	before int
	kind   callKind
	sets   int

	made          bool
	offsetType    tafla.OffsetType
	index, fields int
	failure       *fillFailure
	err           error
}

// zeros are the bytes of the fields that the failing call makes too long,
// which they share, as no builder writes them
var zeros = make([]byte, math.MaxUint16+1)

// drawFailingCall draws a failing call before any of sets setters or after
// them: of any kind in a table of uint8 or uint16 offsets, and with a fill
// function that fails in one of uint32 offsets, whose limit no field
// reaches at a sensible cost
func drawFailingCall(t *rapid.T, offsetType tafla.OffsetType, sets int) *failingCall {
	// Half of them fill functions that fail in tables of short offsets too
	kinds := []callKind{failingFill}
	if offsetType != tafla.Uint32 {
		kinds = []callKind{tooLongAField, tooLongAParent, tooLongAnAlignedVector, failingFill, failingFill, failingFill}
	}

	return &failingCall{
		t:      t,
		before: rapid.IntRange(0, sets).Draw(t, "failing call before"),
		kind:   rapid.SampledFrom(kinds).Draw(t, "failing call"),
	}
}

// makeFailingCall makes the failing call on a builder or item, before
// setting next on it, or after its last field when next is nil, and keeps
// its error
func (s setter) makeFailingCall(on tables.Target, next tables.Field) {
	c := s.call
	c.made = true
	c.offsetType, c.index, c.fields = s.offsetType, s.index, s.fields
	maxLength := int(s.offsetType.MaxValue())

	switch c.kind {
	case tooLongAField:
		alignment := drawAlignment(c.t)
		size := int(alignment)
		c.err = on.SetStructArray(zeros[:(maxLength/size+1)*size], size, alignment)
	case tooLongAParent:
		fill := asLongAsAddressed(s.offsetType, drawAlignment(c.t))
		if rapid.Bool().Draw(c.t, "too long a vector") {
			c.err = on.SetVectorFunc(1, 2, func(_ int, item tafla.Item) error { return fill(item) })
		} else {
			c.err = on.SetTableFunc(2, fill)
		}
	case tooLongAnAlignedVector:
		c.err = on.SetVectorAligned(drawAlignment(c.t), tafla.TableBytes(zeros[:maxLength]))
	default:
		field := next
		if s.inPlaceSetter(next) == nil || !rapid.Bool().Draw(c.t, "failing the next field") {
			field = drawRecordedInPlace(c.t, s.offsetType)
		}

		// Set on a builder of its own first, to count its fill functions.
		// Their tables count their lengths from their own starts, so the
		// one that fails runs wherever the field is set, unless the call
		// fails before its first.
		failing := setter{offsetType: s.offsetType, inPlace: true, failure: &fillFailure{at: -1}}
		_ = failing.set(must(tafla.NewTableBuilder(1, tafla.TableLayout{}.WithOffsetType(s.offsetType))), field)
		failing.failure = &fillFailure{
			t:  c.t,
			at: rapid.IntRange(0, max(failing.failure.calls-1, 0)).Draw(c.t, "failing fill"),
		}

		c.failure = failing.failure
		c.err = failing.set(on, field)
	}
}

func drawAlignment(t *rapid.T) tafla.Alignment {
	return rapid.SampledFrom([]tafla.Alignment{tafla.Align1, tafla.Align2, tafla.Align4, tafla.Align8}).
		Draw(t, "failing call's alignment")
}

// asLongAsAddressed returns the fill function of a table of 2 fields that's
// as long as offsetType addresses, and aligned to alignment, which a table
// that it fails in mustn't keep: an array of a struct of the alignment, and
// an array of bytes up to the limit
func asLongAsAddressed(offsetType tafla.OffsetType, alignment tafla.Alignment) func(table tafla.Item) error {
	width, size := offsetType.Size(), int(alignment)

	// The offsets and the struct's count, padded, the struct, and the
	// bytes' count
	structAt := (3*width + size - 1) / size * size
	bytes := int(offsetType.MaxValue()) - structAt - size - width

	return func(table tafla.Item) error {
		return errors.Join(table.SetStructArray(zeros[:size], size, alignment), table.SetUint8Array(zeros[:bytes]))
	}
}

// drawRecordedInPlace draws a table, or a vector of them, recorded in place
// in a table of offsetType
func drawRecordedInPlace(t *rapid.T, offsetType tafla.OffsetType) tables.Field {
	nested := func(t *rapid.T) tables.Nested {
		table := tables.TablesOf(tables.LayoutsOf(rapid.Just(offsetType))).Draw(t, "failing table")
		table.Layout = tables.Headerless(offsetType)
		return tables.Nested{From: tables.FromBuilder, Table: recordedInPlace(table.NestedInPlace())}
	}

	if rapid.Bool().Draw(t, "failing vector") {
		items := rapid.SliceOfN(rapid.Custom(nested), 1, 3).Draw(t, "failing items")
		return fieldRecordedInPlace(tables.Vector{Items: items})
	}

	return tables.TableField{Nested: nested(t)}
}

// failedAsExpected returns whether the call failed with its error: with
// TooManyFields on a table that holds all its fields, before it calls a
// fill function; with the error that its fill functions failed with, that
// of the fill function that failed or of a setter that one called; or,
// before the fill function that fails is called, as too long at its index,
// longer than its table's offsets address
func (c *failingCall) failedAsExpected() bool {
	switch {
	case c.index == c.fields:
		return sameError(c.err, &tafla.BuildError{Kind: tafla.TooManyFields, Fields: c.fields})
	case c.failure != nil && c.failure.err != nil:
		return sameError(c.err, c.failure.err)
	}

	var err *tafla.BuildError
	return errors.As(c.err, &err) && err.Kind == tafla.TooLong && err.OffsetType == c.offsetType &&
		err.Index == c.index && err.Length > uint64(c.offsetType.MaxValue())
}

// failing is how a fill function fails
type failing uint8

const (
	// It returns an error of its own, after any of its fields
	returningAnError failing = iota
	// It returns nil before it has set all its fields
	leavingFieldsUnset
	// It sets a field more than its table holds
	settingAFieldMore
)

// fillFailure fails the fill function of the call at, counting every call,
// or none when at is -1. err is the error that the setter it was given to
// is to fail with: the first that a setter in the fill functions returned,
// or the failure's.
type fillFailure struct {
	t         *rapid.T
	at, calls int
	err       error
}

var errFill = errors.New("the fill function failed")

// keep keeps the first error
func (f *fillFailure) keep(err error) {
	if f.err == nil {
		f.err = err
	}
}

// fail fills a table of fields and fails, in any way that a table of as
// many fields fails, after setting any of them
func (f *fillFailure) fail(s setter, table tafla.Item, fields []tables.Field) error {
	ways := []failing{returningAnError, settingAFieldMore}
	if len(fields) > 0 {
		ways = append(ways, leavingFieldsUnset)
	}
	how := rapid.SampledFrom(ways).Draw(f.t, "how the fill fails")

	set := len(fields)
	switch how {
	case returningAnError:
		set = rapid.IntRange(0, len(fields)).Draw(f.t, "fields before failing")
	case leavingFieldsUnset:
		set = rapid.IntRange(0, len(fields)-1).Draw(f.t, "fields before failing")
	}
	if err := setAll(s, table, fields[:set]); err != nil {
		f.keep(err)
		return err
	}

	switch how {
	case returningAnError:
		f.keep(errFill)
		return errFill
	case leavingFieldsUnset:
		f.keep(&tafla.BuildError{Kind: tafla.Incomplete, Set: set, Fields: len(fields)})
		return nil
	default:
		f.keep(&tafla.BuildError{Kind: tafla.TooManyFields, Fields: len(fields)})
		return table.SetUint8(1)
	}
}

// A table recorded in place that fits in its own offsets, but makes its
// parent too long once it's padded, fails once its fields are set, as from
// its builder, and leaves the builder as it was
func TestATableRecordedInPlaceThatMakesItsParentTooLongLeavesTheBuilderAsItWas(t *testing.T) {
	layout := tafla.TableLayout{}.WithOffsetType(tafla.Uint8)
	nested := func(count int) func(table tafla.Item) error {
		return func(table tafla.Item) error { return table.SetUint16Array(make([]uint16, count)) }
	}
	start := func() *tafla.TableBuilder {
		builder := must(tafla.NewTableBuilder(3, layout))
		check(t, builder.SetUint8(1))
		check(t, builder.SetUint8(2))
		return builder
	}

	// 3 offsets and 2 bytes, then a byte of padding and the table: its offset,
	// the array's count and 248 bytes
	tooLong := &tafla.BuildError{Kind: tafla.TooLong, Index: 2, Length: 256, OffsetType: tafla.Uint8}
	fromBuilder := must(tafla.NewTableBuilder(1, layout))
	check(t, fromBuilder.SetUint16Array(make([]uint16, 124)))
	expectError(t, start().SetTable(fromBuilder), tooLong)

	builder := start()
	expectError(t, builder.SetTableFunc(1, nested(124)), tooLong)
	check(t, builder.SetTableFunc(1, nested(123)))

	expected := start()
	check(t, expected.SetTableFunc(1, nested(123)))
	if built, want := must(builder.Bytes()), must(expected.Bytes()); !bytes.Equal(built, want) {
		t.Errorf("wrote % x\nrather than % x", built, want)
	}
}

// A table or vector recorded in place that fails, in its fill function or
// for its parent's length, leaves the builder's alignment as it was, rather
// than that of the table that failed: nested after a byte, the builder's
// table is padded as it is without the call
func TestATableRecordedInPlaceThatFailsLeavesTheAlignmentAsItWas(t *testing.T) {
	// A table aligned to 8, of 248 bytes: its offset, the array's count, 6
	// bytes of padding and the values. It fits in uint8 offsets, but not
	// after its parent's offset and padding, nor twice in a vector.
	float64s := func(table tafla.Item) error { return table.SetFloat64Array(make([]float64, 30)) }
	failing := func(table tafla.Item) error {
		check(t, float64s(table))
		return errFill
	}
	items := func(fill func(table tafla.Item) error) func(index int, item tafla.Item) error {
		return func(_ int, item tafla.Item) error { return fill(item) }
	}
	tooLong := func(length uint64) error {
		return &tafla.BuildError{Kind: tafla.TooLong, Length: length, OffsetType: tafla.Uint8}
	}

	calls := []struct {
		name     string
		fail     func(builder *tafla.TableBuilder) error
		expected error
	}{
		{
			"a table too long for its parent",
			func(builder *tafla.TableBuilder) error { return builder.SetTableFunc(1, float64s) },
			tooLong(256),
		},
		{
			"items too long for their parent",
			func(builder *tafla.TableBuilder) error { return builder.SetVectorFunc(2, 1, items(float64s)) },
			tooLong(500),
		},
		{
			"a table whose fill function fails",
			func(builder *tafla.TableBuilder) error { return builder.SetTableFunc(1, failing) },
			errFill,
		},
		{
			"an item whose fill function fails",
			func(builder *tafla.TableBuilder) error { return builder.SetVectorFunc(2, 1, items(failing)) },
			errFill,
		},
	}

	start := func() *tafla.TableBuilder {
		return must(tafla.NewTableBuilder(1, tafla.TableLayout{}.WithOffsetType(tafla.Uint8)))
	}
	withoutTheCall := start()
	check(t, withoutTheCall.SetUint8(7))
	expected := must(nestedAfterAByte(withoutTheCall))

	for _, call := range calls {
		t.Run(call.name, func(t *testing.T) {
			builder := start()
			expectError(t, call.fail(builder), call.expected)
			check(t, builder.SetUint8(7))

			if built := must(nestedAfterAByte(builder)); !bytes.Equal(built, expected) {
				t.Errorf("nested, wrote % x\nrather than % x", built, expected)
			}
		})
	}
}

// Padding is zeroed where a table that failed was recorded, as it is in a
// table written without it
func TestPaddingIsZeroedWhereATableThatFailedWasWritten(t *testing.T) {
	ones := func(table tafla.Item) error {
		check(t, table.SetUint64(math.MaxUint64))
		return errFill
	}
	write := func(nestFailing func(builder *tafla.TableBuilder) error) []byte {
		builder := must(tafla.NewTableBuilder(3, tafla.TableLayout{}))
		check(t, builder.SetUint8(1))
		if nestFailing != nil {
			if err := nestFailing(builder); err != errFill {
				t.Fatalf("returned %v", err)
			}
		}
		check(t, builder.SetFloat64Array([]float64{2}))
		check(t, builder.SetTableAligned(tafla.TableBytes{3}, tafla.Align8))
		return must(builder.Bytes())
	}

	expected := write(nil)
	failedTable := write(func(builder *tafla.TableBuilder) error { return builder.SetTableFunc(1, ones) })
	failedItems := write(func(builder *tafla.TableBuilder) error {
		return builder.SetVectorFunc(3, 1, func(_ int, item tafla.Item) error { return ones(item) })
	})
	for _, got := range [][]byte{failedTable, failedItems} {
		if !bytes.Equal(got, expected) {
			t.Errorf("wrote % x\nrather than % x", got, expected)
		}
	}
}
