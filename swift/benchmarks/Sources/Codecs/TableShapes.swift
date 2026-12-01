// The shapes of tables that later changes to `TableBuilder` must hold, as the
// builders suite writes them after the shapes of nesting: tables of arrays and
// strings at the lengths where a builder could switch between copying and
// keeping a value, many short strings and scalars, vectors of many small
// tables, and a vector too long for its table. Each table is nested in a root,
// and written in the suite's two ways: from a builder of its own, nested with
// `setTable(_:alignment:)` or `setVector(_:)`, and in place, with
// `setTable(fields:_:)` or `setVector(count:fields:_:)`. Every language's
// builders suite writes the same shapes with the same values, as
// TypeScript's `table-shapes.ts` writes them, apart from three of TypeScript's
// own.

import Tafla
import Workloads

/// A table of `TableShapes.swift`, which ``BuilderShape/Kind/table(_:)``
/// holds: a table nested in a root of one field, of arrays, strings or
/// scalars, or a vector of tables in it, but for the padded document, whose
/// root has two fields
public enum TableShape: Sendable {
    /// A table of `count` uint8 arrays, each of `bytes`
    case uint8Arrays(count: Int, bytes: [UInt8])
    /// A table of `count` int16 arrays of 1,000 elements, each its index - 500
    case int16Arrays(count: Int)
    /// A table of a uint8, 1, and `count` float64 arrays of 1,000 elements,
    /// each its index + 0.5, so that the first array is padded
    case float64Arrays(count: Int)
    /// A table of `count` strings, each `string`
    case strings(count: Int, string: String)
    /// A root of a uint8 array of one byte, 1, and a document of 1,000 rows:
    /// a uint32, its count of rows, an int32 column, each row's index, and a
    /// float64 column, each row's index + 0.5. The float64 column makes the
    /// document need 8-byte alignment, which the array before it doesn't
    /// leave, so it's padded.
    case paddedDocument
    /// A vector of `count` tables of 32 bytes, each of a uint32, its index,
    /// and a string of 16 `r`s
    case smallTables(count: Int)
    /// A vector of `count` tables of 512 bytes, each of a uint32, its index,
    /// and a float32 array of 124 elements, each its index + 0.25
    case largeTables(count: Int)
    /// A table of `count` uint32s, each its index
    case uint32s(count: Int)
    /// A root of uint16 offsets, of a vector of 2,000 tables of 1,000 bytes,
    /// each of a uint8 array of 996 9s, which the builder rejects: the
    /// items make the table far longer than uint16 offsets reach. Each way
    /// checks that it's rejected, and returns no bytes.
    case rejectedVector

    /// Writes the table from a builder of each table
    func fromBuilders() throws(BuildError) -> [UInt8] {
        switch self {
        case .uint8Arrays(let count, let bytes):
            try nestedFromBuilders(fields: count) { table throws(BuildError) in
                for _ in 0..<count {
                    try table.setUInt8Array(bytes)
                }
            }
        case .int16Arrays(let count):
            try nestedFromBuilders(fields: count) { table throws(BuildError) in
                for _ in 0..<count {
                    try table.setInt16Array(int16Elements)
                }
            }
        case .float64Arrays(let count):
            try nestedFromBuilders(fields: 1 + count) { table throws(BuildError) in
                try table.setUInt8(1)
                for _ in 0..<count {
                    try table.setFloat64Array(float64Elements)
                }
            }
        case .strings(let count, let string):
            try nestedFromBuilders(fields: count) { table throws(BuildError) in
                for _ in 0..<count {
                    try table.setString(string)
                }
            }
        case .paddedDocument:
            try paddedDocumentFromBuilders()
        case .smallTables(let count):
            try vectorFromBuilders(count: count, fields: 2) { index, item throws(BuildError) in
                try item.setUInt32(UInt32(index))
                try item.setString(recordString)
            }
        case .largeTables(let count):
            try vectorFromBuilders(count: count, fields: 2) { index, item throws(BuildError) in
                try item.setUInt32(UInt32(index))
                try item.setFloat32Array(float32Elements)
            }
        case .uint32s(let count):
            try nestedFromBuilders(fields: count) { table throws(BuildError) in
                for index in 0..<count {
                    try table.setUInt32(UInt32(index))
                }
            }
        case .rejectedVector:
            try rejected { () throws(BuildError) in
                try vectorFromBuilders(count: rejectedItems, fields: 1, layout: uint16Layout) {
                    _, item throws(BuildError) in try item.setUInt8Array(rejectedBytes)
                }
            }
        }
    }

