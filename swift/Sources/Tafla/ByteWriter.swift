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
    /// A vector of `count` tables recorded in place, `length` bytes long with
    /// its count and the ends of its items, whose items follow it among its
    /// parent's fields, each a `table` field followed by its own
    case vectorInPlace(count: Int, length: UInt64)
    /// A vector of strings, whose UTF-8 is `utf8Count` bytes in all
    case stringVector([String], utf8Count: UInt64)
    /// A field left out, whose offset is 0, and which takes no bytes
    case absent

    /// What a slot of `Fields` without a field holds, which is never
    /// written: a scalar of no size, which stops the program if it is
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
            .sharedTable(_, _, let alignment):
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
        case .vectorInPlace(_, let length):
            return length
        case .stringVector(let strings, let utf8Count):
            return stringVectorBytes(count: strings.count, utf8Count: utf8Count, width: Int(width))
        case .absent:
            return 0
        }
    }

    /// Writes the field at the writer's position, after its padding, in a
    /// table of `offsetType` offsets. A table nested from a builder whose
    /// fields follow it takes them from `fields`, from `next`, and moves
    /// `next` past them.
    ///
    /// It's always inlined into ``TableHeader/write(fields:from:to:)``: the
    /// slot writes and reservations that it inlines in turn make it too long
    /// for the inliner, and a call of it for each field made `TableBuilder`
    /// 4–12% slower on tables of many arrays or scalars.
    @inline(__always)
    func write<Records: RandomAccessCollection<Field>>(
        to writer: inout ByteWriter,
        offsetType: OffsetType,
        following fields: Records,
        from next: inout Int
    ) where Records.Index == Int {
        switch self {
        case .scalar(let bits, let size):
            writer.writeScalar(bits, size: size)
        // A count is at most the table's length, which the setter checked
        // fits in the offset type, so it converts without a check
        case .array(let values):
            writer.writeSlot(UInt32(truncatingIfNeeded: values.count), offsetType: offsetType)
            values.write(to: &writer)
        case .string(let value, let utf8Count):
            writer.writeSlot(UInt32(truncatingIfNeeded: utf8Count), offsetType: offsetType)
            writer.writeUTF8(of: value, count: utf8Count)
        case .structBytes(let bytes):
            writer.writeBytes(bytes)
        case .structArray(let bytes, let count, _):
            writer.writeSlot(UInt32(truncatingIfNeeded: count), offsetType: offsetType)
            writer.writeBytes(bytes)
        case .tableBytes(let bytes, _):
            writer.writeBytes(bytes)
        case .table(let header, _):
            header.write(fields: fields, from: &next, to: &writer)
        case .sharedTable(let shared, let header, _):
            var first = 0
            header.write(fields: shared, from: &first, to: &writer)
        case .vector(let items):
            writeVector(items, to: &writer, offsetType: offsetType)
        case .vectorInPlace(let count, _):
            writeVector(count: count, following: fields, from: &next, to: &writer, offsetType: offsetType)
        case .stringVector(let strings, _):
            writer.writeStringVector(strings, offsetType: offsetType)
        case .absent:
            break
        }
    }

    /// Writes a vector's count, then each item followed by its end, counted
    /// from the vector's position, in the slots after the count
    private func writeVector(_ items: [NestedTable], to writer: inout ByteWriter, offsetType: OffsetType) {
        let position = writer.position
        let width = offsetType.size

        // The count, the ends and the items are within the table, whose
        // length the setter checked, so they neither overflow nor need a
        // check to convert
        writer.writeSlot(UInt32(truncatingIfNeeded: items.count), offsetType: offsetType)
        let ends = writer.reserve(items.count &* width)

        for index in items.indices {
            items[index].write(to: &writer)
            let end = UInt32(truncatingIfNeeded: writer.position &- position)
            writer.writeSlot(end, at: ends &+ index &* width, offsetType: offsetType)
        }
    }

    /// Writes a vector of `count` tables recorded in place, as
    /// ``writeVector(_:to:offsetType:)`` writes their builders, from the
    /// fields from `next`: each item's `table` field and then its own. It's
    /// kept out of ``write(to:offsetType:following:from:)``, which is inlined
    /// into the writer of each table only while it's short.
    @inline(never)
    private func writeVector<Records: RandomAccessCollection<Field>>(
        count: Int,
        following fields: Records,
        from next: inout Int,
        to writer: inout ByteWriter,
        offsetType: OffsetType
    ) where Records.Index == Int {
        let position = writer.position
        let width = offsetType.size

        // As in writeVector(_:to:offsetType:), within the table
        writer.writeSlot(UInt32(truncatingIfNeeded: count), offsetType: offsetType)
        let ends = writer.reserve(count &* width)

        for index in 0..<count {
            guard case .table(let header, _) = fields[next] else {
                preconditionFailure("A vector's item is a table")
            }
            next &+= 1

            header.write(fields: fields, from: &next, to: &writer)
            let end = UInt32(truncatingIfNeeded: writer.position &- position)
            writer.writeSlot(end, at: ends &+ index &* width, offsetType: offsetType)
        }
    }
}

