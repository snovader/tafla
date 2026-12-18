package harness

import (
	"flag"
	"regexp"
	"time"
)

// Command is what a benchmark command's flags select: the benchmarks, how
// long each variant runs, and where the run's JSON goes.
type Command struct {
	Options  Options
	Selected *regexp.Regexp
	// JSON is the path that the run's JSON is written to, or empty for none.
	JSON string
}

// ParseFlags defines the flags that every benchmark command takes, after
// any of the command's own, and parses the command line.
func ParseFlags() Command {
	run := flag.String("run", "", "a regular expression of the benchmarks to run")
	rounds := flag.Int("rounds", 30, "the timed rounds of each benchmark, at least: they're whole rotations of the variants' order")
	warmup := flag.Int("warmup", 3, "the warm-up rounds of each benchmark")
	sample := flag.Duration("sample", 20*time.Millisecond, "the time of a round of a variant")
	quick := flag.Bool("quick", false, "runs every benchmark briefly, to check that it works")
	json := flag.String("json", "", "writes every round as JSON to a file, for typescript/benchmarks/report")
	flag.Parse()

	options := Options{Rounds: *rounds, WarmupRounds: *warmup, SampleTime: *sample}
	if *quick {
		options = Options{Rounds: 2, WarmupRounds: 0, SampleTime: time.Millisecond}
	}

	return Command{Options: options, Selected: regexp.MustCompile(*run), JSON: *json}
}