    /// Writes the table in place
    func inPlace() throws(BuildError) -> [UInt8] {
        switch self {
        case .uint8Arrays(let count, let bytes):
            try nestedInPlace(fields: count) { table throws(BuildError) in
                for _ in 0..<count {
                    try table.setUInt8Array(bytes)
                }
            }
        case .int16Arrays(let count):
            try nestedInPlace(fields: count) { table throws(BuildError) in
                for _ in 0..<count {
                    try table.setInt16Array(int16Elements)
                }
            }
        case .float64Arrays(let count):
            try nestedInPlace(fields: 1 + count) { table throws(BuildError) in
                try table.setUInt8(1)
                for _ in 0..<count {
                    try table.setFloat64Array(float64Elements)
                }
            }
        case .strings(let count, let string):
            try nestedInPlace(fields: count) { table throws(BuildError) in
                for _ in 0..<count {
                    try table.setString(string)
                }
            }
        case .paddedDocument:
            try paddedDocumentInPlace()
        case .smallTables(let count):
            try vectorInPlace(count: count, fields: 2) { index, item throws(BuildError) in
                try item.setUInt32(UInt32(index))
                try item.setString(recordString)
            }
        case .largeTables(let count):
            try vectorInPlace(count: count, fields: 2) { index, item throws(BuildError) in
                try item.setUInt32(UInt32(index))
                try item.setFloat32Array(float32Elements)
            }
        case .uint32s(let count):
            try nestedInPlace(fields: count) { table throws(BuildError) in
                for index in 0..<count {
                    try table.setUInt32(UInt32(index))
                }
            }
        case .rejectedVector:
            try rejected { () throws(BuildError) in
                try vectorInPlace(count: rejectedItems, fields: 1, layout: uint16Layout) {
                    _, item throws(BuildError) in try item.setUInt8Array(rejectedBytes)
                }
            }
        }
    }

    /// Throws unless the table reads back as the shape, or, for the rejected
    /// vector, unless each way was rejected and wrote no bytes
    func check(_ reader: borrowing TableReader, _ name: String) throws {
        switch self {
        case .uint8Arrays(let count, let bytes):
            let table = try reader.rootOffset(0)
            for index in 0..<count {
                let array = try reader.uint8Array(at: reader.fieldOffset(index, inTableAt: table))
                try expect(Array(array) == bytes, name, "uint8 array \(index)")
            }
        case .int16Arrays(let count):
            let table = try reader.rootOffset(0)
            for index in 0..<count {
                let array = try reader.int16Array(at: reader.fieldOffset(index, inTableAt: table))
                try expect(Array(array) == int16Elements, name, "int16 array \(index)")
            }
        case .float64Arrays(let count):
            try checkFloat64Arrays(reader, count: count, name)
        case .strings(let count, let string):
            let table = try reader.rootOffset(0)
            for index in 0..<count {
                let value = try reader.string(at: reader.fieldOffset(index, inTableAt: table))
                try expect(value == string, name, "string \(index)")
            }
        case .paddedDocument:
            try checkPaddedDocument(reader, name)
        case .smallTables(let count):
            try checkVector(reader, count: count, name) { item, index in
                try checkSmallTable(item, index: index, name)
            }
        case .largeTables(let count):
            try checkVector(reader, count: count, name) { item, index in
                try checkLargeTable(item, index: index, name)
            }
        case .uint32s(let count):
            let table = try reader.rootOffset(0)
            for index in 0..<count {
                let value = try reader.uint32(at: reader.fieldOffset(index, inTableAt: table))
                try expect(value == UInt32(index), name, "uint32 \(index)")
            }
        case .rejectedVector:
            guard try reader.size == 0 else {
                throw ReadBackError(description: "\(name): the builder wrote a table too long for uint16 offsets")
            }
        }
    }
}

/// The shapes, in the order of the report, after the shapes of nesting
let tableShapes: [BuilderShape] =
    [63, 255].map { length in
        tableShape(
            "table of 1,000 uint8 arrays of \(length) B",
            .uint8Arrays(count: 1_000, bytes: [UInt8](repeating: arrayByte, count: length))
        )
    } + [
        tableShape("table of 100 int16 arrays of 1,000", .int16Arrays(count: 100)),
        tableShape("table of 100 float64 arrays of 1,000", .float64Arrays(count: 100)),
    ]
    + [63, 64, 255, 256].map { length in
        tableShape(
            "table of 2,000 strings of \(length) B",
            .strings(count: 2_000, string: String(repeating: "s", count: length))
        )
    } + [
        tableShape("padded document of \(thousands(documentRows)) rows", .paddedDocument)
    ]
    + [16, 100, 20_000].map { count in
        tableShape("table of \(thousands(count)) strings of 8 B", .strings(count: count, string: shortString))
    } + [
        tableShape("vector of 5,000 tables of 32 B", .smallTables(count: 5_000)),
        tableShape("vector of 1,000 tables of 512 B", .largeTables(count: 1_000)),
        tableShape("table of 20,000 uint32s", .uint32s(count: 20_000)),
        tableShape("rejected vector of \(thousands(rejectedItems)) tables of 1,000 B", .rejectedVector),
    ]

