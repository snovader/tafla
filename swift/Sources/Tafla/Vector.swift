/// A vector read from a table: its items, which are tables.
///
/// The vector holds its count, the end of each item, counted from the
/// vector's position, and then the items. `TableReader.vector(at:)` checks that
/// the ends lie within the bytes, and each item is checked when it's read,
/// so reading one can throw. ``item(at:)`` and ``itemInPlace(at:)`` find any
/// item from its end and the one before it, without reading the others.
///
/// An item that has no header and its parent's offset type is read in
/// place: from the bytes that ``itemInPlace(at:)`` returns, which start where
/// it does and end where its parent's do, with a `TableReader` of its parent's
/// offset type, at position 0. Its reads may reach past its end, as those of
/// any table read in place may. Any other item is read as a table of its
/// own, from the bytes that ``item(at:)`` returns, with a `TableReader` of its
/// own layout.
///
/// Like the `TableReader` that it's read from, a vector and its items' bytes
/// can't outlive the bytes that the reader reads.
public struct Vector: ~Escapable {
    /// The bytes of the reader that the vector lies in
    @usableFromInline
    let bytes: RawSpan
    /// The vector's position in the bytes, which is its count's
    @usableFromInline
    let position: Int
    /// The number of items
    public let count: Int
    @usableFromInline
    let offsetType: OffsetType

    /// Views `count` items at `position` in `bytes`, which must have been
    /// checked to hold the count and the ends
    @inlinable
    @_lifetime(copy bytes)
    init(bytes: RawSpan, position: Int, count: Int, offsetType: OffsetType) {
        self.bytes = bytes
        self.position = position
        self.count = count
        self.offsetType = offsetType
    }

    @inlinable
    public var isEmpty: Bool { count == 0 }

    /// The indices of the items, from 0 to ``count``
    @inlinable
    public var indices: Range<Int> { 0..<count }

    /// Returns the bytes of item `index`, from its start to its end, to read
    /// it as a table of its own. Only the ends of the item and the one before
    /// it are read. `index` must be one of ``indices``: an index outside them
    /// is a programming error, which stops the program, as `Array`'s
    /// subscript does.
    ///
    /// Throws ``DecodeError/itemEndsBeforeStart(start:end:)`` if the item ends
    /// before the item before it, or
    /// ``DecodeError/outOfRange(position:byteLength:available:)`` if it ends
    /// past the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func item(at index: Int) throws(DecodeError) -> RawSpan {
        let (start, end) = try bounds(of: index)
        return bytes.extracting(unchecked: Range(uncheckedBounds: (start, end)))
    }

    /// Returns the bytes of item `index` to read it in place, from its start
    /// to the end of the reader's bytes. Only the ends of the item and the
    /// one before it are read. `index` must be one of ``indices``, as for
    /// ``item(at:)``.
    ///
    /// Throws as ``item(at:)`` does.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func itemInPlace(at index: Int) throws(DecodeError) -> RawSpan {
        let (start, _) = try bounds(of: index)
        return bytes.extracting(unchecked: Range(uncheckedBounds: (start, bytes.byteCount)))
    }

    /// Returns the bytes of item `index`, a table without a header whose
    /// offset type is `offsetType`: those of ``itemInPlace(at:)`` when that's
    /// the vector's own offset type, and otherwise those of ``item(at:)``,
    /// which end where the item does, so that a table with another offset
    /// type than the vector's table is never read past its end. It's for a
    /// table that vectors of different offset types hold, as generated code
    /// reads one, where both are constants and the choice folds away.
    /// `index` must be one of ``indices``, as for ``item(at:)``.
    ///
    /// Throws as ``item(at:)`` does.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func item(at index: Int, offsetType: OffsetType) throws(DecodeError) -> RawSpan {
        if offsetType == self.offsetType {
            return try itemInPlace(at: index)
        }
        return try item(at: index)
    }

    /// Where item `index` starts and ends in the bytes, which it lies within:
    /// its start is at most its end, which is at most the bytes' length
    @inlinable
    @inline(__always)
    func bounds(of index: Int) throws(DecodeError) -> (start: Int, end: Int) {
        precondition(UInt(bitPattern: index) < UInt(count), "Index out of range")

        // The count and the ends lie within the bytes, so the first item's
        // start doesn't overflow
        let width = offsetType.size
        let start = index == 0 ? (count &+ 1) &* width : end(of: index &- 1)
        let end = end(of: index)

        guard start <= end else {
            try Self.throwItemEndsBeforeStart(start, end, from: position)
        }

        // The vector lies within the bytes, so the subtraction doesn't
        // overflow
        guard end <= bytes.byteCount &- position else {
            try Self.throwItemPastBytes(start, end, from: position, available: bytes.byteCount)
        }

        return (position &+ start, position &+ end)
    }

    /// Reads the end of item `index`, from the vector's position. The ends
    /// were checked to lie within the bytes. An end that a 32-bit `Int`
    /// can't hold is `Int.max`, past any bytes.
    @inlinable
    @inline(__always)
    func end(of index: Int) -> Int {
        let slot = position &+ (index &+ 1) &* offsetType.size
        let end = loadSlot(bytes, at: slot, offsetType: offsetType)
        return Int(exactly: end) ?? .max
    }

    /// Throws ``DecodeError/itemEndsBeforeStart(start:end:)`` for an item
    /// from `start` to `end`, counted from the vector's `position`. It's never
    /// inlined, as `DecodeError`'s functions that throw aren't.
    @usableFromInline
    @inline(never)
    static func throwItemEndsBeforeStart(_ start: Int, _ end: Int, from position: Int) throws(DecodeError) -> Never {
        throw .itemEndsBeforeStart(
            start: positionInBytes(start, from: position),
            end: positionInBytes(end, from: position)
        )
    }

    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` for
    /// an item from `start` to `end`, counted from the vector's `position`,
    /// that ends past the `available` bytes
    @usableFromInline
    @inline(never)
    static func throwItemPastBytes(_ start: Int, _ end: Int, from position: Int, available: Int) throws(DecodeError)
        -> Never
    {
        throw .outOfRange(
            position: positionInBytes(start, from: position),
            byteLength: UInt64(end &- start),
            available: available
        )
    }

    /// The position in the bytes of `offset` from the vector's `position`,
    /// which an error reports, or `Int.max` if it overflows, past any bytes
    static func positionInBytes(_ offset: Int, from position: Int) -> Int {
        let (position, overflow) = position.addingReportingOverflow(offset)
        return overflow ? .max : position
    }
}
