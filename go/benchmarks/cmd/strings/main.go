// Command strings times how tafla and the other libraries write and read
// tables of 16 distinct strings of one shape, interleaved, with an A/A copy
// of tafla's, writes every round as JSON with -json, for
// typescript/benchmarks/report, and prints each shape's encoded size.
// README.md describes the suite.
//
//	go run ./cmd/strings [-run regexp] [-rounds n] [-warmup n] [-sample duration] [-quick] [-json path]
package main

import (
	"fmt"
	"os"
	"runtime"
	"time"

	"github.com/snovader/tafla/go/benchmarks/harness"
	"github.com/snovader/tafla/go/benchmarks/stringtables"
)

// The results of the timed calls, which the loops store so that the
// compiler can't leave the calls out
var (
	sinkBytes   []byte
	sinkStrings stringtables.Strings
	sinkErr     error
)

// benchmark is a row of the report: an operation on a shape, and each
// codec's variant of it
type benchmark struct {
	name     string
	variants []harness.Variant
}

func main() {
	command := harness.ParseFlags()
	options, selected := command.Options, command.Selected

	codecs := stringtables.Codecs()
	if err := check(codecs); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

	fmt.Printf("%s on %s/%s, %d CPUs\n", runtime.Version(), runtime.GOOS, runtime.GOARCH, runtime.NumCPU())
	fmt.Printf("Start: %s\n", harness.Uptime())
	started := time.Now()

	run := harness.NewRun("strings", options)
	for _, shape := range stringtables.Shapes {
		for _, benchmark := range benchmarks(codecs, shape) {
			if !selected.MatchString(benchmark.name) {
				continue
			}

			measurements := harness.Measure(benchmark.variants, options)
			run.Add(harness.Result{Name: benchmark.name, Measurements: measurements})
		}
	}

	fmt.Printf("End: %s\n", harness.Uptime())
	fmt.Printf("Took %s, at least %d rounds of %s after %d warm-up rounds\n\n",
		time.Since(started).Round(time.Second), options.Rounds, options.SampleTime, options.WarmupRounds)
	if err := run.Finish(command.JSON); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	printSizes(codecs)

	runtime.KeepAlive(sinkBytes)
	runtime.KeepAlive(sinkStrings)
	runtime.KeepAlive(sinkErr)
}

// check checks that every codec reads back exactly what it wrote of every
// shape, before any is timed
func check(codecs []stringtables.Codec) error {
	for _, codec := range codecs {
		for _, shape := range stringtables.Shapes {
			if err := stringtables.Check(codec, shape); err != nil {
				return err
			}
		}
	}

	return nil
}

// benchmarks returns a shape's benchmarks: writing its strings and reading
// them back, each with every codec
func benchmarks(codecs []stringtables.Codec, shape stringtables.Shape) []benchmark {
	prefix := fmt.Sprintf("%d × %s", stringtables.Count, shape.Name)
	serialize := benchmark{name: prefix + ": serialize"}
	deserialize := benchmark{name: prefix + ": deserialize"}

	strings := &shape.Strings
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
	}

	return []benchmark{serialize, deserialize}
}

// printSizes prints the bytes of each shape with each codec, as a table of
// Markdown
func printSizes(codecs []stringtables.Codec) {
	fmt.Println()
	fmt.Println("Encoded size in bytes:")
	fmt.Println()
	fmt.Print("| Strings |")
	for _, codec := range codecs {
		fmt.Printf(" %s |", codec.Name())
	}
	fmt.Println()
	fmt.Print("| --- |")
	for range codecs {
		fmt.Print(" ---: |")
	}
	fmt.Println()

	for _, shape := range stringtables.Shapes {
		fmt.Printf("| %d × %s |", stringtables.Count, shape.Name)
		for _, codec := range codecs {
			bytes, _ := codec.Serialize(&shape.Strings)
			fmt.Printf(" %s |", harness.Thousands(len(bytes)))
		}
		fmt.Println()
	}
}
