/// A field that a `TableBuilder` recorded, with its value
enum Field: Sendable {
    /// A scalar's little-endian bits, of `size` bytes
    case scalar(bits: UInt64, size: Int)
    case array(Elements)
    case string(String, utf8Count: Int)
    case structBytes([UInt8])
    /// The bytes of `count` structs, aligned to `alignment`
    case structArray([UInt8], count: Int, alignment: Alignment)
    /// A table nested from its bytes, aligned to `alignment`
    case tableBytes([UInt8], alignment: Alignment)
    /// A table nested from a builder, aligned to `alignment`, whose fields
    /// follow this one among its parent's
    case table(TableHeader, alignment: Alignment)
    /// A table nested from a builder, aligned to `alignment`, whose fields
    /// are those of the builder's array, which it shares
    case sharedTable(fields: [Field], TableHeader, alignment: Alignment)
    case vector([NestedTable])
    /// A vector of tables whose items each start at a multiple of
    /// `alignment` from the start of the table that holds the vector
    case alignedVector([NestedTable], alignment: Alignment)
    /// A vector of `count` tables recorded in place, `length` bytes long with
    /// its count and the ends of its items, whose items follow it among its
    /// parent's fields, each a `table` field followed by its own
    case vectorInPlace(count: Int, length: UInt64)
    /// A vector of strings, whose UTF-8 is `utf8Count` bytes in all
    case stringVector([String], utf8Count: UInt64)
    /// A field left out, whose offset is 0, and which takes no bytes
    case absent

    /// What a slot of `Fields` without a field holds, which is never
    /// written: a scalar of no size, which an assertion stops if it is
    static var unset: Field { .scalar(bits: 0, size: 0) }

    /// Whether this is what ``unset`` returns, which holds nothing to
    /// release
    var isUnset: Bool {
        if case .scalar(bits: 0, size: 0) = self {
            return true
        }
        return false
    }

    /// Whether the field was left out, so that its offset is 0
    var isAbsent: Bool {
        if case .absent = self {
            return true
        }
        return false
    }

    /// The alignment that the field needs from the table's start
    var alignment: Alignment {
        switch self {
        case .array(let values): values.alignment
        case .structArray(_, _, let alignment), .tableBytes(_, let alignment), .table(_, let alignment),
            .sharedTable(_, _, let alignment), .alignedVector(_, let alignment):
            alignment
        case .scalar, .string, .structBytes, .vector, .vectorInPlace, .stringVector, .absent: .one
        }
    }

    /// The padding before the field when it would start at `offset` in a
    /// table of `width`-byte offsets, which aligns an array's elements after
    /// its count, and a nested table's start
    func padding(at offset: UInt64, width: UInt64) -> UInt64 {
        switch self {
        // TableSizer.addArray(byteLength:alignment:) counts the same padding.
        // Here `offset` is a checked table length, so the sum can't overflow,
        // where the sizer's position saturates; each is one expression over
        // Alignment.padding(at:), so they aren't shared.
        case .array, .structArray: alignment.padding(at: offset + width)
        case .tableBytes, .table, .sharedTable: alignment.padding(at: offset)
        // Before the count, so that the first item, which follows the count
        // and the ends, is aligned. A vector of no items is only its count.
        case .alignedVector(let items, let alignment):
            items.isEmpty ? 0 : alignment.padding(at: offset &+ vectorBytes(count: items.count, width: Int(width)))
        case .scalar, .string, .structBytes, .vector, .vectorInPlace, .stringVector, .absent: 0
        }
    }

    /// The field's byte length after its padding, in a table of `width`-byte
    /// offsets. A vector that nests a table many times can be longer than any
    /// table, or than a `UInt64` holds, so its length saturates.
    func byteLength(width: UInt64) -> UInt64 {
        switch self {
        case .scalar(_, let size):
            return UInt64(size)
        case .array(let values):
            return width + UInt64(values.byteCount)
        case .string(_, let utf8Count):
            return width + UInt64(utf8Count)
        case .structBytes(let bytes):
            return UInt64(bytes.count)
        case .structArray(let bytes, _, _):
            return width + UInt64(bytes.count)
        case .tableBytes(let bytes, _):
            return UInt64(bytes.count)
        case .table(let header, _), .sharedTable(_, let header, _):
            return UInt64(header.length)
        case .vector(let items):
            // What vectorBytes(count:width:) counts, the count and the end
            // of each item, and then the items' lengths, as
            // TableBuilder.setVector(count:fields:_:) adds them for a vector
            // recorded in place, in one pass over the items
            var length = width
            for item in items {
                let (sum, overflow) = length.addingReportingOverflow(width + item.length)
                length = overflow ? .max : sum
            }
            return length
        case .alignedVector(let items, let alignment):
            return alignedVectorBytes(items, alignment: alignment, width: Int(width))
        case .vectorInPlace(_, let length):
            return length
        case .stringVector(let strings, let utf8Count):
            return stringVectorBytes(count: strings.count, utf8Count: utf8Count, width: Int(width))
        case .absent:
            return 0
        }
    }
}

