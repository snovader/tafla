/// Writes a table forward into bytes of exactly its length, which a
/// ``TableSizer`` counted.
///
/// It doesn't record the fields first, as ``TableBuilder`` does before it
/// writes them. `TableSizer.bytes(_:)` gives it to the closure that writes
/// the table, which takes the fields that the sizer added, in the same order,
/// each with its index in its table. It writes into the bytes that the sizer
/// returns, so it can't be copied, and lives only while the closure runs.
///
/// Each field's offset is written as the writer reaches the field. A nested
/// table follows its parent's ``setTable(_:alignment:)``, between
/// ``startTable(fields:)`` and ``endTable(_:)``, or
/// ``startTable(fields:offsetType:)`` where it has an offset type of its own,
/// as its sizer started it; the items of a vector follow
/// its ``setVector(_:count:)`` the same way, each followed by
/// ``setItemEnd(_:item:)``, which writes where it ends, or its
/// ``setVector(_:count:alignment:)`` and
/// ``setItemEnd(_:item:count:alignment:)``, which pad the items of an
/// aligned vector. An item of fixed
/// size can also be written whole with ``writeStruct(size:)``, and a table that
/// ends in arrays with ``writeArrayTable(fixed:arrays:)``. Arrays and nested
/// tables are padded so that their elements are aligned from their table's
/// start, as the sizer counts them. A struct follows its ``setStruct(_:)``,
/// and an array's structs its ``setStructArray(_:count:alignment:)``, each
/// written into the bytes that ``writeStruct(size:)`` reserves for it, as the
/// code that tafla-gen generates writes them without collecting their bytes
/// first. A field left out is written with
/// ``setAbsent(_:)``, as the offset 0, which the sizer added nothing for.
///
/// It's the target of the code that tafla-gen generates, whose calls follow
/// from the schema, so it doesn't check them again: fields are set in index
/// order, each once, as the sizer added them, and each vector item is
/// followed by its `setItemEnd(_:item:)`. A field index past its table's
/// fields, or an item past its vector's count, writes an offset or item end
/// over another slot or field, so the table's bytes are undefined, though
/// never outside the table's bytes. Hand-written tables use `TableBuilder`,
/// which checks every field.
///
/// Fields that differ from those that the sizer added never write outside
/// the table's bytes either: a write past them is a programming error, which
/// stops the program, as a negative index, count or size does, and
/// `TableSizer.bytes(_:)` throws ``BuildError/notAsSized(written:length:)``
/// for fields that don't fill the table.
public struct TableWriter: ~Copyable {
    /// The table's bytes, and where the next field goes
    @usableFromInline
    var output: ByteWriter
    /// The start of the table being written, which its offsets count from: 0
    /// for the root
    @usableFromInline
    var table = 0
    /// The position of that table's first offset
    @usableFromInline
    var slots: Int
    /// The byte length of the root's header slots, which its offsets follow
    @usableFromInline
    let headerSize: Int
    /// The offset type of the table being written: the root's layout's,
    /// until ``startTable(fields:offsetType:)`` starts a table of its own
    @usableFromInline
    var offsetType: OffsetType
    /// The first error of an array of structs given bytes that aren't whole
    /// structs
    @usableFromInline
    var notWholeStructs: BuildError?

    /// Writes the header of the root table of `fields` fields into `bytes`,
    /// of the table's length, which the sizer checked are at least the
    /// header and at most what the offset type addresses, and zeros its
    /// offsets, which each field's setter writes. It's always inlined, so
    /// that the header of a constant layout is written as constants.
    @inlinable
    @inline(__always)
    init(bytes: UnsafeMutableRawBufferPointer, fields: Int, layout: TableLayout) {
        output = ByteWriter(bytes: bytes)
        headerSize = layout.headerSize
        slots = layout.headerSize
        offsetType = layout.offsetType

        if layout.isSized {
            output.writeSlot(UInt32(truncatingIfNeeded: bytes.count), offsetType: offsetType)
        }
        if let version = layout.version {
            output.writeSlot(version, offsetType: offsetType)
        }
        output.writeZeros(fields &* offsetType.size)
    }

