/// The fields that a `TableBuilder` records, in the order they're set, as
/// 8-byte words, and the values of those that hold references, such as
/// strings and arrays, apart from them.
///
/// Each field takes one word, its head, which holds its kind and, for most,
/// a count or a scalar's bits: a scalar of up to 4 bytes, a string, an array,
/// a table or a vector recorded in place takes one word, and a scalar of 8
/// bytes two. A table nested from a builder whose layout has a header takes
/// a second word for it. Words are trivially copied, and written with one
/// load each, where a `Field` of 32 bytes was copied and compared whole.
///
/// The first 12 words and 2 values are within the builder, and every one is
/// in an array once there are more, so a small table, nested or not,
/// allocates nothing until it's written.
///
/// A table nested from a builder is followed by the builder's words and its
/// values, each while they're within the builder, which are copied, as
/// copying the builder copies them. Those in an array are shared with the
/// parent instead, both in one value.
struct Records: Sendable {
    var words = Words()
    var values = Values()

    /// Where the next field's records go, which a table recorded in place
    /// that fails removes its records from
    var end: RecordsPosition {
        RecordsPosition(word: words.count, value: values.count)
    }

    /// Records `field` after the others, in a table of `fieldCount` fields,
    /// which the words have room for once they move into an array
    @inline(__always)
    mutating func append(_ field: consuming Field, fieldCount: Int) {
        switch consume field {
        case .scalar(let bits, let size):
            switch size {
            case 1: words.append(Kind.scalar1.word | bits &<< 32, fieldCount: fieldCount)
            case 2: words.append(Kind.scalar2.word | bits &<< 32, fieldCount: fieldCount)
            case 4: words.append(Kind.scalar4.word | bits &<< 32, fieldCount: fieldCount)
            default:
                words.append(Kind.scalar8.word, fieldCount: fieldCount)
                words.append(bits, fieldCount: fieldCount)
            }
        case .array(let elements):
            words.append(Kind.array.head(alignment: elements.alignment, count: elements.count), fieldCount: fieldCount)
            values.append(.array(elements), fieldCount: fieldCount)
        case .string(let value, let utf8Count):
            words.append(Kind.string.head(count: utf8Count), fieldCount: fieldCount)
            values.append(.string(value), fieldCount: fieldCount)
        case .structBytes(let bytes):
            words.append(Kind.structBytes.word, fieldCount: fieldCount)
            values.append(.bytes(bytes), fieldCount: fieldCount)
        case .structArray(let bytes, let count, let alignment):
            words.append(Kind.structArray.head(alignment: alignment, count: count), fieldCount: fieldCount)
            values.append(.bytes(bytes), fieldCount: fieldCount)
        case .tableBytes(let bytes, let alignment):
            words.append(Kind.tableBytes.head(alignment: alignment, count: 0), fieldCount: fieldCount)
            values.append(.bytes(bytes), fieldCount: fieldCount)
        case .table(let header, let alignment):
            appendTable(.table, header, alignment: alignment, fieldCount: fieldCount)
        case .vector(let items):
            words.append(Kind.vector.word, fieldCount: fieldCount)
            values.append(.tables(items), fieldCount: fieldCount)
        case .vectorInPlace(let count, _):
            words.append(Kind.vectorInPlace.head(count: count), fieldCount: fieldCount)
        case .stringVector(let strings, _):
            words.append(Kind.stringVector.word, fieldCount: fieldCount)
            values.append(.strings(strings), fieldCount: fieldCount)
        case .absent:
            words.append(Kind.absent.word, fieldCount: fieldCount)
        }
    }

    /// Records a nested table's head, and its header's length and version in
    /// a second word when its layout has them
    private mutating func appendTable(_ kind: Kind, _ header: TableHeader, alignment: Alignment, fieldCount: Int) {
        let layout = header.layout
        words.append(kind.head(of: header, alignment: alignment), fieldCount: fieldCount)
        if layout.headerSlots > 0 {
            words.append(UInt64(header.length) | UInt64(layout.version ?? 0) &<< 32, fieldCount: fieldCount)
        }
    }

