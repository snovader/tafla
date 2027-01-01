import GeneratedArrayTails
import Tafla
import Testing

// The code generated from Tests/array_tails.tafla, whose nested tables end in
// arrays of numbers: it reserves such a table whole where the schema fixes
// the padding before each array, and stores each array where the one before
// it ends, with offsets and counts as wide as the table's offset type.
// `Narrow`, `Small` and `Wider` hold tables of uint8 and uint16 offsets, in
// tables of the same offset type and of others: the sizer checks the length
// of one whose offset type differs from its parent's against its own.
// GeneratedTests.swift checks the properties that every message has, among
// them that each writes what TableBuilder writes.

let arrayTailsMessages = [
    Message(
        "array_tails.Trace",
        layout: .default,
        draw: { $0.trace() },
        read: { bytes throws(DecodeError) in try TraceFields(reading: Trace(bytes)) }
    ),
    Message(
        "array_tails.Narrow",
        layout: TableLayout(offsetType: .uint16),
        draw: { draw in
            NarrowFields(
                levels: draw.levels(),
                items: draw.array(most: 3) { $0.levels() },
                wide: WideFields(base: draw.integer(), keys: draw.integers(most: 4), bytes: draw.integers(most: 4)),
                spans: draw.spans(),
                rows: draw.array(most: 3) { $0.spans() }
            )
        },
        read: { bytes throws(DecodeError) in try NarrowFields(reading: Narrow(bytes)) },
        failsAlike: tooLongForTheSameOffsetType
    ),
    Message(
        "array_tails.Small",
        layout: TableLayout(offsetType: .uint8),
        draw: { draw in SmallFields(codes: draw.codes(), items: draw.array(most: 3) { $0.codes() }) },
        read: { bytes throws(DecodeError) in try SmallFields(reading: Small(bytes)) },
        failsAlike: tooLongForTheSameOffsetType
    ),
    Message(
        "array_tails.Wider",
        layout: .default,
        draw: { draw in WiderFields(runs: draw.runs(), rows: draw.array(most: 2) { $0.runs() }) },
        read: { bytes throws(DecodeError) in try WiderFields(reading: Wider(bytes)) },
        failsAlike: tooLongForTheSameOffsetType
    ),
]

let arrayTailsStructs = [StructCase("array_tails.Position", Position.self, size: 9) { $0.position() }]

extension TraceFields: GeneratedFields {}
extension NarrowFields: GeneratedFields {}
extension SmallFields: GeneratedFields {}
extension WiderFields: GeneratedFields {}

extension LevelsFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint8
}
extension SpansFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint16
}
extension CornerFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint8
}
extension CodesFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint8
}
extension RunsFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint16
}
extension Position: GeneratedStruct {}

extension Kind: GeneratedEnum {
    static let named: [Kind] = [.none, .peak]
}

extension Draw {
    mutating func trace() -> TraceFields {
        TraceFields(
            summary: summary(),
            name: string(most: 8),
            series: array(most: 3) { $0.series() },
            marks: array(most: 3) { $0.marks() },
            earlier: bool() ? summary() : nil,
            rising: RisingFields(base: integer(), small: integers(most: 4), large: floats(most: 4)),
            flagged: FlaggedFields(base: integer(), values: floats(most: 4), flags: array(most: 4) { $0.bool() })
        )
    }

    mutating func summary() -> SummaryFields {
        SummaryFields(
            totals: integers(most: 4),
            counts: integers(most: 4),
            float16: float16Values(most: 4),
            levels: integers(most: 4)
        )
    }

    mutating func series() -> SeriesFields {
        SeriesFields(
            channel: integer(),
            samples: doubles(most: 4),
            timestamps: integers(most: 4),
            keys: integers(most: 4),
            offsets: integers(most: 4)
        )
    }

    mutating func marks() -> MarksFields {
        let half = HalfFields(float16: float16Value(), pair: PairFields(first: integer(), second: integer()))
        return MarksFields(
            origin: position(),
            kind: value(),
            half: half,
            enabled: bool(),
            kinds: integers(of: Kind.self, most: 4),
            bytes: integers(most: 4)
        )
    }