    /// The error that `TableSizer.bytes(_:)` throws after the writer wrote a
    /// table of `length` bytes, if any
    @inlinable
    func failure(length: Int) -> BuildError? {
        if let notWholeStructs {
            return notWholeStructs
        }
        guard output.position == length else {
            return .notAsSized(written: output.position, length: length)
        }

        return nil
    }

    /// Starts the fields of a nested table or vector item of `fields`
    /// fields, after its parent's ``setTable(_:alignment:)`` or
    /// ``setVector(_:count:)``.
    @inlinable
    @inline(__always)
    public mutating func startTable(fields: Int) -> WriterParent {
        let parent = WriterParent(table: table)

        table = output.position
        slots = output.position
        // Each field's offset is written as the writer reaches the field.
        // The slots are zeroed first, although every setter writes its own,
        // since a slot that no setter wrote would be uninitialized memory in
        // the bytes that TableSizer.bytes(_:) returns, which only a check of
        // every slot at every setter could rule out. A negative number of
        // fields is a write past the table's length.
        output.writeZeroSlots(fields, offsetType: offsetType)

        return parent
    }

    /// Starts the fields of a nested table or vector item with an offset
    /// type of its own, `offsetType`, as ``startTable(fields:)`` starts one
    /// with its parent's. Its offsets, and the counts and item ends of its
    /// arrays, strings and vectors, are of that type, until the
    /// ``endTable(_:)-(WriterOffsetTypeParent)`` that takes what this returns.
    /// The offset of the table's field in its parent, or the end of the
    /// vector item, stays of the parent's type.
    ///
    /// The sizer must have started the table with
    /// `TableSizer.startTable(fields:offsetType:)` and the same offset type,
    /// which checks that the table is no longer than the type addresses.
    @inlinable
    @inline(__always)
    public mutating func startTable(fields: Int, offsetType: OffsetType) -> WriterOffsetTypeParent {
        let parentOffsetType = self.offsetType
        self.offsetType = offsetType

        return WriterOffsetTypeParent(parent: startTable(fields: fields), offsetType: parentOffsetType)
    }

    /// Ends the fields of the table that ``startTable(fields:)`` started.
    @inlinable
    @inline(__always)
    public mutating func endTable(_ parent: WriterParent) {
        table = parent.table
        // Only the root starts at 0, and only its offsets follow a header
        slots = parent.table == 0 ? headerSize : parent.table
    }

    /// Ends the fields of the table that
    /// ``startTable(fields:offsetType:)`` started, and goes back to its
    /// parent's offset type.
    @inlinable
    @inline(__always)
    public mutating func endTable(_ parent: WriterOffsetTypeParent) {
        offsetType = parent.offsetType
        endTable(parent.parent)
    }

    /// Writes `int8` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setInt8(_ index: Int, _ value: Int8) { setScalar(index, value) }

    /// Writes `uint8` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setUInt8(_ index: Int, _ value: UInt8) { setScalar(index, value) }

    /// Writes `int16` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setInt16(_ index: Int, _ value: Int16) { setScalar(index, value) }

    /// Writes `uint16` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setUInt16(_ index: Int, _ value: UInt16) { setScalar(index, value) }

    /// Writes `int32` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setInt32(_ index: Int, _ value: Int32) { setScalar(index, value) }

    /// Writes `uint32` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setUInt32(_ index: Int, _ value: UInt32) { setScalar(index, value) }

    /// Writes `int64` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setInt64(_ index: Int, _ value: Int64) { setScalar(index, value) }

    /// Writes `uint64` field `index`.
    @inlinable
    @inline(__always)
    public mutating func setUInt64(_ index: Int, _ value: UInt64) { setScalar(index, value) }

    /// Writes `float16` field `index`, of the value rounded to the nearest
    /// float16, as `Float16Bits.init(_:)` rounds it.
    @inlinable
    @inline(__always)
    public mutating func setFloat16(_ index: Int, _ value: Float) { setScalar(index, Float16Bits(value)) }

