//go:build !purego

// validBlocks checks UTF-8 16 bytes at a time with SSSE3, as utf8_arm64.s
// does with NEON, and as cpp/include/tafla/utf8_blocks.hpp and
// rust/core/src/utf8.rs do with SSSE3: PSHUFB looks up the tables, PALIGNR
// joins a block to the end of the one before, and PSUBUSB compares bytes.
// SSE has no shift of bytes, so a nibble is shifted as words and masked.

#include "textflag.h"

// The tables of utf8_arm64.s, and then 0x0f, 0xe0 - 0x80, 0xf0 - 0x80 and
// 0x80 in each byte, which SSE loads rather than repeats from one
DATA	tables<>+0(SB)/8, $0x0202020202020202
DATA	tables<>+8(SB)/8, $0x4915012180808080
DATA	tables<>+16(SB)/8, $0xcbcbcb8b8383a3e7
DATA	tables<>+24(SB)/8, $0xcbcbdbcbcbcbcbcb
DATA	tables<>+32(SB)/8, $0x0101010101010101
DATA	tables<>+40(SB)/8, $0x01010101babaaee6
DATA	tables<>+48(SB)/8, $0xffffffffffffffff
DATA	tables<>+56(SB)/8, $0xbfdfefffffffffff
DATA	tables<>+64(SB)/8, $0x0f0f0f0f0f0f0f0f
DATA	tables<>+72(SB)/8, $0x0f0f0f0f0f0f0f0f
DATA	tables<>+80(SB)/8, $0x6060606060606060
DATA	tables<>+88(SB)/8, $0x6060606060606060
DATA	tables<>+96(SB)/8, $0x7070707070707070
DATA	tables<>+104(SB)/8, $0x7070707070707070
DATA	tables<>+112(SB)/8, $0x8080808080808080
DATA	tables<>+120(SB)/8, $0x8080808080808080
GLOBL	tables<>(SB), RODATA|NOPTR, $128

// Indexes of PSHUFB that from shifts<>+count move a block's first count
// bytes to its end, after zeros
DATA	shifts<>+0(SB)/8, $0x8080808080808080
DATA	shifts<>+8(SB)/8, $0x8080808080808080
DATA	shifts<>+16(SB)/8, $0x0706050403020100
DATA	shifts<>+24(SB)/8, $0x0f0e0d0c0b0a0908
GLOBL	shifts<>(SB), RODATA|NOPTR, $32

// X7 holds the errors, X8–X10 the tables, X12–X15 the constants, X6 the
// block before. CHECK ORs into X7 the errors of the block in after the block
// prev, through X4, X5 and X11.
#define CHECK(in, prev) \
	MOVOU	in, X4; \
	PALIGNR	$15, prev, X4; \
	MOVOU	X4, X5; \
	PSRLW	$4, X5; \
	PAND	X12, X5; \
	MOVOU	X8, X11; \
	PSHUFB	X5, X11; \
	PAND	X12, X4; \
	MOVOU	X9, X5; \
	PSHUFB	X4, X5; \
	PAND	X5, X11; \
	MOVOU	in, X4; \
	PSRLW	$4, X4; \
	PAND	X12, X4; \
	MOVOU	X10, X5; \
	PSHUFB	X4, X5; \
	PAND	X5, X11; \
	MOVOU	in, X4; \
	PALIGNR	$14, prev, X4; \
	PSUBUSB	X13, X4; \
	MOVOU	in, X5; \
	PALIGNR	$13, prev, X5; \
	PSUBUSB	X14, X5; \
	POR	X5, X4; \
	PAND	X15, X4; \
	PXOR	X4, X11; \
	POR	X11, X7

// func validBlocks(bytes *byte, start, length int) bool
TEXT ·validBlocks(SB), NOSPLIT, $0-25
	MOVQ	bytes+0(FP), BX
	MOVQ	start+8(FP), R9
	MOVQ	length+16(FP), R10

	// The bytes mustn't end within a character, which no block after the
	// last checks
	LEAQ	(BX)(R10*1), DX
	MOVBLZX	-1(DX), AX
	CMPL	AX, $0xc0
	JAE	invalid
	MOVBLZX	-2(DX), AX
	CMPL	AX, $0xe0
	JAE	invalid
	MOVBLZX	-3(DX), AX
	CMPL	AX, $0xf0
	JAE	invalid

	LEAQ	tables<>(SB), R8
	MOVOU	0(R8), X8
	MOVOU	16(R8), X9
	MOVOU	32(R8), X10
	MOVOU	64(R8), X12
	MOVOU	80(R8), X13
	MOVOU	96(R8), X14
	MOVOU	112(R8), X15
	PXOR	X7, X7
	PXOR	X6, X6

	LEAQ	(BX)(R9*1), SI
	MOVQ	R10, CX
	SUBQ	R9, CX

loop64:
	CMPQ	CX, $64
	JLT	loop16
	MOVOU	0(SI), X0
	MOVOU	16(SI), X1
	MOVOU	32(SI), X2
	MOVOU	48(SI), X3
	ADDQ	$64, SI
	SUBQ	$64, CX
	MOVOU	X0, X4
	POR	X1, X4
	MOVOU	X2, X5
	POR	X3, X5
	POR	X5, X4
	PMOVMSKB	X4, AX
	TESTL	AX, AX
	JNZ	nonascii64
	// ASCII mustn't follow a character that the block before didn't finish
	MOVOU	48(R8), X4
	MOVOU	X6, X5
	PSUBUSB	X4, X5
	POR	X5, X7
	MOVOU	X3, X6
	JMP	loop64

nonascii64:
	CHECK(X0, X6)
	CHECK(X1, X0)
	CHECK(X2, X1)
	CHECK(X3, X2)
	MOVOU	X3, X6
	JMP	loop64

loop16:
	CMPQ	CX, $16
	JLT	tail
	MOVOU	(SI), X0
	ADDQ	$16, SI
	SUBQ	$16, CX
	CHECK(X0, X6)
	MOVOU	X0, X6
	JMP	loop16

tail:
	TESTQ	CX, CX
	JZ	done
	// The last 16 bytes, after the 16 before them: in fewer than 32 bytes,
	// the ASCII before start, as zeros, and the first CX bytes of the block
	// before
	MOVOU	-16(DX), X0
	CMPQ	R10, $32
	JLT	short
	MOVOU	-32(DX), X1
	JMP	last

short:
	LEAQ	shifts<>(SB), AX
	ADDQ	CX, AX
	MOVOU	(AX), X2
	MOVOU	X6, X1
	PSHUFB	X2, X1

last:
	CHECK(X0, X1)

done:
	PXOR	X4, X4
	PCMPEQB	X7, X4
	PMOVMSKB	X4, AX
	CMPL	AX, $0xffff
	SETEQ	ret+24(FP)
	RET

invalid:
	MOVB	$0, ret+24(FP)
	RET

// func hasSSSE3() bool
TEXT ·hasSSSE3(SB), NOSPLIT, $0-1
	MOVL	$1, AX
	XORL	CX, CX
	CPUID
	SHRL	$9, CX
	ANDL	$1, CX
	MOVB	CX, ret+0(FP)
	RET
