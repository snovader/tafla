import Tafla
import Testing

// The code that tafla-gen generates from the example schemas in schemas/, a
// module of each, whose golden files lie in Tests/Generated: the messages and
// structs that the tests write and read, and what they compare them with.
//
// TableBuilder writes each message from its fields' struct, as the tests'
// `build()` walks it with `Mirror`: each field by its Swift type, an enum as
// its integer, an array of bools with `setBoolArray(_:)`, a float16 by its
// name, a struct from its scalars' bytes, a nested table from its fields'
// struct, in the offset type that its schema gives it, which the tests
// declare with `OffsetTypeFields`, a vector from an array of them, aligned
// where the tests declare its field with `AlignedVectorFields`, a vector of
// strings from an array of strings, and an optional field that's `nil` as
// absent. Values read back
// compare with those written by their bits, so that -0 and NaN count, and
// strings by their UTF-8.

/// A message of an example schema, with its generated code
struct Message: Sendable, CustomTestStringConvertible {
    let name: String
    /// Its layout, as its attributes set it
    let layout: TableLayout
    /// The version that its writer writes and its reader reads, when it's
    /// versioned
    let version: UInt32?
    /// The first version that its reader reads, when it reads the versions
    /// from it to its own
    let firstVersion: UInt32?
    /// Draws the values of its fields, into their struct
    let draw: @Sendable (inout Draw) -> any Sendable
    /// Writes the fields' struct with the generated code
    let serialize: @Sendable (any Sendable) throws(BuildError) -> [UInt8]
    /// Reads every field through the generated getters, and every item of
    /// the views that they return, into the fields' struct
    let read: @Sendable (RawSpan) throws(DecodeError) -> any Sendable
    /// The generated `version(of:)` of a versioned message
    let versionOf: (@Sendable (RawSpan) throws(DecodeError) -> UInt32)?
    /// Whether the generated code's error is the one that `TableBuilder`
    /// fails with for the same fields: the same error, unless the message
    /// says otherwise
    let failsAlike: @Sendable (BuildError, BuildError) -> Bool

    var testDescription: String { name }

    init<Fields: GeneratedFields>(
        _ name: String,
        layout: TableLayout,
        version: UInt32? = nil,
        firstVersion: UInt32? = nil,
        draw: @escaping @Sendable (inout Draw) -> Fields,
        read: @escaping @Sendable (RawSpan) throws(DecodeError) -> Fields,
        versionOf: (@Sendable (RawSpan) throws(DecodeError) -> UInt32)? = nil,
        failsAlike: @escaping @Sendable (BuildError, BuildError) -> Bool = { $0 == $1 }
    ) {
        self.name = name
        self.layout = layout
        self.version = version
        self.firstVersion = firstVersion
        self.draw = { draw(&$0) }
        self.serialize = { fields throws(BuildError) in try (fields as! Fields).serialize() }
        self.read = { bytes throws(DecodeError) in try read(bytes) }
        self.versionOf = versionOf
        self.failsAlike = failsAlike
    }
}

/// The struct of the fields of a nested table that its schema gives an offset
/// type of its own, which `TableBuilder` builds it in. Every other nested
/// table has the default, `uint32`.
protocol OffsetTypeFields {
    static var offsetType: OffsetType { get }
}

/// The layout of a nested table of `fields`, a struct of its fields: no
/// header, and its schema's offset type
func nestedLayout(of fields: Any) -> TableLayout {
    guard let narrow = type(of: fields) as? any OffsetTypeFields.Type else {
        return .default
    }

    return TableLayout(offsetType: narrow.offsetType)
}

/// The struct of the fields of a table whose schema aligns the items of some
/// of its vectors, which `TableBuilder` then pads: the alignment of each such
/// vector's item table, by the field's name. Every other vector is unpadded.
protocol AlignedVectorFields {
    static var vectorAlignments: [String: Alignment] { get }
}

