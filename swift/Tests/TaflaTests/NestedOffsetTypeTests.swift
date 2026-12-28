import Tafla
import Testing

// A nested table has an offset type of its own, whatever its parent's. Tables
// of mixed offset types read back, TableBuilder and the tests' TableSizer and
// TableWriter write the same bytes for them, and each is limited to what its
// own offset type addresses. A table with another offset type than the table
// that holds it is read within its own bytes: a vector's item up to its end,
// whatever lies after it.
//
// The descriptions are Strategy.swift's, whose nested tables and vector items
// draw offset types of their own, narrower and wider than their parent's, two
// deep.

@Suite("Nested offset types")
struct NestedOffsetTypeTests {
    // With each nested table started by its parent's offset type where it's
    // the same, and with every nested table started by its own
    @Test func tablesOfMixedOffsetTypesAreWrittenAsTableBuilderWritesThemAndReadBack() async {
        await checkTables { table throws in
            let inPlace = table.nestedInPlace()
            let built = try inPlace.bytes()

            #expect(try inPlace.sized().byteLength == built.count)
            #expect(try inPlace.write() == built)
            #expect(try inPlace.sized(starting: .byOffsetType).byteLength == built.count)
            #expect(try inPlace.write(starting: .byOffsetType) == built)

            #expect(try withSpan(of: built) { try readTable($0, inPlace) } == inPlace)
        }
    }

    // Tables that hold a table or a vector's items of another offset type
    // than their own, which hold tables of yet another in turn, are among
    // those that the property above draws
    @Test func theDrawnTablesChangeOffsetTypesTwoDeep() {
        var draw = Draw(seed: 1)
        var narrower = 0
        var wider = 0
        var twice = 0

        for _ in 0..<propertyChecks {
            let table = draw.table()
            for child in nestedTables(of: table) {
                let (own, parent) = (child.layout.offsetSize, table.layout.offsetSize)
                narrower += own < parent ? 1 : 0
                wider += own > parent ? 1 : 0
                twice += own != parent && nestedTables(of: child).contains { $0.layout.offsetSize != own } ? 1 : 0
            }
        }

        #expect(narrower > 0)
        #expect(wider > 0)
        #expect(twice > 0)
    }

    // The bytes of the item are overwritten, so that its offsets, counts and
    // ends point anywhere. Whatever then follows the item, or nothing at all,
    // every field of it, the tables nested in it among them, reads as the
    // same value or fails with the same decode error.
    @Test func anItemOfAnotherOffsetTypeReadsTheSameWhateverFollowsIt() async {
        await checkDrawn { draw in
            let vector = draw.tableOfBoundedItems()
            return BoundedItem(table: vector.table, field: vector.field, corruption: draw.itemCorruption())
        } _: { drawn in
            try drawn.check()
        }
    }

    // A nested table of exactly the bytes that its own offset type addresses
    // is written and read back, in a parent of a wider offset type, and a
    // byte more fails with the nested table's length and offset type, by
    // TableBuilder's setter of the field that made it too long and by the
    // sizer, which names the nested table's last field
    @Test(arguments: [(OffsetType.uint8, OffsetType.uint16), (.uint8, .uint32), (.uint16, .uint32)])
    func aNestedTableIsLimitedByItsOwnOffsetType(offsetType: OffsetType, parent: OffsetType) throws {
        let limit = Int(offsetType.maxValue)
        // Two offsets, a uint8, and an array's count and bytes
        let most = limit - 3 * offsetType.size - 1

        for vector in [false, true] {
            let full = holding(filled(most, offsetType), in: parent, vector: vector)
            let built = try full.bytes()
            #expect(built.count == limit + parent.size * (vector ? 3 : 1))
            #expect(try full.write() == built)
            #expect(try full.write(starting: .byOffsetType) == built)
            #expect(try withSpan(of: built) { try readTable($0, full) } == full)

            let longer = holding(filled(most + 1, offsetType), in: parent, vector: vector)
            let tooLong = BuildError.tooLong(index: 1, length: UInt64(limit) + 1, offsetType: offsetType)
            #expect(throws: tooLong) { try longer.bytes() }
            #expect(throws: tooLong) { try longer.sized().byteLength }
            #expect(throws: tooLong) { try longer.write() }
        }
    }

