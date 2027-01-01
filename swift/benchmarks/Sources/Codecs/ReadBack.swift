// The checks that every codec reads back exactly what it wrote, with floats
// compared by their bits, and sums column a to the same bits, that tafla-gen
// reads back the vector with narrow offsets and sums its items to the same
// bits, and each vector of series and sums its arrays to the sums of the
// values, and that tafla's separate builders write the bytes of its writes in
// place, which the comparison runs before timing them, and the tests run too.

import Workloads

/// The error of a codec that doesn't read back what it wrote
public struct ReadBackError: Error, CustomStringConvertible {
    public let description: String
}

/// Checks that `codec` reads back every workload
public func checkReadBack(_ codec: some SuiteCodec) throws {
    try checkRecord(codec)
    try checkDocuments(codec)
    try checkList(codec)
    try checkStructs(codec)
    try checkSample(codec)
}

public func checkRecord(_ codec: some RecordCodec) throws {
    try checkRoundTrip(codec, "the record", Record.workload, codec.serializeRecord, codec.deserializeRecord) {
        $0.isSame(as: $1)
    }
}

/// Checks that `codec` reads back each document, and sums its column `a` to
/// the bits of `sumColumn(_:)`'s sum
public func checkDocuments(_ codec: some DocumentCodec) throws {
    for rows in documentRows {
        let document = Document(rows: rows)
        try checkRoundTrip(codec, "a document", document, codec.serializeDocument, codec.deserializeDocument) {
            $0.isSame(as: $1)
        }

        let sum = try codec.sumA(codec.serializeDocument(document))
        let expected = sumColumn(document.a)
        guard sum.bitPattern == expected.bitPattern else {
            throw ReadBackError(description: "\(codec.name) sums column a to \(sum) rather than \(expected)")
        }
    }
}

public func checkList(_ codec: some ListCodec) throws {
    try checkRoundTrip(codec, "the vector", List(items: listItems), codec.serializeList, codec.deserializeList) {
        $0.isSame(as: $1)
    }
}

public func checkStructs(_ codec: some StructsCodec) throws {
    try checkRoundTrip(codec, "the structs", List(items: listItems), codec.serializeStructs, codec.deserializeStructs) {
        $0.isSame(as: $1)
    }
}

public func checkSample(_ codec: some SampleCodec) throws {
    let sample = Sample.workload
    try checkRoundTrip(codec, "the fixed-size record", sample, codec.serializeSample, codec.deserializeSample) {
        $0.isSame(as: $1)
    }
}

/// Checks that `access`, named `name`, sums the last item and every item of
/// tafla's bytes of the list to the sums of its items, with the same bits
public func checkItemAccess(_ access: some ItemAccess, name: String) throws {
    let list = List(items: listItems)
    let tables = try TaflaCodec().serializeList(list)
    let structs = try TaflaCodec().serializeStructs(list)

    let sums = list.items.map { sumItem($0.value, $0.first, $0.second) }
    guard let lastSum = sums.last else {
        throw NoItems()
    }
    let everySum = sums.reduce(0, +)

    let reads = [
        ("the vector's last item", try access.lastTable(tables), lastSum),
        ("every item of the vector", try access.everyTable(tables), everySum),
        ("the array's last struct", try access.lastStruct(structs), lastSum),
        ("every struct of the array", try access.everyStruct(structs), everySum),
    ]
    for (items, sum, expected) in reads where sum.bitPattern != expected.bitPattern {
        throw ReadBackError(description: "\(name) sums \(items) to \(sum) rather than \(expected)")
    }
}

/// Checks that `codec` reads back the vector of nested tables with narrow
/// offsets, and sums its last item and every item to the sums of the list's
/// items, with the same bits
public func checkNarrowList(_ codec: TaflaGenCodec) throws {
    let list = List(items: listItems)
    try checkRoundTrip(
        codec, "the vector with narrow offsets", list, codec.serializeNarrowList, codec.deserializeNarrowList
    ) {
        $0.isSame(as: $1)
    }

    let bytes = try codec.serializeNarrowList(list)
    let sums = list.items.map { sumItem($0.value, $0.first, $0.second) }
    guard let lastSum = sums.last else {
        throw NoItems()
    }

    let reads = [
        ("the last item", try codec.lastNarrowTable(bytes), lastSum),
        ("every item", try codec.everyNarrowTable(bytes), sums.reduce(0, +)),
    ]
    for (items, sum, expected) in reads where sum.bitPattern != expected.bitPattern {
        let vector = "the vector with narrow offsets"
        throw ReadBackError(description: "\(codec.name) sums \(items) of \(vector) to \(sum) rather than \(expected)")
    }
}

