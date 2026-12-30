// The vectors of series, which only tafla-gen's code writes and reads: a
// table holding a vector of tables, each an array of eight float64s and a
// uint8 after it, which makes the table 81 bytes long. In the first, the
// items follow one another, so that most of their arrays lie unaligned. The
// second is the shared schema's `AlignedSeriesList`, whose vector is
// `(aligned)`: each item is padded to start at a multiple of 8 from the
// message's start, so that every array is aligned where the message is.
//
// The two differ in the schema alone, so each is written and read by the
// same calls, with a loop of its own.

import GeneratedTafla
import Tafla
import Workloads

extension TaflaGenCodec {
    public func serializeSeriesList(_ list: Workloads.SeriesList) throws -> [UInt8] {
        try SeriesListFields(series: seriesFields(of: list)).serialize()
    }

    public func deserializeSeriesList(_ bytes: [UInt8]) throws -> Workloads.SeriesList {
        try readSeries(GeneratedTafla.SeriesList(bytes.span.bytes).series)
    }

    /// Sums the array of the last series alone, which a reader finds without
    /// reading the others
    public func lastSeries(_ bytes: [UInt8]) throws -> Double {
        let series = try GeneratedTafla.SeriesList(bytes.span.bytes).series
        guard let last = series.indices.last else {
            throw NoItems()
        }

        return sumValues(try series[last].values)
    }

    /// Sums the array of every series, in order
    public func everySeries(_ bytes: [UInt8]) throws -> Double {
        let series = try GeneratedTafla.SeriesList(bytes.span.bytes).series

        var sum = 0.0
        for index in series.indices {
            sum += sumValues(try series[index].values)
        }

        return sum
    }

    public func serializeAlignedSeriesList(_ list: Workloads.SeriesList) throws -> [UInt8] {
        try AlignedSeriesListFields(series: seriesFields(of: list)).serialize()
    }

    public func deserializeAlignedSeriesList(_ bytes: [UInt8]) throws -> Workloads.SeriesList {
        try readSeries(AlignedSeriesList(bytes.span.bytes).series)
    }

    /// Sums the array of the last series of the aligned vector, as
    /// `lastSeries(_:)` sums the last of the other
    public func lastAlignedSeries(_ bytes: [UInt8]) throws -> Double {
        let series = try AlignedSeriesList(bytes.span.bytes).series
        guard let last = series.indices.last else {
            throw NoItems()
        }

        return sumValues(try series[last].values)
    }

    /// Sums the array of every series of the aligned vector, in order
    public func everyAlignedSeries(_ bytes: [UInt8]) throws -> Double {
        let series = try AlignedSeriesList(bytes.span.bytes).series

        var sum = 0.0
        for index in series.indices {
            sum += sumValues(try series[index].values)
        }

        return sum
    }

    /// Whether the array of every series of the aligned vector is read in
    /// place as a `Span`, as it is where the bytes are aligned to 8 in
    /// memory, on a little-endian host
    public func readsEveryAlignedSeriesInPlace(_ bytes: [UInt8]) throws -> Bool {
        let series = try AlignedSeriesList(bytes.span.bytes).series

        for index in series.indices where try series[index].values.span == nil {
            return false
        }

        return true
    }

    /// The generated fields of each series, collected in each call, as those
    /// of the vector of nested tables are
    func seriesFields(of list: Workloads.SeriesList) -> [SeriesFields] {
        list.series.map { SeriesFields(values: $0.values, id: $0.id) }
    }

    /// Every field of every series of either vector, whose items are the
    /// same table
    func readSeries(_ vector: borrowing SeriesVector) throws -> Workloads.SeriesList {
        var series: [Workloads.Series] = []
        series.reserveCapacity(vector.count)
        for index in vector.indices {
            let item = try vector[index]
            series.append(Workloads.Series(values: Array(try item.values), id: try item.id))
        }

        return Workloads.SeriesList(series: series)
    }

    /// Sums an array's values in order: through its `Span` where its bytes
    /// are aligned in memory, and otherwise through the view, which loads
    /// each element unaligned. Neither copies the array.
    func sumValues(_ values: borrowing ArrayView<Double>) -> Double {
        var sum = 0.0
        if let span = values.span {
            for index in span.indices {
                sum += span[index]
            }
        } else {
            for index in values.indices {
                sum += values[index]
            }
        }

        return sum
    }
}