private func tableShape(_ name: String, _ shape: TableShape) -> BuilderShape {
    BuilderShape(name: name, kind: .table(shape), isLong: false)
}

/// The byte of each uint8 array of the tables of arrays
private let arrayByte: UInt8 = 9
/// The elements of each array of the table of int16 arrays
private let int16Elements = (0..<1_000).map { Int16($0 - 500) }
/// The elements of each array of the table of float64 arrays
private let float64Elements = (0..<1_000).map { Double($0) + 0.5 }
/// The string of each table of short strings: 8 bytes of ASCII
private let shortString = String(repeating: "h", count: 8)
/// The string of each item of the vector of tables of 32 bytes
private let recordString = String(repeating: "r", count: 16)
/// The float32 array of each item of the vector of tables of 512 bytes
private let float32Elements = (0..<124).map { Float($0) + 0.25 }

/// The rows of the padded document
private let documentRows = 1_000
/// The uint8 array before the padded document
private let documentPrefix: [UInt8] = [1]
/// The int32 column of the padded document
private let documentInts = (0..<documentRows).map { Int32($0) }
/// The float64 column of the padded document
private let documentFloats = (0..<documentRows).map { Double($0) + 0.5 }

/// The layout of the vector that's rejected, whose uint16 offsets limit a
/// table to 65,535 bytes
private let uint16Layout = TableLayout(offsetType: .uint16)
/// The uint8 array of each item of the vector that's rejected
private let rejectedBytes = [UInt8](repeating: arrayByte, count: 996)
/// The items of the vector that's rejected, which make it about 2 MB
private let rejectedItems = 2_000
/// The length that the vector that's rejected makes its root: the offset of
/// the root's one field, the vector's count and the end of each item, and the
/// items, of 1,000 bytes each
private let rejectedLength = UInt64(2 + 2 + 2 * rejectedItems + 1_000 * rejectedItems)

// MARK: - Nested tables

/// A root of one field, a table of `fields` fields that `fill` sets on a
/// builder of its own, nested with `setTable(_:alignment:)`
private func nestedFromBuilders(
    fields: Int,
    _ fill: (inout TableBuilder) throws(BuildError) -> Void
) throws(BuildError) -> [UInt8] {
    var table = try TableBuilder(fields: fields)
    try fill(&table)

    var root = try TableBuilder(fields: 1)
    try root.setTable(.builder(table))

    return try root.bytes()
}

/// A root of one field, a table of `fields` fields that `fill` sets in place
private func nestedInPlace(
    fields: Int,
    _ fill: (inout TableBuilder.Item) throws(BuildError) -> Void
) throws(BuildError) -> [UInt8] {
    var root = try TableBuilder(fields: 1)
    try root.setTable(fields: fields, fill)

    return try root.bytes()
}

private func paddedDocumentFromBuilders() throws(BuildError) -> [UInt8] {
    var document = try TableBuilder(fields: 3)
    try document.setUInt32(UInt32(documentRows))
    try document.setInt32Array(documentInts)
    try document.setFloat64Array(documentFloats)

    var root = try TableBuilder(fields: 2)
    try root.setUInt8Array(documentPrefix)
    try root.setTable(.builder(document))

    return try root.bytes()
}

private func paddedDocumentInPlace() throws(BuildError) -> [UInt8] {
    var root = try TableBuilder(fields: 2)
    try root.setUInt8Array(documentPrefix)
    try root.setTable(fields: 3) { document throws(BuildError) in
        try document.setUInt32(UInt32(documentRows))
        try document.setInt32Array(documentInts)
        try document.setFloat64Array(documentFloats)
    }

    return try root.bytes()
}

// MARK: - Vectors

/// A root of one field, a vector of `count` tables of `fields` fields, each
/// set by `fill` on a builder of its own, nested with `setVector(_:)`. The
/// root and the items have `layout`.
private func vectorFromBuilders(
    count: Int,
    fields: Int,
    layout: TableLayout = .default,
    _ fill: (Int, inout TableBuilder) throws(BuildError) -> Void
) throws(BuildError) -> [UInt8] {
    var items: [NestedTable] = []
    items.reserveCapacity(count)
    for index in 0..<count {
        var item = try TableBuilder(fields: fields, layout: layout)
        try fill(index, &item)
        items.append(.builder(item))
    }

    var root = try TableBuilder(fields: 1, layout: layout)
    try root.setVector(items)

    return try root.bytes()
}

