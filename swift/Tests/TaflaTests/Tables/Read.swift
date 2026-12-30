import Tafla

// Reads tables with TableReader as their descriptions set them out, and returns
// the descriptions with the values read in place of theirs, so that they
// equal the descriptions when the bytes hold the described values.
//
// A nested table, from setTable or in a vector, is read in place when it has
// no header and its parent's offset type: a field from its position in its
// parent's bytes, and a vector item from the bytes that
// Vector.itemInPlace(at:) returns, which end where its parent's do. Any other
// is read as a table of its own: a field from its position to the end of its
// parent, since its length isn't written, and a vector item from the bytes
// that Vector.item(at:) returns. An item without a header is read from the
// bytes that Vector.item(at:offsetType:) returns for its offset type, which
// must be those of the two that its offset type chooses. The scalars of structs are read at their
// offsets in the bytes that struct(at:size:) and structArray(at:size:) return.
//
// Every array is read element by element, copied, and in place where its
// span is, and the three must agree. An array of bools is read as bools and
// as its bytes, which must agree too, and a float16 as a Float and as its
// bits, which round back from the Float, or are a NaN of its sign. Every
// vector of strings is read string by string, each from its ends alone, and
// all at once, and the two must agree, failing alike too.
//
// A field described as absent must have the offset 0, from its table's
// start, and isn't read. A table that describes how many fields a reader of
// a later revision knows after its own, its `missing`, reads as the number of
// them that it finds missing, as SPEC.md's Revisions describes.

/// The error of bytes that read without a decode error, but otherwise than
/// their description: a sized table whose header holds another length, a
/// vector of another number of items, a field described as absent whose
/// offset isn't 0, or ways of reading that disagree, which no bytes may cause
struct Mismatch: Error, CustomStringConvertible {
    enum Kind {
        case size
        case itemCount
        case presence
        case disagreement
    }

    let kind: Kind
    let description: String

    init(_ kind: Kind, _ description: String) {
        self.kind = kind
        self.description = description
    }
}

/// Reads a table from its own bytes, as the root or a vector item is read: its
/// header, whose size must be the table's byte length when it's sized, and
/// then its fields. An item of an aligned vector that another follows is
/// given its `padding`, the alignment that the next item starts at: its
/// bytes then end with the fewest bytes that pad its size to a multiple of
/// it, which the size in its header leaves out.
func readTable(_ bytes: RawSpan, _ table: Table, padding alignment: Alignment = .one) throws -> Table {
    let reader = TableReader(bytes, layout: table.layout)

    if table.layout.isSized {
        let size = try reader.size
        let padding = (alignment.bytes - size % alignment.bytes) % alignment.bytes
        guard size == bytes.byteCount - padding else {
            throw Mismatch(.size, "The header holds the size \(size) of \(bytes.byteCount) bytes")
        }
    }

    var read = Table(layout: table.layout, version: nil, fields: [])
    if table.layout.isVersioned {
        read.version = try reader.version
    }

    for (index, field) in table.fields.enumerated() {
        read.fields.append(try readRootField(reader, index, field))
    }
    if table.missing != nil {
        read.missing = try countMissing(reader, table, nestedAt: nil)
    }

    return read
}

/// Reads root field `index` of a table as `field`, without reading the header
func readRootField(_ reader: TableReader, _ index: Int, _ field: Field) throws -> Field {
    let position = try reader.rootOffset(index)
    if field == .absent {
        return try readAbsent(offset: position)
    }

    return try readField(reader, at: position, field)
}

/// Reads a field described as absent, whose offset must be 0
func readAbsent(offset: Int) throws -> Field {
    guard offset == 0 else {
        throw Mismatch(.presence, "A field described as absent has the offset \(offset)")
    }

    return .absent
}

/// Counts the fields after the table's own that it doesn't hold, of the
/// `missing` fields that a reader of a later revision knows there: a field
/// whose offset would end after the table's first value starts, which isn't
/// read, or whose offset is 0, as an absent field's is, and as padding before
/// the first value reads. A table that holds one of them counts fewer than
/// `missing`. The root's offsets follow its header, and those of a table
/// nested at a position count from its own start, where it has no header.
func countMissing(_ reader: TableReader, _ table: Table, nestedAt position: Int?) throws -> Int {
    func offset(_ index: Int) throws -> Int {
        guard let position else {
            return try reader.rootOffset(index)
        }
        return try reader.fieldOffset(index, inTableAt: position) - position
    }

    let headerSize = position == nil ? table.layout.headerSize : 0
    let width = table.layout.offsetSize
    let firstValue = try offset(0)

    var count = 0
    for index in table.fields.count..<table.fields.count + (table.missing ?? 0) {
        if headerSize + (index + 1) * width > firstValue {
            count += 1
        } else if try offset(index) == 0 {
            count += 1
        }
    }

    return count
}

