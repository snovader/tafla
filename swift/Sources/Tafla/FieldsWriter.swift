// Writes a builder's tables from their fields. Each table is written by a
// function specialized for its offset type, `W`, so that every slot is one
// store: a table's offset type is checked once, rather than at every slot.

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

extension TableHeader {
    /// Writes the table at the writer's position, with the writer of its
    /// offset type
    @inline(__always)
    func write<Records: RandomAccessCollection<Field>>(
        fields: Records,
        from next: inout Int,
        to writer: inout ByteWriter
    ) where Records.Index == Int {
        switch layout.offsetType {
        case .uint8: write(UInt8.self, fields: fields, from: &next, to: &writer)
        case .uint16: write(UInt16.self, fields: fields, from: &next, to: &writer)
        case .uint32: write(UInt32.self, fields: fields, from: &next, to: &writer)
        }
    }

    /// Writes a nested table, whose offsets are those of its parent's `W`
    /// unless it was nested from a builder of another layout
    @inline(__always)
    func write<W: FixedWidthInteger & UnsignedInteger, Records: RandomAccessCollection<Field>>(
        nestedIn _: W.Type,
        fields: Records,
        from next: inout Int,
        to writer: inout ByteWriter
    ) where Records.Index == Int {
        if layout.offsetSize == MemoryLayout<W>.size {
            write(W.self, fields: fields, from: &next, to: &writer)
        } else {
            write(fields: fields, from: &next, to: &writer)
        }
    }

    /// Writes the table at the writer's position, in a layout of `W` offsets:
    /// its header, and then each field after its padding, with its offset
    /// from the table's start. Its fields are those of `fields` from `next`,
    /// each followed by those of a table nested from a builder that it
    /// records, and it moves `next` past them.
    func write<W: FixedWidthInteger & UnsignedInteger, Records: RandomAccessCollection<Field>>(
        _: W.Type,
        fields: Records,
        from next: inout Int,
        to writer: inout ByteWriter
    ) where Records.Index == Int {
        let start = writer.position
        let width = MemoryLayout<W>.size

        // The header, the slots and the offsets are within the table, whose
        // length the setters checked fits in its offset type, and `next`
        // within its records, so they neither overflow nor need a check to
        // convert
        let header = writer.reserve(Int(headerLength))
        if layout.isSized {
            writer.writeSlot(W.self, length, at: header)
        }
        if let version = layout.version {
            writer.writeSlot(W.self, version, at: header &+ (layout.isSized ? width : 0))
        }

        var slot = header &+ layout.headerSize
        for _ in 0..<Int(fieldCount) {
            let field = fields[next]
            next &+= 1

            // A scalar, the most common field, needs no padding
            if case .scalar(let bits, let size) = field {
                assert(size != 0, "A field that was never set")
                writer.writeOffset(W.self, from: start, at: slot)
                writer.writeScalar(bits, size: size)
            } else {
                field.write(W.self, at: slot, start: start, following: fields, from: &next, to: &writer)
            }
            slot &+= width
        }
    }
}

extension Field {
    /// Writes a field other than a scalar at the writer's position, after
    /// its padding, and its offset in `slot`, in a table of `W` offsets that
    /// starts at `start`. A table nested from a builder whose fields follow
    /// it takes them from `fields`, from `next`, and moves `next` past them.
    ///
    /// It's always inlined into the table's writer: the slot writes and
    /// reservations that it inlines in turn make it too long for the
    /// inliner, and a call of it for each field made `TableBuilder` 4–12%
    /// slower on tables of many arrays or scalars. Swift 6.4 weighs
    /// `@inline(__always)` by cost, and so called it from five of the six
    /// writers, of each offset type for `Fields` and for an array of them;
    /// `@inline(always)`, from Swift 6.3, inlines it into every one.
    #if compiler(>=6.3)
        @inline(always)
    #else
        @inline(__always)
    #endif
    func write<W: FixedWidthInteger & UnsignedInteger, Records: RandomAccessCollection<Field>>(
        _: W.Type,
        at slot: Int,
        start: Int,
        following fields: Records,
        from next: inout Int,
        to writer: inout ByteWriter
    ) where Records.Index == Int {
        let width = MemoryLayout<W>.size

        // A count is at most the table's length, which the setter checked
        // fits in the offset type, so it converts without a check
        switch self {
        case .scalar(let bits, let size):
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeScalar(bits, size: size)
        case .absent:
            // An absent field's offset is 0, rather than where its value
            // would be
            writer.writeSlot(W.self, 0, at: slot)
        case .array(let values):
            writer.writePadding(values.alignment, from: start, after: width)
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeSlot(W.self, UInt32(truncatingIfNeeded: values.count))
            values.write(to: &writer)
        case .string(let value, let utf8Count):
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeSlot(W.self, UInt32(truncatingIfNeeded: utf8Count))
            writer.writeUTF8(of: value, count: utf8Count)
        case .structBytes(let bytes):
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeBytes(bytes)
        case .structArray(let bytes, let count, let alignment):
            writer.writePadding(alignment, from: start, after: width)
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeSlot(W.self, UInt32(truncatingIfNeeded: count))
            writer.writeBytes(bytes)
        case .tableBytes(let bytes, let alignment):
            writer.writePadding(alignment, from: start, after: 0)
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeBytes(bytes)
        case .table(let header, let alignment):
            writer.writePadding(alignment, from: start, after: 0)
            writer.writeOffset(W.self, from: start, at: slot)
            header.write(nestedIn: W.self, fields: fields, from: &next, to: &writer)
        case .sharedTable(let shared, let header, let alignment):
            writer.writePadding(alignment, from: start, after: 0)
            writer.writeOffset(W.self, from: start, at: slot)
            var first = 0
            header.write(nestedIn: W.self, fields: shared, from: &first, to: &writer)
        case .vector(let items):
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeVector(W.self, items)
        case .alignedVector(let items, let alignment):
            if !items.isEmpty {
                writer.writePadding(alignment, from: start, after: (items.count &+ 1) &* width)
            }
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeVector(W.self, items, alignment: alignment)
        case .vectorInPlace(let count, _):
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeVector(W.self, count: count, following: fields, from: &next)
        case .stringVector(let strings, _):
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeStringVector(strings, offsetType: OffsetType(size: width))
        }
    }
}