    mutating func position() -> Position {
        Position(x: float(), y: float(), z: integer())
    }

    /// The bytes of a table's last array: a few, or as many as make a table
    /// of `empty` bytes without them some bytes shorter or longer than
    /// `limit`, the longest that its offset type addresses, or that of the
    /// message that holds it, and at times exactly as long. Two draws in
    /// `draws` are that long: few of 64 KiB, which take the tests' `Mirror`
    /// long to build and compare.
    mutating func bytes<T: FixedWidthInteger>(ofTableOf empty: Int, around limit: Int, twoIn draws: Int = 8) -> [T] {
        weighted([
            (draws - 2, { $0.integers(most: 4) }),
            (1, { draw in (0..<limit - empty + draw.int(-24...8)).map { _ in draw.integer() } }),
            (1, { draw in (0..<limit - empty).map { _ in draw.integer() } }),
        ])
    }

    /// Levels of 9 bytes while their arrays are empty, at times around the
    /// 255 bytes that their uint8 offsets address
    mutating func levels() -> LevelsFields {
        LevelsFields(base: integer(), counts: integers(most: 4), levels: bytes(ofTableOf: 9, around: 255))
    }

    /// Spans of 36 bytes while their arrays are empty, at times around the
    /// 65,535 bytes that the uint16 offsets of the message that holds them
    /// address, of which the message's other fields take some
    mutating func spans() -> SpansFields {
        SpansFields(
            origin: position(),
            corner: CornerFields(float16: float16Value(), z: integer()),
            samples: doubles(most: 4),
            float16: float16Values(most: 4),
            codes: bytes(ofTableOf: 36 + 64, around: 65_535, twoIn: 128)
        )
    }

    /// Codes of 7 bytes while their arrays are empty, at times around the
    /// 255 bytes that the uint8 offsets of the message that holds them
    /// address, of which the message's other fields take 3 or more
    mutating func codes() -> CodesFields {
        CodesFields(enabled: bool(), pairs: integers(most: 4), bytes: bytes(ofTableOf: 7 + 3, around: 255))
    }

    /// Runs of 14 bytes while their arrays are empty, at times around the
    /// 65,535 bytes that their uint16 offsets address
    mutating func runs() -> RunsFields {
        RunsFields(
            totals: integers(most: 4),
            counts: integers(most: 4),
            levels: bytes(ofTableOf: 14, around: 65_535, twoIn: 128)
        )
    }
}

extension LevelsFields {
    init(reading levels: borrowing Levels) throws(DecodeError) {
        try self.init(base: levels.base, counts: Array(levels.counts), levels: Array(levels.levels))
    }
}

extension NarrowFields {
    init(reading narrow: borrowing Narrow) throws(DecodeError) {
        let (itemsView, rowsView) = (try narrow.items, try narrow.rows)

        var items: [LevelsFields] = []
        for index in itemsView.indices {
            items.append(try LevelsFields(reading: itemsView[index]))
        }
        var rows: [SpansFields] = []
        for index in rowsView.indices {
            rows.append(try SpansFields(reading: rowsView[index]))
        }

        let wide = try narrow.wide
        try self.init(
            levels: LevelsFields(reading: narrow.levels),
            items: items,
            wide: WideFields(base: wide.base, keys: Array(wide.keys), bytes: Array(wide.bytes)),
            spans: SpansFields(reading: narrow.spans),
            rows: rows
        )
    }
}

extension SpansFields {
    init(reading spans: borrowing Spans) throws(DecodeError) {
        let corner = try spans.corner
        try self.init(
            origin: spans.origin,
            corner: CornerFields(float16: corner.float16, z: corner.z),
            samples: Array(spans.samples),
            float16: Array(spans.float16).map { Float($0) },
            codes: Array(spans.codes)
        )
    }
}

extension SmallFields {
    init(reading small: borrowing Small) throws(DecodeError) {
        let view = try small.items
        var items: [CodesFields] = []
        for index in view.indices {
            items.append(try CodesFields(reading: view[index]))
        }

        try self.init(codes: CodesFields(reading: small.codes), items: items)
    }
}