    /// Writes `float32` field `index`, of the value's bits.
    @inlinable
    @inline(__always)
    public mutating func setFloat32(_ index: Int, _ value: Float) { setScalar(index, value) }

    /// Writes `float64` field `index`, of the value's bits.
    @inlinable
    @inline(__always)
    public mutating func setFloat64(_ index: Int, _ value: Double) { setScalar(index, value) }

    /// Writes scalar field `index` of type `T`, as the setter of its type
    /// does
    @inlinable
    @inline(__always)
    public mutating func setScalar<T: ArrayElement>(_ index: Int, _ value: T) {
        // The value's address is taken before the offset is stored, which
        // the compiler can't tell from a store to the writer's own fields
        let start = output.reserve(MemoryLayout<T>.size)
        let address = output.address(start)
        setOffset(index, of: start)
        value.store(to: address)
    }

    /// Writes array field `index` of `int8`s.
    @inlinable
    public mutating func setInt8Array(_ index: Int, _ values: [Int8]) { setArray(index, values) }

    /// Writes array field `index` of `uint8`s.
    @inlinable
    public mutating func setUInt8Array(_ index: Int, _ values: [UInt8]) { setArray(index, values) }

    /// Writes array field `index` of `int16`s.
    @inlinable
    public mutating func setInt16Array(_ index: Int, _ values: [Int16]) { setArray(index, values) }

    /// Writes array field `index` of `uint16`s.
    @inlinable
    public mutating func setUInt16Array(_ index: Int, _ values: [UInt16]) { setArray(index, values) }

    /// Writes array field `index` of `int32`s.
    @inlinable
    public mutating func setInt32Array(_ index: Int, _ values: [Int32]) { setArray(index, values) }

    /// Writes array field `index` of `uint32`s.
    @inlinable
    public mutating func setUInt32Array(_ index: Int, _ values: [UInt32]) { setArray(index, values) }

    /// Writes array field `index` of `int64`s.
    @inlinable
    public mutating func setInt64Array(_ index: Int, _ values: [Int64]) { setArray(index, values) }

    /// Writes array field `index` of `uint64`s.
    @inlinable
    public mutating func setUInt64Array(_ index: Int, _ values: [UInt64]) { setArray(index, values) }

    /// Writes array field `index` of `float16`s, of the values rounded to
    /// the nearest float16s, as `Float16Bits.init(_:)` rounds them.
    /// ``setArray(_:_:)`` writes `Float16Bits` as their bits.
    @inlinable
    public mutating func setFloat16Array(_ index: Int, _ values: [Float]) {
        startArray(index, count: values.count, alignment: .two)
        output.writeFloat16s(values)
    }

    /// Writes array field `index` of `float32`s.
    @inlinable
    public mutating func setFloat32Array(_ index: Int, _ values: [Float]) { setArray(index, values) }

    /// Writes array field `index` of `float64`s.
    @inlinable
    public mutating func setFloat64Array(_ index: Int, _ values: [Double]) { setArray(index, values) }

    /// Writes array field `index` of bools, as a `uint8` array of 1 for each
    /// true value and 0 for each false one.
    @inlinable
    public mutating func setBoolArray(_ index: Int, _ values: [Bool]) {
        startArray(index, count: values.count, alignment: .one)
        output.writeBools(values)
    }

    /// Writes array field `index` of `T`, as the setter of its type does
    @inlinable
    public mutating func setArray<T: ArrayElement>(_ index: Int, _ values: [T]) {
        startArray(index, count: values.count, alignment: T.alignment)
        output.writeElements(values)
    }

    /// Writes string field `index`, as its UTF-8.
    @inlinable
    public mutating func setString(_ index: Int, _ value: String) {
        setOffset(index)

        let count = value.utf8.count
        output.writeSlot(UInt32(truncatingIfNeeded: count), offsetType: offsetType)
        output.writeUTF8(of: value, count: count)
    }