/// The bytes of an aligned vector of `items` in a table of `width`-byte
/// offsets, after the padding before its count: its count, the end of each
/// item, and each item with the padding after it that aligns the next, which
/// the last has none of. It saturates, as `Field.byteLength(width:)` does,
/// which it's kept out of: inlined, its loop made every field's length save
/// four more registers.
@inline(never)
func alignedVectorBytes(_ items: [NestedTable], alignment: Alignment, width: Int) -> UInt64 {
    // The first item is aligned by the padding before the count, so each
    // later one is by the padding after the item before it, which that
    // item's length alone decides
    var length = vectorBytes(count: items.count, width: width)
    for index in items.indices {
        let size = items[index].length
        let padding = index + 1 < items.count ? alignment.padding(at: size) : 0
        length = saturating(length, plus: saturating(size, plus: padding))
    }

    return length
}

/// The elements of an array field, as the array of their type, which it
/// shares. Each of the eleven element types is a case, rather than an
/// existential of them, which would make every field that a builder copies
/// or reads a value of unknown size, copied through its type's metadata, and
/// so are bools, which are written as bytes of 1 and 0, and floats rounded
/// to float16s when they're written.
enum Elements: Sendable {
    case int8([Int8])
    case uint8([UInt8])
    case int16([Int16])
    case uint16([UInt16])
    case int32([Int32])
    case uint32([UInt32])
    case int64([Int64])
    case uint64([UInt64])
    case float32([Float])
    case float64([Double])
    case float16Bits([Float16Bits])
    case bool([Bool])
    /// Floats, which are written rounded to float16s
    case float16([Float])

    /// The elements of `values`, whose type is one of the eleven, as
    /// `ArrayElement` documents, so that one cast is of the array to its own
    /// type. An array of another type that conforms stops the program.
    init<T: ArrayElement>(_ values: [T]) {
        if T.self == Int8.self {
            self = .int8(unsafeBitCast(values, to: [Int8].self))
        } else if T.self == UInt8.self {
            self = .uint8(unsafeBitCast(values, to: [UInt8].self))
        } else if T.self == Int16.self {
            self = .int16(unsafeBitCast(values, to: [Int16].self))
        } else if T.self == UInt16.self {
            self = .uint16(unsafeBitCast(values, to: [UInt16].self))
        } else if T.self == Int32.self {
            self = .int32(unsafeBitCast(values, to: [Int32].self))
        } else if T.self == UInt32.self {
            self = .uint32(unsafeBitCast(values, to: [UInt32].self))
        } else if T.self == Int64.self {
            self = .int64(unsafeBitCast(values, to: [Int64].self))
        } else if T.self == UInt64.self {
            self = .uint64(unsafeBitCast(values, to: [UInt64].self))
        } else if T.self == Float.self {
            self = .float32(unsafeBitCast(values, to: [Float].self))
        } else if T.self == Double.self {
            self = .float64(unsafeBitCast(values, to: [Double].self))
        } else if T.self == Float16Bits.self {
            self = .float16Bits(unsafeBitCast(values, to: [Float16Bits].self))
        } else {
            preconditionFailure("Only the eleven element types conform to ArrayElement")
        }
    }

    var count: Int {
        switch self {
        case .int8(let values): values.count
        case .uint8(let values): values.count
        case .int16(let values): values.count
        case .uint16(let values): values.count
        case .int32(let values): values.count
        case .uint32(let values): values.count
        case .int64(let values): values.count
        case .uint64(let values): values.count
        case .float32(let values): values.count
        case .float64(let values): values.count
        case .float16Bits(let values): values.count
        case .bool(let values): values.count
        case .float16(let values): values.count
        }
    }

    /// The elements' size, which they're aligned to from the table's start
    var alignment: Alignment {
        switch self {
        case .int8, .uint8, .bool: .one
        case .int16, .uint16, .float16Bits, .float16: .two
        case .int32, .uint32, .float32: .four
        case .int64, .uint64, .float64: .eight
        }
    }