extension CodesFields {
    init(reading codes: borrowing Codes) throws(DecodeError) {
        try self.init(enabled: codes.enabled, pairs: Array(codes.pairs), bytes: Array(codes.bytes))
    }
}

extension WiderFields {
    init(reading wider: borrowing Wider) throws(DecodeError) {
        let view = try wider.rows
        var rows: [RunsFields] = []
        for index in view.indices {
            rows.append(try RunsFields(reading: view[index]))
        }

        try self.init(runs: RunsFields(reading: wider.runs), rows: rows)
    }
}

extension RunsFields {
    init(reading runs: borrowing Runs) throws(DecodeError) {
        try self.init(totals: Array(runs.totals), counts: Array(runs.counts), levels: Array(runs.levels))
    }
}

extension TraceFields {
    init(reading trace: borrowing Trace) throws(DecodeError) {
        let (seriesView, marksView) = (try trace.series, try trace.marks)

        var series: [SeriesFields] = []
        for index in seriesView.indices {
            series.append(try SeriesFields(reading: seriesView[index]))
        }
        var marks: [MarksFields] = []
        for index in marksView.indices {
            marks.append(try MarksFields(reading: marksView[index]))
        }

        let rising = try trace.rising
        let flagged = try trace.flagged
        try self.init(
            summary: SummaryFields(reading: trace.summary),
            name: trace.name,
            series: series,
            marks: marks,
            earlier: Self.earlier(of: trace),
            rising: RisingFields(base: rising.base, small: Array(rising.small), large: Array(rising.large)),
            flagged: FlaggedFields(
                base: flagged.base, values: Array(flagged.values), flags: Array(flagged.flags).map { $0 != 0 })
        )
    }

    private static func earlier(of trace: borrowing Trace) throws(DecodeError) -> SummaryFields? {
        guard let earlier = try trace.earlier else {
            return nil
        }
        return try SummaryFields(reading: earlier)
    }
}

extension SummaryFields {
    init(reading summary: borrowing Summary) throws(DecodeError) {
        try self.init(
            totals: Array(summary.totals),
            counts: Array(summary.counts),
            float16: Array(summary.float16).map { Float($0) },
            levels: Array(summary.levels)
        )
    }
}

extension SeriesFields {
    init(reading series: borrowing Series) throws(DecodeError) {
        try self.init(
            channel: series.channel,
            samples: Array(series.samples),
            timestamps: Array(series.timestamps),
            keys: Array(series.keys),
            offsets: Array(series.offsets)
        )
    }
}

extension MarksFields {
    init(reading marks: borrowing Marks) throws(DecodeError) {
        let half = try marks.half
        let pair = try half.pair
        try self.init(
            origin: marks.origin,
            kind: marks.kind,
            half: HalfFields(float16: half.float16, pair: PairFields(first: pair.first, second: pair.second)),
            enabled: marks.enabled,
            kinds: Array(marks.kinds),
            bytes: Array(marks.bytes)
        )
    }
}

@Suite("Generated tables that end in arrays")
struct ArrayTailsTests {
    // The arrays' bytes aren't zeroed before they're written, so the padding
    // before each must be, whichever of them are empty. The name shifts the
    // tables after it, whose arrays are aligned from their own table's start.
    @Test func writesTheTablesWhicheverArraysAreEmpty() throws {
        let totals: [Int64] = [.min, -1, .max]
        let counts: [UInt32] = [.max, 1, 2]
        let ratios: [Float] = [1, -0.0, .infinity]
        let levels: [Int8] = [-128, 127, -1]
        let samples: [Double] = [-0.0, .nan, .infinity]
        let keys: [UInt64] = [.max, 0, 1]
        let offsets: [Int16] = [.min, -1, .max]

        // The lengths of the four arrays, each of up to 3 elements
        for lengths in 0..<4 * 4 * 4 * 4 {
            let (first, second, third, fourth) = (lengths % 4, lengths / 4 % 4, lengths / 16 % 4, lengths / 64)
            let empty = SeriesFields(channel: 0, samples: [], timestamps: [], keys: [], offsets: [])
            let series = SeriesFields(
                channel: 0xff,
                samples: Array(samples.prefix(first)),
                timestamps: Array(totals.prefix(second)),
                keys: Array(keys.prefix(third)),
                offsets: Array(offsets.prefix(fourth))
            )
            let fields = TraceFields(
                summary: SummaryFields(
                    totals: Array(totals.prefix(first)),
                    counts: Array(counts.prefix(second)),
                    float16: Array(ratios.prefix(third)),
                    levels: Array(levels.prefix(fourth))
                ),
                name: String("shifts".prefix(lengths % 7)),
                series: [empty, series],
                marks: [],
                rising: RisingFields(base: 0, small: [], large: []),
                flagged: FlaggedFields(base: 0, values: [], flags: [])
            )

            let built = try build(fields, layout: Trace.layout, version: nil)
            #expect(try fields.serialize() == built, "arrays of \(first), \(second), \(third) and \(fourth) elements")
        }
    }

