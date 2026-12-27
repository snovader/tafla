// swift-tools-version:6.2

import PackageDescription

// The package's own manifest, with its tests. Other packages resolve it from
// the manifest at the repository's root, ../Package.swift, which declares the
// same library alone, and which the release workflow checks against this one.

// The views of a table's bytes, `TableReader`, `ArrayView` and `Vector`, are
// nonescapable, and their lifetimes depend on the bytes', which needs the
// experimental feature Lifetimes in Swift 6.2 to 6.4: README.md explains why.
// The code that tafla-gen generates declares views of its own, which need it
// too.
let lifetimes: SwiftSetting = .enableExperimentalFeature("Lifetimes")

// Lets the linker leave out of an app what it doesn't use of the runtime, such
// as `TableBuilder` where only tafla-gen's code writes tables. Swift otherwise
// marks every public symbol to be kept. The flag only leaves the marks out: the
// runtime's instructions are the same, and a dynamic library still exports its
// symbols. SwiftPM accepts unsafe flags from a dependency whose tools version
// is 6.2 or later, as this package's is.
//
// It's a flag of the compiler's frontend, which a later version may drop, and a
// compiler that doesn't know it fails the build of every app that depends on
// the package. So only the versions that it was checked with get it: with
// others, an app is larger. On Linux it made programs no smaller.
#if compiler(<6.5)
    let deadStripping: [SwiftSetting] = [
        .unsafeFlags(
            ["-Xfrontend", "-internalize-at-link"],
            .when(platforms: [.macOS, .macCatalyst, .iOS, .tvOS, .watchOS, .visionOS], configuration: .release)
        )
    ]
#else
    let deadStripping: [SwiftSetting] = []
#endif

/// The code that tafla-gen generates from each example schema in `schemas/`
/// at the root of the repository, among them the schema of optional fields
/// and versions, `presence.tafla`, a module of each, which
/// the generator's tests compare with what it generates, and which the tests
/// in `Tests/TaflaTests/Generated` run
let generated = [
    (module: "GeneratedAllTypes", schema: "all_types"),
    (module: "GeneratedFixedFields", schema: "fixed_fields"),
    (module: "GeneratedLayouts", schema: "layouts"),
    (module: "GeneratedPresence", schema: "presence"),
    (module: "GeneratedShapes", schema: "shapes"),
]

let package = Package(
    name: "tafla",
    platforms: [.macOS(.v12), .iOS(.v15), .tvOS(.v15), .watchOS(.v9), .visionOS(.v1)],
    products: [
        .library(name: "Tafla", targets: ["Tafla"])
    ],
    dependencies: [
        // The property tests' library, which only the tests depend on
        .package(url: "https://github.com/x-sheep/swift-property-based.git", from: "2.0.1")
    ],
    targets: [
        .target(name: "Tafla", swiftSettings: [lifetimes] + deadStripping),
        .target(
            name: "GeneratedInlining",
            dependencies: ["Tafla"],
            path: "Tests/inlining",
            swiftSettings: [lifetimes]
        ),
        // Nested tables that end in arrays, which their writers reserve whole
        .target(
            name: "GeneratedArrayTails",
            dependencies: ["Tafla"],
            path: "Tests/array_tails",
            swiftSettings: [lifetimes]
        ),
        .testTarget(
            name: "TaflaTests",
            dependencies: [
                "Tafla",
                "GeneratedArrayTails",
                "GeneratedInlining",
                .product(name: "PropertyBased", package: "swift-property-based"),
            ] + generated.map { .target(name: $0.module) },
            swiftSettings: [lifetimes]
        ),
    ]
        + generated.map { module, schema in
            .target(
                name: module,
                dependencies: ["Tafla"],
                path: "Tests/Generated/\(schema)",
                swiftSettings: [lifetimes]
            )
        }
)
