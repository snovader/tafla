import Tafla
import Testing

// A vector of tables can be aligned: each item then starts at a multiple of
// the vector's alignment from the start of the table that holds the vector,
// so that the arrays of its items are read in place. Padding before the
// vector's count aligns the first item, and padding after each item but the
// last, which the item's end includes, the next. TableBuilder and the tests'
// TableSizer and TableWriter write the same bytes for such vectors, which
// read back, and the padding counts towards the length of the table that
// holds the vector alone.
//
// Strategy.swift's descriptions draw an alignment for every vector, which
// FormatTests.swift and the round trips check with items of any layout. The
// vectors here hold what needs padding more often: a few items of odd
// lengths, after a field of any length.

@Suite("Aligned vectors")
struct AlignedVectorTests {
    @Test func alignedVectorsAreWrittenAsTableBuilderWritesThemAndReadBack() async {
        await checkDrawn { draw in
            draw.tableOfAlignedItems()
        } _: { table throws in
            let built = try table.bytes()

            #expect(try table.sized().byteLength == built.count)
            #expect(try table.write() == built)
            #expect(try table.write(starting: .byOffsetType) == built)

            #expect(try withSpan(of: built) { try readTable($0, table) } == table)
        }
    }

    // Read from the bytes with TableReader, whose items end where their ends
    // say: every item starts at a multiple of the alignment, each but the
    // last is its table and the fewest bytes that align the next, and the
    // last ends where the field after the vector starts
    @Test func everyItemStartsAtAMultipleOfTheAlignmentAndTheLastIsNotPadded() async {
        await checkDrawn { draw in
            draw.tableOfAlignedItems()
        } _: { table throws in
            let aligned = try AlignedItems(of: table)
            let alignment = aligned.alignment.bytes

            for (index, item) in aligned.items.enumerated() {
                let last = index + 1 == aligned.items.count
                let padded = last ? 0 : padding(aligned.alignment, at: aligned.lengths[index])

                #expect(item.lowerBound % alignment == 0)
                #expect(item.count == aligned.lengths[index] + padded)
            }
            #expect(aligned.end == aligned.next)
        }
    }

    // An alignment of 1 pads nothing, and an alignment that the items
    // happen to meet already nothing either
    @Test func anAlignmentOfOneWritesTheBytesOfAVectorThatIsNotAligned() async {
        await checkDrawn { draw in
            draw.tableOfAlignedItems()
        } _: { table throws in
            let unpadded = try table.aligningVectors(to: nil).bytes()
            let byOne = table.aligningVectors(to: .one)

            #expect(try byOne.bytes() == unpadded)
            #expect(try byOne.write() == unpadded)
        }
    }

    // The drawn vectors need padding before their count and after their
    // items, for each alignment, and some need none
    @Test func theDrawnVectorsNeedPaddingBeforeTheirCountAndAfterTheirItems() throws {
        var draw = Draw(seed: 1)
        var before: Set<Alignment> = []
        var after: Set<Alignment> = []
        var unpadded = 0

        for _ in 0..<propertyChecks {
            let table = draw.tableOfAlignedItems()
            let aligned = try AlignedItems(of: table)
            let longer = try table.bytes().count - table.aligningVectors(to: nil).bytes().count

            let between = zip(aligned.items, aligned.lengths).dropLast().contains { $0.count > $1 }
            if between {
                after.insert(aligned.alignment)
            }
            if longer > 0 && !between {
                before.insert(aligned.alignment)
            }
            unpadded += longer == 0 ? 1 : 0
        }

        #expect(before == [.two, .four, .eight])
        #expect(after == [.two, .four, .eight])
        #expect(unpadded > 0)
    }

    // A uint8 and a vector of two tables of a uint16 each, of 3 bytes, in a
    // table of uint8 offsets. The count follows the uint8 at 3 when the
    // vector is aligned to 2, which puts the first item at 6, and two bytes
    // of padding when it's aligned to 4 or 8, which put it at 8. The padding
    // after the first item is in its end, and the second ends the table.
    @Test(arguments: [
        (Alignment.two, [2, 3, 7, 2, 7, 10, 1, 5, 0, 0, 1, 6, 0] as [UInt8]),
        (.four, [2, 5, 7, 0, 0, 2, 7, 10, 1, 5, 0, 0, 1, 6, 0]),
        (.eight, [2, 5, 7, 0, 0, 2, 11, 14, 1, 5, 0, 0, 0, 0, 0, 0, 1, 6, 0]),
    ])
    func padsBeforeTheCountAndAfterEachItemButTheLast(alignment: Alignment, expected: [UInt8]) throws {
        let layout = TableLayout(offsetType: .uint8)

        var items: [NestedTable] = []
        for value in [UInt16(5), 6] {
            var item = try TableBuilder(fields: 1, layout: layout)
            try item.setUInt16(value)
            items.append(.builder(item))
        }
        var builder = try TableBuilder(fields: 2, layout: layout)
        try builder.setUInt8(7)
        try builder.setVector(items, alignment: alignment)
        #expect(try builder.bytes() == expected)

        // The sizer adds the padding before each item, the first too
        var sizer = try TableSizer(fields: 2, layout: layout)
        sizer.addUInt8()
        sizer.addVector(count: 2)
        for _ in 0..<2 {
            sizer.addTable(alignment: alignment)
            let parent = sizer.startTable(fields: 1)
            sizer.addUInt16()
            sizer.endTable(parent)
        }
        #expect(try sizer.byteLength == expected.count)

        let written = try sizer.bytes { writer in
            writer.setUInt8(0, 7)
            let vector = writer.setVector(1, count: 2, alignment: alignment)
            for (index, value) in [UInt16(5), 6].enumerated() {
                let parent = writer.startTable(fields: 1)
                writer.setUInt16(0, value)
                writer.endTable(parent)
                writer.setItemEnd(vector, item: index, count: 2, alignment: alignment)
            }
        }
        #expect(written == expected)
    }