    // A table of uint8 offsets and counts in one of uint16 offsets, whose
    // uint32s start at 8, after its three offsets, a uint32 and their count,
    // one of uint32 offsets after it, and one of uint16 offsets, as its
    // parent's, whose float64s start at 32, after 6 bytes of padding
    @Test func writesTablesOfOtherOffsetTypesWithOffsetsAndCountsOfTheirOwn() throws {
        let levels = LevelsFields(base: 1, counts: [2], levels: [-3, 4])
        let spans = SpansFields(
            origin: Position(x: 1, y: 2, z: 3),
            corner: CornerFields(float16: 0.5, z: 4),
            samples: [1],
            float16: [-2],
            codes: [9]
        )
        let fields = NarrowFields(
            levels: levels,
            items: [levels, LevelsFields(base: 0, counts: [], levels: [])],
            wide: WideFields(base: 5, keys: [6], bytes: [7]),
            spans: spans,
            rows: [spans]
        )

        let levelsBytes: [UInt8] = [3, 7, 12, 1, 0, 0, 0, 1, 2, 0, 0, 0, 2, 253, 4]
        let emptyBytes: [UInt8] = [3, 7, 8, 0, 0, 0, 0, 0, 0]
        let wideBytes: [UInt8] =
            [12, 0, 0, 0, 16, 0, 0, 0, 24, 0, 0, 0, 5, 0, 0, 0, 1, 0, 0, 0, 6, 0, 0, 0, 1, 0, 0, 0, 7]
        // Its five offsets, a position, a corner of two uint8 offsets, and
        // each array after its count of 2 bytes
        let spansOffsets: [UInt8] = [10, 0, 19, 0, 30, 0, 40, 0, 44, 0]
        let origin: [UInt8] = [0, 0, 0x80, 0x3f, 0, 0, 0, 0x40, 3]
        let corner: [UInt8] = [2, 4, 0, 0x38, 4]
        let samples: [UInt8] = [0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f]
        let rest: [UInt8] = [1, 0, 0, 0xc0, 1, 0, 9]
        let spansBytes = spansOffsets + origin + corner + samples + rest
        // Each table padded to the largest alignment of its arrays, from the
        // root's start: the levels after the root's five offsets and 2
        // bytes of padding, and the items unpadded, after their count and
        // ends. Each part has its type, which Swift 6.2 doesn't otherwise
        // infer for the sum in reasonable time.
        let offsets: [UInt8] = [12, 0, 27, 0, 60, 0, 96, 0, 143, 0, 0, 0]
        let countAndEnds: [UInt8] = [2, 0, 21, 0, 30, 0]
        let padding: [UInt8] = [0, 0, 0]
        let spansPadding: [UInt8] = [0, 0, 0, 0, 0, 0, 0]
        let rows: [UInt8] = [1, 0, 51, 0]
        let first = offsets + levelsBytes + countAndEnds + levelsBytes + emptyBytes + padding + wideBytes
        let expected = first + spansPadding + spansBytes + rows + spansBytes

        #expect(try fields.serialize() == expected)
        #expect(try build(fields, layout: Narrow.layout, version: nil) == expected)
    }

