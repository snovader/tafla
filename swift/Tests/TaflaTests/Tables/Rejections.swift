import Tafla

// Parses the conformance suite's errors, its reads of bytes that aren't a
// table's and its rejections, the tables that builders can't write, and
// builds those. See conformance/README.md at the root of the repository.

/// A decode error, by its kind and numbers
func parseDecodeError(_ json: JSON) throws -> DecodeError {
    switch try json["kind"].string {
    case "out-of-range":
        .outOfRange(
            position: try json["position"].int,
            byteLength: UInt64(try json["byteLength"].int),
            available: try json["available"].int
        )
    case "invalid-utf8": .invalidUTF8(position: try json["position"].int)
    case "item-ends-before-start": .itemEndsBeforeStart(start: try json["position"].int, end: try json["end"].int)
    case let other: throw ParseError(description: "A decode error of kind \(other)")
    }
}

/// A build error, by its kind and numbers
func parseBuildError(_ json: JSON) throws -> BuildError {
    switch try json["kind"].string {
    case "version-too-large":
        .versionTooLarge(version: UInt32(try json["version"].int), offsetType: try parseOffsetType(json["offsetType"]))
    case "header-too-long":
        .headerTooLong(fields: try json["fields"].int, offsetType: try parseOffsetType(json["offsetType"]))
    case "too-many-fields": .tooManyFields(fields: try json["fields"].int)
    case "too-long":
        .tooLong(
            index: try json["index"].int,
            length: UInt64(try json["length"].int),
            offsetType: try parseOffsetType(json["offsetType"])
        )
    case "incomplete": .incomplete(set: try json["set"].int, fields: try json["fields"].int)
    case "not-whole-structs": .notWholeStructs(length: try json["length"].int, size: try json["size"].int)
    case let other: throw ParseError(description: "A build error of kind \(other)")
    }
}

/// A read of bytes that aren't a table's, with a reader of `layout`, at
/// `position`, which returns `value` or fails with `error`. `read` names the
/// getter by the type that it reads, or is `field-offset`. `index` is the
/// item of a vector, the string of a vector of strings or the field of a
/// field offset, and `size` the size of a struct or of each of an array's.
struct SuiteRead: Sendable {
    var name: String
    var bytes: [UInt8]
    var layout: TableLayout
    var read: String
    var position: Int
    var index: Int?
    var size: Int?
    var value: JSON?
    var error: DecodeError?

    init(_ json: JSON) throws {
        name = try json["name"].string
        bytes = try json["bytes"].array.map { UInt8(try $0.int) }
        layout = try parseLayout(json["layout"])
        read = try json["read"].string
        position = try json["position"].int
        index = json.has("index") ? try json["index"].int : nil
        size = json.has("size") ? try json["size"].int : nil
        value = json.has("value") ? try json["value"] : nil
        error = json.has("error") ? try parseDecodeError(json["error"]) : nil
    }
}

/// What a read returns
enum ReadValue: Hashable {
    case field(Field)
    case bytes([UInt8])
    case position(Int)
    case count(Int)
}

/// A table that a builder can't write, which must fail at `fails` with
/// `error`, and the largest like it that a builder writes, which must succeed
/// at that step, and finish as `neighbourLength` bytes when it has one. Every
/// rejection has a neighbour.
struct Rejection: Sendable {
    var name: String
    var table: RejectionTable
    var fails: BuildStep
    var error: BuildError
    var neighbour: RejectionTable
    var neighbourLength: Int?

    init(_ json: JSON) throws {
        name = try json["name"].string
        table = try RejectionTable(json["table"])
        fails = try BuildStep(json["fails"])
        error = try parseBuildError(json["error"])
        let neighbour = try json["neighbour"]
        self.neighbour = try RejectionTable(neighbour["table"])
        neighbourLength = neighbour.has("length") ? try neighbour["length"].int : nil
    }
}

/// The step of building a table that fails: creating its builder, setting a
/// field, or writing its bytes
enum BuildStep: Hashable, Sendable {
    case constructor
    case field(Int)
    case finish

    init(_ json: JSON) throws {
        switch try json["at"].string {
        case "constructor": self = .constructor
        case "field": self = .field(try json["field"].int)
        case "finish": self = .finish
        case let other: throw ParseError(description: "A build step \(other)")
        }
    }
}

/// A table that a rejection builds: a builder of `count` fields, in its
/// layout with its version, which sets `fields`, whose large values are
/// described rather than stored
struct RejectionTable: Sendable {
    var layout: TableLayout
    var count: Int
    var fields: [RejectionField]

    init(_ json: JSON) throws {
        let layout = try parseLayout(json["layout"])
        self.layout = layout.isVersioned ? layout.withVersion(UInt32(try json["version"].int)) : layout
        fields = try json["fields"].array.map(RejectionField.init)
        count = json.has("count") ? try json["count"].int : fields.count
    }

    /// Builds the table up to `step`, and writes its bytes at the step
    /// `finish`, or when `finish` is true, after setting the fields that
    /// follow the step. A table of fewer fields than a step's sets them all.
    func build(to step: BuildStep, finish: Bool) throws(BuildError) -> [UInt8]? {
        let fieldsSet =
            switch step {
            case _ where finish: fields.count
            case .constructor: 0
            case .field(let index): min(index + 1, fields.count)
            case .finish: fields.count
            }

        var builder = try TableBuilder(fields: count, layout: layout)
        if step == .constructor && !finish {
            return nil
        }

        for field in fields[..<fieldsSet] {
            try field.set(on: &builder)
        }

        return step == .finish || finish ? try builder.bytes() : nil
    }

