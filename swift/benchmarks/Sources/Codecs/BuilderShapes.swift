// Tables of builders nested in builders, which the builders suite times
// `TableBuilder` writing in two ways: from a builder of each table, nested in
// its parent with `setTable(_:alignment:)` or `setVector(_:)`, and in place,
// with `setTable(fields:_:)` and `setVector(count:fields:_:)`. They're the
// chains, trees and vectors of TypeScript's and Python's suites of nested
// builders, with the same values.

import Tafla
import Workloads

/// A table that the builders suite writes from builders and in place, which
/// write the same bytes
public struct BuilderShape: Sendable {
    /// The shape's row in the report, such as `chain of 10 tables`
    public let name: String
    public let kind: Kind
    /// Whether the suite times it only with `--long`, for the time that it
    /// takes
    public let isLong: Bool

    public enum Kind: Sendable {
        /// A table of a string and the table before it, `depth` deep, around
        /// a table of the string alone: `depth + 1` tables
        case chain(depth: Int)
        /// A node of a uint32, its level, and a vector of `fanout` nodes of
        /// the level below, `depth` levels above leaves of a uint32, a
        /// float64 and a string
        case tree(depth: Int, fanout: Int)
        /// A vector of `count` tables of a uint32, the item's index
        case uint32Vector(count: Int)
        /// A vector of `count` tables of a uint32 and a string
        case stringVector(count: Int)
        /// A vector of tables of `TableShapes.swift`
        case table(TableShape)
    }

    /// Writes the table from a builder of each table, as the suite times it
    public func fromBuilders() throws(BuildError) -> [UInt8] {
        switch kind {
        case .chain(let depth): try chainFromBuilders(depth: depth)
        case .tree(let depth, let fanout): try treeFromBuilders(depth: depth, fanout: fanout)
        case .uint32Vector(let count): try uint32VectorFromBuilders(count: count)
        case .stringVector(let count): try stringVectorFromBuilders(count: count)
        case .table(let shape): try shape.fromBuilders()
        }
    }

    /// Writes the table in place, as the suite times it
    public func inPlace() throws(BuildError) -> [UInt8] {
        switch kind {
        case .chain(let depth): try chainInPlace(depth: depth)
        case .tree(let depth, let fanout): try treeInPlace(depth: depth, fanout: fanout)
        case .uint32Vector(let count): try uint32VectorInPlace(count: count)
        case .stringVector(let count): try stringVectorInPlace(count: count)
        case .table(let shape): try shape.inPlace()
        }
    }
}

/// The shapes, in the order of the report, with those of `TableShapes.swift`
/// last. The vector of 100,000 tables is long.
public let builderShapes: [BuilderShape] =
    [10, 200, 400].map { depth in
        BuilderShape(name: "chain of \(thousands(depth)) tables", kind: .chain(depth: depth), isLong: false)
    } + [
        BuilderShape(name: "deep tree (depth 12, fanout 2)", kind: .tree(depth: 12, fanout: 2), isLong: false),
        BuilderShape(name: "wide tree (depth 4, fanout 10)", kind: .tree(depth: 4, fanout: 10), isLong: false),
        BuilderShape(name: "vector of 100,000 tables of a uint32", kind: .uint32Vector(count: 100_000), isLong: true),
        BuilderShape(name: "vector of 5,000 tables of a string", kind: .stringVector(count: 5_000), isLong: false),
    ]
    + tableShapes

/// The string of each table of a chain
private let chainString = String(repeating: "c", count: 100)
/// The string of each leaf of a tree
private let leafString = String(repeating: "d", count: 20)
/// The string of each item of the vector of tables of a string
private let itemString = String(repeating: "e", count: 300)

// MARK: - Chains

private func chainFromBuilders(depth: Int) throws(BuildError) -> [UInt8] {
    var table = try TableBuilder(fields: 1)
    try table.setString(chainString)
    for _ in 0..<depth {
        var parent = try TableBuilder(fields: 2)
        try parent.setString(chainString)
        try parent.setTable(.builder(table))
        table = parent
    }

    return try table.bytes()
}

private func chainInPlace(depth: Int) throws(BuildError) -> [UInt8] {
    var builder = try TableBuilder(fields: 2)
    try builder.setString(chainString)
    try builder.setTable(fields: chainFields(below: depth - 1)) { table throws(BuildError) in
        try chainInPlace(&table, below: depth - 1)
    }

    return try builder.bytes()
}