    /// Records a table, or vector of tables, recorded in place, in the word
    /// at `index` that it held while its fields were recorded after it. Its
    /// head is its one word, since it has no header of its own.
    mutating func setHead(of field: Field, at index: Int) {
        switch field {
        case .table(let header, let alignment):
            assert(header.layout.headerSlots == 0, "A table recorded in place has no header")
            words.set(Kind.table.head(of: header, alignment: alignment), at: index)
        case .vectorInPlace(let count, _):
            words.set(Kind.vectorInPlace.head(count: count), at: index)
        default:
            preconditionFailure("Only a table or vector is recorded in place")
        }
    }

    /// Appends the records of a builder nested in the table whose head is at
    /// `head`: its words and its values each follow the head while they're
    /// within the builder, and are otherwise shared, as the array that
    /// holds them, in one value, which the head says. A table of many nested
    /// builders, as a chain of them, then copies their records only while
    /// they're few, allocates no array to share what the builder holds
    /// within itself, and takes one of its parent's values to share both.
    mutating func append(nested records: Records, head: Int, fieldCount: Int) {
        let sharedWords = records.words.spilledWords
        let sharedValues = records.values.spilledValues

        if sharedWords != nil || sharedValues != nil {
            words.set(words[head] | Head.shared, at: head)
            values.append(.shared(words: sharedWords, values: sharedValues), fieldCount: fieldCount)
        }

        if sharedWords == nil {
            words.append(inline: records.words, fieldCount: fieldCount)
        }
        if sharedValues == nil {
            values.append(contentsOf: records.values, fieldCount: fieldCount)
        }
    }

    /// Removes the records from `position` on, of a table recorded in place
    /// that failed
    mutating func removeRecords(from position: RecordsPosition) {
        words.removeWords(from: position.word)
        values.removeValues(from: position.value)
    }
}

/// Where a table recorded in place starts among the records
struct RecordsPosition {
    var word: Int
    var value: Int

    /// The index of the next value, which the fields' heads that have one
    /// take in order, and moves past it
    @inline(__always)
    mutating func nextValue() -> Int {
        let index = value
        value &+= 1
        return index
    }
}

/// The kind of a field's record, in its head word's low byte. The rest of the
/// head holds, from bit 8, the alignment that an array or a nested table
/// needs, and from bit 16 a nested table's offset type and whether its
/// layout is sized or versioned, and from bit 32 a count, a nested table's
/// number of fields, or a scalar's bits. The raw values count from 0 in the
/// cases' order, which `Head.recordKind` relies on.
enum Kind: UInt64 {
    // The scalars of up to 4 bytes come first, so that one comparison finds
    // them, and their size is 1 shifted by the kind
    case scalar1 = 0
    case scalar2 = 1
    case scalar4 = 2
    /// A scalar of 8 bytes, whose bits are in the next word
    case scalar8 = 3
    case absent
    case string
    case array
    case structBytes
    case structArray
    case tableBytes
    /// A table nested from a builder, or recorded in place, whose words and
    /// values follow it, or are shared, as `Head.shared` says
    case table
    case vector
    /// A vector of tables recorded in place, whose items follow it, each a
    /// `table` head followed by its own fields
    case vectorInPlace
    case stringVector

    /// The head of a field of this kind with nothing more to hold
    @inline(__always)
    var word: UInt64 { rawValue }

    /// The head of a field of this kind with a count, which is at most the
    /// table's length, so it fits in 32 bits
    @inline(__always)
    func head(count: Int) -> UInt64 {
        rawValue | UInt64(truncatingIfNeeded: count) &<< 32
    }

    @inline(__always)
    func head(alignment: Alignment, count: Int) -> UInt64 {
        head(count: count) | UInt64(alignment.rawValue) &<< 8
    }

    /// The head of a nested table of `header`, which holds its layout's
    /// offset type and header slots, and its number of fields
    @inline(__always)
    func head(of header: TableHeader, alignment: Alignment) -> UInt64 {
        let layout = header.layout
        let offsetSize = UInt64(layout.offsetSize)
        let sized: UInt64 = layout.isSized ? 1 : 0
        let versioned: UInt64 = layout.isVersioned ? 1 : 0

        return head(alignment: alignment, count: Int(header.fieldCount)) | offsetSize &<< 16 | sized &<< 24
            | versioned &<< 25
    }
}