extension OffsetType {
    /// The offset type of `size`-byte offsets, 1, 2 or 4
    @inline(__always)
    init(size: Int) {
        switch size {
        case 1: self = .uint8
        case 2: self = .uint16
        default: self = .uint32
        }
    }
}

extension ByteWriter {
    /// Writes a slot of `W` at `position`, which was reserved. The table's
    /// length fits in its offset type, so its offsets, counts, lengths and
    /// ends do, and convert without a check.
    @inline(__always)
    func writeSlot<W: FixedWidthInteger & UnsignedInteger>(_: W.Type, _ value: UInt32, at position: Int) {
        precondition(
            UInt(bitPattern: position) <= UInt(bitPattern: limit &- MemoryLayout<W>.size),
            "A slot past the table"
        )
        address(position).storeBytes(of: W(truncatingIfNeeded: value).littleEndian, as: W.self)
    }

    /// Writes a slot of `W` at the writer's position
    @inline(__always)
    mutating func writeSlot<W: FixedWidthInteger & UnsignedInteger>(_: W.Type, _ value: UInt32) {
        writeSlot(W.self, value, at: reserve(MemoryLayout<W>.size))
    }

    /// Writes the offset of the writer's position from a table's `start` in
    /// the table's `slot`
    @inline(__always)
    func writeOffset<W: FixedWidthInteger & UnsignedInteger>(_: W.Type, from start: Int, at slot: Int) {
        writeSlot(W.self, UInt32(truncatingIfNeeded: position &- start), at: slot)
    }

    /// Writes the padding that aligns, to `alignment` from a table's `start`,
    /// what starts `after` bytes past the writer's position: an array's
    /// elements after its count, or a nested table's start
    @inline(__always)
    mutating func writePadding(_ alignment: Alignment, from start: Int, after: Int) {
        let offset = UInt64(truncatingIfNeeded: position &- start &+ after)
        // Fewer than 8 bytes, zeroed with a store rather than a call
        writePadding(Int(truncatingIfNeeded: alignment.padding(at: offset)))
    }

    /// Writes a vector's count, then each item followed by its end, counted
    /// from the vector's position, in the slots after the count
    mutating func writeVector<W: FixedWidthInteger & UnsignedInteger>(_: W.Type, _ items: [NestedTable]) {
        let vector = position
        let width = MemoryLayout<W>.size

        // The count, the ends and the items are within the table, whose
        // length the setter checked, so they neither overflow nor need a
        // check to convert
        writeSlot(W.self, UInt32(truncatingIfNeeded: items.count))
        let ends = reserve(items.count &* width)

        for index in items.indices {
            items[index].write(to: &self)
            writeSlot(W.self, UInt32(truncatingIfNeeded: position &- vector), at: ends &+ index &* width)
        }
    }

    /// Writes a vector as ``writeVector(_:_:)`` does, with the padding after
    /// each item but the last that starts the next at a multiple of
    /// `alignment` from the first, which the padding before the count
    /// aligned from the table's start. Each end includes that padding.
    mutating func writeVector<W: FixedWidthInteger & UnsignedInteger>(
        _: W.Type, _ items: [NestedTable], alignment: Alignment
    ) {
        let vector = position
        let width = MemoryLayout<W>.size

        // As in writeVector(_:_:), within the table
        writeSlot(W.self, UInt32(truncatingIfNeeded: items.count))
        let ends = reserve(items.count &* width)
        let first = position

        for index in items.indices {
            items[index].write(to: &self)
            if index &+ 1 < items.count {
                writePadding(alignment, from: first, after: 0)
            }
            writeSlot(W.self, UInt32(truncatingIfNeeded: position &- vector), at: ends &+ index &* width)
        }
    }

    /// Writes a vector of `count` tables recorded in place, as
    /// ``writeVector(_:_:)`` writes their builders, from the fields from
    /// `next`: each item's `table` field and then its own. It's kept out of
    /// the writer of each table, which it would make too long to inline its
    /// fields' writes.
    @inline(never)
    mutating func writeVector<W: FixedWidthInteger & UnsignedInteger, Records: RandomAccessCollection<Field>>(
        _: W.Type,
        count: Int,
        following fields: Records,
        from next: inout Int
    ) where Records.Index == Int {
        let vector = position
        let width = MemoryLayout<W>.size

        // As in writeVector(_:_:), within the table
        writeSlot(W.self, UInt32(truncatingIfNeeded: count))
        let ends = reserve(count &* width)

        for index in 0..<count {
            guard case .table(let header, _) = fields[next] else {
                preconditionFailure("A vector's item is a table")
            }
            next &+= 1

            header.write(W.self, fields: fields, from: &next, to: &self)
            writeSlot(W.self, UInt32(truncatingIfNeeded: position &- vector), at: ends &+ index &* width)
        }
    }
}
