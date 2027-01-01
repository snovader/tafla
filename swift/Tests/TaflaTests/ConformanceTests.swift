import Tafla
import Testing

// Reads and rebuilds the tables of tafla's conformance suite, which the
// TypeScript runtime writes, and its cases of presence, which lie apart from
// them. See conformance/README.md at the root of the repository for the
// format of their descriptions in cases.json.

@Suite("Conformance")
struct ConformanceTests {
    let suite = Suite.shared
    /// Tables with absent fields, whose offsets must be 0, and tables that a
    /// reader of a later revision reads, which must find the number of fields
    /// that they describe as `missing`
    let presence = Suite.presence

    @Test func readsEveryValidTable() throws {
        #expect(suite.valid.count > 0)

        for valid in suite.valid {
            let read = try withSpan(of: valid.bytes) { try readTable($0, valid.table) }
            #expect(read == valid.table, "\(valid.name)")
        }
    }

    // At every byte offset from an aligned address, so that arrays are read
    // in place where they're aligned in memory, and copied where they aren't
    @Test func readsEveryValidTableAtAnyAddress() throws {
        for valid in suite.valid {
            for byteOffset in 0..<8 {
                let read = try withSpan(of: valid.bytes, atByteOffset: byteOffset) {
                    try readTable($0, valid.table)
                }
                #expect(read == valid.table, "\(valid.name) at \(byteOffset)")
            }
        }
    }

    @Test func rebuildsEveryValidTableByteForByte() throws {
        for valid in suite.valid {
            #expect(try valid.table.bytes() == valid.bytes, "\(valid.name)")
        }
    }

    // With TableSizer and TableWriter, which write nested tables in place,
    // each in its own offset type: every table whose nested tables have no
    // header, among them those of other offset types than their parents',
    // and those whose vectors are aligned
    @Test func writesEveryValidTableThatNestsInPlaceByteForByte() throws {
        let written = suite.valid.filter(\.table.nestsInPlace)
        let named = [
            "mixed-width-readings", "wide-items-in-narrow-table", "nested-table-widths", "aligned-pages",
            "aligned-narrow-arrays",
        ]
        for name in named {
            #expect(written.contains { $0.name == name }, "\(name)")
        }

        for valid in written {
            #expect(try valid.table.write() == valid.bytes, "\(valid.name)")
            #expect(try valid.table.write(starting: .byOffsetType) == valid.bytes, "\(valid.name) by offset type")
        }
    }

    // Reads every equivalent table, whose bytes differ from its valid case's,
    // as the valid case's description, header included
    @Test func readsEquivalentTablesAsTheirValidCase() throws {
        #expect(suite.equivalent.count > 0)

        for equivalent in suite.equivalent {
            let table = suite.table(of: equivalent.validCase)
            let read = try withSpan(of: equivalent.bytes) { try readTable($0, table) }
            #expect(read == table, "\(equivalent.name)")
        }
    }

    // Reads the root fields before the invalid case's field, which must hold
    // their described values, and then the field, which must fail with a
    // decode error, and with its error when the case describes one
    @Test func readsInvalidTablesUpToTheFieldThatFails() throws {
        #expect(suite.invalid.count > 0)

        for invalid in suite.invalid {
            try readUpToTheFieldThatFails(invalid, of: suite)
        }
    }

    @Test func readsEveryValidCaseOfPresenceAtAnyAddress() throws {
        #expect(presence.valid.count > 0)

        for valid in presence.valid {
            for byteOffset in 0..<8 {
                let read = try withSpan(of: valid.bytes, atByteOffset: byteOffset) {
                    try readTable($0, valid.table)
                }
                #expect(read == valid.table, "\(valid.name) at \(byteOffset)")
            }
        }
    }

    // With TableBuilder, and with TableSizer and TableWriter, whose nested
    // tables these cases nest in place
    @Test func rebuildsEveryValidCaseOfPresenceByteForByte() throws {
        for valid in presence.valid {
            #expect(try valid.table.bytes() == valid.bytes, "\(valid.name)")
            #expect(try valid.table.bytesInPlace() == valid.bytes, "\(valid.name) in place")
            #expect(try valid.table.write() == valid.bytes, "\(valid.name) written")
        }
    }

