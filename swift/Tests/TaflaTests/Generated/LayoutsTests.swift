import GeneratedLayouts
import Tafla
import Testing

// The code generated from schemas/layouts.tafla, which has a message of the
// same fields in each layout that the other example schemas lack, so that
// together they hold every offset type, with and without the table's length
// and a version in its header. GeneratedTests.swift checks
// that each writes the tables that TableBuilder writes, or fails as it fails,
// reads back what it writes, reads the version of tables of any version and
// rejects those of other versions.
//
// Its pages have uint8 offsets, in a batch of uint16 offsets, whose reader
// bounds each by its end, and in one of uint8 offsets, whose reader reads
// them in place, and hold pages of their own. A page too long for its own
// offset type fails whatever its batch's, and TableBuilder's error then names
// the page's field that made it too long, where the generated code's names
// its last, so only the errors' offset types are compared.

/// A message of the schema, each of whose fields' structs holds an `id`, a
/// `name` and `values`
protocol LayoutFields: GeneratedFields {
    init(id: UInt32, name: String, values: [UInt16])
}

let layoutsMessages = [
    layoutMessage(
        Uint8OffsetsVersionedFields.self,
        "Uint8OffsetsVersioned",
        .uint8,
        version: 255,
        versionOf: { bytes throws(DecodeError) in try Uint8OffsetsVersioned.version(of: bytes) }
    ) { bytes throws(DecodeError) in
        let message = try Uint8OffsetsVersioned(bytes)
        return try Uint8OffsetsVersionedFields(id: message.id, name: message.name, values: Array(message.values))
    },
    layoutMessage(Uint16OffsetsSizedFields.self, "Uint16OffsetsSized", .uint16, sized: true) {
        bytes throws(DecodeError) in
        let message = Uint16OffsetsSized(bytes)
        return try Uint16OffsetsSizedFields(id: message.id, name: message.name, values: Array(message.values))
    },
    layoutMessage(
        Uint16OffsetsVersionedFields.self,
        "Uint16OffsetsVersioned",
        .uint16,
        version: 65535,
        versionOf: { bytes throws(DecodeError) in try Uint16OffsetsVersioned.version(of: bytes) }
    ) { bytes throws(DecodeError) in
        let message = try Uint16OffsetsVersioned(bytes)
        return try Uint16OffsetsVersionedFields(id: message.id, name: message.name, values: Array(message.values))
    },
    layoutMessage(Uint32OffsetsSizedFields.self, "Uint32OffsetsSized", .uint32, sized: true) {
        bytes throws(DecodeError) in
        let message = Uint32OffsetsSized(bytes)
        return try Uint32OffsetsSizedFields(id: message.id, name: message.name, values: Array(message.values))
    },
    Message(
        "layouts.Batch",
        layout: TableLayout(sized: true, offsetType: .uint16),
        draw: { draw in
            BatchFields(tag: draw.integer(), pages: draw.array(most: 3) { $0.page(depth: 2) }, tail: draw.integer())
        },
        read: { bytes throws(DecodeError) in
            let batch = Batch(bytes)
            return try BatchFields(tag: batch.tag, pages: pages(of: batch.pages), tail: batch.tail)
        },
        failsAlike: tooLongForTheSameOffsetType
    ),
    Message(
        "layouts.SmallBatch",
        layout: TableLayout(offsetType: .uint8),
        draw: { draw in
            SmallBatchFields(first: draw.page(depth: 1), pages: draw.array(most: 2) { $0.page(depth: 1) })
        },
        read: { bytes throws(DecodeError) in
            let batch = SmallBatch(bytes)
            return try SmallBatchFields(first: PageFields(reading: batch.first), pages: pages(of: batch.pages))
        },
        failsAlike: tooLongForTheSameOffsetType
    ),
]

extension Uint8OffsetsVersionedFields: LayoutFields {}
extension Uint16OffsetsSizedFields: LayoutFields {}
extension Uint16OffsetsVersionedFields: LayoutFields {}
extension Uint32OffsetsSizedFields: LayoutFields {}
extension BatchFields: GeneratedFields {}
extension SmallBatchFields: GeneratedFields {}

extension PageFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint8
}

// The vectors that the schema aligns, to a page's alignment, its values'
extension BatchFields: AlignedVectorFields {
    static let vectorAlignments = ["pages": Alignment.eight]
}

extension PageFields: AlignedVectorFields {
    static let vectorAlignments = ["children": Alignment.eight]
}

