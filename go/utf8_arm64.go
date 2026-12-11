//go:build !purego

package tafla

// hasBlocks is whether validBlocks can run on the host. NEON is part of
// arm64's base instruction set.
const hasBlocks = true
