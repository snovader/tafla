// swift-tools-version:6.2

import PackageDescription

// The app links the generated code statically, so the linker can drop its
// unused public symbols too. The runtime's setting doesn't carry over to
// this target. Keep the same compiler and platform guards as the runtime.
let lifetimes: SwiftSetting = .enableExperimentalFeature("Lifetimes")
#if compiler(<6.5)
    let schemaSettings: [SwiftSetting] = [
        lifetimes,
        .unsafeFlags(
            ["-Xfrontend", "-internalize-at-link"],
            .when(platforms: [.macOS, .macCatalyst, .iOS, .tvOS, .watchOS, .visionOS], configuration: .release)
        ),
    ]
#else
    let schemaSettings = [lifetimes]
#endif

// Use the runtime through the manifest at the repository's root. The
// Schemas target links to the same generated source as the layouts tests.
let package = Package(
    name: "tafla-app-size",
    // Later than the runtime's, for the span of an array. The check builds the
    // app for a Mac alone.
    platforms: [.macOS(.v26)],
    dependencies: [
        .package(name: "tafla", path: "../..")
    ],
    targets: [
        .target(
            name: "Schemas",
            dependencies: [.product(name: "Tafla", package: "tafla")],
            swiftSettings: schemaSettings
        ),
        .executableTarget(
            name: "ReaderApp",
            dependencies: ["Schemas"]
        ),
    ]
)