/// Whether both errors are of a table too long for the same offset type
private func tooLongForTheSameOffsetType(_ written: BuildError, _ built: BuildError) -> Bool {
    guard case .tooLong(_, _, let writtenType) = written, case .tooLong(_, _, let builtType) = built else {
        return false
    }
    return writtenType == builtType
}

extension Draw {
    /// A page that holds pages `depth` deep, short enough to fit in its
    /// uint8 offsets more often than not
    fileprivate mutating func page(depth: Int) -> PageFields {
        PageFields(
            values: doubles(most: 3),
            label: bool() ? string(most: 12) : nil,
            children: depth > 0 && bool() ? array(most: 2) { $0.page(depth: depth - 1) } : nil
        )
    }
}

extension PageFields {
    init(reading page: borrowing Page) throws(DecodeError) {
        var children: [PageFields]?
        if let view = try page.children {
            children = try pages(of: view)
        }

        try self.init(values: Array(page.values), label: page.label, children: children)
    }
}

/// Every page of a vector, with the pages that it holds
private func pages(of view: borrowing PageVector) throws(DecodeError) -> [PageFields] {
    var pages: [PageFields] = []
    for index in view.indices {
        pages.append(try PageFields(reading: view[index]))
    }

    return pages
}

/// A chain of `depth` pages, each but the innermost holding the next as its
/// only child, which is 8 bytes and then 16 for each page that holds another,
/// whose child is aligned to 8
private func chain(depth: Int) -> PageFields {
    var page = PageFields(values: [])
    for _ in 1..<depth {
        page = PageFields(values: [], children: [page])
    }

    return page
}

/// A message of the schema, in the layout that its attributes set, whose
/// fields are drawn long enough to make a table of `uint8` offsets too long
/// at times
private func layoutMessage<Fields: LayoutFields>(
    _ type: Fields.Type,
    _ name: String,
    _ offsetType: OffsetType,
    sized: Bool = false,
    version: UInt32? = nil,
    versionOf: (@Sendable (RawSpan) throws(DecodeError) -> UInt32)? = nil,
    read: @escaping @Sendable (RawSpan) throws(DecodeError) -> Fields
) -> Message {
    Message(
        "layouts.\(name)",
        layout: TableLayout(sized: sized, version: version, offsetType: offsetType),
        version: version,
        draw: { draw in Fields(id: draw.integer(), name: draw.string(most: 48), values: draw.integers(most: 64)) },
        read: read,
        versionOf: versionOf
    )
}

@Suite("Generated layouts")
struct LayoutsTests {
    // The version in the header, as wide as the offsets, and then the
    // offsets, the id, the name's count and bytes, and the values' count and
    // elements, after a byte of padding that aligns them to 2 from the
    // table's start
    @Test func writesTheHeaderThatTheAttributesSet() throws {
        let fields = Uint8OffsetsVersionedFields(id: 1, name: "a", values: [2])

        #expect(try fields.serialize() == [255, 4, 8, 11, 1, 0, 0, 0, 1, 97, 0, 1, 2, 0])
        #expect(Uint8OffsetsVersioned.formatVersion == 255)
        #expect(Uint8OffsetsVersioned.layout == TableLayout(version: 255, offsetType: .uint8))
    }

