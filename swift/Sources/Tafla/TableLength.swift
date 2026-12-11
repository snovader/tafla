// How `TableBuilder` and `TableSizer` count the bytes of a table's fields.
//
// Lengths are counted in a `UInt64`, so that a 32-bit host counts lengths
// past its `Int` too, and saturate at `UInt64.max`, far past the longest
// table, so that no count or size of a field wraps them. A table is too long
// for its offsets when its length is more than its offset type's `maxValue`,
// which a saturated length always is. The builder throws for such a field at
// once, and the sizer keeps the failure for its writer, so these only count.
//
// A few counts stay written where they're used, each about as small as a
// call: a string's and a struct array's count and bytes; an array's padding,
// one expression over `Alignment.padding(at:)`, in `Field.padding(at:width:)`
// and `TableSizer.addArray(byteLength:alignment:)`, which name each other;
// and the fold of `Field.byteLength(width:)` over a vector of nested tables
// from their builders, which counts what `vectorBytes(count:width:)` and the
// items' lengths do.

/// The byte length of `count` elements of `size` bytes each, neither of
/// which may be negative, or `UInt64.max`, past any table, if it overflows
@inlinable
func length(of count: Int, size: Int) -> UInt64 {
    precondition(count >= 0, "A negative count")
    precondition(size >= 0, "A negative size")

    let (length, overflow) = UInt64(count).multipliedReportingOverflow(by: UInt64(size))
    return overflow ? .max : length
}

/// The sum of two lengths, or `UInt64.max`, past any table, if it overflows
@inlinable
func saturating(_ length: UInt64, plus other: UInt64) -> UInt64 {
    let (sum, overflow) = length.addingReportingOverflow(other)
    return overflow ? .max : sum
}

/// The bytes of a vector of `count` items, which mustn't be negative, before
/// its items: its count and the end of each item, of `width` bytes each
@inlinable
@inline(__always)
func vectorBytes(count: Int, width: Int) -> UInt64 {
    saturating(UInt64(width), plus: length(of: count, size: width))
}

/// The bytes of a vector of `count` strings whose UTF-8 is `utf8Count` bytes
/// in all, of `width`-byte offsets: its count, the end of each string, and
/// the strings' UTF-8
@inlinable
@inline(__always)
func stringVectorBytes(count: Int, utf8Count: UInt64, width: Int) -> UInt64 {
    saturating(vectorBytes(count: count, width: width), plus: utf8Count)
}

/// The byte length of the UTF-8 of `strings` together, or `UInt64.max`,
/// past any table, if it overflows
@inlinable
@inline(__always)
func utf8Count(of strings: [String]) -> UInt64 {
    var count: UInt64 = 0
    for string in strings {
        count = saturating(count, plus: UInt64(string.utf8.count))
    }
    return count
}