/// Checks that `codec` reads back each vector of series, the one whose items
/// aren't padded and the aligned one, and sums the array of its last series
/// and of every series to the sums of the list's values, which are exact
public func checkSeriesLists(_ codec: TaflaGenCodec) throws {
    let list = SeriesList(series: listItems)
    let sums = list.series.map { $0.values.reduce(0, +) }
    guard let lastSum = sums.last else {
        throw NoItems()
    }
    let everySum = sums.reduce(0, +)

    try checkRoundTrip(
        codec, "the vector of series", list, codec.serializeSeriesList, codec.deserializeSeriesList
    ) {
        $0.isSame(as: $1)
    }
    try checkRoundTrip(
        codec, "the aligned vector of series", list, codec.serializeAlignedSeriesList,
        codec.deserializeAlignedSeriesList
    ) {
        $0.isSame(as: $1)
    }

    let bytes = try codec.serializeSeriesList(list)
    let aligned = try codec.serializeAlignedSeriesList(list)
    let reads = [
        ("the last array of the vector of series", try codec.lastSeries(bytes), lastSum),
        ("every array of the vector of series", try codec.everySeries(bytes), everySum),
        ("the last array of the aligned vector of series", try codec.lastAlignedSeries(aligned), lastSum),
        ("every array of the aligned vector of series", try codec.everyAlignedSeries(aligned), everySum),
    ]
    for (arrays, sum, expected) in reads where sum.bitPattern != expected.bitPattern {
        throw ReadBackError(description: "\(codec.name) sums \(arrays) to \(sum) rather than \(expected)")
    }
}

/// Checks that `codec`'s separate builders write the bytes that it writes in
/// place, of each document and of the vector, and that those read back as the
/// workload, with floats compared by their bits
public func checkNestedWrites(_ codec: TaflaCodec) throws {
    for rows in documentRows {
        let document = Document(rows: rows)
        try checkSameBytes(
            codec, "a document", inPlace: codec.serializeDocument(document),
            separateBuilders: codec.serializeDocumentWithSeparateBuilders(document))
        try checkRoundTrip(
            codec, "a document from separate builders", document, codec.serializeDocumentWithSeparateBuilders,
            codec.deserializeDocument
        ) {
            $0.isSame(as: $1)
        }
    }

    let list = List(items: listItems)
    try checkSameBytes(
        codec, "the vector", inPlace: codec.serializeList(list),
        separateBuilders: codec.serializeListWithSeparateBuilders(list))
    try checkRoundTrip(
        codec, "the vector from separate builders", list, codec.serializeListWithSeparateBuilders, codec.deserializeList
    ) {
        $0.isSame(as: $1)
    }
}

func checkSameBytes(_ codec: TaflaCodec, _ name: String, inPlace: [UInt8], separateBuilders: [UInt8]) throws {
    guard separateBuilders == inPlace else {
        throw ReadBackError(description: "\(codec.name)'s separate builders don't write the bytes of \(name) in place")
    }
}

func checkRoundTrip<C: Codec, Value>(
    _ codec: C,
    _ name: String,
    _ value: Value,
    _ serialize: (Value) throws -> C.Bytes,
    _ deserialize: (C.Bytes) throws -> Value,
    isSame: (Value, Value) -> Bool
) throws {
    let bytes: C.Bytes
    do {
        bytes = try serialize(value)
    } catch {
        throw ReadBackError(description: "\(codec.name) can't write \(name): \(error)")
    }

    let read: Value
    do {
        read = try deserialize(bytes)
    } catch {
        throw ReadBackError(description: "\(codec.name) can't read back \(name): \(error)")
    }

    guard isSame(read, value) else {
        throw ReadBackError(description: "\(codec.name) doesn't read back \(name)")
    }
}
