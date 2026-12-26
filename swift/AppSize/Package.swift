// swift-tools-version:6.2

import PackageDescription

// An app that only reads tables, a package of its own that depends on the
// runtime as an app does: through the manifest at the repository's root, in a
// release build. check.sh builds it and fails if the linker kept
// `TableBuilder`'s methods, which the app doesn't use, as README.md describes
// under App size.
let package = Package(
    name: "tafla-app-size",
    // Later than the runtime's, for the span of an array. The check builds the
    // app for a Mac alone.
    platforms: [.macOS(.v26)],
    dependencies: [
        .package(name: "tafla", path: "../..")
    ],
    targets: [
        .executableTarget(
            name: "ReaderApp",
            dependencies: [.product(name: "Tafla", package: "tafla")],
            swiftSettings: [.enableExperimentalFeature("Lifetimes")]
        )
    ]
)
