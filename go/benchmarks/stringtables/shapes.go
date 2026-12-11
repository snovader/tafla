// Package stringtables holds the tables of strings that cmd/strings writes
// and reads, and the codecs that write and read them: tafla's TableBuilder
// and TableReader, tafla-gen's code, and the comparison's other libraries.
// Each table holds 16 distinct strings of one shape and nothing else, so that
// a call spends its time on their UTF-8.
package stringtables

import (
	"github.com/snovader/tafla/go/benchmarks/workloads"
)

// Count is the number of strings in each table.
const Count = 16

// Strings are a table's strings, in order, as every codec writes and reads
// them.
type Strings [Count]string

// Shape is a table's 16 distinct strings, of the same length and mix of
// UTF-8 widths, or 16 empty strings.
type Shape struct {
	Name    string
	Strings Strings
}

// ascii are the characters of the strings' ASCII
const ascii = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"

// twoBytes are Latin-1 letters, of two bytes in UTF-8
var twoBytes = []rune("àáâãäåæçèéêëìíîïñòóôõöøùúûüý")

const (
	// threeBytes is the first of the CJK ideographs, of three bytes in UTF-8
	threeBytes = 0x4e00
	// fourBytes is the first of the emoji, of four bytes in UTF-8
	fourBytes = 0x1_f600
)

// Shapes are every table: 16 empty strings, which time what a call takes
// without any, and the shapes of typescript/benchmarks/strings/shapes.ts,
// with its strings, and after its 256 characters of ASCII, the Rust and C++
// suites' 255 characters with the first or the last of 2 bytes, with theirs.
// Those two part a check that skips ASCII before checking UTF-8, as tafla's
// Go readers do for strings of up to 256 bytes, from one that checks every
// character.
var Shapes = []Shape{
	{Name: "empty"},
	shape("8 chars of ASCII", 8, 1, none, pickASCII),
	shape("8 chars, one of 2 bytes", 8, 2, at(3), pickTwoBytes),
	shape("8 chars of 3 bytes", 8, 3, every, pickThreeBytes),
	shape("16 chars, two of 2 bytes", 16, 4, at(2, 11), pickTwoBytes),
	shape("15 chars, one of 4 bytes", 15, 5, at(7), pickFourBytes),
	shape("16 chars of ASCII", 16, 17, none, pickASCII),
	shape("31 chars, last of 2 bytes", 31, 18, at(30), pickTwoBytes),
	shape("32 chars of ASCII", 32, 19, none, pickASCII),
	shape("32 chars of 3 bytes", 32, 6, every, pickThreeBytes),
	shape("33 chars of ASCII", 33, 11, none, pickASCII),
	shape("33 chars, last of 2 bytes", 33, 12, at(32), pickTwoBytes),
	shape("64 chars of ASCII", 64, 7, none, pickASCII),
	shape("256 chars of ASCII", 256, 8, none, pickASCII),
	shape("255 chars, first of 2 bytes", 255, 28, at(0), pickTwoBytes),
	shape("255 chars, last of 2 bytes", 255, 29, at(254), pickTwoBytes),
	shape("256 chars of 3 bytes", 256, 9, every, pickThreeBytes),
	shape("1,024 chars of ASCII", 1024, 10, none, pickASCII),
}

// special selects the indexes of a shape's characters that its pick
// chooses, rather than ASCII
type special func(index int) bool

func none(int) bool  { return false }
func every(int) bool { return true }

// at selects the characters at indexes
func at(indexes ...int) special {
	return func(index int) bool {
		for _, selected := range indexes {
			if index == selected {
				return true
			}
		}

		return false
	}
}

// shape returns 16 distinct strings of length characters, of which those at
// the indexes that special selects come from pick, and the others from
// ASCII, as the TypeScript suite's shape() makes them. It panics if they
// aren't distinct.
func shape(name string, length, seed int, special special, pick func(*workloads.Xorshift) rune) Shape {
	random := workloads.NewXorshift(seed)
	result := Shape{Name: name}
	seen := make(map[string]bool, Count)
	for index := range result.Strings {
		characters := make([]rune, length)
		for at := range characters {
			if special(at) {
				characters[at] = pick(random)
			} else {
				characters[at] = pickASCII(random)
			}
		}

		value := string(characters)
		if seen[value] {
			panic("the strings of " + name + " aren't distinct")
		}
		seen[value] = true
		result.Strings[index] = value
	}

	return result
}

func pickASCII(random *workloads.Xorshift) rune {
	return rune(ascii[random.Below(len(ascii))])
}

func pickTwoBytes(random *workloads.Xorshift) rune {
	return twoBytes[random.Below(len(twoBytes))]
}

func pickThreeBytes(random *workloads.Xorshift) rune {
	return threeBytes + rune(random.Below(0x5000))
}

func pickFourBytes(random *workloads.Xorshift) rune {
	return fourBytes + rune(random.Below(0x50))
}
