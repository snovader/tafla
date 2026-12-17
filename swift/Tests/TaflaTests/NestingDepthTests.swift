import Foundation
import Tafla
import Testing

#if canImport(Darwin)
    import Darwin
#elseif canImport(Glibc)
    import Glibc
#elseif canImport(Musl)
    import Musl
#endif

// A builder writes a table, and releases its nested builders, by recursion,
// and records tables in place by the recursion of their closures. So it
// writes a nested builder too deep to recurse into as its bytes when it's
// set, and rejects a table recorded in place past `TableBuilder.maxDepth`,
// rather than overflow the stack. Each test nests tables on a thread of
// 512 KiB, a secondary thread's stack on Apple platforms, in an exit test,
// so that a table that overflows the stack fails the test rather than
// stopping the run. AddressSanitizer's frames take several times the stack,
// and on macOS, its runtime stops an exit test's process, which it isn't
// loaded into first, so under it, the tests run in this process on a stack of
// 8 MiB.

@Suite("Nesting depth")
struct NestingDepthTests {
    // Builders nested past the depth at which they're written as their bytes
    // write what nesting each table's bytes in its parent writes, and
    // releasing them doesn't overflow the stack either
    @Test(arguments: [false, true])
    func nestedBuildersAreWrittenAtAnyDepth(vector: Bool) async {
        if addressSanitized {
            checkNestedBuilders(vector: vector)
        } else {
            await #expect(processExitsWith: .success, "vector: \(vector)") { [vector] in
                checkNestedBuilders(vector: vector)
            }
        }
    }

    // A table recorded in place one level too deep fails before its closure
    // runs, so the closures, which recurse, go no deeper either
    @Test(arguments: [false, true])
    func tablesRecordedInPlaceAreRejectedPastTheLimit(vector: Bool) async {
        if addressSanitized {
            checkRejectsRecordingInPlace(vector: vector)
        } else {
            await #expect(processExitsWith: .success, "vector: \(vector)") { [vector] in
                checkRejectsRecordingInPlace(vector: vector)
            }
        }
    }

    // A builder nested in the innermost of the tables recorded in place to
    // the limit, or in another builder, is written as its bytes when it's too
    // deep, which a table of bytes nests at any depth
    @Test(arguments: [false, true])
    func buildersNestedInTablesRecordedInPlaceAreWrittenAtAnyDepth(vector: Bool) async {
        if addressSanitized {
            checkBuildersInPlace(vector: vector)
        } else {
            await #expect(processExitsWith: .success, "vector: \(vector)") { [vector] in
                checkBuildersInPlace(vector: vector)
            }
        }
    }
}

private func checkNestedBuilders(vector: Bool) {
    for depth in [TableBuilder.maxDepth, TableBuilder.maxDepth + 1, 2_000] {
        let bytes = onSmallStack { try? chain(depth: depth, vector: vector).bytes() }

        #expect(bytes == (try? nestBytes(depth: depth, vector: vector)), "depth \(depth)")
        if !vector {
            #expect((try? readChain(bytes ?? [], depth: depth)) == depth)
        }
    }

    let depth = TableBuilder.maxDepth
    #expect(
        onSmallStack { try? recordInPlace(depth: depth, vector: vector).bytes() }
            == onSmallStack { try? chain(depth: depth, vector: vector).bytes() })
}

private func checkRejectsRecordingInPlace(vector: Bool) {
    let result = onSmallStack { () -> Result<TableBuilder, BuildError> in
        Result { () throws(BuildError) in try recordInPlace(depth: 100_000, vector: vector) }
    }

    #expect(throws: BuildError.tooDeep(depth: TableBuilder.maxDepth + 1)) { try result.get() }
}

private func checkBuildersInPlace(vector: Bool) {
    for depth in [1, TableBuilder.maxDepth, 200] {
        let written = onSmallStack { () -> (builder: [UInt8]?, bytes: [UInt8]?) in
            guard let innermost = try? chain(depth: depth, vector: true),
                let innermostBytes = try? innermost.bytes()
            else { return (nil, nil) }

            return (
                try? recordInPlace(depth: TableBuilder.maxDepth, vector: vector, innermost: .builder(innermost))
                    .bytes(),
                try? recordInPlace(depth: TableBuilder.maxDepth, vector: vector, innermost: .bytes(innermostBytes))
                    .bytes()
            )
        }

        #expect(written.builder != nil, "depth \(depth)")
        #expect(written.builder == written.bytes, "depth \(depth)")
    }

    let nested = onSmallStack { () -> (builder: [UInt8]?, bytes: [UInt8]?) in
        guard let table = try? recordInPlace(depth: TableBuilder.maxDepth, vector: vector),
            let tableBytes = try? table.bytes()
        else { return (nil, nil) }

        return (try? nest(.builder(table)), try? nest(.bytes(tableBytes)))
    }
    #expect(nested.builder != nil)
    #expect(nested.builder == nested.bytes)
}

/// Whether AddressSanitizer is linked in
private let addressSanitized: Bool = {
    // RTLD_DEFAULT, every image loaded, which Swift doesn't import
    #if canImport(Darwin)
        let loaded = UnsafeMutableRawPointer(bitPattern: -2)
    #else
        let loaded: UnsafeMutableRawPointer? = nil
    #endif
    return dlsym(loaded, "__asan_init") != nil
}()

