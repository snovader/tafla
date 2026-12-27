import GeneratedArrayTails
import Tafla
import Testing

// The code generated from Tests/array_tails.tafla, whose nested tables end in
// arrays of numbers: it reserves such a table whole where the schema fixes
// the padding before each array, and stores each array where the one before
// it ends. A table of another offset type than uint32, or than a table that
// holds it, isn't reserved whole, since such a table stores uint32 offsets
// and counts: `Narrow` holds them, written field by field.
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
                wide: WideFields(base: draw.integer(), keys: draw.integers(most: 4), bytes: draw.integers(most: 4))
            )
        },
        read: { bytes throws(DecodeError) in
            let narrow = Narrow(bytes)
            let view = try narrow.items
            var items: [LevelsFields] = []
            for index in view.indices {
                items.append(try LevelsFields(reading: view[index]))
            }

            let wide = try narrow.wide
            return try NarrowFields(
                levels: LevelsFields(reading: narrow.levels),
                items: items,
                wide: WideFields(base: wide.base, keys: Array(wide.keys), bytes: Array(wide.bytes))
            )
        }
    ),
]

let arrayTailsStructs = [StructCase("array_tails.Position", Position.self, size: 9) { $0.position() }]

extension TraceFields: GeneratedFields {}
extension NarrowFields: GeneratedFields {}

extension LevelsFields: OffsetTypeFields {
    static let offsetType = OffsetType.uint8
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

    mutating func levels() -> LevelsFields {
        LevelsFields(base: integer(), counts: integers(most: 4), levels: integers(most: 4))
    }
}

extension LevelsFields {
    init(reading levels: borrowing Levels) throws(DecodeError) {
        try self.init(base: levels.base, counts: Array(levels.counts), levels: Array(levels.levels))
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
    // and one of uint32 offsets after it, each written field by field
    @Test func writesTablesOfOtherOffsetTypesFieldByField() throws {
        let levels = LevelsFields(base: 1, counts: [2], levels: [-3, 4])
        let fields = NarrowFields(
            levels: levels,
            items: [levels, LevelsFields(base: 0, counts: [], levels: [])],
            wide: WideFields(base: 5, keys: [6], bytes: [7])
        )

        let levelsBytes: [UInt8] = [3, 7, 12, 1, 0, 0, 0, 1, 2, 0, 0, 0, 2, 253, 4]
        let emptyBytes: [UInt8] = [3, 7, 8, 0, 0, 0, 0, 0, 0]
        let wideBytes: [UInt8] =
            [12, 0, 0, 0, 16, 0, 0, 0, 24, 0, 0, 0, 5, 0, 0, 0, 1, 0, 0, 0, 6, 0, 0, 0, 1, 0, 0, 0, 7]
        // Each table padded to 4, the largest alignment of its arrays, from
        // the root's start: the levels after the root's three offsets and 2
        // bytes of padding, and the items unpadded, after their count and
        // ends. Each part has its type, which Swift 6.2 doesn't otherwise
        // infer for the sum in reasonable time.
        let offsets: [UInt8] = [8, 0, 23, 0, 56, 0, 0, 0]
        let countAndEnds: [UInt8] = [2, 0, 21, 0, 30, 0]
        let padding: [UInt8] = [0, 0, 0]
        let expected = offsets + levelsBytes + countAndEnds + levelsBytes + emptyBytes + padding + wideBytes

        #expect(try fields.serialize() == expected)
        #expect(try build(fields, layout: Narrow.layout, version: nil) == expected)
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