    /// Writes field `index`, a vector of strings: its count, the end of each
    /// string, counted from the vector's position, and then each string's
    /// UTF-8, one after another.
    @inlinable
    public mutating func setStringVector(_ index: Int, _ strings: [String]) {
        setOffset(index)
        output.writeStringVector(strings, offsetType: offsetType)
    }

    /// Writes struct field `index` from its bytes: its scalars,
    /// little-endian, one after another, which are written as they are,
    /// without padding.
    @inlinable
    public mutating func setStruct(_ index: Int, _ bytes: [UInt8]) {
        setOffset(index)
        output.writeBytes(bytes)
    }

    /// Writes field `index` as absent: an offset of 0 and no value, which a
    /// reader finds by comparing the field's offset, from
    /// `TableReader.rootOffset(_:)`, with 0, or one from
    /// `TableReader.fieldOffset(_:inTableAt:)` with the nested table's
    /// position, before it reads the field. The sizer adds nothing for it.
    /// Only a format whose readers make that check for the field, such as
    /// code generated from a schema that declares it optional, can leave it
    /// out.
    @inlinable
    public mutating func setAbsent(_ index: Int) {
        output.writeSlot(0, at: slot(of: index), offsetType: offsetType)
    }

    /// Writes the offset of struct field `index`, whose scalars the caller
    /// then writes into the bytes that ``writeStruct(size:)`` reserves,
    /// before the next field.
    @inlinable
    @inline(__always)
    public mutating func setStruct(_ index: Int) {
        setOffset(index)
    }

    /// Writes field `index`, an array of structs of `size` bytes each, from
    /// their bytes one after another, which it counts. It's padded so that
    /// the structs start at a multiple of `alignment` from the start of the
    /// table, which is the size of the structs' largest scalar.
    ///
    /// `TableSizer.bytes(_:)` throws
    /// ``BuildError/notWholeStructs(length:size:)`` if `size` isn't positive
    /// or the bytes aren't a whole number of structs, as `TableBuilder` does.
    @inlinable
    public mutating func setStructArray(_ index: Int, _ bytes: [UInt8], size: Int, alignment: Alignment) {
        guard size > 0, bytes.count % size == 0 else {
            if notWholeStructs == nil {
                notWholeStructs = .notWholeStructs(length: bytes.count, size: size)
            }
            return
        }

        startArray(index, count: bytes.count / size, alignment: alignment)
        output.writeBytes(bytes)
    }

    /// Writes the offset and count of field `index`, an array of `count`
    /// structs, which mustn't be negative, padded so that they start at a
    /// multiple of `alignment` from the start of the table, which is the size
    /// of the structs' largest scalar. The caller then writes each struct's
    /// scalars into the bytes that ``writeStruct(size:)`` reserves for it,
    /// struct after struct, before the next field.
    @inlinable
    @inline(__always)
    public mutating func setStructArray(_ index: Int, count: Int, alignment: Alignment) {
        precondition(count >= 0, "A negative count")
        startArray(index, count: count, alignment: alignment)
    }

    /// Reserves the `size` bytes of a struct where the writer is, after its
    /// field's ``setStruct(_:)``, or the
    /// ``setStructArray(_:count:alignment:)`` of its array and the structs
    /// before it, and returns them, for the caller to store each of the
    /// struct's scalars into, at its offset from the struct's start.
    ///
    /// Generated code also uses this to reserve a whole vector item of fixed
    /// size. It stores the item's offsets and scalars in the reserved bytes,
    /// then calls ``setItemEnd(_:item:)`` as for any other item.
    ///
    /// The table's length is checked once for the whole struct, rather than
    /// for each scalar, and the returned bytes keep the writer from being
    /// used while they're stored into. They're zeroed, so that a byte that the
    /// caller stores no scalar into is a 0 in the table.
    ///
    /// ```swift
    /// writer.setStruct(0)
    /// let bytes = writer.writeStruct(size: 12)
    /// bytes.store(key, at: 0)
    /// bytes.store(a, at: 4)
    /// bytes.store(b, at: 8)
    /// ```
    @inlinable
    @inline(__always)
    @_lifetime(&self)
    public mutating func writeStruct(size: Int) -> StructWriter {
        StructWriter(reserving: size, in: &output)
    }

