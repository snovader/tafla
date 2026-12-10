// The strings suite's codecs: each library's encoding of a table of 16
// strings, as the TypeScript suite's `strings/codecs.ts` writes them. tafla
// writes them as 16 string fields, and the other libraries as a vector of
// strings, a repeated string and an array, which hold them as compactly as
// each can.

import FlatBuffers
import Foundation
import GeneratedFlatBuffers
import GeneratedProtobuf
import GeneratedStrings
import SwiftMsgpack
import SwiftProtobuf
import Tafla
import Workloads

/// Writes and reads the 16 strings of a shape
public protocol StringsCodec: Codec {
    func serializeStrings(_ strings: [String]) throws -> Bytes
    /// Reads every string, in order
    func deserializeStrings(_ bytes: Bytes) throws -> [String]
}

/// A table of 16 string fields, written with a `TableBuilder`, which records
/// the first four within itself and the others in an array, and read with
/// `TableReader.string(at:)`, which validates each string as a `UTF8Span`
/// and copies it into a `String`
extension TaflaCodec: StringsCodec {
    public func serializeStrings(_ strings: [String]) throws -> [UInt8] {
        var builder = try TableBuilder(fields: stringCount)
        for string in strings {
            try builder.setString(string)
        }

        return try builder.bytes()
    }

    public func deserializeStrings(_ bytes: [UInt8]) throws -> [String] {
        let reader = TableReader(bytes.span.bytes)

        var strings: [String] = []
        strings.reserveCapacity(stringCount)
        for index in 0..<stringCount {
            strings.append(try reader.string(at: reader.rootOffset(index)))
        }

        return strings
    }
}

/// The same table, read as tafla's runtime reads a string on systems without
/// `UTF8Span`, from macOS 15 and iOS 18 on, before macOS 26 and iOS 26: each
/// string's bytes, which `uint8Array(at:)` checks as `string(at:)` checks
/// them, validated and copied in one pass by `String(validating:as:)`. It
/// writes as `TaflaCodec` does, so the suite times only its reads.
public struct TaflaStringValidatingCodec: StringsCodec {
    public typealias Bytes = [UInt8]

    public init() {}

    public var name: String { "tafla String(validating:)" }

    public func serializeStrings(_ strings: [String]) throws -> [UInt8] {
        try TaflaCodec().serializeStrings(strings)
    }

    public func deserializeStrings(_ bytes: [UInt8]) throws -> [String] {
        let reader = TableReader(bytes.span.bytes)

        var strings: [String] = []
        strings.reserveCapacity(stringCount)
        for index in 0..<stringCount {
            let position = try reader.rootOffset(index)
            let utf8 = try reader.uint8Array(at: position).bytes
            guard let string = utf8.withUnsafeBytes({ String(validating: $0, as: UTF8.self) }) else {
                throw DecodeError.invalidUTF8(position: position)
            }
            strings.append(string)
        }

        return strings
    }
}

/// The same table, written by the code that tafla-gen generates from
/// `strings.tafla`, in `Sources/GeneratedStrings`, which counts it with a
/// `TableSizer` and writes it with a `TableWriter`, in one allocation. It
/// creates the generated fields in each call, as the protobuf codec creates
/// its message, and reads each string with its getter.
extension TaflaGenCodec: StringsCodec {
    public func serializeStrings(_ s: [String]) throws -> [UInt8] {
        let fields = StringsFields(
            s0: s[0], s1: s[1], s2: s[2], s3: s[3], s4: s[4], s5: s[5], s6: s[6], s7: s[7],
            s8: s[8], s9: s[9], s10: s[10], s11: s[11], s12: s[12], s13: s[13], s14: s[14], s15: s[15]
        )

        return try fields.serialize()
    }

    public func deserializeStrings(_ bytes: [UInt8]) throws -> [String] {
        let table = GeneratedStrings.Strings(bytes.span.bytes)

        return try [
            table.s0, table.s1, table.s2, table.s3, table.s4, table.s5, table.s6, table.s7,
            table.s8, table.s9, table.s10, table.s11, table.s12, table.s13, table.s14, table.s15,
        ]
    }
}

/// A vector of strings, written with `createVector(ofStrings:)` into a new
/// `FlatBufferBuilder` of the default size, and read after verifying the
/// message with `getCheckedRoot()`. Foundation's `String(bytes:encoding:)`
/// validates and copies each string.
extension FlatBuffersCodec: StringsCodec {
    public func serializeStrings(_ strings: [String]) throws -> [UInt8] {
        var builder = FlatBufferBuilder()
        let items = builder.createVector(ofStrings: strings)
        let root = fbs_Strings.createStrings(&builder, itemsVectorOffset: items)
        builder.finish(offset: root)

        return builder.sizedByteArray
    }

    public func deserializeStrings(_ bytes: [UInt8]) throws -> [String] {
        var buffer = ByteBuffer(bytes: bytes)
        let table: fbs_Strings = try getCheckedRoot(byteBuffer: &buffer)
        let items = table.items

        var strings: [String] = []
        strings.reserveCapacity(items.count)
        for item in items {
            guard let item else {
                throw MissingField(name: "string")
            }
            strings.append(item)
        }

        return strings
    }
}

/// A repeated string, which the message holds as Swift's array, so building
/// it shares the input, and the decoded array is the output. proto3 checks
/// that each string is UTF-8 when it parses it.
extension ProtobufCodec: StringsCodec {
    public func serializeStrings(_ strings: [String]) throws -> [UInt8] {
        var message = Tafla_Benchmarks_Strings()
        message.items = strings

        return try message.serializedBytes()
    }

    public func deserializeStrings(_ bytes: [UInt8]) throws -> [String] {
        try Tafla_Benchmarks_Strings(serializedBytes: bytes).items
    }
}

/// An array of strings, packed and unpacked through `Codable`
extension MessagePackCodec: StringsCodec {
    public func serializeStrings(_ strings: [String]) throws -> Data {
        try encoder.encode(strings)
    }

    public func deserializeStrings(_ bytes: Data) throws -> [String] {
        try decoder.decode([String].self, from: bytes)
    }
}

/// Checks that `codec` reads back every shape's strings, in order, by their
/// UTF-8, since `String`'s `==` compares canonically equivalent strings as
/// the same
public func checkStrings(_ codec: some StringsCodec) throws {
    for shape in stringShapes {
        let read = try codec.deserializeStrings(codec.serializeStrings(shape.strings))

        guard read.map({ Array($0.utf8) }) == shape.strings.map({ Array($0.utf8) }) else {
            throw ReadBackError(description: "\(codec.name) doesn't read back \(shape.name)")
        }
    }
}

/// Checks that the code that tafla-gen generates writes every shape's table
/// as `TableBuilder` writes it
public func checkStringsAsTableBuilderWritesThem() throws {
    for shape in stringShapes {
        guard try TaflaGenCodec().serializeStrings(shape.strings) == TaflaCodec().serializeStrings(shape.strings)
        else {
            throw ReadBackError(description: "tafla-gen doesn't write TableBuilder's \(shape.name)")
        }
    }
}