/// A head word, read back
struct Head {
    let word: UInt64

    @inline(__always)
    var kind: UInt64 { word & 0xff }

    /// The record's kind. Each kind's raw value is its case's index, which
    /// is how Swift stores a case of an enum without payloads, so the byte
    /// converts as it is, without the switch of `Kind(rawValue:)`, which
    /// isn't folded.
    @inline(__always)
    var recordKind: Kind {
        assert(kind <= Kind.stringVector.rawValue, "A record of no kind")
        return unsafeBitCast(UInt8(truncatingIfNeeded: word), to: Kind.self)
    }

    /// The count, number of fields or bits in the word's high half
    @inline(__always)
    var count: Int { Int(truncatingIfNeeded: word &>> 32) }

    @inline(__always)
    var alignment: Alignment {
        Alignment(rawValue: Int(truncatingIfNeeded: (word &>> 8) & 0xff)).unsafelyUnwrapped
    }

    /// A nested table's offset size, 1, 2 or 4
    @inline(__always)
    var offsetSize: Int { Int(truncatingIfNeeded: (word &>> 16) & 0xff) }

    @inline(__always)
    var isSized: Bool { word & (1 &<< 24) != 0 }

    @inline(__always)
    var isVersioned: Bool { word & (1 &<< 25) != 0 }

    /// Whether a nested table's layout has a header, whose length and version
    /// are in the next word
    @inline(__always)
    var hasHeader: Bool { word & (3 &<< 24) != 0 }

    /// The bit of a nested table's head that says it shares its words or
    /// its values, or both, as the next of its parent's values holds them,
    /// rather than all following it
    static let shared: UInt64 = 1 &<< 26

    /// Whether a nested table shares its words or its values
    @inline(__always)
    var isShared: Bool { word & Self.shared != 0 }
}

/// The words that a builder records its fields in: the first `inlineCount`
/// within the builder, and every one in an array once there are more
struct Words: Sendable {
    /// How many words a builder records within itself
    static let inlineCount = 12

    // The words while there are at most `inlineCount`. A tuple of a trivial
    // type is copied as bytes, without its metadata.
    private var inline:
        (
            UInt64, UInt64, UInt64, UInt64, UInt64, UInt64,
            UInt64, UInt64, UInt64, UInt64, UInt64, UInt64
        ) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
    /// Every word once there are more than `inlineCount`, and empty until
    /// then. That it's empty is what says the words are within the builder:
    /// it's never empty once it holds them, but when every word is removed,
    /// and the builder then records within itself again, from its first.
    private var spilled: [UInt64] = []
    private(set) var count = 0

    /// The array that holds every word, or `nil` while they're within the
    /// builder
    var spilledWords: [UInt64]? {
        spilled.isEmpty ? nil : spilled
    }

    /// The word at `index`
    subscript(index: Int) -> UInt64 {
        withWords { words in words[index] }
    }

    /// Appends a word, to the records of a table of `fieldCount` fields,
    /// which the array has room for when the words move into it, so that a
    /// table of many fields allocates it once
    @inline(__always)
    mutating func append(_ word: UInt64, fieldCount: Int) {
        guard spilled.isEmpty else {
            spilled.append(word)
            count &+= 1
            return
        }

        guard count < Self.inlineCount else {
            spill(reserving: fieldCount)
            spilled.append(word)
            count &+= 1
            return
        }

        let index = count
        withUnsafeMutableBytes(of: &inline) { words in
            words.storeBytes(of: word, toByteOffset: index &* 8, as: UInt64.self)
        }
        // There are never as many words as an Int counts
        count &+= 1
    }