    // A nested table that fits its own offset type in a parent of the same
    // or a narrower one that it makes too long: the parent's error, with the
    // parent's length and offset type
    @Test(arguments: [(OffsetType.uint8, OffsetType.uint8), (.uint16, .uint16), (.uint16, .uint8), (.uint32, .uint8)])
    func aNestedTableThatFitsCanMakeItsParentTooLong(offsetType: OffsetType, parent: OffsetType) throws {
        let limit = Int(min(offsetType.maxValue, parent.maxValue))
        let most = limit - 3 * offsetType.size - 1

        for vector in [false, true] {
            let table = holding(filled(most, offsetType), in: parent, vector: vector)
            // The parent's offset, and a vector's count and end, before it
            let length = UInt64(limit + parent.size * (vector ? 3 : 1))
            let tooLong = BuildError.tooLong(index: 0, length: length, offsetType: parent)

            #expect(throws: tooLong) { try table.bytes() }
            #expect(throws: tooLong) { try table.sized().byteLength }
            #expect(throws: tooLong) { try table.write(starting: .byOffsetType) }
        }
    }

    // The sizer keeps the first nested table that's too long for its own
    // offset type, whether or not the root is too long for its own too
    @Test func theSizerNamesTheFirstNestedTableTooLongForItsOffsetType() throws {
        var sizer = try TableSizer(fields: 2, layout: TableLayout(offsetType: .uint8))
        for count in [300, 400] {
            sizer.addTable(alignment: .one)
            let parent = sizer.startTable(fields: 1, offsetType: .uint16)
            let child = sizer.startTable(fields: 1, offsetType: .uint8)
            sizer.addUInt8Array(count: count)
            sizer.endTable(child)
            sizer.endTable(parent)
        }

        let tooLong = BuildError.tooLong(index: 0, length: 302, offsetType: .uint8)
        #expect(throws: tooLong) { try sizer.byteLength }
        #expect(throws: tooLong) { try sizer.bytes { _ in Issue.record("The table was written") } }
    }

    // A nested table of uint32 offsets past 4 GiB, which the sizer counts
    // without allocating, is checked where it ends, as one of a narrower
    // offset type is: the error is the nested table's, with its last field
    // and its own length, rather than the root's, which is too long too
    @Test func theSizerChecksANestedTableOfUInt32OffsetsWhereItEnds() throws {
        let arrays = 5
        let count = 1 << 30

        var sizer = try TableSizer(fields: 1, layout: TableLayout(offsetType: .uint32))
        sizer.addTable(alignment: .one)
        let parent = sizer.startTable(fields: arrays, offsetType: .uint32)
        for _ in 0..<arrays {
            sizer.addUInt8Array(count: count)
        }
        sizer.endTable(parent)

        // Each array's offset, count and bytes
        let length = UInt64(arrays) * (4 + 4 + UInt64(count))
        let tooLong = BuildError.tooLong(index: arrays - 1, length: length, offsetType: .uint32)
        #expect(throws: tooLong) { try sizer.byteLength }
        #expect(throws: tooLong) { try sizer.bytes { _ in Issue.record("The table was written") } }
    }

    // Forty tables, one in another, each of another offset type than the one
    // that holds it, deeper than TableBuilder records in place, which it
    // writes from nested builders at any depth. Each holds a byte and the
    // next, so the outermost, of uint8 offsets, is 223 bytes. The tests'
    // builder, writers and reader recurse into each table, on a thread whose
    // stack holds forty of AddressSanitizer's frames too.
    @Test func aChainOfFortyTablesOfMixedOffsetTypesIsWrittenAndRead() throws {
        let depth = 40
        #expect(depth > TableBuilder.maxDepth)

        let chain = try onSmallStack { Result { try WrittenChain(depth: depth) } }.get()
        #expect(chain.built.count == 223)
        #expect(chain.written == chain.built)
        #expect(chain.writtenByOffsetType == chain.built)
        #expect(chain.readsBack)

        // Each table's byte, down to the innermost, through 39 nested tables
        try withSpan(of: chain.built) { bytes throws in
            var position = 0
            for level in (0..<depth).reversed() {
                let reader = TableReader(bytes, layout: headerless(WrittenChain.offsetType(at: level)))
                #expect(try reader.uint8(at: reader.fieldOffset(0, inTableAt: position)) == UInt8(level))
                if level > 0 {
                    position = try reader.fieldOffset(1, inTableAt: position)
                }
            }
        }
    }
}