/// A root of one field, a vector of `count` tables of `fields` fields, each
/// set by `fill` in place. The root, and so the items, have `layout`.
private func vectorInPlace(
    count: Int,
    fields: Int,
    layout: TableLayout = .default,
    _ fill: (Int, inout TableBuilder.Item) throws(BuildError) -> Void
) throws(BuildError) -> [UInt8] {
    var root = try TableBuilder(fields: 1, layout: layout)
    try root.setVector(count: count, fields: fields, fill)

    return try root.bytes()
}

/// Returns no bytes once `write` throws the builder's error for a root too
/// long for uint16 offsets, which names its one field and the length that the
/// rejected vector makes it, and otherwise what `write` returns or throws, so
/// that the check fails on any other error, such as an item's own, and on
/// bytes
private func rejected(_ write: () throws(BuildError) -> [UInt8]) throws(BuildError) -> [UInt8] {
    do throws(BuildError) {
        return try write()
    } catch .tooLong(index: 0, length: rejectedLength, offsetType: .uint16) {
        return []
    }
}

// MARK: - Checks

private func checkFloat64Arrays(_ reader: borrowing TableReader, count: Int, _ name: String) throws {
    let table = try reader.rootOffset(0)
    try expect(reader.uint8(at: reader.fieldOffset(0, inTableAt: table)) == 1, name, "the uint8")

    let expected = float64Elements.map(\.bitPattern)
    for index in 1...count {
        let field = try reader.fieldOffset(index, inTableAt: table)
        try expect((field + 4) % 8 == 0, name, "the alignment of float64 array \(index)")
        let array = try reader.float64Array(at: field)
        try expect(Array(array).map(\.bitPattern) == expected, name, "float64 array \(index)")
    }
}

private func checkPaddedDocument(_ reader: borrowing TableReader, _ name: String) throws {
    try expect(Array(try reader.uint8Array(at: reader.rootOffset(0))) == documentPrefix, name, "the uint8 array")

    let document = try reader.rootOffset(1)
    try expect(document % 8 == 0, name, "the alignment of the document")
    let rows = try reader.uint32(at: reader.fieldOffset(0, inTableAt: document))
    try expect(rows == UInt32(documentRows), name, "the rows")
    let ints = try reader.int32Array(at: reader.fieldOffset(1, inTableAt: document))
    try expect(Array(ints) == documentInts, name, "the int32 column")

    let column = try reader.fieldOffset(2, inTableAt: document)
    try expect((column + 4) % 8 == 0, name, "the alignment of the float64 column")
    let floats = try reader.float64Array(at: column)
    try expect(Array(floats).map(\.bitPattern) == documentFloats.map(\.bitPattern), name, "the float64 column")
}

/// Checks that the root's vector holds `count` items, and each item, read in
/// place, with `checkItem`
private func checkVector(
    _ reader: borrowing TableReader,
    count: Int,
    _ name: String,
    _ checkItem: (borrowing TableReader, Int) throws -> Void
) throws {
    let items = try reader.vector(at: reader.rootOffset(0))
    try expect(items.count == count, name, "the number of items, \(items.count),")

    for index in items.indices {
        try checkItem(TableReader(try items.itemInPlace(at: index)), index)
    }
}

/// Checks item `index` of the vector of tables of 32 bytes, read in place
private func checkSmallTable(_ item: borrowing TableReader, index: Int, _ name: String) throws {
    let value = try item.uint32(at: item.fieldOffset(0, inTableAt: 0))
    try expect(value == UInt32(index), name, "item \(index)'s uint32")
    let string = try item.string(at: item.fieldOffset(1, inTableAt: 0))
    try expect(string == recordString, name, "item \(index)'s string")
}

/// Checks item `index` of the vector of tables of 512 bytes, read in place,
/// whose float32 array isn't padded, and so is copied where it's unaligned
private func checkLargeTable(_ item: borrowing TableReader, index: Int, _ name: String) throws {
    let value = try item.uint32(at: item.fieldOffset(0, inTableAt: 0))
    try expect(value == UInt32(index), name, "item \(index)'s uint32")
    let array = try item.float32Array(at: item.fieldOffset(1, inTableAt: 0))
    let expected = float32Elements.map(\.bitPattern)
    try expect(Array(array).map(\.bitPattern) == expected, name, "item \(index)'s float32 array")
}
