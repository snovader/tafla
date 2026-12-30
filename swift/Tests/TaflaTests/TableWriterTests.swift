import Tafla
import Testing

#if canImport(ObjectiveC)
    import Foundation
#endif

// A TableSizer counts each table as TableBuilder counts it, padding
// included, and its TableWriter writes the same bytes from the tests' calls
// as the builder does, with nested tables written in place. They fail as the
// builder fails: for a table too long for its offsets, a header too long and
// a version too large. A writer given other fields than the sizer added
// throws notAsSized for fields that fall short of the table, and stops the
// program for a write past it, which it never makes.
//
// The bytes themselves are checked against the format's rules in
// FormatTests.swift and against the conformance suite, which the builder
// writes too.

@Suite("Table writer")
struct TableWriterTests {
    @Test func sizesAnyTableAsTableBuilderCountsItAndWritesTheSameBytes() async {
        await checkTables { table throws in
            let inPlace = table.nestedInPlace()
            guard let built = try? inPlace.bytes() else {
                return
            }

            #expect(try inPlace.sized().byteLength == built.count)
            #expect(try inPlace.write() == built)
        }
    }

    // TableBuilder throws the error of a nested table too long for its
    // offsets, which the sizer counts as part of the root, so only the
    // errors' cases are the same, and the field of the root that fails
    @Test func failsAsTableBuilderFailsForAnyTableTooLongForItsOffsets() async {
        await checkDrawn { draw in
            var table = draw.table(of: [.uint8, .uint16]).nestedInPlace()
            table.fields.append(.uint8Array(Array(repeating: 0, count: draw.int(0...300))))
            return table
        } _: { table in
            let written = Result { () throws(BuildError) in try table.write() }
            let built = Result { () throws(BuildError) in try table.bytes() }

            switch (written, built) {
            case (.success(let written), .success(let built)):
                #expect(written == built)
            case (.failure(.tooLong(let index, _, _)), .failure(.tooLong)):
                #expect(index == failingField(table))
            default:
                Issue.record("\(written) rather than \(built)")
            }
        }
    }

