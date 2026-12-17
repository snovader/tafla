// The vectors of tables that later changes to `TableBuilder` must hold, as the
// builders suite writes them after the shapes of nesting: vectors of many
// small and many large tables, and a vector too long for its table. Each
// vector is the one field of a root, and written in the suite's two ways: from
// a builder of each item, nested with `setVector(_:)`, and in place, with
// `setVector(count:fields:_:)`. They're the vectors of TypeScript's
// `table-shapes.ts`, with the same values.

import Tafla
import Workloads

/// A shape of `TableShapes.swift`, which ``BuilderShape/Kind/table(_:)``
/// holds: a vector of tables, the one field of a root
public enum TableShape: Sendable {
    /// A vector of `count` tables of 32 bytes, each of a uint32, its index,
    /// and a string of 16 `r`s
    case smallTables(count: Int)
    /// A vector of `count` tables of 512 bytes, each of a uint32, its index,
    /// and a float32 array of 124 elements, each its index + 0.25
    case largeTables(count: Int)
    /// A root of uint16 offsets, of a vector of 2,000 tables of 1,000 bytes,
    /// each of a uint8 array of 996 9s, which the builder rejects: the
    /// items make the table far longer than uint16 offsets reach. Each way
    /// checks that it's rejected, and returns no bytes.
    case rejectedVector

    /// Writes the vector from a builder of each item
    func fromBuilders() throws(BuildError) -> [UInt8] {
        switch self {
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
        case .rejectedVector:
            try rejected { () throws(BuildError) in
                try vectorFromBuilders(count: rejectedItems, fields: 1, layout: uint16Layout) {
                    _, item throws(BuildError) in try item.setUInt8Array(rejectedBytes)
                }
            }
        }
    }

    /// Writes the vector in place
    func inPlace() throws(BuildError) -> [UInt8] {
        switch self {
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
        case .rejectedVector:
            try rejected { () throws(BuildError) in
                try vectorInPlace(count: rejectedItems, fields: 1, layout: uint16Layout) {
                    _, item throws(BuildError) in try item.setUInt8Array(rejectedBytes)
                }
            }
        }
    }

    /// Throws unless the vector reads back as the shape, or, for the rejected
    /// vector, unless each way was rejected and wrote no bytes
    func check(_ reader: borrowing TableReader, _ name: String) throws {
        switch self {
        case .smallTables(let count):
            try checkVector(reader, count: count, name) { item, index in
                try checkSmallTable(item, index: index, name)
            }
        case .largeTables(let count):
            try checkVector(reader, count: count, name) { item, index in
                try checkLargeTable(item, index: index, name)
            }
        case .rejectedVector:
            guard try reader.size == 0 else {
                throw ReadBackError(description: "\(name): the builder wrote a table too long for uint16 offsets")
            }
        }
    }
}

/// The shapes, in the order of the report, after the shapes of nesting
let tableShapes: [BuilderShape] = [
    tableShape("vector of 5,000 tables of 32 B", .smallTables(count: 5_000)),
    tableShape("vector of 1,000 tables of 512 B", .largeTables(count: 1_000)),
    tableShape("rejected vector of \(thousands(rejectedItems)) tables of 1,000 B", .rejectedVector),
]

private func tableShape(_ name: String, _ shape: TableShape) -> BuilderShape {
    BuilderShape(name: name, kind: .table(shape), isLong: false)
}

/// The string of each item of the vector of tables of 32 bytes
private let recordString = String(repeating: "r", count: 16)
/// The float32 array of each item of the vector of tables of 512 bytes
private let float32Elements = (0..<124).map { Float($0) + 0.25 }

/// The layout of the vector that's rejected, whose uint16 offsets limit a
/// table to 65,535 bytes
private let uint16Layout = TableLayout(offsetType: .uint16)
/// The uint8 array of each item of the vector that's rejected
private let rejectedBytes = [UInt8](repeating: 9, count: 996)
/// The items of the vector that's rejected, which make it about 2 MB
private let rejectedItems = 2_000
/// The length that the vector that's rejected makes its root: the offset of
/// the root's one field, the vector's count and the end of each item, and the
/// items, of 1,000 bytes each
private let rejectedLength = UInt64(2 + 2 + 2 * rejectedItems + 1_000 * rejectedItems)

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