    /// The elements' byte length, which fits in an `Int` as an array's does
    var byteCount: Int {
        count &* alignment.bytes
    }

    /// Writes the elements' little-endian bytes at the writer's position
    func write(to writer: inout ByteWriter) {
        switch self {
        case .int8(let values): writer.writeElements(values)
        case .uint8(let values): writer.writeElements(values)
        case .int16(let values): writer.writeElements(values)
        case .uint16(let values): writer.writeElements(values)
        case .int32(let values): writer.writeElements(values)
        case .uint32(let values): writer.writeElements(values)
        case .int64(let values): writer.writeElements(values)
        case .uint64(let values): writer.writeElements(values)
        case .float32(let values): writer.writeElements(values)
        case .float64(let values): writer.writeElements(values)
        case .float16Bits(let values): writer.writeElements(values)
        case .bool(let values): writer.writeBools(values)
        case .float16(let values): writer.writeFloat16s(values)
        }
    }
}

/// Writes a table's bytes, one after another, into memory of the table's
/// length that a `TableBuilder` or a `TableSizer` counted. Every write checks
/// that it stays within the memory, which the lengths' agreement ensures, so
/// that a mistake stops the program rather than writing past it.
///
/// `TableBuilder` writes its fields through it, and `TableWriter` the fields
/// that its caller sets.
@usableFromInline
struct ByteWriter {
    /// The start of the memory that the table is written into, which is
    /// `nil` only for memory of no bytes, where no write of a byte or more
    /// passes `reserve(_:)`
    @usableFromInline
    let base: UnsafeMutableRawPointer?
    /// The memory's byte length, which writes stay within. It's stored, as
    /// `base` is, rather than read from an `UnsafeMutableRawBufferPointer`,
    /// which computes its count from its start and end at every write.
    @usableFromInline
    let limit: Int
    /// Where the next value goes
    @usableFromInline
    var position = 0

    @inlinable
    init(bytes: UnsafeMutableRawBufferPointer) {
        base = bytes.baseAddress
        limit = bytes.count
    }

    /// The memory, which runs of bytes are copied into
    @inlinable
    var bytes: UnsafeMutableRawBufferPointer {
        UnsafeMutableRawBufferPointer(start: base, count: limit)
    }

    /// The address of `offset`, the start of a write of a byte or more that
    /// `reserve(_:)` or a check of a slot let through, so that the memory has
    /// a base
    @inlinable
    @inline(__always)
    func address(_ offset: Int) -> UnsafeMutableRawPointer {
        base.unsafelyUnwrapped + offset
    }

    /// Moves past `count` bytes that the caller writes, and returns where
    /// they start
    @inlinable
    @inline(__always)
    mutating func reserve(_ count: Int) -> Int {
        // The position never passes the limit, so one unsigned comparison
        // checks that the count isn't negative too
        precondition(
            UInt(bitPattern: count) <= UInt(bitPattern: limit &- position),
            "A write past the table's length"
        )

        let start = position
        position &+= count
        return start
    }

    /// Writes `count` bytes of 0. It's always inlined, so that a constant
    /// count, as a padding of 0, writes no more than its stores, rather than
    /// calling a function that calls `bzero`.
    @inlinable
    @inline(__always)
    mutating func writeZeros(_ count: Int) {
        let start = reserve(count)
        if count > 0 {
            address(start).initializeMemory(as: UInt8.self, repeating: 0, count: count)
        }
    }

    /// Writes the `count` bytes of 0, fewer than 8, of the padding before an
    /// array's elements or a nested table. Where 8 bytes remain, it stores 8,
    /// one store rather than a call to `bzero`: the bytes past the padding
    /// are written again by the fields that follow, or lie past those that
    /// `TableSizer.bytes(_:)` returns, which end at the writer's position.
    @inlinable
    @inline(__always)
    mutating func writePadding(_ count: Int) {
        let start = reserve(count)
        guard count > 0 else {
            return
        }

        if limit &- start >= 8 {
            address(start).storeBytes(of: 0, as: UInt64.self)
        } else {
            address(start).initializeMemory(as: UInt8.self, repeating: 0, count: count)
        }
    }

    /// Writes `count` slots of the offset type of 0, through a switch on the
    /// offset type, so that a constant count, as a table's number of fields,
    /// zeros a constant number of bytes in each case, which the compiler
    /// writes as a store or two rather than a call to `bzero`
    @inlinable
    @inline(__always)
    mutating func writeZeroSlots(_ count: Int, offsetType: OffsetType) {
        switch offsetType {
        case .uint8: writeZeros(count)
        case .uint16: writeZeros(count &* 2)
        case .uint32: writeZeros(count &* 4)
        }
    }

