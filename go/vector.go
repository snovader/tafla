package tafla

import (
	"encoding/binary"
	"iter"
	"math"
)

// Vector is a vector read from a table: its items, which are tables.
//
// The vector holds its count, the end of each item, counted from the
// vector's position, and then the items. [TableReader.GetVector] checks that
// the ends lie within the bytes, and each item is checked when it's read, so
// reading one can fail. [Vector.Get] and [Vector.GetInPlace] find any item
// from its end and the one before it, without reading the others.
//
// An item that has no header and its parent's offset type is read in place:
// from the bytes that [Vector.GetInPlace] returns, which start where it does
// and end where its parent's do, with a [TableReader] of its parent's offset
// type, at position 0. Its reads may reach past its end, as those of any
// table read in place may. Any other item is read as a table of its own,
// from the bytes that [Vector.Get] returns, with a TableReader of its own
// layout: an item of another offset type than its parent's is bounded by
// its end. [Vector.GetTable] and [Vector.Tables] choose between the two for
// items without a header, by their offset type.
//
// The zero Vector is empty.
type Vector struct {
	// The bytes from the vector's position, which is its count's, to the end
	// of the buffer
	bytes []byte
	// The vector's position in the buffer, which errors report positions
	// from
	position   int
	length     int
	offsetType OffsetType
}

// Len returns the number of items.
func (v Vector) Len() int {
	return v.length
}

// Get returns the bytes of item index, from its start to its end, to read it
// as a table of its own. Only the ends of the item and the one before it are
// read. It fails with ItemEndsBeforeStart if the item ends before the item
// before it, or with OutOfRange if it ends past the bytes, and panics if
// index is out of range, as indexing a slice does.
func (v Vector) Get(index int) ([]byte, error) {
	start, end := v.bounds(index)
	return v.item(start, end)
}

// GetInPlace returns the bytes of item index to read it in place, from its
// start to the end of the buffer. Only the ends of the item and the one
// before it are read. It fails as [Vector.Get] does.
func (v Vector) GetInPlace(index int) ([]byte, error) {
	start, end := v.bounds(index)
	return v.itemInPlace(start, end)
}

// GetTable returns the bytes of item index, a table without a header whose
// offset type is offsetType, to read with a [TableReader] of that offset
// type at position 0. Where offsetType is the offset type of the vector's
// table, the item is read in place, from the bytes that [Vector.GetInPlace]
// returns. Where it's another, narrower or wider, the item is bounded by
// its end, as the bytes that [Vector.Get] returns are, so that none of its
// reads reaches the bytes after it. It fails and panics as Get does.
func (v Vector) GetTable(index int, offsetType OffsetType) ([]byte, error) {
	start, end := v.bounds(index)
	if v.offsetType == offsetType {
		return v.itemInPlace(start, end)
	}

	return v.item(start, end)
}

// Tables returns an iterator over the items' bytes, as [Vector.GetTable]
// returns them for tables of offsetType: [Vector.ItemsInPlace] where that's
// the offset type of the vector's table, and [Vector.Items] otherwise.
func (v Vector) Tables(offsetType OffsetType) iter.Seq2[[]byte, error] {
	if v.offsetType == offsetType {
		return v.ItemsInPlace()
	}

	return v.Items()
}

// Items returns an iterator over the items' bytes, as [Vector.Get] returns
// them, which reads each item's end once. An item that fails doesn't keep
// the others from being read.
func (v Vector) Items() iter.Seq2[[]byte, error] {
	return func(yield func([]byte, error) bool) {
		// The slot of the last end, which the loop stops at, once rather
		// than for each item, and the start of item 0, as itemsStart()
		// returns it, after that end: the vector's reader checked that the
		// ends lie within the bytes, so neither overflows
		width := v.offsetType.Size()
		last := v.length * width
		start := uint64(last + width)
		for slot := width; slot <= last; slot += width {
			end := v.endAt(slot)
			if !yield(v.item(start, end)) {
				return
			}
			start = end
		}
	}
}

