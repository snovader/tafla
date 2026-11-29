//go:build !tafla_builder_stress

package tafla

// The sizes of a TableBuilder's buffer. With the build tag
// tafla_builder_stress, it starts empty and grows by the bytes that each
// write needs, so that its tests write every field into new bytes.
const (
	// The least room that new bytes start with, which holds a small table
	// whole: Go zeroes all the room of new bytes, so room that a table doesn't
	// use costs time
	firstCapacity = 128
	// The most room that the buffer makes, as it grows, for the fields left in
	// a table beyond twice what it needs, so that a long field followed by
	// many short ones doesn't make room for many more like it
	mostRoomForFields = 64 << 10
	// The most room that a vector's first item makes for the others
	itemRoom = 64 << 10
	// The capacity from which the buffer grows twofold rather than by half
	twofoldFrom = 64 << 10
	// The least length of a nested builder's table that a parent keeps,
	// rather than copying it
	keepFrom = 128
)

// roomForFields returns the room that the buffer makes, as it grows for a
// field of count bytes to needed bytes, for the left fields still to be set
// in its table after it: as many bytes again for each, and 7 more for the
// padding that it may need, up to twice needed or mostRoomForFields. A
// table's fields are often alike, so a buffer that grows once to about the
// table's length zeroes and copies the least.
func roomForFields(left int, count, needed uint64) uint64 {
	if left <= 0 {
		return 0
	}

	return min(uint64(left)*(count+7), max(2*needed, mostRoomForFields))
}

// grownCapacity returns the least capacity that the buffer grows to from
// capacity: half again below twofoldFrom, so that a table whose fields each
// outgrow it copies it a bounded number of times, and twice from then on
func grownCapacity(capacity int) int {
	if capacity < twofoldFrom {
		return capacity + capacity/2
	}

	return 2 * capacity
}