    @Test func readsInvalidCasesOfPresenceUpToTheFieldThatFails() throws {
        #expect(presence.invalid.count > 0)

        for invalid in presence.invalid {
            try readUpToTheFieldThatFails(invalid, of: presence)
        }
    }

    // Writes every conversion's value with each float16 setter, as a field,
    // as an array's element and as a struct's scalar, which write the bytes
    // of the float16 that it rounds to, and reads the bytes back as that
    // float16, at an odd position
    @Test func convertsValuesToTheBytesOfTheFloat16sThatTheyRoundTo() throws {
        #expect(suite.conversions.count > 0)

        for conversion in suite.conversions {
            #expect(conversion.type == "float16", "\(conversion.name)")

            // Exact as a float32, which the setters take
            let value = Float(conversion.value)
            #expect(value.isNaN || Double(value) == conversion.value, "\(conversion.name)")

            for written in try float16Writes(of: value) {
                #expect(written == conversion.bytes, "\(conversion.name)")
            }

            let bits = UInt16(conversion.bytes[0]) | UInt16(conversion.bytes[1]) << 8
            let read = try withSpan(of: [7] + conversion.bytes) { bytes throws in
                try TableReader(bytes).float16(at: 1)
            }
            #expect(sameFloat(read, float16Value(of: bits)), "\(conversion.name)")
        }
    }

    // Performs every read of bytes that aren't a table's, which must return
    // its value or fail with its error
    @Test func readsReturnTheirValuesOrErrors() throws {
        #expect(suite.reads.count > 0)

        for read in suite.reads {
            let expected: Result<ReadValue, DecodeError> =
                if let error = read.error { .failure(error) } else { .success(try expectedValue(of: read)) }
            let performed = try withSpan(of: read.bytes) { bytes in try perform(read, bytes) }
            #expect(performed == expected, "\(read.name)")
        }
    }

    // Builds every rejection up to its step, which must fail with its error,
    // and its neighbour, which must succeed, and when it has a length, finish
    // as that many bytes
    @Test func buildersRejectEachRejectionAndBuildItsNeighbour() throws {
        #expect(suite.rejections.count > 0)

        for rejection in suite.rejections {
            #expect(throws: rejection.error, "\(rejection.name)") {
                _ = try rejection.table.build(to: rejection.fails, finish: false)
            }

            let built = Result { () throws(BuildError) in
                try rejection.neighbour.build(to: rejection.fails, finish: rejection.neighbourLength != nil)
            }
            #expect(built.map { $0?.count } == .success(rejection.neighbourLength), "\(rejection.name)'s neighbour")
        }
    }

    // What a vector of strings adds to the format is how its items are read,
    // so a vector's items are its strings' UTF-8
    @Test func aVectorOfStringsHoldsAVectorOfItemsThatAreEachStringsUTF8() throws {
        guard let valid = suite.valid.first(where: { $0.name == "string-vectors" }),
            case .stringVector(let utf8) = valid.table.fields[0]
        else {
            Issue.record("The first field of string-vectors is its strings")
            return
        }

        let table = Table(layout: valid.table.layout, version: valid.table.version, fields: [.stringVector(utf8: utf8)])
        try withSpan(of: table.bytes()) { bytes throws in
            let reader = TableReader(bytes, layout: table.layout)
            let vector = try reader.vector(at: reader.rootOffset(0))

            #expect(try vector.indices.map { try vector.item(at: $0).withUnsafeBytes(Array.init) } == utf8)
            #expect(try readTable(bytes, table) == table)
        }
    }
}