    /// Appends the words of a nested builder, which are within it: as
    /// bytes, while they fit within this builder too
    mutating func append(inline words: Words, fieldCount: Int) {
        let start = count
        let end = start &+ words.count
        guard spilled.isEmpty && end <= Self.inlineCount else {
            words.withWords { nested in
                for index in 0..<words.count {
                    append(nested[index], fieldCount: fieldCount)
                }
            }
            return
        }

        withUnsafeMutableBytes(of: &inline) { inline in
            withUnsafeBytes(of: words.inline) { nested in
                let bytes = UnsafeRawBufferPointer(rebasing: nested.prefix(words.count &* 8))
                (inline.baseAddress.unsafelyUnwrapped + start &* 8).copyMemory(
                    from: bytes.baseAddress.unsafelyUnwrapped,
                    byteCount: bytes.count
                )
            }
        }
        count = end
    }

    /// Replaces the word at `index`
    mutating func set(_ word: UInt64, at index: Int) {
        guard spilled.isEmpty else {
            spilled[index] = word
            return
        }

        precondition(index >= 0 && index < count, "A word past the builder's")
        withUnsafeMutableBytes(of: &inline) { words in
            words.storeBytes(of: word, toByteOffset: index &* 8, as: UInt64.self)
        }
    }

    /// Removes the words from `index` on
    mutating func removeWords(from index: Int) {
        if !spilled.isEmpty {
            spilled.removeSubrange(index...)
        }
        count = index
    }

    /// Makes room for `count` words at once, in the array when there are
    /// more than fit within the builder
    mutating func reserveCapacity(_ count: Int) {
        guard count > Self.inlineCount else {
            return
        }

        if spilled.isEmpty {
            spill(reserving: count)
        } else {
            spilled.reserveCapacity(count)
        }
    }

    /// Calls `body` with the words, from the first, contiguous
    func withWords<Result>(_ body: (UnsafePointer<UInt64>) -> Result) -> Result {
        guard spilled.isEmpty else {
            return spilled.withUnsafeBufferPointer { words in body(words.baseAddress.unsafelyUnwrapped) }
        }

        // A copy of 96 bytes, as the builder isn't mutable here
        var inline = inline
        return withUnsafeBytes(of: &inline) { words in
            body(words.baseAddress.unsafelyUnwrapped.assumingMemoryBound(to: UInt64.self))
        }
    }

    /// Moves the words within the builder into the array, which then holds
    /// every word, with room for at least `capacity`, and grows as an array
    /// does
    @inline(never)
    private mutating func spill(reserving capacity: Int) {
        var words: [UInt64] = []
        words.reserveCapacity(Swift.max(capacity, count &+ 1, 2 * Self.inlineCount))
        withUnsafeBytes(of: &inline) { inline in
            words.append(contentsOf: inline.bindMemory(to: UInt64.self).prefix(count))
        }
        spilled = words
    }
}

/// The value of a field that holds references, which is kept apart from its
/// words
enum Value: Sendable {
    /// What a slot of `Values` without a value holds, which holds nothing to
    /// release
    case unset
    case array(Elements)
    case string(String)
    /// A struct's, array of structs' or nested table's bytes
    case bytes([UInt8])
    /// A nested builder's words and values, those that its parent shares
    /// rather than copies: each array that's `nil` follows the nested
    /// table's head in its parent's
    case shared(words: [UInt64]?, values: [Value]?)
    case tables([NestedTable])
    case strings([String])

    var isUnset: Bool {
        if case .unset = self {
            return true
        }
        return false
    }
}

/// The values of a builder's fields that hold references: the first two
/// within the builder, and every one in an array once there are more
struct Values: Sendable {
    // The values while there are at most two, and `Value.unset` past them,
    // and in each once they're in `spilled`. They're properties rather than
    // a tuple, which Swift copies through its metadata.
    private var first = Value.unset
    private var second = Value.unset
    /// Every value once there are more than two, and empty until then. That
    /// it's empty is what says the values are within the builder: it's never
    /// empty once it holds them, but when every value is removed, and the
    /// builder then records within itself again, in slots that moving the
    /// values out left unset.
    private var spilled: [Value] = []
    private(set) var count = 0

    init() {}

    /// The values of a nested builder that its parent shares
    init(sharing values: [Value]) {
        spilled = values
        count = values.count
    }

    /// The array that holds every value, or `nil` while they're within the
    /// builder
    var spilledValues: [Value]? {
        spilled.isEmpty ? nil : spilled
    }