    /// Reserves a whole nested table where the writer is, after its parent's
    /// ``setTable(_:alignment:)`` or the items of its vector before it, and
    /// returns it, for the caller to store its fields into. Its fields are any
    /// number of scalars, structs and tables of fixed size, and then arrays
    /// of numbers.
    ///
    /// `fixed` is the byte length of the table's offsets and the fields before
    /// the arrays, and `arrays` that of the arrays: the padding, the count,
    /// as wide as the table's offsets, and the elements of each. Neither may
    /// be negative. The table's length is checked once, rather than for each
    /// field, and the caller stores every array with
    /// ``ArrayTableWriter/storeArray(_:padding:offsetAt:offsets:)``, in order.
    ///
    /// The table's offsets and its arrays' counts are the integers that the
    /// caller and `ArrayTableWriter` store, whatever the writer's offset
    /// type: `uint32`s, or those of the table's own offset type, which each
    /// array's `offsets` names. Nothing here checks the table's length
    /// against that type: the sizer does, for the table that holds it when
    /// that has the same offset type, or between its own
    /// `TableSizer.startTable(fields:offsetType:)` and `endTable(_:)`.
    ///
    /// It's for generated code, which knows the padding from the schema: an
    /// array's elements end at a multiple of their size from the table's
    /// start, so that the padding of the next array is constant where its
    /// elements are no larger. `TableSizer.addStruct(size:)` adds the table's
    /// bytes to its parent's.
    ///
    /// ```swift
    /// writer.setTable(0, alignment: .four)
    /// var table = writer.writeArrayTable(fixed: 12, arrays: 4 + 4 * keys.count)
    /// table.fixed.store(UInt32(8), at: 0)
    /// table.fixed.store(base, at: 8)
    /// table.storeArray(keys, offsetAt: 4)
    /// ```
    @inlinable
    @inline(__always)
    @_lifetime(&self)
    public mutating func writeArrayTable(fixed: Int, arrays: Int) -> ArrayTableWriter {
        ArrayTableWriter(fixed: fixed, arrays: arrays, in: &output)
    }

    /// Writes the offset of nested table field `index`, padded to start at a
    /// multiple of `alignment`, whose fields then follow between
    /// ``startTable(fields:)`` and ``endTable(_:)``.
    @inlinable
    @inline(__always)
    public mutating func setTable(_ index: Int, alignment: Alignment) {
        let padding = alignment.padding(at: UInt64(output.position &- table))
        output.writePadding(Int(padding))
        setOffset(index)
    }

    /// Writes the offset and count of vector field `index`, of `count`
    /// tables, which mustn't be negative, whose items then follow, each
    /// between ``startTable(fields:)`` and ``endTable(_:)`` and then
    /// ``setItemEnd(_:item:)``.
    @inlinable
    @inline(__always)
    public mutating func setVector(_ index: Int, count: Int) -> VectorPosition {
        precondition(count >= 0, "A negative count")
        setOffset(index)

        // The count, and then the end of each item, which is written after
        // the item
        let position = output.position
        output.writeSlot(UInt32(truncatingIfNeeded: count), offsetType: offsetType)
        output.writeZeros(count * offsetType.size)

        return VectorPosition(position: position)
    }