    /// A builder of the table with every field set
    func builder() throws(BuildError) -> TableBuilder {
        var builder = try TableBuilder(fields: count, layout: layout)
        for field in fields {
            try field.set(on: &builder)
        }

        return builder
    }
}

/// A table nested in a rejection's table, from its builder or its bytes
struct RejectionNested: Sendable {
    var from: Source
    var table: RejectionTable

    init(_ json: JSON) throws {
        from =
            switch try json["from"].string {
            case "builder": .builder
            case "bytes": .bytes
            case let other: throw ParseError(description: "A table from \(other)")
            }
        table = try RejectionTable(json["table"])
    }

    func nestedTable() throws(BuildError) -> NestedTable {
        switch from {
        case .builder: .builder(try table.builder())
        case .bytes: .bytes(try table.builder().bytes())
        }
    }
}

/// A field of a rejection's table
enum RejectionField: Sendable {
    case field(Field)
    /// An array of `count` copies of the one element of `one`, which is
    /// repeated when it's set, rather than held
    case filledArray(one: Field, count: Int)
    /// Structs as their bytes, with a size and alignment that may be what no
    /// struct has
    case structs(bytes: [UInt8], size: Int, alignment: Alignment)
    case table(RejectionNested, alignment: Alignment?)
    case vector([RejectionNested])
    /// A vector of `count` copies of one item, built once
    case repeatedItems(RejectionNested, count: Int)

    init(_ json: JSON) throws {
        let type = try json["type"].string
        let value = json.has("value") ? try json["value"] : JSON.null

        switch type {
        case "struct[]" where json.has("bytes"):
            guard let alignment = Alignment(rawValue: try json["alignment"].int) else {
                throw ParseError(description: "An alignment \(try json["alignment"])")
            }
            self = .structs(
                bytes: try json["bytes"].array.map { UInt8(try $0.int) }, size: try json["size"].int,
                alignment: alignment)
        case "table":
            let alignment = json.has("alignment") ? Alignment(rawValue: try json["alignment"].int) : nil
            self = .table(try RejectionNested(json), alignment: alignment)
        case "vector":
            let items = try json["items"]
            if case .array(let items) = items {
                self = .vector(try items.map(RejectionNested.init))
            } else {
                self = .repeatedItems(try RejectionNested(items["fill"]), count: try items["length"].int)
            }
        case "string[]":
            let strings = try value.array.map { string in
                if case .string(let string) = string {
                    return string
                }
                return String(repeating: try string["fill"].string, count: try string["length"].int)
            }
            self = .field(.stringVector(strings))
        case _ where type.hasSuffix("[]") && value.has("fill"):
            let one = try parseField(.object(["type": .string(type), "value": .array([value["fill"]])]), name: type)
            self = .filledArray(one: one, count: try value["length"].int)
        default:
            self = .field(try parseField(json, name: type))
        }
    }

    func set(on builder: inout TableBuilder) throws(BuildError) {
        switch self {
        case .field(let field): try builder.set(field)
        case .filledArray(let one, let count): try builder.set(repeated(one, count))
        case .structs(let bytes, let size, let alignment):
            try builder.setStructArray(bytes, size: size, alignment: alignment)
        case .table(let nested, let alignment): try builder.setTable(nested.nestedTable(), alignment: alignment)
        case .vector(let items):
            var tables: [NestedTable] = []
            for item in items {
                tables.append(try item.nestedTable())
            }
            try builder.setVector(tables)
        case .repeatedItems(let item, let count):
            // A builder is a value, whose copies share its storage
            try builder.setVector(Array(repeating: try item.nestedTable(), count: count))
        }
    }
}

/// An array of `count` copies of the one element of an array field
private func repeated(_ one: Field, _ count: Int) -> Field {
    switch one {
    case .int8Array(let values): .int8Array(Array(repeating: values[0], count: count))
    case .uint8Array(let values): .uint8Array(Array(repeating: values[0], count: count))
    case .int16Array(let values): .int16Array(Array(repeating: values[0], count: count))
    case .uint16Array(let values): .uint16Array(Array(repeating: values[0], count: count))
    case .int32Array(let values): .int32Array(Array(repeating: values[0], count: count))
    case .uint32Array(let values): .uint32Array(Array(repeating: values[0], count: count))
    case .int64Array(let values): .int64Array(Array(repeating: values[0], count: count))
    case .uint64Array(let values): .uint64Array(Array(repeating: values[0], count: count))
    case .float16Array(let bits): .float16Array(bits: Array(repeating: bits[0], count: count))
    case .float32Array(let bits): .float32Array(bits: Array(repeating: bits[0], count: count))
    case .float64Array(let bits): .float64Array(bits: Array(repeating: bits[0], count: count))
    case .boolArray(let values): .boolArray(Array(repeating: values[0], count: count))
    default: preconditionFailure("\(one) isn't an array to fill")
    }
}
