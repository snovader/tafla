//go:build tafla_builder_stress

package tafla

// The sizes of a TableBuilder's buffer, with the build tag
// tafla_builder_stress: it starts empty and grows by the bytes that each
// write needs, so that its tests write every field into new bytes, and a
// parent keeps every nested builder's table that it can.
const (
	firstCapacity     = 0
	mostRoomForFields = 0
	itemRoom          = 0
	keepFrom          = 0
)

func roomForFields(int, uint64, uint64) uint64 { return 0 }

func grownCapacity(int) int { return 0 }
