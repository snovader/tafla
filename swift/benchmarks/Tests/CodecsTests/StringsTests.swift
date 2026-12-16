// The strings suite's codecs read back every shape, and the generator makes
// the TypeScript suite's strings, so that the languages' strings suites time
// the same work

import Codecs
import Testing
import Workloads

@Test func taflaReadsBackEveryShape() throws {
    try checkStrings(TaflaCodec())
}

@Test func taflaReadsBackEveryShapeWithStringValidating() throws {
    try checkStrings(TaflaStringValidatingCodec())
}

@Test func taflaGenReadsBackEveryShape() throws {
    try checkStrings(TaflaGenCodec())
}

@Test func flatBuffersReadsBackEveryShape() throws {
    try checkStrings(FlatBuffersCodec())
}

@Test func protobufReadsBackEveryShape() throws {
    try checkStrings(ProtobufCodec())
}

@Test func messagePackReadsBackEveryShape() throws {
    try checkStrings(MessagePackCodec())
}

@Test func taflaGenWritesTheTablesThatTableBuilderWrites() throws {
    try checkStringsAsTableBuilderWritesThem()
}

/// Each shape's name, the UTF-8 length of each string, and a hash of the
/// strings' bytes, as the TypeScript suite's `shapes.ts` made them, and as
/// the Rust and C++ suites' tests check them
@Test(
    arguments: [
        ("empty", 0, 0),
        ("8 chars of ASCII", 8, 2_912_978_722),
        ("8 chars, one of 2 bytes", 9, 1_437_720_515),
        ("8 chars of 3 bytes", 24, 1_717_679_536),
        ("16 chars, two of 2 bytes", 18, 629_651_658),
        ("15 chars, one of 4 bytes", 18, 210_269_755),
        ("16 chars of ASCII", 16, 841_955_873),
        ("31 chars, last of 2 bytes", 32, 1_337_183_168),
        ("32 chars of ASCII", 32, 2_197_417_048),
        ("32 chars of 3 bytes", 96, 2_365_967_191),
        ("33 chars of ASCII", 33, 931_439_320),
        ("33 chars, last of 2 bytes", 34, 1_963_782_152),
        ("64 chars of ASCII", 64, 1_948_179_883),
        ("256 chars of ASCII", 256, 1_342_101_721),
        ("256 chars of 3 bytes", 768, 726_450_835),
        ("1,024 chars of ASCII", 1024, 2_674_459_570),
    ] as [(String, Int, UInt32)]
)
func generatesTheTypeScriptStrings(name: String, utf8Count: Int, hash: UInt32) throws {
    let shape = try #require(stringShapes.first { $0.name == name })

    #expect(shape.strings.count == stringCount)
    #expect(shape.strings.allSatisfy { $0.utf8.count == utf8Count })
    #expect(hashOfUTF8(shape.strings) == hash)
}

@Test func timesSixteenShapes() {
    #expect(stringShapes.count == 16)
    #expect(stringShapes[1].strings[0] == "2I8eEZQc")
}

/// Hashes the strings' UTF-8, byte by byte, as the TypeScript script that
/// printed the hashes did with 32-bit integers
private func hashOfUTF8(_ strings: [String]) -> UInt32 {
    strings.lazy.flatMap(\.utf8).reduce(0) { hash, byte in hash &* 31 &+ UInt32(byte) }
}
