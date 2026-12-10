// Compares how tafla and the other libraries write and read strings, as the
// TypeScript strings suite does. Each table holds 16 distinct strings of one
// shape and nothing else, so that a call spends its time on their UTF-8, and
// the 16 empty strings time what a call takes without any. Prints each
// benchmark's fastest call, its ratio to tafla's, the median call and what a
// call allocates, and then each codec's encoded sizes. README.md describes
// the suite.
//
//     swift run -c release Strings [--run regex] [--rounds n] [--warmup n] [--sample ms] [--quick]

import Codecs
import Harness
import Reporting
import Workloads

let arguments = try Arguments(CommandLine.arguments.dropFirst())

let reference = TaflaCodec()
var benchmarks: [Benchmark] = []
do {
    try checkStringsAsTableBuilderWritesThem()

    try addStrings(reference, to: &benchmarks)
    try addStrings(TaflaGenCodec(), to: &benchmarks)
    try addStrings(FlatBuffersCodec(), to: &benchmarks)
    try addStrings(ProtobufCodec(), to: &benchmarks)
    try addStrings(MessagePackCodec(), to: &benchmarks)
    // The reads of systems without UTF8Span, which write as tafla does
    try addStrings(TaflaStringValidatingCodec(), readsOnly: true, to: &benchmarks)
    // tafla's twice, an A/A pair that shows the harness's noise
    try addStrings(reference, name: "tafla A/A", to: &benchmarks)
} catch {
    fail(error)
}

try run(benchmarks, arguments: arguments, reference: reference.name)
try printSizes(of: [reference, TaflaGenCodec(), FlatBuffersCodec(), ProtobufCodec(), MessagePackCodec()])

/// Adds a codec's variants of every shape's benchmarks, or only of its reads,
/// named `name` or the codec's name, after checking that it reads back every
/// shape. It's generic, so that the compiler specializes it for each codec's
/// type, and no loop calls its codec through the protocol's witness table.
/// The optimizer then merges the loops of the codecs whose bytes are
/// `[UInt8]`, every codec's but msgpack's, into one that calls each codec's
/// function through a pointer, the same call for each of them.
func addStrings<C: StringsCodec>(
    _ codec: C,
    name: String? = nil,
    readsOnly: Bool = false,
    to benchmarks: inout [Benchmark]
) throws {
    try checkStrings(codec)
    let name = name ?? codec.name

    for shape in stringShapes {
        let strings = shape.strings
        let bytes = try codec.serializeStrings(strings)

        if !readsOnly {
            benchmarks.add("16 × \(shape.name): serialize", name) { calls in
                for _ in 0..<calls {
                    keep(try codec.serializeStrings(strings))
                }
            }
        }
        benchmarks.add("16 × \(shape.name): deserialize", name) { calls in
            for _ in 0..<calls {
                keep(try codec.deserializeStrings(bytes))
            }
        }
    }
}

/// Prints the bytes of each codec's table of every shape
func printSizes(of codecs: [any StringsCodec]) throws {
    print("\nEncoded size (bytes)")
    print("  " + padded("", to: -28) + codecs.map { padded($0.name, to: 12) }.joined())

    for shape in stringShapes {
        var sizes = ""
        for codec in codecs {
            sizes += padded(thousands(try size(of: codec, shape.strings)), to: 12)
        }
        print("  " + padded(shape.name, to: -28) + sizes)
    }
}

/// The number of bytes that `codec` writes `strings` in, opening the
/// existential so that its bytes' type is known
func size(of codec: some StringsCodec, _ strings: [String]) throws -> Int {
    try codec.serializeStrings(strings).count
}
