import Tafla

/// Reads the string of a table's second field, with `TableReader` alone.
func readString(_ bytes: [UInt8]) throws -> String {
    let reader = TableReader(bytes.span.bytes)

    return try reader.string(at: reader.rootOffset(1))
}

// An empty table, whose reads fail with a decode error: the check only links
// the app
print((try? readString([])) ?? "")