    // Tables of uint8 offsets in one of uint8 offsets, whose uint16s start
    // at 6, after a byte of padding, and of uint16 offsets in one of uint32
    // offsets, without fields before their arrays
    @Test func writesTablesOfUint8AndUint16OffsetsInTablesOfTheSameAndOfUint32Offsets() throws {
        let codes = CodesFields(enabled: true, pairs: [0x0102], bytes: [-1])
        let small = SmallFields(codes: codes, items: [CodesFields(enabled: false, pairs: [], bytes: []), codes])

        let codesBytes: [UInt8] = [3, 5, 8, 1, 0, 1, 2, 1, 1, 255]
        let emptyCodes: [UInt8] = [3, 5, 6, 0, 0, 0, 0]
        let smallOffsets: [UInt8] = [2, 12]
        let smallEnds: [UInt8] = [2, 10, 20]
        let expectedSmall = smallOffsets + codesBytes + smallEnds + emptyCodes + codesBytes

        #expect(try small.serialize() == expectedSmall)
        #expect(try build(small, layout: Small.layout, version: nil) == expectedSmall)

        let runs = RunsFields(totals: [-2], counts: [3], levels: [4, -5])
        let wider = WiderFields(runs: runs, rows: [runs])

        let runsOffsets: [UInt8] = [6, 0, 18, 0, 24, 0]
        let totals: [UInt8] = [1, 0, 254, 255, 255, 255, 255, 255, 255, 255]
        let counts: [UInt8] = [0, 0, 1, 0, 3, 0, 0, 0]
        let runsLevels: [UInt8] = [2, 0, 4, 251]
        let runsBytes = runsOffsets + totals + counts + runsLevels
        // The runs' int64s are 8 from their table's start, which is 8 from
        // the root's, and the row's 44, unpadded
        let widerOffsets: [UInt8] = [8, 0, 0, 0, 36, 0, 0, 0]
        let widerEnds: [UInt8] = [1, 0, 0, 0, 36, 0, 0, 0]
        let expectedWider = widerOffsets + runsBytes + widerEnds + runsBytes

        #expect(try wider.serialize() == expectedWider)
        #expect(try build(wider, layout: Wider.layout, version: nil) == expectedWider)
    }

    // The padding before each array of a table of uint8 or uint16 offsets
    // is zeroed, and its count is as wide as its offsets, whichever of its
    // arrays are empty, in a field and in a vector's items
    @Test func writesTablesOfNarrowOffsetsWhicheverArraysAreEmpty() throws {
        let doubles: [Double] = [-0.0, .nan, .infinity]
        let ratios: [Float] = [1, -0.0, .infinity]
        let totals: [Int64] = [.min, -1, .max]
        let counts: [UInt32] = [.max, 1, 2]
        let pairs: [UInt16] = [.max, 1, 0x0102]
        let levels: [Int8] = [-128, 127, -1]
        let bytes: [UInt8] = [.max, 1, 2]
        let origin = Position(x: -0.0, y: .infinity, z: .max)
        let corner = CornerFields(float16: -0.0, z: .max)

        // The lengths of three arrays, each of up to 3 elements
        for lengths in 0..<4 * 4 * 4 {
            let (first, second, third) = (lengths % 4, lengths / 4 % 4, lengths / 16)
            let description: Comment = "arrays of \(first), \(second) and \(third) elements"

            let level = LevelsFields(
                base: .max, counts: Array(counts.prefix(first)), levels: Array(levels.prefix(second)))
            let span = SpansFields(
                origin: origin,
                corner: corner,
                samples: Array(doubles.prefix(first)),
                float16: Array(ratios.prefix(second)),
                codes: Array(bytes.prefix(third))
            )
            let narrow = NarrowFields(
                levels: level,
                items: [LevelsFields(base: 0, counts: [], levels: []), level],
                wide: WideFields(base: .max, keys: Array(counts.prefix(second)), bytes: Array(bytes.prefix(third))),
                spans: span,
                rows: [SpansFields(origin: origin, corner: corner, samples: [], float16: [], codes: []), span]
            )
            #expect(try narrow.serialize() == build(narrow, layout: Narrow.layout, version: nil), description)

            let code = CodesFields(
                enabled: true, pairs: Array(pairs.prefix(first)), bytes: Array(levels.prefix(second)))
            let small = SmallFields(codes: code, items: [CodesFields(enabled: false, pairs: [], bytes: []), code])
            #expect(try small.serialize() == build(small, layout: Small.layout, version: nil), description)

            let run = RunsFields(
                totals: Array(totals.prefix(first)),
                counts: Array(counts.prefix(second)),
                levels: Array(levels.prefix(third))
            )
            let wider = WiderFields(runs: run, rows: [RunsFields(totals: [], counts: [], levels: []), run])
            #expect(try wider.serialize() == build(wider, layout: Wider.layout, version: nil), description)
        }
    }