/// Sets a table of a chain with `below` tables nested below it
private func chainInPlace(_ table: inout TableBuilder.Item, below: Int) throws(BuildError) {
    try table.setString(chainString)
    if below > 0 {
        try table.setTable(fields: chainFields(below: below - 1)) { nested throws(BuildError) in
            try chainInPlace(&nested, below: below - 1)
        }
    }
}

/// The fields of a table of a chain with `below` tables nested below it
private func chainFields(below: Int) -> Int {
    below > 0 ? 2 : 1
}

// MARK: - Trees

private func treeFromBuilders(depth: Int, fanout: Int) throws(BuildError) -> [UInt8] {
    var builder = try TableBuilder(fields: 2)
    try builder.setUInt32(UInt32(depth))
    try builder.setVector(treeNodes(level: depth - 1, fanout: fanout))

    return try builder.bytes()
}

/// The builders of `fanout` nodes of a tree's `level`, 0 for its leaves
private func treeNodes(level: Int, fanout: Int) throws(BuildError) -> [NestedTable] {
    var nodes: [NestedTable] = []
    nodes.reserveCapacity(fanout)
    for _ in 0..<fanout {
        if level == 0 {
            var leaf = try TableBuilder(fields: 3)
            try leaf.setUInt32(1)
            try leaf.setFloat64(2)
            try leaf.setString(leafString)
            nodes.append(.builder(leaf))
        } else {
            var node = try TableBuilder(fields: 2)
            try node.setUInt32(UInt32(level))
            try node.setVector(treeNodes(level: level - 1, fanout: fanout))
            nodes.append(.builder(node))
        }
    }

    return nodes
}

private func treeInPlace(depth: Int, fanout: Int) throws(BuildError) -> [UInt8] {
    var builder = try TableBuilder(fields: 2)
    try builder.setUInt32(UInt32(depth))
    try builder.setVector(count: fanout, fields: treeFields(level: depth - 1)) { _, node throws(BuildError) in
        try treeNodeInPlace(&node, level: depth - 1, fanout: fanout)
    }

    return try builder.bytes()
}

/// Sets a node of a tree's `level`, 0 for a leaf
private func treeNodeInPlace(_ node: inout TableBuilder.Item, level: Int, fanout: Int) throws(BuildError) {
    if level == 0 {
        try node.setUInt32(1)
        try node.setFloat64(2)
        try node.setString(leafString)
        return
    }

    try node.setUInt32(UInt32(level))
    try node.setVector(count: fanout, fields: treeFields(level: level - 1)) { _, child throws(BuildError) in
        try treeNodeInPlace(&child, level: level - 1, fanout: fanout)
    }
}

/// The fields of a node of a tree's `level`
private func treeFields(level: Int) -> Int {
    level == 0 ? 3 : 2
}

// MARK: - Vectors

private func uint32VectorFromBuilders(count: Int) throws(BuildError) -> [UInt8] {
    var items: [NestedTable] = []
    items.reserveCapacity(count)
    for index in 0..<count {
        var item = try TableBuilder(fields: 1)
        try item.setUInt32(UInt32(index))
        items.append(.builder(item))
    }

    var builder = try TableBuilder(fields: 1)
    try builder.setVector(items)

    return try builder.bytes()
}

private func uint32VectorInPlace(count: Int) throws(BuildError) -> [UInt8] {
    var builder = try TableBuilder(fields: 1)
    try builder.setVector(count: count, fields: 1) { index, item throws(BuildError) in
        try item.setUInt32(UInt32(index))
    }

    return try builder.bytes()
}

private func stringVectorFromBuilders(count: Int) throws(BuildError) -> [UInt8] {
    var items: [NestedTable] = []
    items.reserveCapacity(count)
    for _ in 0..<count {
        var item = try TableBuilder(fields: 2)
        try item.setUInt32(1)
        try item.setString(itemString)
        items.append(.builder(item))
    }

    var builder = try TableBuilder(fields: 1)
    try builder.setVector(items)

    return try builder.bytes()
}

private func stringVectorInPlace(count: Int) throws(BuildError) -> [UInt8] {
    var builder = try TableBuilder(fields: 1)
    try builder.setVector(count: count, fields: 2) { _, item throws(BuildError) in
        try item.setUInt32(1)
        try item.setString(itemString)
    }

    return try builder.bytes()
}

// MARK: - Checks

