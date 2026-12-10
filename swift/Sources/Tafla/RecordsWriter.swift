// Writes a builder's tables from their records. Each table is written by a
// function specialized for its offset type, `W`, so that every slot is one
// store: a table's offset type is checked once, rather than at every slot.

extension TableBuilder {
    /// Writes the table at the writer's position
    func write(to writer: inout ByteWriter) {
        records.words.withWords { words in
            var position = RecordsPosition(word: 0, value: 0)
            let table = TableWrite(
                fieldCount: Int(header.fieldCount),
                isSized: header.layout.isSized,
                version: header.layout.version,
                length: header.length
            )

            switch header.layout.offsetType {
            case .uint8: table.write(UInt8.self, words, records.values, from: &position, to: &writer)
            case .uint16: table.write(UInt16.self, words, records.values, from: &position, to: &writer)
            case .uint32: table.write(UInt32.self, words, records.values, from: &position, to: &writer)
            }
        }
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

/// A table to write from records: its number of fields, and its header's
/// slots, if its layout has them
struct TableWrite {
    let fieldCount: Int
    let isSized: Bool
    let version: UInt32?
    /// The table's length, which a sized table's header holds
    let length: UInt32

    /// A table recorded in place, which has no header
    @inline(__always)
    init(inPlace head: Head) {
        self.init(fieldCount: head.count, isSized: false, version: nil, length: 0)
    }

    @inline(__always)
    init(fieldCount: Int, isSized: Bool, version: UInt32?, length: UInt32) {
        self.fieldCount = fieldCount
        self.isSized = isSized
        self.version = version
        self.length = length
    }

    /// A nested table, from its head, and the next word when its layout has a
    /// header, which `position` moves past
    @inline(__always)
    init(nested head: Head, _ words: UnsafePointer<UInt64>, from position: inout RecordsPosition) {
        guard head.hasHeader else {
            self.init(inPlace: head)
            return
        }

        let header = words[position.word]
        position.word &+= 1
        self.init(
            fieldCount: head.count,
            isSized: head.isSized,
            version: head.isVersioned ? UInt32(truncatingIfNeeded: header &>> 32) : nil,
            length: UInt32(truncatingIfNeeded: header)
        )
    }

    /// Writes the table at the writer's position, in a layout of `W` offsets:
    /// its header, and then each field after its padding, with its offset
    /// from the table's start. Its fields are the records from `position`,
    /// each followed by those of a table that it nests, and it moves
    /// `position` past them.
    func write<W: FixedWidthInteger & UnsignedInteger>(
        _: W.Type,
        _ words: UnsafePointer<UInt64>,
        _ values: Values,
        from position: inout RecordsPosition,
        to writer: inout ByteWriter
    ) {
        let start = writer.position
        let width = MemoryLayout<W>.size

        // The header, the slots and the offsets are within the table, whose
        // length the setters checked fits in its offset type, so they neither
        // overflow nor need a check to convert
        let headerSize = (isSized ? width : 0) &+ (version != nil ? width : 0)
        let header = writer.reserve(headerSize &+ fieldCount &* width)
        if isSized {
            writer.writeSlot(W.self, length, at: header)
        }
        if let version {
            writer.writeSlot(W.self, version, at: header &+ (isSized ? width : 0))
        }

        var slot = header &+ headerSize
        for _ in 0..<fieldCount {
            let head = Head(word: words[position.word])
            position.word &+= 1

            // A scalar of up to 4 bytes, the most common field, holds its
            // bits in its head, and its size is 1 shifted by its kind
            if head.kind <= Kind.scalar4.rawValue {
                writer.writeSlot(W.self, UInt32(truncatingIfNeeded: writer.position &- start), at: slot)
                writer.writeScalar(UInt64(truncatingIfNeeded: head.count), size: 1 &<< Int(head.kind))
            } else {
                writeField(W.self, head, at: slot, start: start, words, values, from: &position, to: &writer)
            }
            slot &+= width
        }
    }

    /// Writes a field other than a scalar of up to 4 bytes, after its
    /// padding, and its offset in `slot`
    @inline(__always)
    private func writeField<W: FixedWidthInteger & UnsignedInteger>(
        _: W.Type,
        _ head: Head,
        at slot: Int,
        start: Int,
        _ words: UnsafePointer<UInt64>,
        _ values: Values,
        from position: inout RecordsPosition,
        to writer: inout ByteWriter
    ) {
        let width = MemoryLayout<W>.size

        switch head.recordKind {
        case .scalar1, .scalar2, .scalar4:
            preconditionFailure("A scalar of up to 4 bytes is written by the table")
        case .scalar8:
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeScalar(words[position.word], size: 8)
            position.word &+= 1
        case .absent:
            // An absent field's offset is 0, rather than where its value
            // would be
            writer.writeSlot(W.self, 0, at: slot)
        case .string:
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeSlot(W.self, UInt32(truncatingIfNeeded: head.count))
            values.withValue(at: position.nextValue()) { value in
                guard case .string(let string) = value else {
                    preconditionFailure("A string's value is a string")
                }
                writer.writeUTF8(of: string, count: head.count)
            }
        case .array:
            writer.writePadding(head.alignment, from: start, after: width)
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeSlot(W.self, UInt32(truncatingIfNeeded: head.count))
            values.withValue(at: position.nextValue()) { value in
                guard case .array(let elements) = value else {
                    preconditionFailure("An array's value is its elements")
                }
                elements.write(to: &writer)
            }
        case .structBytes:
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeBytes(of: values, at: position.nextValue())
        case .structArray:
            writer.writePadding(head.alignment, from: start, after: width)
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeSlot(W.self, UInt32(truncatingIfNeeded: head.count))
            writer.writeBytes(of: values, at: position.nextValue())
        case .tableBytes:
            writer.writePadding(head.alignment, from: start, after: 0)
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeBytes(of: values, at: position.nextValue())
        case .table:
            writer.writePadding(head.alignment, from: start, after: 0)
            writer.writeOffset(W.self, from: start, at: slot)
            let table = TableWrite(nested: head, words, from: &position)
            if head.isShared {
                table.writeShared(head, words, values, from: &position, to: &writer)
            } else {
                table.write(W.self, offsetSize: head.offsetSize, words, values, from: &position, to: &writer)
            }
        case .vector:
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeVector(W.self, values.tables(at: position.nextValue()))
        case .vectorInPlace:
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeVector(W.self, count: head.count, words, values, from: &position)
        case .stringVector:
            writer.writeOffset(W.self, from: start, at: slot)
            writer.writeStringVector(values.strings(at: position.nextValue()), offsetType: OffsetType(size: width))
        }
    }

    /// Writes a nested table, of `offsetSize`-byte offsets, which are those of
    /// its parent's `W` unless it was nested from a builder of another layout
    @inline(__always)
    func write<W: FixedWidthInteger & UnsignedInteger>(
        _: W.Type,
        offsetSize: Int,
        _ words: UnsafePointer<UInt64>,
        _ values: Values,
        from position: inout RecordsPosition,
        to writer: inout ByteWriter
    ) {
        if offsetSize == MemoryLayout<W>.size {
            write(W.self, words, values, from: &position, to: &writer)
            return
        }

        switch offsetSize {
        case 1: write(UInt8.self, words, values, from: &position, to: &writer)
        case 2: write(UInt16.self, words, values, from: &position, to: &writer)
        default: write(UInt32.self, words, values, from: &position, to: &writer)
        }
    }

    /// Writes a table nested from a builder whose words or values, or both,
    /// it shares, as the parent's next value holds them, and whose others follow
    /// it in the parent's records from `position`, which it moves past them
    @inline(never)
    func writeShared(
        _ head: Head,
        _ words: UnsafePointer<UInt64>,
        _ values: Values,
        from position: inout RecordsPosition,
        to writer: inout ByteWriter
    ) {
        let (sharedWords, sharedValues) = values.shared(at: position.nextValue())
        var nested = RecordsPosition(
            word: sharedWords == nil ? position.word : 0,
            value: sharedValues == nil ? position.value : 0
        )

        // The parent's values are passed as they are, rather than through an
        // optional or a closure, either of which copies them
        if let sharedValues {
            write(head, sharedWords, words, Values(sharing: sharedValues), from: &nested, to: &writer)
        } else {
            write(head, sharedWords, words, values, from: &nested, to: &writer)
            position.value = nested.value
        }
        if sharedWords == nil { position.word = nested.word }
    }
}

extension TableWrite {
    /// Writes a nested table whose words are `sharedWords`, or follow its
    /// head in `words` where that's `nil`
    @inline(__always)
    private func write(
        _ head: Head,
        _ sharedWords: [UInt64]?,
        _ words: UnsafePointer<UInt64>,
        _ values: Values,
        from position: inout RecordsPosition,
        to writer: inout ByteWriter
    ) {
        guard let sharedWords else {
            write(UInt32.self, offsetSize: head.offsetSize, words, values, from: &position, to: &writer)
            return
        }

        sharedWords.withUnsafeBufferPointer { shared in
            let words = shared.baseAddress.unsafelyUnwrapped
            write(UInt32.self, offsetSize: head.offsetSize, words, values, from: &position, to: &writer)
        }
    }
}

extension ByteWriter {
    /// Writes the bytes of a struct, an array of structs or a nested table,
    /// the value at `index`
    @inline(__always)
    mutating func writeBytes(of values: Values, at index: Int) {
        values.withValue(at: index) { value in
            guard case .bytes(let bytes) = value else {
                preconditionFailure("The field's value is its bytes")
            }
            writeBytes(bytes)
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

    /// Writes a vector of `count` tables recorded in place, as
    /// ``writeVector(_:_:)`` writes their builders, from the records from
    /// `next`: each item's `table` head and then its own fields. It's kept
    /// out of the writer of each table, which it would make too long to
    /// inline its fields' writes.
    @inline(never)
    mutating func writeVector<W: FixedWidthInteger & UnsignedInteger>(
        _: W.Type,
        count: Int,
        _ words: UnsafePointer<UInt64>,
        _ values: Values,
        from position: inout RecordsPosition
    ) {
        let vector = self.position
        let width = MemoryLayout<W>.size

        // As in writeVector(_:_:), within the table
        writeSlot(W.self, UInt32(truncatingIfNeeded: count))
        let ends = reserve(count &* width)

        for index in 0..<count {
            let head = Head(word: words[position.word])
            position.word &+= 1
            assert(head.kind == Kind.table.rawValue, "A vector's item is a table")

            TableWrite(inPlace: head).write(W.self, words, values, from: &position, to: &self)
            writeSlot(W.self, UInt32(truncatingIfNeeded: self.position &- vector), at: ends &+ index &* width)
        }
    }
}
