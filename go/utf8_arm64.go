//go:build !purego

package tafla

import (
	"unicode/utf8"
	"unsafe"
)

// blockSize is the number of bytes that validBlocks checks at a time, and the
// fewest that it's called for. On an Apple M2 Pro with Go 1.27, its call cost
// about 6 ns for 16 bytes, against 13 for utf8.Valid, which checks fewer bytes
// sooner, such as the last character of a string of ASCII.
const blockSize = 16

// validRest reports whether bytes are valid UTF-8, given that they're ASCII
// before start, as asciiPrefix returns. A rest of 16 bytes or more is checked
// 16 at a time with NEON, in 0.18–0.50 of the time that utf8.Valid took for
// characters outside ASCII and 0.76 for ASCII, and a shorter one by
// utf8.Valid.
func validRest(bytes []byte, start int) bool {
	if len(bytes)-start < blockSize {
		return utf8.Valid(bytes[start:])
	}

	return validBlocks(unsafe.SliceData(bytes), start, len(bytes))
}

// validBlocks reports whether the length bytes at bytes are valid UTF-8,
// given that they're ASCII before start, from which at least 16 remain. It
// reads each of them at most twice, and none outside them: the last block
// overlaps the one before, and the bytes before start stand for the block
// before the first.
//
//go:noescape
func validBlocks(bytes *byte, start, length int) bool