/// Checks that a shape's builders and its writing in place write the same
/// bytes, and that they read back as the shape: each table of a chain and
/// its string, each node of a tree and its leaves' values, and each item of
/// a vector. A shape whose table the builder rejects returns no bytes from
/// either way. Returns the bytes.
@discardableResult
public func checkBuilderShape(_ shape: BuilderShape) throws -> [UInt8] {
    let bytes = try shape.fromBuilders()
    guard try shape.inPlace() == bytes else {
        throw ReadBackError(description: "\(shape.name): in place writes other bytes than builders")
    }

    let reader = TableReader(bytes.span.bytes)
    switch shape.kind {
    case .chain(let depth): try checkChain(reader, depth: depth, shape.name)
    case .tree(let depth, let fanout): try checkTree(reader, depth: depth, fanout: fanout, shape.name)
    case .uint32Vector(let count): try checkUInt32Vector(reader, count: count, shape.name)
    case .stringVector(let count): try checkStringVector(reader, count: count, shape.name)
    case .table(let table): try table.check(reader, shape.name)
    }

    return bytes
}

private func checkChain(_ reader: borrowing TableReader, depth: Int, _ name: String) throws {
    try expect(reader.string(at: reader.rootOffset(0)) == chainString, name, "the root's string")

    var table = try reader.rootOffset(1)
    for level in 1...depth {
        let string = try reader.string(at: reader.fieldOffset(0, inTableAt: table))
        try expect(string == chainString, name, "the string of table \(level)")
        if level < depth {
            table = try reader.fieldOffset(1, inTableAt: table)
        }
    }
}

private func checkTree(_ reader: borrowing TableReader, depth: Int, fanout: Int, _ name: String) throws {
    try expect(reader.uint32(at: reader.rootOffset(0)) == UInt32(depth), name, "the root's level")

    let nodes = try reader.vector(at: reader.rootOffset(1))
    try expect(nodes.count == fanout, name, "the number of the root's children, \(nodes.count),")

    var leaves = 0
    for index in nodes.indices {
        let node = TableReader(try nodes.itemInPlace(at: index))
        leaves += try checkTreeNode(node, level: depth - 1, fanout: fanout, name)
    }

    var expected = 1
    for _ in 0..<depth {
        expected *= fanout
    }
    try expect(leaves == expected, name, "the number of leaves, \(leaves) rather than \(expected),")
}

/// Checks a node of a tree's `level`, read in place, and returns its leaves
private func checkTreeNode(_ node: borrowing TableReader, level: Int, fanout: Int, _ name: String) throws -> Int {
    if level == 0 {
        try expect(node.uint32(at: node.fieldOffset(0, inTableAt: 0)) == 1, name, "a leaf's uint32")
        let float64 = try node.float64(at: node.fieldOffset(1, inTableAt: 0))
        try expect(float64.bitPattern == Double(2).bitPattern, name, "a leaf's float64")
        try expect(node.string(at: node.fieldOffset(2, inTableAt: 0)) == leafString, name, "a leaf's string")
        return 1
    }

    try expect(node.uint32(at: node.fieldOffset(0, inTableAt: 0)) == UInt32(level), name, "a node's level")
    let children = try node.vector(at: node.fieldOffset(1, inTableAt: 0))
    try expect(children.count == fanout, name, "the number of a node's children, \(children.count),")

    var leaves = 0
    for index in children.indices {
        let child = TableReader(try children.itemInPlace(at: index))
        leaves += try checkTreeNode(child, level: level - 1, fanout: fanout, name)
    }

    return leaves
}

private func checkUInt32Vector(_ reader: borrowing TableReader, count: Int, _ name: String) throws {
    let items = try reader.vector(at: reader.rootOffset(0))
    try expect(items.count == count, name, "the number of items, \(items.count),")

    for index in items.indices {
        let item = TableReader(try items.itemInPlace(at: index))
        let value = try item.uint32(at: item.fieldOffset(0, inTableAt: 0))
        try expect(value == UInt32(index), name, "the uint32 of item \(index)")
    }
}

private func checkStringVector(_ reader: borrowing TableReader, count: Int, _ name: String) throws {
    let items = try reader.vector(at: reader.rootOffset(0))
    try expect(items.count == count, name, "the number of items, \(items.count),")

    for index in items.indices {
        let item = TableReader(try items.itemInPlace(at: index))
        try expect(item.uint32(at: item.fieldOffset(0, inTableAt: 0)) == 1, name, "item \(index)'s uint32")
        try expect(item.string(at: item.fieldOffset(1, inTableAt: 0)) == itemString, name, "item \(index)'s string")
    }
}

/// Throws unless `condition` holds, naming the shape and what it read
func expect(_ condition: Bool, _ name: String, _ read: @autoclosure () -> String) throws {
    guard condition else {
        throw ReadBackError(description: "\(name): \(read()) reads back wrong")
    }
}
