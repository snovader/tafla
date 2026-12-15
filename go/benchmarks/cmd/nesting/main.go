// Command nesting times how tafla's TableBuilder writes tables nested in
// one another, from a builder for every table and in place, interleaved, and
// prints each benchmark's fastest call, its ratio to the builders', the
// median call and what a call allocates. The long shape, the vector of
// 100,000 tables of a uint32, runs only with -long. README.md describes the
// suite.
//
//	go run ./cmd/nesting [-run regexp] [-long] [-rounds n] [-warmup n] [-sample duration] [-quick]
package main

import (
	"flag"
	"fmt"
	"os"
	"regexp"
	"runtime"
	"time"

	"github.com/snovader/tafla/go/benchmarks/harness"
	"github.com/snovader/tafla/go/benchmarks/nesting"
)

// The results of the timed calls, which the loops store so that the
// compiler can't leave the calls out
var (
	sinkBytes []byte
	sinkErr   error
)

func main() {
	run := flag.String("run", "", "a regular expression of the benchmarks to run")
	long := flag.Bool("long", false, "runs the long shape too: the vector of 100,000 tables of a uint32")
	rounds := flag.Int("rounds", 30, "the timed rounds of each benchmark")
	warmup := flag.Int("warmup", 3, "the warm-up rounds of each benchmark")
	sample := flag.Duration("sample", 20*time.Millisecond, "the time of a round of a variant")
	quick := flag.Bool("quick", false, "runs each benchmark briefly, to check that it works, but the long shape only with -long")
	flag.Parse()

	options := harness.Options{Rounds: *rounds, WarmupRounds: *warmup, SampleTime: *sample}
	if *quick {
		options = harness.Options{Rounds: 2, WarmupRounds: 0, SampleTime: time.Millisecond}
	}
	selected := regexp.MustCompile(*run)

	var shapes []nesting.Shape
	for _, shape := range nesting.Shapes {
		if (*long || !shape.Long) && selected.MatchString(shape.Name) {
			shapes = append(shapes, shape)
		}
	}
	if err := check(shapes); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

	fmt.Printf("%s on %s/%s, %d CPUs\n", runtime.Version(), runtime.GOOS, runtime.GOARCH, runtime.NumCPU())
	fmt.Printf("Start: %s", harness.Uptime())
	started := time.Now()

	var results []harness.Result
	for _, shape := range shapes {
		measurements := harness.Measure(variants(shape), options)
		results = append(results, harness.Result{Name: shape.Name, Measurements: measurements})
		fmt.Fprintf(os.Stderr, "%s: %s\n", shape.Name, harness.Summary(measurements))
	}

	fmt.Printf("End: %s", harness.Uptime())
	fmt.Printf("Took %s, %d rounds of %s after %d warm-up rounds\n\n",
		time.Since(started).Round(time.Second), options.Rounds, options.SampleTime, options.WarmupRounds)
	harness.Report(results)

	runtime.KeepAlive(sinkBytes)
	runtime.KeepAlive(sinkErr)
}

// check checks that every way writes the same bytes of each shape, which
// read back as the shape, before any is timed
func check(shapes []nesting.Shape) error {
	for _, shape := range shapes {
		if err := nesting.Check(shape); err != nil {
			return err
		}
	}

	return nil
}

// variants returns a variant of a shape's benchmark for each way to write
// it, each with a loop of its own
func variants(shape nesting.Shape) []harness.Variant {
	variants := make([]harness.Variant, len(shape.Ways))
	for index, way := range shape.Ways {
		write := way.Write
		variants[index] = harness.Variant{Name: way.Name, Loop: func(n int) {
			for range n {
				sinkBytes, sinkErr = write()
			}
		}}
	}

	return variants
}
