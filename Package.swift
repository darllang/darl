// swift-tools-version:5.9
// The Swift binding for Darl. SwiftPM reads a package only from its
// repository's root, so this manifest lives here and points into
// bindings/swift; CDarl is the C header in bindings/c.

import PackageDescription

let package = Package(
    name: "Darl",
    products: [
        .library(name: "Darl", targets: ["Darl"]),
    ],
    targets: [
        .systemLibrary(name: "CDarl", path: "bindings/c"),
        .target(name: "Darl", dependencies: ["CDarl"], path: "bindings/swift/Sources/Darl"),
        .testTarget(name: "DarlTests", dependencies: ["Darl"], path: "bindings/swift/Tests/DarlTests"),
    ]
)
