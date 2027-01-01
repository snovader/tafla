import Foundation
import Tafla
import Testing

// The examples of README.md, which write a table and read it back, record
// nested tables in place, leave a field out, and write an aligned vector
// without a builder

@Suite("Example")
struct ExampleTests {
    // A format's header, shared by its writer and its readers
    let layout = TableLayout(sized: true, version: 1)
    let formatVersion: UInt32 = 1

    func write() throws -> [UInt8] {
        var series = try TableBuilder(fields: 2)
        try series.setUInt32Array([0, 86_400])
        try series.setFloat32Array([21.75, 18.5])

        var builder = try TableBuilder(fields: 3, layout: layout)
        try builder.setFloat64(59.3293)
        try builder.setString("Europe/Stockholm")
        try builder.setTable(.builder(series))  // written straight into the table
        return try builder.bytes()
    }

    @Test func readsData() throws {
        let data = Data(try write())

        let reader = TableReader(data.bytes, layout: layout)  // a view of data's bytes
        let version = try reader.version
        guard version == formatVersion else {
            throw DecodeError.unsupportedVersion(version: version, supported: formatVersion)
        }

        let timeZone = try reader.string(at: reader.rootOffset(1))  // a String of its own
        let table = try reader.rootOffset(2)
        let values = try reader.float32Array(at: reader.fieldOffset(1, inTableAt: table))  // ArrayView<Float>
        let second = values[1]  // read in place
        let copy = Array(values)  // [Float], which can outlive data

        #expect(timeZone == "Europe/Stockholm")
        #expect(second == 18.5)
        #expect(copy == [21.75, 18.5])
        #expect(values.span?[0] == (isLittleEndianHost ? 21.75 : nil))
    }

    // An array's span is available from Apple's systems of 2025 on, and an
    // array slice's on every system
    @Test func readsAnArray() throws {
        let bytes = try write()
        let all = bytes[...]

        let reader = TableReader(all.span.bytes, layout: layout)
        #expect(try reader.float64(at: reader.rootOffset(0)) == 59.3293)

        if #available(macOS 26, iOS 26, tvOS 26, watchOS 26, visionOS 26, *) {
            let reader = TableReader(bytes.span.bytes, layout: layout)
            #expect(try reader.string(at: reader.rootOffset(1)) == "Europe/Stockholm")
        }
    }

    // The example's table, with its nested table recorded in place, is the
    // same table
    @Test func recordsTheNestedTableInPlace() throws {
        var builder = try TableBuilder(fields: 3, layout: layout)
        try builder.setFloat64(59.3293)
        try builder.setString("Europe/Stockholm")
        try builder.setTable(fields: 2) { series throws(BuildError) in
            try series.setUInt32Array([0, 86_400])
            try series.setFloat32Array([21.75, 18.5])
        }

        #expect(try builder.bytes() == write())
    }

    @Test func leavesAFieldOut() throws {
        var builder = try TableBuilder(fields: 2)
        try builder.setFloat64(59.3293)
        try builder.setAbsent()  // the time zone, left out
        let data = Data(try builder.bytes())

        let reader = TableReader(data.bytes)
        let field = try reader.rootOffset(1)  // 0
        let timeZone = try field == 0 ? nil : reader.string(at: field)  // nil

        #expect(field == 0)
        #expect(timeZone == nil)
        #expect(try reader.float64(at: reader.rootOffset(0)) == 59.3293)
    }

    @Test func recordsAVectorInPlace() throws {
        let readings: [(time: UInt32, value: Float)] = [(0, 21.75), (86_400, 18.5)]

        var list = try TableBuilder(fields: 1)
        try list.setVector(count: readings.count, fields: 2) { index, item throws(BuildError) in
            try item.setUInt32(readings[index].time)
            try item.setFloat32(readings[index].value)
        }

        var items: [NestedTable] = []
        for reading in readings {
            var item = try TableBuilder(fields: 2)
            try item.setUInt32(reading.time)
            try item.setFloat32(reading.value)
            items.append(.builder(item))
        }
        var fromBuilders = try TableBuilder(fields: 1)
        try fromBuilders.setVector(items)

        #expect(try list.bytes() == fromBuilders.bytes())
    }

    // The sizer's addTable(alignment:) before each item counts the padding
    // that the writer's calls write, so that each item's float64s are
    // aligned from the table's start, as setVector(_:alignment:) writes them
    @Test func writesAnAlignedVectorWithoutABuilder() throws {
        let series: [[Double]] = [[21.75], [], [18.5, 19.25]]

        var sizer = try TableSizer(fields: 1)
        sizer.addVector(count: series.count)
        for values in series {
            sizer.addTable(alignment: .eight)
            let parent = sizer.startTable(fields: 1)
            sizer.addFloat64Array(count: values.count)
            sizer.endTable(parent)
        }

        let bytes = try sizer.bytes { writer in
            let vector = writer.setVector(0, count: series.count, alignment: .eight)
            for (index, values) in series.enumerated() {
                let parent = writer.startTable(fields: 1)
                writer.setFloat64Array(0, values)
                writer.endTable(parent)
                writer.setItemEnd(vector, item: index, count: series.count, alignment: .eight)
            }
        }

        var items: [NestedTable] = []
        for values in series {
            var item = try TableBuilder(fields: 1)
            try item.setFloat64Array(values)
            items.append(.builder(item))
        }
        var builder = try TableBuilder(fields: 1)
        try builder.setVector(items, alignment: .eight)
        #expect(try builder.bytes() == bytes)

        // After the offset, 4 bytes of padding, and the count and three
        // ends: each item of an offset, a count and its float64s
        let starts = try withSpan(of: bytes) { span throws in
            let reader = TableReader(span)
            let vector = try reader.vector(at: reader.rootOffset(0))

            return try vector.indices.map { index in
                span.byteOffsets(of: try vector.item(at: index))!.lowerBound
            }
        }
        #expect(starts == [24, 40, 48])
        #expect(bytes.count == 48 + 8 + 16)
    }
}
