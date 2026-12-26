package tafla

import "unsafe"

// StructsInPlace returns bytes, which [TableReader.GetStructArray] read, as
// structs in place, and true, or nil and false when they aren't aligned to S
// in memory, the host is big-endian, or the build has the tag
// tafla_portable. An empty array, and structs of single bytes in any build,
// are always in place. The slice shares the bytes, so it changes when they
// do, and writing to it writes to them.
//
// It's for the code that tafla-gen generates, which calls it only for a
// struct S of numbers whose fields lie in memory, on every platform, as its
// scalars lie in its bytes, so that its size is theirs, and only with bytes
// of a whole number of structs. Any other S reads memory as a type that it
// doesn't hold.
func StructsInPlace[S any](bytes []byte) ([]S, bool) {
	var zero S
	if len(bytes) == 0 {
		return []S{}, true
	}
	if !hostLittleEndian && unsafe.Alignof(zero) > 1 {
		return nil, false
	}

	pointer := unsafe.Pointer(unsafe.SliceData(bytes))
	if uintptr(pointer)%unsafe.Alignof(zero) != 0 {
		return nil, false
	}

	return unsafe.Slice((*S)(pointer), uintptr(len(bytes))/unsafe.Sizeof(zero)), true
}

// CopyStructs copies values, as they lie in memory, into bytes, which
// [TableWriter.ReserveStructArray] returned for exactly that many structs,
// and returns true. On a big-endian host, and in a build with the tag
// tafla_portable, it writes nothing and returns false, unless the structs
// are of single bytes, and the caller then writes each struct's scalars. The
// bytes needn't be aligned to S in memory, as [StructsInPlace] needs them to
// be, so a table appended after bytes of any length is written as fast.
//
// It's for the code that tafla-gen generates, which calls it only for a
// struct S that StructsInPlace can read: one of numbers whose fields lie in
// memory, on every platform, as its scalars lie in its bytes, so that it has
// no padding. Any other S writes its padding, and its scalars out of place.
func CopyStructs[S any](bytes []byte, values []S) bool {
	var zero S
	if !hostLittleEndian && unsafe.Alignof(zero) > 1 {
		return false
	}

	pointer := (*byte)(unsafe.Pointer(unsafe.SliceData(values)))
	copy(bytes, unsafe.Slice(pointer, uintptr(len(values))*unsafe.Sizeof(zero)))

	return true
}
