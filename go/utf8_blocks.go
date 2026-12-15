//go:build (amd64 || arm64) && !purego

package tafla

// blockSize is the number of bytes that validBlocks checks at a time, and the
// fewest that it's called for. On an Apple M2 Pro with Go 1.27, its call cost
// about 6 ns for 16 bytes, against 13 for utf8.Valid, which checks fewer bytes
// sooner, such as the last character of a string of ASCII.
const blockSize = 16

// longRest reports whether validBlocks checks the bytes after start, rather
// than utf8.Valid: where the host has the instructions, with NEON on arm64
// and SSSE3 on amd64, a rest of 16 bytes or more. The readers call
// validBlocks or utf8.Valid themselves, after asciiPrefix, rather than
// through a function that chooses, which with its two calls wouldn't
// inline: a short rest took one more call through it, and read in 1.05–1.09
// of the time on AMD EPYC rather than 0.99–1.00, and in 1.05–1.06 on an
// Apple M2 Pro rather than 1.02–1.03. On the M2, NEON checks such a rest in
// 0.18–0.50 of the time that utf8.Valid took for characters outside ASCII
// and 0.76 for ASCII.
func longRest(bytes []byte, start int) bool {
	return len(bytes)-start >= blockSize && hasBlocks
}

// validBlocks reports whether the length bytes at bytes are valid UTF-8,
// given that they're ASCII before start, from which at least 16 remain. It
// reads each of them at most twice, and none outside them: the last block
// overlaps the one before, and the bytes before start stand for the block
// before the first. Each architecture's assembly implements it, by John
// Keiser's and Daniel Lemire's algorithm, which utf8_arm64.s describes.
//
//go:noescape
func validBlocks(bytes *byte, start, length int) bool