/// A chain of tables, one in another, as `TableBuilder` and the tests'
/// writers write it, and whether it reads back
private struct WrittenChain: Sendable {
    let built: [UInt8]
    let written: [UInt8]
    let writtenByOffsetType: [UInt8]
    let readsBack: Bool

    /// The offset type of the table that holds `level` tables: `uint8` for
    /// the innermost, and for the outermost of forty
    static func offsetType(at level: Int) -> OffsetType {
        [.uint8, .uint32, .uint16][level % 3]
    }

    /// Writes and reads `depth` tables, each holding its level as a `uint8`
    /// and the table of the level below, from its builder
    init(depth: Int) throws {
        var table = Table(layout: headerless(Self.offsetType(at: 0)), fields: [.uint8(0)])
        for level in 1..<depth {
            table = Table(
                layout: headerless(Self.offsetType(at: level)),
                fields: [.uint8(UInt8(level)), .table(Nested(from: .builder, table: table), alignment: nil)]
            )
        }

        let built = try table.bytes()
        self.built = built
        written = try table.write()
        writtenByOffsetType = try table.write(starting: .byOffsetType)
        readsBack = try withSpan(of: built) { try readTable($0, table) } == table
    }
}

/// The tables nested in a table's fields and its vectors' items
private func nestedTables(of table: Table) -> [Table] {
    table.fields.flatMap { field -> [Table] in
        switch field {
        case .table(let nested, _): [nested.table]
        case .vector(let items, _): items.map(\.table)
        default: []
        }
    }
}

/// A table without a header of a uint8 and an array of `count` bytes
private func filled(_ count: Int, _ offsetType: OffsetType) -> Table {
    Table(layout: headerless(offsetType), fields: [.uint8(7), .uint8Array(Array(repeating: 9, count: count))])
}

/// A table of `offsetType` whose only field holds `nested`, unpadded, or a
/// vector of it alone
private func holding(_ nested: Table, in offsetType: OffsetType, vector: Bool) -> Table {
    let nested = Nested(from: .builder, table: nested)
    return Table(layout: headerless(offsetType), fields: [vector ? .vector([nested]) : .table(nested, alignment: .one)])
}

/// Bytes to overwrite in one item of a vector, and what to follow the item
/// with, so that a test can check that the item reads the same whatever
/// follows it
struct ItemCorruption: Sendable {
    /// Which item, by its remainder
    let item: Int
    /// Bytes of the item, by the remainder of their positions
    let overwrites: [(at: Int, byte: UInt8)]
    /// The seed of the bytes that follow the item
    let after: UInt64

    /// The table's bytes with an item of the vector in root field `field`
    /// overwritten, the item's index, and the same bytes up to the item's
    /// end followed by nothing, by zeros, by 0xff and by other bytes, as
    /// many as followed it and more. Returns `nil` for a vector of no items.
    func apply(
        to bytes: [UInt8], layout: TableLayout, field: Int
    ) throws -> (index: Int, bytes: [UInt8], followed: [[UInt8]])? {
        var bytes = bytes
        let found = try withSpan(of: bytes) { span throws -> (index: Int, range: Range<Int>)? in
            let reader = TableReader(span, layout: layout)
            let vector = try reader.vector(at: reader.rootOffset(field))
            guard !vector.isEmpty else {
                return nil
            }

            let index = item % vector.count
            return (index, span.byteOffsets(of: try vector.item(at: index))!)
        }
        guard let (index, range) = found else {
            return nil
        }

        for overwrite in overwrites where !range.isEmpty {
            bytes[range.lowerBound + overwrite.at % range.count] = overwrite.byte
        }

        var draw = Draw(seed: after)
        let rest = bytes.count - range.upperBound
        let followers: [[UInt8]] = [
            [],
            Array(repeating: 0, count: rest),
            Array(repeating: 0xff, count: rest),
            (0..<rest).map { _ in draw.integer() },
            (0..<rest + 16).map { _ in draw.byte() },
        ]

        return (index, bytes, followers.map { Array(bytes[..<range.upperBound]) + $0 })
    }
}

