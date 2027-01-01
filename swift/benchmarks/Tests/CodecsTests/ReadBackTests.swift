// Every codec reads back exactly what it wrote, and the generator makes the
// TypeScript comparison's values, which these were printed from, so that the
// languages' benchmarks time the same work

import Codecs
import Testing
import Workloads

@Test func taflaReadsBackEveryWorkload() throws {
    try checkReadBack(TaflaCodec())
}

@Test func taflaGenReadsBackEveryWorkload() throws {
    try checkReadBack(TaflaGenCodec())
}

@Test func flatBuffersReadsBackEveryWorkload() throws {
    try checkReadBack(FlatBuffersCodec())
}

@Test func protobufReadsBackEveryWorkload() throws {
    try checkReadBack(ProtobufCodec())
}

@Test func messagePackReadsBackEveryWorkload() throws {
    try checkReadBack(MessagePackCodec())
}

@Test func rawSpanReadsBackTheFixedSizeRecord() throws {
    try checkSample(RawSpanCodec())
}

@Test func eachWaySumsTaflasItems() throws {
    try checkItemAccess(TaflaCodec(), name: "tafla")
    try checkItemAccess(TaflaGenCodec(), name: "tafla-gen")
}

@Test func taflaGenReadsBackTheVectorWithNarrowOffsets() throws {
    try checkNarrowList(TaflaGenCodec())
}

@Test func narrowOffsetsHoldTheVectorsValuesInFewerBytes() throws {
    let codec = TaflaGenCodec()
    let list = List(items: listItems)

    let narrow = try codec.serializeNarrowList(list)
    let wide = try codec.serializeList(list)

    // A uint16 offset, count and 100 ends, and 100 items of four uint8
    // offsets and three float32s, where the other has uint32s
    #expect(narrow.count == 2 + 2 + 100 * 2 + 100 * 16)
    #expect(wide.count == 4 + 4 + 100 * 4 + 100 * 28)
    #expect(try codec.deserializeNarrowList(narrow).isSame(as: codec.deserializeList(wide)))
}

@Test func taflaGenReadsBackTheVectorsOfSeries() throws {
    try checkSeriesLists(TaflaGenCodec())
}

// The values are exact, so the sums are too, in any order
@Test func generatesTheTypeScriptVectorOfSeries() {
    let series = SeriesList(series: listItems).series

    #expect(series.count == 100)
    #expect(series[0].values == [0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75])
    #expect(series[99].id == 99)
    #expect(series[99].values.reduce(0, +) == 1_591)
    #expect(series.reduce(0) { $0 + $1.values.reduce(0, +) } == 79_900)
}

// A uint32 offset, count and 100 ends, and 100 series of two offsets, four
// bytes of padding, a count, eight float64s and a uint8, 81 bytes each. The
// aligned vector's first series already starts at a multiple of 8, and each
// but the last has 7 bytes of padding after it. Its arrays are then all
// aligned to 8 from the message's start, and read in place from an array of
// bytes, which is aligned in memory.
@Test func theAlignedVectorOfSeriesPadsEachSeriesButTheLast() throws {
    let codec = TaflaGenCodec()
    let list = SeriesList(series: listItems)

    let unpadded = try codec.serializeSeriesList(list)
    let aligned = try codec.serializeAlignedSeriesList(list)

    #expect(unpadded.count == 8_508)
    #expect(aligned.count == 9_201)
    #expect(aligned.count == unpadded.count + 99 * 7)
    #expect(try codec.readsEveryAlignedSeriesInPlace(aligned))
    #expect(try codec.deserializeAlignedSeriesList(aligned).isSame(as: codec.deserializeSeriesList(unpadded)))
}

@Test func taflasSeparateBuildersWriteTheBytesOfItsWritesInPlace() throws {
    try checkNestedWrites(TaflaCodec())
}

@Test func taflaAndTaflaGenWriteTheSameBytes() throws {
    let tafla = TaflaCodec()
    let taflaGen = TaflaGenCodec()
    let list = List(items: listItems)

    #expect(try tafla.serializeRecord(.workload) == taflaGen.serializeRecord(.workload))
    for rows in documentRows {
        let document = Document(rows: rows)
        #expect(try tafla.serializeDocument(document) == taflaGen.serializeDocument(document))
    }
    #expect(try tafla.serializeList(list) == taflaGen.serializeList(list))
    #expect(try tafla.serializeStructs(list) == taflaGen.serializeStructs(list))
    #expect(try tafla.serializeSample(.workload) == taflaGen.serializeSample(.workload))
}

@Test func generatesTheTypeScriptDocumentOf100Rows() {
    let document = Document(rows: 100)

    #expect(document.keys[0] == 14_727_226)
    #expect(document.keys[99] == 10_335_322)
    #expect(document.keys.reduce(0) { $0 + UInt64($1) } == 825_833_448)
    #expect(document.a[0].bitPattern == 0xc221_9b29)
    #expect(document.b[99].bitPattern == 0xc163_647e)
    #expect(hashColumns(document) == 1_493_961_445)
}

@Test func generatesTheTypeScriptDocumentOf100000Rows() {
    let document = Document(rows: 100_000)

    #expect(document.keys[0] == 13_320_945)
    #expect(document.keys[99_999] == 11_621_954)
    #expect(document.keys.reduce(0) { $0 + UInt64($1) } == 839_050_642_924)
    #expect(document.a[0].bitPattern == 0xc1d4_d7f6)
    #expect(document.b[99_999].bitPattern == 0x3e8c_91f5)
    #expect(hashColumns(document) == 1_138_446_770)
}

@Test func generatesTheTypeScriptVectorOfNestedTables() {
    let items = List(items: listItems).items

    #expect(items.count == 100)
    #expect(bits(items[0]) == [0x41d2_acb6, 0xbfce_db15, 0x41e3_2e23])
    #expect(bits(items[1]) == [0x41c1_2b3a, 0x3ea9_43c1, 0x422e_ae51])
    #expect(bits(items[99]) == [0x4193_d915, 0x3f97_9e05, 0x418f_26e1])
}

/// Hashes the float columns' bits, row by row, as the TypeScript script that
/// printed these did with 32-bit integers
func hashColumns(_ document: Document) -> UInt32 {
    var hash: UInt32 = 0
    for row in document.a.indices {
        hash = hash &* 31 &+ document.a[row].bitPattern
        hash = hash &* 31 &+ document.b[row].bitPattern
    }

    return hash
}

func bits(_ item: Item) -> [UInt32] {
    [item.value.bitPattern, item.first.bitPattern, item.second.bitPattern]
}
