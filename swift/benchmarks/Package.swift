// swift-tools-version:6.2

import PackageDescription

// The comparison of tafla's runtime with other Swift libraries, a package of
// its own, so that the runtime's package depends on none of them, as
// README.md describes.

// tafla's views, and the code that tafla-gen generates, need the experimental
// feature Lifetimes, as ../Package.swift explains
let lifetimes: SwiftSetting = .enableExperimentalFeature("Lifetimes")

// Keeps each variant's timing loop a function of its own: Swift's LLVM pass
// that merges functions would fold loops that differ only in the function
// that they call into one that calls each through a pointer, as README.md
// describes. It keeps the codecs' functions and closures their own too: the
// pass folded the closures that write a tree's nodes in place into one,
// which took 3 to 5% longer for the deep tree
let separateLoops: SwiftSetting = .unsafeFlags(["-Xfrontend", "-disable-llvm-merge-functions-pass"])

let package = Package(
    name: "tafla-benchmarks",
    // Array's span, from which tafla reads the bytes that every codec returns
    platforms: [.macOS(.v26)],
    dependencies: [
        .package(name: "tafla", path: ".."),
        .package(url: "https://github.com/google/flatbuffers.git", from: "26.12.11"),
        .package(url: "https://github.com/apple/swift-protobuf.git", from: "1.41.0"),
        .package(url: "https://github.com/nnabeyang/swift-msgpack.git", from: "1.2.1"),
    ],
    targets: [
        // The workloads' values and types
        .target(name: "Workloads"),
        // The code that each library's generator generates from the
        // workloads' schemas
        .target(
            name: "GeneratedTafla",
            dependencies: [.product(name: "Tafla", package: "tafla")],
            swiftSettings: [lifetimes]
        ),
        // The code that tafla-gen generates from the lists suite's schema
        .target(
            name: "GeneratedLists",
            dependencies: [.product(name: "Tafla", package: "tafla")],
            swiftSettings: [lifetimes]
        ),
        // The code that tafla-gen generates from the strings suite's schema
        .target(
            name: "GeneratedStrings",
            dependencies: [.product(name: "Tafla", package: "tafla")],
            swiftSettings: [lifetimes]
        ),
        .target(
            name: "GeneratedFlatBuffers",
            dependencies: [.product(name: "FlatBuffers", package: "flatbuffers")]
        ),
        .target(
            name: "GeneratedProtobuf",
            dependencies: [.product(name: "SwiftProtobuf", package: "swift-protobuf")]
        ),
        // Each library's codec of the workloads and of the strings suite's
        // tables, the reads of tafla's items, tafla-gen's codecs of the lists
        // of strings, and the shapes of nested builders
        .target(
            name: "Codecs",
            dependencies: [
                "Workloads",
                "GeneratedTafla",
                "GeneratedLists",
                "GeneratedStrings",
                "GeneratedFlatBuffers",
                "GeneratedProtobuf",
                .product(name: "Tafla", package: "tafla"),
                .product(name: "FlatBuffers", package: "flatbuffers"),
                .product(name: "SwiftProtobuf", package: "swift-protobuf"),
                .product(name: "SwiftMsgpack", package: "swift-msgpack"),
            ],
            swiftSettings: [lifetimes, separateLoops]
        ),
        // Times variants interleaved, and counts what they allocate
        .target(name: "Harness"),
        // The command line and the report that the suites' executables share
        .target(name: "Reporting", dependencies: ["Harness", "Workloads"]),
        .executableTarget(
            name: "Comparison",
            dependencies: ["Codecs", "Harness", "Reporting", "Workloads"],
            swiftSettings: [separateLoops]
        ),
        .executableTarget(
            name: "Lists",
            dependencies: ["Codecs", "Harness", "Reporting", "Workloads"],
            swiftSettings: [separateLoops]
        ),
        .executableTarget(
            name: "Strings",
            dependencies: ["Codecs", "Harness", "Reporting", "Workloads"],
            swiftSettings: [separateLoops]
        ),
        .executableTarget(
            name: "Builders",
            dependencies: ["Codecs", "Harness", "Reporting", "Workloads"],
            swiftSettings: [separateLoops]
        ),
        .executableTarget(name: "Encoding", dependencies: ["Codecs", "Workloads"]),
        .testTarget(name: "HarnessTests", dependencies: ["Harness", "Reporting"]),
        .testTarget(name: "CodecsTests", dependencies: ["Codecs", "Workloads"]),
    ]
)
