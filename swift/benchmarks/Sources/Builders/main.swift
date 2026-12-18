// Times how TableBuilder writes builders nested in builders: chains, trees,
// vectors of many builders and padded nesting, and tables of arrays, strings
// and scalars, each from a builder of each table and in place, interleaved,
// and prints each shape's fastest call, its ratio to the builders', the
// median call and what a call allocates, and then the tables' sizes, 0 for
// the vector that the builder rejects. README.md describes the suite.
//
//     swift run -c release Builders [--long] [--run regex] [--rounds n] [--warmup n] [--sample ms] [--quick] [--json path]
//
// --long times the vector of 100,000 tables too.

import Codecs
import Foundation
import Harness
import Reporting
import Workloads

let long = CommandLine.arguments.contains("--long")
let arguments = try Arguments(CommandLine.arguments.dropFirst().filter { $0 != "--long" })
let shapes = builderShapes.filter { long || !$0.isLong }

var benchmarks: [Benchmark] = []
do {
    for shape in shapes {
        try addShape(shape, to: &benchmarks)
    }
} catch {
    fail(error)
}
if let run = arguments.run, !long, selectsOnlyLongShapes(run) {
    failToSelectWithoutLong()
}

try run(benchmarks, suite: "builders", arguments: arguments)
try printSizes(of: shapes)

/// Adds a shape's variants, after checking that both write the same bytes,
/// which read back as the shape, or the builders' alone where the builder
/// doesn't record the shape in place
func addShape(_ shape: BuilderShape, to benchmarks: inout [Benchmark]) throws {
    try checkBuilderShape(shape)

    benchmarks.add(shape.name, "builders") { calls in
        for _ in 0..<calls {
            keep(try shape.fromBuilders())
        }
    }
    guard shape.isWrittenInPlace else {
        return
    }
    benchmarks.add(shape.name, "in place") { calls in
        for _ in 0..<calls {
            keep(try shape.inPlace())
        }
    }
}

/// Whether `--run` selects the long shape and no other, so that a run without
/// `--long` would time nothing
func selectsOnlyLongShapes(_ run: Regex<AnyRegexOutput>) -> Bool {
    let selected = builderShapes.filter { $0.name.contains(run) }

    return !selected.isEmpty && selected.allSatisfy(\.isLong)
}

/// Says on stderr that the long shape, which `--run` selects alone, needs
/// `--long`, and exits with a failure, where the run itself would only say
/// that `--run` selects no benchmark
func failToSelectWithoutLong() -> Never {
    FileHandle.standardError.write("--run selects only the long shape, which needs --long too\n".data(using: .utf8)!)
    exit(1)
}

/// Prints the bytes of each shape's table
func printSizes(of shapes: [BuilderShape]) throws {
    print("\nTable size (bytes)")
    for shape in shapes {
        let size = thousands(try shape.fromBuilders().count)
        print("  " + shape.name + String(repeating: " ", count: max(48 - shape.name.count, 1)) + size)
    }
}