    /// Writes the offset and count of vector field `index` as
    /// ``setVector(_:count:)`` does, after the padding that starts the
    /// vector's first item, which follows the count and the `count` ends, at
    /// a multiple of `alignment` from the table's start. A vector of no items
    /// is its count alone, without padding. The items then follow as those
    /// of ``setVector(_:count:)`` do, each followed by
    /// ``setItemEnd(_:item:count:alignment:)`` with the same count and
    /// alignment, which pads before the next item.
    ///
    /// The sizer adds such a vector with `TableSizer.addVector(count:)`, and
    /// then `TableSizer.addTable(alignment:)` before each item's fields, the
    /// first too. It pads after the ends, where the writer pads before the
    /// count, by the same number of bytes, since both align the first item,
    /// and before each later item as the writer does.
    @inlinable
    @inline(__always)
    public mutating func setVector(_ index: Int, count: Int, alignment: Alignment) -> VectorPosition {
        if count > 0 {
            // Wrapping, since only the remainder matters
            let ends = (count &+ 1) &* offsetType.size
            let first = UInt64(truncatingIfNeeded: output.position &- table &+ ends)
            output.writePadding(Int(alignment.padding(at: first)))
        }

        return setVector(index, count: count)
    }

    /// Writes the end of item `item` of the vector, which was just written.
    @inlinable
    @inline(__always)
    public mutating func setItemEnd(_ vector: VectorPosition, item: Int) {
        // Each end counts from the vector's position, which is its count's.
        // Wrapping, since the slot's check keeps it within the table's bytes.
        let slot = vector.position &+ (item &+ 1) &* offsetType.size
        let end = output.position &- vector.position
        output.writeSlot(UInt32(truncatingIfNeeded: end), at: slot, offsetType: offsetType)
    }

    /// Writes the end of item `item` of a vector of `count` items that
    /// ``setVector(_:count:alignment:)`` started, as ``setItemEnd(_:item:)``
    /// does, after the padding that starts the next item at a multiple of
    /// `alignment` from the table's start, which the end includes. The last
    /// item has no padding after it, so that the vector ends where it does.
    @inlinable
    @inline(__always)
    public mutating func setItemEnd(_ vector: VectorPosition, item: Int, count: Int, alignment: Alignment) {
        if item &+ 1 < count {
            let padding = alignment.padding(at: UInt64(truncatingIfNeeded: output.position &- table))
            output.writePadding(Int(padding))
        }

        setItemEnd(vector, item: item)
    }

    /// Pads an array so that its elements, after its count, are aligned, and
    /// writes its offset and count
    @inlinable
    @inline(__always)
    mutating func startArray(_ index: Int, count: Int, alignment: Alignment) {
        // Wrapping, since only the remainder matters
        let padding = alignment.padding(at: UInt64(truncatingIfNeeded: output.position &+ offsetType.size &- table))
        output.writePadding(Int(padding))
        setOffset(index)
        output.writeSlot(UInt32(truncatingIfNeeded: count), offsetType: offsetType)
    }

    /// Writes the offset of field `index`, which mustn't be negative, of the
    /// table being written, which is where the field starts. The table's
    /// length fits in its offsets, so the offset does.
    @inlinable
    @inline(__always)
    mutating func setOffset(_ index: Int) {
        setOffset(index, of: output.position)
    }

    /// Writes the offset of field `index`, which mustn't be negative, of the
    /// table being written, of a field that starts at `position`. It's
    /// always inlined, as the slot's write is, which is otherwise a call
    /// per field.
    @inlinable
    @inline(__always)
    mutating func setOffset(_ index: Int, of position: Int) {
        let offset = position &- table
        output.writeSlot(UInt32(truncatingIfNeeded: offset), at: slot(of: index), offsetType: offsetType)
    }

    /// The position of the slot of field `index`, which mustn't be negative,
    /// of the table being written. An index past the table's fields is the
    /// slot of another field, or of a value, and one far past them wraps to
    /// any position, but `ByteWriter.writeSlot(_:at:offsetType:)` checks
    /// that the slot lies within the table's bytes.
    @inlinable
    func slot(of index: Int) -> Int {
        precondition(index >= 0, "A negative field index")
        return slots &+ index &* offsetType.size
    }
}

