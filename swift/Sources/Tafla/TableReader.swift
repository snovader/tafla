/// Reads a table from the bytes it was given, in the layout it was written
/// with.
///
/// Fields are found by index with ``rootOffset(_:)``, or
/// ``fieldOffset(_:inTableAt:)`` for a table nested in another, and then read
/// at that position by their type's getter.
///
/// Every read checks that it stays within the bytes and throws a
/// ``DecodeError`` otherwise, so no bytes, however corrupted, make a read
/// stop the program or return values from outside them. Strings must be
/// valid UTF-8.
///
/// A reader is a view of bytes that its caller owns, such as an array's or
/// `Data`'s, and arrays, structs and vector items are views of the same
/// bytes rather than copies. Their lifetimes depend on the bytes', so the
/// compiler keeps every view from outliving them:
///
/// ```swift
/// let reader = TableReader(data.bytes, layout: layout)
/// let values = try reader.float32Array(at: reader.rootOffset(2))
/// let copy = Array(values)  // [Float], which can outlive data
/// ```
///
/// Strings are copied, since a `String` owns its bytes.
///
/// A function that reads a table, such as an item of a vector, takes its
/// bytes and makes its reader where it reads, of the table's layout, as the
/// views that tafla-gen generates do. There the layout is a constant, and
/// each offset is read at its width; a reader passed in, to a function that
/// isn't inlined, holds a layout that each read checks the offset type of.
/// This item is of the default layout, and one read in place has no header
/// and its parent's offset type, as `TableLayout(offsetType: .uint16)`:
///
/// ```swift
/// func sumItem(_ item: RawSpan) throws(DecodeError) -> Double {
///     let reader = TableReader(item)  // layout: .default
///     return try reader.float64(at: reader.rootOffset(0))
///         + reader.float64(at: reader.rootOffset(1))
/// }
/// ```
public struct TableReader: ~Escapable {
    // The getters, and the reads that they're made of, are
    // `@inline(__always)`. The optimizer inlines from the innermost function
    // out, and judges each by its size where the layout isn't known, which
    // switches on its offset type at each read; inlined into the caller,
    // where the layout is a constant, the switches fold away. Inlined at only
    // some levels, the larger of them stayed calls, which switched on the
    // offset type at run time. Their errors are thrown out of line, by
    // `DecodeError`'s functions that throw.

    /// The bytes that the reader reads
    public let bytes: RawSpan
    /// The layout that the table was written with
    public let layout: TableLayout

    /// Reads a table of `layout` from `bytes`, which the reader, and the
    /// views that it returns, can't outlive
    @inlinable
    @_lifetime(copy bytes)
    public init(_ bytes: RawSpan, layout: TableLayout = .default) {
        self.bytes = bytes
        self.layout = layout
    }

