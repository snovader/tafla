//go:build !purego

// validBlocks checks UTF-8 16 bytes at a time with NEON, by John Keiser's and
// Daniel Lemire's "Validating UTF-8 In Less Than One Instruction Per Byte"
// (2021), as cpp/include/tafla/utf8_blocks.hpp and rust/core/src/utf8.rs do:
// each byte's high nibble and the nibbles of the byte before it index three
// tables, whose bits mark the errors that a pair of bytes can make, and the
// AND of the three is nonzero where a pair makes one. Only the continuations
// that the third and fourth bytes of a character must be lie beyond a pair,
// and they're compared on their own. A run of 64 bytes of ASCII is checked
// only for following a whole character.

// Go 1.23's assembler, which the module's go directive allows, lacks UQSUB and
// UMAXV, so they're written as the words that Go 1.27 assembles them to,
// with each instruction beside its word in Arm's operand order.

#include "textflag.h"

// The tables of the Keiser–Lemire check, as cpp/include/tafla/utf8_blocks.hpp
// lists them: the errors by the high and the low nibble of the byte before,
// by the high nibble of the byte, and the largest that each of a block's last
// 3 bytes may be where the block ends a character
DATA	tables<>+0(SB)/8, $0x0202020202020202
DATA	tables<>+8(SB)/8, $0x4915012180808080
DATA	tables<>+16(SB)/8, $0xcbcbcb8b8383a3e7
DATA	tables<>+24(SB)/8, $0xcbcbdbcbcbcbcbcb
DATA	tables<>+32(SB)/8, $0x0101010101010101
DATA	tables<>+40(SB)/8, $0x01010101babaaee6
DATA	tables<>+48(SB)/8, $0xffffffffffffffff
DATA	tables<>+56(SB)/8, $0xbfdfefffffffffff
GLOBL	tables<>(SB), RODATA|NOPTR, $64

// Indexes of VTBL that from shifts<>+count move a block's first count bytes
// to its end, after zeros
DATA	shifts<>+0(SB)/8, $0x8080808080808080
DATA	shifts<>+8(SB)/8, $0x8080808080808080
DATA	shifts<>+16(SB)/8, $0x0706050403020100
DATA	shifts<>+24(SB)/8, $0x0f0e0d0c0b0a0908
GLOBL	shifts<>(SB), RODATA|NOPTR, $32

// V16 holds the errors, V20–V22 the tables, V23 the largest last bytes,
// V24 0x0f, V25 0xe0 - 0x80, V26 0xf0 - 0x80, V27 0x80. CHECK ORs into V16
// the errors of the block in after the block prev, through V5–V10.
#define CHECK(in, prev) \
	VEXT	$15, in.B16, prev.B16, V5.B16; \
	VUSHR	$4, V5.B16, V6.B16; \
	VTBL	V6.B16, [V20.B16], V6.B16; \
	VAND	V24.B16, V5.B16, V7.B16; \
	VTBL	V7.B16, [V21.B16], V7.B16; \
	VUSHR	$4, in.B16, V8.B16; \
	VTBL	V8.B16, [V22.B16], V8.B16; \
	VAND	V6.B16, V7.B16, V6.B16; \
	VAND	V8.B16, V6.B16, V6.B16; \
	VEXT	$14, in.B16, prev.B16, V9.B16; \
	WORD	$0x6e392d29; /* UQSUB V9.16B, V9.16B, V25.16B */ \
	VEXT	$13, in.B16, prev.B16, V10.B16; \
	WORD	$0x6e3a2d4a; /* UQSUB V10.16B, V10.16B, V26.16B */ \
	VORR	V9.B16, V10.B16, V9.B16; \
	VAND	V27.B16, V9.B16, V9.B16; \
	VEOR	V9.B16, V6.B16, V6.B16; \
	VORR	V6.B16, V16.B16, V16.B16

// func validBlocks(bytes *byte, start, length int) bool
TEXT ·validBlocks(SB), NOSPLIT, $0-25
	MOVD	bytes+0(FP), R0
	MOVD	start+8(FP), R1
	MOVD	length+16(FP), R2

	// The bytes mustn't end within a character, which no block after the
	// last checks
	ADD	R2, R0, R3
	MOVBU	-1(R3), R4
	CMP	$0xc0, R4
	BHS	invalid
	MOVBU	-2(R3), R4
	CMP	$0xe0, R4
	BHS	invalid
	MOVBU	-3(R3), R4
	CMP	$0xf0, R4
	BHS	invalid

	MOVD	$tables<>(SB), R5
	VLD1	(R5), [V20.B16, V21.B16, V22.B16, V23.B16]
	VMOVI	$0x0f, V24.B16
	VMOVI	$0x60, V25.B16
	VMOVI	$0x70, V26.B16
	VMOVI	$0x80, V27.B16
	VEOR	V16.B16, V16.B16, V16.B16
	VEOR	V17.B16, V17.B16, V17.B16

	ADD	R1, R0, R6
	SUB	R1, R2, R7

loop64:
	CMP	$64, R7
	BLT	loop16
	VLD1.P	64(R6), [V0.B16, V1.B16, V2.B16, V3.B16]
	SUB	$64, R7
	VORR	V0.B16, V1.B16, V4.B16
	VORR	V2.B16, V3.B16, V5.B16
	VORR	V4.B16, V5.B16, V4.B16
	WORD	$0x6e30a884 // UMAXV B4, V4.16B
	VMOV	V4.B[0], R8
	CMP	$0x80, R8
	BHS	nonascii64
	// ASCII mustn't follow a character that the block before didn't finish
	WORD	$0x6e372e25 // UQSUB V5.16B, V17.16B, V23.16B
	VORR	V5.B16, V16.B16, V16.B16
	VMOV	V3.B16, V17.B16
	B	loop64

nonascii64:
	CHECK(V0, V17)
	CHECK(V1, V0)
	CHECK(V2, V1)
	CHECK(V3, V2)
	VMOV	V3.B16, V17.B16
	B	loop64

loop16:
	CMP	$16, R7
	BLT	tail
	VLD1.P	16(R6), [V0.B16]
	SUB	$16, R7
	CHECK(V0, V17)
	VMOV	V0.B16, V17.B16
	B	loop16

tail:
	CBZ	R7, done
	// The last 16 bytes, after the 16 before them: in fewer than 32 bytes,
	// the ASCII before start, as zeros, and the first R7 bytes of the block
	// before
	SUB	$16, R3, R9
	VLD1	(R9), [V0.B16]
	CMP	$32, R2
	BLT	short
	SUB	$32, R3, R10
	VLD1	(R10), [V1.B16]
	B	last

short:
	MOVD	$shifts<>(SB), R10
	ADD	R7, R10, R10
	VLD1	(R10), [V2.B16]
	VTBL	V2.B16, [V17.B16], V1.B16

last:
	CHECK(V0, V1)

done:
	WORD	$0x6e30aa10 // UMAXV B16, V16.16B
	VMOV	V16.B[0], R8
	CMP	$0, R8
	CSET	EQ, R8
	MOVB	R8, ret+24(FP)
	RET

invalid:
	MOVB	ZR, ret+24(FP)
	RET