    // A table whose offset type differs from its parent's is written up to
    // the length that its own addresses, 255 bytes or 65,535, where its last
    // array's count and offset are the largest that fit, and fails a byte
    // longer, with its last field, its length and its offset type, as one
    // written field by field does, in a field and as a vector's item
    @Test(arguments: [false, true])
    func writesATableUpToTheLimitOfItsOwnOffsetTypeAndFailsAByteLonger(asItem: Bool) throws {
        // Levels of 9 bytes while their arrays are empty, with a uint32
        func narrow(levels count: Int) -> NarrowFields {
            let empty = LevelsFields(base: 0, counts: [], levels: [])
            let levels = LevelsFields(base: 1, counts: [2], levels: Array(repeating: -3, count: count))
            return NarrowFields(
                levels: asItem ? empty : levels,
                items: asItem ? [empty, levels] : [],
                wide: WideFields(base: 0, keys: [], bytes: []),
                spans: SpansFields(
                    origin: Position(x: 0, y: 0, z: 0),
                    corner: CornerFields(float16: 0, z: 0),
                    samples: [],
                    float16: [],
                    codes: []
                ),
                rows: []
            )
        }

        let longestNarrow = narrow(levels: 255 - 13)
        let narrowBytes = try longestNarrow.serialize()
        #expect(try narrowBytes == build(longestNarrow, layout: Narrow.layout, version: nil))
        try withSpan(of: narrowBytes) { bytes throws in
            let read = Narrow(bytes)
            let levels = asItem ? try read.items[1] : try read.levels
            // The table's start, by its field's offset or the end of the
            // item before it, of the root's uint16s, and its end
            let start = try asItem ? TableReader(bytes, layout: Narrow.layout).rootOffset(1) + 6 + 9 : 12
            #expect(try levels.levels.count == 255 - 13)
            #expect(narrowBytes[start + 2] == 12)
            #expect(narrowBytes[start + 12] == 255 - 13)
            #expect(sameValues(try NarrowFields(reading: read), longestNarrow))
        }
        #expect(throws: BuildError.tooLong(index: 2, length: 256, offsetType: .uint8)) {
            try narrow(levels: 256 - 13).serialize()
        }

        // Runs of 14 bytes while their arrays are empty
        func wider(levels count: Int) -> WiderFields {
            let empty = RunsFields(totals: [], counts: [], levels: [])
            let runs = RunsFields(totals: [], counts: [], levels: Array(repeating: -3, count: count))
            return WiderFields(runs: asItem ? empty : runs, rows: asItem ? [empty, runs] : [])
        }