    // A field that makes a table of uint8 offsets longer than 255 bytes fails
    // as TableBuilder's setter of the field fails: the values after the
    // version, the offsets, the id and the name, their count and 8 bytes
    @Test func throwsForATableTooLongForItsOffsets() throws {
        let fields = Uint8OffsetsVersionedFields(
            id: 1,
            name: String(repeating: "a", count: 240),
            values: [1, 2, 3, 4]
        )

        #expect(throws: BuildError.tooLong(index: 2, length: 1 + 3 + 4 + 1 + 240 + 1 + 8, offsetType: .uint8)) {
            try fields.serialize()
        }
    }

    // The batch's header, offsets, count and ends are uint16s, and each
    // page's offsets and counts, and the count and ends of its children,
    // uint8s. A page's values are aligned to 8 from the page's own start,
    // and each page to 8 from its batch's: a byte of padding before the
    // count puts the first at 16, and the 5 after its 19 bytes, which its
    // end includes, the second at 40. The last page has none after it. These
    // are the bytes of the conformance suite's aligned pages.
    @Test func writesAndReadsAlignedPagesWithOffsetsOfTheirOwnType() throws {
        let first = PageFields(values: [1.5], label: "a", children: [])
        let child = PageFields(values: [-2], label: "bc", children: [])
        let second = PageFields(values: [], label: "", children: [child])
        let fields = BatchFields(tag: 7, pages: [first, second], tail: 9)

        let bytes = try fields.serialize()
        #expect(bytes == (try build(fields, layout: Batch.layout, version: nil)))

        let expected = try #require(Suite.shared.valid.first { $0.name == "aligned-pages" })
        #expect(bytes == expected.bytes)

        let header: [UInt8] = [77, 0, 8, 0, 10, 0, 76, 0, 7, 0, 2, 0, 30, 0, 66, 0]
        let firstPage: [UInt8] = [7, 16, 18, 0, 0, 0, 0, 1] + littleEndianBytes(Double(1.5).bitPattern) + [1, 97, 0]
        let padding = [UInt8](repeating: 0, count: 5)
        #expect(Array(bytes.prefix(40)) == header + firstPage + padding)

        try withSpan(of: bytes) { span in
            let pages = try Batch(span).pages
            let children = try pages[1].children
            let label = try children?[0].label
            #expect(label == "bc")
        }

        let cut = try #require(Suite.shared.invalid.first { $0.name == "aligned-page-cut-short" })
        #expect(throws: DecodeError.outOfRange(position: 8, byteLength: 8, available: 8)) {
            try withSpan(of: cut.bytes) { span in
                _ = try Batch(span).pages[0].values
            }
        }
    }

    // A vector that isn't aligned, of the same pages, has no padding: its
    // count follows the first page, and each page the one before it
    @Test func writesPagesOfAVectorThatIsNotAlignedWithoutPadding() throws {
        let first = PageFields(values: [], label: "a")
        let pages = [PageFields(values: [1.5], label: "a"), PageFields(values: [], label: "b")]
        let fields = SmallBatchFields(first: first, pages: pages)

        let bytes = try fields.serialize()
        #expect(bytes == (try build(fields, layout: SmallBatch.layout, version: nil)))
        // The offsets, the first page padded to 8, of 10 bytes, the count
        // and ends at 18, and pages of 18 and 10 bytes, from 21 to 49
        let vector: [UInt8] = [2, 21, 31]
        #expect(bytes.count == 49)
        #expect(Array(bytes[18..<21]) == vector)
    }

    // A page of another offset type than its batch's ends where its item
    // does: with the first page's end before its padding and a byte early,
    // its label, the last of its bytes, lies past it, though within the batch
    @Test func boundsAPageOfAnotherOffsetTypeByItsEnd() throws {
        let pages = [PageFields(values: [1.5], label: "a"), PageFields(values: [], label: "b")]
        var bytes = try BatchFields(tag: 7, pages: pages, tail: 9).serialize()
        // The first end, after the header, three offsets, the tag, a byte of
        // padding and the count: the count and ends, the page and its padding
        #expect(bytes[12] == 6 + 18 + 6)
        bytes[12] -= 6 + 1

        try withSpan(of: bytes) { span in
            let values = try Array(Batch(span).pages[0].values)
            #expect(values == [1.5])
        }
        #expect(throws: DecodeError.outOfRange(position: 17, byteLength: 1, available: 17)) {
            try withSpan(of: bytes) { span in
                _ = try Batch(span).pages[0].label
            }
        }
    }

    @Test func readsPagesWithTheirParentsOffsetsInPlace() throws {
        let first = PageFields(values: [])
        var bytes = try SmallBatchFields(first: first, pages: [PageFields(values: [1.5])]).serialize()
        bytes[Int(bytes[1]) + 1] = 2 + 8
        try withSpan(of: bytes) { span in
            let value = try SmallBatch(span).pages[0].values[0]
            #expect(value.bitPattern == Double(1.5).bitPattern)
        }
    }

    // A page in a batch of another offset type, with its bytes overwritten,
    // so that its offsets, counts and its children's ends point anywhere,
    // reads as the same values or decode error whatever follows it: its
    // values, its label and the pages that it holds, which are read in place
    // within it
    @Test func aPageOfAnotherOffsetTypeReadsTheSameWhateverFollowsIt() async {
        await checkDrawn { draw in
            (
                fields: BatchFields(
                    tag: draw.integer(), pages: draw.array(most: 3) { $0.page(depth: 2) }, tail: draw.integer()),
                corruption: draw.itemCorruption()
            )
        } _: { drawn in
            guard let bytes = try? drawn.fields.serialize() else {
                return
            }

            try checkItemReadsTheSameWhateverFollowsIt(in: bytes, layout: Batch.layout, field: 1, drawn.corruption) {
                span, index throws(DecodeError) in
                try PageFields(reading: Batch(span).pages[index])
            }
        }
    }

    // A page's limit is its own offset type's, 255 bytes, in a batch of
    // uint16 offsets that has room for more: its three offsets, its values'
    // padding and count, and its label's count and 246 bytes. The byte of
    // padding after it, which aligns the next page, counts towards the batch
    // alone, so a full page fits with a page after it. A byte more
    // fails, naming the page's last field, its length and its offset type.
    @Test func limitsAPageToItsOwnOffsetTypeWithoutThePaddingAfterIt() throws {
        let empty = PageFields(values: [])
        let full = PageFields(values: [], label: String(repeating: "a", count: 246))
        let longer = PageFields(values: [], label: String(repeating: "a", count: 247))

        let fields = BatchFields(tag: 7, pages: [full, empty], tail: 9)
        let bytes = try fields.serialize()
        #expect(bytes.count == 16 + 255 + 1 + 8 + 1)
        #expect(bytes == (try build(fields, layout: Batch.layout, version: nil)))
        try withSpan(of: bytes) { span in
            let label = try Batch(span).pages[0].label
            #expect(label == full.label)
        }

        #expect(throws: BuildError.tooLong(index: 2, length: 256, offsetType: .uint8)) {
            try BatchFields(tag: 7, pages: [longer, empty], tail: 9).serialize()
        }
        #expect(throws: BuildError.tooLong(index: 2, length: 256, offsetType: .uint8)) {
            try SmallBatchFields(first: empty, pages: [longer]).serialize()
        }
    }

    // A page that fits its own offset type in a batch of the same type that
    // then doesn't: the batch's two offsets, its first page padded to 8, and
    // a count, an end and the 255 bytes of a full page
    @Test func limitsABatchOfFullPagesToItsOwnOffsetType() throws {
        let empty = PageFields(values: [])
        let full = PageFields(values: [], label: String(repeating: "a", count: 246))

        #expect(throws: BuildError.tooLong(index: 1, length: 16 + 2 + 255, offsetType: .uint8)) {
            try SmallBatchFields(first: empty, pages: [full]).serialize()
        }
        #expect(try SmallBatchFields(first: empty, pages: [PageFields(values: [], label: "a")]).serialize().count == 28)
    }

    // Pages 16 deep, each in its parent's offset type but the outermost,
    // fill 248 of a page's 255 bytes. They're written as TableBuilder writes
    // them, which nests builders at any depth, and read back through 16
    // vectors. One more page makes the outermost 264 bytes. The generated
    // code recurses into each page, on a thread whose stack holds that many
    // of AddressSanitizer's frames too.
    @Test func writesAndReadsPagesNestedAsDeepAsTheirOffsetTypeHolds() throws {
        let deep = try onSmallStack { Result { try DeepPages() } }.get()

        #expect(deep.batch == deep.batchBuilt)
        #expect(deep.batch.count == 16 + 248 + 1)
        #expect(deep.batchReadsBack)

        // In place, in a batch of the pages' offset type, which the first
        // page's 8 bytes of padding and the vector's count leave room for 15 in
        #expect(deep.small == deep.smallBuilt)
        #expect(deep.small.count == 8 + 232 + 1)
        #expect(deep.smallReadsBack)

        #expect(deep.onePageMore == .tooLong(index: 2, length: 264, offsetType: .uint8))
    }
}

