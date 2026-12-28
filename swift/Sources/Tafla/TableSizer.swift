/// Counts the bytes of a table, so that a ``TableWriter`` can write it into
/// bytes of exactly that length.
///
/// It's for code that knows a table's fields before it writes them, such as
/// the code that tafla-gen generates, which writes tables without recording
/// their fields as ``TableBuilder`` does.
///
/// The fields are added in order, each with its type's method, which takes
/// what decides its length: nothing for a scalar, the count of an array, the
/// string itself. A nested table is added with ``addTable(alignment:)``, and
/// a vector with ``addVector(count:)``, and the fields of each such table
/// then follow between ``startTable(fields:)`` and ``endTable(_:)``, or
/// ``startTable(fields:offsetType:)`` for a table with an offset type of its
/// own. Where the tables have a fixed size, ``addVector(count:tableSize:)``
/// counts them too.
/// The sizer pads arrays and nested tables as `TableBuilder` does, so a writer
/// that takes the same fields in the same order writes each where the sizer
/// counted it. A field left out, which `TableWriter.setAbsent(_:)` writes,
/// isn't added: it takes no bytes but its offset, which the table's number
/// of fields counts.
///
/// Adding a field doesn't throw: ``byteLength`` and ``bytes(_:)`` throw the
/// error of a table too long for its layout's offset type, of a nested table
/// too long for an offset type of its own, or of an array of 0-byte structs,
/// as `TableBuilder`'s setter of the field would have.
///
/// Its methods are always inlined, as `TableWriter`'s setters are, so that
/// the lengths of a constant layout's fields fold where they're added: the
/// compiler otherwise left each a call per field, or per nested table.
///
/// ```swift
/// var sizer = try TableSizer(fields: 2)
/// sizer.addFloat64()
/// sizer.addString("Europe/Stockholm")
///
/// let bytes = try sizer.bytes { writer in
///     writer.setFloat64(0, 59.3293)
///     writer.setString(1, "Europe/Stockholm")
/// }
/// ```
public struct TableSizer: Sendable {
    /// The layout that the table is written in, which its readers must use
    public let layout: TableLayout
    /// The offset type of the table being sized: the layout's, until
    /// ``startTable(fields:offsetType:)`` starts a table of its own. It
    /// follows the layout, whose alignment leaves it room, so that the fields
    /// after it lie where they did without it.
    @usableFromInline
    var offsetType: OffsetType
    /// The number of the root's fields
    @usableFromInline
    let fieldCount: Int
    /// The longest table that the offset type addresses, and an `Int` holds
    @usableFromInline
    let maxLength: UInt64
    /// The table's length so far, which is where the next field goes. It's
    /// counted in a `UInt64`, which saturates far past the longest table,
    /// so that a 32-bit host counts lengths past its `Int` too.
    @usableFromInline
    var position: UInt64
    /// The start of the table being sized, which arrays are aligned from: 0
    /// for the root, and past its header for the tables nested in it
    @usableFromInline
    var table: UInt64 = 0
    /// The first error of a nested table too long for an offset type of its
    /// own, or of an array of structs that aren't positive in size
    @usableFromInline
    var failure: BuildError?

    /// Starts sizing a table of `fields` fields, which mustn't be negative, in
    /// `layout`, which its readers must use too, and whose version its writer
    /// writes in the header when it has one. A nested table has the layout's
    /// offset type, unless ``startTable(fields:offsetType:)`` gives it one of
    /// its own.
    ///
    /// Throws ``BuildError/versionTooLarge(version:offsetType:)`` if the
    /// layout's version doesn't fit in its offset type, or
    /// ``BuildError/headerTooLong(fields:offsetType:)`` if the header alone is
    /// too long for it.
    ///
    /// It's inlined, so that a sizer of a constant layout and number of fields,
    /// as tafla-gen's code creates, starts from a constant, and the lengths
    /// and checks of the fields added to it fold.
    @inlinable
    public init(fields: Int, layout: TableLayout = .default) throws(BuildError) {
        precondition(fields >= 0, "A table can't hold \(fields) fields")

        try layout.checkVersion()
        let headerLength = try layout.headerLength(fields: fields)

        self.layout = layout
        self.offsetType = layout.offsetType
        self.fieldCount = fields
        self.maxLength = min(UInt64(layout.offsetType.maxValue), UInt64(Int.max))
        self.position = UInt64(headerLength)
    }