/// Runs `body` on a thread of a 512 KiB stack, the size of a secondary
/// thread's on Apple platforms, or of 8 MiB under AddressSanitizer, and
/// returns its result
private func onSmallStack<Value: Sendable>(_ body: @escaping @Sendable () -> Value) -> Value {
    nonisolated(unsafe) var result: Value?
    let done = DispatchSemaphore(value: 0)

    let thread = Thread {
        result = body()
        done.signal()
    }
    thread.stackSize = addressSanitized ? 8 << 20 : 512 << 10
    thread.start()

    done.wait()
    return result!
}

/// A table of 2 fields: `depth` as a `uint8`, and then the table that it
/// nests, of `depth - 1`, in a vector of one item if `vector`, or an absent
/// field in the innermost, of depth 1
private func chain(depth: Int, vector: Bool) throws(BuildError) -> TableBuilder {
    var table = try TableBuilder(fields: 2)
    try table.setUInt8(1)
    try table.setAbsent()

    for level in stride(from: 2, through: depth, by: 1) {
        var parent = try TableBuilder(fields: 2)
        try parent.setUInt8(UInt8(truncatingIfNeeded: level))
        if vector {
            try parent.setVector([.builder(table)])
        } else {
            try parent.setTable(.builder(table))
        }
        table = parent
    }
    return table
}

/// The bytes of `chain(depth:vector:)`, which nests each table as the bytes
/// that its builder wrote
private func nestBytes(depth: Int, vector: Bool) throws(BuildError) -> [UInt8] {
    var table = try TableBuilder(fields: 2)
    try table.setUInt8(1)
    try table.setAbsent()
    var bytes = try table.bytes()

    for level in stride(from: 2, through: depth, by: 1) {
        var parent = try TableBuilder(fields: 2)
        try parent.setUInt8(UInt8(truncatingIfNeeded: level))
        if vector {
            try parent.setVector([.bytes(bytes)])
        } else {
            // A builder of no arrays pads its table to 1 byte
            try parent.setTable(.bytes(bytes), alignment: .one)
        }
        bytes = try parent.bytes()
    }
    return bytes
}

/// A table of `depth` tables recorded in place, one within another, as
/// `chain(depth:vector:)` builds them, in vectors of one item if `vector`,
/// with `innermost` nested in the innermost if it's given
private func recordInPlace(
    depth: Int,
    vector: Bool,
    innermost: NestedTable? = nil
) throws(BuildError) -> TableBuilder {
    var builder = try TableBuilder(fields: 2)
    try builder.setUInt8(UInt8(truncatingIfNeeded: depth))

    if depth == 1 {
        if let innermost {
            try builder.setTable(innermost, alignment: .four)
        } else {
            try builder.setAbsent()
        }
    } else if vector {
        try builder.setVector(count: 1, fields: 2) { _, item throws(BuildError) in
            try fill(&item, depth: depth - 1, vector: true, innermost: innermost)
        }
    } else {
        try builder.setTable(fields: 2) { table throws(BuildError) in
            try fill(&table, depth: depth - 1, vector: false, innermost: innermost)
        }
    }
    return builder
}

private func fill(
    _ table: inout TableBuilder.Item,
    depth: Int,
    vector: Bool,
    innermost: NestedTable?
) throws(BuildError) {
    try table.setUInt8(UInt8(truncatingIfNeeded: depth))

    if depth == 1 {
        if let innermost {
            try table.setTable(innermost, alignment: .four)
        } else {
            try table.setAbsent()
        }
    } else if vector {
        try table.setVector(count: 1, fields: 2) { _, item throws(BuildError) in
            try fill(&item, depth: depth - 1, vector: true, innermost: innermost)
        }
    } else {
        try table.setTable(fields: 2) { nested throws(BuildError) in
            try fill(&nested, depth: depth - 1, vector: false, innermost: innermost)
        }
    }
}

/// The bytes of a table of 1 field that nests `table`
private func nest(_ table: NestedTable) throws(BuildError) -> [UInt8] {
    var parent = try TableBuilder(fields: 1)
    try parent.setTable(table, alignment: .four)
    return try parent.bytes()
}

/// The number of tables of a chain that `chain(depth:vector:)` builds, read
/// down to the innermost, whose `uint8` fields must count down from `depth`
private func readChain(_ bytes: [UInt8], depth: Int) throws -> Int {
    try bytes.withUnsafeBytes { memory in
        let reader = TableReader(RawSpan(_unsafeBytes: memory))
        #expect(try reader.uint8(at: reader.rootOffset(0)) == UInt8(truncatingIfNeeded: depth))

        var table = try reader.rootOffset(1)
        var tables = 1
        while table != 0 {
            let field = try reader.uint8(at: reader.fieldOffset(0, inTableAt: table))
            #expect(field == UInt8(truncatingIfNeeded: depth - tables))
            let next = try reader.fieldOffset(1, inTableAt: table)
            table = next == table ? 0 : next
            tables += 1
        }
        return tables
    }
}
