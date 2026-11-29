// Times how TableBuilder writes builders nested in builders: chains, trees,
// vectors of many builders and padded nesting, each from a builder of each
// table and in place, interleaved, and prints each shape's fastest call, its
// ratio to the builders', the median call and what a call allocates, and
// then the tables' sizes. README.md describes the suite.
//
//     swift run -c release Builders [--long] [--run regex] [--rounds n] [--warmup n] [--sample ms] [--quick]
//
// --long times the chain of 2,000 tables, the vector of 100,000 tables and
// the padded nesting of depth 1,000 too.

import Codecs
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

try run(benchmarks, arguments: arguments, reference: "builders")
try printSizes(of: shapes)

/// Adds a shape's variants, after checking that both write the same bytes,
/// which read back as the shape
func addShape(_ shape: BuilderShape, to benchmarks: inout [Benchmark]) throws {
    try checkBuilderShape(shape)

    benchmarks.add(shape.name, "builders") { calls in
        for _ in 0..<calls {
            keep(try shape.fromBuilders())
        }
    }
    benchmarks.add(shape.name, "in place") { calls in
        for _ in 0..<calls {
            keep(try shape.inPlace())
        }
    }
}

/// Prints the bytes of each shape's table
func printSizes(of shapes: [BuilderShape]) throws {
    print("\nTable size (bytes)")
    for shape in shapes {
        let size = thousands(try shape.fromBuilders().count)
        print("  " + shape.name + String(repeating: " ", count: max(48 - shape.name.count, 1)) + size)
    }
}