    /// Calls `body` with the value at `index`, in place: copying the `Value`,
    /// as a subscript or a function that returns its payload does, switches
    /// on its case to retain what it holds, and its release switches again,
    /// where a payload that `body` borrows is neither retained nor released
    @inline(__always)
    func withValue<Result>(at index: Int, _ body: (Value) -> Result) -> Result {
        if !spilled.isEmpty {
            return spilled.withUnsafeBufferPointer { values in body(values[index]) }
        }
        if index == 0 {
            return body(first)
        }
        precondition(index == 1, "A value past the builder's")
        return body(second)
    }

    /// The value at `index`, as `project` returns it, for those that a
    /// table writes once, rather than once for each field
    func value<T>(at index: Int, as project: (Value) -> T?) -> T {
        guard let projected = withValue(at: index, project) else {
            preconditionFailure("A field's value of another kind than its record's")
        }
        return projected
    }

    func shared(at index: Int) -> (words: [UInt64]?, values: [Value]?) {
        value(at: index) { value in
            if case .shared(let words, let values) = value { (words, values) } else { nil }
        }
    }

    func tables(at index: Int) -> [NestedTable] {
        value(at: index) { value in
            if case .tables(let tables) = value { tables } else { nil }
        }
    }

    func strings(at index: Int) -> [String] {
        value(at: index) { value in
            if case .strings(let strings) = value { strings } else { nil }
        }
    }

    /// Appends a value, to the records of a table of `fieldCount` fields,
    /// which the array has room for when the values move into it, so that a
    /// table of many strings or arrays allocates it once
    @inline(__always)
    mutating func append(_ value: consuming Value, fieldCount: Int) {
        guard spilled.isEmpty else {
            spilled.append(value)
            count &+= 1
            return
        }

        switch count {
        case 0: Self.fill(&first, with: value)
        case 1: Self.fill(&second, with: value)
        default: spill(appending: value, reserving: fieldCount)
        }
        count &+= 1
    }

    /// Appends the values of a nested builder, to the records of a table of
    /// `fieldCount` fields
    mutating func append(contentsOf values: Values, fieldCount: Int) {
        guard values.spilled.isEmpty else {
            for value in values.spilled {
                append(value, fieldCount: fieldCount)
            }
            return
        }

        if values.count > 0 { append(values.first, fieldCount: fieldCount) }
        if values.count > 1 { append(values.second, fieldCount: fieldCount) }
    }

    /// Puts `value` in a slot past the values, which holds `Value.unset`.
    /// The slot is initialized rather than assigned, since an assignment
    /// destroys the slot's value first, with a call that switches on its
    /// case for a reference to release, and `Value.unset` holds none.
    @inline(__always)
    private static func fill(_ slot: inout Value, with value: Value) {
        assert(slot.isUnset, "A value put in a slot that holds one would leak it")

        withUnsafeMutablePointer(to: &slot) { slot in
            slot.initialize(to: value)
        }
    }

    /// Moves the values within the builder into the array, and appends
    /// `value`
    @inline(never)
    private mutating func spill(appending value: Value, reserving capacity: Int) {
        var values: [Value] = []
        values.reserveCapacity(Swift.max(capacity, 8))
        // Moved rather than copied, which would retain what each holds, and
        // release it as the slot is cleared
        var moved = Value.unset
        swap(&moved, &first)
        values.append(moved)
        moved = .unset
        swap(&moved, &second)
        values.append(moved)
        values.append(value)
        spilled = values
    }

    /// Removes the values from `index` on
    mutating func removeValues(from index: Int) {
        if !spilled.isEmpty {
            spilled.removeSubrange(index...)
        } else {
            if index <= 0 { first = .unset }
            if index <= 1 { second = .unset }
        }
        count = index
    }
}

/// What a builder writes of a table besides its fields: its layout, the
/// length and version in its header, and an offset for each field
struct TableHeader: Sendable {
    /// The layout that the table is written in
    let layout: TableLayout
    /// The number of fields that the table holds, which its header's length
    /// holds too, and fits in its offsets
    let fieldCount: UInt32
    /// The byte length of the header and the offsets
    let headerLength: UInt32
    /// The table's length so far, which is where the next field goes
    var length: UInt32
}
