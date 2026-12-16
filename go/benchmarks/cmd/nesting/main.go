// Command nesting times how tafla's TableBuilder writes tables nested in
// one another, from a builder for every table and in place, interleaved,
// with an A/A copy of the builders', and writes every round as JSON with
// -json, for typescript/benchmarks/report. The long shape, the vector of
// 100,000 tables of a uint32, runs only with -long. README.md describes the
// suite.
//
//	go run ./cmd/nesting [-run regexp] [-long] [-rounds n] [-warmup n] [-sample duration] [-quick] [-json path]
package main

import (
	"flag"
	"fmt"
	"os"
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
	long := flag.Bool("long", false, "runs the long shape too: the vector of 100,000 tables of a uint32")
	command := harness.ParseFlags()
	options, selected := command.Options, command.Selected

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
	fmt.Printf("Start: %s\n", harness.Uptime())
	started := time.Now()

	run := harness.NewRun("nesting", options)
	for _, shape := range shapes {
		measurements := harness.Measure(variants(shape), options)
		run.Add(harness.Result{Name: shape.Name, Measurements: measurements})
	}

	fmt.Printf("End: %s\n", harness.Uptime())
	fmt.Printf("Took %s, at least %d rounds of %s after %d warm-up rounds\n\n",
		time.Since(started).Round(time.Second), options.Rounds, options.SampleTime, options.WarmupRounds)
	if err := run.Finish(command.JSON); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}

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