// ItemsInPlace returns an iterator over the items' bytes, as
// [Vector.GetInPlace] returns them, which reads each item's end once. An item
// that fails doesn't keep the others from being read.
func (v Vector) ItemsInPlace() iter.Seq2[[]byte, error] {
	return func(yield func([]byte, error) bool) {
		// The slot of the last end, which the loop stops at, once rather
		// than for each item, and the start of item 0, as itemsStart()
		// returns it, after that end: the vector's reader checked that the
		// ends lie within the bytes, so neither overflows
		width := v.offsetType.Size()
		last := v.length * width
		start := uint64(last + width)
		for slot := width; slot <= last; slot += width {
			end := v.endAt(slot)
			if !yield(v.itemInPlace(start, end)) {
				return
			}
			start = end
		}
	}
}

// bounds returns where item index starts and ends, from the vector's
// position
func (v Vector) bounds(index int) (start, end uint64) {
	if uint(index) >= uint(v.length) {
		panic(indexOutOfRange{index: index, length: v.length, of: "a vector"})
	}

	width := v.offsetType.Size()
	slot := (index + 1) * width
	if index == 0 {
		// As itemsStart() returns it, from the width read above
		start = uint64(v.length+1) * uint64(width)
	} else {
		start = v.endAt(slot - width)
	}

	return start, v.endAt(slot)
}

// itemsStart returns where item 0 starts, from the vector's position: after
// the count and the ends, which lie within the bytes
func (v Vector) itemsStart() uint64 {
	return uint64(v.length+1) * uint64(v.offsetType.Size())
}

// endAt reads the item end at slot, from the vector's position, which is the
// end of item slot/width - 1. The vector's reader checked that the ends lie
// within the bytes. Ends are uint64s, as starts are, so that an end past any
// int, which only a 32-bit int can't hold, fails as any end past the bytes
// does.
func (v Vector) endAt(slot int) uint64 {
	// Uint32, the default, first, and Uint8 last, since a layout holds no
	// other offset type
	if v.offsetType == Uint32 {
		return uint64(binary.LittleEndian.Uint32(v.bytes[slot:]))
	} else if v.offsetType == Uint16 {
		return uint64(binary.LittleEndian.Uint16(v.bytes[slot:]))
	}

	return uint64(v.bytes[slot])
}

// item returns the bytes of the item from start to end, from the vector's
// position
func (v Vector) item(start, end uint64) ([]byte, error) {
	if start <= end && end <= uint64(len(v.bytes)) {
		return v.bytes[start:end:end], nil
	}

	return nil, v.itemError(start, end)
}

// itemInPlace returns the bytes from the start of the item from start to
// end, from the vector's position, to the end of the buffer
func (v Vector) itemInPlace(start, end uint64) ([]byte, error) {
	if start <= end && end <= uint64(len(v.bytes)) {
		return v.bytes[start:], nil
	}

	return nil, v.itemError(start, end)
}

// itemError returns the error of the item from start to end, from the
// vector's position, which ends before it starts or past the bytes. It isn't
// inlined, which keeps itemInPlace small enough to inline into each read of
// an item in place.
//
//go:noinline
func (v Vector) itemError(start, end uint64) error {
	if start > end {
		return &DecodeError{Kind: ItemEndsBeforeStart, Position: v.positionOf(start), End: v.positionOf(end)}
	}

	return outOfRange(v.positionOf(start), end-start, v.available())
}

// positionOf returns the position in the buffer of offset from the vector's
// position, which an error reports. It saturates, since only a 32-bit int
// can overflow, at a position past any bytes.
func (v Vector) positionOf(offset uint64) int {
	return int(min(uint64(v.position)+offset, math.MaxInt))
}

// available returns the length of the buffer that the vector lies in
func (v Vector) available() int {
	return v.position + len(v.bytes)
}