    // The sizer checks the length once, with every field added, so the
    // error names the root's last field, with the length of all its fields,
    // where the builder's setter names the field that made the table too
    // long, with the length after it
    @Test func namesTheLastRootFieldAndTheWholeLengthOfATableTooLong() throws {
        let table = Table(
            layout: TableLayout(offsetType: .uint8),
            fields: [.uint8Array(Array(repeating: 7, count: 250)), .string("ab"), .uint8(1)]
        )
        // 3 offsets, a count and 250 bytes, a string of a count and 2, and 1
        let sized = BuildError.tooLong(index: 2, length: 258, offsetType: .uint8)
        #expect(throws: sized) {
            try table.sized().byteLength
        }
        #expect(throws: sized) {
            try table.write()
        }
        #expect(throws: BuildError.tooLong(index: 1, length: 257, offsetType: .uint8)) {
            try table.bytes()
        }

        // A nested table counts as part of the root, which its offset, its
        // own and an array of a count and 252 bytes make too long, and the
        // uint8 after it a byte longer
        var nested = try TableSizer(fields: 2, layout: TableLayout(offsetType: .uint8))
        nested.addTable(alignment: .one)
        nested.add(
            nested: Table(layout: table.layout, fields: [.uint8Array(Array(repeating: 7, count: 252))]), in: .uint8)
        nested.addUInt8()
        #expect(throws: BuildError.tooLong(index: 1, length: 2 + 1 + 1 + 252 + 1, offsetType: .uint8)) {
            try nested.byteLength
        }
    }

    // The sizer counts a table of 4 GiB without allocating it, and writes
    // none of it
    @Test func rejectsATableOfUInt32OffsetsPast4GiBBeforeAllocatingIt() throws {
        var sizer = try TableSizer(fields: 1)
        sizer.addUInt8Array(count: Int(UInt32.max))

        let tooLong = BuildError.tooLong(index: 0, length: 4 + 4 + UInt64(UInt32.max), offsetType: .uint32)
        #expect(throws: tooLong) {
            try sizer.byteLength
        }
        #expect(throws: tooLong) {
            try sizer.bytes { _ in Issue.record("The table was written") }
        }
    }

    @Test func countsAVectorOfFixedTablesAsItCountsEachTableSeparately() throws {
        for type in [OffsetType.uint8, .uint16, .uint32] {
            let layout = TableLayout(offsetType: type)
            for count in [0, 1, 8] {
                var vector = try TableSizer(fields: 1, layout: layout)
                vector.addVector(count: count, tableSize: layout.offsetSize + 4)

                var items = try TableSizer(fields: 1, layout: layout)
                items.addVector(count: count)
                for _ in 0..<count {
                    let parent = items.startTable(fields: 1)
                    items.addUInt32()
                    items.endTable(parent)
                }
                #expect(try vector.byteLength == items.byteLength)
            }
        }

        var tooLong = try TableSizer(fields: 1, layout: TableLayout(offsetType: .uint8))
        tooLong.addVector(count: 2, tableSize: 126)
        #expect(throws: BuildError.tooLong(index: 0, length: 256, offsetType: .uint8)) {
            try tooLong.byteLength
        }

        // Four items make 2^64 bytes on a 64-bit host. A wrapping
        // multiply would count only the field offset, count and four ends.
        let size = Int.max / 2 + 1
        #if _pointerBitWidth(_64)
            let length = UInt64.max
        #else
            let length = 24 + 4 * UInt64(size)
        #endif
        var huge = try TableSizer(fields: 1)
        huge.addVector(count: 4, tableSize: size)
        #expect(throws: BuildError.tooLong(index: 0, length: length, offsetType: .uint32)) {
            try huge.byteLength
        }
    }

    @Test func countsLengthsPastAnyIntWithoutOverflowing() throws {
        var sizer = try TableSizer(fields: 3)
        sizer.addFloat64Array(count: .max)
        sizer.addStructArray(count: .max, size: .max, alignment: .eight)
        sizer.addVector(count: .max)

        #expect(throws: BuildError.tooLong(index: 2, length: .max, offsetType: .uint32)) {
            try sizer.byteLength
        }
    }

    // The count and the ends of Int.max tables alone are past any table:
    // 4 + (2^63 - 1) * 4 bytes, which a wrapping count would make 0. The
    // builder throws before recording any item, and is left as it was. Where
    // an Int is 32 bits they're 4 + (2^31 - 1) * 4 bytes after the offset,
    // too long for the table's offsets without saturating.
    @Test func rejectsAVectorOfIntMaxTablesAsTableBuilderDoes() throws {
        #if _pointerBitWidth(_64)
            let length = UInt64.max
        #else
            let length = 4 + 4 + 4 * UInt64(Int.max)
        #endif
        let tooLong = BuildError.tooLong(index: 0, length: length, offsetType: .uint32)

        var sizer = try TableSizer(fields: 1)
        sizer.addVector(count: .max)
        #expect(throws: tooLong) {
            try sizer.byteLength
        }

        var builder = try TableBuilder(fields: 1)
        #expect(throws: tooLong) {
            try builder.setVector(count: .max, fields: 0) { _, item throws(BuildError) in
                Issue.record("An item was recorded")
                try item.setUInt8(1)
            }
        }

        var expected = try TableBuilder(fields: 1)
        try builder.setUInt8(1)
        try expected.setUInt8(1)
        #expect(try builder.bytes() == expected.bytes())
    }

    @Test func rejectsAHeaderTooLongForItsOffsetsAsTableBuilderDoes() {
        for (fields, layout) in [
            (256, TableLayout(offsetType: .uint8)),
            (255, TableLayout(sized: true, offsetType: .uint8)),
            (32_767, TableLayout(sized: true, version: 0, offsetType: .uint16)),
            (Int.max, TableLayout.default),
        ] {
            let error = BuildError.headerTooLong(fields: fields, offsetType: layout.offsetType)

            #expect(throws: error) {
                try TableBuilder(fields: fields, layout: layout)
            }
            #expect(throws: error) {
                try TableSizer(fields: fields, layout: layout)
            }
        }
    }

    @Test func rejectsAVersionTooLargeForItsSlotAsTableBuilderDoes() throws {
        let layout = TableLayout(version: 0, offsetType: .uint8)

        #expect(throws: BuildError.versionTooLarge(version: 256, offsetType: .uint8)) {
            try TableSizer(fields: 0, layout: layout.withVersion(256))
        }
        #expect(try TableSizer(fields: 0, layout: layout.withVersion(255)).bytes { _ in } == [255])
    }

    // An array of structs of 0 bytes can't be counted, so the sizer throws
    // for it, whether or not the table is too long
    @Test func rejectsAnArrayOf0ByteStructsWhetherOrNotTheTableIsTooLong() throws {
        var sizer = try TableSizer(fields: 1)
        sizer.addStructArray(count: 3, size: 0, alignment: .one)
        #expect(throws: BuildError.notWholeStructs(length: 0, size: 0)) {
            try sizer.byteLength
        }

        var tooLong = try TableSizer(fields: 2, layout: TableLayout(offsetType: .uint8))
        tooLong.addUInt8Array(count: 255)
        tooLong.addStructArray(count: 0, size: 0, alignment: .one)
        #expect(throws: BuildError.notWholeStructs(length: 0, size: 0)) {
            try tooLong.byteLength
        }
    }

    @Test func rejectsBytesThatArentWholeStructsAsTableBuilderDoes() throws {
        var sizer = try TableSizer(fields: 1)
        sizer.addStructArray(count: 2, size: 2, alignment: .two)

        #expect(throws: BuildError.notWholeStructs(length: 5, size: 2)) {
            try sizer.bytes { writer in
                writer.setStructArray(0, [1, 2, 3, 4, 5], size: 2, alignment: .two)
            }
        }
        #expect(throws: BuildError.notWholeStructs(length: 2, size: 0)) {
            try sizer.bytes { writer in
                writer.setStructArray(0, [1, 2], size: 0, alignment: .two)
            }
        }
    }

    // A struct is written from its bytes as from its scalars, and an array
    // of them from all their bytes as struct by struct
    @Test func writesStructsFromTheirBytesAsFromTheirScalars() async {
        await checkDrawn { draw in
            (scalars: draw.scalars(draw.structTypes()), array: draw.structArray(most: 4))
        } _: { drawn in
            guard case .structArray(let types, let items) = drawn.array else {
                return
            }
            let table = Table(layout: .default, fields: [.uint8(1), .struct(drawn.scalars), drawn.array])

            let fromBytes = try table.sized().bytes { writer in
                writer.setUInt8(0, 1)
                writer.setStruct(1, structBytes(drawn.scalars))
                writer.setStructArray(
                    2,
                    items.flatMap(structBytes),
                    size: structSize(types),
                    alignment: structAlignment(types)
                )
            }

            #expect(fromBytes == (try table.write()))
            #expect(fromBytes == (try table.bytes()))
        }
    }

    // A struct of no bytes takes none, so the next field starts where it does
    @Test func writesAStructOf0BytesAtTheNextFieldsOffset() throws {
        var sizer = try TableSizer(fields: 2)
        sizer.addStruct(size: 0)
        sizer.addUInt8()
        let written = try sizer.bytes { writer in
            writer.setStruct(0)
            writer.setUInt8(1, 7)
        }

        var builder = try TableBuilder(fields: 2)
        try builder.setStruct([])
        try builder.setUInt8(7)
        #expect(written == (try builder.bytes()))
        #expect(written == [8, 0, 0, 0, 8, 0, 0, 0, 7])
    }

    // Fields that fall short of the table, such as a shorter string than the
    // one sized, or one left out, fill only some of its bytes
    @Test func throwsForFieldsShorterThanThoseSized() throws {
        var sizer = try TableSizer(fields: 2)
        sizer.addString("abc")
        sizer.addUInt8()

        #expect(throws: BuildError.notAsSized(written: 15, length: 16)) {
            try sizer.bytes { writer in
                writer.setString(0, "ab")
                writer.setUInt8(1, 1)
            }
        }
        #expect(throws: BuildError.notAsSized(written: 15, length: 16)) {
            try sizer.bytes { writer in
                writer.setString(0, "abc")
            }
        }
        #expect("\(BuildError.notAsSized(written: 15, length: 16))" == "The fields wrote 15 of the table's 16 bytes")
    }

    // A field of the same length as the one sized writes the table as the
    // builder writes it with that field, since the bytes come from the
    // fields written
    @Test func writesOtherFieldsOfTheSameLengthAsTableBuilderDoes() throws {
        let sized = Table(layout: TableLayout(sized: true), fields: [.string("abc"), .int32Array([1, 2])])
        let written = Table(layout: sized.layout, fields: [.string("xyz"), .float32Array(bits: [3, 4])])

        #expect(try sized.write(as: written) == written.bytes())
    }

    // Strings from 16 to 64 bytes are copied by overlapping loads and stores,
    // so each byte must land at its own offset, at the bounds of each count
    // of them too
    @Test(arguments: [0, 1, 15, 16, 17, 31, 32, 33, 47, 48, 49, 63, 64, 65, 200])
    func writesTheUTF8OfStringsOfEachLength(length: Int) throws {
        let string = String((0..<length).map { Character(UnicodeScalar(UInt8(33 + $0 % 94))) })
        let strings = [string, "é" + string, "ab"]

        var sizer = try TableSizer(fields: 2)
        sizer.addString(string)
        sizer.addStringVector(strings)
        let bytes = try sizer.bytes { writer in
            writer.setString(0, string)
            writer.setStringVector(1, strings)
        }

        try withSpan(of: bytes) { bytes throws in
            let reader = TableReader(bytes)
            #expect(try reader.string(at: reader.rootOffset(0)) == string)
            #expect(try Array(reader.stringVector(at: reader.rootOffset(1))) == strings)
        }
    }

    // A string bridged from Objective-C stores UTF-16, so its UTF-8 isn't
    // contiguous, and is made so before it's written
    #if canImport(ObjectiveC)
        @Test func writesTheUTF8OfABridgedStringAsOfANativeOne() throws {
            let native = "Östermalm 🍓"
            let utf16 = Array(native.utf16)
            let bridged = NSString(characters: utf16, length: utf16.count) as String
            #expect(bridged.utf8.withContiguousStorageIfAvailable { _ in } == nil)

            #expect(try writeStrings(bridged, [native, bridged]) == writeStrings(native, [native, native]))
        }

        private func writeStrings(_ string: String, _ strings: [String]) throws -> [UInt8] {
            var sizer = try TableSizer(fields: 2)
            sizer.addString(string)
            sizer.addStringVector(strings)

            return try sizer.bytes { writer in
                writer.setString(0, string)
                writer.setStringVector(1, strings)
            }
        }
    #endif

    // The bytes of a struct that no scalar is stored into are zeros, rather
    // than what the memory held before. Each round frees an array of marked
    // bytes of the table's length first, which the table's bytes then reuse.
    @Test func zerosTheBytesOfAStructThatNoScalarIsStoredInto() throws {
        let size = 4096

        for round in 0..<8 {
            var sizer = try TableSizer(fields: 1)
            sizer.addStruct(size: size)
            let length = try sizer.byteLength
            do {
                let marked = [UInt8](repeating: UInt8(0xA0 + round), count: length)
                #expect(marked.count == length)
            }

            let bytes = try sizer.bytes { writer in
                writer.setStruct(0)
                writer.writeStruct(size: size).store(UInt8(1), at: 1)
            }

            var scalars = [UInt8](repeating: 0, count: size)
            scalars[1] = 1
            #expect(Array(bytes.suffix(size)) == scalars)
        }
    }

    @Test func writesStandaloneStructsInOrderAndZerosUnwrittenBytes() {
        let words: [UInt32] = [1, 0x80000000, 0, 0x7FC00042, 2]
        let bytes = StructWriter.bytes(of: words[1..<4], size: 7) { bits, writer in
            if bits != 0 {
                writer.store(Float(bitPattern: bits), at: 1)
            }
        }

        #expect(
            bytes == [
                0, 0, 0, 0, 128, 0, 0,
                0, 0, 0, 0, 0, 0, 0,
                0, 66, 0, 192, 127, 0, 0,
            ]
        )
        #expect(StructWriter.bytes(of: words, size: 0) { _, _ in }.isEmpty)
        #expect(StructWriter.bytes(of: words[3..<3], size: 7) { _, _ in }.isEmpty)
    }

    @Test func writesStandaloneStructsFromAFilteredCollection() {
        let words = [UInt16(0x1234), 0, 0xABCD].lazy.filter { $0 != 0 }
        let bytes = StructWriter.bytes(of: words, size: 2) { word, writer in
            writer.store(word, at: 0)
        }

        #expect(bytes == [0x34, 0x12, 0xCD, 0xAB])
    }

    @Test func rejectsInvalidStandaloneStructSizesAndStores() async {
        await #expect(processExitsWith: .failure) {
            _ = StructWriter.bytes(of: [Int](), size: -1) { _, _ in }
        }
        await #expect(processExitsWith: .failure) {
            _ = StructWriter.bytes(of: [1, 2], size: Int.max) { _, _ in }
        }
        await #expect(processExitsWith: .failure) {
            _ = StructWriter.bytes(of: [1, 2], size: 4) { _, writer in
                writer.store(UInt16(1), at: 3)
            }
        }
    }

    @Test func writesTheExampleOfItsDocumentation() throws {
        var sizer = try TableSizer(fields: 2)
        sizer.addFloat64()
        sizer.addString("Europe/Stockholm")

        let bytes = try sizer.bytes { writer in
            writer.setFloat64(0, 59.3293)
            writer.setString(1, "Europe/Stockholm")
        }

        try withSpan(of: bytes) { bytes throws in
            let reader = TableReader(bytes)
            #expect(try reader.float64(at: reader.rootOffset(0)) == 59.3293)
            #expect(try reader.string(at: reader.rootOffset(1)) == "Europe/Stockholm")
        }
    }

    // A table reserved whole, as generated code writes one that ends in
    // arrays, after a string that leaves it unaligned in the message's bytes
    @Test func writesATableThatEndsInArraysAsTableBuilderWritesIt() throws {
        let keys: [UInt64] = [1, .max]
        let ratios: [Float] = [0.5, -0.0, .infinity]
        let bytes: [UInt8] = [1, 2, 3]

        var nested = try TableBuilder(fields: 4)
        try nested.setUInt8(0xff)
        try nested.setArray(keys)
        try nested.setFloat16Array(ratios)
        try nested.setArray(bytes)
        var builder = try TableBuilder(fields: 2)
        try builder.setString("abc")
        try builder.setTable(.builder(nested))

        var sizer = try TableSizer(fields: 2)
        sizer.addString("abc")
        sizer.addTable(alignment: .eight)
        sizer.addStruct(size: 32)
        sizer.addStruct(size: 8 * keys.count)
        sizer.addStruct(size: 2 * ratios.count)
        sizer.addStruct(size: bytes.count)
        let written = try sizer.bytes { writer in
            writer.setString(0, "abc")
            writer.setTable(1, alignment: .eight)
            var table = writer.writeArrayTable(fixed: 17, arrays: 15 + 8 * 2 + 2 * 3 + 3)
            table.fixed.store(UInt32(16), at: 0)
            table.fixed.store(UInt8(0xff), at: 16)
            table.storeArray(keys, padding: 3, offsetAt: 4)
            table.storeFloat16Array(ratios, offsetAt: 8)
            table.storeArray(bytes, offsetAt: 12)
        }

        #expect(try written == builder.bytes())
    }

    // A table of uint8 offsets reserved whole in one of uint16 offsets, whose
    // offsets and counts are a byte each, and whose length the sizer checks
    // against its own offset type, and one of uint16 offsets, as its
    // parent's, with a float16 array after 2 bytes of padding
    @Test func writesATableOfNarrowOffsetsThatEndsInArraysAsTableBuilderWritesIt() throws {
        let layout = TableLayout(offsetType: .uint16)
        let ratios: [Float] = [0.5, -0.0, .infinity]
        func write(keys: [UInt8]) throws(BuildError) -> [UInt8] {
            var sizer = try TableSizer(fields: 2, layout: layout)
            sizer.addTable(alignment: .one)
            let parent = sizer.startTable(fields: 2, offsetType: .uint8)
            sizer.addStruct(size: 5)
            sizer.addStruct(size: keys.count)
            sizer.endTable(parent)
            sizer.addTable(alignment: .two)
            sizer.addStruct(size: 8)
            sizer.addStruct(size: 2 * ratios.count)

            return try sizer.bytes { writer in
                writer.setTable(0, alignment: .one)
                do {
                    var table = writer.writeArrayTable(fixed: 6, arrays: 1 + keys.count)
                    table.fixed.store(UInt8(2), at: 0)
                    table.fixed.store(UInt32.max, at: 2)
                    table.storeArray(keys, offsetAt: 1, offsets: UInt8.self)
                }
                writer.setTable(1, alignment: .two)
                var table = writer.writeArrayTable(fixed: 5, arrays: 3 + 2 * ratios.count)
                table.fixed.store(UInt16(4), at: 0)
                table.fixed.store(UInt8(7), at: 4)
                table.storeFloat16Array(ratios, padding: 1, offsetAt: 2, offsets: UInt16.self)
            }
        }
        func build(keys: [UInt8]) throws(BuildError) -> [UInt8] {
            var narrow = try TableBuilder(fields: 2, layout: TableLayout(offsetType: .uint8))
            try narrow.setUInt32(.max)
            try narrow.setArray(keys)
            var same = try TableBuilder(fields: 2, layout: layout)
            try same.setUInt8(7)
            try same.setFloat16Array(ratios)
            var builder = try TableBuilder(fields: 2, layout: layout)
            try builder.setTable(.builder(narrow))
            try builder.setTable(.builder(same))
            return try builder.bytes()
        }

        // No keys, some, and as many as make the table 255 bytes
        for count in [0, 3, 248] {
            let keys = (0..<count).map { UInt8(truncatingIfNeeded: $0 &+ 1) }
            #expect(try write(keys: keys) == build(keys: keys), "\(count) keys")
        }
        #expect(throws: BuildError.tooLong(index: 1, length: 256, offsetType: .uint8)) {
            try write(keys: Array(repeating: 1, count: 249))
        }
    }

    /// Writes a table of `fixed` bytes before its arrays, reserved whole with
    /// `arrays` bytes of them, and then a scalar, where the sizer added the
    /// table's 20 bytes and the scalar's 4
    static func writeArrayTable(
        fixed: Int = 8, arrays: Int = 12, _ store: (inout ArrayTableWriter) -> Void
    ) throws -> [UInt8] {
        var sizer = try TableSizer(fields: 2)
        sizer.addStruct(size: 20)
        sizer.addUInt32()
        return try sizer.bytes { writer in
            writer.setStruct(0)
            do {
                var table = writer.writeArrayTable(fixed: fixed, arrays: arrays)
                store(&table)
            }
            writer.setUInt32(1, .max)
        }
    }

    // Each store stays within the table that was reserved, even where the
    // message's bytes go on, and no byte of its arrays is left unwritten
    @Test func stopsTheProgramForArraysThatDontFitTheirTable() async {
        // These arrays fit, so that each exit below is for its own mistake
        #expect(throws: Never.self) {
            try Self.writeArrayTable { $0.storeArray([1, 2] as [UInt32], offsetAt: 4) }
        }

        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeArray([1, 2, 3] as [UInt32], offsetAt: 0) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeFloat16Array([1, 2, 3, 4, 5], offsetAt: 0) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeArray([1] as [UInt32], offsetAt: 0) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { _ in }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeArray([1, 2] as [UInt32], offsetAt: 5) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeArray([1, 2] as [UInt32], offsetAt: -1) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeArray([] as [UInt32], padding: 8, offsetAt: 0) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { $0.storeArray([1, 2, 3] as [UInt32], padding: -4, offsetAt: 0) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable { table in
                table.fixed.store(UInt32(1), at: 8)
                table.storeArray([1, 2] as [UInt32], offsetAt: 0)
            }
        }
    }

    @Test func stopsTheProgramForATableOfArraysOfNoValidLength() async {
        // A byte past the message, negative lengths that add up to the 20
        // bytes that were sized, and a sum past `Int.max`
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable(arrays: 17) { $0.storeArray([1, 2, 3] as [UInt32], padding: 1, offsetAt: 0) }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable(fixed: -4, arrays: 24) { _ in }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable(fixed: 24, arrays: -4) { _ in }
        }
        await #expect(processExitsWith: .failure) {
            _ = try Self.writeArrayTable(arrays: .max) { _ in }
        }
    }

    // Fields longer than those sized would write past the table's bytes,
    // which the writer never does
    @Test func stopsTheProgramForAWritePastTheTable() async {
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addString("ab")
            _ = try sizer.bytes { writer in
                writer.setString(0, "abc")
            }
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addVector(count: 1)
            _ = try sizer.bytes { writer in
                let vector = writer.setVector(0, count: 1)
                writer.setItemEnd(vector, item: 1)
            }
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addUInt8()
            _ = try sizer.bytes { writer in
                writer.setUInt16(0, 1)
            }
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addStruct(size: 4)
            _ = try sizer.bytes { writer in
                writer.setStruct(0)
                _ = writer.writeStruct(size: 5)
            }
        }
    }

    @Test func stopsTheProgramForAMistakeOfTheCaller() async {
        await #expect(processExitsWith: .failure) {
            _ = try? TableSizer(fields: -1)
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addInt8Array(count: -1)
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addUInt8()
            _ = try sizer.bytes { writer in
                writer.setUInt8(-1, 1)
            }
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addVector(count: 0)
            _ = try sizer.bytes { writer in
                _ = writer.setVector(0, count: -1)
            }
        }
        // A scalar past its struct's bytes, or before them, even where the
        // table's bytes go on
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 2)
            sizer.addStruct(size: 4)
            sizer.addUInt32()
            _ = try sizer.bytes { writer in
                writer.setStruct(0)
                writer.writeStruct(size: 4).store(UInt16(1), at: 3)
            }
        }
        await #expect(processExitsWith: .failure) {
            var sizer = try TableSizer(fields: 1)
            sizer.addStruct(size: 4)
            _ = try sizer.bytes { writer in
                writer.setStruct(0)
                writer.writeStruct(size: 4).store(UInt8(1), at: -1)
            }
        }
    }
}

/// The index of the root field that `TableBuilder` fails to set, whether the
/// root or a table nested in that field is too long
func failingField(_ table: Table) -> Int? {
    guard var builder = try? table.builder() else {
        return nil
    }

    for (index, field) in table.fields.enumerated() {
        do {
            try builder.set(field)
        } catch {
            return index
        }
    }

    return nil
}