    /// The byte length of the table, with every field added.
    ///
    /// Throws ``BuildError/tooLong(index:length:offsetType:)`` if the table
    /// is too long for its layout's offset type: longer than 255 bytes,
    /// 64 KiB or 4 GiB, or than an `Int` on a 32-bit host. Since the sizer
    /// checks the length once, with every field added, it names the root's
    /// last field and the length that all the fields make the table, rather
    /// than the field that made it too long, which `TableBuilder`'s setters
    /// name, as Java's and C#'s sizers do.
    /// Throws the same error, first, for a nested table that's too long for
    /// an offset type of its own, as ``endTable(_:)-(SizerOffsetTypeParent)``
    /// describes, or ``BuildError/notWholeStructs(length:size:)`` if an array
    /// of 0-byte structs was added, whichever came first, whether or not the
    /// table is too long.
    @inlinable
    public var byteLength: Int {
        get throws(BuildError) {
            if let failure {
                try BuildError.throwing(failure)
            }
            guard position <= maxLength else {
                try BuildError.throwTooLong(
                    index: max(fieldCount &- 1, 0),
                    length: position,
                    offsetType: layout.offsetType
                )
            }

            return Int(position)
        }
    }

    /// Writes the table into new bytes of its length, with `write`, which
    /// sets its fields on the writer that it's given, in the order that they
    /// were added, as ``TableWriter`` describes.
    ///
    /// The writer writes into the bytes that it returns, rather than into
    /// bytes of its own that it copies, so it lives only while `write` runs,
    /// and can't be copied.
    ///
    /// Throws the errors of ``byteLength`` before it allocates the bytes, or,
    /// after `write`, ``BuildError/notAsSized(written:length:)`` if the
    /// fields didn't fill the table, as when they differ from those that the
    /// sizer added, or ``BuildError/notWholeStructs(length:size:)`` if an
    /// array of structs was given bytes that aren't whole structs.
    ///
    /// It's always inlined, so that the writer's layout is the sizer's
    /// constant, rather than loaded from a sizer passed to a specialization of
    /// it, which then switches on the offset type at every slot.
    @inlinable
    @inline(__always)
    public func bytes(_ write: (inout TableWriter) -> Void) throws(BuildError) -> [UInt8] {
        let length = try byteLength
        var failure: BuildError?

        // Bytes that the writer writes every one of, unless it fails, when
        // they're thrown away
        var bytes = [UInt8](unwrittenCount: length)
        bytes.withUnsafeMutableBytes { memory in
            var writer = TableWriter(bytes: memory, fields: fieldCount, layout: layout)
            write(&writer)

            // A writer can only be exchanged for another of the same type,
            // which writes into the bytes of another table
            precondition(writer.output.base == memory.baseAddress, "The writer was exchanged")

            failure = writer.failure(length: length)
        }

        if let failure {
            try BuildError.throwing(failure)
        }
        return bytes
    }

    /// Starts the fields of a nested table or vector item of `fields`
    /// fields, after its parent's ``addTable(alignment:)`` or
    /// ``addVector(count:)``.
    @inlinable
    @inline(__always)
    public mutating func startTable(fields: Int) -> SizerParent {
        let parent = SizerParent(table: table)
        table = position
        position = saturating(position, plus: length(of: fields, size: offsetType.size))

        return parent
    }

    /// Starts the fields of a nested table or vector item with an offset
    /// type of its own, `offsetType`, as ``startTable(fields:)`` starts one
    /// with its parent's. Its offsets, and the counts and item ends of the
    /// fields added to it, are counted in that type, until the
    /// ``endTable(_:)-(SizerOffsetTypeParent)`` that takes what this returns,
    /// which checks the table's length against the type.
    @inlinable
    @inline(__always)
    public mutating func startTable(fields: Int, offsetType: OffsetType) -> SizerOffsetTypeParent {
        let parentOffsetType = self.offsetType
        self.offsetType = offsetType

        return SizerOffsetTypeParent(parent: startTable(fields: fields), offsetType: parentOffsetType, fields: fields)
    }

    /// Ends the fields of the table that ``startTable(fields:)`` started. It
    /// has its parent's offset type, so it fits whenever its parent does.
    @inlinable
    @inline(__always)
    public mutating func endTable(_ parent: SizerParent) {
        table = parent.table
    }