extension TableHeader {
    /// Writes the table at the writer's position: its header, and then each
    /// field after its padding, with its offset from the table's start. Its
    /// fields are those of `fields` from `next`, each followed by those of a
    /// table nested from a builder that it records, and it moves `next` past
    /// them.
    func write<Records: RandomAccessCollection<Field>>(
        fields: Records,
        from next: inout Int,
        to writer: inout ByteWriter
    ) where Records.Index == Int {
        let start = writer.position
        let width = layout.offsetSize
        let offsetType = layout.offsetType

        // The header, the slots and the offsets are within the table, whose
        // length the setters checked fits in its offset type, and `next`
        // within its records, so they neither overflow nor need a check to
        // convert
        let header = writer.reserve(Int(headerLength))
        if layout.isSized {
            writer.writeSlot(length, at: header, offsetType: offsetType)
        }
        if let version = layout.version {
            writer.writeSlot(version, at: header &+ (layout.isSized ? width : 0), offsetType: offsetType)
        }

        var slot = header &+ layout.headerSize
        for _ in 0..<Int(fieldCount) {
            let field = fields[next]
            next &+= 1

            let offset = UInt64(truncatingIfNeeded: writer.position &- start)
            // Fewer than 8 bytes, zeroed with a store rather than a call
            writer.writePadding(Int(truncatingIfNeeded: field.padding(at: offset, width: UInt64(width))))
            // An absent field's offset is 0, rather than where its value
            // would be
            let position = field.isAbsent ? 0 : UInt32(truncatingIfNeeded: writer.position &- start)
            writer.writeSlot(position, at: slot, offsetType: offsetType)
            field.write(to: &writer, offsetType: offsetType, following: fields, from: &next)
            slot &+= width
        }
    }
}

extension TableBuilder {
    /// Writes the table at the writer's position
    func write(to writer: inout ByteWriter) {
        var next = 0
        header.write(fields: fields, from: &next, to: &writer)
    }
}

extension NestedTable {
    /// Writes the table at the writer's position, without padding: a builder
    /// in its own layout, and bytes as they are
    func write(to writer: inout ByteWriter) {
        switch self {
        case .builder(let builder): builder.write(to: &writer)
        case .bytes(let bytes): writer.writeBytes(bytes)
        }
    }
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

    mutating func writeScalar(_ bits: UInt64, size: Int) {
        let start = reserve(size)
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
        let size = MemoryLayout<T>.size
        // An array's byte length fits in an Int
        let start = reserve(values.count &* size)

        if elementsInHostOrder {
            values.withUnsafeBytes { elements in
                UnsafeMutableRawBufferPointer(rebasing: bytes[start..<start &+ elements.count])
                    .copyMemory(from: elements)
            }
            return
        }

        for (index, element) in values.enumerated() {
            element.store(to: address(start &+ index &* size))
        }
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
        let start = reserve(values.count &* 2)

        for (index, value) in values.enumerated() {
            Float16Bits(value).store(to: address(start &+ index &* 2))
        }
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