/// The bytes reserved for one struct. Store each scalar at its offset
/// from the struct's start, as the code that tafla-gen generates does.
///
/// Each store checks that its scalar lies within the struct's bytes, which
/// folds away where the offset and the size are constants, as in generated
/// code. A store outside them stops the program.
public struct StructWriter: ~Escapable {
    /// Writes one `size`-byte struct for each item in order, and returns their
    /// bytes one after another. Bytes that `write` leaves unwritten are zero.
    ///
    /// Reserves the output using `items.count` before iterating. For a
    /// collection without random access, counting can take a separate pass.
    /// `size` must be nonnegative and `items.count * size` must fit in an `Int`.
    @inlinable
    public static func bytes<Items: Collection>(
        of items: Items,
        size: Int,
        _ write: (Items.Element, StructWriter) -> Void
    ) -> [UInt8] {
        precondition(size >= 0)
        var result = [UInt8](unwrittenCount: items.count * size)
        result.withUnsafeMutableBytes { raw in
            var output = ByteWriter(bytes: raw)
            for item in items {
                write(item, StructWriter(reserving: size, in: &output))
            }
            // Even a collection yielding fewer items than it reported must
            // never leave uninitialized bytes in the result.
            precondition(output.position == raw.count)
        }
        return result
    }

    /// The start of the output, which is `nil` only for memory of no bytes
    @usableFromInline
    let base: UnsafeMutableRawPointer?
    /// The position of the struct in the output
    @usableFromInline
    let start: Int
    /// The struct's byte length
    public let size: Int

    @inlinable
    @inline(__always)
    @_lifetime(&output)
    init(reserving size: Int, in output: inout ByteWriter) {
        // Initialize every byte even if the caller omits a scalar. Where
        // generated code writes every byte at a constant offset, the
        // compiler can drop the stores of the zeros.
        self.base = output.base
        self.start = output.position
        self.size = size
        output.writeZeros(size)
    }

    /// The first `size` bytes, zeroed, of those that `output` reserved at
    /// `start`
    @inlinable
    @inline(__always)
    @_lifetime(&output)
    init(at start: Int, size: Int, in output: inout ByteWriter) {
        self.base = output.base
        self.start = start
        self.size = size
        if size > 0 {
            output.address(start).initializeMemory(as: UInt8.self, repeating: 0, count: size)
        }
    }

    /// Stores `value` little-endian at `offset` from the struct's start,
    /// within its ``size`` bytes. A `bool` is stored as the `uint8` 1 or 0.
    @inlinable
    @inline(__always)
    public func store<T: ArrayElement>(_ value: T, at offset: Int) {
        precondition(
            offset >= 0 && offset <= size &- MemoryLayout<T>.size,
            "A scalar past its struct"
        )

        // The scalar lies within the struct's bytes, which the writer
        // reserved, so the memory has a base
        value.store(to: base.unsafelyUnwrapped + (start &+ offset))
    }
}

/// The bytes reserved for one nested table whose last fields are arrays of
/// numbers, as `TableWriter.writeArrayTable(fixed:arrays:)` returns them for
/// the code that tafla-gen generates.
///
/// Store the offsets and the fields before the arrays into ``fixed``, and then
/// each array, in order. Each store checks that it stays within the table's
/// bytes. One outside them stops the program, and so do arrays that don't
/// fill the table once the last is stored: their bytes aren't zeroed first, so
/// those of an array left out would hold whatever the memory held.
public struct ArrayTableWriter: ~Copyable, ~Escapable {
    /// The table's offsets, and the fields before its arrays. They're zeroed,
    /// and offsets count from their start, which is the table's.
    public let fixed: StructWriter
    /// The table's byte length
    @usableFromInline
    let length: Int
    /// Where the next array goes, from the table's start, which never passes
    /// the length
    @usableFromInline
    var position: Int

    @inlinable
    @inline(__always)
    @_lifetime(&output)
    init(fixed: Int, arrays: Int, in output: inout ByteWriter) {
        // A sum past `Int.max` wraps to a negative one, which isn't reserved
        precondition(fixed >= 0 && arrays >= 0, "A negative length")
        length = fixed &+ arrays
        position = fixed
        self.fixed = StructWriter(at: output.reserve(length), size: fixed, in: &output)
    }