    /// Ends the fields of the table that
    /// ``startTable(fields:offsetType:)`` started, and goes back to its
    /// parent's offset type.
    ///
    /// ``byteLength`` and ``bytes(_:)`` then throw
    /// ``BuildError/tooLong(index:length:offsetType:)`` if the table is
    /// longer than its own offset type addresses, 255 bytes, 64 KiB or
    /// 4 GiB, whether or not its parent is too long for its own. The error
    /// names the nested table's last field, its length and its offset type,
    /// and the first such table when there are several.
    @inlinable
    @inline(__always)
    public mutating func endTable(_ parent: SizerOffsetTypeParent) {
        // Every offset type is checked alike, uint32 too, whose table the
        // root's length would also catch: leaving its check out made the
        // generated add(to:) of such a table small enough to be inlined
        // into its parent's, which then grew too large to be inlined into
        // serialize(), where the sizer is a constant. The messages that
        // nest such a table two deep then ran 5% and 15% more instructions.
        let length = position &- table
        if length > UInt64(offsetType.maxValue) && failure == nil {
            failure = .tooLong(index: max(parent.fields &- 1, 0), length: length, offsetType: offsetType)
        }

        offsetType = parent.offsetType
        endTable(parent.parent)
    }

    /// Adds an `int8` field.
    @inlinable
    @inline(__always)
    public mutating func addInt8() { add(1) }

    /// Adds a `uint8` field.
    @inlinable
    @inline(__always)
    public mutating func addUInt8() { add(1) }

    /// Adds an `int16` field.
    @inlinable
    @inline(__always)
    public mutating func addInt16() { add(2) }

    /// Adds a `uint16` field.
    @inlinable
    @inline(__always)
    public mutating func addUInt16() { add(2) }

    /// Adds an `int32` field.
    @inlinable
    @inline(__always)
    public mutating func addInt32() { add(4) }

    /// Adds a `uint32` field.
    @inlinable
    @inline(__always)
    public mutating func addUInt32() { add(4) }

    /// Adds an `int64` field.
    @inlinable
    @inline(__always)
    public mutating func addInt64() { add(8) }

    /// Adds a `uint64` field.
    @inlinable
    @inline(__always)
    public mutating func addUInt64() { add(8) }

    /// Adds a `float16` field.
    @inlinable
    @inline(__always)
    public mutating func addFloat16() { add(2) }

    /// Adds a `float32` field.
    @inlinable
    @inline(__always)
    public mutating func addFloat32() { add(4) }

    /// Adds a `float64` field.
    @inlinable
    @inline(__always)
    public mutating func addFloat64() { add(8) }

    /// Adds an array field of `count` `int8`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addInt8Array(count: Int) { addArray(count: count, of: Int8.self) }

    /// Adds an array field of `count` `uint8`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addUInt8Array(count: Int) { addArray(count: count, of: UInt8.self) }

    /// Adds an array field of `count` `int16`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addInt16Array(count: Int) { addArray(count: count, of: Int16.self) }

    /// Adds an array field of `count` `uint16`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addUInt16Array(count: Int) { addArray(count: count, of: UInt16.self) }

    /// Adds an array field of `count` `int32`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addInt32Array(count: Int) { addArray(count: count, of: Int32.self) }

    /// Adds an array field of `count` `uint32`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addUInt32Array(count: Int) { addArray(count: count, of: UInt32.self) }

    /// Adds an array field of `count` `int64`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addInt64Array(count: Int) { addArray(count: count, of: Int64.self) }

    /// Adds an array field of `count` `uint64`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addUInt64Array(count: Int) { addArray(count: count, of: UInt64.self) }

    /// Adds an array field of `count` `float16`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addFloat16Array(count: Int) { addArray(count: count, of: Float16Bits.self) }

    /// Adds an array field of `count` `float32`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addFloat32Array(count: Int) { addArray(count: count, of: Float.self) }

    /// Adds an array field of `count` `float64`s, which mustn't be negative.
    @inlinable
    @inline(__always)
    public mutating func addFloat64Array(count: Int) { addArray(count: count, of: Double.self) }

    /// Adds an array field of `count` bools, which mustn't be negative, a
    /// byte each, which needs no padding.
    @inlinable
    @inline(__always)
    public mutating func addBoolArray(count: Int) { addArray(count: count, of: UInt8.self) }

    /// Adds the array field of `count` elements of type `T`, as the adder of
    /// its type does
    @inlinable
    @inline(__always)
    public mutating func addArray<T: ArrayElement>(count: Int, of type: T.Type = T.self) {
        addArray(byteLength: length(of: count, size: MemoryLayout<T>.size), alignment: T.alignment)
    }

    /// Adds a string field, of its UTF-8.
    @inlinable
    @inline(__always)
    public mutating func addString(_ value: String) {
        add(saturating(UInt64(offsetType.size), plus: UInt64(value.utf8.count)))
    }

    /// Adds a vector of strings: its count, the end of each string, and each
    /// string's UTF-8.
    @inlinable
    public mutating func addStringVector(_ strings: [String]) {
        add(stringVectorBytes(count: strings.count, utf8Count: utf8Count(of: strings), width: offsetType.size))
    }

