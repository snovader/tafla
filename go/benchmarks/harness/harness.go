// Package harness times variants of a benchmark interleaved, as the other
// languages' comparisons do, rather than one after another, as go test
// -bench does, and records every round, which the shared reporter of
// typescript/benchmarks/report compares, as benk compares its own.
package harness

import (
	"runtime"
	"slices"
	"time"
)

// Variant is one library's way to do a benchmark's work.
type Variant struct {
	Name string
	// Loop does the work n times, keeping each result alive, in a loop of
	// the variant's own, which calls the library's code directly
	Loop func(n int)
}

// Measurement is a variant's rounds, and what a call allocates.
type Measurement struct {
	Name string
	// AA marks the A/A copy of the benchmark's first variant, which Measure
	// adds, and whose ratio to the first shows the harness's noise.
	AA bool
	// Repetitions are the calls in each round.
	Repetitions int
	// Samples are each round's time per call in nanoseconds, in the rounds'
	// order. They're fractions, since a call can take less than a
	// nanosecond, and the time of one rounds to a whole nanosecond.
	Samples []float64
	// Positions are the variant's position in each round, from 0.
	Positions []int
	// Allocations and Bytes are what a call allocates on Go's heap, the
	// mallocs and the bytes they ask for.
	Allocations, Bytes float64
}

// Fastest returns the fastest round's time per call, in nanoseconds.
func (measurement Measurement) Fastest() float64 {
	return slices.Min(measurement.Samples)
}

// Options set how long each variant runs.
type Options struct {
	// Rounds are the timed rounds, at least: Measure times whole rotations
	// of the variants' order.
	Rounds       int
	WarmupRounds int
	// SampleTime is the time that one round of one variant should take.
	SampleTime time.Duration
}

// Measure times the variants, and an A/A copy of the first, interleaved:
// every round runs each of them once, in an order that rotates, so that
// each variant takes each position, and follows each other variant, equally
// often, as benk's rotation() orders them. Load from other processes then
// slows every variant alike, and only for some rounds, and so does what a
// variant leaves to the one after it. Each round starts after a garbage
// collection, as go test's benchmarks do, so that one variant's garbage
// doesn't slow another, and the collections that a variant's allocations
// cause within the round count as its own.
//
// A round of a variant repeats its call for about SampleTime. The
// repetitions are counted from the variant's first calls, and then again
// from its fastest warm-up round. Then it counts what each variant's calls
// allocate, apart from the timed rounds.
func Measure(variants []Variant, options Options) []Measurement {
	variants = append(slices.Clip(variants), Variant{Name: variants[0].Name + " A/A", Loop: variants[0].Loop})
	orders := rotation(len(variants))

	repetitions := make([]int, len(variants))
	for index, variant := range variants {
		repetitions[index] = calibrate(variant, options.SampleTime)
	}

	if options.WarmupRounds > 0 {
		warm, _ := rounds(variants, repetitions, orders, options.WarmupRounds)
		for index, samples := range warm {
			repetitions[index] = repetitionsOf(slices.Min(samples), options.SampleTime)
		}
	}

	count := (options.Rounds + len(orders) - 1) / len(orders) * len(orders)
	samples, positions := rounds(variants, repetitions, orders, count)

	measurements := make([]Measurement, len(variants))
	for index, variant := range variants {
		allocations, bytes := allocated(variant, repetitions[index])

		measurements[index] = Measurement{
			Name:        variant.Name,
			AA:          index == len(variants)-1,
			Repetitions: repetitions[index],
			Samples:     samples[index],
			Positions:   positions[index],
			Allocations: allocations,
			Bytes:       bytes,
		}
	}

	return measurements
}

// rounds runs count rounds of the variants, each once a round, in the
// orders of a rotation, one after another, and returns each one's time per
// call in every round, in nanoseconds, and its position in every round
func rounds(variants []Variant, repetitions []int, orders [][]int, count int) (samples [][]float64, positions [][]int) {
	samples = make([][]float64, len(variants))
	positions = make([][]int, len(variants))

	for round := range count {
		for position, index := range orders[round%len(orders)] {
			samples[index] = append(samples[index], perCall(variants[index], repetitions[index]))
			positions[index] = append(positions[index], position)
		}
	}

	return samples, positions
}

// rotation returns the orders of count variants, one a round, as a balanced
// Latin square, Williams' design, as benk's rotation() does: over its rounds,
// every variant takes every position equally often, and runs straight after
// every other variant equally often. The first order is 0, 1, count − 1, 2,
// count − 2, …, and each next one adds 1 to every variant's number, modulo
// count. With an odd count, the orders run in reverse as well.
func rotation(count int) [][]int {
	first := make([]int, count)
	for position := 1; position < count; position++ {
		step := (position + 1) / 2
		if position%2 == 1 {
			first[position] = step
		} else {
			first[position] = count - step
		}
	}

	orders := make([][]int, count)
	for shift := range orders {
		orders[shift] = make([]int, count)
		for position, variant := range first {
			orders[shift][position] = (variant + shift) % count
		}
	}

	if count%2 == 1 {
		for _, order := range orders[:count] {
			reversed := slices.Clone(order)
			slices.Reverse(reversed)
			orders = append(orders, reversed)
		}
	}

	return orders
}

// perCall returns the time per call of n calls of a variant, in
// nanoseconds, after a garbage collection
func perCall(variant Variant, n int) float64 {
	runtime.GC()

	start := time.Now()
	variant.Loop(n)
	elapsed := time.Since(start)

	return float64(elapsed) / float64(n)
}

// calibrate counts the repetitions that take about sampleTime, from calls
// that take at least a tenth of it
func calibrate(variant Variant, sampleTime time.Duration) int {
	for n := 1; ; n *= 2 {
		start := time.Now()
		variant.Loop(n)
		if elapsed := time.Since(start); elapsed >= sampleTime/10 {
			return repetitionsOf(float64(elapsed)/float64(n), sampleTime)
		}
	}
}

// repetitionsOf returns the calls of perCall nanoseconds that take about
// sampleTime
func repetitionsOf(perCall float64, sampleTime time.Duration) int {
	return max(1, int(float64(sampleTime)/max(perCall, 1)))
}

// allocated returns the mallocs and bytes per call of n calls, the fewest of
// a few samples
func allocated(variant Variant, n int) (allocations, bytes float64) {
	allocations, bytes = -1, -1
	var before, after runtime.MemStats

	for range 3 {
		runtime.GC()
		runtime.ReadMemStats(&before)
		variant.Loop(n)
		runtime.ReadMemStats(&after)

		sampleAllocations := float64(after.Mallocs-before.Mallocs) / float64(n)
		sampleBytes := float64(after.TotalAlloc-before.TotalAlloc) / float64(n)
		if allocations < 0 || sampleAllocations < allocations {
			allocations, bytes = sampleAllocations, sampleBytes
		}
	}

	return allocations, bytes
}
