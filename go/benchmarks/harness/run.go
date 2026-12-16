package harness

import (
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"runtime"
	"strings"
	"time"
)

// Result is a benchmark's measurements: a workload's operation, and each
// variant's measurement of it, the first the one that the others are
// compared with, and the last the first's A/A copy.
type Result struct {
	Name         string
	Measurements []Measurement
}

// Run is a process's run of a suite's benchmarks, as -json writes it for the
// shared reporter of typescript/benchmarks/report, which describes its
// fields. Its groups are benk's RecordedGroups, with the mallocs of a call
// beside its bytes.
type Run struct {
	Schema   int        `json:"schema"`
	Revision string     `json:"revision"`
	Build    string     `json:"build"`
	Suite    string     `json:"suite"`
	Runtime  runRuntime `json:"runtime"`
	Options  runOptions `json:"options"`
	// Load is uptime's line before the first benchmark and after the last.
	Load   [2]string  `json:"load"`
	Groups []runGroup `json:"groups"`
}

// The schema of Run, which the reporter checks
const runSchema = 2

type runRuntime struct {
	Name     string `json:"name"`
	Version  string `json:"version"`
	Platform string `json:"platform"`
	Arch     string `json:"arch"`
	CPUs     int    `json:"cpus"`
}

type runOptions struct {
	Rounds       int `json:"rounds"`
	WarmupRounds int `json:"warmupRounds"`
	// SampleTime is in milliseconds, as benk's.
	SampleTime float64 `json:"sampleTime"`
}

type runGroup struct {
	Name     string       `json:"name"`
	Variants []runVariant `json:"variants"`
}

type runVariant struct {
	Name        string    `json:"name"`
	AA          bool      `json:"aa"`
	Repetitions int       `json:"repetitions"`
	Samples     []float64 `json:"samples"`
	Positions   []int     `json:"positions"`
	HeapBytes   float64   `json:"heapBytes"`
	Allocations float64   `json:"allocations"`
}

// NewRun starts a run of a suite, with the machine's load now.
func NewRun(suite string, options Options) *Run {
	return &Run{
		Schema:   runSchema,
		Revision: os.Getenv("TAFLA_REVISION"),
		Build:    os.Getenv("TAFLA_BUILD"),
		Suite:    suite,
		Runtime: runRuntime{
			Name:     "Go",
			Version:  runtime.Version(),
			Platform: runtime.GOOS,
			Arch:     runtime.GOARCH,
			CPUs:     runtime.NumCPU(),
		},
		Options: runOptions{
			Rounds:       options.Rounds,
			WarmupRounds: options.WarmupRounds,
			SampleTime:   float64(options.SampleTime) / float64(time.Millisecond),
		},
		Load: [2]string{Uptime()},
	}
}

// Add records a benchmark's measurements, and prints each variant's fastest
// round on stderr, to follow the run.
func (run *Run) Add(result Result) {
	group := runGroup{Name: result.Name, Variants: make([]runVariant, len(result.Measurements))}
	for index, measurement := range result.Measurements {
		group.Variants[index] = runVariant{
			Name:        measurement.Name,
			AA:          measurement.AA,
			Repetitions: measurement.Repetitions,
			Samples:     measurement.Samples,
			Positions:   measurement.Positions,
			HeapBytes:   measurement.Bytes,
			Allocations: measurement.Allocations,
		}
	}

	run.Groups = append(run.Groups, group)
	fmt.Fprintf(os.Stderr, "%s: %s\n", result.Name, summary(result.Measurements))
}

// Finish records the machine's load at the end, and writes the run as JSON
// to path, unless it's empty.
func (run *Run) Finish(path string) error {
	run.Load[1] = Uptime()
	if path == "" {
		return nil
	}

	encoded, err := json.Marshal(run)
	if err != nil {
		return err
	}

	return os.WriteFile(path, encoded, 0o644)
}

// summary returns each variant's fastest round, on one line.
func summary(measurements []Measurement) string {
	parts := make([]string, len(measurements))
	for index, measurement := range measurements {
		parts[index] = fmt.Sprintf("%s %.4g ns", measurement.Name, measurement.Fastest())
	}

	return strings.Join(parts, ", ")
}

// Thousands returns an integer with a comma between each group of three
// digits, as the benchmarks' names write their counts: 100,000.
func Thousands(value int) string {
	digits := fmt.Sprint(value)
	var grouped strings.Builder
	for index, digit := range digits {
		if index > 0 && (len(digits)-index)%3 == 0 {
			grouped.WriteByte(',')
		}
		grouped.WriteRune(digit)
	}

	return grouped.String()
}

// Uptime returns uptime's line, with the load averages.
func Uptime() string {
	output, err := exec.Command("uptime").Output()
	if err != nil {
		return err.Error()
	}

	return strings.TrimSpace(string(output))
}