    /// Adds a struct field of `size` bytes, which mustn't be negative.
    ///
    /// Generated code also adds a nested table that
    /// `TableWriter.writeArrayTable(fixed:arrays:)` reserves this way: its
    /// bytes while its arrays are empty, padding included, and then each
    /// array's elements, each length on its own, so that their sum can't
    /// overflow.
    @inlinable
    @inline(__always)
    public mutating func addStruct(size: Int) {
        add(length(of: 1, size: size))
    }

    /// Adds an array of `count` structs of `size` bytes each, padded so that
    /// they start at a multiple of `alignment` from the start of the table,
    /// which is the size of the structs' largest scalar. `count` mustn't be
    /// negative.
    ///
    /// ``byteLength`` throws ``BuildError/notWholeStructs(length:size:)`` if
    /// `size` isn't positive, as `TableBuilder.setStructArray(_:size:alignment:)`
    /// does.
    @inlinable
    @inline(__always)
    public mutating func addStructArray(count: Int, size: Int, alignment: Alignment) {
        addArray(byteLength: length(of: count, size: max(size, 0)), alignment: alignment)

        if size <= 0 && failure == nil {
            failure = .notWholeStructs(length: 0, size: size)
        }
    }

    /// Adds a nested table, padded to start at a multiple of `alignment`,
    /// whose fields then follow between ``startTable(fields:)`` and
    /// ``endTable(_:)``.
    @inlinable
    @inline(__always)
    public mutating func addTable(alignment: Alignment) {
        // Wrapping, since only the remainder matters
        position = saturating(position, plus: alignment.padding(at: position &- table))
    }

    /// Adds a vector of `count` tables, which mustn't be negative, whose
    /// fields then follow, each between ``startTable(fields:)`` and
    /// ``endTable(_:)``.
    ///
    /// The items of an aligned vector, which
    /// `TableWriter.setVector(_:count:alignment:)` writes, each follow an
    /// ``addTable(alignment:)`` with the vector's alignment, the first too,
    /// which adds the padding before it.
    @inlinable
    @inline(__always)
    public mutating func addVector(count: Int) {
        add(vectorBytes(count: count, width: offsetType.size))
    }

    /// Adds a vector of `count` tables of `tableSize` bytes each, including
    /// each table's offsets. Neither may be negative. This counts the whole
    /// field, so the caller doesn't add each table's fields separately.
    @inlinable
    @inline(__always)
    public mutating func addVector(count: Int, tableSize: Int) {
        addVector(count: count)
        add(length(of: count, size: tableSize))
    }

    /// Adds a field of `byteLength` bytes, without padding
    @inlinable
    @inline(__always)
    mutating func add(_ byteLength: UInt64) {
        position = saturating(position, plus: byteLength)
    }

    /// Adds an array of `byteLength` bytes after its count, padded so that
    /// its elements are aligned
    @inlinable
    @inline(__always)
    mutating func addArray(byteLength: UInt64, alignment: Alignment) {
        // The padding that Field.padding(at:width:) counts for TableBuilder,
        // from a position that may have saturated, so the add saturates and
        // the subtraction wraps, keeping the remainder
        let start = saturating(position, plus: UInt64(offsetType.size))
        let padding = alignment.padding(at: start &- table)
        position = saturating(saturating(start, plus: padding), plus: byteLength)
    }
}

// The sizer's inlined code throws its errors through these functions, as
// TableLayout's checks do
extension BuildError {
    /// Throws `error`, which the sizer kept
    @usableFromInline
    @inline(never)
    static func throwing(_ error: BuildError) throws(BuildError) -> Never {
        throw error
    }

    /// Throws ``tooLong(index:length:offsetType:)``
    @usableFromInline
    @inline(never)
    static func throwTooLong(index: Int, length: UInt64, offsetType: OffsetType) throws(BuildError) -> Never {
        throw .tooLong(index: index, length: length, offsetType: offsetType)
    }
}

/// The table that a nested table or vector item was started in, which
/// `TableSizer.endTable(_:)` takes back.
public struct SizerParent: Sendable {
    @usableFromInline
    let table: UInt64

    @inlinable
    init(table: UInt64) {
        self.table = table
    }
}

/// The table and the offset type that a nested table or vector item with an
/// offset type of its own was started in, and the number of its fields, which
/// `TableSizer.endTable(_:)` takes back.
public struct SizerOffsetTypeParent: Sendable {
    @usableFromInline
    let parent: SizerParent
    @usableFromInline
    let offsetType: OffsetType
    @usableFromInline
    let fields: Int

    @inlinable
    init(parent: SizerParent, offsetType: OffsetType, fields: Int) {
        self.parent = parent
        self.offsetType = offsetType
        self.fields = fields
    }
}
