import Foundation
import Harness
import Reporting
import Testing

// The macOS allocation counter is process-wide. Run these measurements serially.
@Suite(.serialized)
struct HarnessTests {
    @Test(arguments: 1...8)
    func balancesPositionsAndPredecessors(_ count: Int) throws {
        let variants = (0..<count).map { index in
            Variant(name: String(index)) { calls in
                for i in 0..<calls { keep(i) }
            }
        }
        let options = Options(rounds: 5, warmupRounds: 1, sampleTime: .microseconds(20))
        let results = try measure(variants, options: options)
        let total = count + 1
        try #require(results.count == total)
        #expect(results.filter(\.aa).map(\.name) == ["0 A/A"])
        let rounds = results[0].samples.count
        #expect(rounds >= options.rounds)
        #expect(rounds.isMultiple(of: total.isMultiple(of: 2) ? total : 2 * total))
        var orders = Array(repeating: Array(repeating: -1, count: total), count: rounds)
        for (index, result) in results.enumerated() {
            #expect(result.repetitions > 0)
            #expect(result.samples.count == rounds)
            try #require(result.positions.count == rounds)
            var positions = Array(repeating: 0, count: total)
            for (round, position) in result.positions.enumerated() {
                try #require(positions.indices.contains(position))
                try #require(orders[round][position] == -1)
                orders[round][position] = index
                positions[position] += 1
            }
            #expect(positions.allSatisfy { $0 == rounds / total })
        }
        var follows = Array(repeating: Array(repeating: 0, count: total), count: total)
        for order in orders {
            for (before, after) in zip(order, order.dropFirst()) { follows[before][after] += 1 }
        }
        for i in results.indices {
            for j in results.indices {
                #expect(follows[i][j] == (i == j ? 0 : rounds / total))
            }
        }
    }

    @Test func writesRoundsForTheReporter() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let arguments = try Arguments(["--quick", "--json", file.path])
        var benchmarks: [Benchmark] = []
        benchmarks.add("record", "base") { calls in
            for i in 0..<calls { keep(i) }
        }
        try run(benchmarks, suite: "comparison", arguments: arguments, reference: "base")

        let data = try Data(contentsOf: file)
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["schema"] as? Int == 2)
        let groups = try #require(json["groups"] as? [[String: Any]])
        let variants = try #require(groups.first?["variants"] as? [[String: Any]])
        try #require(variants.count == 2)
        #expect(variants[1]["aa"] as? Bool == true)
        #expect(variants[1]["positions"] as? [Int] == [1, 0])
        #expect((variants[1]["samples"] as? [Double])?.count == 2)
        #if canImport(Darwin)
            #expect(variants[1]["allocations"] != nil)
        #else
            #expect(variants[1]["allocations"] == nil)
        #endif
    }
}
