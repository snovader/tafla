//go:build !arm64 || purego

package tafla

import "unicode/utf8"

// validRest reports whether bytes are valid UTF-8, given that they're ASCII
// before start, as asciiPrefix returns. Only arm64 has a faster check, so
// utf8.Valid checks the rest here, and on arm64 built with the purego tag.
func validRest(bytes []byte, start int) bool {
	return utf8.Valid(bytes[start:])
}