/// Reads the field at `position` of the table that `reader` reads
func readField(_ reader: TableReader, at position: Int, _ field: Field) throws -> Field {
    switch field {
    case .absent: preconditionFailure("A field described as absent is read from its offset")
    case .int8: .int8(try reader.int8(at: position))
    case .uint8: .uint8(try reader.uint8(at: position))
    case .int16: .int16(try reader.int16(at: position))
    case .uint16: .uint16(try reader.uint16(at: position))
    case .int32: .int32(try reader.int32(at: position))
    case .uint32: .uint32(try reader.uint32(at: position))
    case .int64: .int64(try reader.int64(at: position))
    case .uint64: .uint64(try reader.uint64(at: position))
    case .float16: .float16(bits: try readFloat16(reader, at: position))
    case .float32: .float32(try reader.float32(at: position))
    case .float64: .float64(try reader.float64(at: position))
    case .bool: .bool(try reader.uint8(at: position) != 0)
    case .int8Array: .int8Array(try elements(of: reader.int8Array(at: position)))
    case .uint8Array: .uint8Array(try elements(of: reader.uint8Array(at: position)))
    case .int16Array: .int16Array(try elements(of: reader.int16Array(at: position)))
    case .uint16Array: .uint16Array(try elements(of: reader.uint16Array(at: position)))
    case .int32Array: .int32Array(try elements(of: reader.int32Array(at: position)))
    case .uint32Array: .uint32Array(try elements(of: reader.uint32Array(at: position)))
    case .int64Array: .int64Array(try elements(of: reader.int64Array(at: position)))
    case .uint64Array: .uint64Array(try elements(of: reader.uint64Array(at: position)))
    case .float16Array:
        .float16Array(bits: try elements(of: reader.float16Array(at: position)).map(\.bitPattern))
    case .float32Array:
        .float32Array(bits: try elements(of: reader.float32Array(at: position)).map(\.bitPattern))
    case .float64Array:
        .float64Array(bits: try elements(of: reader.float64Array(at: position)).map(\.bitPattern))
    case .boolArray: .boolArray(try readBools(reader, at: position))
    case .string: .string(try reader.string(at: position))
    case .struct(let scalars):
        try readStruct(reader, at: position, scalars.map { $0.scalarType! })
    case .structArray(let types, _):
        try readStructArray(reader, at: position, types)
    case .table(let nested, let alignment):
        .table(
            Nested(from: nested.from, table: try readNested(reader, at: position, nested.table)), alignment: alignment)
    case .vector(let items, let alignment):
        try readVector(reader, at: position, items, alignment: alignment)
    case .stringVector:
        .stringVector(try readStringVector(reader, at: position))
    }
}

/// Reads every string of a vector of strings, and each from its ends alone,
/// which must agree: every string read at once is each string read on its
/// own, and fails where the first string that fails on its own does
func readStringVector(_ reader: TableReader, at position: Int) throws -> [String] {
    let view = try reader.stringVector(at: position)

    var strings: [String] = []
    var firstError: DecodeError?
    for index in view.indices {
        do {
            strings.append(try view[index])
        } catch {
            firstError = firstError ?? error
        }
    }

    switch (Result { () throws(DecodeError) in try Array(view) }, firstError) {
    case (.success(let every), nil):
        guard every.map({ Array($0.utf8) }) == strings.map({ Array($0.utf8) }) else {
            throw Mismatch(.disagreement, "Every string reads otherwise than each string")
        }
    case (.failure(let error), let firstError?):
        guard error == firstError else {
            throw Mismatch(
                .disagreement, "Every string fails with \(error), and the first that fails with \(firstError)")
        }
        throw error
    case (let every, let firstError):
        let each = firstError.map { "fails with \($0)" } ?? "reads"
        throw Mismatch(.disagreement, "Every string reads as \(every), and each string \(each)")
    }

    return strings
}

/// Reads an array element by element, copied, and in place where it can be,
/// which must agree, as bits
func elements<T: ArrayElement>(of view: ArrayView<T>) throws -> [T] {
    let copy = Array(view)
    guard copy.count == view.count else {
        throw Mismatch(.disagreement, "Copied \(copy.count) of \(view.count) elements")
    }

    for index in view.indices where view[index]._taflaBits != copy[index]._taflaBits {
        throw Mismatch(.disagreement, "Element \(index) reads otherwise than it copies")
    }

    if let span = view.span {
        guard span.count == copy.count else {
            throw Mismatch(.disagreement, "A span of \(span.count) of \(copy.count) elements")
        }
        for index in span.indices where span[index]._taflaBits != copy[index]._taflaBits {
            throw Mismatch(.disagreement, "Element \(index) reads otherwise in place")
        }
    }

    return copy
}