/// The alignment of the items of the vector in field `name` of `fields`, a
/// struct of a table's fields, or `nil` for a field that isn't an aligned
/// vector
func vectorAlignment(of name: String?, in fields: Any) -> Alignment? {
    guard let name, let aligned = type(of: fields) as? any AlignedVectorFields.Type else {
        return nil
    }

    return aligned.vectorAlignments[name]
}

/// The struct of a message's fields, which writes it
protocol GeneratedFields: Sendable {
    func serialize() throws(BuildError) -> [UInt8]
}

/// A struct that tafla-gen generates
protocol GeneratedStruct: Sendable {
    static var size: Int { get }
    static var alignment: Alignment { get }

    init(_ bytes: RawSpan) throws(DecodeError)

    func serialize() -> [UInt8]

    static func serializeArray(_ items: [Self]) -> [UInt8]
}

/// An enum that tafla-gen generates, whose initializer takes any integer of
/// its type, and the values that it names, in the order that the schema
/// declares them
protocol GeneratedEnum: RawRepresentable, Hashable, Sendable where RawValue: FixedWidthInteger {
    init(rawValue: RawValue)

    static var named: [Self] { get }
}

/// An array of scalars, which a fields' struct holds for an array field
protocol ScalarArray {
    func set(on builder: inout TableBuilder) throws(BuildError)
}

extension Array: ScalarArray where Element: ArrayElement {
    func set(on builder: inout TableBuilder) throws(BuildError) {
        try builder.setArray(self)
    }
}

/// An array of bools, which a fields' struct holds for an array of bools
protocol BoolArray {
    func set(on builder: inout TableBuilder) throws(BuildError)
}

extension Array: BoolArray where Element == Bool {
    func set(on builder: inout TableBuilder) throws(BuildError) {
        try builder.setBoolArray(self)
    }
}

/// An array of strings, which a fields' struct holds for a vector of strings
protocol StringArray {
    func set(on builder: inout TableBuilder) throws(BuildError)
}

extension Array: StringArray where Element == String {
    func set(on builder: inout TableBuilder) throws(BuildError) {
        try builder.setStringVector(self)
    }
}

/// An array of a generated struct, which a fields' struct holds for an array
/// of structs
protocol GeneratedStructArray {
    var structSize: Int { get }
    var structAlignment: Alignment { get }
    /// The bytes of every struct, one after another
    var structBytes: [UInt8] { get }
}

extension Array: GeneratedStructArray where Element: GeneratedStruct {
    var structSize: Int { Element.size }

    var structAlignment: Alignment { Element.alignment }

    var structBytes: [UInt8] { flatMap { scalarBytes(of: $0) } }
}

/// The name of every float16 field of the example schemas, which fields'
/// structs and structs hold as a `Float`, as they hold a float32, so that the
/// tests' `Mirror` tells them apart by name
let float16Name = "float16"

/// A struct that tafla-gen generates, with how to check it
struct StructCase: Sendable, CustomTestStringConvertible {
    let name: String
    /// Draws two structs and checks them with `checkStruct()`
    let check: @Sendable (inout Draw) throws -> Void

    var testDescription: String { name }

    init<S: GeneratedStruct>(_ name: String, _ type: S.Type, size: Int, draw: @escaping @Sendable (inout Draw) -> S) {
        self.name = name
        self.check = { random in
            try checkStruct(
                draw(&random),
                draw(&random),
                size: size,
                after: random.int(0...8),
                byteOffset: random.int(0...7)
            )
        }
    }
}

/// Writes a message's fields with `TableBuilder`, in `layout`, as its
/// generated code writes them
func build(_ fields: Any, layout: TableLayout, version: UInt32?) throws(BuildError) -> [UInt8] {
    try builder(of: fields, layout: layout, version: version).bytes()
}

