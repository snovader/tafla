// The builders suite's shapes are written alike from builders and in place,
// read back as the shapes, and are of the lengths that their definitions
// make them, so that the languages' builders suites time the same work

import Codecs
import Foundation
import Testing

/// Each shape and its byte length: a chain's tables of a 100-byte string,
/// a tree's nodes and leaves, and the vectors' ends and items. The vector
/// that the builder rejects writes no bytes.
@Test(
    arguments: [
        ("chain of 10 tables", 1_228),
        ("chain of 200 tables", 22_508),
        ("chain of 400 tables", 44_908),
        ("deep tree (depth 12, fanout 2)", 294_888),
        ("wide tree (depth 4, fanout 10)", 542_216),
        ("vector of 100,000 tables of a uint32", 1_200_008),
        ("vector of 5,000 tables of a string", 1_600_008),
        ("vector of 5,000 tables of 32 B", 180_008),
        ("vector of 1,000 tables of 512 B", 516_008),
        ("rejected vector of 2,000 tables of 1,000 B", 0),
    ] as [(String, Int)]
)
func writesTheSameBytesFromBuildersAndInPlace(name: String, length: Int) async throws {
    let shape = try #require(builderShapes.first { $0.name == name })
    let bytes = try await onMainThreadsStack {
        try checkBuilderShape(shape)
    }

    #expect(bytes.count == length)
}

@Test func timesEveryShape() {
    #expect(builderShapes.count == 10)
}

@Test func keepsTheLongShapesOutOfTheDefaultRun() {
    let long = builderShapes.filter(\.isLong).map(\.name)
    #expect(long == ["vector of 100,000 tables of a uint32"])
}

/// Returns what `body` returns on a thread of its own with 8 MiB of stack,
/// as the suite's main thread has. Each table nested in place is a call of
/// its fill closure within its parent's. On the 512 KiB of the threads that
/// run tests, a debug build overflows writing in place a chain of 200
/// tables, where 150 fit, and writing from builders from about 400. A
/// release build writes in place 500 deep and overflows at 1,000, so the
/// chain of 400 would fit there, but not in a debug build's tests.
func onMainThreadsStack<T: Sendable>(_ body: @escaping @Sendable () throws -> T) async throws -> T {
    try await withCheckedThrowingContinuation { continuation in
        let thread = Thread {
            continuation.resume(with: Result(catching: body))
        }
        thread.stackSize = 8 << 20
        thread.start()
    }
}