/// Chains of pages as deep as a page's offset type holds, as generated code
/// and `TableBuilder` write them, and whether they read back
private struct DeepPages: Sendable {
    let batch: [UInt8]
    let batchBuilt: [UInt8]
    let batchReadsBack: Bool
    let small: [UInt8]
    let smallBuilt: [UInt8]
    let smallReadsBack: Bool
    /// The error of a batch whose pages are one deeper than fit
    let onePageMore: BuildError?

    init() throws {
        let deepest = chain(depth: 16)
        let batch = BatchFields(tag: 1, pages: [deepest], tail: 2)
        self.batch = try batch.serialize()
        batchBuilt = try build(batch, layout: Batch.layout, version: nil)
        batchReadsBack = try withSpan(of: self.batch) { span throws in try pages(of: Batch(span).pages) } == [deepest]

        let small = SmallBatchFields(first: chain(depth: 15), pages: [])
        self.small = try small.serialize()
        smallBuilt = try build(small, layout: SmallBatch.layout, version: nil)
        let first = try withSpan(of: self.small) { span throws in try PageFields(reading: SmallBatch(span).first) }
        smallReadsBack = first == small.first

        do {
            _ = try BatchFields(tag: 1, pages: [chain(depth: 17)], tail: 2).serialize()
            onePageMore = nil
        } catch {
            onePageMore = error
        }
    }
}
