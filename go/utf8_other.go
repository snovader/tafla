//go:build !(amd64 || arm64) || purego

package tafla

import (
	"unicode/utf8"
	"unsafe"
)

// longRest reports false: only amd64 and arm64 have a faster check than
// utf8.Valid, which checks every rest here, and in builds with the purego
// tag.
func longRest([]byte, int) bool { return false }

// validBlocks reports whether the length bytes at bytes are valid UTF-8, as
// utf8.Valid does. The readers don't call it here, since longRest reports
// false.
func validBlocks(bytes *byte, start, length int) bool {
	return utf8.Valid(unsafe.Slice(bytes, length)[start:])
}