/// Reads a float16's bits, which must agree with the `Float` that it reads
/// as: the bits that it rounds back to, or a NaN of their sign
func readFloat16(_ reader: TableReader, at position: Int) throws -> UInt16 {
    let bits = try reader.scalar(at: position, as: Float16Bits.self).bitPattern
    let value = try reader.float16(at: position)

    let agrees =
        bits & 0x7fff > 0x7c00
        ? value.isNaN && (value.sign == .minus) == (bits & 0x8000 != 0)
        : Float16Bits(value).bitPattern == bits
    guard agrees else {
        throw Mismatch(.disagreement, "The float16 \(bits) reads as \(value)")
    }

    return bits
}

/// Reads an array of bools, which must agree with its bytes read in place,
/// true where they aren't 0
func readBools(_ reader: TableReader, at position: Int) throws -> [Bool] {
    let bools = try reader.boolArray(at: position)
    let bytes = try elements(of: reader.uint8Array(at: position))

    guard bools == bytes.map({ $0 != 0 }) else {
        throw Mismatch(.disagreement, "The bools \(bools) read otherwise than their bytes \(bytes)")
    }

    return bools
}

/// Reads a table nested with setTable
func readNested(_ reader: TableReader, at position: Int, _ table: Table) throws -> Table {
    if readsInPlace(table, within: reader) {
        return try readInPlace(reader, at: position, table)
    }

    // A position past the end leaves no bytes, which the first read fails for
    let bytes = reader.bytes
    let start = min(max(position, 0), bytes.byteCount)
    return try readTable(bytes.extracting(start..<bytes.byteCount), table)
}

/// Reads a vector's items, after checking that finding each from its ends
/// in place finds what finding it as a table of its own finds. The items of
/// a vector aligned to `alignment` end with the padding before the next.
func readVector(
    _ reader: TableReader, at position: Int, _ items: [Nested], alignment: Alignment? = nil
) throws -> Field {
    let vector = try reader.vector(at: position)

    var firstError: DecodeError?
    for index in vector.indices {
        let error = try checkItem(vector, index, within: reader)
        firstError = firstError ?? error
    }
    if let firstError {
        throw firstError
    }

    guard vector.count == items.count else {
        throw Mismatch(.itemCount, "A vector of \(vector.count) items, rather than \(items.count)")
    }

    var read: [Nested] = []
    for (index, nested) in items.enumerated() {
        let table: Table
        let layout = nested.table.layout
        if readsInPlace(nested.table, within: reader) {
            // At its start, in a reader of its offset type, which is its
            // parent's
            let item = TableReader(try vector.item(at: index, offsetType: layout.offsetType), layout: layout)
            table = try readInPlace(item, at: 0, nested.table)
        } else if layout == headerless(layout.offsetType) {
            table = try readTable(vector.item(at: index, offsetType: layout.offsetType), nested.table)
        } else {
            // Every item but the last ends with the padding before the next
            let padding = index + 1 < items.count ? alignment ?? .one : .one
            table = try readTable(vector.item(at: index), nested.table, padding: padding)
        }

        read.append(Nested(from: nested.from, table: table))
    }

    return .vector(read, alignment: alignment)
}

/// Checks that item `index` of a vector fails to read in place as it fails
/// to read as a table of its own, or that its bytes in place start where its
/// own do and run on to the end of the reader's, and returns its error. Its
/// bytes by an offset type must be those in place for the vector's own, and
/// its own for every other.
func checkItem(_ vector: Vector, _ index: Int, within reader: TableReader) throws -> DecodeError? {
    let bytes = reader.bytes
    let item: Range<Int>
    do {
        item = bytes.byteOffsets(of: try vector.item(at: index))!
    } catch {
        do {
            _ = try vector.itemInPlace(at: index)
        } catch let inPlaceError {
            guard inPlaceError == error else {
                throw Mismatch(.disagreement, "Item \(index) fails with \(error) and \(inPlaceError) in place")
            }
            for offsetType in OffsetType.allCases where itemError(vector, index, offsetType) != error {
                throw Mismatch(.disagreement, "Item \(index) fails with \(error), but not as \(offsetType)")
            }
            return error
        }
        throw Mismatch(.disagreement, "Item \(index) fails with \(error), but not in place")
    }

    let inPlace = bytes.byteOffsets(of: try vector.itemInPlace(at: index))!
    guard inPlace.lowerBound == item.lowerBound, inPlace.upperBound == bytes.byteCount else {
        throw Mismatch(.disagreement, "Item \(index) lies at \(item), and in place at \(inPlace)")
    }
    for offsetType in OffsetType.allCases {
        let byType = bytes.byteOffsets(of: try vector.item(at: index, offsetType: offsetType))!
        guard byType == (offsetType == reader.layout.offsetType ? inPlace : item) else {
            throw Mismatch(.disagreement, "Item \(index) lies at \(item), and as \(offsetType) at \(byType)")
        }
    }

    return nil
}

