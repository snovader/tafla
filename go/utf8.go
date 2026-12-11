package tafla

import (
	"encoding/binary"
	"unicode/utf8"
)

// shortString is the length of the longest string that asciiPrefix checks.
// Past it, the check of the rest checks ASCII about as fast, utf8.Valid 32
// bytes at a time and validBlocks 64, and a string whose last character isn't
// ASCII would take the time of both checks.
const shortString = 256

// highBits holds the bit that only bytes outside ASCII set, in each byte of a
// word.
const highBits = 0x8080_8080_8080_8080

// asciiPrefix returns the length of a run of ASCII that bytes start with,
// after which validBlocks or utf8.Valid checks the rest, as longRest
// chooses: all of them if they're ASCII and no longer than shortString, and
// otherwise a run that may be empty. Since the run is ASCII, the rest starts
// at a character, and is valid UTF-8 exactly when bytes are.
//
// utf8.Valid checks the bytes after its last whole word one at a time, at
// about 20 instructions each in Go 1.27: a string of 16 bytes took 174
// instructions. asciiPrefix checks two overlapping parts of the bytes at a
// time: 16 bytes as two words of 8, the last 16 overlapping the 16 before
// them, and fewer bytes as their first and last word of 8 or 4, or their
// first, middle and last byte. It returns at the first two words that aren't
// ASCII. A word's byte order doesn't change whether any of its bytes has its
// high bit set, so the check holds on any host.
func asciiPrefix(bytes []byte) int {
	length := len(bytes)
	switch {
	case length > shortString:
		return 0
	case length >= 16:
		at := 0
		for ; at < length-16; at += 16 {
			if (binary.LittleEndian.Uint64(bytes[at:])|binary.LittleEndian.Uint64(bytes[at+8:]))&highBits != 0 {
				return at
			}
		}
		if (binary.LittleEndian.Uint64(bytes[length-16:])|binary.LittleEndian.Uint64(bytes[length-8:]))&highBits != 0 {
			return at
		}
	case length >= 8:
		if (binary.LittleEndian.Uint64(bytes)|binary.LittleEndian.Uint64(bytes[length-8:]))&highBits != 0 {
			return 0
		}
	case length >= 4:
		if (binary.LittleEndian.Uint32(bytes)|binary.LittleEndian.Uint32(bytes[length-4:]))&0x8080_8080 != 0 {
			return 0
		}
	case length > 0:
		last := length - 1
		if (bytes[0]|bytes[last/2]|bytes[last])&utf8.RuneSelf != 0 {
			return 0
		}
	}

	return length
}
