package harness_test

import (
	"fmt"
	"runtime"
	"testing"
	"time"

	"github.com/snovader/tafla/go/benchmarks/harness"
)

// variants returns count variants whose loops take longer as calibration increases n
func variants(count int) []harness.Variant {
	variants := make([]harness.Variant, count)
	for index := range variants {
		variants[index] = harness.Variant{Name: fmt.Sprint("v", index), Loop: func(n int) {
			for range n {
				runtime.KeepAlive(index)
			}
		}}
	}

	return variants
}

var quick = harness.Options{Rounds: 5, WarmupRounds: 1, SampleTime: 10 * time.Microsecond}

func TestMeasureAddsAnAACopyOfTheFirst(t *testing.T) {
	measurements := harness.Measure(variants(3), quick)

	names := make([]string, len(measurements))
	for index, measurement := range measurements {
		names[index] = measurement.Name
		if measurement.AA != (index == len(measurements)-1) {
			t.Errorf("%s: AA is %t", measurement.Name, measurement.AA)
		}
	}
	if fmt.Sprint(names) != "[v0 v1 v2 v0 A/A]" {
		t.Errorf("got variants %v", names)
	}
}

// Over the rounds, which are whole rotations, each variant takes each
// position equally often, and runs straight after each other variant
// equally often, so that neither biases one variant against another. The
// alternating order that the harness used before fails this: with three
// variants, the middle one never runs first.
func TestMeasureRotatesTheOrderOfEachRound(t *testing.T) {
	for count := 1; count <= 8; count++ {
		measurements := harness.Measure(variants(count), quick)
		total := len(measurements)
		rounds := len(measurements[0].Positions)

		orders := total
		if total%2 == 1 {
			orders = 2 * total
		}
		if total == 1 {
			orders = 1
		}
		if rounds%orders != 0 || rounds < quick.Rounds {
			t.Fatalf("%d variants: %d rounds, not whole rotations of %d orders", total, rounds, orders)
		}

		positions := make(map[[2]int]int)
		follows := make(map[[2]int]int)
		for round := range rounds {
			order := make([]int, total)
			for index, measurement := range measurements {
				if len(measurement.Samples) != rounds {
					t.Fatalf("%s has %d samples of %d rounds", measurement.Name, len(measurement.Samples), rounds)
				}
				order[measurement.Positions[round]] = index
				positions[[2]int{index, measurement.Positions[round]}]++
			}
			for position := 1; position < total; position++ {
				follows[[2]int{order[position-1], order[position]}]++
			}
		}

		for index := range total {
			for other := range total {
				if positions[[2]int{index, other}] != rounds/total {
					t.Errorf("%d variants: variant %d took position %d in %d of %d rounds", total, index, other, positions[[2]int{index, other}], rounds)
				}
				if index != other && follows[[2]int{index, other}] != follows[[2]int{0, 1}] {
					t.Errorf("%d variants: variant %d ran straight before %d %d times, and 0 before 1 %d times", total, index, other, follows[[2]int{index, other}], follows[[2]int{0, 1}])
				}
			}
		}
	}
}