    /// The table's byte length from its header when the layout is sized, and
    /// otherwise the length of the bytes.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the header doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    public var size: Int {
        get throws(DecodeError) {
            layout.isSized ? try readPosition(at: 0) : bytes.byteCount
        }
    }

    /// The version that the table's header carries after its length. It's as
    /// wide as the header's other slots. Reading the version of a layout
    /// without one is a programming error, which stops the program.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the header doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    public var version: UInt32 {
        get throws(DecodeError) {
            precondition(layout.isVersioned, "The layout has no version")
            return try readSlot(at: layout.isSized ? layout.offsetSize : 0)
        }
    }

    /// Returns the position of field `index` of the root table, which must
    /// not be negative.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the field's offset doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    public func rootOffset(_ index: Int) throws(DecodeError) -> Int {
        precondition(index >= 0, "A negative field index")

        let slot = saturatingSlot(of: index, from: layout.headerSize)
        return try readPosition(at: slot)
    }

    /// Returns the position of field `index`, which must not be negative, of
    /// a nested table that's read in place: it has no header and stores its
    /// field offsets from its own start, as wide as the reader's.
    /// `tablePosition` is the nested table's position, which is the position
    /// of the field that holds it.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the field's offset doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    public func fieldOffset(_ index: Int, inTableAt tablePosition: Int) throws(DecodeError) -> Int {
        precondition(index >= 0, "A negative field index")

        guard tablePosition >= 0 else {
            try throwOutOfRange(tablePosition, layout.offsetSize)
        }

        // A slot past Int.max wraps to a negative position, past any end as
        // a UInt, so that the check rejects it without checking the addition.
        // Its error names Int.max.
        let slot = tablePosition &+ saturatingSlot(of: index, from: 0)
        guard contains(slot, layout.offsetSize) else {
            try throwOutOfRange(slot < 0 ? .max : slot, layout.offsetSize)
        }

        let offset = try readPosition(unchecked: slot)

        #if _pointerBitWidth(_64)
            // The slot lies within the bytes, as checked above, and the
            // table's position isn't past it. The bytes lie in memory, far
            // below Int.max - UInt32.max, so adding an offset doesn't
            // overflow.
            return tablePosition &+ offset
        #else
            // Bytes of over 2 GiB reach Int.max
            let (position, overflow) = tablePosition.addingReportingOverflow(offset)
            guard !overflow else {
                try throwOutOfRange(tablePosition, offset)
            }

            return position
        #endif
    }

    @inlinable
    @inline(__always)
    public func int8(at position: Int) throws(DecodeError) -> Int8 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func uint8(at position: Int) throws(DecodeError) -> UInt8 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func int16(at position: Int) throws(DecodeError) -> Int16 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func uint16(at position: Int) throws(DecodeError) -> UInt16 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func int32(at position: Int) throws(DecodeError) -> Int32 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func uint32(at position: Int) throws(DecodeError) -> UInt32 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func int64(at position: Int) throws(DecodeError) -> Int64 {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func uint64(at position: Int) throws(DecodeError) -> UInt64 {
        try scalar(at: position)
    }

    /// Reads the float16 at `position`, widened exactly to a `Float`. A NaN
    /// reads as a NaN of its sign.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the value doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    public func float16(at position: Int) throws(DecodeError) -> Float {
        Float(try scalar(at: position, as: Float16Bits.self))
    }

    @inlinable
    @inline(__always)
    public func float32(at position: Int) throws(DecodeError) -> Float {
        try scalar(at: position)
    }

    @inlinable
    @inline(__always)
    public func float64(at position: Int) throws(DecodeError) -> Double {
        try scalar(at: position)
    }

    /// Reads the scalar of type `T` at `position`, as the getter of its type
    /// does.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the value doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    public func scalar<T: ArrayElement>(at position: Int, as type: T.Type = T.self) throws(DecodeError) -> T {
        try check(position, MemoryLayout<T>.size)
        return T.load(from: bytes, at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func int8Array(at position: Int) throws(DecodeError) -> ArrayView<Int8> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func uint8Array(at position: Int) throws(DecodeError) -> ArrayView<UInt8> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func int16Array(at position: Int) throws(DecodeError) -> ArrayView<Int16> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func uint16Array(at position: Int) throws(DecodeError) -> ArrayView<UInt16> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func int32Array(at position: Int) throws(DecodeError) -> ArrayView<Int32> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func uint32Array(at position: Int) throws(DecodeError) -> ArrayView<UInt32> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func int64Array(at position: Int) throws(DecodeError) -> ArrayView<Int64> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func uint64Array(at position: Int) throws(DecodeError) -> ArrayView<UInt64> {
        try array(at: position)
    }

    /// Reads the array of float16s at `position` in place, each of which
    /// `Float(_:)` widens.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the array doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func float16Array(at position: Int) throws(DecodeError) -> ArrayView<Float16Bits> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func float32Array(at position: Int) throws(DecodeError) -> ArrayView<Float> {
        try array(at: position)
    }

    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func float64Array(at position: Int) throws(DecodeError) -> ArrayView<Double> {
        try array(at: position)
    }

    /// Reads the array of bools at `position`, a `uint8` array whose bytes
    /// are true where they aren't 0, into an array of its own.
    /// ``uint8Array(at:)`` reads the same bytes in place.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the array doesn't lie within the bytes.
    @inlinable
    public func boolArray(at position: Int) throws(DecodeError) -> [Bool] {
        let bytes = try arrayBytes(at: position, elementSize: 1)
        let count = bytes.byteCount

        // Each byte is compared with 0, rather than read as a Bool, which
        // holds only 0 or 1: any other byte read as one is undefined
        // behavior. A loop into the array's capacity took 85 ns to read
        // 1,000 bools, where map(_:) of the bytes took 680 ns, in Swift 6.4
        // on arm64 macOS.
        return [Bool](unsafeUninitializedCapacity: count) { bools, initialized in
            bytes.withUnsafeBytes { bytes in
                for index in 0..<count {
                    bools.initializeElement(at: index, to: bytes[index] != 0)
                }
            }

            initialized = count
        }
    }

    /// Reads the array of `T` at `position`, as the getter of its type does.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the array doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func array<T: ArrayElement>(at position: Int, of type: T.Type = T.self) throws(DecodeError)
        -> ArrayView<T>
    {
        ArrayView(bytes: try arrayBytes(at: position, elementSize: MemoryLayout<T>.size))
    }

    /// Reads the string at `position`, which must be valid UTF-8, into a
    /// `String` of its own. A leading U+FEFF is part of the string rather
    /// than a byte order mark.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the string doesn't lie within the bytes, or
    /// ``DecodeError/invalidUTF8(position:)`` if it isn't valid UTF-8.
    public func string(at position: Int) throws(DecodeError) -> String {
        let utf8 = try arrayBytes(at: position, elementSize: 1)
        return try decodeString(utf8, at: position)
    }

    /// Reads the `size` bytes, which mustn't be negative, of the struct at
    /// `position`, whose scalars lie at fixed offsets from its start.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the struct doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func `struct`(at position: Int, size: Int) throws(DecodeError) -> RawSpan {
        precondition(size >= 0, "A negative struct size")

        // The check keeps the struct within the bytes, so its end follows its
        // start
        try check(position, size)
        return bytes.extracting(unchecked: Range(uncheckedBounds: (position, position &+ size)))
    }

    /// Reads the bytes of the structs of the array at `position`, each of
    /// `size` bytes, which mustn't be negative, one after another after the
    /// count. Their number is the bytes' length over `size`. Structs of 0
    /// bytes take none, so a `size` of 0 returns no bytes, whatever the
    /// count.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the array doesn't lie within the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func structArray(at position: Int, size: Int) throws(DecodeError) -> RawSpan {
        precondition(size >= 0, "A negative struct size")

        return try arrayBytes(at: position, elementSize: size)
    }

    /// Reads the vector at `position`, checking that its count and the ends
    /// of its items lie within the bytes. Each item is checked when it's
    /// read.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the count or the ends don't lie within the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func vector(at position: Int) throws(DecodeError) -> Vector {
        let count = try readPosition(at: position)

        // Every item has an end, so this rejects an impossible count before
        // any item is read. The count lies within the bytes, so the ends'
        // position doesn't overflow, nor does their length in a UInt64.
        let width = layout.offsetSize
        try check(position &+ width, UInt64(count) &* UInt64(width))

        return Vector(bytes: bytes, position: position, count: count, offsetType: layout.offsetType)
    }

    /// Reads the vector of strings at `position`, checking that its count and
    /// the ends of its strings lie within the bytes, as ``vector(at:)``
    /// checks a vector's. Each string is checked when it's read.
    ///
    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` if
    /// the count or the ends don't lie within the bytes.
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    public func stringVector(at position: Int) throws(DecodeError) -> StringVector {
        StringVector(try vector(at: position))
    }

    /// Returns the bytes of the elements after the count at `position`
    @inlinable
    @inline(__always)
    @_lifetime(copy self)
    func arrayBytes(at position: Int, elementSize: Int) throws(DecodeError) -> RawSpan {
        let count = try readPosition(at: position)

        // The count lies within the bytes, so this doesn't overflow. A struct
        // can be as large as an Int, and a byte length past a UInt64 lies
        // past any bytes, so the product saturates.
        let start = position &+ layout.offsetSize
        let (byteLength, overflow) = UInt64(count).multipliedReportingOverflow(by: UInt64(elementSize))
        let length = overflow ? UInt64.max : byteLength

        try check(start, length)
        let end = start &+ Int(truncatingIfNeeded: length)
        return bytes.extracting(unchecked: Range(uncheckedBounds: (start, end)))
    }

    /// Reads a length or offset at `position`, as an `Int`
    @inlinable
    @inline(__always)
    func readPosition(at position: Int) throws(DecodeError) -> Int {
        try check(position, layout.offsetSize)
        return try readPosition(unchecked: position)
    }

    /// Reads a length or offset at `position`, which the bytes must hold, as
    /// an `Int`
    @inlinable
    @inline(__always)
    func readPosition(unchecked position: Int) throws(DecodeError) -> Int {
        let value = loadSlot(bytes, at: position, offsetType: layout.offsetType)

        // Only a 32-bit Int can't hold it, and no bytes reach it
        guard let size = Int(exactly: value) else {
            try DecodeError.throwOutOfRange(position: position, byteLength: UInt64(value), available: bytes.byteCount)
        }

        return size
    }

    /// Reads a length, offset or header slot at `position`
    @inlinable
    @inline(__always)
    func readSlot(at position: Int) throws(DecodeError) -> UInt32 {
        try check(position, layout.offsetSize)
        return loadSlot(bytes, at: position, offsetType: layout.offsetType)
    }

    /// The position of the slot of field `index`, after `start`, or
    /// `Int.max`, past any bytes, if it overflows
    @inlinable
    @inline(__always)
    func saturatingSlot(of index: Int, from start: Int) -> Int {
        let (offset, overflow) = index.multipliedReportingOverflow(by: layout.offsetSize)
        let (slot, overflowAgain) = start.addingReportingOverflow(offset)
        return overflow || overflowAgain ? .max : slot
    }

    /// Checks that `byteLength` bytes at `position` lie within the bytes
    @inlinable
    @inline(__always)
    func check(_ position: Int, _ byteLength: Int) throws(DecodeError) {
        guard contains(position, byteLength) else {
            try throwOutOfRange(position, byteLength)
        }
    }

    /// Whether `byteLength` bytes, which isn't negative, at `position` lie
    /// within the bytes
    @inlinable
    @inline(__always)
    func contains(_ position: Int, _ byteLength: Int) -> Bool {
        // A negative position is past any end as a UInt. The difference is
        // then the last position that the bytes fit at, and a constant length
        // checks against the bytes once for every read of a function.
        byteLength <= bytes.byteCount
            && UInt(bitPattern: position) <= UInt(bitPattern: bytes.byteCount &- byteLength)
    }

    @inlinable
    @inline(__always)
    func check(_ position: Int, _ byteLength: UInt64) throws(DecodeError) {
        guard position >= 0, position <= bytes.byteCount,
            byteLength <= UInt64(bytes.byteCount &- position)
        else {
            try DecodeError.throwOutOfRange(position: position, byteLength: byteLength, available: bytes.byteCount)
        }
    }

    /// Throws ``DecodeError/outOfRange(position:byteLength:available:)`` for
    /// `byteLength` bytes, which isn't negative, at `position`
    @inlinable
    func throwOutOfRange(_ position: Int, _ byteLength: Int) throws(DecodeError) -> Never {
        try DecodeError.throwOutOfRange(position: position, byteLength: byteLength, available: bytes.byteCount)
    }
}

/// Reads a length, offset or header slot as wide as `offsetType` at
/// `position`, which `bytes` must hold
@inlinable
@inline(__always)
func loadSlot(_ bytes: RawSpan, at position: Int, offsetType: OffsetType) -> UInt32 {
    switch offsetType {
    case .uint8:
        UInt32(bytes.unsafeLoadUnaligned(fromUncheckedByteOffset: position, as: UInt8.self))
    case .uint16:
        UInt32(UInt16(littleEndian: bytes.unsafeLoadUnaligned(fromUncheckedByteOffset: position, as: UInt16.self)))
    case .uint32:
        UInt32(littleEndian: bytes.unsafeLoadUnaligned(fromUncheckedByteOffset: position, as: UInt32.self))
    }
}