/// Reads the root fields before an invalid case's field, which must hold
/// their described values, and then the field, which must fail with a decode
/// error
private func readUpToTheFieldThatFails(_ invalid: ChangedCase, of suite: Suite) throws {
    let table = suite.table(of: invalid.validCase)

    try withSpan(of: invalid.bytes) { bytes throws in
        let reader = TableReader(bytes, layout: table.layout)

        for (index, expected) in table.fields[..<invalid.field].enumerated() {
            #expect(try readRootField(reader, index, expected) == expected, "\(invalid.name)/\(index)")
        }

        let field = table.fields[invalid.field]
        if let error = invalid.error {
            #expect(throws: error, "\(invalid.name)/\(invalid.field)") {
                try readRootField(reader, invalid.field, field)
            }
        } else {
            #expect(throws: DecodeError.self, "\(invalid.name)/\(invalid.field)") {
                try readRootField(reader, invalid.field, field)
            }
        }
    }
}

/// The value that a read returns, as its description gives it
private func expectedValue(of read: SuiteRead) throws -> ReadValue {
    guard let value = read.value else {
        throw ParseError(description: "\(read.name) has no value or error")
    }

    switch read.read {
    case "field-offset": return .position(try value.int)
    case "struct", "struct[]": return .bytes(try value.array.map { UInt8(try $0.int) })
    case "vector" where read.index != nil: return .bytes(try value.array.map { UInt8(try $0.int) })
    case "vector": return .count(try value.int)
    case "string[]" where read.index != nil: return .field(.string(try value.string))
    default: return .field(try parseField(.object(["type": .string(read.read), "value": value]), name: read.name))
    }
}

/// Performs a read, and returns what it returns, or its decode error
private func perform(_ read: SuiteRead, _ bytes: RawSpan) throws -> Result<ReadValue, DecodeError> {
    let reader = TableReader(bytes, layout: read.layout)
    let position = read.position

    do {
        switch read.read {
        case "field-offset":
            return .success(.position(try reader.fieldOffset(read.index!, inTableAt: position)))
        case "struct":
            return .success(.bytes(try reader.struct(at: position, size: read.size!).withUnsafeBytes(Array.init)))
        case "struct[]":
            return .success(.bytes(try reader.structArray(at: position, size: read.size!).withUnsafeBytes(Array.init)))
        case "vector":
            let vector = try reader.vector(at: position)
            guard let index = read.index else {
                return .success(.count(vector.count))
            }
            if let error = try checkItem(vector, index, within: reader) {
                return .failure(error)
            }
            return .success(.bytes(try vector.item(at: index).withUnsafeBytes(Array.init)))
        case "string[]" where read.index != nil:
            return .success(.field(.string(try readString(reader, at: position, read.index!))))
        default:
            return .success(.field(try readField(reader, at: position, placeholder(of: read))))
        }
    } catch let error as DecodeError {
        return .failure(error)
    }
}

/// Reads string `index` of a vector of strings, whose bounds must be those
/// of the vector's item `index`: the string fails as the item does, and
/// otherwise is the item's bytes, or fails as invalid UTF-8
private func readString(_ reader: TableReader, at position: Int, _ index: Int) throws -> String {
    let string = Result { () throws(DecodeError) in try reader.stringVector(at: position)[index] }
    let vector = try reader.vector(at: position)
    let item = Result { () throws(DecodeError) in try vector.item(at: index).withUnsafeBytes(Array.init) }

    switch (string, item) {
    case (.success(let string), .success(let utf8)) where Array(string.utf8) == utf8: break
    case (.failure(.invalidUTF8), .success): break
    case (.failure(let error), .failure(let itemError)) where error == itemError: break
    default: throw Mismatch(.disagreement, "String \(index) reads as \(string), and its item as \(item)")
    }

    return try string.get()
}

/// A field of the read's type, which reading a field of a table reads as,
/// with its value, or any value for a read that fails
private func placeholder(of read: SuiteRead) throws -> Field {
    let value: JSON =
        read.value
        ?? (read.read.hasSuffix("[]") ? .array([]) : read.read == "string" ? .string("") : .number(0))
    return try parseField(.object(["type": .string(read.read), "value": value]), name: read.name)
}