    @inlinable
    deinit {
        precondition(position == length, "Arrays that don't fill their table")
    }

    /// Stores the next array after `padding` bytes of 0, fewer than 8, and its
    /// offset at `slot` in ``fixed``. The offset and the array's count are
    /// stored as `offsets`, the integer of the table's offset type, `UInt8`,
    /// `UInt16` or `UInt32`, which the sizer checked that the table's length
    /// fits.
    @inlinable
    @inline(__always)
    @_lifetime(self: copy self)
    public mutating func storeArray<T: ArrayElement, Offset: ArrayElement & FixedWidthInteger>(
        _ values: [T], padding: Int = 0, offsetAt slot: Int, offsets: Offset.Type = UInt32.self
    ) {
        let elements = startArray(
            count: values.count, size: MemoryLayout<T>.size, padding: padding, offsetAt: slot, offsets: offsets)
        storeElements(of: values, into: elements)
    }

    /// Stores the next array as ``storeArray(_:padding:offsetAt:offsets:)``
    /// does, each float rounded to a float16.
    @inlinable
    @inline(__always)
    @_lifetime(self: copy self)
    public mutating func storeFloat16Array<Offset: ArrayElement & FixedWidthInteger>(
        _ values: [Float], padding: Int = 0, offsetAt slot: Int, offsets: Offset.Type = UInt32.self
    ) {
        let elements = startArray(count: values.count, size: 2, padding: padding, offsetAt: slot, offsets: offsets)
        storeFloat16s(of: values, into: elements)
    }

    /// Stores the offset, the padding and the count of the next array, whose
    /// elements of `size` bytes the caller stores into the bytes that it
    /// returns, all of them
    @inlinable
    @inline(__always)
    @_lifetime(self: copy self)
    mutating func startArray<Offset: ArrayElement & FixedWidthInteger>(
        count: Int, size: Int, padding: Int, offsetAt slot: Int, offsets: Offset.Type
    ) -> UnsafeMutableRawBufferPointer {
        precondition(padding >= 0 && padding < 8, "A padding that no element needs")
        // The count is as wide as the table's offsets, which its length fits,
        // so the offset and the count do. An array's byte length fits in an
        // Int, and a sum past `Int.max` wraps to a negative one, which is
        // past any length once unsigned.
        let header = padding &+ MemoryLayout<Offset>.size
        let end = header &+ count &* size
        precondition(UInt(bitPattern: end) <= UInt(bitPattern: length &- position), "An array past its table")

        // The array lies within the bytes that the writer reserved, so the
        // memory has a base
        let start = fixed.base.unsafelyUnwrapped + (fixed.start &+ position)
        start.initializeMemory(as: UInt8.self, repeating: 0, count: padding)
        fixed.store(Offset(truncatingIfNeeded: position &+ padding), at: slot)
        Offset(truncatingIfNeeded: count).store(to: start + padding)
        position &+= end

        return UnsafeMutableRawBufferPointer(start: start + header, count: end &- header)
    }
}

/// The table that a nested table or vector item was started in, which
/// `TableWriter.endTable(_:)` takes back.
public struct WriterParent: Sendable {
    @usableFromInline
    let table: Int

    @inlinable
    init(table: Int) {
        self.table = table
    }
}

/// The table and the offset type that a nested table or vector item with an
/// offset type of its own was started in, which `TableWriter.endTable(_:)`
/// takes back.
public struct WriterOffsetTypeParent: Sendable {
    @usableFromInline
    let parent: WriterParent
    @usableFromInline
    let offsetType: OffsetType

    @inlinable
    init(parent: WriterParent, offsetType: OffsetType) {
        self.parent = parent
        self.offsetType = offsetType
    }
}

/// The position of a vector that `TableWriter.setVector(_:count:)` wrote,
/// which `TableWriter.setItemEnd(_:item:)` takes.
public struct VectorPosition: Sendable {
    @usableFromInline
    let position: Int

    @inlinable
    init(position: Int) {
        self.position = position
    }
}