    /// Writes a scalar of `size` bytes, 1, 2, 4 or 8, which
    /// `TableBuilder.setScalar(_:)` checks, from the low bytes of its bits.
    /// Where 8 bytes remain, it stores all 8, one store for any size, as
    /// ``writePadding(_:)`` does. The bytes past the scalar then
    /// hold whatever the bits hold past its size, which needn't be 0, and are
    /// written again by the fields that follow: a `TableBuilder` writes its
    /// bytes in order, every one up to the table's length, which is the
    /// writer's limit.
    @inline(__always)
    mutating func writeScalar(_ bits: UInt64, size: Int) {
        let start = reserve(size)
        if limit &- start >= 8 {
            bits.store(to: address(start))
            return
        }

        switch size {
        case 1: UInt8(truncatingIfNeeded: bits).store(to: address(start))
        case 2: UInt16(truncatingIfNeeded: bits).store(to: address(start))
        case 4: UInt32(truncatingIfNeeded: bits).store(to: address(start))
        case 8: bits.store(to: address(start))
        default: preconditionFailure("A scalar of another size than an element's")
        }
    }

    /// Writes the elements' little-endian bytes: in one copy where the host
    /// stores them so, and one by one otherwise
    @inlinable
    mutating func writeElements<T: ArrayElement>(_ values: [T]) {
        // An array's byte length fits in an Int
        let count = values.count &* MemoryLayout<T>.size
        let start = reserve(count)
        storeElements(of: values, into: UnsafeMutableRawBufferPointer(rebasing: bytes[start..<start &+ count]))
    }

    /// Writes each bool as the byte 1 or 0, which is how a `Bool` holds it,
    /// so the bools' bytes are copied as they are, on any host. The copy
    /// took 15 ns to write 1,000 bools, where a loop of `value ? 1 : 0` took
    /// 210 ns, in Swift 6.4 on arm64 macOS.
    @inlinable
    mutating func writeBools(_ values: [Bool]) {
        let start = reserve(values.count)

        values.withUnsafeBytes { bools in
            UnsafeMutableRawBufferPointer(rebasing: bytes[start..<start &+ bools.count])
                .copyMemory(from: bools)
        }
    }

    /// Writes each float rounded to a float16, little-endian
    @inlinable
    mutating func writeFloat16s(_ values: [Float]) {
        // An array's byte length fits in an Int
        let count = values.count &* 2
        let start = reserve(count)
        storeFloat16s(of: values, into: UnsafeMutableRawBufferPointer(rebasing: bytes[start..<start &+ count]))
    }

    /// Writes a slot of the offset type at the writer's position
    @inlinable
    @inline(__always)
    mutating func writeSlot(_ value: UInt32, offsetType: OffsetType) {
        writeSlot(value, at: reserve(offsetType.size), offsetType: offsetType)
    }

    /// Writes a slot of the offset type at `position`, which was reserved.
    /// The table's length fits in the offset type, so its offsets, counts,
    /// lengths and ends do.
    ///
    /// It's always inlined: out of line, each slot took a call, and its
    /// check and switch on the offset type, which fold where it's known.
    @inlinable
    @inline(__always)
    func writeSlot(_ value: UInt32, at position: Int, offsetType: OffsetType) {
        precondition(position >= 0 && position <= limit &- offsetType.size, "A slot past the table")

        switch offsetType {
        case .uint8: UInt8(truncatingIfNeeded: value).store(to: address(position))
        case .uint16: UInt16(truncatingIfNeeded: value).store(to: address(position))
        case .uint32: value.store(to: address(position))
        }
    }

    @inlinable
    mutating func writeBytes(_ source: [UInt8]) {
        let start = reserve(source.count)
        source.withUnsafeBytes { source in
            UnsafeMutableRawBufferPointer(rebasing: bytes[start..<start &+ source.count])
                .copyMemory(from: source)
        }
    }