    // A vector of no items is its count alone, wherever it lies
    @Test(arguments: Alignment.allCases)
    func anEmptyAlignedVectorIsNotPadded(alignment: Alignment) throws {
        let fields: [Field] = [.uint8(7), .vector([], alignment: alignment), .uint8(9)]
        let table = Table(layout: TableLayout(offsetType: .uint8), fields: fields)
        let expected: [UInt8] = [3, 4, 5, 7, 0, 9]

        #expect(try table.bytes() == expected)
        #expect(try table.write() == expected)
    }

    // A table recorded in place among its parent's fields, with
    // setTable(fields:_:), takes an aligned vector as a builder does, and is
    // padded to the vector's alignment as a builder nested by default is
    @Test(arguments: Alignment.allCases)
    func aTableRecordedInPlaceHoldsAnAlignedVector(alignment: Alignment) throws {
        let layout = TableLayout(offsetType: .uint8)
        let item = Nested(from: .builder, table: Table(layout: layout, fields: [.uint16(5)]))
        let fields: [Field] = [.uint8(1), .vector([item, item], alignment: alignment)]
        let nested = Nested(from: .builder, table: Table(layout: layout, fields: fields))
        let table = Table(layout: layout, fields: [.uint8(7), .table(nested, alignment: nil)])

        let built = try table.bytes()
        #expect(try table.bytesInPlace() == built)
        #expect(try table.write() == built)
        // The nested table follows its parent's two offsets and uint8
        #expect(Int(built[1]) == 3 + padding(alignment, at: 3))
    }

    // Two items that fill a table of the offset type exactly when they
    // aren't padded: the vector's offset, its count and ends, an item of an
    // odd length, which every alignment pads, and the rest. Aligned, the
    // padding alone makes the table too long, and it fails with its own
    // length and offset type, by the builder's setter and by the sizer.
    @Test(arguments: [OffsetType.uint8, .uint16], [Alignment.two, .four, .eight])
    func paddingAloneCanMakeATableTooLong(offsetType: OffsetType, alignment: Alignment) throws {
        let limit = Int(offsetType.maxValue)
        let width = offsetType.size
        let first = filled(offsetType == .uint8 ? 1 : 0, offsetType)
        let firstLength = try first.bytes().count
        #expect(firstLength % 2 == 1)
        let second = filled(limit - 4 * width - firstLength - 3 * width - 1, offsetType)
        let items = [first, second].map { Nested(from: .builder, table: $0) }

        for unpadded in [nil, Alignment.one] {
            let fits = Table(layout: headerless(offsetType), fields: [.vector(items, alignment: unpadded)])
            let built = try fits.bytes()
            #expect(built.count == limit)
            #expect(try fits.write() == built)
        }

        let aligned = Table(layout: headerless(offsetType), fields: [.vector(items, alignment: alignment)])
        let padded = padding(alignment, at: 4 * width) + padding(alignment, at: firstLength)
        #expect(padded > 0)
        let tooLong = BuildError.tooLong(index: 0, length: UInt64(limit + padded), offsetType: offsetType)

        #expect(throws: tooLong) { try aligned.bytes() }
        #expect(throws: tooLong) { try aligned.sized().byteLength }
        #expect(throws: tooLong) { try aligned.write() }
    }

