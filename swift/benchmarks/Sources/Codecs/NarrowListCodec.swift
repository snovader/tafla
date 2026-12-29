// The vector of nested tables with narrow offsets, which only tafla-gen's
// code writes and reads: the items and values of the vector of nested tables,
// in a table of uint16 offsets whose items, and their pairs, have uint8
// offsets. An item of another offset type than its vector's table is read
// within its own bytes, up to its end, rather than in place.

import GeneratedTafla
import Workloads

extension TaflaGenCodec {
    public func serializeNarrowList(_ list: List) throws -> [UInt8] {
        let items = list.items.map { item in
            NarrowItemFields(value: item.value, pair: NarrowPairFields(first: item.first, second: item.second))
        }

        return try NarrowItemListFields(items: items).serialize()
    }

    public func deserializeNarrowList(_ bytes: [UInt8]) throws -> List {
        let vector = try NarrowItemList(bytes.span.bytes).items

        var items: [Workloads.Item] = []
        items.reserveCapacity(vector.count)
        for index in vector.indices {
            let item = try vector[index]
            let pair = try item.pair
            items.append(Workloads.Item(value: try item.value, first: try pair.first, second: try pair.second))
        }

        return List(items: items)
    }

    /// Sums the last item of the vector, as `lastTable(_:)` sums the last of
    /// the vector with `uint32` offsets
    public func lastNarrowTable(_ bytes: [UInt8]) throws -> Double {
        let items = try NarrowItemList(bytes.span.bytes).items
        guard let last = items.indices.last else {
            throw NoItems()
        }

        return try sumNarrowTable(items[last])
    }

    /// Sums every item of the vector, in order
    public func everyNarrowTable(_ bytes: [UInt8]) throws -> Double {
        let items = try NarrowItemList(bytes.span.bytes).items

        var sum = 0.0
        for index in items.indices {
            sum += try sumNarrowTable(items[index])
        }

        return sum
    }

    func sumNarrowTable(_ item: NarrowItem) throws -> Double {
        let pair = try item.pair

        return sumItem(try item.value, try pair.first, try pair.second)
    }
}