    /// Writes the `count` bytes of the string's UTF-8.
    ///
    /// It's always inlined: a call of it, which its short copy made too long
    /// to inline into ``writeStringVector(_:offsetType:)``, retained and
    /// released each string around it.
    @inlinable @inline(__always)
    mutating func writeUTF8(of string: String, count: Int) {
        let start = reserve(count)
        let address = address(start)

        // A native string's UTF-8 is contiguous, and is copied without
        // the copy of the string, and its retain and release, that
        // `withUTF8` needs, since it's mutating. A bridged string's isn't.
        let copied: Void? = string.utf8.withContiguousStorageIfAvailable { utf8 in
            precondition(utf8.count == count, "The string's length changed")
            Self.copyBytes(from: UnsafeRawPointer(utf8.baseAddress.unsafelyUnwrapped), to: address, count: count)
        }
        if copied == nil {
            Self.copyUTF8(of: string, count: count, to: address)
        }
    }

    /// Copies `count` bytes: from 16 to 64 with two or four overlapping
    /// 16-byte loads and stores, where `memmove` copies 8 and then 1 byte at
    /// a time below 64
    @inlinable @inline(__always)
    static func copyBytes(from source: UnsafeRawPointer, to destination: UnsafeMutableRawPointer, count: Int) {
        if count >= 16 && count <= 64 {
            copyShortBytes(from: source, to: destination, count: count)
        } else {
            destination.copyMemory(from: source, byteCount: count)
        }
    }

    /// Copies from 16 to 64 bytes with two or four overlapping 16-byte loads
    /// and stores, out of line, as `memmove` is, so that a loop that copies
    /// strings keeps its size
    @usableFromInline @inline(never)
    static func copyShortBytes(from source: UnsafeRawPointer, to destination: UnsafeMutableRawPointer, count: Int) {
        let first = source.loadUnaligned(as: SIMD16<UInt8>.self)
        let last = source.loadUnaligned(fromByteOffset: count - 16, as: SIMD16<UInt8>.self)
        if count > 32 {
            let second = source.loadUnaligned(fromByteOffset: 16, as: SIMD16<UInt8>.self)
            let third = source.loadUnaligned(fromByteOffset: count - 32, as: SIMD16<UInt8>.self)
            destination.storeBytes(of: second, toByteOffset: 16, as: SIMD16<UInt8>.self)
            destination.storeBytes(of: third, toByteOffset: count - 32, as: SIMD16<UInt8>.self)
        }
        destination.storeBytes(of: first, as: SIMD16<UInt8>.self)
        destination.storeBytes(of: last, toByteOffset: count - 16, as: SIMD16<UInt8>.self)
    }

    /// Copies the UTF-8 of a string whose UTF-8 isn't contiguous, made so
    @usableFromInline @inline(never)
    static func copyUTF8(of string: String, count: Int, to address: UnsafeMutableRawPointer) {
        var string = string
        string.withUTF8 { utf8 in
            precondition(utf8.count == count, "The string's length changed")
            address.copyMemory(from: UnsafeRawPointer(utf8.baseAddress.unsafelyUnwrapped), byteCount: count)
        }
    }

    /// Writes a vector of strings: its count, the end of each string, counted
    /// from the vector's position, and then each string's UTF-8, one after
    /// another
    @inlinable
    mutating func writeStringVector(_ strings: [String], offsetType: OffsetType) {
        let vector = position
        let width = offsetType.size

        writeSlot(UInt32(truncatingIfNeeded: strings.count), offsetType: offsetType)
        let ends = reserve(strings.count &* width)

        for (index, string) in strings.enumerated() {
            writeUTF8(of: string, count: string.utf8.count)

            let end = UInt32(truncatingIfNeeded: position &- vector)
            writeSlot(end, at: ends &+ index &* width, offsetType: offsetType)
        }
    }
}

/// Stores the elements' little-endian bytes into `bytes`, which are of their
/// length: in one copy where the host stores them so, and one by one otherwise
@inlinable
@inline(__always)
func storeElements<T: ArrayElement>(of values: [T], into bytes: UnsafeMutableRawBufferPointer) {
    if elementsInHostOrder {
        values.withUnsafeBytes { elements in
            bytes.copyMemory(from: elements)
        }
        return
    }

    // The bytes have a base where there's an element
    for (index, element) in values.enumerated() {
        element.store(to: bytes.baseAddress.unsafelyUnwrapped + index &* MemoryLayout<T>.size)
    }
}

/// Stores each float rounded to a float16, little-endian, into `bytes`, which
/// are of their length
@inlinable
@inline(__always)
func storeFloat16s(of values: [Float], into bytes: UnsafeMutableRawBufferPointer) {
    // The bytes have a base where there's an element
    for (index, value) in values.enumerated() {
        Float16Bits(value).store(to: bytes.baseAddress.unsafelyUnwrapped + index &* 2)
    }
}
