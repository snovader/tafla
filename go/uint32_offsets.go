package tafla

import (
	"encoding/binary"
	"math"
)

// Uint32Offsets finds the fields of a table whose offset type is [Uint32],
// the default, as [TableReader.RootOffset] and [TableReader.FieldOffset]
// find them, in methods small enough for Go's compiler to inline into their
// callers.
//
// TableReader's methods read every offset type, which makes them too large
// to inline, so each is a call. [TableReader.Uint32Offsets] checks the
// layout's offset type once, and returns Uint32Offsets, whose methods read
// only uint32 offsets. A reader that reads many fields, or many tables,
// resolves each offset in a few instructions rather than a call.
//
// It's a small value, which is cheap to copy and to create for each table,
// and it reads the same bytes as the TableReader it came from.
type Uint32Offsets struct {
	bytes  []byte
	header int
}

// Uint32Offsets returns the offsets of the reader's table, for a layout of
// the offset type [Uint32]. It panics if the layout's offset type is
// another.
func (r TableReader) Uint32Offsets() Uint32Offsets {
	if r.layout.offsetType != Uint32 {
		panic("tafla: Uint32Offsets of a layout whose offsets aren't uint32s")
	}

	return Uint32Offsets{bytes: r.bytes, header: r.layout.HeaderSize()}
}

// RootOffset returns the position of field index of the root table, as
// [TableReader.RootOffset] does. It fails with OutOfRange if the field's
// offset doesn't lie within the bytes, and panics if index is negative, or
// so large that its slot lies past the largest int.
func (o Uint32Offsets) RootOffset(index int) (int, error) {
	// One comparison rejects both, which keeps the method within the
	// inlining budget, and the slot from overflowing
	if uint(index) > maxIndex {
		panic("tafla: a negative field index, or one past any table's")
	}

	slot := o.header + 4*index
	if uint(slot) < uint(len(o.bytes)) {
		if rest := o.bytes[slot:]; len(rest) >= 4 {
			// Only a 32-bit int can't hold an offset, which lies past any
			// bytes
			offset := binary.LittleEndian.Uint32(rest)
			if intIs64 || uint64(offset) <= math.MaxInt {
				return int(offset), nil
			}

			return 0, outOfRange(slot, uint64(offset), len(o.bytes))
		}
	}

	return 0, outOfRange(slot, 4, len(o.bytes))
}

// FieldOffset returns the position of field index of a nested table at
// tablePosition, as [TableReader.FieldOffset] does. It fails with
// OutOfRange if the field's offset doesn't lie within the bytes, and panics
// if index is negative, or so large that its slot lies past the largest
// int.
func (o Uint32Offsets) FieldOffset(tablePosition, index int) (int, error) {
	if uint(index) > maxIndex {
		panic("tafla: a negative field index, or one past any table's")
	}

	slot := tablePosition + 4*index
	if uint(slot) < uint(len(o.bytes)) && tablePosition >= 0 {
		if rest := o.bytes[slot:]; len(rest) >= 4 {
			// Only a 32-bit int can overflow, at a position past any bytes,
			// where the offset is the position less the table, modulo the
			// width of a uint
			position := uint(tablePosition) + uint(binary.LittleEndian.Uint32(rest))
			if intIs64 || position >= uint(tablePosition) && position <= math.MaxInt {
				return int(position), nil
			}

			return 0, outOfRange(tablePosition, uint64(position-uint(tablePosition)), len(o.bytes))
		}
	}

	return 0, outOfRange(slot, 4, len(o.bytes))
}