/// A builder of a table with every field of `fields`, a struct of its
/// fields, set
func builder(of fields: Any, layout: TableLayout, version: UInt32? = nil) throws(BuildError) -> TableBuilder {
    let children = Mirror(reflecting: fields).children
    var builder = try TableBuilder(
        fields: children.count, layout: version.map { layout.withVersion($0) } ?? layout)
    for child in children {
        let alignment = vectorAlignment(of: child.label, in: fields)
        try builder.set(value: child.value, name: child.label, vectorAlignment: alignment)
    }

    return builder
}

extension TableBuilder {
    /// Sets a field of a generated fields' struct, by its type: a bool as
    /// the `uint8` 0 or 1, an enum as its integer, a float or an array of
    /// floats named `float16Name` as float16s, a struct of fields as a table
    /// nested from its builder, which it's padded to the alignment of, as a
    /// fields' struct is, an array of them as a vector, whose items are
    /// padded to `vectorAlignment` when it has one, and an optional field
    /// that's `nil` as absent
    mutating func set(value: Any, name: String? = nil, vectorAlignment: Alignment? = nil) throws(BuildError) {
        let parts = Mirror(reflecting: value)
        if parts.displayStyle == .optional {
            guard let wrapped = parts.children.first?.value else {
                try setAbsent()
                return
            }

            try set(value: wrapped, name: name, vectorAlignment: vectorAlignment)
            return
        }

        switch value {
        case let value as Float where name == float16Name: try setFloat16(value)
        case let values as [Float] where name == float16Name: try setFloat16Array(values)
        case let value as Int8: try setInt8(value)
        case let value as UInt8: try setUInt8(value)
        case let value as Int16: try setInt16(value)
        case let value as UInt16: try setUInt16(value)
        case let value as Int32: try setInt32(value)
        case let value as UInt32: try setUInt32(value)
        case let value as Int64: try setInt64(value)
        case let value as UInt64: try setUInt64(value)
        case let value as Float: try setFloat32(value)
        case let value as Double: try setFloat64(value)
        case let value as Bool: try setUInt8(value ? 1 : 0)
        case let value as any GeneratedEnum: try set(value: value.rawValue)
        // By the array's own type, since an empty array casts to an array of
        // any other type
        case let values as any ScalarArray: try values.set(on: &self)
        case let values as any BoolArray: try values.set(on: &self)
        case let value as String: try setString(value)
        case let values as any StringArray: try values.set(on: &self)
        case let value as any GeneratedStruct: try setStruct(scalarBytes(of: value))
        case let values as any GeneratedStructArray:
            try setStructArray(values.structBytes, size: values.structSize, alignment: values.structAlignment)
        case let items as [Any]:
            var tables: [NestedTable] = []
            for item in items {
                tables.append(.builder(try builder(of: item, layout: nestedLayout(of: item))))
            }
            if let vectorAlignment {
                try setVector(tables, alignment: vectorAlignment)
            } else {
                try setVector(tables)
            }
        default:
            try setTable(.builder(builder(of: value, layout: nestedLayout(of: value))))
        }
    }
}

/// Checks that an item of the vector in root field `field` of a message of
/// `layout`, whose items have another offset type than the message, reads
/// through `read`, which reads every field of item `index` with the generated
/// getters, as the same values or the same decode error whatever follows the
/// item, with its own bytes overwritten
func checkItemReadsTheSameWhateverFollowsIt(
    in bytes: [UInt8],
    layout: TableLayout,
    field: Int,
    _ corruption: ItemCorruption,
    read: (RawSpan, _ index: Int) throws(DecodeError) -> any Sendable
) throws {
    guard let (index, bytes, followed) = try corruption.apply(to: bytes, layout: layout, field: field) else {
        return
    }
    // In a larger buffer of 0xff, which a read past the bytes would find
    func outcome(of bytes: [UInt8]) -> Result<any Sendable, DecodeError> {
        withSpan(of: bytes, atByteOffset: 0) { span in
            Result { () throws(DecodeError) in try read(span, index) }
        }
    }

    let expected = outcome(of: bytes)
    for bytes in followed {
        switch (outcome(of: bytes), expected) {
        case (.success(let read), .success(let expected)):
            #expect(sameValues(read, expected))
        case (.failure(let error), .failure(let expected)):
            #expect(error == expected)
        case (let read, _):
            Issue.record("\(read) rather than \(expected)")
        }
    }
}