    // An item of exactly the 255 bytes that its uint8 offsets address, in an
    // aligned vector of a wider table, with an item after it: the byte of
    // padding between them counts towards the vector's table alone, so the
    // item fits, and its end is 256 bytes after its start. A byte more in
    // the item fails with the item's own length and offset type.
    @Test(arguments: [OffsetType.uint16, .uint32], [Alignment.two, .four, .eight])
    func anItemAtItsLimitIsNotChargedForThePaddingAfterIt(parent: OffsetType, alignment: Alignment) throws {
        let last = Nested(from: .builder, table: filled(0, .uint8))
        let full = Nested(from: .builder, table: filled(255 - 4, .uint8))
        let table = Table(layout: headerless(parent), fields: [.vector([full, last], alignment: alignment)])

        let built = try table.bytes()
        #expect(try table.write() == built)
        #expect(try table.write(starting: .byOffsetType) == built)
        #expect(try withSpan(of: built) { try readTable($0, table) } == table)

        let aligned = try AlignedItems(of: table)
        #expect(aligned.lengths == [255, 4])
        #expect(aligned.items[0].count == 256)
        #expect(aligned.items[1].count == 4)
        #expect(aligned.end == built.count)

        let longer = Nested(from: .builder, table: filled(255 - 3, .uint8))
        let tooLong = BuildError.tooLong(index: 1, length: 256, offsetType: .uint8)
        let failing = Table(layout: headerless(parent), fields: [.vector([longer, last], alignment: alignment)])

        #expect(throws: tooLong) { try failing.bytes() }
        #expect(throws: tooLong) { try failing.sized().byteLength }
        #expect(throws: tooLong) { try failing.write() }
    }
}

/// A table without a header of a uint8 and an array of `count` bytes, which
/// is `count` bytes and its two offsets, the uint8 and the array's count
private func filled(_ count: Int, _ offsetType: OffsetType) -> Table {
    Table(layout: headerless(offsetType), fields: [.uint8(7), .uint8Array(Array(repeating: 9, count: count))])
}

/// Where the items of a table's first aligned vector lie in the bytes that
/// `TableBuilder` writes for it, as a `TableReader` finds them
private struct AlignedItems {
    let alignment: Alignment
    /// The bytes of each item, from the table's start, up to its end
    var items: [Range<Int>] = []
    /// The length of each item's own table
    var lengths: [Int] = []
    /// Where the last item ends, or the vector's count, when it has none
    var end = 0
    /// Where the field after the vector starts, or the table ends
    var next = 0

    init(of table: Table) throws {
        let field = table.fields.firstIndex { field in
            if case .vector(_, _?) = field {
                return true
            }
            return false
        }
        guard let field, case .vector(let described, let alignment?) = table.fields[field] else {
            throw Mismatch(.disagreement, "The table holds no aligned vector")
        }
        self.alignment = alignment

        let bytes = try table.bytes()
        for item in described {
            lengths.append(try item.table.bytes().count)
        }

        try withSpan(of: bytes) { span throws in
            let reader = TableReader(span, layout: table.layout)
            let position = try reader.rootOffset(field)
            let vector = try reader.vector(at: position)

            end = position + table.layout.offsetSize
            for index in vector.indices {
                let item = span.byteOffsets(of: try vector.item(at: index))!
                items.append(item)
                end = item.upperBound
            }

            let last = field + 1 == table.fields.count
            next = try last ? bytes.count : reader.rootOffset(field + 1)
        }
    }
}

extension Table {
    /// The table with the items of each of its own vectors aligned to
    /// `alignment`, or unpadded for `nil`
    fileprivate func aligningVectors(to alignment: Alignment?) -> Table {
        var table = self
        for (index, field) in fields.enumerated() {
            if case .vector(let items, _) = field {
                table.fields[index] = .vector(items, alignment: alignment)
            }
        }

        return table
    }
}

extension Draw {
    /// A table of any layout that holds a uint8 array of up to 7 bytes, a
    /// vector aligned to 2, 4 or 8, and at times to 1, of up to three items,
    /// and at times a uint8 after it. The items have no header and an offset
    /// type of their own, so that a `TableWriter` writes them in place, and
    /// hold a few fields of any type, tables and vectors among them.
    fileprivate mutating func tableOfAlignedItems() -> Table {
        let layout = layout()
        let alignment: Alignment = weighted([
            (1, { _ in .one }),
            (9, { $0.element(of: [.two, .four, .eight]) }),
        ])

        let narrow = layout.offsetType == .uint8
        let items = (0..<int(0...3)).map { _ in
            let offsetType = offsetType()
            var item = nested(layouts: { _ in headerless(offsetType) }, depth: 1, small: true)
            item.from = .builder
            item.table = item.table.nestedInPlace()
            if narrow {
                item.table.fields = Array(item.table.fields.prefix(2))
            }
            return item
        }

        var fields: [Field] = [.uint8Array(array(most: 7) { $0.integer() }), .vector(items, alignment: alignment)]
        if bool() {
            fields.append(.uint8(integer()))
        }
        let version: UInt32? = layout.isVersioned ? 0 : nil

        // With the items that fit, or another draw where they don't
        let table = fitted(Table(layout: layout, version: version, fields: fields))
        return table.fields.count == fields.count ? table : tableOfAlignedItems()
    }
}