        let longestWider = wider(levels: 65_535 - 14)
        let widerBytes = try longestWider.serialize()
        #expect(try widerBytes == build(longestWider, layout: Wider.layout, version: nil))
        try withSpan(of: widerBytes) { bytes throws in
            // After the root's two offsets, or the vector's count and ends,
            // of the root's uint32s, and the item before it
            let start = try asItem ? TableReader(bytes).rootOffset(1) + 12 + 14 : 8
            #expect(Array(widerBytes[(start + 4)...].prefix(2)) == [12, 0])
            #expect(Array(widerBytes[(start + 12)...].prefix(2)) == [0xf1, 0xff])
            #expect(sameValues(try WiderFields(reading: Wider(bytes)), longestWider))
        }
        #expect(throws: BuildError.tooLong(index: 2, length: 65_536, offsetType: .uint16)) {
            try wider(levels: 65_536 - 14).serialize()
        }
    }

    // A table of its parent's offset type has no limit of its own: it's
    // written while the message that holds it is no longer than their offset
    // type addresses, and the message fails a byte longer, with its own last
    // field and length, in a field and as a vector's item
    @Test(arguments: [false, true])
    func writesATableOfItsParentsOffsetTypeUpToTheLimitOfTheMessage(asItem: Bool) throws {
        func small(bytes count: Int) -> SmallFields {
            let empty = CodesFields(enabled: false, pairs: [], bytes: [])
            let codes = CodesFields(enabled: true, pairs: [1], bytes: Array(repeating: -3, count: count))
            return SmallFields(codes: asItem ? empty : codes, items: asItem ? [empty, codes] : [])
        }

        let emptySmall = try small(bytes: 0).serialize().count
        let longestSmall = small(bytes: 255 - emptySmall)
        let smallBytes = try longestSmall.serialize()
        #expect(smallBytes.count == 255)
        #expect(try smallBytes == build(longestSmall, layout: Small.layout, version: nil))
        try withSpan(of: smallBytes) { bytes throws in
            #expect(sameValues(try SmallFields(reading: Small(bytes)), longestSmall))
        }
        #expect(throws: BuildError.tooLong(index: 1, length: 256, offsetType: .uint8)) {
            try small(bytes: 256 - emptySmall).serialize()
        }

        func narrow(codes count: Int) -> NarrowFields {
            let origin = Position(x: 1, y: 2, z: 3)
            let corner = CornerFields(float16: 0.5, z: 4)
            let empty = SpansFields(origin: origin, corner: corner, samples: [], float16: [], codes: [])
            let spans = SpansFields(
                origin: origin,
                corner: corner,
                samples: [1],
                float16: [-2],
                codes: Array(repeating: 9, count: count)
            )
            return NarrowFields(
                levels: LevelsFields(base: 0, counts: [], levels: []),
                items: [],
                wide: WideFields(base: 0, keys: [], bytes: []),
                spans: asItem ? empty : spans,
                rows: asItem ? [empty, spans] : []
            )
        }

        let emptyNarrow = try narrow(codes: 0).serialize().count
        let longestNarrow = narrow(codes: 65_535 - emptyNarrow)
        let narrowBytes = try longestNarrow.serialize()
        #expect(narrowBytes.count == 65_535)
        #expect(try narrowBytes == build(longestNarrow, layout: Narrow.layout, version: nil))
        try withSpan(of: narrowBytes) { bytes throws in
            #expect(sameValues(try NarrowFields(reading: Narrow(bytes)), longestNarrow))
        }
        #expect(throws: BuildError.tooLong(index: 4, length: 65_536, offsetType: .uint16)) {
            try narrow(codes: 65_536 - emptyNarrow).serialize()
        }
    }

    // Series that share one array of samples make a message of 4 GiB, a byte
    // longer than uint32 offsets address, without as much memory. It fails
    // before it allocates the table, with the length of all its fields.
    @Test func failsForATableOfArraysAByteTooLongForItsOffsets() throws {
        let length: UInt64 = 1 << 32
        let samples = [Double](repeating: 0, count: 1 << 17)
        func fields(samples: [Double], flags: Int) -> TraceFields {
            let series = SeriesFields(channel: 0, samples: samples, timestamps: [], keys: [], offsets: [])
            return TraceFields(
                summary: SummaryFields(totals: [], counts: [], float16: [], levels: []),
                name: "",
                series: Array(repeating: series, count: 4095),
                marks: [],
                rising: RisingFields(base: 0, small: [], large: []),
                flagged: FlaggedFields(base: 0, values: [], flags: Array(repeating: false, count: flags))
            )
        }

        let empty = UInt64(try fields(samples: [], flags: 0).serialize().count)
        let rest = length - empty - 4095 * UInt64(samples.count) * 8

        #expect(throws: BuildError.tooLong(index: 6, length: length, offsetType: .uint32)) {
            try fields(samples: samples, flags: Int(rest)).serialize()
        }
    }
}