/// The error that item `index` of a vector fails with, read as a table of
/// `offsetType`, or `nil` if its bytes are found. A function of its own,
/// since Swift 6.2's compiler crashes on a `catch` with a `where` clause in
/// the loop that calls it.
func itemError(_ vector: Vector, _ index: Int, _ offsetType: OffsetType) -> DecodeError? {
    do {
        _ = try vector.item(at: index, offsetType: offsetType)
        return nil
    } catch {
        return error
    }
}

/// Whether a nested table is read in place: it has no header, and its
/// parent's offset type
func readsInPlace(_ table: Table, within reader: TableReader) -> Bool {
    let layout = table.layout
    return !layout.isSized && !layout.isVersioned && layout.offsetType == reader.layout.offsetType
}

/// Reads the fields of a table nested at `position`, from offsets counted
/// from its start, within its parent's bytes
func readInPlace(_ reader: TableReader, at position: Int, _ table: Table) throws -> Table {
    var read = Table(layout: table.layout, version: nil, fields: [])
    for (index, field) in table.fields.enumerated() {
        let offset = try reader.fieldOffset(index, inTableAt: position)

        // A nested table's offsets count from its own start
        if field == .absent {
            read.fields.append(try readAbsent(offset: offset - position))
        } else {
            read.fields.append(try readField(reader, at: offset, field))
        }
    }
    if table.missing != nil {
        read.missing = try countMissing(reader, table, nestedAt: position)
    }

    return read
}

func readStruct(_ reader: TableReader, at position: Int, _ types: [ScalarType]) throws -> Field {
    let bytes = try reader.struct(at: position, size: structSize(types))
    return .struct(try readScalars(bytes, types))
}

func readStructArray(_ reader: TableReader, at position: Int, _ types: [ScalarType]) throws -> Field {
    let size = structSize(types)
    let bytes = try reader.structArray(at: position, size: size)

    var items: [[Field]] = []
    for start in stride(from: 0, to: bytes.byteCount, by: size) {
        items.append(try readScalars(bytes.extracting(start..<start + size), types))
    }

    return .structArray(types: types, items: items)
}

/// Reads the scalars of a struct of `types` at their offsets in its bytes,
/// which a TableReader reads in any layout
func readScalars(_ bytes: RawSpan, _ types: [ScalarType]) throws -> [Field] {
    let reader = TableReader(bytes)

    var scalars: [Field] = []
    var offset = 0
    for type in types {
        scalars.append(try readScalar(reader, at: offset, type))
        offset += type.size
    }

    return scalars
}

func readScalar(_ reader: TableReader, at position: Int, _ type: ScalarType) throws -> Field {
    switch type {
    case .int8: .int8(try reader.int8(at: position))
    case .uint8: .uint8(try reader.uint8(at: position))
    case .int16: .int16(try reader.int16(at: position))
    case .uint16: .uint16(try reader.uint16(at: position))
    case .int32: .int32(try reader.int32(at: position))
    case .uint32: .uint32(try reader.uint32(at: position))
    case .int64: .int64(try reader.int64(at: position))
    case .uint64: .uint64(try reader.uint64(at: position))
    case .float16: .float16(bits: try readFloat16(reader, at: position))
    case .float32: .float32(try reader.float32(at: position))
    case .float64: .float64(try reader.float64(at: position))
    }
}

/// Calls `body` with the bytes of an array, as a span, which can't outlive
/// the call
func withSpan<R>(of bytes: [UInt8], _ body: (RawSpan) throws -> R) rethrows -> R {
    try bytes.withUnsafeBytes { raw in try body(RawSpan(_unsafeBytes: raw)) }
}

/// Calls `body` with a copy of `bytes` that starts `byteOffset` bytes past a
/// multiple of 8 in a larger buffer of 0xff, so that its arrays are aligned
/// in memory when `byteOffset` is a multiple of 8, and reads past the bytes
/// would find others
func withSpan<R>(of bytes: [UInt8], atByteOffset byteOffset: Int, _ body: (RawSpan) throws -> R) rethrows -> R {
    // UInt64s, which are aligned to 8
    var backing = [UInt64](repeating: .max, count: (byteOffset + bytes.count) / 8 + 2)

    return try backing.withUnsafeMutableBytes { all in
        let within = UnsafeMutableRawBufferPointer(rebasing: all[byteOffset..<byteOffset + bytes.count])
        bytes.withUnsafeBytes { within.copyMemory(from: $0) }
        return try body(RawSpan(_unsafeBytes: UnsafeRawBufferPointer(within)))
    }
}
