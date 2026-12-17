import Foundation
import Harness

/// One process's rounds in the schema of typescript/benchmarks/report.
struct Run: Encodable {
    let schema = 2
    let revision: String
    let build: String
    let suite: String
    let runtime: Runtime
    let options: Timing
    let load: [String]
    let groups: [Group]

    struct Runtime: Encodable {
        let name = "Swift"
        let version: String
        let platform: String
        let arch: String
        let cpus: Int
    }

    struct Timing: Encodable {
        let rounds: Int
        let warmupRounds: Int
        let sampleTime: Double
    }

    struct Group: Encodable {
        let name: String
        let variants: [RecordedVariant]
    }

    struct RecordedVariant: Encodable {
        let name: String
        let aa: Bool
        let repetitions: Int
        let samples: [Double]
        let positions: [Int]
        let heapBytes: Double?
        let allocations: Double?

        init(_ value: Harness.Measurement) {
            name = value.name
            aa = value.aa
            repetitions = value.repetitions
            samples = value.samples
            positions = value.positions
            heapBytes = value.allocated?.bytes
            allocations = value.allocated?.allocations
        }
    }

    init(suite: String, options: Options, load: [String], results: [BenchmarkResult]) {
        let process = ProcessInfo.processInfo
        let environment = process.environment
        revision = environment["TAFLA_REVISION"] ?? ""
        build = environment["TAFLA_BUILD"] ?? ""
        self.suite = suite
        // The compiler on PATH may differ from the one that built this binary.
        runtime = Runtime(
            version: environment["TAFLA_SWIFT_VERSION"] ?? "unknown",
            platform: platform(), arch: architecture(), cpus: process.activeProcessorCount)
        let (seconds, attoseconds) = options.sampleTime.components
        self.options = Timing(
            rounds: options.rounds, warmupRounds: options.warmupRounds,
            sampleTime: Double(seconds) * 1000 + Double(attoseconds) / 1e15)
        self.load = load
        groups = results.map { Group(name: $0.name, variants: $0.measurements.map(RecordedVariant.init)) }
    }
}
