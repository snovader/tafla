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
]

extension Uint8OffsetsVersionedFields: LayoutFields {}
extension Uint16OffsetsSizedFields: LayoutFields {}
extension Uint16OffsetsVersionedFields: LayoutFields {}
extension Uint32OffsetsSizedFields: LayoutFields {}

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
}