/// The bytes of a struct's scalars, little-endian, one after another, and of
/// the scalars of the structs within it in their place, such as an enum's
/// integer, with a float named `float16Name` as a float16
func scalarBytes(of value: Any) -> [UInt8] {
    Mirror(reflecting: value).children.flatMap { child -> [UInt8] in
        switch child.value {
        case let value as Int8: [UInt8(bitPattern: value)]
        case let value as UInt8: [value]
        case let value as Int16: littleEndianBytes(value)
        case let value as UInt16: littleEndianBytes(value)
        case let value as Int32: littleEndianBytes(value)
        case let value as UInt32: littleEndianBytes(value)
        case let value as Int64: littleEndianBytes(value)
        case let value as UInt64: littleEndianBytes(value)
        case let value as Float where child.label == float16Name: littleEndianBytes(Float16Bits(value).bitPattern)
        case let value as Float: littleEndianBytes(value.bitPattern)
        case let value as Double: littleEndianBytes(value.bitPattern)
        case let value as Bool: [value ? 1 : 0]
        default: scalarBytes(of: child.value)
        }
    }
}

/// Whether two values of the generated types are the same: floats by their
/// bits, strings by their UTF-8, and others by their parts, as `Mirror`
/// finds them
func sameValues(_ left: Any, _ right: Any) -> Bool {
    switch (left, right) {
    case (let left as Float, let right as Float):
        return left.bitPattern == right.bitPattern
    case (let left as Double, let right as Double):
        return left.bitPattern == right.bitPattern
    case (let left as String, let right as String):
        return left.utf8.elementsEqual(right.utf8)
    default:
        let (leftParts, rightParts) = (Mirror(reflecting: left), Mirror(reflecting: right))
        guard leftParts.subjectType == rightParts.subjectType,
            leftParts.children.count == rightParts.children.count
        else {
            return false
        }

        // A scalar, a bool or an empty array or struct
        if leftParts.children.isEmpty, let left = left as? AnyHashable, let right = right as? AnyHashable {
            return left == right
        }

        return zip(leftParts.children, rightParts.children).allSatisfy { sameValues($0.value, $1.value) }
    }
}

extension Draw {
    mutating func float() -> Float {
        Float(bitPattern: float32())
    }

    mutating func double() -> Double {
        Double(bitPattern: float64())
    }

    mutating func floats(most: Int) -> [Float] {
        array(most: most) { $0.float() }
    }

    /// A float that a float16 holds, which the setters write unrounded
    mutating func float16Value() -> Float {
        Float(Float16Bits(bitPattern: float16()))
    }

    mutating func float16Values(most: Int) -> [Float] {
        array(most: most) { $0.float16Value() }
    }

    mutating func doubles(most: Int) -> [Double] {
        array(most: most) { $0.double() }
    }

    mutating func integers<T: FixedWidthInteger>(most: Int) -> [T] {
        array(most: most) { $0.integer() }
    }

    /// A value of an enum: one that it names, or any integer of its type,
    /// most of which it doesn't name
    mutating func value<E: GeneratedEnum>(_ type: E.Type = E.self) -> E {
        weighted([
            (1, { $0.element(of: E.named) }),
            (3, { E(rawValue: $0.integer()) }),
        ])
    }

    /// The integers of an array of an enum, which the array holds: those of
    /// the values that it names, and any others
    mutating func integers<E: GeneratedEnum>(of type: E.Type, most: Int) -> [E.RawValue] {
        array(most: most) { $0.value(type).rawValue }
    }
}
