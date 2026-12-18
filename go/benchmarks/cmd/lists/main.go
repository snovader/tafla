// Command lists times how tafla-gen's code writes and reads lists of 10, 100
// and 10,000 strings, as a vector of strings and as a vector of tables of
// one string each, interleaved, with an A/A copy of the vector of strings,
// writes every round as JSON with -json, for typescript/benchmarks/report,
// and prints each list's encoded size. README.md describes the suite.
//
//	go run ./cmd/lists [-run regexp] [-rounds n] [-warmup n] [-sample duration] [-quick] [-json path]
package main

import (
	"fmt"
	"os"
	"runtime"

	"github.com/snovader/tafla/go/benchmarks/harness"
	"github.com/snovader/tafla/go/benchmarks/stringlists"
)

// The results of the timed calls, which the loops store so that the
// compiler can't leave the calls out
var (
	sinkBytes   []byte
	sinkStrings []string
	sinkString  string
	sinkErr     error
)

// benchmark is a row of the report: an operation on a list, and each way's
// variant of it
type benchmark struct {
	name     string
	variants []harness.Variant
}

func main() {
	command := harness.ParseFlags()

	codecs := stringlists.Codecs()
	if err := check(codecs); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

	run := command.Start("lists")
	for _, shape := range stringlists.Shapes {
		for _, benchmark := range benchmarks(codecs, shape) {
			run.Measure(benchmark.name, benchmark.variants)
		}
	}

	if err := run.Finish(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	printSizes(codecs)

	runtime.KeepAlive(sinkBytes)
	runtime.KeepAlive(sinkStrings)
	runtime.KeepAlive(sinkString)
	runtime.KeepAlive(sinkErr)
}

// check checks that every way reads back exactly what it wrote of every
// list, before any is timed
func check(codecs []stringlists.Codec) error {
	for _, codec := range codecs {
		for _, shape := range stringlists.Shapes {
			if err := stringlists.Check(codec, shape); err != nil {
				return err
			}
		}
	}

	return nil
}

// benchmarks returns a list's benchmarks: writing it, reading every string
// and reading the last string, each in every way
func benchmarks(codecs []stringlists.Codec, shape stringlists.Shape) []benchmark {
	serialize := benchmark{name: shape.Name + ": serialize"}
	deserialize := benchmark{name: shape.Name + ": deserialize"}
	readLast := benchmark{name: shape.Name + ": read the last string"}

	strings := shape.Strings
	for _, codec := range codecs {
		bytes, _ := codec.Serialize(strings)

		serialize.variants = append(serialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = codec.Serialize(strings)
			}
		}})
		deserialize.variants = append(deserialize.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkStrings, sinkErr = codec.Deserialize(bytes)
			}
		}})
		readLast.variants = append(readLast.variants, harness.Variant{Name: codec.Name(), Loop: func(n int) {
			for range n {
				sinkString, sinkErr = codec.ReadLast(bytes)
			}
		}})
	}

	return []benchmark{serialize, deserialize, readLast}
}

// printSizes prints the bytes of each list in each way, as a table of
// Markdown
func printSizes(codecs []stringlists.Codec) {
	fmt.Println()
	fmt.Println("Encoded size in bytes:")
	fmt.Println()
	fmt.Print("| List |")
	for _, codec := range codecs {
		fmt.Printf(" %s |", codec.Name())
	}
	fmt.Println()
	fmt.Print("| --- |")
	for range codecs {
		fmt.Print(" ---: |")
	}
	fmt.Println()

	for _, shape := range stringlists.Shapes {
		fmt.Printf("| %s |", shape.Name)
		for _, codec := range codecs {
			bytes, _ := codec.Serialize(shape.Strings)
			fmt.Printf(" %s |", harness.Thousands(len(bytes)))
		}
		fmt.Println()
	}
}