extension Draw {
    /// Up to four bytes to overwrite in an item, or none, so that it also
    /// reads as written
    mutating func itemCorruption() -> ItemCorruption {
        ItemCorruption(
            item: int(0...Int(UInt32.max)),
            overwrites: (0..<int(0...4)).map { _ in (at: int(0...Int(UInt32.max)), byte: byte()) },
            after: next()
        )
    }
}

/// A table with a vector whose items have another offset type than its own,
/// one of which is overwritten and read with other bytes after it
private struct BoundedItem: Sendable {
    let table: Table
    /// The root's field that holds the vector
    let field: Int
    let corruption: ItemCorruption

    func check() throws {
        guard case .vector(let items, _) = table.fields[field],
            let (index, bytes, followed) = try corruption.apply(to: table.bytes(), layout: table.layout, field: field)
        else {
            Issue.record("Field \(field) holds no items")
            return
        }
        let described = items[index].table

        let read = try outcome(of: bytes, index, described)
        if corruption.overwrites.isEmpty {
            #expect(read == .table(described))
        }
        for bytes in followed {
            #expect(try outcome(of: bytes, index, described) == read)
        }
    }

    /// What reading item `index` of the vector as `described` gives
    private func outcome(of bytes: [UInt8], _ index: Int, _ described: Table) throws -> Outcome {
        // In a larger buffer of 0xff, which a read past the bytes would find
        try withSpan(of: bytes, atByteOffset: 0) { span throws in
            let reader = TableReader(span, layout: table.layout)
            let vector = try reader.vector(at: reader.rootOffset(field))
            let layout = described.layout

            do {
                let item =
                    layout == headerless(layout.offsetType)
                    ? try vector.item(at: index, offsetType: layout.offsetType) : try vector.item(at: index)
                return .table(try readTable(item, described))
            } catch let error as DecodeError {
                return .error(error)
            } catch let mismatch as Mismatch where mismatch.kind != .disagreement {
                return .mismatch(mismatch.description)
            }
        }
    }

    /// What reading an item gives: its values, a decode error, or a mismatch
    /// with its description that bytes can cause
    private enum Outcome: Equatable {
        case table(Table)
        case error(DecodeError)
        case mismatch(String)
    }
}

extension Draw {
    /// A table of any layout with a vector of one to three items of other
    /// offset types than its own, with or without headers, which hold tables
    /// and vectors of any offset type in turn, among fields of any type
    fileprivate mutating func tableOfBoundedItems() -> (table: Table, field: Int) {
        let layout = layout()
        let others = OffsetType.allCases.filter { $0 != layout.offsetType }

        // Fewer and shorter in a table of uint8 offsets, whose 255 bytes
        // hold them
        let narrow = layout.offsetType == .uint8
        let items = (0..<int(1...(narrow ? 2 : 3))).map { _ in
            let offsetType = element(of: others)
            let header = bool()
            let itemLayout = { (draw: inout Draw) in
                header
                    ? TableLayout(sized: draw.bool(), version: draw.bool() ? 0 : nil, offsetType: offsetType)
                    : headerless(offsetType)
            }

            var item = nested(layouts: itemLayout, depth: 1, small: true)
            if narrow {
                item.table.fields = Array(item.table.fields.prefix(2))
            }
            return item
        }

        let before = array(most: 2) { $0.value(Limits(small: true)) }
        let after = array(most: 2) { $0.value(Limits(small: true)) }
        let version: UInt32? = layout.isVersioned ? 0 : nil

        // With the fields around the vector that fit with it, or another
        // draw where the vector alone is too long
        for kept in [before, []] {
            let table = fitted(Table(layout: layout, version: version, fields: kept + [.vector(items)] + after))
            if table.fields.count > kept.count {
                return (table, kept.count)
            }
        }
        return tableOfBoundedItems()
    }
}
