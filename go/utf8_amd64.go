//go:build !purego

package tafla

// hasBlocks is whether validBlocks can run on the host, which needs SSSE3.
// Go's base amd64, GOAMD64=v1, doesn't guarantee it, and some processors of
// before 2011 lack it, so CPUID tells, once, rather than a build tag:
// golang.org/x/sys/cpu would be a dependency, and Go's own detection is
// internal.
var hasBlocks = hasSSSE3()

// hasSSSE3 reports whether the processor has SSSE3, by CPUID.
func hasSSSE3() bool
