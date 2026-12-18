/// Thrown when bytes can't be read as the table, array, string, struct,
/// vector or value that a read expects.
///
/// Every read checks its range against the bytes it was given before it
/// returns, so truncated or corrupted bytes throw this rather than return
/// values from outside them. Strings must also be valid UTF-8.
///
/// Checks can't tell a value that was corrupted within range from a real one,
/// such as an offset that points at another field. Formats that need that
/// guarantee can add a checksum.
///
/// Later versions may add cases, so a `switch` over them should have a
/// `default`.
public enum DecodeError: Error, Hashable, Sendable, CustomStringConvertible {
    /// The read of `byteLength` bytes at `position` would leave the
    /// `available` bytes. An offset or length that an `Int` can't hold, on a
    /// 32-bit host, fails so too, as a read of that many bytes at its slot.
    case outOfRange(position: Int, byteLength: UInt64, available: Int)
    /// The string at `position` isn't valid UTF-8
    case invalidUTF8(position: Int)
    /// The vector item at `start` ends before it starts, at `end`. An item
    /// starts where the item before it ends, and the first after the ends.
    case itemEndsBeforeStart(start: Int, end: Int)
    /// The header carries format `version`, which the reader can't read,
    /// since it reads version `supported`. `TableReader` doesn't compare
    /// versions: a reader throws this when ``TableReader/version`` isn't its
    /// own.
    case unsupportedVersion(version: UInt32, supported: UInt32)
    /// The header carries format `version`, which the reader can't read,
    /// since it reads the versions `supported`: a reader of a format whose
    /// later versions append fields, which reads the tables of its earlier
    /// versions too. `TableReader` doesn't compare versions: such a reader,
    /// as tafla-gen generates for a message with a `since` attribute, throws
    /// this when ``TableReader/version`` isn't one of them.
    case versionOutsideRange(version: UInt32, supported: ClosedRange<UInt32>)

    public var description: String {
        switch self {
        case .outOfRange(let position, let byteLength, let available):
            "Read exceeds the supplied buffer: \(byteLength) bytes at \(position) of \(available)"
        case .invalidUTF8(let position):
            "The string at \(position) isn't valid UTF-8"
        case .itemEndsBeforeStart(let start, let end):
            "The vector item at \(start) ends before it starts, at \(end)"
        case .unsupportedVersion(let version, let supported):
            "Unsupported format version \(version); the reader reads version \(supported)"
        case .versionOutsideRange(let version, let supported):
            "Unsupported format version \(version); the reader reads versions \(supported.lowerBound) to "
                + "\(supported.upperBound)"
        }
    }
}

// Readers throw their errors through these functions, which are never
// inlined, so that the code that builds and throws an error stays out of the
// readers that are inlined into their callers. Each throw inlined takes about
// 22 instructions: the error built on the stack, a check of the OS's version,
// and calls for `DecodeError`'s witness table and `swift_willThrowTypedImpl`.
extension DecodeError {
    /// Throws ``outOfRange(position:byteLength:available:)``
    @usableFromInline
    @inline(never)
    static func throwOutOfRange(position: Int, byteLength: UInt64, available: Int) throws(DecodeError) -> Never {
        throw .outOfRange(position: position, byteLength: byteLength, available: available)
    }

    /// Throws ``outOfRange(position:byteLength:available:)`` for a
    /// `byteLength` that isn't negative
    @usableFromInline
    @inline(never)
    static func throwOutOfRange(position: Int, byteLength: Int, available: Int) throws(DecodeError) -> Never {
        throw .outOfRange(position: position, byteLength: UInt64(byteLength), available: available)
    }

    /// Throws ``invalidUTF8(position:)``
    @usableFromInline
    @inline(never)
    static func throwInvalidUTF8(position: Int) throws(DecodeError) -> Never {
        throw .invalidUTF8(position: position)
    }
}

/// Thrown when a `TableBuilder`, or a `TableSizer` and its `TableWriter`,
/// can't write a table, whatever the values' bytes. A setter that throws
/// leaves the builder as it was.
///
/// Later versions may add cases, so a `switch` over them should have a
/// `default`.
public enum BuildError: Error, Hashable, Sendable, CustomStringConvertible {
    /// The version doesn't fit in the layout's header slots
    case versionTooLarge(version: UInt32, offsetType: OffsetType)
    /// The header of `fields` offsets alone is longer than the layout's
    /// offsets address
    case headerTooLong(fields: Int, offsetType: OffsetType)
    /// A field was set on a table that already holds its `fields` fields
    case tooManyFields(fields: Int)
    /// The table's length at the field at `index` is `length` bytes, longer
    /// than the layout's offsets address, or than an `Int` holds.
    /// `TableBuilder` names the field that makes the table too long, with the
    /// length after it, and `TableSizer`, which checks the length once, the
    /// root's last field, with the length of all its fields.
    case tooLong(index: Int, length: UInt64, offsetType: OffsetType)
    /// The table was written, or nested, with `set` of its `fields` fields
    /// set
    case incomplete(set: Int, fields: Int)
    /// The `length` bytes of an array of structs aren't a whole number of
    /// `size`-byte structs, or `size` isn't positive
    case notWholeStructs(length: Int, size: Int)
    /// A `TableWriter`'s fields differ from those that its `TableSizer`
    /// added: they wrote `written` of the table's `length` bytes
    case notAsSized(written: Int, length: Int)
    /// Recording the table in place would make `depth` tables recorded one
    /// within another, the builder's own included, more than
    /// ``TableBuilder/maxDepth``
    case tooDeep(depth: Int)

    public var description: String {
        switch self {
        case .versionTooLarge(let version, let offsetType):
            "Version \(version) doesn't fit in a \(offsetType) slot"
        case .headerTooLong(let fields, let offsetType):
            "A header of \(fields) fields doesn't fit in \(offsetType) offsets"
        case .tooManyFields(let fields):
            "Can't add field \(fields + 1) to a table of \(fields)"
        case .tooLong(let index, let length, let offsetType):
            "The table's length at field \(index + 1) is \(length) bytes, too long for \(offsetType) offsets"
        case .incomplete(let set, let fields):
            "Only \(set) of the table's \(fields) fields were set"
        case .notWholeStructs(_, let size) where size <= 0:
            "A struct can't be \(size) bytes"
        case .notWholeStructs(let length, let size):
            "\(length) bytes aren't a whole number of \(size)-byte structs"
        case .notAsSized(let written, let length):
            "The fields wrote \(written) of the table's \(length) bytes"
        case .tooDeep(let depth):
            "\(depth) tables recorded in place one within another are more than the \(TableBuilder.maxDepth) that a builder records"
        }
    }
}
